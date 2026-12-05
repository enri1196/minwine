//! The timer scheduler (M9 Task 08, D253) and `NtSetTimer`/`NtCancelTimer`.
//!
//! One host thread per process, started at the first `NtSetTimer`, fires
//! every waitable timer. It owns a monotonic timerfd, a realtime timerfd
//! (absolute, so a clock step moves a realtime deadline) and an eventfd
//! ([`sys::timer::TimerSet`]). Each pass, under the NT-layer lock, it fires
//! what is due at the current readings ([`NtLayer::fire_due`]) and reads the
//! earliest deadline per clock ([`NtLayer::timer_deadlines`]); then, without
//! the lock, it arms each timerfd to its deadline (or disarms it) and blocks
//! in `poll` with no timeout until one expires or a set or cancel wakes it.
//! Idle, it sleeps in `poll`: no tick, no spin.
//!
//! The thread holds the gateway weakly and ends when the gateway is gone or
//! the [`Scheduler`] is dropped (which wakes and joins it); its descriptors
//! close with it. Nothing here is per timer: any number of timers share the
//! two timerfds.
//!
//! Host timers (D254): [`Runtime::set_sink_timer`] arms a sink in the same
//! heaps, for runtime users with no NT timer object (user32's window timers
//! and winmm's timer events, not implemented yet). The threadpool's timers
//! stay on ntdll's one guest timer thread: only guest code can queue a
//! callback, and that thread already serves every pool timer (D254).
//!
//! [`NtLayer::fire_due`]: nt_layer::NtLayer::fire_due
//! [`NtLayer::timer_deadlines`]: nt_layer::NtLayer::timer_deadlines

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::thread::JoinHandle;

use gateway::{Completion, InProcessGateway};
use guest_mem::{GuestMemoryExt, GuestPtr, field};
use nt_abi::{NtReply, Output};
use nt_layer::timers::{SetTimer, Sink, SinkKey};
use nt_types::abi::{Plain, TimerBasicInformation};
use nt_types::sync::UNIX_EPOCH_AS_NT;
use nt_types::{Handle, NtStatus};
use sys::gate::GateResult;
use sys::timer::{Clock, TimerSet};

use crate::Runtime;
use crate::dispatch::{completion, lock, reply, status};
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

/// The shared state of the scheduler thread and its handle.
#[derive(Debug)]
struct Shared {
    set: TimerSet,
    stop: AtomicBool,
    /// Why the thread ended, if it failed.
    failed: Mutex<Option<String>>,
    /// Passes of the thread's loop (tests: an idle scheduler makes none).
    passes: AtomicU64,
}

/// The process's timer scheduler: its thread, woken by sets and cancels.
#[derive(Debug)]
pub(crate) struct Scheduler {
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}

impl Scheduler {
    /// Start the thread for the timers of `gateway`'s NT layer.
    pub(crate) fn start(gateway: Weak<InProcessGateway>) -> std::io::Result<Scheduler> {
        let shared = Arc::new(Shared {
            set: TimerSet::new()?,
            stop: AtomicBool::new(false),
            failed: Mutex::new(None),
            passes: AtomicU64::new(0),
        });
        let s = shared.clone();
        let thread = std::thread::Builder::new().name("minwine-timers".into()).spawn(move || {
            if let Err(e) = run(&gateway, &s) {
                *lock(&s.failed) = Some(e.to_string());
            }
        })?;
        Ok(Scheduler { shared, thread: Some(thread) })
    }

    /// Re-read the deadlines: a timer was set or cancelled. `Err` with the
    /// reason if the thread has failed.
    pub(crate) fn wake(&self) -> Result<(), String> {
        if let Some(e) = lock(&self.shared.failed).clone() {
            return Err(e);
        }
        self.shared.set.wake().map_err(|e| e.to_string())
    }

    /// Has the thread ended?
    #[cfg(test)]
    fn finished(&self) -> bool {
        self.thread.as_ref().is_none_or(JoinHandle::is_finished)
    }

    /// The thread's loop passes so far.
    #[cfg(test)]
    fn passes(&self) -> u64 {
        self.shared.passes.load(Ordering::Relaxed)
    }

    /// The shared state, weakly: gone once the thread and the handle are,
    /// which closes the descriptors.
    #[cfg(test)]
    fn descriptors(&self) -> Weak<Shared> {
        Arc::downgrade(&self.shared)
    }
}

impl Drop for Scheduler {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Release);
        let _ = self.shared.set.wake();
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// The scheduler thread: fire, arm, wait, until stopped or orphaned.
fn run(gateway: &Weak<InProcessGateway>, shared: &Shared) -> std::io::Result<()> {
    while !shared.stop.load(Ordering::Acquire) {
        shared.passes.fetch_add(1, Ordering::Relaxed);
        let Some(gw) = gateway.upgrade() else { return Ok(()) };
        let (mono, real) = (monotonic_now(), realtime_now());
        let (next_mono, next_real) = gw.with_nt_layer(|nt| {
            nt.fire_due(mono, real);
            nt.timer_deadlines()
        });
        // The process's last reference may not be held across the wait.
        drop(gw);
        shared.set.arm(Clock::Monotonic, next_mono.map(|t| t.saturating_mul(100)))?;
        shared.set.arm(Clock::Realtime, next_real.map(realtime_ns))?;
        shared.set.wait()?;
    }
    Ok(())
}

impl<H: Host> Runtime<H> {
    /// The scheduler, started on first use.
    /// Start the scheduler now if the NT layer holds family timers (D277):
    /// a child that inherited an armed timer and never sets one needs it
    /// (D278).
    pub(crate) fn start_family_timers(&self) -> Result<(), NtStatus> {
        let Some(gateway) = &self.in_process else { return Ok(()) };
        if !gateway.with_nt_layer(|nt| nt.has_family_timers()) {
            return Ok(());
        }
        self.timer_scheduler(gateway)?.wake().map_err(|e| {
            self.log(&format!("the timer scheduler has stopped: {e}"));
            NtStatus::INSUFFICIENT_RESOURCES
        })
    }

    fn timer_scheduler(&self, gateway: &Arc<InProcessGateway>) -> Result<&Scheduler, NtStatus> {
        if let Some(s) = self.timers.get() {
            return Ok(s);
        }
        let s = Scheduler::start(Arc::downgrade(gateway)).map_err(|e| {
            self.log(&format!("the timer scheduler did not start: {e}"));
            NtStatus::INSUFFICIENT_RESOURCES
        })?;
        // Another thread may have started one meanwhile: this one stops.
        let _ = self.timers.set(s);
        self.timers.get().ok_or(NtStatus::INTERNAL_ERROR)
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
        let scheduler = match self.timer_scheduler(gateway) {
            Ok(s) => s,
            Err(s) => return status(s),
        };
        let (_, ctx) = self.gateway();
        let req = SetTimer { due, routine, context, resume, period };
        let now = monotonic_now();
        let r = gateway.with_nt_layer(|nt| nt.serves(ctx.tid).then(|| nt.set_timer(&ctx, timer, req, now)));
        match r {
            None => completion(Completion::Park),
            Some(Err(s)) => status(s),
            Some(Ok((was_signalled, s))) => {
                if let Err(e) = scheduler.wake() {
                    // The timer is set but nothing will fire it: visibly.
                    self.log(&format!("the timer scheduler has stopped: {e}"));
                    return status(NtStatus::INSUFFICIENT_RESOURCES);
                }
                self.state_reply(s, previous, was_signalled)
            }
        }
    }

    /// Arm a host timer on the process's scheduler (D254), for a runtime
    /// user with no NT timer object: user32's window timers and winmm's
    /// timer events when they come (neither exists yet). `due` follows
    /// `NtSetTimer` (negative is relative, on the monotonic clock; else an
    /// absolute NT system time), `period` is in milliseconds (0 for one
    /// expiry). `sink` runs once per expiry on the scheduler's thread, under
    /// the NT-layer lock: it posts, it does not run guest code.
    pub fn set_sink_timer(&self, due: i64, period: u32, sink: Sink) -> Result<SinkKey, NtStatus> {
        let Some(gateway) = &self.in_process else { return Err(NtStatus::NOT_SUPPORTED) };
        let scheduler = self.timer_scheduler(gateway)?;
        let now = monotonic_now();
        let key = gateway.with_nt_layer(|nt| nt.set_sink_timer(due, period, now, sink));
        if let Err(e) = scheduler.wake() {
            // Armed but nothing would fire it: undone, visibly.
            gateway.with_nt_layer(|nt| nt.cancel_sink_timer(key));
            self.log(&format!("the timer scheduler has stopped: {e}"));
            return Err(NtStatus::INSUFFICIENT_RESOURCES);
        }
        Ok(key)
    }

    /// Cancel host timer `key` (D254): its sink never runs again (an
    /// expiry already running finishes). Whether it was armed.
    pub fn cancel_sink_timer(&self, key: SinkKey) -> bool {
        let Some(gateway) = &self.in_process else { return false };
        let was = gateway.with_nt_layer(|nt| nt.cancel_sink_timer(key));
        // A stale deadline is skipped anyway; the wake only re-arms.
        if let Some(s) = self.timers.get() {
            let _ = s.wake();
        }
        was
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
    /// (100 ns) rounds up to whole milliseconds, the scheduler's unit.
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
            Some(Ok(signalled)) => {
                // With no scheduler yet, no timer was ever set: nothing to
                // re-arm. A stale deadline is skipped anyway.
                if let Some(s) = self.timers.get() {
                    let _ = s.wake();
                }
                self.state_reply(NtStatus::SUCCESS, current, signalled)
            }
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
