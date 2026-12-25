//! Functions of older Windows versions that kernel32 implements itself
//! (native run 49113584341: each is code in Windows' kernel32): the 16-bit
//! file functions (`_lopen` ...), the timer queue functions of the Windows
//! 2000 betas, and three ANSI or pipe forms.

use guest_common::ptr::{self, GuestPtr, addr_of};
use nt_types::abi::{FileTime, IoStatusBlock, OfStruct};
use nt_types::{Ptr, SPtr};

use core::sync::atomic::{AtomicU32, Ordering};

use crate::imports::{self, HeapBlock};

const ERROR_NOT_ENOUGH_MEMORY: u32 = 8;
const ERROR_INVALID_PARAMETER: u32 = 87;

fn fail(e: u32) -> u32 {
    imports::SetLastError(e);
    0
}

// ------------------------------------------------------------ _l* files

/// `HFILE_ERROR`.
const HFILE_ERROR: i32 = -1;
const GENERIC_READ: u32 = 0x8000_0000;
const GENERIC_WRITE: u32 = 0x4000_0000;
const FILE_SHARE_READ: u32 = 1;
const FILE_SHARE_WRITE: u32 = 2;
const CREATE_ALWAYS: u32 = 2;
const OPEN_EXISTING: u32 = 3;

/// The handle an `HFILE`, an int, stands for: handle values fit 32 bits and
/// are sign-extended.
fn handle(h: i32) -> u64 {
    i64::from(h) as u64
}

/// The access and share mode of `OF_READ`, `OF_WRITE` or `OF_READWRITE` with
/// an `OF_SHARE_*` mode. An access mode of 3 and a sharing mode of 0x50 open
/// the file too (seen with `_lopen`, D1158). Inferred: mode 3 reads and
/// writes, `OF_SHARE_COMPAT` and the undefined sharing modes share for reading
/// and writing, and other bits are ignored.
fn of_mode(mode: u32) -> (u32, u32) {
    let access = match mode & 3 {
        0 => GENERIC_READ,
        1 => GENERIC_WRITE,
        _ => GENERIC_READ | GENERIC_WRITE,
    };
    let share = match mode & 0x70 {
        // OF_SHARE_EXCLUSIVE.
        0x10 => 0,
        // OF_SHARE_DENY_WRITE.
        0x20 => FILE_SHARE_READ,
        // OF_SHARE_DENY_READ.
        0x30 => FILE_SHARE_WRITE,
        // OF_SHARE_COMPAT, OF_SHARE_DENY_NONE.
        _ => FILE_SHARE_READ | FILE_SHARE_WRITE,
    };
    (access, share)
}

/// `HFILE _lopen(LPCSTR lpPathName, int iReadWrite)`: `OF_READ`, `OF_WRITE`
/// or `OF_READWRITE` with an `OF_SHARE_*` mode (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn _lopen(name: Ptr, mode: u32) -> i32 {
    let name = nt_types::wide(name);
    let (access, share) = of_mode(mode);
    imports::CreateFileA(name, access, share, 0, OPEN_EXISTING, 0, 0) as i32
}

/// `HFILE _lcreat(LPCSTR lpPathName, int iAttribute)`: a new file, or an
/// existing one cut to no length, for reading and writing (Learn). The
/// attribute is 0 or the read-only (1), hidden (2) and system (4) bits;
/// other bits are ignored, and the file is shared for reading and writing
/// (both inferred).
#[unsafe(no_mangle)]
pub extern "system" fn _lcreat(name: Ptr, attribute: u32) -> i32 {
    let name = nt_types::wide(name);
    let (access, share) = (GENERIC_READ | GENERIC_WRITE, FILE_SHARE_READ | FILE_SHARE_WRITE);
    imports::CreateFileA(name, access, share, 0, CREATE_ALWAYS, attribute & 7, 0) as i32
}

/// `long _hread(HFILE hFile, LPVOID lpBuffer, long lBytes)`: the bytes read,
/// or `HFILE_ERROR`.
#[unsafe(no_mangle)]
pub extern "system" fn _hread(file: i32, buffer: Ptr, n: u32) -> i32 {
    let buffer = nt_types::wide(buffer);
    let mut done = 0u32;
    if imports::ReadFile(handle(file), buffer, n, addr_of(&mut done), 0) == 0 {
        return HFILE_ERROR;
    }
    done as i32
}

/// `long _hwrite(HFILE hFile, LPCCH lpBuffer, long lBytes)`: the bytes
/// written, or `HFILE_ERROR`. Zero bytes set the file's end at the file
/// pointer, as MS-DOS' write call did (inferred: Learn does not say).
#[unsafe(no_mangle)]
pub extern "system" fn _hwrite(file: i32, buffer: Ptr, n: u32) -> i32 {
    let buffer = nt_types::wide(buffer);
    if n == 0 {
        return if imports::SetEndOfFile(handle(file)) != 0 { 0 } else { HFILE_ERROR };
    }
    let mut done = 0u32;
    if imports::WriteFile(handle(file), buffer, n, addr_of(&mut done), 0) == 0 {
        return HFILE_ERROR;
    }
    done as i32
}

/// `UINT _lread(HFILE hFile, LPVOID lpBuffer, UINT uBytes)`.
#[unsafe(no_mangle)]
pub extern "system" fn _lread(file: i32, buffer: Ptr, n: u32) -> i32 {
    let buffer = nt_types::wide(buffer);
    _hread(file, nt_types::narrow(buffer), n)
}

/// `UINT _lwrite(HFILE hFile, LPCCH lpBuffer, UINT uBytes)`.
#[unsafe(no_mangle)]
pub extern "system" fn _lwrite(file: i32, buffer: Ptr, n: u32) -> i32 {
    let buffer = nt_types::wide(buffer);
    _hwrite(file, nt_types::narrow(buffer), n)
}

/// `LONG _llseek(HFILE hFile, LONG lOffset, int iOrigin)`: the new position,
/// or `HFILE_ERROR`. Only a position's low 32 bits are returned, as by
/// `SetFilePointer` (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn _llseek(file: i32, offset: i32, origin: u32) -> i32 {
    let mut at = 0u64;
    if imports::SetFilePointerEx(handle(file), i64::from(offset), addr_of(&mut at), origin) == 0 {
        return HFILE_ERROR;
    }
    at as i32
}

/// `HFILE _lclose(HFILE hFile)`: 0, or `HFILE_ERROR` (Learn's text says
/// only "handle to file to close"; the values are the 16-bit ones, inferred).
#[unsafe(no_mangle)]
pub extern "system" fn _lclose(file: i32) -> i32 {
    if imports::CloseHandle(handle(file)) != 0 { 0 } else { HFILE_ERROR }
}

/// `OpenFile`'s style bits (Learn) past the access and share modes.
const OF_PARSE: u32 = 0x100;
const OF_DELETE: u32 = 0x200;
const OF_VERIFY: u32 = 0x400;
const OF_CREATE: u32 = 0x1000;
const OF_PROMPT: u32 = 0x2000;
const OF_EXIST: u32 = 0x4000;
const OF_REOPEN: u32 = 0x8000;
const ERROR_FILE_NOT_FOUND: u32 = 2;
const ERROR_INVALID_DATA: u32 = 13;
const DRIVE_FIXED: u32 = 3;
const INVALID_HANDLE_VALUE: u64 = u64::MAX;
/// `OFS_MAXPATHNAME`.
const PATH_NAME: usize = 128;

/// `HFILE OpenFile(LPCSTR lpFileName, LPOFSTRUCT lpReOpenBuff, UINT uStyle)`
/// (D1202): the handle, or `HFILE_ERROR` with the last error in `nErrCode`
/// too. A bare name is searched for as `SearchPath` does (Learn lists the
/// same directories); with `OF_CREATE` or `OF_PARSE` it is taken in the
/// current directory (inferred), as any name with a path is. The full path
/// goes to `szPathName`; one longer than it holds is ERROR_INVALID_DATA, and
/// a file `OF_VERIFY` finds changed is `HFILE_ERROR` without an error
/// (observed, native run 51756426351, D1240).
#[unsafe(no_mangle)]
pub extern "system" fn OpenFile(name: Ptr, reopen: Ptr, style: u32) -> i32 {
    let (name, reopen) = (nt_types::wide(name), nt_types::wide(reopen));
    if reopen == 0 || name == 0 && style & OF_REOPEN == 0 {
        fail(ERROR_INVALID_PARAMETER);
        return HFILE_ERROR;
    }
    let to = GuestPtr::<OfStruct>::new(reopen);
    let before = to.read();
    let mut of = OfStruct {
        c_bytes: size_of::<OfStruct>() as u8,
        fixed_disk: 0,
        err_code: 0,
        date: 0,
        time: 0,
        path_name: [0; PATH_NAME],
    };
    let r = open_file(name, &before, &mut of, style);
    if let Err(e) = r {
        of.err_code = e as u16;
    }
    to.write(of);
    match r {
        Ok(h) => h,
        Err(0) => HFILE_ERROR,
        Err(e) => {
            fail(e);
            HFILE_ERROR
        }
    }
}

/// `OpenFile`'s work: `of` gets what the structure is to hold, `before` is
/// what it held. An error of 0 is a failure that sets none.
fn open_file(name: u64, before: &OfStruct, of: &mut OfStruct, style: u32) -> Result<i32, u32> {
    let mode = of_mode(style & 0x7F);
    let path = addr_of(&mut of.path_name);
    if style & OF_REOPEN != 0 {
        // The name the structure holds (Learn).
        of.path_name = before.path_name;
        of.path_name[PATH_NAME - 1] = 0;
    } else {
        let bare = !ptr::bytes(name, ptr::strlen(name)).iter().any(|c| matches!(c, b'\\' | b'/' | b':'));
        let n = if bare && style & (OF_CREATE | OF_PARSE) == 0 {
            imports::SearchPathA(0, name, 0, PATH_NAME as u32, path, 0)
        } else {
            imports::GetFullPathNameA(name, PATH_NAME as u32, path, 0)
        };
        if n as usize >= PATH_NAME {
            of.path_name = [0; PATH_NAME];
            return Err(ERROR_INVALID_DATA);
        }
        if n == 0 {
            let e = imports::GetLastError();
            if e == ERROR_FILE_NOT_FOUND {
                prompt_refused(style);
            }
            return Err(e);
        }
    }
    // "X:\\", or the current directory's drive for a path without one.
    let mut root = [of.path_name[0], of.path_name[1], b'\\', 0];
    let root = if of.path_name[1] == b':' { addr_of(&mut root) } else { 0 };
    of.fixed_disk = u8::from(imports::GetDriveTypeA(root) == DRIVE_FIXED);
    if style & OF_PARSE != 0 {
        return Ok(0);
    }
    if style & OF_DELETE != 0 {
        return if imports::DeleteFileA(path) != 0 { Ok(1) } else { Err(imports::GetLastError()) };
    }
    let (access, share) = mode;
    let (access, disposition) =
        if style & OF_CREATE != 0 { (GENERIC_READ | GENERIC_WRITE, CREATE_ALWAYS) } else { (access, OPEN_EXISTING) };
    let h = imports::CreateFileA(path, access, share, 0, disposition, 0, 0);
    if h == INVALID_HANDLE_VALUE {
        let e = imports::GetLastError();
        if e == ERROR_FILE_NOT_FOUND {
            prompt_refused(style);
        }
        return Err(e);
    }
    let (mut written, mut local) = (FileTime::default(), FileTime::default());
    if imports::GetFileTime(h, 0, 0, addr_of(&mut written)) != 0
        && imports::FileTimeToLocalFileTime(addr_of(&mut written), addr_of(&mut local)) != 0
    {
        imports::FileTimeToDosDateTime(addr_of(&mut local), addr_of(&mut of.date), addr_of(&mut of.time));
    }
    if style & OF_VERIFY != 0 && (of.date, of.time) != (before.date, before.time) {
        imports::CloseHandle(h);
        return Err(0);
    }
    if style & OF_EXIST != 0 {
        imports::CloseHandle(h);
        return Ok(1);
    }
    Ok(h as i32)
}

/// `OF_PROMPT` asks the user about a file that is not there. minwine shows
/// no such box: the call fails as if Cancel was chosen, and a log line says
/// so once.
fn prompt_refused(style: u32) {
    static LOGGED: AtomicU32 = AtomicU32::new(0);
    if style & OF_PROMPT != 0 && LOGGED.swap(1, Ordering::Relaxed) == 0 {
        guest_common::log::log(&[b"kernel32: OpenFile's OF_PROMPT box is not implemented; the call fails (D1202)"]);
    }
}

// ------------------------------------------------------------ timer queues

/// `WT_EXECUTEINIOTHREAD`.
const WT_EXECUTEINIOTHREAD: u32 = 1;

/// `HANDLE SetTimerQueueTimer(HANDLE TimerQueue, WAITORTIMERCALLBACK
/// Callback, PVOID Parameter, DWORD DueTime, DWORD Period, BOOL PreferIo)`:
/// `CreateTimerQueueTimer` as Windows 2000's betas had it. Only the SDK's
/// prototype is documented: that it returns the new timer or NULL, and that
/// `PreferIo` is `WT_EXECUTEINIOTHREAD`, is inferred.
#[unsafe(no_mangle)]
pub extern "system" fn SetTimerQueueTimer(
    queue: SPtr,
    callback: Ptr,
    parameter: Ptr,
    due: u32,
    period: u32,
    prefer_io: u32,
) -> u64 {
    let queue = nt_types::wide_s(queue);
    let callback = nt_types::wide(callback);
    let parameter = nt_types::wide(parameter);
    let mut timer = 0u64;
    let flags = if prefer_io != 0 { WT_EXECUTEINIOTHREAD } else { 0 };
    if imports::CreateTimerQueueTimer(addr_of(&mut timer), queue, callback, parameter, due, period, flags) == 0 {
        return 0;
    }
    timer
}

/// `BOOL CancelTimerQueueTimer(HANDLE TimerQueue, HANDLE Timer)`:
/// `DeleteTimerQueueTimer` with no completion event (inferred; only the
/// SDK's prototype is documented).
#[unsafe(no_mangle)]
pub extern "system" fn CancelTimerQueueTimer(queue: SPtr, timer: SPtr) -> u32 {
    let queue = nt_types::wide_s(queue);
    let timer = nt_types::wide_s(timer);
    imports::DeleteTimerQueueTimer(queue, timer, 0)
}

// ------------------------------------------------------------ pipes

/// `BOOL SetNamedPipeAttribute(HANDLE Pipe, PIPE_ATTRIBUTE_TYPE
/// AttributeType, PSTR AttributeName, PVOID AttributeValue, SIZE_T
/// AttributeValueLength)` (D1121): one attribute of the pipe (0), the
/// connection (1) or the handle (2), through the matching
/// `FSCTL_PIPE_SET_*_ATTRIBUTE`, whose input is the name with its NUL and
/// then the value (inferred: Learn has no page). minwine keeps no such
/// attributes, so the host refuses each (partial).
#[unsafe(no_mangle)]
pub extern "system" fn SetNamedPipeAttribute(h: SPtr, kind: u32, name: Ptr, value: Ptr, length: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let name = nt_types::wide(name);
    let value = nt_types::wide(value);
    let length = nt_types::wide(length);
    use nt_types::file::pipe;
    let code = match kind {
        0 => pipe::FSCTL_PIPE_SET_PIPE_ATTRIBUTE,
        1 => pipe::FSCTL_PIPE_SET_CONNECTION_ATTRIBUTE,
        2 => pipe::FSCTL_PIPE_SET_HANDLE_ATTRIBUTE,
        _ => return fail(ERROR_INVALID_PARAMETER),
    };
    // No attribute is near the size where the sum below could wrap.
    if name == 0 || value == 0 && length != 0 || length > 0x10000 {
        return fail(ERROR_INVALID_PARAMETER);
    }
    let head = ptr::strlen(name) as u64 + 1;
    let Some(input) = HeapBlock::new(head + length) else { return fail(ERROR_NOT_ENOUGH_MEMORY) };
    ptr::copy(input.addr(), name, head);
    ptr::copy(input.addr() + head, value, length);
    let mut iosb = IoStatusBlock::default();
    let size = (head + length) as u32;
    let s = imports::NtFsControlFile(h, 0, 0, 0, addr_of(&mut iosb), code, input.addr(), size, 0, 0);
    if s != 0 {
        return fail(imports::RtlNtStatusToDosError(s));
    }
    1
}

/// `BOOL GetNamedPipeHandleStateA(HANDLE hNamedPipe, LPDWORD lpState,
/// LPDWORD lpCurInstances, LPDWORD lpMaxCollectionCount, LPDWORD
/// lpCollectDataTimeout, LPSTR lpUserName, DWORD nMaxUserNameSize)`: the W
/// form with the user name in the ANSI code page. A name that does not fit
/// is `ERROR_INSUFFICIENT_BUFFER` (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn GetNamedPipeHandleStateA(
    h: SPtr,
    state: Ptr,
    cur: Ptr,
    max_count: Ptr,
    collect_timeout: Ptr,
    user: Ptr,
    user_size: u32,
) -> u32 {
    let h = nt_types::wide_s(h);
    let state = nt_types::wide(state);
    let cur = nt_types::wide(cur);
    let max_count = nt_types::wide(max_count);
    let collect_timeout = nt_types::wide(collect_timeout);
    let user = nt_types::wide(user);
    let get = |user, size| imports::GetNamedPipeHandleStateW(h, state, cur, max_count, collect_timeout, user, size);
    if user == 0 {
        return get(0, 0);
    }
    // UNLEN is 256: a longer buffer holds nothing more.
    let mut wide = [0u16; 257];
    if get(addr_of(&mut wide), user_size.min(257)) == 0 {
        return 0;
    }
    let size = user_size.min(i32::MAX as u32) as i32;
    u32::from(imports::WideCharToMultiByte(0, 0, addr_of(&mut wide), -1, user, size, 0, 0) != 0)
}

// ------------------------------------------------------------ environment

/// `BOOL SetEnvironmentStringsA(LPCH NewEnvironment)`: the block through the
/// ANSI code page (inferred, as `SetEnvironmentVariableA`), then the W form.
#[unsafe(no_mangle)]
pub extern "system" fn SetEnvironmentStringsA(new: Ptr) -> u32 {
    let new = nt_types::wide(new);
    if new == 0 {
        return fail(ERROR_INVALID_PARAMETER);
    }
    let bytes = GuestPtr::<u8>::new(new);
    let mut n = 0usize;
    while bytes.add(n).read() != 0 {
        n += ptr::strlen(new + n as u64) + 1;
    }
    // The strings with their NULs, and the block's last NUL. An empty block
    // ends in two all the same.
    let n = n as i32 + 1;
    let units = imports::MultiByteToWideChar(0, 0, new, n, 0, 0).max(1);
    let Some(w) = HeapBlock::new(2 * (units as u64 + 1)) else { return fail(ERROR_NOT_ENOUGH_MEMORY) };
    imports::MultiByteToWideChar(0, 0, new, n, w.addr(), units);
    GuestPtr::<u16>::new(w.addr()).add(units as usize).write(0);
    imports::SetEnvironmentStringsW(w.addr())
}
