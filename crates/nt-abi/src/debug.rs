//! The debug object calls (D1326), decoded.

use guest_mem::{GuestMemory, GuestMemoryExt, GuestPtr};

use nt_types::abi::{ClientId, Context32, Plain};
use nt_types::{Handle, NtStatus, Sysno, debug};

use crate::{ObjectAttributes, misaligned, opt_out_ptr, out_ptr, read_object_attributes, read_timeout};

/// A debug object call, decoded.
#[derive(Debug, PartialEq, Eq)]
pub enum DebugRequest {
    Create {
        handle_out: GuestPtr<Handle>,
        access: u32,
        object: Option<ObjectAttributes>,
        /// The debuggees end with the object's last handle.
        kill_on_close: bool,
    },
    /// `NtDebugActiveProcess`.
    Attach {
        process: Handle,
        debug: Handle,
    },
    /// `NtRemoveProcessDebug`.
    Detach {
        process: Handle,
        debug: Handle,
    },
    Continue {
        debug: Handle,
        process_id: u64,
        thread_id: u64,
        status: NtStatus,
    },
    /// `NtSetInformationDebugObject`'s one class.
    KillOnClose {
        debug: Handle,
        kill: bool,
    },
    Wait {
        debug: Handle,
        alertable: bool,
        timeout: Option<i64>,
        out: GuestPtr<debug::WaitStateChange>,
    },
    /// `NtQueryInformationThread(ThreadWow64Context)`: the parts the flags of
    /// `given` select.
    GetContext32 {
        thread: Handle,
        out: GuestPtr<u8>,
        given: Box<Context32>,
        return_length: Option<GuestPtr<u32>>,
    },
    /// `NtSetInformationThread(ThreadWow64Context)`.
    SetContext32 {
        thread: Handle,
        given: Box<Context32>,
    },
}

/// The `WOW64_CONTEXT` at `addr`, `length` bytes as the caller has it.
fn context32(mem: &dyn GuestMemory, addr: u64, length: u32) -> Result<Box<Context32>, NtStatus> {
    if length as usize != Context32::SIZE {
        return Err(NtStatus::INFO_LENGTH_MISMATCH);
    }
    if misaligned(addr, 4) {
        return Err(NtStatus::DATATYPE_MISALIGNMENT);
    }
    let c: Context32 = mem.read_pod(GuestPtr::new(addr))?;
    let flags = Context32::asked_parts(c.context_flags).ok_or(NtStatus::INVALID_PARAMETER)?;
    Ok(Box::new(Context32 { context_flags: flags, ..c }))
}

/// `ThreadWow64Context`, which only a 32-bit debuggee's thread has here.
pub(crate) fn decode_context32(nr: Sysno, a: &[u64], mem: &dyn GuestMemory) -> Result<DebugRequest, NtStatus> {
    let (thread, given) = (Handle(a[0]), context32(mem, a[2], a[3] as u32)?);
    Ok(if nr == Sysno::NtQueryInformationThread {
        let return_length = opt_out_ptr(a[4], 4)?;
        DebugRequest::GetContext32 { thread, out: GuestPtr::new(a[2]), given, return_length }
    } else {
        DebugRequest::SetContext32 { thread, given }
    })
}

/// Decode the debug object call `nr`.
pub(crate) fn decode(nr: Sysno, a: &[u64], mem: &dyn GuestMemory) -> Result<DebugRequest, NtStatus> {
    Ok(match nr {
        Sysno::NtCreateDebugObject => {
            let flags = a[3] as u32;
            let handle_out = out_ptr(a[0], 8)?;
            if flags & !debug::KILL_ON_CLOSE != 0 {
                return Err(NtStatus::INVALID_PARAMETER);
            }
            DebugRequest::Create {
                handle_out,
                access: a[1] as u32,
                object: if a[2] == 0 { None } else { Some(read_object_attributes(mem, a[2])?) },
                kill_on_close: flags & debug::KILL_ON_CLOSE != 0,
            }
        }
        Sysno::NtDebugActiveProcess => DebugRequest::Attach { process: Handle(a[0]), debug: Handle(a[1]) },
        Sysno::NtRemoveProcessDebug => DebugRequest::Detach { process: Handle(a[0]), debug: Handle(a[1]) },
        Sysno::NtDebugContinue => {
            if misaligned(a[1], 4) {
                return Err(NtStatus::DATATYPE_MISALIGNMENT);
            }
            let id: ClientId = mem.read_pod(GuestPtr::new(a[1]))?;
            DebugRequest::Continue {
                debug: Handle(a[0]),
                process_id: id.unique_process,
                thread_id: id.unique_thread,
                status: NtStatus(a[2] as u32),
            }
        }
        Sysno::NtSetInformationDebugObject => {
            let length = a[3] as u32;
            if a[4] != 0 && misaligned(a[4], 4) {
                return Err(NtStatus::DATATYPE_MISALIGNMENT);
            }
            if a[1] as u32 != debug::KILL_PROCESS_ON_EXIT_INFORMATION {
                return Err(NtStatus::INVALID_PARAMETER);
            }
            // ReturnLength, which only this error sets.
            if length != 4 {
                if a[4] != 0 {
                    mem.write(a[4], &4u32.to_le_bytes())?;
                }
                return Err(NtStatus::INFO_LENGTH_MISMATCH);
            }
            if misaligned(a[2], 4) {
                return Err(NtStatus::DATATYPE_MISALIGNMENT);
            }
            let flags = mem.read_u32(a[2])?;
            if flags & !debug::KILL_ON_CLOSE != 0 {
                return Err(NtStatus::INVALID_PARAMETER);
            }
            DebugRequest::KillOnClose { debug: Handle(a[0]), kill: flags != 0 }
        }
        Sysno::NtWaitForDebugEvent => {
            let timeout = read_timeout(mem, a[2])?;
            let out: GuestPtr<debug::WaitStateChange> = out_ptr(a[3], 8)?;
            // Before the wait: an event that could not be written would be
            // taken and lost, and its process stopped for good.
            for at in [0, size_of::<debug::WaitStateChange>() as u64 - 8] {
                let at = out.addr().checked_add(at).ok_or(NtStatus::ACCESS_VIOLATION)?;
                let word = mem.read_u64(at)?;
                mem.write(at, &word.to_le_bytes())?;
            }
            DebugRequest::Wait { debug: Handle(a[0]), alertable: a[1] as u8 != 0, timeout, out }
        }
        _ => return Err(NtStatus::NOT_IMPLEMENTED),
    })
}
