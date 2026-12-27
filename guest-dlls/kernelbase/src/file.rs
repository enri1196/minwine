//! Files by handle: `CreateFile`, `ReadFile`, `WriteFile`, pointers, sizes,
//! types, information classes, times, locks and final paths.

use guest_common::field;
use guest_common::ptr::{self, GuestPtr, addr_of, read_u32, read_u64, write_u32, write_u64};
use nt_types::NtStatus;
use nt_types::abi::{
    ByHandleFileInformation, Createfile2ExtendedParameters, FileRenameInformation, FileTime, Overlapped,
};
use nt_types::file::{
    access as acc, attribute, created, device, disposition as d, fs_class, info_class as ic, options as opt,
};
use nt_types::{Ptr, SPtr};

use crate::base::{
    self, FALSE, INVALID_HANDLE_VALUE, IoStatusBlock, NtPath, OBJ_CASE_INSENSITIVE, ObjectAttributes, TRUE,
    UnicodeString, Wide, bool_of, err, fail,
};
use crate::imports::{self, HeapBlock};

/// `CreateFile` flags (`FILE_FLAG_*`).
mod flag {
    pub const WRITE_THROUGH: u32 = 0x8000_0000;
    pub const OVERLAPPED: u32 = 0x4000_0000;
    pub const NO_BUFFERING: u32 = 0x2000_0000;
    pub const RANDOM_ACCESS: u32 = 0x1000_0000;
    pub const SEQUENTIAL_SCAN: u32 = 0x0800_0000;
    pub const DELETE_ON_CLOSE: u32 = 0x0400_0000;
    pub const BACKUP_SEMANTICS: u32 = 0x0200_0000;
    pub const POSIX_SEMANTICS: u32 = 0x0100_0000;
    pub const OPEN_REPARSE_POINT: u32 = 0x0020_0000;
}

/// The NT create disposition of a Win32 one.
fn disposition(creation: u32) -> Option<u32> {
    Some(match creation {
        1 => d::FILE_CREATE,       // CREATE_NEW
        2 => d::FILE_OVERWRITE_IF, // CREATE_ALWAYS
        3 => d::FILE_OPEN,         // OPEN_EXISTING
        4 => d::FILE_OPEN_IF,      // OPEN_ALWAYS
        5 => d::FILE_OVERWRITE,    // TRUNCATE_EXISTING
        _ => return None,
    })
}

/// The NT create options of `FILE_FLAG_*` flags, and the access they add.
pub(crate) fn create_options(flags: u32) -> (u32, u32) {
    let mut options = 0;
    if flags & flag::OVERLAPPED == 0 {
        options |= opt::FILE_SYNCHRONOUS_IO_NONALERT;
    }
    if flags & flag::WRITE_THROUGH != 0 {
        options |= opt::FILE_WRITE_THROUGH;
    }
    if flags & flag::NO_BUFFERING != 0 {
        options |= opt::FILE_NO_INTERMEDIATE_BUFFERING;
    }
    if flags & flag::RANDOM_ACCESS != 0 {
        options |= opt::FILE_RANDOM_ACCESS;
    }
    if flags & flag::SEQUENTIAL_SCAN != 0 {
        options |= opt::FILE_SEQUENTIAL_ONLY;
    }
    let mut access = 0;
    if flags & flag::DELETE_ON_CLOSE != 0 {
        options |= opt::FILE_DELETE_ON_CLOSE;
        access |= acc::DELETE;
    }
    if flags & flag::BACKUP_SEMANTICS != 0 {
        options |= opt::FILE_OPEN_FOR_BACKUP_INTENT;
    } else {
        options |= opt::FILE_NON_DIRECTORY_FILE;
    }
    if flags & flag::OPEN_REPARSE_POINT != 0 {
        options |= opt::FILE_OPEN_REPARSE_POINT;
    }
    (options, access)
}

/// `HANDLE CreateFileW(LPCWSTR lpFileName, DWORD dwDesiredAccess, DWORD dwShareMode,
/// LPSECURITY_ATTRIBUTES lpSecurityAttributes, DWORD dwCreationDisposition,
/// DWORD dwFlagsAndAttributes, HANDLE hTemplateFile)`
#[unsafe(no_mangle)]
pub extern "system" fn CreateFileW(
    name: Ptr,
    access: u32,
    share: u32,
    sa: Ptr,
    creation: u32,
    flags: u32,
    _template: SPtr,
) -> u64 {
    let name = nt_types::wide(name);
    let sa = nt_types::wide(sa);
    let Some(disp) = disposition(creation) else {
        base::set_error(err::INVALID_PARAMETER);
        return INVALID_HANDLE_VALUE;
    };
    if creation == 5 && access & (acc::GENERIC_WRITE | acc::FILE_WRITE_DATA | acc::GENERIC_ALL) == 0 {
        base::set_error(err::INVALID_PARAMETER);
        return INVALID_HANDLE_VALUE;
    }
    let mut path = match NtPath::new(name) {
        Ok(p) => p,
        Err(s) => {
            base::nt_error(s);
            return INVALID_HANDLE_VALUE;
        }
    };
    let (options, extra) = create_options(flags);
    let access = access | acc::SYNCHRONIZE | acc::FILE_READ_ATTRIBUTES | extra;
    let case = if flags & flag::POSIX_SEMANTICS != 0 { 0 } else { OBJ_CASE_INSENSITIVE };
    let mut oa = ObjectAttributes::new(addr_of(&mut path.us), case | base::inherit(sa));
    let (mut h, mut iosb) = (0u64, IoStatusBlock::default());
    let s = imports::NtCreateFile(
        addr_of(&mut h),
        access,
        addr_of(&mut oa),
        addr_of(&mut iosb),
        0,
        flags & nt_types::file::FILE_ATTRIBUTE_VALID_FLAGS & !attribute::DIRECTORY,
        share,
        disp,
        options,
        0,
        0,
    );
    if s != 0 {
        if s == NtStatus::OBJECT_NAME_COLLISION.to_raw() && creation == 1 {
            base::set_error(err::FILE_EXISTS);
        } else {
            base::nt_error(s);
        }
        return INVALID_HANDLE_VALUE;
    }
    // CREATE_ALWAYS and OPEN_ALWAYS say whether the file was there.
    let existed = matches!(nt_types::wide(iosb.information), created::FILE_OPENED | created::FILE_OVERWRITTEN);
    base::set_error(if (creation == 2 || creation == 4) && existed { err::ALREADY_EXISTS } else { err::SUCCESS });
    h
}

/// `HANDLE CreateFileA(...)`
#[unsafe(no_mangle)]
pub extern "system" fn CreateFileA(
    name: Ptr,
    access: u32,
    share: u32,
    sa: Ptr,
    creation: u32,
    flags: u32,
    template: SPtr,
) -> u64 {
    let name = nt_types::wide(name);
    let sa = nt_types::wide(sa);
    let template = nt_types::wide_s(template);
    let Some(w) = Wide::from_ansi(name) else {
        base::set_error(err::NOT_ENOUGH_MEMORY);
        return INVALID_HANDLE_VALUE;
    };
    CreateFileW(
        nt_types::narrow(w.ptr()),
        access,
        share,
        nt_types::narrow(sa),
        creation,
        flags,
        nt_types::narrow(template),
    )
}

/// `HANDLE ReOpenFile(HANDLE hOriginalFile, DWORD dwDesiredAccess, DWORD dwShareMode,
/// DWORD dwFlagsAndAttributes)`: a new open of the file `original` names,
/// relative to it with no name (D833). Attribute and `SECURITY_*` bits are
/// `ERROR_INVALID_PARAMETER`; a directory is refused (always
/// `FILE_NON_DIRECTORY_FILE`); the sharing checks are a new open's.
#[unsafe(no_mangle)]
pub extern "system" fn ReOpenFile(original: SPtr, access: u32, share: u32, flags: u32) -> u64 {
    let original = nt_types::wide_s(original);
    // Attributes, SECURITY_SQOS_PRESENT and the SQOS level bits (run
    // 48995863837: FILE_ATTRIBUTE_NORMAL, _HIDDEN and SECURITY_* are 87).
    if flags & 0x001F_FFFF != 0 {
        base::set_error(err::INVALID_PARAMETER);
        return INVALID_HANDLE_VALUE;
    }
    let mut options = opt::FILE_NON_DIRECTORY_FILE;
    if flags & flag::OVERLAPPED == 0 {
        options |= opt::FILE_SYNCHRONOUS_IO_NONALERT;
    }
    if flags & flag::WRITE_THROUGH != 0 {
        options |= opt::FILE_WRITE_THROUGH;
    }
    if flags & flag::NO_BUFFERING != 0 {
        options |= opt::FILE_NO_INTERMEDIATE_BUFFERING;
    }
    if flags & flag::RANDOM_ACCESS != 0 {
        options |= opt::FILE_RANDOM_ACCESS;
    }
    if flags & flag::SEQUENTIAL_SCAN != 0 {
        options |= opt::FILE_SEQUENTIAL_ONLY;
    }
    let mut access = access | acc::SYNCHRONIZE | acc::FILE_READ_ATTRIBUTES;
    if flags & flag::DELETE_ON_CLOSE != 0 {
        options |= opt::FILE_DELETE_ON_CLOSE;
        access |= acc::DELETE;
    }
    if flags & flag::BACKUP_SEMANTICS != 0 {
        options |= opt::FILE_OPEN_FOR_BACKUP_INTENT;
    }
    if flags & flag::OPEN_REPARSE_POINT != 0 {
        options |= opt::FILE_OPEN_REPARSE_POINT;
    }
    let case = if flags & flag::POSIX_SEMANTICS != 0 { 0 } else { OBJ_CASE_INSENSITIVE };
    // No name: the NULL handle is STATUS_OBJECT_PATH_SYNTAX_BAD (161).
    let mut oa = ObjectAttributes::new(0, case);
    oa.root_directory = nt_types::narrow(original);
    let (mut h, mut iosb) = (0u64, IoStatusBlock::default());
    let s = imports::NtCreateFile(
        addr_of(&mut h),
        access,
        addr_of(&mut oa),
        addr_of(&mut iosb),
        0,
        0,
        share,
        d::FILE_OPEN,
        options,
        0,
        0,
    );
    if s != 0 {
        base::nt_error(s);
        return INVALID_HANDLE_VALUE;
    }
    h
}

/// `HANDLE CreateFile2(LPCWSTR lpFileName, DWORD dwDesiredAccess, DWORD dwShareMode,
/// DWORD dwCreationDisposition, LPCREATEFILE2_EXTENDED_PARAMETERS pCreateExParams)`
#[unsafe(no_mangle)]
pub extern "system" fn CreateFile2(name: Ptr, access: u32, share: u32, creation: u32, ex: Ptr) -> u64 {
    let name = nt_types::wide(name);
    let ex = nt_types::wide(ex);
    // The attributes, the flags and the security attributes; `dwSize` is
    // not checked.
    let ex = GuestPtr::<Createfile2ExtendedParameters>::new(ex);
    let (flags, sa) = if ex.is_null() {
        (0, 0)
    } else {
        let attributes = field!(ex, Createfile2ExtendedParameters.file_attributes).read();
        let flags = field!(ex, Createfile2ExtendedParameters.file_flags).read();
        (attributes | flags, field!(ex, Createfile2ExtendedParameters.security_attributes).read())
    };
    CreateFileW(nt_types::narrow(name), access, share, sa, creation, flags, 0)
}

/// `OVERLAPPED.Offset | OffsetHigh << 32`.
fn overlapped_offset(ov: u64) -> u64 {
    let ov = GuestPtr::<Overlapped>::new(ov);
    field!(ov, Overlapped.offset).read() as u64 | (field!(ov, Overlapped.offset_high).read() as u64) << 32
}

// An `OVERLAPPED`'s members (D260): `Internal` is the request's
// `IO_STATUS_BLOCK` status, `InternalHigh` its information,
// `Offset`/`OffsetHigh` the `LARGE_INTEGER` byte offset, then `hEvent`.

/// `STATUS_PENDING`.
pub(crate) const STATUS_PENDING: u32 = 0x0000_0103;
/// `ERROR_IO_PENDING`, `ERROR_IO_INCOMPLETE`.
const ERROR_IO_PENDING: u32 = 997;
const ERROR_IO_INCOMPLETE: u32 = 996;

/// `NT_ERROR(status)`.
pub(crate) fn nt_is_error(s: u32) -> bool {
    s >> 30 == 3
}

/// The `IO_STATUS_BLOCK` of a request that has not written it.
pub(crate) fn unwritten() -> IoStatusBlock {
    IoStatusBlock { status: nt_types::narrow(STATUS_PENDING as u64), information: 0 }
}

/// The status of a request of file `h` whose call returned `STATUS_PENDING`
/// although it has no `OVERLAPPED`, once the request has written `iosb`, which
/// was [`unwritten`] and is the caller's own (D1415).
pub(crate) fn settle(h: u64, iosb: &mut IoStatusBlock) -> u32 {
    let sleep = |time| {
        imports::NtDelayExecution(0, time);
    };
    guest_common::pended::settle(addr_of(iosb), |time| imports::NtWaitForSingleObject(h, 0, time), sleep)
}

/// `OVERLAPPED.Internal`'s status, as another thread publishes it.
fn ov_status(ov: u64) -> u32 {
    ptr::read_u32_volatile(field!(GuestPtr::<Overlapped>::new(ov), Overlapped.internal).addr())
}

/// `ReadFile`/`WriteFile`: the shared body. With an `OVERLAPPED` its own
/// members are the request's `IO_STATUS_BLOCK`, offset and event (D260),
/// so nothing of this frame is named by a request that pends.
fn transfer(write: bool, h: u64, buffer: u64, n: u32, count: u64, ov: u64) -> u32 {
    if count != 0 {
        write_u32(count, 0);
    }
    let call = |event: u64, ctx: u64, iosb: u64, offset: u64| {
        if write {
            imports::NtWriteFile(h, event, 0, ctx, iosb, buffer, n, offset, 0)
        } else {
            imports::NtReadFile(h, event, 0, ctx, iosb, buffer, n, offset, 0)
        }
    };
    if ov != 0 {
        let o = GuestPtr::<Overlapped>::new(ov);
        let event = nt_types::wide_s(field!(o, Overlapped.event).read());
        // The completion-port context, unless the event's low bit asks for
        // no packet (Task 12 posts packets).
        let ctx = if event & 1 != 0 { 0 } else { ov };
        field!(o, Overlapped.internal).write(nt_types::narrow(STATUS_PENDING as u64));
        let s = call(event, ctx, ov, field!(o, Overlapped.offset).addr());
        if s == STATUS_PENDING {
            return fail(ERROR_IO_PENDING);
        }
        if nt_is_error(s) {
            // STATUS_END_OF_FILE is ERROR_HANDLE_EOF.
            base::nt_error(s);
            return FALSE;
        }
        if !NtStatus(s).is_success() {
            // A warning (a message longer than the buffer, D284): FALSE with
            // ERROR_MORE_DATA and the count left 0; the OVERLAPPED has it
            // (observed).
            base::nt_error(s);
            return FALSE;
        }
        if count != 0 {
            write_u32(count, nt_types::wide(field!(o, Overlapped.internal_high).read()) as u32);
        }
        return TRUE;
    }
    let mut iosb = unwritten();
    let mut s = call(0, 0, addr_of(&mut iosb), 0);
    if s == STATUS_PENDING {
        // A pipe or a device opened for overlapped requests: any other file
        // opened so needs an explicit offset (D255).
        s = settle(h, &mut iosb);
    }
    if !write && s == NtStatus::END_OF_FILE.to_raw() {
        // At the end: TRUE with nothing read.
        return TRUE;
    }
    if !write && s == nt_types::console::STATUS_READ_ABORTED {
        // A console line Ctrl-C ended (D652 item 3): TRUE, nothing read,
        // ERROR_OPERATION_ABORTED, as ReadConsole.
        base::set_error(995);
    }
    if s != 0 && !NtStatus(s).is_success() {
        // A warning reports its count with the error (observed for
        // ERROR_MORE_DATA, D284).
        if !nt_is_error(s) && count != 0 {
            write_u32(count, nt_types::wide(iosb.information) as u32);
        }
        return bool_of(s);
    }
    if count != 0 {
        write_u32(count, nt_types::wide(iosb.information) as u32);
    }
    TRUE
}

/// `BOOL ReadFile(HANDLE hFile, LPVOID lpBuffer, DWORD nNumberOfBytesToRead,
/// LPDWORD lpNumberOfBytesRead, LPOVERLAPPED lpOverlapped)`. An OVERLAPPED
/// on a synchronous handle gives the offset, as on Windows; on an
/// asynchronous one it is the request (D260).
#[unsafe(no_mangle)]
pub extern "system" fn ReadFile(h: SPtr, buffer: Ptr, n: u32, read: Ptr, ov: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let buffer = nt_types::wide(buffer);
    let read = nt_types::wide(read);
    let ov = nt_types::wide(ov);
    transfer(false, h, buffer, n, read, ov)
}

/// `BOOL WriteFile(HANDLE hFile, LPCVOID lpBuffer, DWORD nNumberOfBytesToWrite,
/// LPDWORD lpNumberOfBytesWritten, LPOVERLAPPED lpOverlapped)`
#[unsafe(no_mangle)]
pub extern "system" fn WriteFile(h: SPtr, buffer: Ptr, n: u32, written: Ptr, ov: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let buffer = nt_types::wide(buffer);
    let written = nt_types::wide(written);
    let ov = nt_types::wide(ov);
    transfer(true, h, buffer, n, written, ov)
}

/// `BOOL GetOverlappedResultEx(HANDLE hFile, LPOVERLAPPED lpOverlapped,
/// LPDWORD lpNumberOfBytesTransferred, DWORD dwMilliseconds, BOOL bAlertable)`
/// (D260): waits on `hEvent`, or on the file when it is NULL, only while
/// `Internal` is `STATUS_PENDING`.
#[unsafe(no_mangle)]
pub extern "system" fn GetOverlappedResultEx(h: SPtr, ov: Ptr, count: Ptr, ms: u32, alertable: u32) -> u32 {
    let h = nt_types::wide_s(h);
    let ov = nt_types::wide(ov);
    let count = nt_types::wide(count);
    let o = GuestPtr::<Overlapped>::new(ov);
    if ov_status(ov) == STATUS_PENDING {
        if ms == 0 {
            return fail(ERROR_IO_INCOMPLETE);
        }
        let event = nt_types::wide_s(field!(o, Overlapped.event).read());
        let on = if event != 0 { event } else { h };
        match crate::sync::WaitForSingleObjectEx(nt_types::narrow(on), ms, alertable) {
            0 => {}
            crate::sync::WAIT_TIMEOUT => return fail(crate::sync::WAIT_TIMEOUT),
            crate::sync::WAIT_IO_COMPLETION => return fail(crate::sync::WAIT_IO_COMPLETION),
            // WAIT_FAILED: its error is set.
            _ => return FALSE,
        }
        if ov_status(ov) == STATUS_PENDING {
            // The event was set by someone else.
            return fail(ERROR_IO_INCOMPLETE);
        }
    }
    if count != 0 {
        write_u32(count, field!(o, Overlapped.internal_high).read() as u32);
    }
    bool_of(ov_status(ov))
}

/// `BOOL GetOverlappedResult(HANDLE hFile, LPOVERLAPPED lpOverlapped,
/// LPDWORD lpNumberOfBytesTransferred, BOOL bWait)`
#[unsafe(no_mangle)]
pub extern "system" fn GetOverlappedResult(h: SPtr, ov: Ptr, count: Ptr, wait: u32) -> u32 {
    let h = nt_types::wide_s(h);
    let ov = nt_types::wide(ov);
    let count = nt_types::wide(count);
    GetOverlappedResultEx(
        nt_types::narrow(h),
        nt_types::narrow(ov),
        nt_types::narrow(count),
        if wait != 0 { u32::MAX } else { 0 },
        FALSE,
    )
}

/// The APC routine of `ReadFileEx`/`WriteFileEx` (D260): on the initiating
/// thread at an alertable wait, `ApcRoutine(ApcContext, IoStatusBlock, 0)`
/// with the completion routine as the context and the `OVERLAPPED` as the
/// block.
pub(crate) extern "system" fn io_completion(routine: Ptr, ov: Ptr, _reserved: Ptr) {
    let (routine, ov) = (nt_types::wide(routine), nt_types::wide(ov));
    let error = imports::RtlNtStatusToDosError(ov_status(ov));
    let transferred = nt_types::wide(field!(GuestPtr::<Overlapped>::new(ov), Overlapped.internal_high).read());
    ptr::call3(routine, error as u64, transferred & 0xFFFF_FFFF, ov);
}

fn transfer_ex(write: bool, h: u64, buffer: u64, n: u32, ov: u64, routine: u64) -> u32 {
    if ov == 0 || routine == 0 {
        return fail(err::INVALID_PARAMETER);
    }
    let o = GuestPtr::<Overlapped>::new(ov);
    field!(o, Overlapped.internal).write(nt_types::narrow(STATUS_PENDING as u64));
    let apc = io_completion as extern "system" fn(Ptr, Ptr, Ptr) as usize as u64;
    let offset = field!(o, Overlapped.offset).addr();
    let s = if write {
        imports::NtWriteFile(h, 0, apc, routine, ov, buffer, n, offset, 0)
    } else {
        imports::NtReadFile(h, 0, apc, routine, ov, buffer, n, offset, 0)
    };
    if nt_is_error(s) {
        base::nt_error(s);
        return FALSE;
    }
    // ERROR_SUCCESS when pending or done; a warning's error otherwise.
    base::set_error(if s == STATUS_PENDING || s == 0 { err::SUCCESS } else { imports::RtlNtStatusToDosError(s) });
    TRUE
}

/// `BOOL ReadFileEx(HANDLE hFile, LPVOID lpBuffer, DWORD nNumberOfBytesToRead,
/// LPOVERLAPPED lpOverlapped, LPOVERLAPPED_COMPLETION_ROUTINE lpCompletionRoutine)`
/// (D260): the routine runs on this thread at an alertable wait.
#[unsafe(no_mangle)]
pub extern "system" fn ReadFileEx(h: SPtr, buffer: Ptr, n: u32, ov: Ptr, routine: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let buffer = nt_types::wide(buffer);
    let ov = nt_types::wide(ov);
    let routine = nt_types::wide(routine);
    transfer_ex(false, h, buffer, n, ov, routine)
}

/// `BOOL WriteFileEx(HANDLE hFile, LPCVOID lpBuffer, DWORD nNumberOfBytesToWrite,
/// LPOVERLAPPED lpOverlapped, LPOVERLAPPED_COMPLETION_ROUTINE lpCompletionRoutine)`
#[unsafe(no_mangle)]
pub extern "system" fn WriteFileEx(h: SPtr, buffer: Ptr, n: u32, ov: Ptr, routine: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let buffer = nt_types::wide(buffer);
    let ov = nt_types::wide(ov);
    let routine = nt_types::wide(routine);
    transfer_ex(true, h, buffer, n, ov, routine)
}

/// `BOOL CancelIoEx(HANDLE hFile, LPOVERLAPPED lpOverlapped)`: through
/// `NtCancelIoFileEx` (D258): the requests on the file from any thread of
/// the process, or the one whose `OVERLAPPED` is given; FALSE with
/// `ERROR_NOT_FOUND` when none was reached. A successful cancel is only a
/// request: the operation completes later.
#[unsafe(no_mangle)]
pub extern "system" fn CancelIoEx(h: SPtr, ov: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let ov = nt_types::wide(ov);
    let mut iosb = IoStatusBlock::default();
    bool_of(imports::NtCancelIoFileEx(h, ov, addr_of(&mut iosb)))
}

/// `BOOL CancelIo(HANDLE hFile)`: through `NtCancelIoFile` (D261): the
/// requests this thread issued on the file; it does not wait for them.
#[unsafe(no_mangle)]
pub extern "system" fn CancelIo(h: SPtr) -> u32 {
    let h = nt_types::wide_s(h);
    let mut iosb = IoStatusBlock::default();
    bool_of(imports::NtCancelIoFile(h, addr_of(&mut iosb)))
}

/// `BOOL CancelSynchronousIo(HANDLE hThread)`: through
/// `NtCancelSynchronousIoFile` (D362): the synchronous request the thread
/// waits in (a pipe read, `ConnectNamedPipe`, a directory change wait, a
/// flush); FALSE with `ERROR_NOT_FOUND` when it waits in none. The handle
/// needs `THREAD_TERMINATE`. A successful cancel is only a request: the
/// operation may still complete.
#[unsafe(no_mangle)]
pub extern "system" fn CancelSynchronousIo(thread: SPtr) -> u32 {
    let thread = nt_types::wide_s(thread);
    let mut iosb = IoStatusBlock::default();
    bool_of(imports::NtCancelSynchronousIoFile(thread, 0, addr_of(&mut iosb)))
}

/// Query an information class into a stack buffer.
pub(crate) fn query<const N: usize>(h: u64, class: u32) -> Result<[u64; N], u32> {
    let mut buf = [0u64; N];
    let mut iosb = IoStatusBlock::default();
    let s = imports::NtQueryInformationFile(h, addr_of(&mut iosb), addr_of(&mut buf), (8 * N) as u32, class);
    if NtStatus(s).is_success() { Ok(buf) } else { Err(s) }
}

pub(crate) fn set_info(h: u64, class: u32, data: u64, len: u32) -> u32 {
    let mut iosb = IoStatusBlock::default();
    imports::NtSetInformationFile(h, addr_of(&mut iosb), data, len, class)
}

/// `BOOL SetFileValidData(HANDLE hFile, LONGLONG ValidDataLength)` (D302):
/// `FileValidDataLengthInformation`; no minwine handle holds
/// `SeManageVolumePrivilege`, so a writable handle gets
/// `ERROR_PRIVILEGE_NOT_HELD`.
#[unsafe(no_mangle)]
pub extern "system" fn SetFileValidData(h: SPtr, length: i64) -> u32 {
    let h = nt_types::wide_s(h);
    let mut v = length;
    base::bool_of(set_info(h, ic::FILE_VALID_DATA_LENGTH_INFORMATION, addr_of(&mut v), 8))
}

/// The file's end of file.
fn size_of(h: u64) -> Result<u64, u32> {
    query::<3>(h, ic::FILE_STANDARD_INFORMATION).map(|b| b[1])
}

/// `BOOL GetFileSizeEx(HANDLE hFile, PLARGE_INTEGER lpFileSize)`
#[unsafe(no_mangle)]
pub extern "system" fn GetFileSizeEx(h: SPtr, size: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let size = nt_types::wide(size);
    match size_of(h) {
        Ok(n) => {
            write_u64(size, n);
            TRUE
        }
        Err(s) => bool_of(s),
    }
}

/// `INVALID_FILE_SIZE`.
const INVALID_FILE_SIZE: u32 = u32::MAX;

/// `DWORD GetFileSize(HANDLE hFile, LPDWORD lpFileSizeHigh)`
#[unsafe(no_mangle)]
pub extern "system" fn GetFileSize(h: SPtr, high: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let high = nt_types::wide(high);
    match size_of(h) {
        Ok(n) => {
            if high != 0 {
                write_u32(high, (n >> 32) as u32);
            }
            if n as u32 == INVALID_FILE_SIZE {
                base::set_error(err::SUCCESS);
            }
            n as u32
        }
        Err(s) => {
            base::nt_error(s);
            INVALID_FILE_SIZE
        }
    }
}

/// `BOOL SetFilePointerEx(HANDLE hFile, LARGE_INTEGER liDistanceToMove,
/// PLARGE_INTEGER lpNewFilePointer, DWORD dwMoveMethod)`
#[unsafe(no_mangle)]
pub extern "system" fn SetFilePointerEx(h: SPtr, distance: i64, new: Ptr, method: u32) -> u32 {
    let h = nt_types::wide_s(h);
    let new = nt_types::wide(new);
    let start = match method {
        0 => 0, // FILE_BEGIN
        1 => match query::<1>(h, ic::FILE_POSITION_INFORMATION) {
            Ok(b) => b[0] as i64,
            Err(s) => return bool_of(s),
        },
        2 => match size_of(h) {
            Ok(n) => n as i64,
            Err(s) => return bool_of(s),
        },
        _ => return fail(err::INVALID_PARAMETER),
    };
    let Some(pos) = start.checked_add(distance) else { return fail(err::INVALID_PARAMETER) };
    if pos < 0 {
        return fail(err::NEGATIVE_SEEK);
    }
    let mut p = pos as u64;
    let s = set_info(h, ic::FILE_POSITION_INFORMATION, addr_of(&mut p), 8);
    if s != 0 {
        return bool_of(s);
    }
    if new != 0 {
        write_u64(new, pos as u64);
    }
    TRUE
}

/// `INVALID_SET_FILE_POINTER`.
const INVALID_SET_FILE_POINTER: u32 = u32::MAX;

/// `DWORD SetFilePointer(HANDLE hFile, LONG lDistanceToMove, PLONG lpDistanceToMoveHigh,
/// DWORD dwMoveMethod)`
#[unsafe(no_mangle)]
pub extern "system" fn SetFilePointer(h: SPtr, low: i32, high: Ptr, method: u32) -> u32 {
    let h = nt_types::wide_s(h);
    let high = nt_types::wide(high);
    let distance = if high != 0 { (read_u32(high) as i64) << 32 | low as u32 as i64 } else { low as i64 };
    let mut new = 0u64;
    if SetFilePointerEx(nt_types::narrow(h), distance, nt_types::narrow(addr_of(&mut new)), method) == FALSE {
        return INVALID_SET_FILE_POINTER;
    }
    if high != 0 {
        write_u32(high, (new >> 32) as u32);
    }
    if new as u32 == INVALID_SET_FILE_POINTER {
        base::set_error(err::SUCCESS);
    }
    new as u32
}

/// `BOOL SetEndOfFile(HANDLE hFile)`: at the file pointer.
#[unsafe(no_mangle)]
pub extern "system" fn SetEndOfFile(h: SPtr) -> u32 {
    let h = nt_types::wide_s(h);
    let mut pos = match query::<1>(h, ic::FILE_POSITION_INFORMATION) {
        Ok(b) => b[0],
        Err(s) => return bool_of(s),
    };
    let s = set_info(h, ic::FILE_END_OF_FILE_INFORMATION, addr_of(&mut pos), 8);
    if s != 0 {
        return bool_of(s);
    }
    bool_of(set_info(h, ic::FILE_ALLOCATION_INFORMATION, addr_of(&mut pos), 8))
}

/// `BOOL FlushFileBuffers(HANDLE hFile)`
#[unsafe(no_mangle)]
pub extern "system" fn FlushFileBuffers(h: SPtr) -> u32 {
    let h = nt_types::wide_s(h);
    let mut iosb = IoStatusBlock::default();
    bool_of(imports::NtFlushBuffersFile(h, addr_of(&mut iosb)))
}

/// The device type of a handle (`FileFsDeviceInformation`).
pub(crate) fn device_type(h: u64) -> Result<u32, u32> {
    let mut info = [0u32; 2];
    let mut iosb = IoStatusBlock::default();
    let s = imports::NtQueryVolumeInformationFile(h, addr_of(&mut iosb), addr_of(&mut info), 8, fs_class::DEVICE);
    if s != 0 { Err(s) } else { Ok(info[0]) }
}

/// `DWORD GetFileType(HANDLE hFile)`: `FILE_TYPE_DISK` (1), `CHAR` (2),
/// `PIPE` (3) or `UNKNOWN` (0).
#[unsafe(no_mangle)]
pub extern "system" fn GetFileType(h: SPtr) -> u32 {
    let h = nt_types::wide_s(h);
    match device_type(h) {
        Ok(device::DISK) => 1,
        Ok(device::NULL | device::CONSOLE | device::SERIAL_PORT) => 2,
        Ok(device::NAMED_PIPE) => 3,
        Ok(_) => {
            base::set_error(err::SUCCESS);
            0
        }
        Err(s) => {
            base::nt_error(s);
            0
        }
    }
}

/// `BOOL GetFileInformationByHandle(HANDLE hFile, LPBY_HANDLE_FILE_INFORMATION lpFileInformation)`
#[unsafe(no_mangle)]
pub extern "system" fn GetFileInformationByHandle(h: SPtr, info: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let info = nt_types::wide(info);
    // FILE_ALL_INFORMATION's fixed part; a long name is cut with
    // STATUS_BUFFER_OVERFLOW, which is fine here.
    let mut all = [0u64; 16];
    let mut iosb = IoStatusBlock::default();
    let s = imports::NtQueryInformationFile(h, addr_of(&mut iosb), addr_of(&mut all), 128, ic::FILE_ALL_INFORMATION);
    if s != 0 && s != NtStatus::BUFFER_OVERFLOW.to_raw() {
        return bool_of(s);
    }
    let mut vol = [0u32; 6];
    let mut iosb = IoStatusBlock::default();
    let s = imports::NtQueryVolumeInformationFile(h, addr_of(&mut iosb), addr_of(&mut vol), 24, fs_class::VOLUME);
    if s != 0 && s != NtStatus::BUFFER_OVERFLOW.to_raw() {
        return bool_of(s);
    }
    // FILE_ALL_INFORMATION: basic (times at 0..32, attributes at 32),
    // standard (allocation 40, end of file 48, links 56), internal (64).
    // Every byte of the 52 is written, as one store.
    let eof = all[6];
    GuestPtr::<ByHandleFileInformation>::new(info).write(ByHandleFileInformation {
        file_attributes: all[4] as u32,
        creation_time: FileTime::from_ticks(all[0]),
        last_access_time: FileTime::from_ticks(all[1]),
        last_write_time: FileTime::from_ticks(all[2]),
        volume_serial_number: vol[2],
        file_size_high: (eof >> 32) as u32,
        file_size_low: eof as u32,
        number_of_links: all[7] as u32,
        file_index_high: (all[8] >> 32) as u32,
        file_index_low: all[8] as u32,
    });
    TRUE
}

/// The NT class for a `FILE_INFO_BY_HANDLE_CLASS` query: (class, is a
/// directory scan, restart).
fn by_handle_class(class: u32) -> Option<(u32, bool, bool)> {
    Some(match class {
        0 => (ic::FILE_BASIC_INFORMATION, false, false),
        1 => (ic::FILE_STANDARD_INFORMATION, false, false),
        2 => (ic::FILE_NAME_INFORMATION, false, false),
        9 => (ic::FILE_ATTRIBUTE_TAG_INFORMATION, false, false),
        10 => (ic::FILE_ID_BOTH_DIRECTORY_INFORMATION, true, false),
        11 => (ic::FILE_ID_BOTH_DIRECTORY_INFORMATION, true, true),
        14 => (ic::FILE_FULL_DIRECTORY_INFORMATION, true, false),
        15 => (ic::FILE_FULL_DIRECTORY_INFORMATION, true, true),
        17 => (ic::FILE_ALIGNMENT_INFORMATION, false, false),
        18 => (ic::FILE_ID_INFORMATION, false, false),
        24 => (ic::FILE_NORMALIZED_NAME_INFORMATION, false, false),
        _ => return None,
    })
}

/// `BOOL GetFileInformationByHandleEx(HANDLE hFile, FILE_INFO_BY_HANDLE_CLASS
/// FileInformationClass, LPVOID lpFileInformation, DWORD dwBufferSize)`
#[unsafe(no_mangle)]
pub extern "system" fn GetFileInformationByHandleEx(h: SPtr, class: u32, info: Ptr, size: u32) -> u32 {
    let h = nt_types::wide_s(h);
    let info = nt_types::wide(info);
    let Some((nt, dir, restart)) = by_handle_class(class) else { return fail(err::INVALID_PARAMETER) };
    let mut iosb = IoStatusBlock::default();
    let s = if dir {
        imports::NtQueryDirectoryFile(h, 0, 0, 0, addr_of(&mut iosb), info, size, nt, 0, 0, restart as u8)
    } else {
        imports::NtQueryInformationFile(h, addr_of(&mut iosb), info, size, nt)
    };
    if s == NtStatus::BUFFER_OVERFLOW.to_raw() {
        return fail(err::MORE_DATA);
    }
    bool_of(s)
}

/// The NT class of a `SetFileInformationByHandle` class.
fn set_class(class: u32) -> Option<u32> {
    Some(match class {
        0 => ic::FILE_BASIC_INFORMATION,
        3 => ic::FILE_RENAME_INFORMATION,
        4 => ic::FILE_DISPOSITION_INFORMATION,
        5 => ic::FILE_ALLOCATION_INFORMATION,
        6 => ic::FILE_END_OF_FILE_INFORMATION,
        21 => ic::FILE_DISPOSITION_INFORMATION_EX,
        22 => ic::FILE_RENAME_INFORMATION_EX,
        _ => return None,
    })
}

/// `BOOL SetFileInformationByHandle(HANDLE hFile, FILE_INFO_BY_HANDLE_CLASS
/// FileInformationClass, LPVOID lpFileInformation, DWORD dwBufferSize)`. A
/// rename target that is a DOS path is converted to its NT path.
#[unsafe(no_mangle)]
pub extern "system" fn SetFileInformationByHandle(h: SPtr, class: u32, info: Ptr, size: u32) -> u32 {
    let h = nt_types::wide_s(h);
    let info = nt_types::wide(info);
    let Some(nt) = set_class(class) else { return fail(err::INVALID_PARAMETER) };
    if nt != ic::FILE_RENAME_INFORMATION && nt != ic::FILE_RENAME_INFORMATION_EX {
        return bool_of(set_info(h, nt, info, size));
    }
    const NAME: u64 = core::mem::size_of::<FileRenameInformation>() as u64;
    if (size as u64) < NAME {
        return fail(err::INVALID_PARAMETER);
    }
    let fri = GuestPtr::<FileRenameInformation>::new(info);
    let len = field!(fri, FileRenameInformation.file_name_length).read() as usize / 2;
    let name = info + NAME;
    let has_sep = (0..len).any(|i| GuestPtr::<u16>::new(name).add(i).read() == b'\\' as u16);
    if !has_sep || field!(fri, FileRenameInformation.root_directory).read() != 0 {
        return bool_of(set_info(h, nt, info, size));
    }
    // A full DOS path: convert it, then build the information again.
    let Some(z) = HeapBlock::new(2 * (len as u64 + 1)) else { return fail(err::NOT_ENOUGH_MEMORY) };
    ptr::copy(z.addr(), name, 2 * len as u64);
    GuestPtr::<u16>::new(z.addr()).add(len).write(0);
    let p = match NtPath::new(z.addr()) {
        Ok(p) => p,
        Err(s) => return bool_of(s),
    };
    let n = p.us.length as u64;
    let Some(b) = HeapBlock::new(NAME + n + 2) else { return fail(err::NOT_ENOUGH_MEMORY) };
    // The program's flags (all four bytes), hole and root, with the NT
    // name's length: the 20 bytes are written as one store.
    GuestPtr::<FileRenameInformation>::new(b.addr())
        .write(FileRenameInformation { file_name_length: n as u32, ..fri.read() });
    ptr::copy(b.addr() + NAME, p.us.buffer.addr(), n);
    bool_of(set_info(h, nt, b.addr(), (NAME + n) as u32))
}

/// `BOOL GetFileTime(HANDLE hFile, LPFILETIME lpCreationTime, LPFILETIME lpLastAccessTime,
/// LPFILETIME lpLastWriteTime)`
#[unsafe(no_mangle)]
pub extern "system" fn GetFileTime(h: SPtr, creation: Ptr, access: Ptr, write: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let creation = nt_types::wide(creation);
    let access = nt_types::wide(access);
    let write = nt_types::wide(write);
    let b = match query::<5>(h, ic::FILE_BASIC_INFORMATION) {
        Ok(b) => b,
        Err(s) => return bool_of(s),
    };
    for (i, p) in [creation, access, write].iter().enumerate() {
        if *p != 0 {
            write_u64(*p, b[i]);
        }
    }
    TRUE
}

/// `BOOL SetFileTime(HANDLE hFile, const FILETIME *lpCreationTime,
/// const FILETIME *lpLastAccessTime, const FILETIME *lpLastWriteTime)`
#[unsafe(no_mangle)]
pub extern "system" fn SetFileTime(h: SPtr, creation: Ptr, access: Ptr, write: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let creation = nt_types::wide(creation);
    let access = nt_types::wide(access);
    let write = nt_types::wide(write);
    let mut b = [0u64; 5];
    for (i, p) in [creation, access, write].iter().enumerate() {
        if *p != 0 {
            b[i] = read_u64(*p);
        }
    }
    bool_of(set_info(h, ic::FILE_BASIC_INFORMATION, addr_of(&mut b), 40))
}

/// `LOCKFILE_FAIL_IMMEDIATELY`, `LOCKFILE_EXCLUSIVE_LOCK`.
const LOCK_FAIL_IMMEDIATELY: u32 = 1;
const LOCK_EXCLUSIVE: u32 = 2;

/// `ov`: `LockFileEx`'s `OVERLAPPED`, which gets the final status (D288 rule
/// 13): `InternalHigh` 0, then `Internal` (D263's order). minwine's lock call
/// completes before it returns (a waiting lock waits on this thread, D288).
fn lock(h: u64, offset: u64, length: u64, flags: u32, ov: u64) -> u32 {
    let (mut off, mut len, mut iosb) = (offset, length, IoStatusBlock::default());
    let s = imports::NtLockFile(
        h,
        0,
        0,
        0,
        addr_of(&mut iosb),
        addr_of(&mut off),
        addr_of(&mut len),
        0,
        (flags & LOCK_FAIL_IMMEDIATELY != 0) as u8,
        (flags & LOCK_EXCLUSIVE != 0) as u8,
    );
    if ov != 0 {
        let ov = GuestPtr::<Overlapped>::new(ov);
        field!(ov, Overlapped.internal_high).write(0);
        field!(ov, Overlapped.internal).write(nt_types::narrow(s as u64));
    }
    bool_of(s)
}

fn unlock(h: u64, offset: u64, length: u64) -> u32 {
    let (mut off, mut len, mut iosb) = (offset, length, IoStatusBlock::default());
    bool_of(imports::NtUnlockFile(h, addr_of(&mut iosb), addr_of(&mut off), addr_of(&mut len), 0))
}

fn dwords(low: u32, high: u32) -> u64 {
    (high as u64) << 32 | low as u64
}

/// `BOOL LockFile(HANDLE hFile, DWORD dwFileOffsetLow, DWORD dwFileOffsetHigh,
/// DWORD nNumberOfBytesToLockLow, DWORD nNumberOfBytesToLockHigh)`
#[unsafe(no_mangle)]
pub extern "system" fn LockFile(h: SPtr, off_lo: u32, off_hi: u32, len_lo: u32, len_hi: u32) -> u32 {
    let h = nt_types::wide_s(h);
    lock(h, dwords(off_lo, off_hi), dwords(len_lo, len_hi), LOCK_FAIL_IMMEDIATELY | LOCK_EXCLUSIVE, 0)
}

/// `BOOL LockFileEx(HANDLE hFile, DWORD dwFlags, DWORD dwReserved,
/// DWORD nNumberOfBytesToLockLow, DWORD nNumberOfBytesToLockHigh, LPOVERLAPPED lpOverlapped)`
#[unsafe(no_mangle)]
pub extern "system" fn LockFileEx(h: SPtr, flags: u32, reserved: u32, len_lo: u32, len_hi: u32, ov: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let ov = nt_types::wide(ov);
    if reserved != 0 || ov == 0 {
        return fail(err::INVALID_PARAMETER);
    }
    lock(h, overlapped_offset(ov), dwords(len_lo, len_hi), flags, ov)
}

/// `BOOL UnlockFile(HANDLE hFile, DWORD dwFileOffsetLow, DWORD dwFileOffsetHigh,
/// DWORD nNumberOfBytesToUnlockLow, DWORD nNumberOfBytesToUnlockHigh)`
#[unsafe(no_mangle)]
pub extern "system" fn UnlockFile(h: SPtr, off_lo: u32, off_hi: u32, len_lo: u32, len_hi: u32) -> u32 {
    let h = nt_types::wide_s(h);
    unlock(h, dwords(off_lo, off_hi), dwords(len_lo, len_hi))
}

/// `BOOL UnlockFileEx(HANDLE hFile, DWORD dwReserved, DWORD nNumberOfBytesToUnlockLow,
/// DWORD nNumberOfBytesToUnlockHigh, LPOVERLAPPED lpOverlapped)`
#[unsafe(no_mangle)]
pub extern "system" fn UnlockFileEx(h: SPtr, reserved: u32, len_lo: u32, len_hi: u32, ov: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let ov = nt_types::wide(ov);
    if reserved != 0 || ov == 0 {
        return fail(err::INVALID_PARAMETER);
    }
    unlock(h, overlapped_offset(ov), dwords(len_lo, len_hi))
}

/// `DWORD GetFinalPathNameByHandleW(HANDLE hFile, LPWSTR lpszFilePath, DWORD cchFilePath,
/// DWORD dwFlags)`: `VOLUME_NAME_DOS` (0) gives `\\?\C:\...` or Z:,
/// `VOLUME_NAME_NT` (2) the native volume name, `VOLUME_NAME_NONE` (4) the path below
/// the volume. `VOLUME_NAME_GUID` (1) is not supported.
#[unsafe(no_mangle)]
pub extern "system" fn GetFinalPathNameByHandleW(h: SPtr, out: Ptr, size: u32, flags: u32) -> u32 {
    let h = nt_types::wide_s(h);
    let out = nt_types::wide(out);
    if !matches!(flags & 7, 0 | 2 | 4) {
        base::set_error(err::INVALID_PARAMETER);
        return 0;
    }
    let Some(buf) = HeapBlock::new(16 + 2 * 32768) else {
        base::set_error(err::NOT_ENOUGH_MEMORY);
        return 0;
    };
    // Keep file-handle/type validation: named synchronization objects also
    // have an ObjectNameInformation string, but cannot name a final file path.
    let mut iosb = IoStatusBlock::default();
    let s =
        imports::NtQueryInformationFile(h, addr_of(&mut iosb), buf.addr(), 16 + 2 * 32768, ic::FILE_NAME_INFORMATION);
    if s != 0 {
        base::nt_error(s);
        return 0;
    }
    let s = imports::NtQueryObject(h, nt_types::file::object_class::NAME, buf.addr(), 16 + 2 * 32768, 0);
    if s != 0 {
        base::nt_error(s);
        return 0;
    }
    // `OBJECT_NAME_INFORMATION`: a `UNICODE_STRING`, its text after it.
    let name = GuestPtr::<UnicodeString>::new(buf.addr()).read();
    let full = name.buffer.addr();
    let full_len = name.length as usize / 2;
    let device = r"\Device\HarddiskVolume1";
    let prefix_len = device.len();
    if full_len < prefix_len
        || !device
            .bytes()
            .take(prefix_len - 1)
            .enumerate()
            .all(|(i, c)| GuestPtr::<u16>::new(full).add(i).read() == c as u16)
    {
        base::nt_error(NtStatus::INVALID_DEVICE_REQUEST.to_raw());
        return 0;
    }
    let drive = match GuestPtr::<u16>::new(full).add(prefix_len - 1).read() {
        0x31 => b'C' as u16,
        0x32 => b'Z' as u16,
        _ => {
            base::set_error(err::PATH_NOT_FOUND);
            return 0;
        }
    };
    let dos = [b'\\' as u16, b'\\' as u16, b'?' as u16, b'\\' as u16, drive, b':' as u16];
    let (name, name_len, prefix): (u64, usize, &[u16]) = match flags & 7 {
        0 => (full + 2 * prefix_len as u64, full_len - prefix_len, &dos),
        2 => (full, full_len, &[]),
        _ => (full + 2 * prefix_len as u64, full_len - prefix_len, &[]),
    };
    let total = prefix.len() + name_len;
    if total + 1 > size as usize {
        return (total + 1) as u32;
    }
    let mut at = out;
    for &c in prefix {
        ptr::write_u16(at, c);
        at += 2;
    }
    ptr::copy(at, name, 2 * name_len as u64);
    GuestPtr::<u16>::new(at).add(name_len).write(0);
    total as u32
}

/// `DWORD GetFinalPathNameByHandleA(...)`
#[unsafe(no_mangle)]
pub extern "system" fn GetFinalPathNameByHandleA(h: SPtr, out: Ptr, size: u32, flags: u32) -> u32 {
    let h = nt_types::wide_s(h);
    let out = nt_types::wide(out);
    let Some(w) = HeapBlock::new(2 * 32800) else {
        base::set_error(err::NOT_ENOUGH_MEMORY);
        return 0;
    };
    let n = GetFinalPathNameByHandleW(nt_types::narrow(h), nt_types::narrow(w.addr()), 32800, flags);
    if n == 0 || n >= 32800 {
        return n;
    }
    base::to_ansi(w.addr(), n as usize, out, size as usize) as u32
}
