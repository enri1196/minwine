//! User APCs (M9 Task 07, D245): `NtQueueApcThread` and delivery.
//!
//! An APC is queued on its target Windows thread in the NT layer
//! ([`nt_layer::threads::UserApc`]). Only that thread runs it, at a
//! delivery point: an alertable NT wait it ended, an alertable
//! `NtDelayExecution`, or the thread's start. It runs through the callback
//! bridge (D232) on the thread's own guest stack, one APC at a time, oldest
//! first, until none is left; the wait then returns `STATUS_USER_APC`.
//!
//! The thread's `NtAlertThread` alert (D246) is taken before any APC: an
//! alertable wait it ended, and `NtTestAlert`, return `STATUS_ALERTED` and
//! leave the APCs queued for the next delivery point. `NtTestAlert` that
//! ran APCs returns `STATUS_SUCCESS`, as on native Windows (D248).

use gateway::Completion;
use nt_layer::threads::UserApc;
use nt_types::{Handle, NtStatus};
use sys::entry::{GuestReturn, Win64CallFrame};
use sys::gate::GateResult;

use crate::Runtime;
use crate::dispatch::{completion, lock, status};
use crate::modules::LoadedModule;
use crate::threads;
use crate::vm::Host;

/// Does the image `m` hold `entry`?
fn holds(m: &LoadedModule, entry: u64) -> bool {
    !m.synthetic && entry >= m.base && entry - m.base < m.size
}

impl<H: Host> Runtime<H> {
    /// `NtQueueApcThread(ThreadHandle, ApcRoutine, ApcArgument1,
    /// ApcArgument2, ApcArgument3)`.
    pub(crate) fn queue_apc(&self, thread: Handle, routine: u64, arguments: [u64; 3]) -> GateResult {
        let Some(gateway) = &self.in_process else { return status(NtStatus::NOT_SUPPORTED) };
        if let Err(s) = self.pin_routine(routine) {
            return status(s);
        }
        let (_, ctx) = self.gateway();
        let apc = UserApc { routine, context: arguments[0], argument1: arguments[1], argument2: arguments[2] };
        let r = gateway.with_nt_layer(|nt| nt.serves(ctx.tid).then(|| nt.queue_user_apc(&ctx, thread, apc)));
        match r {
            None => completion(Completion::Park),
            Some(Ok(())) => status(NtStatus::SUCCESS),
            Some(Err(s)) => status(s),
        }
    }

    /// The routine of a queued APC must lie in a loaded PE image, which
    /// stays mapped from now on: pinned for the process's lifetime, as a
    /// callback registration pins it (D232). Code outside every image needs
    /// an owned-code lease no task provides yet: `STATUS_NOT_SUPPORTED`.
    fn pin_routine(&self, routine: u64) -> Result<(), NtStatus> {
        match lock(&self.modules).loaded().iter().find(|m| holds(m, routine)) {
            None => return Err(NtStatus::NOT_SUPPORTED),
            Some(m) if m.pinned => return Ok(()),
            Some(_) => {}
        }
        // The range check and the pin under the loader lock, then the
        // module table (D232), so no unload plan runs between them.
        let _loader = self.loader.guard(self.tid());
        let mut modules = lock(&self.modules);
        let base = modules.loaded().iter().find(|m| holds(m, routine)).map(|m| m.base);
        modules.add_ref(1, base.ok_or(NtStatus::NOT_SUPPORTED)?)
    }

    /// An alertable wait ended with an alert: the thread's own alert, if
    /// set, is taken first and reported as `STATUS_ALERTED` (D246);
    /// otherwise the calling thread's APCs run. `STATUS_USER_APC` if any
    /// ran; `STATUS_ALERTED` if none was queued.
    pub(crate) fn alerted(&self) -> GateResult {
        if self.take_thread_alert(false) == Some(true) {
            return status(NtStatus::ALERTED);
        }
        match self.deliver_user_apcs() {
            Ok(true) => status(NtStatus::USER_APC),
            Ok(false) => status(NtStatus::ALERTED),
            Err(end) => end,
        }
    }

    /// `NtTestAlert()` (D246): the thread's alert, if set, is taken
    /// (`STATUS_ALERTED`, its APCs stay queued); otherwise its queued APCs,
    /// if any, run here. Either way without an alert it returns
    /// `STATUS_SUCCESS`, as native Windows does after running APCs (D248).
    pub(crate) fn test_alert(&self) -> GateResult {
        if self.in_process.is_none() {
            return status(NtStatus::NOT_SUPPORTED);
        }
        match self.take_thread_alert(true) {
            None => completion(Completion::Park),
            Some(true) => status(NtStatus::ALERTED),
            Some(false) => match self.deliver_user_apcs() {
                Ok(_) => status(NtStatus::SUCCESS),
                Err(end) => end,
            },
        }
    }

    /// Take the calling thread's `NtAlertThread` alert: `Some(true)` if it
    /// was set. With `check_served`, `None` if the NT layer no longer serves
    /// the thread, which then parks (D72). A thread with no NT thread
    /// object has none.
    fn take_thread_alert(&self, check_served: bool) -> Option<bool> {
        let (Some(gateway), Some(cur)) = (&self.in_process, threads::current()) else { return Some(false) };
        gateway.with_nt_layer(|nt| (!check_served || nt.serves(cur.ctx.tid)).then(|| nt.take_thread_alert(&cur.ctx)))
    }

    /// Run the calling thread's APCs, oldest first, until none is left,
    /// including those queued meanwhile. `Ok(true)` if any was taken; `Err`
    /// if one ended the thread or the process.
    pub(crate) fn deliver_user_apcs(&self) -> Result<bool, GateResult> {
        let (Some(gateway), Some(cur)) = (&self.in_process, threads::current()) else { return Ok(false) };
        let mut ran = false;
        loop {
            let Some(apc) = gateway.with_nt_layer(|nt| nt.next_user_apc(&cur.ctx)) else { return Ok(ran) };
            ran = true;
            match self.run_apc(&apc) {
                Ok(GuestReturn::Returned(_)) => {}
                Ok(GuestReturn::Exited(code)) => return Err(GateResult::Exit(code)),
                Ok(GuestReturn::ThreadExited(code)) => return Err(GateResult::ExitThread(code)),
                // Nesting past the bridge's limit (D52), or a context the
                // thread may no longer use: the APC is lost, visibly.
                Err(e) => self.log(&format!("user APC {:#x} not delivered: {e}", apc.routine)),
            }
        }
    }

    /// `routine(context, argument1, argument2)` on this thread's guest
    /// stack, through the callback bridge.
    fn run_apc(&self, apc: &UserApc) -> Result<GuestReturn, crate::RunError> {
        let callback = self
            .pinned_callback(apc.routine)
            .map_err(|status| crate::RunError::Status { what: "binding a user APC routine".into(), status })?;
        let frame = Win64CallFrame::new(&[apc.context, apc.argument1, apc.argument2])
            .map_err(|e| crate::RunError::Host { what: "a user APC frame", err: format!("{e:?}") })?;
        callback.invoke(&frame)
    }
}
