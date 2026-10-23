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
//! [`local::decode`] does the same for the `Local` calls the guest runtime
//! handles, so the runtime never reads guest arguments itself either.
//!
//! Output pointers are checked for null and alignment during decode, as
//! Windows probes them before acting. Whether they are writable is only
//! known at copy-out.
//!
//! `NtRequest`/`NtReply` never cross a process boundary; only `RawCall` does.

use guest_mem::{GuestMemory, GuestMemoryExt, GuestPtr};
use nt_types::layout::{io_status_block, object_attributes, unicode_string};
use nt_types::{Class, Handle, NtStatus, RawCall, Sysno};

pub mod local;

/// Marker type for `GuestPtr<IoStatusBlock>`.
#[derive(Debug)]
pub enum IoStatusBlock {}

/// Per-request bounds applied during decode (plan §8, invariant 5).
#[derive(Clone, Debug)]
pub struct Limits {
    /// Largest buffer a single write request may carry, and the most a
    /// single read returns (a larger read is shortened).
    pub max_io_len: usize,
    /// Largest information buffer `NtSetInformationFile` copies in.
    pub max_info_len: usize,
}

impl Default for Limits {
    fn default() -> Self {
        // Large enough for ordinary console programs. Revisit with chunked
        // copy-in if a corpus program needs more.
        Self { max_io_len: 64 << 20, max_info_len: 64 << 10 }
    }
}

/// `OBJECT_ATTRIBUTES`, copied in: the root directory handle, the name and
/// the attribute flags. The security descriptor and quality of service are
/// not copied (they are ignored).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ObjectAttributes {
    /// `Handle::NULL` when there is none.
    pub root: Handle,
    /// UTF-16 units of `ObjectName`; `None` when the pointer is NULL.
    pub name: Option<Vec<u16>>,
    pub attributes: u32,
}

/// `NtCreateFile` and `NtOpenFile`, decoded.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CreateFile {
    pub handle_out: GuestPtr<Handle>,
    pub access: u32,
    pub object: ObjectAttributes,
    pub io_status: GuestPtr<IoStatusBlock>,
    pub allocation_size: Option<i64>,
    pub file_attributes: u32,
    pub share_access: u32,
    pub disposition: u32,
    pub options: u32,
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
    ReadFile {
        file: Handle,
        io_status: GuestPtr<IoStatusBlock>,
        buffer: GuestPtr<u8>,
        /// Already shortened to [`Limits::max_io_len`].
        length: usize,
        byte_offset: Option<i64>,
        key: Option<u32>,
    },
    CreateFile(CreateFile),
    Close {
        handle: Handle,
    },
    QueryInformationFile {
        file: Handle,
        io_status: GuestPtr<IoStatusBlock>,
        buffer: GuestPtr<u8>,
        length: u32,
        class: u32,
    },
    SetInformationFile {
        file: Handle,
        io_status: GuestPtr<IoStatusBlock>,
        data: Vec<u8>,
        class: u32,
    },
    QueryInformationProcess {
        process: Handle,
        class: u32,
        buffer: GuestPtr<u8>,
        length: u32,
        return_length: Option<GuestPtr<u32>>,
    },
    QuerySystemInformation {
        class: u32,
        buffer: GuestPtr<u8>,
        length: u32,
        return_length: Option<GuestPtr<u32>>,
    },
    /// `NtQueryAttributesFile` (`full` false, `FILE_BASIC_INFORMATION`)
    /// and `NtQueryFullAttributesFile` (`full`,
    /// `FILE_NETWORK_OPEN_INFORMATION`).
    QueryAttributesFile {
        object: ObjectAttributes,
        info: GuestPtr<u8>,
        full: bool,
    },
    /// `NtQueryDirectoryFile` and `NtQueryDirectoryFileEx`. `length` is
    /// already bounded by [`Limits::max_io_len`].
    QueryDirectoryFile {
        file: Handle,
        io_status: GuestPtr<IoStatusBlock>,
        buffer: GuestPtr<u8>,
        length: u32,
        class: u32,
        single_entry: bool,
        /// The search expression; `None` when the pointer is NULL.
        file_name: Option<Vec<u16>>,
        restart_scan: bool,
    },
    DeleteFile {
        object: ObjectAttributes,
    },
    FlushBuffersFile {
        file: Handle,
        io_status: GuestPtr<IoStatusBlock>,
    },
    QueryVolumeInformationFile {
        file: Handle,
        io_status: GuestPtr<IoStatusBlock>,
        buffer: GuestPtr<u8>,
        length: u32,
        class: u32,
    },
    DuplicateObject {
        source_process: Handle,
        source: Handle,
        target_process: Handle,
        /// `None` when `TargetHandle` is NULL (only with
        /// `DUPLICATE_CLOSE_SOURCE`).
        target_out: Option<GuestPtr<Handle>>,
        access: u32,
        attributes: u32,
        options: u32,
    },
    QueryObject {
        handle: Handle,
        class: u32,
        buffer: GuestPtr<u8>,
        length: u32,
        return_length: Option<GuestPtr<u32>>,
    },
    SetInformationObject {
        handle: Handle,
        class: u32,
        data: Vec<u8>,
    },
    LockFile {
        file: Handle,
        io_status: GuestPtr<IoStatusBlock>,
        offset: i64,
        length: i64,
        key: u32,
        fail_immediately: bool,
        exclusive: bool,
    },
    UnlockFile {
        file: Handle,
        io_status: GuestPtr<IoStatusBlock>,
        offset: i64,
        length: i64,
        key: u32,
    },
    /// `MinwineLog(Message, Length)`: a diagnostic line from the guest
    /// runtime, at most [`MAX_LOG_LEN`] bytes (D66). Guest-controlled text.
    Log {
        message: Vec<u8>,
    },
    /// `MinwineProcessStarted(Peb)`: the runtime has built the process
    /// (D65).
    ProcessStarted {
        peb: u64,
    },
}

/// The longest `MinwineLog` message (D66).
pub const MAX_LOG_LEN: usize = 512;

/// Bytes to write to guest memory at copy-out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Output {
    pub addr: u64,
    pub data: Vec<u8>,
}

impl Output {
    pub fn new(addr: u64, data: Vec<u8>) -> Self {
        Output { addr, data }
    }

    pub fn u32(ptr: GuestPtr<u32>, v: u32) -> Self {
        Output::new(ptr.addr(), v.to_le_bytes().to_vec())
    }

    pub fn u64(ptr: GuestPtr<u64>, v: u64) -> Self {
        Output::new(ptr.addr(), v.to_le_bytes().to_vec())
    }

    /// An `IO_STATUS_BLOCK`.
    pub fn io_status(ptr: GuestPtr<IoStatusBlock>, status: NtStatus, information: u64) -> Self {
        let mut b = vec![0u8; io_status_block::SIZE];
        b[io_status_block::STATUS..io_status_block::STATUS + 4].copy_from_slice(&status.to_raw().to_le_bytes());
        b[io_status_block::INFORMATION..io_status_block::INFORMATION + 8].copy_from_slice(&information.to_le_bytes());
        Output::new(ptr.addr(), b)
    }
}

/// A handler's result, before copy-out.
#[derive(Debug, PartialEq, Eq)]
pub enum NtReply {
    /// Return a status; nothing to write back.
    Status(NtStatus),
    /// Write `outputs` in order, then return `status`.
    Out { status: NtStatus, outputs: Vec<Output> },
    /// A new handle: write it to `handle_out` first, then the
    /// `IO_STATUS_BLOCK`. If the handle cannot be written, the caller must
    /// close it again (see [`Completion::orphan`]).
    Created { handle: Handle, handle_out: GuestPtr<Handle>, io_status: GuestPtr<IoStatusBlock>, information: u64 },
    /// The process must exit with this code. The guest runtime performs the
    /// exit; the broker has already recorded it.
    ExitProcess { exit_status: u32 },
    /// A new handle written to `handle_out` alone (`NtDuplicateObject`).
    /// If it cannot be written, the caller must close it again.
    Handle { handle: Handle, handle_out: GuestPtr<Handle> },
}

impl NtReply {
    /// Fill an `IO_STATUS_BLOCK`, then return `status`.
    pub fn io(status: NtStatus, information: u64, io_status: GuestPtr<IoStatusBlock>) -> Self {
        NtReply::Out { status, outputs: vec![Output::io_status(io_status, status, information)] }
    }

    /// Write `data` to `buffer`, then the `IO_STATUS_BLOCK` with
    /// `Information` = the data's length.
    pub fn io_data(status: NtStatus, buffer: GuestPtr<u8>, data: Vec<u8>, io_status: GuestPtr<IoStatusBlock>) -> Self {
        let n = data.len() as u64;
        let mut outputs = Vec::with_capacity(2);
        if !data.is_empty() {
            outputs.push(Output::new(buffer.addr(), data));
        }
        outputs.push(Output::io_status(io_status, status, n));
        NtReply::Out { status, outputs }
    }
}

/// The result of [`complete`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Completion {
    pub status: NtStatus,
    /// A handle the guest never received because writing it failed. The
    /// broker must close it.
    pub orphan: Option<Handle>,
}

fn misaligned(addr: u64, align: u64) -> bool {
    !addr.is_multiple_of(align)
}

/// Check an output pointer the broker will write: not NULL, and aligned
/// for its type.
pub(crate) fn out_ptr<T>(addr: u64, align: u64) -> Result<GuestPtr<T>, NtStatus> {
    if addr == 0 {
        return Err(NtStatus::ACCESS_VIOLATION);
    }
    if misaligned(addr, align) {
        return Err(NtStatus::DATATYPE_MISALIGNMENT);
    }
    Ok(GuestPtr::new(addr))
}

/// Like [`out_ptr`], but NULL means "not requested".
pub(crate) fn opt_out_ptr<T>(addr: u64, align: u64) -> Result<Option<GuestPtr<T>>, NtStatus> {
    if addr == 0 { Ok(None) } else { out_ptr(addr, align).map(Some) }
}

/// The `IO_STATUS_BLOCK` pointer of an I/O call.
fn io_status_ptr(addr: u64) -> Result<GuestPtr<IoStatusBlock>, NtStatus> {
    out_ptr(addr, 8)
}

/// Copy a `UNICODE_STRING` in. Its length must be even and at most its
/// maximum length, and its buffer 2-byte aligned (as Windows' object name
/// capture requires).
pub fn read_unicode_string(mem: &dyn GuestMemory, addr: u64) -> Result<Vec<u16>, NtStatus> {
    let mut hdr = [0u8; unicode_string::SIZE];
    mem.read(addr, &mut hdr)?;
    let len = u16::from_le_bytes([hdr[0], hdr[1]]) as usize;
    let max = u16::from_le_bytes([hdr[2], hdr[3]]) as usize;
    let mut b = [0u8; 8];
    b.copy_from_slice(&hdr[unicode_string::BUFFER..unicode_string::BUFFER + 8]);
    let buffer = u64::from_le_bytes(b);
    if !len.is_multiple_of(2) || len > max {
        return Err(NtStatus::OBJECT_NAME_INVALID);
    }
    if len == 0 {
        return Ok(Vec::new());
    }
    if buffer == 0 {
        return Err(NtStatus::ACCESS_VIOLATION);
    }
    if misaligned(buffer, 2) {
        return Err(NtStatus::DATATYPE_MISALIGNMENT);
    }
    let bytes = mem.read_vec(buffer, len)?;
    Ok(bytes.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect())
}

/// Copy an `ANSI_STRING` in (bytes; no alignment requirement).
pub fn read_ansi_string(mem: &dyn GuestMemory, addr: u64) -> Result<Vec<u8>, NtStatus> {
    let mut hdr = [0u8; unicode_string::SIZE];
    mem.read(addr, &mut hdr)?;
    let len = u16::from_le_bytes([hdr[0], hdr[1]]) as usize;
    let max = u16::from_le_bytes([hdr[2], hdr[3]]) as usize;
    let mut b = [0u8; 8];
    b.copy_from_slice(&hdr[unicode_string::BUFFER..unicode_string::BUFFER + 8]);
    let buffer = u64::from_le_bytes(b);
    if len > max {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    if len == 0 {
        return Ok(Vec::new());
    }
    if buffer == 0 {
        return Err(NtStatus::ACCESS_VIOLATION);
    }
    Ok(mem.read_vec(buffer, len)?)
}

/// Copy an `OBJECT_ATTRIBUTES` in. `Length` must be the structure's size.
pub fn read_object_attributes(mem: &dyn GuestMemory, addr: u64) -> Result<ObjectAttributes, NtStatus> {
    if addr == 0 {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    let mut oa = [0u8; object_attributes::SIZE];
    mem.read(addr, &mut oa)?;
    let u32_at = |o: usize| u32::from_le_bytes([oa[o], oa[o + 1], oa[o + 2], oa[o + 3]]);
    let u64_at = |o: usize| {
        let mut b = [0u8; 8];
        b.copy_from_slice(&oa[o..o + 8]);
        u64::from_le_bytes(b)
    };
    if u32_at(object_attributes::LENGTH) as usize != object_attributes::SIZE {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    let name = match u64_at(object_attributes::OBJECT_NAME) {
        0 => None,
        p => Some(read_unicode_string(mem, p)?),
    };
    Ok(ObjectAttributes {
        root: Handle(u64_at(object_attributes::ROOT_DIRECTORY)),
        name,
        attributes: u32_at(object_attributes::ATTRIBUTES),
    })
}

/// Look a call up, check its class and argument count.
pub(crate) fn shape(call: &RawCall, class: Class) -> Result<Sysno, NtStatus> {
    let nr = Sysno::from_raw(call.nr).ok_or(NtStatus::NOT_IMPLEMENTED)?;
    let desc = nr.desc();
    if desc.class != class {
        // A call of the other class never reaches this decoder. Fail
        // closed if one does.
        return Err(NtStatus::NOT_IMPLEMENTED);
    }
    if call.argc != desc.argc {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    Ok(nr)
}

/// Decode a broker call into an owned request.
///
/// Errors are returned as the status the guest will see:
/// - unknown number, or a `Local` call: `STATUS_NOT_IMPLEMENTED`
/// - wrong `argc`: `STATUS_INVALID_PARAMETER`
/// - unreadable guest memory, or a NULL required pointer:
///   `STATUS_ACCESS_VIOLATION`
/// - a misaligned output pointer: `STATUS_DATATYPE_MISALIGNMENT`
pub fn decode(call: &RawCall, mem: &dyn GuestMemory, limits: &Limits) -> Result<NtRequest, NtStatus> {
    let nr = shape(call, Class::Broker)?;
    let a = &call.args;
    match nr {
        Sysno::NtTerminateProcess => Ok(NtRequest::TerminateProcess {
            process: Handle(a[0]),
            // NTSTATUS is 32 bits; the upper half of the register is undefined.
            exit_status: a[1] as u32,
        }),
        Sysno::NtWriteFile => decode_write_file(a, mem, limits),
        Sysno::NtReadFile => decode_read_file(a, mem, limits),
        Sysno::NtCreateFile => decode_create_file(a, mem),
        Sysno::NtOpenFile => decode_open_file(a, mem),
        Sysno::NtClose => Ok(NtRequest::Close { handle: Handle(a[0]) }),
        Sysno::NtQueryInformationFile => Ok(NtRequest::QueryInformationFile {
            file: Handle(a[0]),
            io_status: io_status_ptr(a[1])?,
            buffer: GuestPtr::new(a[2]),
            length: a[3] as u32,
            class: a[4] as u32,
        }),
        Sysno::NtSetInformationFile => decode_set_information_file(a, mem, limits),
        Sysno::NtQueryInformationProcess => Ok(NtRequest::QueryInformationProcess {
            process: Handle(a[0]),
            class: a[1] as u32,
            buffer: GuestPtr::new(a[2]),
            length: a[3] as u32,
            return_length: opt_out_ptr(a[4], 4)?,
        }),
        Sysno::NtQuerySystemInformation => Ok(NtRequest::QuerySystemInformation {
            class: a[0] as u32,
            buffer: GuestPtr::new(a[1]),
            length: a[2] as u32,
            return_length: opt_out_ptr(a[3], 4)?,
        }),
        Sysno::NtQueryAttributesFile | Sysno::NtQueryFullAttributesFile => {
            let object = read_object_attributes(mem, a[0])?;
            Ok(NtRequest::QueryAttributesFile {
                object,
                info: out_ptr(a[1], 4)?,
                full: nr == Sysno::NtQueryFullAttributesFile,
            })
        }
        Sysno::NtQueryDirectoryFile => {
            // (FileHandle, Event, ApcRoutine, ApcContext, IoStatusBlock,
            // FileInformation, Length, FileInformationClass,
            // ReturnSingleEntry, FileName, RestartScan)
            decode_query_directory(a, mem, limits, a[8] as u8 != 0, a[9], a[10] as u8 != 0)
        }
        Sysno::NtQueryDirectoryFileEx => {
            // (..., FileInformationClass, QueryFlags, FileName)
            use nt_types::file::query_flags as q;
            let flags = a[8] as u32;
            if flags & q::INDEX_SPECIFIED != 0 {
                return Err(NtStatus::NOT_SUPPORTED);
            }
            decode_query_directory(
                a,
                mem,
                limits,
                flags & q::RETURN_SINGLE_ENTRY != 0,
                a[9],
                flags & q::RESTART_SCAN != 0,
            )
        }
        Sysno::NtDeleteFile => Ok(NtRequest::DeleteFile { object: read_object_attributes(mem, a[0])? }),
        Sysno::NtFlushBuffersFile => {
            Ok(NtRequest::FlushBuffersFile { file: Handle(a[0]), io_status: io_status_ptr(a[1])? })
        }
        Sysno::NtQueryVolumeInformationFile => Ok(NtRequest::QueryVolumeInformationFile {
            file: Handle(a[0]),
            io_status: io_status_ptr(a[1])?,
            buffer: GuestPtr::new(a[2]),
            length: (a[3] as u32).min(limits.max_io_len as u32),
            class: a[4] as u32,
        }),
        Sysno::NtDuplicateObject => Ok(NtRequest::DuplicateObject {
            source_process: Handle(a[0]),
            source: Handle(a[1]),
            target_process: Handle(a[2]),
            target_out: opt_out_ptr(a[3], 8)?,
            access: a[4] as u32,
            attributes: a[5] as u32,
            options: a[6] as u32,
        }),
        Sysno::NtQueryObject => Ok(NtRequest::QueryObject {
            handle: Handle(a[0]),
            class: a[1] as u32,
            buffer: GuestPtr::new(a[2]),
            length: (a[3] as u32).min(limits.max_io_len as u32),
            return_length: opt_out_ptr(a[4], 4)?,
        }),
        Sysno::NtSetInformationObject => {
            let (buffer, length) = (a[2], a[3] as u32 as usize);
            if length > limits.max_info_len {
                return Err(NtStatus::INVALID_PARAMETER);
            }
            if buffer == 0 && length != 0 {
                return Err(NtStatus::ACCESS_VIOLATION);
            }
            Ok(NtRequest::SetInformationObject {
                handle: Handle(a[0]),
                class: a[1] as u32,
                data: mem.read_vec(buffer, length)?,
            })
        }
        Sysno::NtLockFile => {
            // (FileHandle, Event, ApcRoutine, ApcContext, IoStatusBlock,
            // ByteOffset, Length, Key, FailImmediately, ExclusiveLock)
            if a[1] != 0 || a[2] != 0 {
                return Err(NtStatus::NOT_SUPPORTED);
            }
            let io_status = io_status_ptr(a[4])?;
            let (offset, length) = lock_range(mem, a[5], a[6])?;
            Ok(NtRequest::LockFile {
                file: Handle(a[0]),
                io_status,
                offset,
                length,
                key: a[7] as u32,
                fail_immediately: a[8] as u8 != 0,
                exclusive: a[9] as u8 != 0,
            })
        }
        Sysno::NtUnlockFile => {
            // (FileHandle, IoStatusBlock, ByteOffset, Length, Key)
            let io_status = io_status_ptr(a[1])?;
            let (offset, length) = lock_range(mem, a[2], a[3])?;
            Ok(NtRequest::UnlockFile { file: Handle(a[0]), io_status, offset, length, key: a[4] as u32 })
        }
        Sysno::MinwineLog => {
            // (Message, Length: ULONG)
            let len = a[1] as u32 as usize;
            if len > MAX_LOG_LEN {
                return Err(NtStatus::INVALID_PARAMETER);
            }
            Ok(NtRequest::Log { message: mem.read_vec(a[0], len)? })
        }
        Sysno::MinwineProcessStarted => Ok(NtRequest::ProcessStarted { peb: a[0] }),
        _ => Err(NtStatus::NOT_IMPLEMENTED),
    }
}

/// The `ByteOffset` and `Length` of a lock request: both required.
fn lock_range(mem: &dyn GuestMemory, offset: u64, length: u64) -> Result<(i64, i64), NtStatus> {
    if offset == 0 || length == 0 {
        return Err(NtStatus::ACCESS_VIOLATION);
    }
    Ok((mem.read_u64(offset)? as i64, mem.read_u64(length)? as i64))
}

fn decode_query_directory(
    a: &[u64],
    mem: &dyn GuestMemory,
    limits: &Limits,
    single_entry: bool,
    file_name: u64,
    restart_scan: bool,
) -> Result<NtRequest, NtStatus> {
    if a[1] != 0 || a[2] != 0 {
        return Err(NtStatus::NOT_SUPPORTED);
    }
    let io_status = io_status_ptr(a[4])?;
    let (buffer, length) = (a[5], a[6] as u32);
    if buffer == 0 {
        return Err(NtStatus::ACCESS_VIOLATION);
    }
    // Entries are 8-byte aligned, starting with the buffer (ULONG probe).
    if !buffer.is_multiple_of(4) {
        return Err(NtStatus::DATATYPE_MISALIGNMENT);
    }
    let file_name = match file_name {
        0 => None,
        p => Some(read_unicode_string(mem, p)?),
    };
    Ok(NtRequest::QueryDirectoryFile {
        file: Handle(a[0]),
        io_status,
        buffer: GuestPtr::new(buffer),
        length: length.min(limits.max_io_len as u32),
        class: a[7] as u32,
        single_entry,
        file_name,
        restart_scan,
    })
}

/// The optional `ByteOffset` and `Key` of a read or write.
fn offset_and_key(
    mem: &dyn GuestMemory,
    offset_ptr: u64,
    key_ptr: u64,
) -> Result<(Option<i64>, Option<u32>), NtStatus> {
    let byte_offset = match offset_ptr {
        0 => None,
        p => Some(mem.read_u64(p)? as i64),
    };
    let key = match key_ptr {
        0 => None,
        p => Some(mem.read_u32(p)?),
    };
    Ok((byte_offset, key))
}

fn decode_write_file(a: &[u64], mem: &dyn GuestMemory, limits: &Limits) -> Result<NtRequest, NtStatus> {
    let (file, event, apc_routine, _apc_context) = (Handle(a[0]), a[1], a[2], a[3]);
    let (buffer, length) = (a[5], a[6] as u32 as usize);

    // Overlapped I/O and APCs are non-goals (plan §1).
    if event != 0 || apc_routine != 0 {
        return Err(NtStatus::NOT_SUPPORTED);
    }
    let io_status = io_status_ptr(a[4])?;
    if length > limits.max_io_len {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    if buffer == 0 && length != 0 {
        return Err(NtStatus::ACCESS_VIOLATION);
    }
    let data = mem.read_vec(buffer, length)?;
    let (byte_offset, key) = offset_and_key(mem, a[7], a[8])?;
    Ok(NtRequest::WriteFile { file, io_status, data, byte_offset, key })
}

fn decode_read_file(a: &[u64], mem: &dyn GuestMemory, limits: &Limits) -> Result<NtRequest, NtStatus> {
    let (file, event, apc_routine) = (Handle(a[0]), a[1], a[2]);
    let (buffer, length) = (a[5], a[6] as u32 as usize);
    if event != 0 || apc_routine != 0 {
        return Err(NtStatus::NOT_SUPPORTED);
    }
    let io_status = io_status_ptr(a[4])?;
    if buffer == 0 && length != 0 {
        return Err(NtStatus::ACCESS_VIOLATION);
    }
    if buffer.checked_add(length as u64).is_none() {
        return Err(NtStatus::ACCESS_VIOLATION);
    }
    let (byte_offset, key) = offset_and_key(mem, a[7], a[8])?;
    // Reads may return fewer bytes than asked for; bound the broker's
    // buffer instead of refusing large reads.
    let length = length.min(limits.max_io_len);
    Ok(NtRequest::ReadFile { file, io_status, buffer: GuestPtr::new(buffer), length, byte_offset, key })
}

fn decode_create_file(a: &[u64], mem: &dyn GuestMemory) -> Result<NtRequest, NtStatus> {
    let handle_out = out_ptr(a[0], 8)?;
    let object = read_object_attributes(mem, a[2])?;
    let io_status = io_status_ptr(a[3])?;
    let allocation_size = match a[4] {
        0 => None,
        p => Some(mem.read_u64(p)? as i64),
    };
    let (ea_buffer, ea_length) = (a[9], a[10] as u32);
    if ea_buffer != 0 || ea_length != 0 {
        // Extended attributes are not supported.
        return Err(NtStatus::NOT_SUPPORTED);
    }
    Ok(NtRequest::CreateFile(CreateFile {
        handle_out,
        access: a[1] as u32,
        object,
        io_status,
        allocation_size,
        file_attributes: a[5] as u32,
        share_access: a[6] as u32,
        disposition: a[7] as u32,
        options: a[8] as u32,
    }))
}

/// `NtOpenFile(FileHandle, DesiredAccess, ObjectAttributes, IoStatusBlock,
/// ShareAccess, OpenOptions)` is `NtCreateFile` with `FILE_OPEN`.
fn decode_open_file(a: &[u64], mem: &dyn GuestMemory) -> Result<NtRequest, NtStatus> {
    let handle_out = out_ptr(a[0], 8)?;
    let object = read_object_attributes(mem, a[2])?;
    let io_status = io_status_ptr(a[3])?;
    Ok(NtRequest::CreateFile(CreateFile {
        handle_out,
        access: a[1] as u32,
        object,
        io_status,
        allocation_size: None,
        file_attributes: 0,
        share_access: a[4] as u32,
        disposition: nt_types::file::disposition::FILE_OPEN,
        options: a[5] as u32,
    }))
}

fn decode_set_information_file(a: &[u64], mem: &dyn GuestMemory, limits: &Limits) -> Result<NtRequest, NtStatus> {
    let file = Handle(a[0]);
    let io_status = io_status_ptr(a[1])?;
    let (buffer, length) = (a[2], a[3] as u32 as usize);
    if length > limits.max_info_len {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    if buffer == 0 && length != 0 {
        return Err(NtStatus::ACCESS_VIOLATION);
    }
    let data = mem.read_vec(buffer, length)?;
    Ok(NtRequest::SetInformationFile { file, io_status, data, class: a[4] as u32 })
}

/// Copy a reply back to the guest and produce the status it receives.
///
/// Outputs are written in order. If one faults, the guest receives
/// `STATUS_ACCESS_VIOLATION` (the operation itself has already happened, as
/// on Windows). A created handle that could not be written is returned as
/// [`Completion::orphan`] for the broker to close.
pub fn complete(reply: &NtReply, mem: &dyn GuestMemory) -> Completion {
    let done = |status| Completion { status, orphan: None };
    match reply {
        NtReply::Status(s) => done(*s),
        NtReply::Out { status, outputs } => {
            for o in outputs {
                if let Err(e) = mem.write(o.addr, &o.data) {
                    return done(e.into());
                }
            }
            done(*status)
        }
        NtReply::Created { handle, handle_out, io_status, information } => {
            if let Err(e) = mem.write_u64(handle_out.addr(), handle.0) {
                return Completion { status: e.into(), orphan: Some(*handle) };
            }
            let iosb = Output::io_status(*io_status, NtStatus::SUCCESS, *information);
            match mem.write(iosb.addr, &iosb.data) {
                Ok(()) => done(NtStatus::SUCCESS),
                Err(e) => done(e.into()),
            }
        }
        // Never returned to guest code; the runtime exits the process.
        NtReply::ExitProcess { .. } => done(NtStatus::SUCCESS),
        NtReply::Handle { handle, handle_out } => match mem.write_u64(handle_out.addr(), handle.0) {
            Ok(()) => done(NtStatus::SUCCESS),
            Err(e) => Completion { status: e.into(), orphan: Some(*handle) },
        },
    }
}

#[cfg(test)]
mod tests;
