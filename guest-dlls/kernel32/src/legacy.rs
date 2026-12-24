//! Functions of older Windows versions that kernel32 implements itself
//! (native run 49113584341: each is code in Windows' kernel32): the 16-bit
//! file functions (`_lopen` ...), the timer queue functions of the Windows
//! 2000 betas, and three ANSI or pipe forms.

use guest_common::ptr::{self, GuestPtr, addr_of};
use nt_types::abi::IoStatusBlock;
use nt_types::{Ptr, SPtr};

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

/// `HFILE _lopen(LPCSTR lpPathName, int iReadWrite)`: `OF_READ`, `OF_WRITE`
/// or `OF_READWRITE` with an `OF_SHARE_*` mode (Learn). `OF_SHARE_COMPAT`
/// shares for reading and writing, and any other bit is
/// `ERROR_INVALID_PARAMETER` (both inferred).
#[unsafe(no_mangle)]
pub extern "system" fn _lopen(name: Ptr, mode: u32) -> i32 {
    let name = nt_types::wide(name);
    let access = match mode & 0xF {
        0 => GENERIC_READ,
        1 => GENERIC_WRITE,
        2 => GENERIC_READ | GENERIC_WRITE,
        _ => {
            fail(ERROR_INVALID_PARAMETER);
            return HFILE_ERROR;
        }
    };
    let share = match mode & !0xF {
        // OF_SHARE_COMPAT, OF_SHARE_DENY_NONE.
        0 | 0x40 => FILE_SHARE_READ | FILE_SHARE_WRITE,
        // OF_SHARE_EXCLUSIVE.
        0x10 => 0,
        // OF_SHARE_DENY_WRITE.
        0x20 => FILE_SHARE_READ,
        // OF_SHARE_DENY_READ.
        0x30 => FILE_SHARE_WRITE,
        _ => {
            fail(ERROR_INVALID_PARAMETER);
            return HFILE_ERROR;
        }
    };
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
