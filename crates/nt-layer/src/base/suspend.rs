//! Whole processes suspended and resumed, and the state change objects that
//! undo it (D1301).
//!
//! - Suspending this process suspends each of its threads, the calling one
//!   last. Another process is reached only while its first thread has not
//!   started: a host stop could catch it with the family's lock held, which
//!   every other member then waits for (`limit suspend-running-child`).
//! - A state change object keeps how many suspensions were made with it, and
//!   takes them back when its last handle goes (phnt's comments of
//!   `NtCreateProcessStateChange`). A process one holds is not in its threads'
//!   suspend counts (run 52106714478, D1417); of this process they are, here.

use std::sync::{Arc, Mutex, PoisonError};

use guest_mem::GuestPtr;
use nt_abi::{NtReply, ObjectAttributes};
use nt_types::sync::{process as pr, state_change, thread as th};
use nt_types::{Handle, NtStatus};

use super::{BaseObject, check_attributes, reply};
use crate::process::{ChildProcess, Proc};
use crate::threads::ThreadObject;
use crate::threads::control::Done;
use crate::{CallCtx, NtLayer, threads};

/// What a state change object acts on.
#[derive(Clone, Debug)]
enum Target {
    /// This process.
    Process,
    Thread(Arc<ThreadObject>),
    /// A child, or its first thread.
    Child(Arc<ChildProcess>),
}

impl Target {
    fn same(&self, other: &Target) -> bool {
        match (self, other) {
            (Target::Process, Target::Process) => true,
            (Target::Thread(a), Target::Thread(b)) => Arc::ptr_eq(a, b),
            (Target::Child(a), Target::Child(b)) => a.pid == b.pid,
            _ => false,
        }
    }
}

/// A process's or a thread's state change object.
#[derive(Debug)]
pub struct StateChange {
    pub process: bool,
    target: Target,
    /// The suspensions made with it that hold.
    held: Mutex<u32>,
}

fn process_target(b: &NtLayer, h: Handle) -> Result<Target, NtStatus> {
    Ok(match crate::process::process_of(b, h, pr::SUSPEND_RESUME)? {
        Proc::Current => Target::Process,
        Proc::Child(c) => Target::Child(c),
    })
}

fn thread_target(b: &NtLayer, ctx: &CallCtx, h: Handle) -> Result<Target, NtStatus> {
    match crate::process::child_thread(b, h, th::SUSPEND_RESUME)? {
        Some(c) => Ok(Target::Child(c)),
        None => threads::thread_of(b, ctx, h, th::SUSPEND_RESUME).map(Target::Thread),
    }
}

fn target_of(b: &NtLayer, ctx: &CallCtx, process: bool, h: Handle) -> Result<Target, NtStatus> {
    if process { process_target(b, h) } else { thread_target(b, ctx, h) }
}

/// Suspend `t`: what to wait for, if anything.
fn suspend(b: &NtLayer, ctx: &CallCtx, t: &Target) -> Result<Done, NtStatus> {
    let threads = match t {
        Target::Child(c) => {
            c.suspend()?;
            return Ok(Done::Reply(NtReply::Status(NtStatus::SUCCESS)));
        }
        Target::Thread(t) => vec![t.clone()],
        Target::Process => {
            // The calling thread is the last: it stops as the call returns.
            let mut all = b.threads.all();
            all.sort_by_key(|t| t.tid == ctx.tid);
            all
        }
    };
    let mut parks = Vec::new();
    for (i, thread) in threads.iter().enumerate() {
        match threads::suspend_one(b, ctx.tid, thread) {
            Ok((_, park)) => parks.extend(park),
            // One that ends does not run again.
            Err(NtStatus::THREAD_IS_TERMINATING) if matches!(t, Target::Process) => {}
            Err(e) => {
                threads[..i].iter().for_each(|t| {
                    threads::resume_one(b, t);
                });
                return Err(e);
            }
        }
    }
    Ok(Done::all_suspended(parks))
}

fn resume(b: &NtLayer, t: &Target) -> Result<(), NtStatus> {
    match t {
        Target::Child(c) => c.resume().map(|_| ()),
        Target::Thread(t) => {
            threads::resume_one(b, t);
            Ok(())
        }
        Target::Process => {
            b.threads.all().iter().for_each(|t| {
                threads::resume_one(b, t);
            });
            Ok(())
        }
    }
}

/// Suspend the target of `s`, as its object does.
fn hold(b: &NtLayer, ctx: &CallCtx, s: &StateChange) -> Result<Done, NtStatus> {
    match &s.target {
        Target::Child(c) if s.process => c.freeze().map(|()| Done::Reply(NtReply::Status(NtStatus::SUCCESS))),
        t => suspend(b, ctx, t),
    }
}

/// Take one [`hold`] back.
fn release(b: &NtLayer, s: &StateChange) -> Result<(), NtStatus> {
    match &s.target {
        Target::Child(c) if s.process => {
            c.thaw();
            Ok(())
        }
        t => resume(b, t),
    }
}

/// `NtSuspendProcess` and `NtResumeProcess`.
pub(super) fn process(b: &NtLayer, ctx: &CallCtx, h: Handle, up: bool) -> Result<Done, NtStatus> {
    let t = process_target(b, h)?;
    if up { resume(b, &t).map(|()| Done::Reply(NtReply::Status(NtStatus::SUCCESS))) } else { suspend(b, ctx, &t) }
}

/// `NtCreateProcessStateChange` and `NtCreateThreadStateChange`. The object
/// has no name: one given is refused (inferred).
pub(super) fn create(
    b: &mut NtLayer,
    ctx: &CallCtx,
    process: bool,
    handle_out: GuestPtr<Handle>,
    access: u32,
    object: Option<&ObjectAttributes>,
    target: Handle,
) -> Result<NtReply, NtStatus> {
    let attributes = object.map_or(0, |o| o.attributes);
    check_attributes(attributes)?;
    if object.is_some_and(|o| o.name.as_ref().is_some_and(|n| !n.is_empty())) {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    let target = target_of(b, ctx, process, target)?;
    let object = Arc::new(BaseObject::StateChange(StateChange { process, target, held: Mutex::new(0) }));
    reply(b, NtStatus::SUCCESS, object, access, attributes, handle_out)
}

/// `NtChangeProcessState` and `NtChangeThreadState`. The target must be the
/// object's, and only a suspension of this object is resumed with it. An
/// action there is not does nothing to a thread, without an error (both run
/// 51923981536, D1401), and is `STATUS_INVALID_INFO_CLASS` for a process (run
/// 52106714478, D1417).
pub(super) fn change(
    b: &NtLayer,
    ctx: &CallCtx,
    process: bool,
    h: Handle,
    target: Handle,
    action: u32,
) -> Result<Done, NtStatus> {
    let e = b.handles.get(h)?;
    let object = match &e.object {
        crate::Object::Base(o) => o.clone(),
        _ => return Err(NtStatus::OBJECT_TYPE_MISMATCH),
    };
    let BaseObject::StateChange(s) = &*object else { return Err(NtStatus::OBJECT_TYPE_MISMATCH) };
    if s.process != process {
        return Err(NtStatus::OBJECT_TYPE_MISMATCH);
    }
    if e.access.0 & state_change::CHANGE_STATE == 0 {
        return Err(NtStatus::ACCESS_DENIED);
    }
    if !target_of(b, ctx, process, target)?.same(&s.target) {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    let mut held = s.held.lock().unwrap_or_else(PoisonError::into_inner);
    match action {
        state_change::SUSPEND => {
            let done = hold(b, ctx, s)?;
            *held += 1;
            Ok(done)
        }
        state_change::RESUME if *held == 0 => Err(NtStatus::INVALID_PARAMETER),
        state_change::RESUME => {
            release(b, s)?;
            *held -= 1;
            Ok(Done::Reply(NtReply::Status(NtStatus::SUCCESS)))
        }
        _ if process => Err(NtStatus::INVALID_INFO_CLASS),
        _ => Ok(Done::Reply(NtReply::Status(NtStatus::SUCCESS))),
    }
}

/// The last handle of `s` went: its suspensions end.
pub(crate) fn closing(b: &NtLayer, s: &StateChange) {
    let held = std::mem::take(&mut *s.held.lock().unwrap_or_else(PoisonError::into_inner));
    for _ in 0..held {
        // A child that has ended has nothing to resume.
        let _ = release(b, s);
    }
}
