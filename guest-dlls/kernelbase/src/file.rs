//! Files by handle: `CreateFile`, `ReadFile`, `WriteFile`, pointers, sizes, types,
//! information classes, times, locks and final paths (D1444).

use alloc::vec::Vec;

use guest_common::atomic::Atomic;
use guest_common::field;
use nt_types::abi::{
    ByHandleFileInformation, Createfile2ExtendedParameters, FileRenameInformation, FileTime, IoStatusBlock,
    ObjectAttributes, Overlapped, SecurityAttributes, UnicodeString,
};
use nt_types::file::{
    access as acc, attribute, device, disposition, fs_class, info_class as ic, object_class, options as opt, share,
};
use nt_types::{NtStatus, narrow, wide};

use crate::answer::*;
use crate::handle::{FileHandle, Handle, Socket};
use crate::imports::ProcessHeap;
use crate::io::{self, overlapped, waited};
use crate::nt::{
    self, Basic, Completion, Creation, IoApc, IoContext, OBJ_CASE_INSENSITIVE, Standard, imports as ntdll,
};
use crate::owned::{File, query, set};
use crate::ptr::{self, FnPtr, GuestPtr, GuestSlice, Pod};
use crate::sync::{WAIT_IO_COMPLETION, WAIT_TIMEOUT, WaitForSingleObjectEx};
use crate::text::*;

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

/// What every open asks for beside what the program does.
const ALWAYS: u32 = acc::SYNCHRONIZE | acc::FILE_READ_ATTRIBUTES;

/// How a name is looked up (`OBJ_*`).
fn lookup(flags: u32) -> u32 {
    if flags & flag::POSIX_SEMANTICS != 0 { 0 } else { OBJ_CASE_INSENSITIVE }
}

/// The file that `CreateFile` opens. The last error of a success says whether
/// `CREATE_ALWAYS` and `OPEN_ALWAYS` found the file there.
pub(crate) fn open<T: Char>(
    name: GuestPtr<T>,
    access: u32,
    share: u32,
    security: GuestPtr<SecurityAttributes>,
    creation: Creation,
    flags: u32,
) -> R<File> {
    let writes = access & (acc::GENERIC_WRITE | acc::FILE_WRITE_DATA | acc::GENERIC_ALL) != 0;
    if creation == Creation::TruncateExisting && !writes {
        return Err(Win32::INVALID_PARAMETER);
    }
    let lookup = lookup(flags) | nt::inherit(security);
    let (options, extra) = create_options(flags);
    let create = nt::Create {
        access: access | ALWAYS | extra,
        attributes: flags & nt_types::file::FILE_ATTRIBUTE_VALID_FLAGS & !attribute::DIRECTORY,
        share,
        disposition: creation.disposition(),
        options,
    };
    // The program's text, read once: another thread may change it.
    let name = Text::optional(name)?;
    let mut path = u16::path(ptr_of(&name))?;
    let made = create.file(&mut path.attributes(lookup));
    let (file, was_there) = made.map_err(|status| match status {
        NtStatus::OBJECT_NAME_COLLISION if creation == Creation::New => FILE_EXISTS,
        // What the program wrote decides, and only a backslash: "there/" and "C:" stand for
        // the same folders as "there\" and "C:\", but are refused (run B36).
        NtStatus::FILE_IS_A_DIRECTORY if name.is_some_and(|name| name.units().last() == Some(&0x5C)) => {
            Win32::PATH_NOT_FOUND
        }
        status => of_status(status),
    })?;
    let says = matches!(creation, Creation::Always | Creation::OpenAlways);
    set_last(if says && was_there { Win32::ALREADY_EXISTS } else { Win32::SUCCESS });
    Ok(file)
}

/// `CreateFile`.
pub(crate) fn create_file<T: Char>(
    name: GuestPtr<T>,
    access: u32,
    share: u32,
    security: GuestPtr<SecurityAttributes>,
    creation: u32,
    flags: u32,
) -> FileHandle {
    let creation = Creation::of(creation).ok_or(Win32::INVALID_PARAMETER);
    let file = creation.and_then(|creation| open(name, access, share, security, creation, flags));
    or_invalid(file.map(File::into_handle))
}

/// The file at `path`, for [`read_at`].
pub(crate) fn open_to_read(path: GuestPtr<u16>) -> R<File> {
    open(path, acc::GENERIC_READ, share::VALID, GuestPtr::null(), Creation::OpenExisting, 0)
}

/// Fill `to` with the bytes from offset `at` of `file`: `ERROR_HANDLE_EOF` when it
/// has fewer.
pub(crate) fn read_at(file: &File, mut at: u64, to: &mut [u8]) -> R<()> {
    if to.is_empty() {
        return Ok(());
    }
    let (length, buffer, at) = (to.len() as u32, ptr::start_of_mut(to), GuestPtr::of(&mut at));
    let (h, none) = (file.handle(), IoContext::NONE);
    let (status, bytes) = waited(h, |iosb| {
        ntdll::NtReadFile(h, Handle::NULL, FnPtr::null(), none, iosb, buffer, length, at, GuestPtr::null())
    });
    check(status)?;
    if bytes == length { Ok(()) } else { Err(HANDLE_EOF) }
}

/// `HANDLE CreateFileW(LPCWSTR lpFileName, DWORD dwDesiredAccess, DWORD dwShareMode,
/// LPSECURITY_ATTRIBUTES lpSecurityAttributes, DWORD dwCreationDisposition,
/// DWORD dwFlagsAndAttributes, HANDLE hTemplateFile)`: the template is not looked at.
#[unsafe(no_mangle)]
pub extern "system" fn CreateFileW(
    name: GuestPtr<u16>,
    access: u32,
    share: u32,
    security: GuestPtr<SecurityAttributes>,
    creation: u32,
    flags: u32,
    _template: FileHandle,
) -> FileHandle {
    create_file(name, access, share, security, creation, flags)
}

/// `HANDLE CreateFileA(...)`
#[unsafe(no_mangle)]
pub extern "system" fn CreateFileA(
    name: GuestPtr<u8>,
    access: u32,
    share: u32,
    security: GuestPtr<SecurityAttributes>,
    creation: u32,
    flags: u32,
    _template: FileHandle,
) -> FileHandle {
    create_file(name, access, share, security, creation, flags)
}

/// `HANDLE ReOpenFile(HANDLE hOriginalFile, DWORD dwDesiredAccess, DWORD dwShareMode,
/// DWORD dwFlagsAndAttributes)`: a new open of the file `original` names,
/// relative to it with no name (D833). Attribute and `SECURITY_*` bits are
/// `ERROR_INVALID_PARAMETER`; a directory is refused (always
/// `FILE_NON_DIRECTORY_FILE`); the sharing checks are a new open's.
#[unsafe(no_mangle)]
pub extern "system" fn ReOpenFile(original: FileHandle, access: u32, share: u32, flags: u32) -> FileHandle {
    // Attributes, SECURITY_SQOS_PRESENT and the SQOS level bits (run
    // 48995863837: FILE_ATTRIBUTE_NORMAL, _HIDDEN and SECURITY_* are 87).
    if flags & 0x001F_FFFF != 0 {
        return or_invalid(Err(Win32::INVALID_PARAMETER));
    }
    let (options, extra) = create_options(flags);
    let create = nt::Create {
        access: access | ALWAYS | extra,
        attributes: 0,
        share,
        disposition: disposition::FILE_OPEN,
        options: options | opt::FILE_NON_DIRECTORY_FILE,
    };
    // No name: the NULL handle is STATUS_OBJECT_PATH_SYNTAX_BAD (161).
    let mut attributes = ObjectAttributes::new(0, lookup(flags));
    attributes.root_directory = narrow(original.wide());
    or_invalid(create.file(&mut attributes).map(|(file, _)| file.into_handle()).map_err(of_status))
}

/// `HANDLE CreateFile2(LPCWSTR lpFileName, DWORD dwDesiredAccess, DWORD dwShareMode,
/// DWORD dwCreationDisposition, LPCREATEFILE2_EXTENDED_PARAMETERS pCreateExParams)`
#[unsafe(no_mangle)]
pub extern "system" fn CreateFile2(
    name: GuestPtr<u16>,
    access: u32,
    share: u32,
    creation: u32,
    parameters: GuestPtr<Createfile2ExtendedParameters>,
) -> FileHandle {
    // `dwSize` is not checked.
    let extended = Extended::of(parameters);
    create_file(name, access, share, extended.security, creation, extended.attributes | extended.flags)
}

/// What is read of the parameters of `CreateFile2` and `CreateFile3`.
pub(crate) struct Extended {
    pub attributes: u32,
    pub flags: u32,
    pub security: GuestPtr<SecurityAttributes>,
}

impl Extended {
    /// NULL is nothing special.
    pub fn of(parameters: GuestPtr<Createfile2ExtendedParameters>) -> Extended {
        if parameters.is_null() {
            return Extended { attributes: 0, flags: 0, security: GuestPtr::null() };
        }
        Extended {
            attributes: field!(parameters, Createfile2ExtendedParameters.file_attributes).read(),
            flags: field!(parameters, Createfile2ExtendedParameters.file_flags).read(),
            security: GuestPtr::new(wide(field!(parameters, Createfile2ExtendedParameters.security_attributes).read())),
        }
    }
}

/// `ReadFile` or `WriteFile`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Way {
    Read,
    Write,
}

/// A request to read `bytes` bytes to the program's buffer, or to write them.
#[derive(Clone, Copy)]
pub(crate) struct Transfer {
    pub way: Way,
    pub file: FileHandle,
    pub buffer: GuestPtr<u8>,
    pub bytes: u32,
}

impl Transfer {
    /// A NULL `offset` is the file pointer.
    fn ask(
        self,
        event: Handle,
        apc: FnPtr<IoApc>,
        context: IoContext,
        iosb: GuestPtr<IoStatusBlock>,
        offset: GuestPtr<u64>,
    ) -> NtStatus {
        let ask = match self.way {
            Way::Read => ntdll::NtReadFile,
            Way::Write => ntdll::NtWriteFile,
        };
        ask(self.file, event, apc, context, iosb, self.buffer, self.bytes, offset, GuestPtr::null())
    }

    /// `ReadFile` and `WriteFile`. With an `OVERLAPPED` its own members are the
    /// request's status block, offset and event (D260), so nothing of this frame is
    /// named by a request that pends.
    pub fn run(self, count: GuestPtr<u32>, ov: GuestPtr<Overlapped>) -> R<()> {
        let tell = |bytes| {
            if !count.is_null() {
                count.write(bytes);
            }
        };
        tell(0);
        if !ov.is_null() {
            let offset = field!(ov, Overlapped.offset).cast();
            let status = overlapped(ov, |event, context, iosb| self.ask(event, FnPtr::null(), context, iosb, offset));
            if status == NtStatus::PENDING {
                return Err(IO_PENDING);
            }
            // STATUS_END_OF_FILE is ERROR_HANDLE_EOF. A warning (a message longer
            // than the buffer, D284) is ERROR_MORE_DATA with the count left 0: the
            // OVERLAPPED has it (observed).
            check(status)?;
            if !count.is_null() {
                count.write(io::count(ov));
            }
            return Ok(());
        }
        let (status, bytes) =
            waited(self.file, |iosb| self.ask(Handle::NULL, FnPtr::null(), IoContext::NONE, iosb, GuestPtr::null()));
        if self.way == Way::Read && status == NtStatus::END_OF_FILE {
            // At the end: TRUE with nothing read.
            return Ok(());
        }
        if self.way == Way::Read && status == NtStatus(nt_types::console::STATUS_READ_ABORTED) {
            // A console line Ctrl-C ended (D652 item 3): TRUE, nothing read,
            // ERROR_OPERATION_ABORTED, as ReadConsole.
            set_last(OPERATION_ABORTED);
        }
        // A warning reports its count with the error (observed for ERROR_MORE_DATA,
        // D284).
        if !status.is_error() {
            tell(bytes);
        }
        check(status)
    }

    /// `ReadFileEx` and `WriteFileEx` (D260): the routine runs on this thread at an
    /// alertable wait.
    fn run_ex(self, ov: GuestPtr<Overlapped>, routine: FnPtr<Completion>) -> R<()> {
        if ov.is_null() || routine.is_null() {
            return Err(Win32::INVALID_PARAMETER);
        }
        io::begin(ov);
        let (apc, offset) = (FnPtr::of(io::completed as IoApc), field!(ov, Overlapped.offset).cast());
        let status = self.ask(Handle::NULL, apc, IoContext::routine(routine), ov.cast(), offset);
        if status.is_error() {
            return Err(of_status(status));
        }
        // ERROR_SUCCESS when pending or done; a warning's error otherwise.
        set_last(if status.is_success() { Win32::SUCCESS } else { of_status(status) });
        Ok(())
    }
}

/// `BOOL ReadFile(HANDLE hFile, LPVOID lpBuffer, DWORD nNumberOfBytesToRead,
/// LPDWORD lpNumberOfBytesRead, LPOVERLAPPED lpOverlapped)`. An OVERLAPPED
/// on a synchronous handle gives the offset, as on Windows; on an
/// asynchronous one it is the request (D260).
#[unsafe(no_mangle)]
pub extern "system" fn ReadFile(
    file: FileHandle,
    buffer: GuestPtr<u8>,
    bytes: u32,
    read: GuestPtr<u32>,
    ov: GuestPtr<Overlapped>,
) -> u32 {
    boolean(Transfer { way: Way::Read, file, buffer, bytes }.run(read, ov))
}

/// `BOOL WriteFile(HANDLE hFile, LPCVOID lpBuffer, DWORD nNumberOfBytesToWrite,
/// LPDWORD lpNumberOfBytesWritten, LPOVERLAPPED lpOverlapped)`
#[unsafe(no_mangle)]
pub extern "system" fn WriteFile(
    file: FileHandle,
    buffer: GuestPtr<u8>,
    bytes: u32,
    written: GuestPtr<u32>,
    ov: GuestPtr<Overlapped>,
) -> u32 {
    boolean(Transfer { way: Way::Write, file, buffer, bytes }.run(written, ov))
}

/// `GetOverlappedResultEx` (D260): waits on `hEvent`, or on the file when it is NULL,
/// only while `Internal` is `STATUS_PENDING`.
pub(crate) fn result(
    file: FileHandle,
    ov: GuestPtr<Overlapped>,
    count: GuestPtr<u32>,
    ms: u32,
    alertable: u32,
) -> R<()> {
    let mut status = io::status(ov);
    if status == NtStatus::PENDING {
        if ms == 0 {
            return Err(IO_INCOMPLETE);
        }
        let event = io::event(ov);
        let on = if event.is_null() { file.into() } else { event };
        match WaitForSingleObjectEx(on, ms, alertable) {
            0 => {}
            // The two are errors of their own.
            state @ (WAIT_TIMEOUT | WAIT_IO_COMPLETION) => return Err(Win32(state)),
            // WAIT_FAILED: its error is set.
            _ => return Err(last()),
        }
        status = io::status(ov);
        if status == NtStatus::PENDING {
            // The event was set by someone else.
            return Err(IO_INCOMPLETE);
        }
    }
    if !count.is_null() {
        count.write(io::count(ov));
    }
    check(status)
}

/// `BOOL GetOverlappedResultEx(HANDLE hFile, LPOVERLAPPED lpOverlapped,
/// LPDWORD lpNumberOfBytesTransferred, DWORD dwMilliseconds, BOOL bAlertable)`
#[unsafe(no_mangle)]
pub extern "system" fn GetOverlappedResultEx(
    file: FileHandle,
    ov: GuestPtr<Overlapped>,
    count: GuestPtr<u32>,
    ms: u32,
    alertable: u32,
) -> u32 {
    boolean(result(file, ov, count, ms, alertable))
}

/// `BOOL GetOverlappedResult(HANDLE hFile, LPOVERLAPPED lpOverlapped,
/// LPDWORD lpNumberOfBytesTransferred, BOOL bWait)`
#[unsafe(no_mangle)]
pub extern "system" fn GetOverlappedResult(
    file: FileHandle,
    ov: GuestPtr<Overlapped>,
    count: GuestPtr<u32>,
    wait: u32,
) -> u32 {
    boolean(result(file, ov, count, if wait != 0 { u32::MAX } else { 0 }, 0))
}

/// `BOOL ReadFileEx(HANDLE hFile, LPVOID lpBuffer, DWORD nNumberOfBytesToRead,
/// LPOVERLAPPED lpOverlapped, LPOVERLAPPED_COMPLETION_ROUTINE lpCompletionRoutine)`
#[unsafe(no_mangle)]
pub extern "system" fn ReadFileEx(
    file: FileHandle,
    buffer: GuestPtr<u8>,
    bytes: u32,
    ov: GuestPtr<Overlapped>,
    routine: FnPtr<Completion>,
) -> u32 {
    boolean(Transfer { way: Way::Read, file, buffer, bytes }.run_ex(ov, routine))
}

/// `BOOL WriteFileEx(HANDLE hFile, LPCVOID lpBuffer, DWORD nNumberOfBytesToWrite,
/// LPOVERLAPPED lpOverlapped, LPOVERLAPPED_COMPLETION_ROUTINE lpCompletionRoutine)`
#[unsafe(no_mangle)]
pub extern "system" fn WriteFileEx(
    file: FileHandle,
    buffer: GuestPtr<u8>,
    bytes: u32,
    ov: GuestPtr<Overlapped>,
    routine: FnPtr<Completion>,
) -> u32 {
    boolean(Transfer { way: Way::Write, file, buffer, bytes }.run_ex(ov, routine))
}

/// ws2_32's part of a cancel (D1453): the overlapped calls that wait on a socket
/// end, all or the one with the block; those of one thread, or of any for 0.
/// `STATUS_NOT_FOUND` if there is none.
pub type CancelOnSocket = extern "system" fn(Socket, GuestPtr<Overlapped>, u32) -> NtStatus;

/// Any thread's calls.
const ANY_THREAD: u32 = 0;

static CANCEL_ON_SOCKET: Atomic<FnPtr<CancelOnSocket>> = Atomic::zero();

/// `void minwine_cancel_on_socket(cancel)`, private (D1453): ws2_32 gives its
/// function before its first overlapped call waits, and stays loaded from then on.
/// A process whose sockets have none is never asked.
#[unsafe(no_mangle)]
pub extern "system" fn minwine_cancel_on_socket(cancel: FnPtr<CancelOnSocket>) {
    CANCEL_ON_SOCKET.store(cancel);
}

/// Cancel what ws2_32 knows and the NT layer, which has no overlapped call of a
/// socket, does not.
fn cancel_on_socket(file: FileHandle, ov: GuestPtr<Overlapped>, thread: u32) -> NtStatus {
    let cancel = CANCEL_ON_SOCKET.load().get();
    cancel.map_or(NtStatus::NOT_FOUND, |cancel| cancel.call((Socket::of(file.into()), ov, thread)))
}

/// `BOOL CancelIoEx(HANDLE hFile, LPOVERLAPPED lpOverlapped)`: through
/// `NtCancelIoFileEx` (D258): the requests on the file from any thread of
/// the process, or the one whose `OVERLAPPED` is given; FALSE with
/// `ERROR_NOT_FOUND` when none was reached. A successful cancel is only a
/// request: the operation completes later. A socket's overlapped calls are ws2_32's
/// (D1453); its blocked ones the NT layer ends (D1454).
#[unsafe(no_mangle)]
pub extern "system" fn CancelIoEx(file: FileHandle, ov: GuestPtr<Overlapped>) -> u32 {
    let mut iosb = IoStatusBlock::default();
    boolean(check(match ntdll::NtCancelIoFileEx(file, ov, GuestPtr::of(&mut iosb)) {
        NtStatus::NOT_FOUND => cancel_on_socket(file, ov, ANY_THREAD),
        // Some were reached. The others may be ws2_32's.
        NtStatus::SUCCESS if ov.is_null() => match cancel_on_socket(file, ov, ANY_THREAD) {
            NtStatus::NOT_FOUND => NtStatus::SUCCESS,
            status => status,
        },
        status => status,
    }))
}

/// `BOOL CancelIo(HANDLE hFile)`: through `NtCancelIoFile` (D261): the
/// requests this thread issued on the file; it does not wait for them. That there
/// are none is no error, on a socket either (D1453).
#[unsafe(no_mangle)]
pub extern "system" fn CancelIo(file: FileHandle) -> u32 {
    let mut iosb = IoStatusBlock::default();
    boolean(check(ntdll::NtCancelIoFile(file, GuestPtr::of(&mut iosb))).and_then(|()| {
        match cancel_on_socket(file, GuestPtr::null(), ptr::thread_id()) {
            NtStatus::NOT_FOUND => Ok(()),
            status => check(status),
        }
    }))
}

/// `BOOL CancelSynchronousIo(HANDLE hThread)`: through
/// `NtCancelSynchronousIoFile` (D362): the synchronous request the thread
/// waits in (a pipe read, `ConnectNamedPipe`, a directory change wait, a
/// flush); FALSE with `ERROR_NOT_FOUND` when it waits in none. The handle
/// needs `THREAD_TERMINATE`. A successful cancel is only a request: the
/// operation may still complete.
#[unsafe(no_mangle)]
pub extern "system" fn CancelSynchronousIo(thread: Handle) -> u32 {
    let mut iosb = IoStatusBlock::default();
    boolean(check(ntdll::NtCancelSynchronousIoFile(thread, GuestPtr::null(), GuestPtr::of(&mut iosb))))
}

/// Set the information `class` of `file` to a number: a place in it, or a length.
fn set_place(file: FileHandle, class: u32, mut place: u64) -> R<()> {
    check(set(file, class, GuestPtr::of(&mut place).cast(), size_of::<u64>()))
}

/// `BOOL SetFileValidData(HANDLE hFile, LONGLONG ValidDataLength)` (D302):
/// `FileValidDataLengthInformation`; no minwine handle holds
/// `SeManageVolumePrivilege`, so a writable handle gets
/// `ERROR_PRIVILEGE_NOT_HELD`.
#[unsafe(no_mangle)]
pub extern "system" fn SetFileValidData(file: FileHandle, length: i64) -> u32 {
    boolean(set_place(file, ic::FILE_VALID_DATA_LENGTH_INFORMATION, length as u64))
}

/// The file's end of file.
pub(crate) fn size(file: FileHandle) -> R<u64> {
    let standard: Standard = query(file, ic::FILE_STANDARD_INFORMATION).map_err(of_status)?;
    Ok(standard.end_of_file)
}

/// The file pointer.
fn position(file: FileHandle) -> R<u64> {
    query(file, ic::FILE_POSITION_INFORMATION).map_err(of_status)
}

/// `BOOL GetFileSizeEx(HANDLE hFile, PLARGE_INTEGER lpFileSize)`
#[unsafe(no_mangle)]
pub extern "system" fn GetFileSizeEx(file: FileHandle, to: GuestPtr<u64>) -> u32 {
    boolean(size(file).map(|n| to.write(n)))
}

/// The low half of `n`, its high one to `high`, which may be NULL. A low half that is
/// also the failure's value clears the last error.
fn halves(n: u64, high: GuestPtr<u32>) -> u32 {
    if !high.is_null() {
        high.write((n >> 32) as u32);
    }
    if n as u32 == u32::MAX {
        set_last(Win32::SUCCESS);
    }
    n as u32
}

/// `INVALID_FILE_SIZE`.
const INVALID_FILE_SIZE: u32 = u32::MAX;

/// `DWORD GetFileSize(HANDLE hFile, LPDWORD lpFileSizeHigh)`
#[unsafe(no_mangle)]
pub extern "system" fn GetFileSize(file: FileHandle, high: GuestPtr<u32>) -> u32 {
    or(size(file).map(|n| halves(n, high)), INVALID_FILE_SIZE)
}

/// Move the file pointer of `file` by `distance` from its beginning, itself or the
/// end: where it is then.
fn seek(file: FileHandle, distance: i64, method: u32) -> R<u64> {
    let start = match method {
        0 => 0, // FILE_BEGIN
        1 => position(file)?,
        2 => size(file)?,
        _ => return Err(Win32::INVALID_PARAMETER),
    };
    let to = (start as i64).checked_add(distance).ok_or(Win32::INVALID_PARAMETER)?;
    let to = u64::try_from(to).map_err(|_| NEGATIVE_SEEK)?;
    set_place(file, ic::FILE_POSITION_INFORMATION, to)?;
    Ok(to)
}

/// `BOOL SetFilePointerEx(HANDLE hFile, LARGE_INTEGER liDistanceToMove,
/// PLARGE_INTEGER lpNewFilePointer, DWORD dwMoveMethod)`
#[unsafe(no_mangle)]
pub extern "system" fn SetFilePointerEx(file: FileHandle, distance: i64, new: GuestPtr<u64>, method: u32) -> u32 {
    boolean(seek(file, distance, method).map(|to| {
        if !new.is_null() {
            new.write(to);
        }
    }))
}

/// `INVALID_SET_FILE_POINTER`.
const INVALID_SET_FILE_POINTER: u32 = u32::MAX;

/// `DWORD SetFilePointer(HANDLE hFile, LONG lDistanceToMove, PLONG lpDistanceToMoveHigh,
/// DWORD dwMoveMethod)`
#[unsafe(no_mangle)]
pub extern "system" fn SetFilePointer(file: FileHandle, low: i32, high: GuestPtr<u32>, method: u32) -> u32 {
    let distance = if high.is_null() { i64::from(low) } else { i64::from(high.read()) << 32 | i64::from(low as u32) };
    or(seek(file, distance, method).map(|to| halves(to, high)), INVALID_SET_FILE_POINTER)
}

/// `BOOL SetEndOfFile(HANDLE hFile)`: at the file pointer.
#[unsafe(no_mangle)]
pub extern "system" fn SetEndOfFile(file: FileHandle) -> u32 {
    boolean(position(file).and_then(|end| {
        set_place(file, ic::FILE_END_OF_FILE_INFORMATION, end)?;
        set_place(file, ic::FILE_ALLOCATION_INFORMATION, end)
    }))
}

/// `BOOL FlushFileBuffers(HANDLE hFile)`
#[unsafe(no_mangle)]
pub extern "system" fn FlushFileBuffers(file: FileHandle) -> u32 {
    let mut iosb = IoStatusBlock::default();
    boolean(check(ntdll::NtFlushBuffersFile(file, GuestPtr::of(&mut iosb))))
}

/// What a query writes to a `T`. That there is more, a name at its end, is no
/// failure.
fn beginning<T: Pod + Default>(ask: impl FnOnce(GuestPtr<IoStatusBlock>, GuestPtr<u8>, u32) -> NtStatus) -> N<T> {
    let (mut info, mut iosb) = (T::default(), IoStatusBlock::default());
    match ask(GuestPtr::of(&mut iosb), GuestPtr::of(&mut info).cast(), size_of::<T>() as u32) {
        NtStatus::BUFFER_OVERFLOW => {}
        status => success(status)?,
    }
    Ok(info)
}

/// The information `class` of the volume of `file`: as much of it as a `T` is.
fn volume_information<T: Pod + Default>(file: FileHandle, class: u32) -> N<T> {
    beginning(|iosb, to, bytes| ntdll::NtQueryVolumeInformationFile(file, iosb, to, bytes, class))
}

/// `FILE_FS_DEVICE_INFORMATION`.
#[derive(Clone, Copy, Debug, Default)]
#[repr(C)]
pub struct Device {
    kind: u32,
    characteristics: u32,
}

/// `DWORD GetFileType(HANDLE hFile)`: `FILE_TYPE_DISK` (1), `CHAR` (2),
/// `PIPE` (3) or `UNKNOWN` (0).
#[unsafe(no_mangle)]
pub extern "system" fn GetFileType(file: FileHandle) -> u32 {
    let device = volume_information(file, fs_class::DEVICE).map_err(of_status);
    or_zero(device.map(|device: Device| match device.kind {
        device::DISK => 1,
        device::NULL | device::CONSOLE | device::SERIAL_PORT => 2,
        device::NAMED_PIPE => 3,
        _ => {
            set_last(Win32::SUCCESS);
            0
        }
    }))
}

/// The first members of `FILE_ALL_INFORMATION`, and others that are not looked at.
#[derive(Clone, Copy, Debug, Default)]
#[repr(C)]
pub struct All {
    basic: Basic,
    standard: Standard,
    index: u64,
    rest: [u64; 7],
}

/// The first members of `FILE_FS_VOLUME_INFORMATION`, and the label's beginning.
#[derive(Clone, Copy, Debug, Default)]
#[repr(C)]
pub struct VolumeStart {
    created: u64,
    serial: u32,
    label_length: u32,
    rest: [u32; 2],
}

const _: () = assert!(size_of::<All>() == 128 && size_of::<VolumeStart>() == 24);

fn by_handle(file: FileHandle) -> N<ByHandleFileInformation> {
    let all: All =
        beginning(|iosb, to, bytes| ntdll::NtQueryInformationFile(file, iosb, to, bytes, ic::FILE_ALL_INFORMATION))?;
    let volume: VolumeStart = volume_information(file, fs_class::VOLUME)?;
    Ok(ByHandleFileInformation {
        file_attributes: all.basic.attributes,
        creation_time: FileTime::from_ticks(all.basic.created),
        last_access_time: FileTime::from_ticks(all.basic.accessed),
        last_write_time: FileTime::from_ticks(all.basic.written),
        volume_serial_number: volume.serial,
        file_size_high: (all.standard.end_of_file >> 32) as u32,
        file_size_low: all.standard.end_of_file as u32,
        number_of_links: all.standard.links,
        file_index_high: (all.index >> 32) as u32,
        file_index_low: all.index as u32,
    })
}

/// `BOOL GetFileInformationByHandle(HANDLE hFile, LPBY_HANDLE_FILE_INFORMATION lpFileInformation)`
#[unsafe(no_mangle)]
pub extern "system" fn GetFileInformationByHandle(file: FileHandle, info: GuestPtr<ByHandleFileInformation>) -> u32 {
    // Every byte of the 52 is written, as one store.
    boolean(by_handle(file).map(|found| info.write(found)).map_err(of_status))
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
pub extern "system" fn GetFileInformationByHandleEx(
    file: FileHandle,
    class: u32,
    info: GuestPtr<u8>,
    size: u32,
) -> u32 {
    let Some((class, scan, restart)) = by_handle_class(class) else {
        return boolean(Err(Win32::INVALID_PARAMETER));
    };
    let mut iosb = IoStatusBlock::default();
    let iosb = GuestPtr::of(&mut iosb);
    let status = if scan {
        let (event, apc, any) = (Handle::NULL, FnPtr::null(), GuestPtr::null());
        let (context, restart) = (IoContext::NONE, restart.into());
        ntdll::NtQueryDirectoryFile(file, event, apc, context, iosb, info, size, class, 0, any, restart)
    } else {
        ntdll::NtQueryInformationFile(file, iosb, info, size, class)
    };
    boolean(if status == NtStatus::BUFFER_OVERFLOW { Err(Win32::MORE_DATA) } else { check(status) })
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

/// A `FILE_RENAME_INFO` of `size` bytes: its members, and the name behind them, both
/// read once. The name goes on to its NUL, whatever `FileNameLength` and `size` say
/// (run B26). A target that is a DOS path is converted to its NT path.
fn rename(file: FileHandle, class: u32, info: GuestPtr<FileRenameInformation>, size: u32) -> R<()> {
    if (size as usize) < size_of::<FileRenameInformation>() {
        return Err(Win32::INVALID_PARAMETER);
    }
    let head = info.read();
    let name = Text::new(info.add(1).cast::<u16>())?;
    if head.root_directory == 0 && name.units().contains(&u16::from(b'\\')) {
        return check(nt::set_name(file, class, head, u16::path(name.ptr())?.text()));
    }
    check(nt::set_name(file, class, head, GuestSlice::new(name.ptr(), name.units().len())))
}

/// `BOOL SetFileInformationByHandle(HANDLE hFile, FILE_INFO_BY_HANDLE_CLASS
/// FileInformationClass, LPVOID lpFileInformation, DWORD dwBufferSize)`
#[unsafe(no_mangle)]
pub extern "system" fn SetFileInformationByHandle(file: FileHandle, class: u32, info: GuestPtr<u8>, size: u32) -> u32 {
    boolean(match set_class(class) {
        None => Err(Win32::INVALID_PARAMETER),
        Some(class @ (ic::FILE_RENAME_INFORMATION | ic::FILE_RENAME_INFORMATION_EX)) => {
            rename(file, class, info.cast(), size)
        }
        Some(class) => check(set(file, class, info, size as usize)),
    })
}

/// `BOOL GetFileTime(HANDLE hFile, LPFILETIME lpCreationTime, LPFILETIME lpLastAccessTime,
/// LPFILETIME lpLastWriteTime)`
#[unsafe(no_mangle)]
pub extern "system" fn GetFileTime(
    file: FileHandle,
    created: GuestPtr<FileTime>,
    accessed: GuestPtr<FileTime>,
    written: GuestPtr<FileTime>,
) -> u32 {
    let tell = |basic: Basic| {
        for (to, time) in [(created, basic.created), (accessed, basic.accessed), (written, basic.written)] {
            if !to.is_null() {
                to.write(FileTime::from_ticks(time));
            }
        }
    };
    boolean(query(file, ic::FILE_BASIC_INFORMATION).map(tell).map_err(of_status))
}

/// `BOOL SetFileTime(HANDLE hFile, const FILETIME *lpCreationTime,
/// const FILETIME *lpLastAccessTime, const FILETIME *lpLastWriteTime)`: a time that is
/// not given, or is 0, stays.
#[unsafe(no_mangle)]
pub extern "system" fn SetFileTime(
    file: FileHandle,
    created: GuestPtr<FileTime>,
    accessed: GuestPtr<FileTime>,
    written: GuestPtr<FileTime>,
) -> u32 {
    let time = |at: GuestPtr<FileTime>| if at.is_null() { 0 } else { at.read().ticks() };
    let mut basic =
        Basic { created: time(created), accessed: time(accessed), written: time(written), ..Default::default() };
    boolean(check(set(file, ic::FILE_BASIC_INFORMATION, GuestPtr::of(&mut basic).cast(), size_of::<Basic>())))
}

/// `LOCKFILE_FAIL_IMMEDIATELY`, `LOCKFILE_EXCLUSIVE_LOCK`.
const LOCK_FAIL_IMMEDIATELY: u32 = 1;
const LOCK_EXCLUSIVE: u32 = 2;

/// The bytes of a file that a lock is on.
struct Range {
    offset: u64,
    length: u64,
}

impl Range {
    /// From the halves that the functions take, the low one first.
    fn new(offset: (u32, u32), length: (u32, u32)) -> Range {
        let whole = |(low, high): (u32, u32)| u64::from(high) << 32 | u64::from(low);
        Range { offset: whole(offset), length: whole(length) }
    }

    /// At the offset of the program's `OVERLAPPED`.
    fn at(ov: GuestPtr<Overlapped>, length: (u32, u32)) -> Range {
        let (low, high) = (field!(ov, Overlapped.offset).read(), field!(ov, Overlapped.offset_high).read());
        Range::new((low, high), length)
    }

    /// minwine's lock call completes before it returns (a waiting lock waits on this
    /// thread, D288).
    fn lock(mut self, file: FileHandle, flags: u32) -> NtStatus {
        let mut iosb = IoStatusBlock::default();
        ntdll::NtLockFile(
            file,
            Handle::NULL,
            FnPtr::null(),
            IoContext::NONE,
            GuestPtr::of(&mut iosb),
            GuestPtr::of(&mut self.offset),
            GuestPtr::of(&mut self.length),
            0,
            (flags & LOCK_FAIL_IMMEDIATELY != 0).into(),
            (flags & LOCK_EXCLUSIVE != 0).into(),
        )
    }

    fn unlock(mut self, file: FileHandle) -> NtStatus {
        let mut iosb = IoStatusBlock::default();
        let (offset, length) = (GuestPtr::of(&mut self.offset), GuestPtr::of(&mut self.length));
        ntdll::NtUnlockFile(file, GuestPtr::of(&mut iosb), offset, length, 0)
    }
}

/// `BOOL LockFile(HANDLE hFile, DWORD dwFileOffsetLow, DWORD dwFileOffsetHigh,
/// DWORD nNumberOfBytesToLockLow, DWORD nNumberOfBytesToLockHigh)`
#[unsafe(no_mangle)]
pub extern "system" fn LockFile(
    file: FileHandle,
    offset_low: u32,
    offset_high: u32,
    length_low: u32,
    length_high: u32,
) -> u32 {
    let range = Range::new((offset_low, offset_high), (length_low, length_high));
    boolean(check(range.lock(file, LOCK_FAIL_IMMEDIATELY | LOCK_EXCLUSIVE)))
}

/// `BOOL LockFileEx(HANDLE hFile, DWORD dwFlags, DWORD dwReserved,
/// DWORD nNumberOfBytesToLockLow, DWORD nNumberOfBytesToLockHigh, LPOVERLAPPED lpOverlapped)`:
/// the `OVERLAPPED` gets the final status (D288 rule 13), `InternalHigh` first
/// (D263's order).
#[unsafe(no_mangle)]
pub extern "system" fn LockFileEx(
    file: FileHandle,
    flags: u32,
    reserved: u32,
    length_low: u32,
    length_high: u32,
    ov: GuestPtr<Overlapped>,
) -> u32 {
    if reserved != 0 || ov.is_null() {
        return boolean(Err(Win32::INVALID_PARAMETER));
    }
    let status = Range::at(ov, (length_low, length_high)).lock(file, flags);
    field!(ov, Overlapped.internal_high).store(0);
    field!(ov, Overlapped.internal).store(narrow(status.to_raw().into()));
    boolean(check(status))
}

/// `BOOL UnlockFile(HANDLE hFile, DWORD dwFileOffsetLow, DWORD dwFileOffsetHigh,
/// DWORD nNumberOfBytesToUnlockLow, DWORD nNumberOfBytesToUnlockHigh)`
#[unsafe(no_mangle)]
pub extern "system" fn UnlockFile(
    file: FileHandle,
    offset_low: u32,
    offset_high: u32,
    length_low: u32,
    length_high: u32,
) -> u32 {
    boolean(check(Range::new((offset_low, offset_high), (length_low, length_high)).unlock(file)))
}

/// `BOOL UnlockFileEx(HANDLE hFile, DWORD dwReserved, DWORD nNumberOfBytesToUnlockLow,
/// DWORD nNumberOfBytesToUnlockHigh, LPOVERLAPPED lpOverlapped)`
#[unsafe(no_mangle)]
pub extern "system" fn UnlockFileEx(
    file: FileHandle,
    reserved: u32,
    length_low: u32,
    length_high: u32,
    ov: GuestPtr<Overlapped>,
) -> u32 {
    if reserved != 0 || ov.is_null() {
        return boolean(Err(Win32::INVALID_PARAMETER));
    }
    boolean(check(Range::at(ov, (length_low, length_high)).unlock(file)))
}

/// The native name of `file`: `\Device\HarddiskVolume1\...`.
fn native_name(file: FileHandle) -> R<Units> {
    const HEAD: usize = size_of::<UnicodeString>();
    const BYTES: usize = HEAD + 2 * 32768;
    let mut room: Vec<u64, ProcessHeap> = zeroed(BYTES.div_ceil(8))?;
    let at: GuestPtr<u8> = ptr::start_of_mut(&mut room).cast();
    // Keep file-handle/type validation: named synchronization objects also
    // have an ObjectNameInformation string, but cannot name a final file path.
    let mut iosb = IoStatusBlock::default();
    let iosb = GuestPtr::of(&mut iosb);
    check(ntdll::NtQueryInformationFile(file, iosb, at, BYTES as u32, ic::FILE_NAME_INFORMATION))?;
    check(ntdll::NtQueryObject(file.into(), object_class::NAME, at, BYTES as u32, GuestPtr::null()))?;
    // `OBJECT_NAME_INFORMATION`: a `UNICODE_STRING`, its text after it.
    let name = at.cast::<UnicodeString>().read();
    let start = name.buffer.addr().wrapping_sub(at.addr());
    if start < HEAD as u64 || start.saturating_add(name.length.into()) > BYTES as u64 {
        return Err(of_status(NtStatus::INVALID_DEVICE_REQUEST));
    }
    copy_in(GuestSlice::new(name.buffer.into(), usize::from(name.length) / 2), 0)
}

/// `GetFinalPathNameByHandle`: `VOLUME_NAME_DOS` (0) gives `\\?\C:\...` or Z:,
/// `VOLUME_NAME_NT` (2) the native volume name, `VOLUME_NAME_NONE` (4) the path below
/// the volume. `VOLUME_NAME_GUID` (1) is not supported.
fn final_path(file: FileHandle, flags: u32) -> R<Units> {
    if !matches!(flags & 7, 0 | 2 | 4) {
        return Err(Win32::INVALID_PARAMETER);
    }
    let name = native_name(file)?;
    let device = r"\Device\HarddiskVolume";
    if name.len() <= device.len() || !name.iter().copied().zip(device.encode_utf16()).all(|(a, b)| a == b) {
        return Err(of_status(NtStatus::INVALID_DEVICE_REQUEST));
    }
    let drive = match u8::try_from(name[device.len()]) {
        Ok(b'1') => b'C',
        Ok(b'2') => b'Z',
        _ => return Err(Win32::PATH_NOT_FOUND),
    };
    let below = &name[device.len() + 1..];
    match flags & 7 {
        0 => {
            let dos = [b'\\', b'\\', b'?', b'\\', drive, b':'].map(u16::from);
            let mut path = with_room(dos.len() + below.len())?;
            path.extend(dos);
            path.extend_from_slice(below);
            Ok(path)
        }
        4 => copy_in(GuestSlice::new(ptr::start_of(below), below.len()), 0),
        _ => Ok(name),
    }
}

fn final_path_name<T: Char>(file: FileHandle, out: GuestPtr<T>, size: u32, flags: u32) -> u32 {
    let room = GuestSlice::new(out, size as usize);
    touch_room(room);
    or_zero(final_path(file, flags).and_then(|path| answer(&path, room)).map(|n| {
        // A size in bytes leaves the NUL out, one in units has it (run B26).
        if size_of::<T>() == 1 && n as usize > room.len() { n - 1 } else { n }
    }))
}

/// `DWORD GetFinalPathNameByHandleW(HANDLE hFile, LPWSTR lpszFilePath, DWORD cchFilePath,
/// DWORD dwFlags)`
#[unsafe(no_mangle)]
pub extern "system" fn GetFinalPathNameByHandleW(file: FileHandle, out: GuestPtr<u16>, size: u32, flags: u32) -> u32 {
    final_path_name(file, out, size, flags)
}

/// `DWORD GetFinalPathNameByHandleA(...)`
#[unsafe(no_mangle)]
pub extern "system" fn GetFinalPathNameByHandleA(file: FileHandle, out: GuestPtr<u8>, size: u32, flags: u32) -> u32 {
    final_path_name(file, out, size, flags)
}
