//! What a debugger asks of its debuggee's threads (D1326), done in the
//! debuggee as for a caller of its own that has every right to them.

use std::sync::Arc;

use guest_mem::GuestPtr;
use nt_abi::base::BaseRequest;
use nt_abi::{NtReply, NtRequest};
use nt_types::abi::{Context, Plain};
use nt_types::sync::thread as th;
use nt_types::{Handle, NtStatus};

use super::wire::{Message, op, units};
use crate::classes::{self, Place};
use crate::waits::new_entry;
use crate::{CallCtx, Handled, NtLayer, Object};

/// Where a request's outputs would go: told apart by their addresses.
const OUT: u64 = 0x10;
const LENGTH: u64 = 0x20;

impl NtLayer {
    /// Do what the thread request `m` asks. What blocks is to be run without
    /// the lock, and [`answer`] makes either the answer. `None`: another
    /// kind of request.
    pub fn debug_request(&mut self, m: &Message) -> Option<Result<Handled, NtStatus>> {
        // No thread of this process: a suspension is by another.
        let ctx = CallCtx { pid: self.process_id as u32, tid: 0 };
        match m.op {
            op::THREADS => {
                let tids: Vec<u8> = self.threads.all().iter().flat_map(|t| t.tid.to_le_bytes()).collect();
                let outputs = vec![nt_abi::Output::new(OUT, tids)];
                return Some(Ok(Handled::Reply(NtReply::Out { status: NtStatus::SUCCESS, outputs })));
            }
            op::SUSPEND_PROCESS | op::RESUME_PROCESS => {
                let (process, resume) = (Handle::CURRENT_PROCESS, m.op == op::RESUME_PROCESS);
                let r = NtRequest::Base(BaseRequest::SuspendProcess { process, resume });
                return Some(Ok(self.dispatch(&ctx, r)));
            }
            op::SUSPEND_THREAD..=op::SET_THREAD => {}
            _ => return None,
        }
        Some(self.thread_request(&ctx, m))
    }

    fn thread_request(&mut self, ctx: &CallCtx, m: &Message) -> Result<Handled, NtStatus> {
        let t = self.threads.find(m.tid).ok_or(NtStatus::THREAD_IS_TERMINATING)?;
        // The call wants a handle: one for as long as it is looked at.
        let entry = new_entry(Object::Thread(Arc::clone(&t)), th::ALL_ACCESS, 0);
        let thread = self.handles.insert_entry(entry)?;
        let previous = Some(GuestPtr::new(OUT));
        let context = || Context::read_from(&m.data).map(Box::new).ok_or(NtStatus::INVALID_PARAMETER);
        let class = m.args[0] as u32;
        let request = match m.op {
            op::SUSPEND_THREAD | op::RESUME_THREAD => {
                Ok(NtRequest::SuspendResume { thread, resume: m.op == op::RESUME_THREAD, previous })
            }
            op::TERMINATE_THREAD => Ok(NtRequest::TerminateThread { thread, exit_status: m.args[0] as u32 }),
            op::GET_CONTEXT => {
                context().map(|given| NtRequest::GetContextThread { thread, context: GuestPtr::new(OUT), given })
            }
            op::SET_CONTEXT => context().map(|given| NtRequest::SetContextThread { thread, given }),
            op::QUERY_THREAD => Ok(NtRequest::QueryInformationThread {
                thread,
                class,
                buffer: GuestPtr::new(m.args[2]),
                length: m.args[1] as u32,
                return_length: None,
            }),
            _ => {
                let name = (class == th::NAME_INFORMATION).then(|| units(&m.data));
                let data = if name.is_some() { vec![0; 16] } else { m.data.clone() };
                Ok(NtRequest::SetInformationThread { thread, class, data, name })
            }
        };
        // A query's own path, for the length it needs.
        let done = match request {
            Ok(NtRequest::QueryInformationThread { buffer, length, .. }) => {
                let place = Place { buffer: buffer.addr(), length, return_length: None };
                classes::thread_data(self, ctx, thread, class, place).map(|d| {
                    let needed = d.told.unwrap_or(0);
                    let outputs =
                        vec![nt_abi::Output::new(OUT, d.bytes), nt_abi::Output::u32(GuestPtr::new(LENGTH), needed)];
                    Handled::Reply(NtReply::Out { status: d.status, outputs })
                })
            }
            Ok(r) => Ok(self.dispatch(ctx, r)),
            Err(s) => Err(s),
        };
        let _ = self.handles.remove(thread);
        done
    }
}

/// The answer to the request `m`, from what its call replied.
pub fn answer(m: &Message, reply: NtReply) -> Message {
    let (status, outputs) = match reply {
        NtReply::Status(s) => (s, Vec::new()),
        NtReply::Out { status, outputs } => (status, outputs),
        // A thread ends by itself only.
        _ => (NtStatus::SUCCESS, Vec::new()),
    };
    let word = |addr: u64| {
        let o = outputs.iter().find(|o| o.addr == addr)?;
        o.data.first_chunk::<4>().map(|b| u64::from(u32::from_le_bytes(*b)))
    };
    let first = match m.op {
        op::SUSPEND_THREAD | op::RESUME_THREAD => word(OUT).unwrap_or(0),
        op::QUERY_THREAD => word(LENGTH).unwrap_or(0),
        _ => 0,
    };
    let data = match m.op {
        op::GET_CONTEXT | op::QUERY_THREAD | op::THREADS => {
            outputs.into_iter().find(|o| o.addr == OUT).map(|o| o.data).unwrap_or_default()
        }
        _ => Vec::new(),
    };
    Message::answer(status, &[first], data)
}
