//! What a debugger does to the threads of its debuggees (D1326): the
//! ordinary thread calls, sent to the debuggee ([`super::serve`]). A thread
//! that has ended answers here, from what was reported of it.

use std::sync::Arc;

use guest_mem::{GuestPtr, to_bytes};
use nt_abi::base::BaseRequest;
use nt_abi::debug::DebugRequest;
use nt_abi::{NtReply, NtRequest, Output};
use nt_types::abi::{ClientId, Context, Context32, Plain, ThreadBasicInformation};
use nt_types::file::{OBJ_INHERIT, OBJ_VALID_ATTRIBUTES};
use nt_types::sync::{process as pr, thread as th};
use nt_types::{Handle, NtStatus};

use super::link::{Link, RemoteThread};
use super::wire::{Message, op, text};
use super::{DebugFinish, DebugOp};
use crate::base::BaseObject;
use crate::process::{Proc, process_of};
use crate::waits::new_entry;
use crate::{Blocking, Finish, Handled, NtLayer, Object, Unblocked};

/// What the debuggee's answer becomes.
#[derive(Debug)]
enum Then {
    /// The status.
    Status,
    /// The previous suspend count, one more for a suspended thread that an
    /// event holds too (native run 52106714478, D1417).
    Previous(Option<GuestPtr<u32>>, bool),
    Context(GuestPtr<Context>),
    /// A `WOW64_CONTEXT`.
    Context32(GuestPtr<u8>, Option<GuestPtr<u32>>),
    Query(GuestPtr<u8>, Option<GuestPtr<u32>>),
    /// A handle to a thread: the one named, or the first after another.
    Open(Wanted),
}

#[derive(Debug)]
struct Wanted {
    tid: u32,
    /// The first thread after `tid`.
    next: bool,
    access: u32,
    attributes: u32,
    handle_out: GuestPtr<Handle>,
}

/// A thread call of a debugger.
#[derive(Debug)]
pub struct ThreadOp {
    link: Arc<Link>,
    message: Message,
    then: Then,
}

/// A thread of a debuggee to be given a handle to.
#[derive(Debug)]
pub struct Found {
    thread: Arc<RemoteThread>,
    wanted: Wanted,
}

impl ThreadOp {
    pub(super) fn run(self) -> Unblocked {
        let m = match self.link.ask(&self.message) {
            Ok(m) => m,
            Err(s) => return Unblocked::Reply(NtReply::Status(s)),
        };
        let status = m.status();
        let out = |outputs| NtReply::Out { status, outputs };
        Unblocked::Reply(match self.then {
            // The needed length comes with an error too.
            Then::Query(buffer, length) => {
                let mut outputs = Vec::new();
                if !m.data.is_empty() {
                    outputs.push(Output::new(buffer.addr(), m.data));
                }
                if let Some(rl) = length.filter(|_| !status.is_error() || m.args[0] != 0) {
                    outputs.push(Output::u32(rl, m.args[0] as u32));
                }
                out(outputs)
            }
            _ if status.is_error() => NtReply::Status(status),
            Then::Status => NtReply::Status(status),
            Then::Previous(p, held) => {
                let count = m.args[0] as u32;
                let count = count + u32::from(held && count != 0);
                out(p.map(|p| Output::u32(p, count)).into_iter().collect())
            }
            Then::Context(p) => out(vec![Output::new(p.addr(), m.data)]),
            Then::Context32(p, length) => {
                let c = Context32::from_wide(&Context::read_from(&m.data).unwrap_or_default());
                let mut outputs = vec![Output::new(p.addr(), to_bytes(&c))];
                outputs.extend(length.map(|l| Output::u32(l, Context32::SIZE as u32)));
                out(outputs)
            }
            Then::Open(wanted) => {
                let mut tids = m.data.as_chunks::<4>().0.iter().map(|&t| u32::from_le_bytes(t));
                let found =
                    if wanted.next { tids.filter(|&t| t > wanted.tid).min() } else { tids.find(|&t| t == wanted.tid) };
                let missing = if wanted.next { NtStatus::NO_MORE_ENTRIES } else { NtStatus::INVALID_CID };
                match found.ok_or(missing).and_then(|t| self.link.thread(t)) {
                    Ok(thread) => {
                        return Unblocked::Finish(Finish::Debug(DebugFinish::Thread(Found { thread, wanted })));
                    }
                    Err(s) => NtReply::Status(s),
                }
            }
        })
    }
}

impl Found {
    pub(super) fn insert(self, b: &mut NtLayer) -> Result<NtReply, NtStatus> {
        let Found { thread, wanted } = self;
        let object = Object::Base(Arc::new(BaseObject::RemoteThread(thread)));
        let handle = b.handles.insert_entry(new_entry(object, wanted.access, wanted.attributes))?;
        Ok(NtReply::Handle { status: NtStatus::SUCCESS, handle, handle_out: wanted.handle_out, extra: Vec::new() })
    }
}

/// The thread of a debuggee behind `h` with `needed` access, if it is one:
/// one an event or an open gave, or the first thread of a child that runs.
fn remote(b: &NtLayer, h: Handle, needed: u32) -> Result<Option<Arc<RemoteThread>>, NtStatus> {
    if h.is_pseudo() {
        return Ok(None);
    }
    let Ok(e) = b.handles.get(h) else { return Ok(None) };
    let t = match &e.object {
        Object::Base(o) => match &**o {
            BaseObject::RemoteThread(t) => t.clone(),
            _ => return Ok(None),
        },
        Object::ChildThread(c) if c.resumed() => match b.debuggee(c.pid) {
            Some(l) => l.thread(c.tid)?,
            None => return Ok(None),
        },
        _ => return Ok(None),
    };
    if th::with_implied(e.access.0) & needed != needed {
        return Err(NtStatus::ACCESS_DENIED);
    }
    Ok(Some(t))
}

fn block(link: Arc<Link>, message: Message, then: Then) -> Handled {
    Handled::Block(Blocking::Debug(Box::new(DebugOp::Thread(ThreadOp { link, message, then }))))
}

/// The thread call `r`, if it is about a thread of a debuggee.
pub(crate) fn intercept(b: &NtLayer, r: &NtRequest) -> Option<Handled> {
    let made = match r {
        NtRequest::TerminateThread { thread, .. }
        | NtRequest::SuspendResume { thread, .. }
        | NtRequest::GetContextThread { thread, .. }
        | NtRequest::SetContextThread { thread, .. }
        | NtRequest::QueryInformationThread { thread, .. }
        | NtRequest::SetInformationThread { thread, .. }
        | NtRequest::Debug(DebugRequest::GetContext32 { thread, .. } | DebugRequest::SetContext32 { thread, .. }) => {
            thread_call(b, *thread, r)
        }
        NtRequest::GetNextThread { process, thread, access, attributes, flags, handle_out } if !process.is_pseudo() => {
            next_thread(b, *process, *thread, *access, *attributes, *flags, *handle_out)
        }
        NtRequest::Base(BaseRequest::SuspendProcess { process, resume }) if !process.is_pseudo() => {
            suspend_process(b, *process, *resume)
        }
        _ => return None,
    };
    match made {
        Ok(h) => h,
        Err(s) => Some(Handled::Reply(NtReply::Status(s))),
    }
}

fn thread_call(b: &NtLayer, h: Handle, r: &NtRequest) -> Result<Option<Handled>, NtStatus> {
    let needed = match r {
        NtRequest::TerminateThread { .. } => th::TERMINATE,
        NtRequest::SuspendResume { resume: false, .. } => th::SUSPEND_RESUME,
        NtRequest::SuspendResume { .. } => match remote(b, h, th::RESUME) {
            Err(NtStatus::ACCESS_DENIED) => th::SUSPEND_RESUME,
            _ => th::RESUME,
        },
        NtRequest::GetContextThread { .. } => th::GET_CONTEXT,
        NtRequest::SetContextThread { .. } => th::SET_CONTEXT,
        NtRequest::Debug(DebugRequest::GetContext32 { .. }) => th::GET_CONTEXT,
        NtRequest::Debug(DebugRequest::SetContext32 { .. }) => th::SET_CONTEXT,
        NtRequest::SetInformationThread { class: th::NAME_INFORMATION | th::SELECTED_CPU_SETS, .. } => {
            th::SET_LIMITED_INFORMATION
        }
        NtRequest::SetInformationThread { .. } => th::SET_INFORMATION,
        NtRequest::QueryInformationThread {
            class:
                th::QUERY_SET_WIN32_START_ADDRESS
                | th::PAGE_PRIORITY
                | th::DYNAMIC_CODE_POLICY
                | th::HIDE_FROM_DEBUGGER_CLASS,
            ..
        } => th::QUERY_INFORMATION,
        _ => th::QUERY_LIMITED_INFORMATION,
    };
    let Some(t) = remote(b, h, needed)? else { return Ok(None) };
    if let Some(code) = t.exit_code() {
        return ended(&t, code, r).map(|r| Some(Handled::Reply(r)));
    }
    let link = t.link()?;
    let ask = |op, args: &[u64]| Message::new(op, t.tid, args);
    let (message, then) = match r {
        NtRequest::TerminateThread { exit_status, .. } => {
            (ask(op::TERMINATE_THREAD, &[u64::from(*exit_status)]), Then::Status)
        }
        NtRequest::SuspendResume { resume, previous, .. } => {
            let held = *resume && b.event_pending(t.pid);
            (ask(if *resume { op::RESUME_THREAD } else { op::SUSPEND_THREAD }, &[]), Then::Previous(*previous, held))
        }
        NtRequest::GetContextThread { context, given, .. } => {
            (ask(op::GET_CONTEXT, &[]).with(to_bytes(&**given)), Then::Context(*context))
        }
        NtRequest::SetContextThread { given, .. } => (ask(op::SET_CONTEXT, &[]).with(to_bytes(&**given)), Then::Status),
        // Only a 32-bit thread has one.
        NtRequest::Debug(_) if !link.wow64() => return Err(NtStatus::INVALID_PARAMETER),
        NtRequest::Debug(DebugRequest::GetContext32 { out, given, return_length, .. }) => {
            let given = to_bytes(&given.to_wide());
            (ask(op::GET_CONTEXT, &[]).with(given), Then::Context32(*out, *return_length))
        }
        NtRequest::Debug(DebugRequest::SetContext32 { given, .. }) => {
            (ask(op::SET_CONTEXT, &[]).with(to_bytes(&given.to_wide())), Then::Status)
        }
        NtRequest::QueryInformationThread { class, buffer, length, return_length, .. } => {
            let args = [u64::from(*class), u64::from(*length), buffer.addr()];
            (ask(op::QUERY_THREAD, &args), Then::Query(*buffer, *return_length))
        }
        NtRequest::SetInformationThread { class, data, name, .. } => {
            // A token's handle means nothing to the debuggee, and the cell of
            // `TlsFree` is the calling thread's.
            if matches!(*class, th::IMPERSONATION_TOKEN | th::ZERO_TLS_CELL) {
                return Err(NtStatus::NOT_SUPPORTED);
            }
            let bytes = name.as_ref().map_or_else(|| data.clone(), |n| text(n));
            (ask(op::SET_THREAD, &[u64::from(*class)]).with(bytes), Then::Status)
        }
        _ => return Ok(None),
    };
    Ok(Some(block(link, message, then)))
}

/// A thread call on a thread that has ended with `code`.
fn ended(t: &RemoteThread, code: u32, r: &NtRequest) -> Result<NtReply, NtStatus> {
    match r {
        NtRequest::QueryInformationThread { class: th::BASIC_INFORMATION, buffer, length, return_length, .. } => {
            if *length as usize != ThreadBasicInformation::SIZE {
                return Err(NtStatus::INFO_LENGTH_MISMATCH);
            }
            let data = to_bytes(&ThreadBasicInformation {
                exit_status: code,
                client_id: ClientId { unique_process: u64::from(t.pid), unique_thread: u64::from(t.tid) },
                ..Default::default()
            });
            let mut outputs = vec![Output::new(buffer.addr(), data)];
            outputs.extend(return_length.map(|l| Output::u32(l, ThreadBasicInformation::SIZE as u32)));
            Ok(NtReply::Out { status: NtStatus::SUCCESS, outputs })
        }
        NtRequest::SuspendResume { resume: true, previous, .. } => {
            let outputs = previous.map(|p| Output::u32(p, 0)).into_iter().collect();
            Ok(NtReply::Out { status: NtStatus::SUCCESS, outputs })
        }
        NtRequest::GetContextThread { .. } | NtRequest::SetContextThread { .. } | NtRequest::Debug(_) => {
            Err(NtStatus::UNSUCCESSFUL)
        }
        _ => Err(NtStatus::THREAD_IS_TERMINATING),
    }
}

/// `NtOpenThread` of thread `tid` of another process, `pid`, or with only the
/// thread's id (`OpenThread`), which is unique in the prefix: `None` if this
/// process does not debug it.
pub(crate) fn open_thread(
    b: &NtLayer,
    pid: u64,
    tid: u64,
    access: u32,
    attributes: u32,
    handle_out: GuestPtr<Handle>,
) -> Option<Handled> {
    let tid = u32::try_from(tid).ok()?;
    let link = match u32::try_from(pid).ok()? {
        0 if b.threads.find(tid).is_some() => return None,
        0 => b.debuggees().find(|l| l.knows(tid))?,
        pid => b.debuggee(pid)?,
    };
    let access = th::with_implied(th::MAPPING.map(access));
    let wanted = Wanted { tid, next: false, access, attributes: attributes & OBJ_INHERIT, handle_out };
    Some(block(link, Message::new(op::THREADS, 0, &[]), Then::Open(wanted)))
}

/// `NtGetNextThread` of a debuggee.
fn next_thread(
    b: &NtLayer,
    process: Handle,
    thread: Handle,
    access: u32,
    attributes: u32,
    flags: u32,
    handle_out: GuestPtr<Handle>,
) -> Result<Option<Handled>, NtStatus> {
    let Ok(Proc::Child(c)) = process_of(b, process, pr::QUERY_INFORMATION) else { return Ok(None) };
    let Some(link) = b.debuggee(c.pid) else { return Ok(None) };
    if flags != 0 || attributes & !OBJ_VALID_ATTRIBUTES != 0 {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    let tid = match thread {
        Handle::NULL => 0,
        h => match remote(b, h, 0)? {
            Some(t) if t.pid == c.pid => t.tid,
            _ => return Err(NtStatus::INVALID_PARAMETER),
        },
    };
    let access = th::with_implied(th::MAPPING.map(access));
    if access == 0 {
        return Err(NtStatus::NO_MORE_ENTRIES);
    }
    let wanted = Wanted { tid, next: true, access, attributes, handle_out };
    Ok(Some(block(link, Message::new(op::THREADS, 0, &[]), Then::Open(wanted))))
}

/// `NtSuspendProcess` and `NtResumeProcess` of a debuggee that runs.
fn suspend_process(b: &NtLayer, process: Handle, resume: bool) -> Result<Option<Handled>, NtStatus> {
    let Proc::Child(c) = process_of(b, process, pr::SUSPEND_RESUME)? else { return Ok(None) };
    let Some(link) = b.debuggee(c.pid).filter(|_| c.resumed()) else { return Ok(None) };
    let op = if resume { op::RESUME_PROCESS } else { op::SUSPEND_PROCESS };
    Ok(Some(block(link, Message::new(op, 0, &[]), Then::Status)))
}
