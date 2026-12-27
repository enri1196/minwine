//! User APCs (M9 Task 07, D245): `NtQueueApcThread` and delivery.
//!
//! An APC is queued on its target Windows thread in the NT layer
//! ([`nt_layer::threads::UserApc`]). Only that thread runs it, at a
//! delivery point: an alertable NT wait it ended, an alertable
//! `NtDelayExecution`, `NtTestAlert`, or the thread's start. One APC at a
//! time, oldest first, until none is left.
//!
//! At a wait, a delay or `NtTestAlert` the runtime does not call the
//! routine (D249): the gate call ends with `STATUS_USER_APC` (or
//! `STATUS_SUCCESS` for `NtTestAlert`) and the APCs still queued, and
//! ntdll takes them one by one with `MinwineNextUserApc` and calls them in
//! guest code. Only guest frames then lie between an APC and the code that
//! made the wait, so an exception the APC does not handle reaches a handler
//! around the wait, as on Windows. At the thread's start, where no guest
//! frame exists yet, the runtime runs them through the callback bridge
//! (D232).
//!
//! The thread's `NtAlertThread` alert (D246) is taken before any APC: an
//! alertable wait it ended, and `NtTestAlert`, return `STATUS_ALERTED` and
//! leave the APCs queued for the next delivery point. `NtTestAlert` that
//! finds no alert returns `STATUS_SUCCESS`, as on native Windows (D248).

use std::cell::Cell;

use gateway::Completion;
use guest_mem::{GuestMemoryExt, GuestPtr};
use nt_abi::local::ApcFrame;
use nt_layer::threads::UserApc;
use nt_types::abi::UserApcRecord;
use nt_types::{Handle, NtStatus};
use sys::entry::{GuestReturn, Win64CallFrame};
use sys::gate::GateResult;

use crate::Runtime;
use crate::dispatch::{completion, lock, status};
use crate::modules::LoadedModule;
use crate::threads;
use crate::vm::Host;

thread_local! {
    /// The APC dispatch frames of this guest thread that are on its stack
    /// (D252): ntdll enters one per delivery loop and leaves it when the loop
    /// ends, or in the unwind handler when an unwind ends it. A frame still
    /// counted when an exception ends the process was not unwound.
    static APC_FRAMES: Cell<u32> = const { Cell::new(0) };
}

/// Does the image `m` hold `entry`?
fn holds(m: &LoadedModule, entry: u64) -> bool {
    !m.synthetic && entry >= m.base && entry - m.base < m.size
}

impl<H: Host> Runtime<H> {
    /// `NtQueueApcThread(ThreadHandle, ApcRoutine, ApcArgument1,
    /// ApcArgument2, ApcArgument3)`.
    pub(crate) fn queue_apc(&self, thread: Handle, routine: u64, arguments: [u64; 3]) -> GateResult {
        self.queue_apc_from(thread, routine, arguments, None)
    }

    /// [`Self::queue_apc`], the APC a reserve object's when `source` is that
    /// one's (D1301).
    fn queue_apc_from(&self, thread: Handle, routine: u64, arguments: [u64; 3], source: Option<u64>) -> GateResult {
        let Some(gateway) = &self.in_process else { return status(NtStatus::NOT_SUPPORTED) };
        if let Err(s) = self.pin_routine(routine) {
            return status(s);
        }
        let (_, ctx) = self.gateway();
        let apc = UserApc { routine, context: arguments[0], argument1: arguments[1], argument2: arguments[2] };
        let r = gateway.with_nt_layer(|nt| {
            nt.serves(ctx.tid).then(|| match source {
                None => nt.queue_user_apc(&ctx, thread, apc),
                Some(source) => nt.queue_reserved_apc(&ctx, thread, source, apc),
            })
        });
        match r {
            None => completion(Completion::Park),
            Some(Ok(())) => status(NtStatus::SUCCESS),
            Some(Err(s)) => status(s),
        }
    }

    /// `NtQueueApcThreadEx` (D349): the thread's checks, then the reserve
    /// handle's (NULL, or a reserve object, D1301), then `NtQueueApcThread`'s.
    pub(crate) fn queue_apc_ex(&self, thread: Handle, reserve: u64, routine: u64, arguments: [u64; 3]) -> GateResult {
        let Some(gateway) = &self.in_process else { return status(NtStatus::NOT_SUPPORTED) };
        let (_, ctx) = self.gateway();
        let r = gateway.with_nt_layer(|nt| nt.serves(ctx.tid).then(|| nt.check_apc_reserve(&ctx, thread, reserve)));
        match r {
            None => completion(Completion::Park),
            Some(Err(s)) => status(s),
            Some(Ok(source)) => self.queue_apc_from(thread, routine, arguments, source),
        }
    }

    /// The routine of a queued APC must lie in a loaded PE image, which
    /// stays mapped from now on: pinned for the process's lifetime, as a
    /// callback registration pins it (D232). Code outside every image needs
    /// an owned-code lease no task provides yet: `STATUS_NOT_SUPPORTED`.
    pub(crate) fn pin_routine(&self, routine: u64) -> Result<(), NtStatus> {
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
    /// otherwise `STATUS_USER_APC` if APCs are queued, which ntdll then
    /// takes and calls (D249), or `STATUS_ALERTED` if none is.
    pub(crate) fn alerted(&self) -> GateResult {
        if self.take_thread_alert(false) == Some(true) {
            return status(NtStatus::ALERTED);
        }
        let (Some(gateway), Some(cur)) = (&self.in_process, threads::current()) else {
            return status(NtStatus::ALERTED);
        };
        // The "APCs queued" mark is set and cleared with the queue, under
        // the thread's state lock (D247).
        if gateway.with_nt_layer(|nt| nt.engine().has_user_apcs(cur.ctx.tid)) {
            status(NtStatus::USER_APC)
        } else {
            // An NtAlertResumeThread alert, after the APCs (D349, apc-ex
            // probe run r2 self-apc-and-alert).
            gateway.with_nt_layer(|nt| nt.take_kernel_alert(&cur.ctx));
            status(NtStatus::ALERTED)
        }
    }

    /// `NtTestAlert()` (D246): the thread's alert, if set, is taken
    /// (`STATUS_ALERTED`, its APCs stay queued); otherwise
    /// `STATUS_SUCCESS`, as native Windows returns after running the APCs
    /// (D248), which ntdll then takes and calls (D249).
    pub(crate) fn test_alert(&self) -> GateResult {
        if self.in_process.is_none() {
            return status(NtStatus::NOT_SUPPORTED);
        }
        match self.take_thread_alert(true) {
            None => completion(Completion::Park),
            Some(true) => status(NtStatus::ALERTED),
            Some(false) => status(NtStatus::SUCCESS),
        }
    }

    /// `MinwineNextUserApc(Apc)` (D249): take the calling thread's oldest
    /// user APC and write it to the 32-byte record at `apc` (routine, then
    /// its three arguments) for ntdll to call; `STATUS_NO_MORE_ENTRIES` when
    /// none is queued. The record is checked writable before anything is
    /// taken, so a bad pointer loses no APC.
    pub(crate) fn next_user_apc(&self, apc: GuestPtr<UserApcRecord>) -> GateResult {
        let Some(gateway) = &self.in_process else { return status(NtStatus::NOT_SUPPORTED) };
        if let Err(e) = self.mem.write_pod(apc, &UserApcRecord::default()) {
            return status(e.into());
        }
        let Some(cur) = threads::current() else { return status(NtStatus::NO_MORE_ENTRIES) };
        let next = gateway.with_nt_layer(|nt| nt.serves(cur.ctx.tid).then(|| nt.next_user_apc(&cur.ctx)));
        let a = match next {
            None => return completion(Completion::Park),
            Some(None) => return status(NtStatus::NO_MORE_ENTRIES),
            Some(Some(a)) => a,
        };
        let record =
            UserApcRecord { routine: a.routine, context: a.context, argument1: a.argument1, argument2: a.argument2 };
        match self.mem.write_pod(apc, &record) {
            Ok(()) => status(NtStatus::SUCCESS),
            // Unmapped by another thread since the check: the APC is lost,
            // visibly.
            Err(e) => {
                self.log(&format!("user APC {:#x} not delivered: its record is no longer writable", a.routine));
                status(e.into())
            }
        }
    }

    /// `MinwineUserApcFrame(Action)` (D252): enter or leave an APC dispatch
    /// frame of the calling thread, or ask whether one is on its stack
    /// (`STATUS_SUCCESS`, else `STATUS_NO_MORE_ENTRIES`). The count belongs
    /// to the host thread that runs the guest thread.
    pub(crate) fn user_apc_frame(&self, action: ApcFrame) -> GateResult {
        APC_FRAMES.with(|frames| match action {
            ApcFrame::Enter => {
                frames.set(frames.get().saturating_add(1));
                status(NtStatus::SUCCESS)
            }
            ApcFrame::Leave => {
                frames.set(frames.get().saturating_sub(1));
                status(NtStatus::SUCCESS)
            }
            ApcFrame::Query if frames.get() > 0 => status(NtStatus::SUCCESS),
            ApcFrame::Query => status(NtStatus::NO_MORE_ENTRIES),
        })
    }

    /// Take the calling thread's `NtAlertThread` alert: `Some(true)` if it
    /// was set. With `check_served`, `None` if the NT layer no longer serves
    /// the thread, which then parks (D72). A thread with no NT thread
    /// object has none.
    fn take_thread_alert(&self, check_served: bool) -> Option<bool> {
        let (Some(gateway), Some(cur)) = (&self.in_process, threads::current()) else { return Some(false) };
        gateway.with_nt_layer(|nt| (!check_served || nt.serves(cur.ctx.tid)).then(|| nt.take_thread_alert(&cur.ctx)))
    }

    /// At the thread's start (D245): run the calling thread's APCs through
    /// the callback bridge, oldest first, until none is left, including
    /// those queued meanwhile. `Ok(true)` if any was taken; `Err` if one
    /// ended the thread or the process.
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
