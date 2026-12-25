//! Suspending, ending, and reading and changing the context of a thread
//! that runs (D1106).
//!
//! The suspend count, the exit code and what the request word of the
//! thread's [`ParkState`] asks for change together under the NT-layer lock.
//! Signalling the thread and waiting for its answer comes after, without it
//! ([`ControlOp`]): the thread may need the lock before it can answer.
//!
//! In the wait engine a suspended thread waits for nothing: its waits leave
//! their queues, so it takes no signal, and it gives up its completion
//! port's active slot, until it is resumed.

use std::sync::Arc;

use guest_mem::GuestPtr;
use nt_abi::{NtReply, Output};
use nt_types::NtStatus;
use nt_types::abi::Context;
use nt_types::layout::GUEST_END;
use sys::park::ParkState;

use super::{ThreadObject, exit_current};
use crate::NtLayer;
use crate::sync::Engine;

/// What a caller waits for from the thread `park`, without the NT-layer
/// lock.
#[derive(Debug)]
pub struct ControlOp {
    park: Arc<ParkState>,
    wanted: Wanted,
}

#[derive(Debug)]
pub(super) enum Wanted {
    /// Until the suspension holds; then this reply.
    Suspended(NtReply),
    /// Until the suspension of this thread and of these holds.
    AllSuspended(Vec<Arc<ParkState>>),
    /// Until the thread is certain to end.
    Killed,
    /// The parts `given.context_flags` of its registers.
    Context { out: GuestPtr<Context>, given: Box<Context> },
    /// Its registers changed to the parts `flags` of `given`.
    Change { given: Box<Context>, flags: u32 },
}

impl ControlOp {
    pub fn run(self) -> NtReply {
        let ControlOp { park, wanted } = self;
        // A thread that ended meanwhile, or has no registers now, answers
        // as one that has exited does.
        let r = match wanted {
            Wanted::Suspended(reply) => park.sync().map_err(|_| NtStatus::THREAD_IS_TERMINATING).map(|()| reply),
            Wanted::AllSuspended(rest) => {
                // One that ended meanwhile does not run either.
                for p in std::iter::once(&park).chain(&rest) {
                    let _ = p.sync();
                }
                Ok(NtReply::Status(NtStatus::SUCCESS))
            }
            Wanted::Killed => {
                let _ = park.sync();
                Ok(NtReply::Status(NtStatus::SUCCESS))
            }
            Wanted::Context { out, given } => park.capture().map_err(|_| NtStatus::UNSUCCESSFUL).map(|now| {
                let mut c = *given;
                c.copy_parts(&now, given.context_flags);
                c.context_flags = reported(given.context_flags, now.context_flags);
                NtReply::Out { status: NtStatus::SUCCESS, outputs: vec![Output::of(out, &c)] }
            }),
            Wanted::Change { given, flags } => {
                let gone = ended_for_set(flags);
                park.change(&given, flags).map_err(|_| gone).map(|()| NtReply::Status(NtStatus::SUCCESS))
            }
        };
        r.unwrap_or_else(NtReply::Status)
    }
}

/// `ContextFlags` as `NtGetContextThread` leaves them: a caller that set
/// `CONTEXT_EXCEPTION_REQUEST` learns whether the thread was in a system
/// call (`winnt.h`; CoreCLR reads this).
fn reported(asked: u32, now: u32) -> u32 {
    if asked & Context::EXCEPTION_REQUEST == 0 {
        return asked;
    }
    let answers = Context::EXCEPTION_REPORTING | Context::SERVICE_ACTIVE | Context::EXCEPTION_ACTIVE;
    asked & !answers | Context::EXCEPTION_REPORTING | now & Context::SERVICE_ACTIVE
}

/// What `NtSuspendThread` and the others come to under the NT-layer lock.
#[derive(Debug)]
pub enum Done {
    Reply(NtReply),
    /// Wait for the thread without the lock.
    Block(Box<ControlOp>),
}

impl Done {
    pub(super) fn wait(park: Arc<ParkState>, wanted: Wanted) -> Done {
        Done::Block(Box::new(ControlOp { park, wanted }))
    }

    /// Success once every thread of `parks` has stopped.
    pub(crate) fn all_suspended(mut parks: Vec<Arc<ParkState>>) -> Done {
        match parks.pop() {
            Some(park) => Done::wait(park, Wanted::AllSuspended(parks)),
            None => Done::Reply(NtReply::Status(NtStatus::SUCCESS)),
        }
    }
}

/// `done` as the dispatcher's: a reply, or the call to block in.
pub(crate) fn split(done: Result<Done, NtStatus>) -> Result<Result<NtReply, NtStatus>, Box<ControlOp>> {
    match done {
        Ok(Done::Reply(r)) => Ok(Ok(r)),
        Ok(Done::Block(op)) => Err(op),
        Err(e) => Ok(Err(e)),
    }
}

/// The thread's first suspension: the wait engine lets go of it, and it is
/// asked to stop. The calling thread stops as its call returns.
pub(super) fn suspend(e: &Engine, t: &ThreadObject, park: &ParkState, by_itself: bool) {
    e.suspend(t.tid);
    if by_itself { park.suspend_self() } else { park.suspend() }
}

/// The thread's last resume.
pub(super) fn resume(e: &Engine, t: &ThreadObject, park: &ParkState) {
    e.resume(t.tid);
    park.resume();
}

/// Ask the thread, which another ends, to end with `code`: a suspension
/// ends, and its waits, now and later, are cancelled, so that it leaves
/// host code. Its own host thread does the rest as it leaves
/// ([`finish_killed`]).
pub(super) fn kill(e: &Engine, t: &ThreadObject, park: &ParkState, code: u32) {
    e.resume(t.tid);
    park.kill(code);
    e.cancel(t.tid);
}

/// Thread `tid`, which another thread ended, has left guest code for good,
/// on its own host thread: it exits as one that calls `NtTerminateThread`
/// does. `None` if it or the process had exited before. The last thread ends
/// the process.
pub(crate) fn finish_killed(b: &mut NtLayer, tid: u32) -> Option<NtReply> {
    if b.exit_status().is_some() {
        return None;
    }
    let t = b.threads.live.get(&tid).cloned()?;
    let code = t.state().dying?;
    Some(exit_current(b, &t, code))
}

/// `NtSetContextThread` of the parts `flags` on a thread that has exited:
/// `STATUS_THREAD_IS_TERMINATING` from 32-bit code (native run 51756426351,
/// D1250). From 64-bit code it was not asked, and the status is the get's
/// (inferred).
pub(super) fn ended_for_set(flags: u32) -> NtStatus {
    if Context::is_x86(flags) { NtStatus::THREAD_IS_TERMINATING } else { NtStatus::UNSUCCESSFUL }
}

/// `NtSetContextThread` with registers no thread can go on with: RIP
/// outside the guest range, which the CPU or the host would refuse
/// [inferred: Windows refuses a kernel-mode address].
pub(super) fn bad_context(given: &Context, flags: u32) -> bool {
    flags & Context::CONTROL == Context::CONTROL && given.rip >= GUEST_END
}
