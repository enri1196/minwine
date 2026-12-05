//! The waitable timers (M9 Task 08, D253) and `NtSetTimer`/`NtCancelTimer`,
//! fired on the io_uring reactor (D722).
//!
//! The process's reactor ([`crate::io::Reactor`], thread `minwine-io`) keeps
//! one absolute `IORING_OP_TIMEOUT` armed per clock: monotonic for relative
//! due times and periods, realtime for absolute due times (a clock step moves
//! it). When one expires, or when a set asked for it, the reactor runs a pass
//! ([`pass`]) under the NT-layer lock: it fires what is due at the current
//! readings ([`NtLayer::fire_due`]) and reads the earliest deadline per clock
//! ([`NtLayer::timer_deadlines`]), then re-arms a clock whose deadline is
//! earlier than its armed timeout. Idle, nothing runs: no tick, no spin.
//! Nothing here is per timer: any number of timers share the two timeouts.
//!
//! A set changes the NT layer, then asks for a pass
//! ([`crate::io::Reactor::wake_timers`]), which costs one wake per burst of
//! sets; a set whose deadline is at or after the armed one asks for none,
//! since the armed timeout's pass sees it (D723). A cancel does not wake the reactor: it only removes a deadline, and
//! the armed timeout covers what remains. There is no fallback: with the
//! ring unavailable (`MINWINE_IO_URING=off`, a refused `io_uring_setup`, a
//! missing opcode), a set fails with `STATUS_NOT_SUPPORTED` before it
//! changes anything, and the reason is logged once (D722).
//!
//! Host timers (D254): [`Runtime::set_sink_timer`] arms a sink in the same
//! heaps, for runtime users with no NT timer object. The sinks run on the
//! reactor's thread. The threadpool's timers stay on ntdll's one guest timer
//! thread: only guest code can queue a callback, and that thread already
//! serves every pool timer (D254).
//!
//! [`NtLayer::fire_due`]: nt_layer::NtLayer::fire_due
//! [`NtLayer::timer_deadlines`]: nt_layer::NtLayer::timer_deadlines

use gateway::{Completion, InProcessGateway};
use guest_mem::{GuestMemoryExt, GuestPtr, field};
use nt_abi::{NtReply, Output};
use nt_layer::timers::{SetTimer, Sink, SinkKey};
use nt_types::abi::{Plain, TimerBasicInformation};
use nt_types::sync::UNIX_EPOCH_AS_NT;
use nt_types::{Handle, NtStatus};
use sys::gate::GateResult;

use crate::Runtime;
use crate::dispatch::{completion, reply, status};
use crate::io::{Deadlines, Reactor};
use crate::vm::Host;

/// The monotonic clock in the NT layer's 100 ns units.
pub(crate) fn monotonic_now() -> u64 {
    sys::timer::monotonic_ns() / 100
}

/// The realtime clock as an NT system time (100 ns since 1601).
pub(crate) fn realtime_now() -> u64 {
    (UNIX_EPOCH_AS_NT as u64).saturating_add(sys::timer::realtime_ns() / 100)
}

/// An NT system time as nanoseconds since 1970 (0 for an earlier time).
fn realtime_ns(t: u64) -> u64 {
    t.saturating_sub(UNIX_EPOCH_AS_NT as u64).saturating_mul(100)
}

/// One timer pass on the reactor's thread (D253, D722): fire what is due,
/// then the earliest deadline per clock, in the reactor's nanoseconds.
pub(crate) fn pass(gw: &InProcessGateway) -> Deadlines {
    let (mono, real) = (monotonic_now(), realtime_now());
    deadlines_ns(gw.with_nt_layer(|nt| {
        nt.fire_due(mono, real);
        nt.timer_deadlines()
    }))
}

/// The NT layer's earliest deadlines (100 ns units) in the reactor's
/// nanoseconds.
pub(crate) fn deadlines_ns((mono, real): (Option<u64>, Option<u64>)) -> Deadlines {
    [mono.map(|t| t.saturating_mul(100)), real.map(realtime_ns)]
}

/// After an `NtSetTimer` changed the NT layer (D723): ask `reactor` for a
/// pass unless every new deadline is at or after the armed one. `family`
/// (the process holds family timers, D277) always asks. Whether it asked.
pub(crate) fn after_set(reactor: &Reactor, family: bool, deadlines: Deadlines) -> Result<bool, NtStatus> {
    if family || reactor.wants_pass(deadlines) {
        reactor.wake_timers().map(|()| true)
    } else {
        reactor.skipped_wake();
        Ok(false)
    }
}

/// Ask `reactor` for a pass if the NT layer holds family timers (D277): a
/// child that inherited an armed timer and never sets one needs it (D278).
pub(crate) fn start_family(gateway: &InProcessGateway, reactor: Option<&Reactor>) -> Result<(), NtStatus> {
    if !gateway.with_nt_layer(|nt| nt.has_family_timers()) {
        return Ok(());
    }
    reactor.ok_or(NtStatus::NOT_SUPPORTED)?.wake_timers()
}

impl<H: Host> Runtime<H> {
    /// Start the reactor's timers now if the NT layer holds family timers
    /// (D277, D278).
    pub(crate) fn start_family_timers(&self) -> Result<(), NtStatus> {
        let Some(gateway) = &self.in_process else { return Ok(()) };
        start_family(gateway, self.io.as_ref()).inspect_err(|_| self.report_timer_failure())
    }

    /// The reactor that fires the timers, started if it does not run yet;
    /// `STATUS_NOT_SUPPORTED` without a ring (D722). Checked before a set
    /// changes the NT layer.
    fn timer_reactor(&self) -> Result<&Reactor, NtStatus> {
        let Some(reactor) = self.io.as_ref() else {
            self.log("no io_uring reactor: waitable timers fail with STATUS_NOT_SUPPORTED");
            return Err(NtStatus::NOT_SUPPORTED);
        };
        reactor.timers_ready().inspect_err(|_| self.report_timer_failure())?;
        Ok(reactor)
    }

    /// Ask the reactor for a pass after a set; logs a failure.
    fn wake_timers(&self, reactor: &Reactor) -> Result<(), NtStatus> {
        reactor.wake_timers().inspect_err(|_| self.report_timer_failure())
    }

    /// Log why the reactor cannot fire timers: the ring's reason once (D257,
    /// D722), or that it has stopped.
    fn report_timer_failure(&self) {
        let Some(reactor) = self.io.as_ref() else { return };
        if let Some(why) = reactor.take_unreported_failure() {
            self.log(&why);
        }
    }

    /// Probe a `PBOOLEAN` output for writing, as Windows does before the call
    /// changes anything: its byte is written back unchanged.
    fn probe_state(&self, p: Option<GuestPtr<u8>>) -> Result<(), NtStatus> {
        let Some(p) = p else { return Ok(()) };
        let v = self.mem.read_vec(p.addr(), 1)?;
        self.mem.write(p.addr(), &v).map_err(NtStatus::from)
    }

    /// The reply of a timer call: `state` written to the `BOOLEAN` output.
    fn state_reply(&self, s: NtStatus, out: Option<GuestPtr<u8>>, state: bool) -> GateResult {
        let outputs = out.map(|p| Output::new(p.addr(), vec![state as u8])).into_iter().collect();
        reply(NtReply::Out { status: s, outputs }, &*self.mem)
    }

    /// `NtSetTimer(TimerHandle, DueTime, TimerApcRoutine, TimerContext,
    /// ResumeTimer, Period, PreviousState)` (D253). The APC routine follows
    /// `NtQueueApcThread`'s rule: it must lie in a loaded image, which is
    /// pinned (D250).
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn set_timer(
        &self,
        timer: Handle,
        due: i64,
        routine: u64,
        context: u64,
        resume: bool,
        period: u32,
        previous: Option<GuestPtr<u8>>,
    ) -> GateResult {
        let Some(gateway) = &self.in_process else { return status(NtStatus::NOT_SUPPORTED) };
        if routine != 0
            && let Err(s) = self.pin_routine(routine)
        {
            return status(s);
        }
        if let Err(s) = self.probe_state(previous) {
            return status(s);
        }
        let reactor = match self.timer_reactor() {
            Ok(r) => r,
            Err(s) => return status(s),
        };
        let (_, ctx) = self.gateway();
        let req = SetTimer { due, routine, context, resume, period };
        let now = monotonic_now();
        // The new deadlines are read under the same lock as the set (D723).
        let r = gateway.with_nt_layer(|nt| {
            nt.serves(ctx.tid).then(|| {
                let r = nt.set_timer(&ctx, timer, req, now)?;
                Ok((r, nt.has_family_timers(), deadlines_ns(nt.timer_deadlines())))
            })
        });
        match r {
            None => completion(Completion::Park),
            Some(Err(s)) => status(s),
            Some(Ok(((was_signalled, s), family, deadlines))) => {
                // The timer is set but nothing would fire it: visibly.
                if let Err(e) = after_set(reactor, family, deadlines).inspect_err(|_| self.report_timer_failure()) {
                    return status(e);
                }
                self.state_reply(s, previous, was_signalled)
            }
        }
    }

    /// Arm a host timer on the process's reactor (D254, D722), for a runtime
    /// user with no NT timer object: user32's window timers and winmm's
    /// timer events when they come (neither exists yet). `due` follows
    /// `NtSetTimer` (negative is relative, on the monotonic clock; else an
    /// absolute NT system time), `period` is in milliseconds (0 for one
    /// expiry). `sink` runs once per expiry on the reactor's thread, under
    /// the NT-layer lock: it posts, it does not run guest code. Without a
    /// ring, `STATUS_NOT_SUPPORTED` and nothing armed (D722).
    pub fn set_sink_timer(&self, due: i64, period: u32, sink: Sink) -> Result<SinkKey, NtStatus> {
        let Some(gateway) = &self.in_process else { return Err(NtStatus::NOT_SUPPORTED) };
        let reactor = self.timer_reactor()?;
        let now = monotonic_now();
        let key = gateway.with_nt_layer(|nt| nt.set_sink_timer(due, period, now, sink));
        if let Err(e) = self.wake_timers(reactor) {
            // Armed but nothing would fire it: undone, visibly.
            gateway.with_nt_layer(|nt| nt.cancel_sink_timer(key));
            return Err(e);
        }
        Ok(key)
    }

    /// Cancel host timer `key` (D254): its sink never runs again (an
    /// expiry already running finishes). Whether it was armed.
    pub fn cancel_sink_timer(&self, key: SinkKey) -> bool {
        let Some(gateway) = &self.in_process else { return false };
        // No wake (D722): the armed timeout covers what remains, and a
        // stale deadline is skipped.
        gateway.with_nt_layer(|nt| nt.cancel_sink_timer(key))
    }

    /// Probe `len` bytes at `at` for writing, as Windows probes an output
    /// before the call changes or reads anything.
    fn probe_out(&self, at: u64, len: usize) -> Result<(), NtStatus> {
        let v = self.mem.read_vec(at, len)?;
        self.mem.write(at, &v).map_err(NtStatus::from)
    }

    /// `NtQueryTimer(TimerHandle, TimerBasicInformation, ...)` (D345): the
    /// remaining time and the signal state; the 7 padding bytes are left as
    /// they are (timer probe run r1 query-*), the return length is 16.
    pub(crate) fn query_timer(
        &self,
        timer: Handle,
        buffer: GuestPtr<TimerBasicInformation>,
        ret: Option<GuestPtr<u32>>,
    ) -> GateResult {
        let Some(gateway) = &self.in_process else { return status(NtStatus::NOT_SUPPORTED) };
        if let Err(s) = self.probe_out(buffer.addr(), TimerBasicInformation::SIZE) {
            return status(s);
        }
        if let Some(r) = ret
            && let Err(s) = self.probe_out(r.addr(), 4)
        {
            return status(s);
        }
        let (_, ctx) = self.gateway();
        let (mono, real) = (monotonic_now(), realtime_now());
        let r = gateway.with_nt_layer(|nt| nt.serves(ctx.tid).then(|| nt.query_timer(timer, mono, real)));
        match r {
            None => completion(Completion::Park),
            Some(Err(s)) => status(s),
            Some(Ok(info)) => {
                // The two fields only, in this order: the padding is left.
                let mut outputs = vec![
                    Output::of(field!(buffer, TimerBasicInformation.remaining_time), &info.remaining),
                    Output::of(field!(buffer, TimerBasicInformation.timer_state), &u8::from(info.signalled)),
                ];
                if let Some(r) = ret {
                    outputs.push(Output::u32(r, TimerBasicInformation::SIZE as u32));
                }
                reply(NtReply::Out { status: NtStatus::SUCCESS, outputs }, &*self.mem)
            }
        }
    }

    /// `NtSetTimer2(TimerHandle, DueTime, Period, Parameters)` (D345): an
    /// `IRTimer` set as `NtSetTimer` sets a timer, with no APC; the period
    /// (100 ns) rounds up to whole milliseconds, the timers' unit.
    pub(crate) fn set_timer2(&self, timer: Handle, due: i64, period: u64) -> GateResult {
        let Some(gateway) = &self.in_process else { return status(NtStatus::NOT_SUPPORTED) };
        if let Err(s) = gateway.with_nt_layer(|nt| nt.check_timer2(timer)) {
            return status(s);
        }
        let ms = if period == 0 { 0 } else { u32::try_from(period.div_ceil(10_000)).unwrap_or(u32::MAX) };
        self.set_timer(timer, due, 0, 0, false, ms, None)
    }

    /// `NtCancelTimer2(TimerHandle, Parameters)` (D345).
    pub(crate) fn cancel_timer2(&self, timer: Handle) -> GateResult {
        let Some(gateway) = &self.in_process else { return status(NtStatus::NOT_SUPPORTED) };
        if let Err(s) = gateway.with_nt_layer(|nt| nt.check_timer2(timer)) {
            return status(s);
        }
        self.cancel_timer(timer, None)
    }

    /// `NtSetTimerResolution(DesiredTime, SetResolution, ActualTime)`
    /// (D345): the output is probed before the request changes anything.
    pub(crate) fn set_timer_resolution(&self, desired: u32, set: bool, current: GuestPtr<u32>) -> GateResult {
        let Some(gateway) = &self.in_process else { return status(NtStatus::NOT_SUPPORTED) };
        if let Err(s) = self.probe_out(current.addr(), 4) {
            return status(s);
        }
        let (s, now) = gateway.with_nt_layer(|nt| nt.set_timer_resolution(desired, set));
        // A resolution of 1 ms or finer asks for precise timers: the guest's
        // threads then sleep with the host's smallest timer slack (D391).
        // Releasing the request reports the coarsest one again, and the
        // default slack comes back.
        sys::thread::set_process_timer_slack(slack_for(now));
        sys::thread::apply_timer_slack();
        reply(NtReply::Out { status: s, outputs: vec![Output::u32(current, now)] }, &*self.mem)
    }

    /// `NtCancelTimer(TimerHandle, CurrentState)` (D253).
    pub(crate) fn cancel_timer(&self, timer: Handle, current: Option<GuestPtr<u8>>) -> GateResult {
        let Some(gateway) = &self.in_process else { return status(NtStatus::NOT_SUPPORTED) };
        if let Err(s) = self.probe_state(current) {
            return status(s);
        }
        let (_, ctx) = self.gateway();
        let r = gateway.with_nt_layer(|nt| nt.serves(ctx.tid).then(|| nt.cancel_timer(timer)));
        match r {
            None => completion(Completion::Park),
            Some(Err(s)) => status(s),
            // No wake (D722): the armed timeout covers what remains, and a
            // stale deadline is skipped.
            Some(Ok(signalled)) => self.state_reply(NtStatus::SUCCESS, current, signalled),
        }
    }
}

#[cfg(test)]
mod tests;

/// The finest `NtSetTimerResolution` request (100 ns units) that leaves the
/// host's default timer slack: 1 ms (D391).
pub(crate) const PRECISE_RESOLUTION: u32 = 10_000;

/// The timer slack, in nanoseconds, for the process's current timer
/// resolution (D391): 1 ns at `PRECISE_RESOLUTION` or finer, else 0, the
/// host's default.
pub(crate) fn slack_for(resolution: u32) -> u64 {
    if resolution <= PRECISE_RESOLUTION { 1 } else { 0 }
}
