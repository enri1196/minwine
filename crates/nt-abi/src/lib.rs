//! Decode and copy-out (plan §4.1).
//!
//! Pipeline on the broker side:
//!
//! ```text
//! RawCall --decode (copy-in)--> NtRequest --policy--> handler --> NtReply --complete (copy-out)--> NtStatus
//! ```
//!
//! [`decode`] is the only place that reads guest memory for a call. Every
//! guest buffer is copied into owned data exactly once, so handlers never see
//! guest pointers except as [`GuestPtr`] output addresses, and there is no
//! time-of-check/time-of-use window on guest memory (plan §8, invariant 2).
//!
//! `NtRequest`/`NtReply` never cross a process boundary; only `RawCall` does.

use guest_mem::{GuestMemory, GuestMemoryExt, GuestPtr};
use nt_types::layout::io_status_block;
use nt_types::{Class, Handle, NtStatus, RawCall, Sysno};

/// Marker type for `GuestPtr<IoStatusBlock>`.
#[derive(Debug)]
pub enum IoStatusBlock {}

/// Per-request bounds applied during decode (plan §8, invariant 5).
#[derive(Clone, Debug)]
pub struct Limits {
    /// Largest buffer a single read or write request may carry.
    pub max_io_len: usize,
}

impl Default for Limits {
    fn default() -> Self {
        // Large enough for ordinary console programs. Revisit with chunked
        // copy-in if a corpus program needs more.
        Self { max_io_len: 64 << 20 }
    }
}

/// A decoded request. All guest data has been copied in.
#[derive(Debug, PartialEq, Eq)]
pub enum NtRequest {
    TerminateProcess {
        process: Handle,
        exit_status: u32,
    },
    WriteFile {
        file: Handle,
        io_status: GuestPtr<IoStatusBlock>,
        data: Vec<u8>,
        byte_offset: Option<i64>,
        key: Option<u32>,
    },
}

/// A handler's result, before copy-out.
#[derive(Debug, PartialEq, Eq)]
pub enum NtReply {
    /// Return a status; nothing to write back.
    Status(NtStatus),
    /// Fill an `IO_STATUS_BLOCK`, then return `status`.
    Io { status: NtStatus, information: u64, io_status: GuestPtr<IoStatusBlock> },
    /// The process must exit with this code. The guest runtime performs the
    /// exit; the broker has already recorded it.
    ExitProcess { exit_status: u32 },
}

/// Decode a call into an owned request.
///
/// Errors are returned as the status the guest will see:
/// - unknown number, `Local` call, or no decoder yet: `STATUS_NOT_IMPLEMENTED`
/// - wrong `argc`: `STATUS_INVALID_PARAMETER`
/// - unreadable guest memory: `STATUS_ACCESS_VIOLATION`
pub fn decode(call: &RawCall, mem: &dyn GuestMemory, limits: &Limits) -> Result<NtRequest, NtStatus> {
    let nr = Sysno::from_raw(call.nr).ok_or(NtStatus::NOT_IMPLEMENTED)?;
    let desc = nr.desc();
    if desc.class != Class::Broker {
        // Local calls are handled in the guest process and never reach the
        // broker. Fail closed if one does.
        return Err(NtStatus::NOT_IMPLEMENTED);
    }
    if call.argc != desc.argc {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    let a = &call.args;
    match nr {
        Sysno::NtTerminateProcess => Ok(NtRequest::TerminateProcess {
            process: Handle(a[0]),
            // NTSTATUS is 32 bits; the upper half of the register is undefined.
            exit_status: a[1] as u32,
        }),
        Sysno::NtWriteFile => decode_write_file(a, mem, limits),
        _ => Err(NtStatus::NOT_IMPLEMENTED),
    }
}

fn decode_write_file(a: &[u64], mem: &dyn GuestMemory, limits: &Limits) -> Result<NtRequest, NtStatus> {
    let (file, event, apc_routine, _apc_context) = (Handle(a[0]), a[1], a[2], a[3]);
    let io_status = GuestPtr::<IoStatusBlock>::new(a[4]);
    let (buffer, length) = (a[5], a[6] as u32 as usize);
    let (byte_offset_ptr, key_ptr) = (a[7], a[8]);

    // Overlapped I/O and APCs are non-goals (plan §1).
    if event != 0 || apc_routine != 0 {
        return Err(NtStatus::NOT_SUPPORTED);
    }
    if io_status.is_null() {
        return Err(NtStatus::ACCESS_VIOLATION);
    }
    if length > limits.max_io_len {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    if buffer == 0 && length != 0 {
        return Err(NtStatus::ACCESS_VIOLATION);
    }
    let data = mem.read_vec(buffer, length)?;
    let byte_offset = match byte_offset_ptr {
        0 => None,
        p => Some(mem.read_u64(p)? as i64),
    };
    let key = match key_ptr {
        0 => None,
        p => Some(mem.read_u32(p)?),
    };
    Ok(NtRequest::WriteFile { file, io_status, data, byte_offset, key })
}

/// Copy a reply back to the guest and produce the status it receives.
///
/// If writing the `IO_STATUS_BLOCK` faults, the guest receives
/// `STATUS_ACCESS_VIOLATION` (the operation itself has already happened, as
/// on Windows).
pub fn complete(reply: &NtReply, mem: &dyn GuestMemory) -> NtStatus {
    match *reply {
        NtReply::Status(s) => s,
        NtReply::Io { status, information, io_status } => {
            let base = io_status.addr();
            let r = mem
                .write_u32(base + io_status_block::STATUS as u64, status.to_raw())
                .and_then(|()| mem.write_u64(base + io_status_block::INFORMATION as u64, information));
            match r {
                Ok(()) => status,
                Err(e) => e.into(),
            }
        }
        // Never returned to guest code; the runtime exits the process.
        NtReply::ExitProcess { .. } => NtStatus::SUCCESS,
    }
}

#[cfg(test)]
mod tests;
