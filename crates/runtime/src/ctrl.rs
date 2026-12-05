//! Console control events' delivery (M9 Task 40 slice 5, D654 item 4).
//!
//! Windows has conhost create a remote thread at `kernel32!CtrlRoutine` in
//! each process an event reaches. minwine's runtime does the same in the
//! process itself: each process attached to a console runs one host
//! thread, the control watcher, that waits on the process's
//! pending-events word in the console record
//! ([`nt_layer::console::Console::take_events`]). kernelbase registers
//! its `CtrlRoutine` when it attaches (`MinwineConsole`
//! `ctrl_op::REGISTER_ROUTINE`, pinned like an APC routine); for each
//! event the watcher starts a new guest thread there, with the event as
//! its argument, through `NtCreateThreadEx`'s path. No guest thread waits
//! idle for events.
//!
//! - **Before the registration.** An event that comes before kernelbase
//!   registered (a process still loading its DLLs) waits for it, at most
//!   [`REGISTRATION_WAIT`]; then, or when no thread can be made, the
//!   runtime does what the default handler does: ends the process with
//!   `STATUS_CONTROL_C_EXIT`, but for a `CTRL_C_EVENT` while the
//!   `ConsoleFlags` ignore bit is set (D654 item 2).
//! - **`CTRL_CLOSE_EVENT`** (`SIGHUP`, D654 item 3): the process ends
//!   when the routine's thread returns, or after [`CLOSE_TIMEOUT`], as
//!   Windows ends a process after its close handler.

use std::sync::mpsc;
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

use guest_mem::{GuestMemoryExt, GuestPtr, field};
use nt_layer::console::{Console, events};
use nt_types::NtStatus;
use nt_types::RawCall;
use nt_types::abi::{Peb, RtlUserProcessParameters};
use nt_types::console::{ctrl_event, ctrl_op};

use crate::dispatch::{Runtime, lock};
use crate::vm::Host;

/// The longest an event waits for kernelbase's `CtrlRoutine` before the
/// default handling.
pub(crate) const REGISTRATION_WAIT: Duration = Duration::from_secs(2);
/// After `CTRL_CLOSE_EVENT` the process ends when its chain returns, or
/// after this (Windows' 5 s).
pub(crate) const CLOSE_TIMEOUT: Duration = Duration::from_secs(5);
/// The watcher's longest sleep with nothing pending, and while an event
/// waits for the registration.
const IDLE: Duration = Duration::from_secs(1);
const HOLDING: Duration = Duration::from_millis(50);

/// What makes a `CtrlRoutine` thread's host thread: the runtime, the job,
/// and what to run when the guest thread is done.
pub(crate) type SpawnEnded<H> = fn(
    Arc<Runtime<H>>,
    crate::spawn::ThreadJob,
    Box<dyn FnOnce() + Send>,
) -> std::io::Result<std::thread::JoinHandle<()>>;

/// The events in the order the watcher delivers those pending together.
const ORDER: [u32; 5] = [ctrl_event::C, ctrl_event::BREAK, ctrl_event::CLOSE, ctrl_event::LOGOFF, ctrl_event::SHUTDOWN];

impl<H: Host> Runtime<H> {
    /// Start the control watcher, for a process attached to a console.
    pub(crate) fn start_ctrl_watcher(self: &Arc<Self>) {
        let Some(c) = lock(&self.console).clone() else { return };
        let (weak, console) = (Arc::downgrade(self), Arc::downgrade(&c));
        let _ = std::thread::Builder::new().name("minwine-ctrl".into()).spawn(move || watch(weak, console));
    }

    /// `MinwineConsole`'s `REGISTER_ROUTINE` (D654 item 4): the routine
    /// must lie in a loaded image, which stays mapped from now on (as an
    /// APC routine, D250). Another operation, or a process without a
    /// console (the NT layer answers it), passes.
    pub(crate) fn pin_ctrl_routine(&self, call: &RawCall) -> Result<(), NtStatus> {
        if call.args[1] != u64::from(ctrl_op::REGISTER_ROUTINE) || lock(&self.console).is_none() || call.args[3] != 8 {
            return Ok(());
        }
        let mut b = [0u8; 8];
        self.mem.read(call.args[2], &mut b).map_err(|_| NtStatus::ACCESS_VIOLATION)?;
        match u64::from_le_bytes(b) {
            0 => Ok(()),
            entry => self.pin_routine(entry).map_err(|_| NtStatus::INVALID_PARAMETER),
        }
    }

    /// Deliver `event` to this process: a new thread at `CtrlRoutine`, or
    /// the default handling without one.
    pub(crate) fn deliver_ctrl(self: &Arc<Self>, console: &Console, event: u32) {
        self.deliver_ctrl_with(console, event, |rt, job, ended| crate::spawn::spawn_host_thread(rt, job, ended));
    }

    /// [`Runtime::deliver_ctrl`] with the host thread made by `spawn`,
    /// which runs `ended` once the guest thread is done (tests).
    pub(crate) fn deliver_ctrl_with(self: &Arc<Self>, console: &Console, event: u32, spawn: SpawnEnded<H>) {
        let entry = console.routine();
        let done = if entry == 0 { None } else { self.ctrl_thread_with(entry, event, spawn) };
        match done {
            None => self.ctrl_default(event),
            Some(done) if event == ctrl_event::CLOSE => {
                let _ = done.recv_timeout(CLOSE_TIMEOUT);
                self.process_exit(NtStatus::CONTROL_C_EXIT.to_raw());
            }
            Some(_) => {}
        }
    }

    /// A new guest thread at `entry` with `event`: a receiver that hears
    /// when it is done; `None` if it could not be made.
    pub(crate) fn ctrl_thread_with(&self, entry: u64, event: u32, spawn: SpawnEnded<H>) -> Option<mpsc::Receiver<()>> {
        let (tx, rx) = mpsc::channel();
        let ended: Box<dyn FnOnce() + Send> = Box::new(move || {
            let _ = tx.send(());
        });
        let made = self.start_host_thread_with(entry, u64::from(event), move |rt, job| spawn(rt, job, ended));
        made.ok().map(|()| rx)
    }

    /// What the default handler does (D654 item 1): the process ends with
    /// `STATUS_CONTROL_C_EXIT`, unless the event is `CTRL_C_EVENT` and the
    /// process ignores it.
    fn ctrl_default(&self, event: u32) {
        if event == ctrl_event::C && self.ignores_ctrl_c() {
            return;
        }
        self.process_exit(NtStatus::CONTROL_C_EXIT.to_raw());
    }

    /// Is bit 0 of the process parameters' `ConsoleFlags` set (D654 item
    /// 2)? False before the PEB is built.
    pub(crate) fn ignores_ctrl_c(&self) -> bool {
        let p = *lock(&self.peb);
        if p == 0 {
            return false;
        }
        let Ok(params) = self.mem.read_pod(field!(GuestPtr::<Peb>::new(p), Peb.process_parameters)) else {
            return false;
        };
        let params = GuestPtr::<RtlUserProcessParameters>::new(params);
        !params.is_null()
            && self
                .mem
                .read_pod(field!(params, RtlUserProcessParameters.console_flags))
                .is_ok_and(|f| f & RtlUserProcessParameters::CONSOLE_IGNORE_CTRL_C != 0)
    }
}

/// The control watcher: take the process's pending events and deliver
/// each, until the process leaves the console or the runtime goes.
fn watch<H: Host>(weak: Weak<Runtime<H>>, console: Weak<Console>) {
    // A new thread's stack and TEB, and the ignore bit, are guest memory,
    // which the host reads and writes through guarded copies (D92).
    let Ok(_alt) = sys::signals::install_fault_handlers() else { return };
    let mut held = 0u32;
    let mut since = Instant::now();
    loop {
        let Some(c) = console.upgrade() else { return };
        if c.is_detached() {
            return;
        }
        let got = c.take_events(if held != 0 { HOLDING } else { IDLE }) & events::MASK;
        if got != 0 && held == 0 {
            since = Instant::now();
        }
        held |= got;
        if held == 0 || c.is_detached() {
            continue;
        }
        // kernelbase registers at its attach; an event before it waits.
        if c.routine() == 0 && since.elapsed() < REGISTRATION_WAIT {
            continue;
        }
        let Some(rt) = weak.upgrade() else { return };
        for event in ORDER {
            if held & events::bit(event) != 0 {
                rt.deliver_ctrl(&c, event);
            }
        }
        held = 0;
    }
}

#[cfg(test)]
mod tests;
