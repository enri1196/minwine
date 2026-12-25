//! Anonymous pipes (M9 Task 15 step 1, D282): `CreatePipe`,
//! `PeekNamedPipe`, `GetNamedPipeInfo`, `SetNamedPipeHandleState`, over
//! `NtCreateNamedPipeFile`, the pipe information classes and
//! `FSCTL_PIPE_PEEK`, as Windows' own kernelbase makes them (the access of
//! each end and the quotas are native observations); named pipes (step 2,
//! D284) below.

use guest_common::field;
use guest_common::ptr::{self, GuestPtr, addr_of, read_u32, write_ptr, write_u32};
use nt_types::NtStatus;
use nt_types::abi::{
    FilePipeInformation, FilePipeLocalInformation, FilePipePeekBuffer, FilePipeWaitForBuffer, Overlapped,
};
use nt_types::file::{access as acc, disposition as d, info_class as ic, options as opt, pipe};

use crate::base::{
    self, BuffPtr, FALSE, IoStatusBlock, OBJ_CASE_INSENSITIVE, ObjectAttributes, TRUE, UnicodeString, err,
};
use crate::imports::{self, HeapBlock};
use nt_types::{Ptr, SPtr};

/// `\Device\NamedPipe\`, NUL-terminated.
static ROOT: [u16; 19] = {
    let s = b"\\Device\\NamedPipe\\";
    let mut w = [0u16; 19];
    let mut i = 0;
    while i < s.len() {
        w[i] = s[i] as u16;
        i += 1;
    }
    w
};
static EMPTY: [u16; 1] = [0];

const SHARE_READ_WRITE: u32 = 3;
/// `CreatePipe`'s default timeout (120 s, relative), as Windows passes it.
const DEFAULT_TIMEOUT: i64 = -1_200_000_000;

fn string_of(units: &'static [u16]) -> UnicodeString {
    let len = (2 * (units.len() - 1)) as u16;
    UnicodeString { length: len, maximum_length: len + 2, buffer: BuffPtr::of(units) }
}

/// `BOOL CreatePipe(PHANDLE hReadPipe, PHANDLE hWritePipe,
/// LPSECURITY_ATTRIBUTES lpPipeAttributes, DWORD nSize)`
#[unsafe(no_mangle)]
pub extern "system" fn CreatePipe(read: Ptr, write: Ptr, sa: Ptr, size: u32) -> u32 {
    let read = nt_types::wide(read);
    let write = nt_types::wide(write);
    let sa = nt_types::wide(sa);
    let attrs = OBJ_CASE_INSENSITIVE | base::inherit(sa);
    // The pipe file system's root.
    let mut root_name = string_of(&ROOT);
    let mut root_oa = ObjectAttributes::new(addr_of(&mut root_name), OBJ_CASE_INSENSITIVE);
    let (mut root, mut iosb) = (0u64, IoStatusBlock::default());
    let s = imports::NtOpenFile(
        addr_of(&mut root),
        acc::GENERIC_READ | acc::SYNCHRONIZE,
        addr_of(&mut root_oa),
        addr_of(&mut iosb),
        SHARE_READ_WRITE,
        0,
    );
    if s != 0 {
        return fail_nt(s);
    }
    // The read end: an unnamed instance's server end.
    let quota = if size == 0 { pipe::DEFAULT_QUOTA } else { size };
    let mut empty = string_of(&EMPTY);
    let mut oa = ObjectAttributes::new(addr_of(&mut empty), attrs);
    oa.root_directory = nt_types::narrow(root);
    let mut timeout = DEFAULT_TIMEOUT;
    let mut r = 0u64;
    let s = imports::NtCreateNamedPipeFile(
        addr_of(&mut r),
        acc::GENERIC_READ | acc::FILE_WRITE_ATTRIBUTES | acc::SYNCHRONIZE,
        addr_of(&mut oa),
        addr_of(&mut iosb),
        SHARE_READ_WRITE,
        d::FILE_CREATE,
        opt::FILE_SYNCHRONOUS_IO_NONALERT,
        pipe::BYTE_STREAM_TYPE,
        pipe::BYTE_STREAM_MODE,
        pipe::QUEUE_OPERATION,
        1,
        quota,
        quota,
        addr_of(&mut timeout),
    );
    imports::NtClose(root);
    if s != 0 {
        return fail_nt(s);
    }
    // The write end: the client end, opened relative to the read end.
    oa.root_directory = nt_types::narrow(r);
    let mut w = 0u64;
    let s = imports::NtOpenFile(
        addr_of(&mut w),
        acc::GENERIC_WRITE | acc::FILE_READ_ATTRIBUTES | acc::SYNCHRONIZE,
        addr_of(&mut oa),
        addr_of(&mut iosb),
        SHARE_READ_WRITE,
        opt::FILE_SYNCHRONOUS_IO_NONALERT | opt::FILE_NON_DIRECTORY_FILE,
    );
    if s != 0 {
        imports::NtClose(r);
        return fail_nt(s);
    }
    write_ptr(read, r);
    write_ptr(write, w);
    TRUE
}

fn fail_nt(s: u32) -> u32 {
    base::nt_error(s);
    FALSE
}

/// `BOOL PeekNamedPipe(HANDLE hNamedPipe, LPVOID lpBuffer, DWORD nBufferSize,
/// LPDWORD lpBytesRead, LPDWORD lpTotalBytesAvail, LPDWORD lpBytesLeftThisMessage)`
#[unsafe(no_mangle)]
pub extern "system" fn PeekNamedPipe(h: SPtr, buffer: Ptr, size: u32, read: Ptr, avail: Ptr, left: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let buffer = nt_types::wide(buffer);
    let read = nt_types::wide(read);
    let avail = nt_types::wide(avail);
    let left = nt_types::wide(left);
    let size = if buffer == 0 { 0 } else { size };
    let header = size_of::<FilePipePeekBuffer>();
    let total = (size as u64).saturating_add(header as u64);
    if total > u32::MAX as u64 {
        return base::fail(err::NOT_ENOUGH_MEMORY);
    }
    let Some(peek) = HeapBlock::new(total) else {
        return base::fail(err::NOT_ENOUGH_MEMORY);
    };
    let out = GuestPtr::<FilePipePeekBuffer>::new(peek.addr());
    let mut iosb = IoStatusBlock::default();
    let s =
        imports::NtFsControlFile(h, 0, 0, 0, addr_of(&mut iosb), pipe::FSCTL_PIPE_PEEK, 0, 0, out.addr(), total as u32);
    // More data than room is a success: the room is filled.
    if s != 0 && s != NtStatus::BUFFER_OVERFLOW.to_raw() {
        return fail_nt(s);
    }
    let got = (nt_types::wide(iosb.information) as u32).saturating_sub(header as u32);
    if got > 0 {
        // `Data`, after the fixed part.
        ptr::copy(buffer, out.add(1).addr(), got as u64);
    }
    if read != 0 {
        write_u32(read, got);
    }
    if avail != 0 {
        write_u32(avail, field!(out, FilePipePeekBuffer.read_data_available).read());
    }
    if left != 0 {
        // The message length less what was read: wraps for a byte pipe, as
        // observed (D282).
        write_u32(left, field!(out, FilePipePeekBuffer.message_length).read().wrapping_sub(got));
    }
    TRUE
}

/// `BOOL GetNamedPipeInfo(HANDLE hNamedPipe, LPDWORD lpFlags, LPDWORD
/// lpOutBufferSize, LPDWORD lpInBufferSize, LPDWORD lpMaxInstances)`
#[unsafe(no_mangle)]
pub extern "system" fn GetNamedPipeInfo(h: SPtr, flags: Ptr, out_size: Ptr, in_size: Ptr, max: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let flags = nt_types::wide(flags);
    let out_size = nt_types::wide(out_size);
    let in_size = nt_types::wide(in_size);
    let max = nt_types::wide(max);
    let info = match local_info(h) {
        Ok(i) => i,
        Err(s) => return fail_nt(s),
    };
    if flags != 0 {
        let server = if info.named_pipe_end == pipe::SERVER_END { 1 } else { 0 };
        let message = if info.named_pipe_type == pipe::MESSAGE_TYPE { 4 } else { 0 };
        write_u32(flags, server | message);
    }
    // The outbound and inbound quotas (observed equal for CreatePipe's
    // pair at either end).
    if out_size != 0 {
        write_u32(out_size, info.outbound_quota);
    }
    if in_size != 0 {
        write_u32(in_size, info.inbound_quota);
    }
    if max != 0 {
        let m = info.maximum_instances;
        write_u32(max, if m == pipe::UNLIMITED_INSTANCES { 255 } else { m });
    }
    TRUE
}

/// `BOOL SetNamedPipeHandleState(HANDLE hNamedPipe, LPDWORD lpMode,
/// LPDWORD lpMaxCollectionCount, LPDWORD lpCollectDataTimeout)`
#[unsafe(no_mangle)]
pub extern "system" fn SetNamedPipeHandleState(h: SPtr, mode: Ptr, count: Ptr, timeout: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let mode = nt_types::wide(mode);
    let count = nt_types::wide(count);
    let timeout = nt_types::wide(timeout);
    const PIPE_READMODE_MESSAGE: u32 = 2;
    const PIPE_NOWAIT: u32 = 1;
    if mode != 0 {
        let m = read_u32(mode);
        if m & !(PIPE_READMODE_MESSAGE | PIPE_NOWAIT) != 0 {
            return base::fail(err::INVALID_PARAMETER);
        }
        let mut info = FilePipeInformation {
            read_mode: if m & PIPE_READMODE_MESSAGE != 0 { pipe::MESSAGE_MODE } else { pipe::BYTE_STREAM_MODE },
            completion_mode: if m & PIPE_NOWAIT != 0 { pipe::COMPLETE_OPERATION } else { pipe::QUEUE_OPERATION },
        };
        let size = size_of::<FilePipeInformation>() as u32;
        let s = crate::file::set_info(h, ic::FILE_PIPE_INFORMATION, addr_of(&mut info), size);
        if s != 0 {
            return fail_nt(s);
        }
    }
    if count != 0 || timeout != 0 {
        // FILE_PIPE_REMOTE_INFORMATION { CollectDataTime, MaximumCollectionCount }:
        // a local pipe refuses it (observed: 87).
        let mut info = [0u64; 2];
        if timeout != 0 {
            info[0] = (-(read_u32(timeout) as i64 * 10_000)) as u64;
        }
        if count != 0 {
            info[1] = read_u32(count) as u64;
        }
        let s = crate::file::set_info(h, ic::FILE_PIPE_REMOTE_INFORMATION, addr_of(&mut info), 16);
        if s != 0 {
            return fail_nt(s);
        }
    }
    TRUE
}

// Named pipes (M9 Task 15 step 2, D284): the Win32 calls over
// `NtCreateNamedPipeFile`, `NtCreateFile`, the pipe information classes and
// `FSCTL_PIPE_LISTEN`/`_DISCONNECT`/`_WAIT`, with the error codes observed
// natively (run r1).

const PIPE_ACCESS_INBOUND: u32 = 1;
const PIPE_ACCESS_OUTBOUND: u32 = 2;
const FILE_FLAG_FIRST_PIPE_INSTANCE: u32 = 0x0008_0000;
const FILE_FLAG_WRITE_THROUGH: u32 = 0x8000_0000;
const FILE_FLAG_OVERLAPPED: u32 = 0x4000_0000;
const WRITE_DAC: u32 = 0x0004_0000;
const ACCESS_SYSTEM_SECURITY: u32 = 0x0100_0000;
const PIPE_NOWAIT: u32 = 1;
const PIPE_READMODE_MESSAGE: u32 = 2;
const PIPE_TYPE_MESSAGE: u32 = 4;
const PIPE_REJECT_REMOTE_CLIENTS: u32 = 8;
const PIPE_UNLIMITED_INSTANCES: u32 = 255;
/// `MAX_PATH`: a pipe name string this long is refused (observed: 260 and
/// longer give ERROR_PATH_NOT_FOUND, 257 works).
const MAX_PATH: usize = 260;
const NMPWAIT_USE_DEFAULT_WAIT: u32 = 0;
const NMPWAIT_WAIT_FOREVER: u32 = 0xFFFF_FFFF;
const ERROR_PIPE_BUSY: u32 = 231;
const ERROR_BAD_PATHNAME: u32 = 161;
const ERROR_BAD_NETPATH: u32 = 53;
const ERROR_IO_PENDING: u32 = 997;
const STATUS_PENDING: u32 = 0x103;

/// `HANDLE CreateNamedPipeW(LPCWSTR lpName, DWORD dwOpenMode, DWORD
/// dwPipeMode, DWORD nMaxInstances, DWORD nOutBufferSize, DWORD
/// nInBufferSize, DWORD nDefaultTimeOut, LPSECURITY_ATTRIBUTES)`
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn CreateNamedPipeW(
    name: Ptr,
    open_mode: u32,
    pipe_mode: u32,
    max: u32,
    out_size: u32,
    in_size: u32,
    timeout_ms: u32,
    sa: Ptr,
) -> u64 {
    let name = nt_types::wide(name);
    let sa = nt_types::wide(sa);
    const OPEN_VALID: u32 = PIPE_ACCESS_INBOUND
        | PIPE_ACCESS_OUTBOUND
        | FILE_FLAG_FIRST_PIPE_INSTANCE
        | FILE_FLAG_WRITE_THROUGH
        | FILE_FLAG_OVERLAPPED
        | WRITE_DAC
        | ACCESS_SYSTEM_SECURITY;
    const MODE_VALID: u32 = PIPE_NOWAIT | PIPE_READMODE_MESSAGE | PIPE_TYPE_MESSAGE | PIPE_REJECT_REMOTE_CLIENTS;
    // Observed: no direction, unknown bits, byte type with message read
    // mode, and a maximum of 0 or above 255 are all 87.
    if open_mode & !OPEN_VALID != 0
        || open_mode & (PIPE_ACCESS_INBOUND | PIPE_ACCESS_OUTBOUND) == 0
        || pipe_mode & !MODE_VALID != 0
        || pipe_mode & (PIPE_TYPE_MESSAGE | PIPE_READMODE_MESSAGE) == PIPE_READMODE_MESSAGE
        || max == 0
        || max > PIPE_UNLIMITED_INSTANCES
    {
        base::set_error(err::INVALID_PARAMETER);
        return base::INVALID_HANDLE_VALUE;
    }
    if name != 0 && ptr::wcslen(name) >= MAX_PATH {
        base::set_error(err::PATH_NOT_FOUND);
        return base::INVALID_HANDLE_VALUE;
    }
    if let Some(e) = remote(name) {
        base::set_error(e);
        return base::INVALID_HANDLE_VALUE;
    }
    let mut path = match base::NtPath::new(name) {
        Ok(p) => p,
        Err(s) => {
            base::nt_error(s);
            return base::INVALID_HANDLE_VALUE;
        }
    };
    let mut access = acc::SYNCHRONIZE | open_mode & (WRITE_DAC | ACCESS_SYSTEM_SECURITY);
    if open_mode & PIPE_ACCESS_INBOUND != 0 {
        access |= acc::GENERIC_READ;
    }
    if open_mode & PIPE_ACCESS_OUTBOUND != 0 {
        access |= acc::GENERIC_WRITE;
    }
    let mut options = 0;
    if open_mode & FILE_FLAG_OVERLAPPED == 0 {
        options |= opt::FILE_SYNCHRONOUS_IO_NONALERT;
    }
    if open_mode & FILE_FLAG_WRITE_THROUGH != 0 {
        options |= opt::FILE_WRITE_THROUGH;
    }
    let disposition = if open_mode & FILE_FLAG_FIRST_PIPE_INSTANCE != 0 { d::FILE_CREATE } else { d::FILE_OPEN_IF };
    let attrs = OBJ_CASE_INSENSITIVE | base::inherit(sa);
    // nDefaultTimeOut 0 is 50 ms (documented).
    let ms = if timeout_ms == 0 { 50 } else { timeout_ms };
    let mut timeout = -(ms as i64 * 10_000);
    let mut oa = ObjectAttributes::new(addr_of(&mut path.us), attrs);
    let (mut h, mut iosb) = (0u64, IoStatusBlock::default());
    let s = imports::NtCreateNamedPipeFile(
        addr_of(&mut h),
        access,
        addr_of(&mut oa),
        addr_of(&mut iosb),
        SHARE_READ_WRITE,
        disposition,
        options,
        if pipe_mode & PIPE_TYPE_MESSAGE != 0 { pipe::MESSAGE_TYPE } else { pipe::BYTE_STREAM_TYPE },
        if pipe_mode & PIPE_READMODE_MESSAGE != 0 { pipe::MESSAGE_MODE } else { pipe::BYTE_STREAM_MODE },
        if pipe_mode & PIPE_NOWAIT != 0 { pipe::COMPLETE_OPERATION } else { pipe::QUEUE_OPERATION },
        if max == PIPE_UNLIMITED_INSTANCES { pipe::UNLIMITED_INSTANCES } else { max },
        in_size,
        out_size,
        addr_of(&mut timeout),
    );
    if s != 0 {
        base::nt_error(s);
        return base::INVALID_HANDLE_VALUE;
    }
    // A later instance of an existing pipe: ERROR_ALREADY_EXISTS (observed).
    base::set_error(if iosb.information == nt_types::narrow(nt_types::file::created::FILE_CREATED) {
        err::SUCCESS
    } else {
        err::ALREADY_EXISTS
    });
    h
}

/// `HANDLE CreateNamedPipeA(...)`
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn CreateNamedPipeA(
    name: Ptr,
    open_mode: u32,
    pipe_mode: u32,
    max: u32,
    out_size: u32,
    in_size: u32,
    timeout_ms: u32,
    sa: Ptr,
) -> u64 {
    let name = nt_types::wide(name);
    let sa = nt_types::wide(sa);
    let Some(w) = base::Wide::from_ansi(name) else {
        base::set_error(err::NOT_ENOUGH_MEMORY);
        return base::INVALID_HANDLE_VALUE;
    };
    CreateNamedPipeW(
        nt_types::narrow(w.ptr()),
        open_mode,
        pipe_mode,
        max,
        out_size,
        in_size,
        timeout_ms,
        nt_types::narrow(sa),
    )
}

/// `\\server\pipe\` names (not `\\.\`, `\\?\`): remote pipes are not
/// supported (default, D284).
fn remote(name: u64) -> Option<u32> {
    if name == 0 || ptr::wcslen(name) < 3 {
        return None;
    }
    let c = |i: u64| GuestPtr::<u16>::new(name).add(i as usize).read();
    let sep = |u: u16| u == b'\\' as u16 || u == b'/' as u16;
    if sep(c(0)) && sep(c(1)) && !(c(2) == b'.' as u16 || c(2) == b'?' as u16) {
        return Some(ERROR_BAD_NETPATH);
    }
    None
}

/// An `OVERLAPPED`'s request, or a private one waited for: the shape every
/// pipe control call here shares (as `ReadFile`'s, D260).
fn control(h: u64, code: u32, input: u64, input_len: u32, ov: u64) -> u32 {
    if ov != 0 {
        let o = GuestPtr::<Overlapped>::new(ov);
        let event = field!(o, Overlapped.event).read();
        let ctx = if event & 1 != 0 { 0 } else { ov };
        field!(o, Overlapped.internal).write(nt_types::narrow(STATUS_PENDING as u64));
        let s = imports::NtFsControlFile(h, nt_types::wide(event), 0, ctx, ov, code, input, input_len, 0, 0);
        if s == STATUS_PENDING {
            return base::fail(ERROR_IO_PENDING);
        }
        return base::bool_of(s);
    }
    let mut iosb = IoStatusBlock::default();
    let mut s = imports::NtFsControlFile(h, 0, 0, 0, addr_of(&mut iosb), code, input, input_len, 0, 0);
    if s == STATUS_PENDING {
        // An asynchronous handle with no OVERLAPPED: wait on the file.
        imports::NtWaitForSingleObject(h, 0, 0);
        s = nt_types::wide(iosb.status) as u32;
    }
    base::bool_of(s)
}

/// `BOOL ConnectNamedPipe(HANDLE hNamedPipe, LPOVERLAPPED lpOverlapped)`
#[unsafe(no_mangle)]
pub extern "system" fn ConnectNamedPipe(h: SPtr, ov: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let ov = nt_types::wide(ov);
    control(h, pipe::FSCTL_PIPE_LISTEN, 0, 0, ov)
}

/// `BOOL DisconnectNamedPipe(HANDLE hNamedPipe)`
#[unsafe(no_mangle)]
pub extern "system" fn DisconnectNamedPipe(h: SPtr) -> u32 {
    let h = nt_types::wide_s(h);
    control(h, pipe::FSCTL_PIPE_DISCONNECT, 0, 0, 0)
}

/// The pipe name of `\\.\pipe\<name>` (prefix not case sensitive): its
/// first unit's address and length, or `ERROR_BAD_PATHNAME` (observed for
/// `C:\...` and `\\.\foo\x`).
fn pipe_name(name: u64) -> Result<(u64, usize), u32> {
    if name == 0 {
        return Err(ERROR_BAD_PATHNAME);
    }
    let n = ptr::wcslen(name);
    let prefix = b"\\\\.\\pipe\\";
    if n < prefix.len() {
        return Err(ERROR_BAD_PATHNAME);
    }
    for (i, &b) in prefix.iter().enumerate() {
        let u = GuestPtr::<u16>::new(name).add(i).read();
        let u = if (b'a' as u16..=b'z' as u16).contains(&u) { u - 32 } else { u };
        let want = if b.is_ascii_lowercase() { (b - 32) as u16 } else { b as u16 };
        if u != want {
            return Err(remote(name).unwrap_or(ERROR_BAD_PATHNAME));
        }
    }
    Ok((name + 2 * prefix.len() as u64, n - prefix.len()))
}

/// `BOOL WaitNamedPipeW(LPCWSTR lpNamedPipeName, DWORD nTimeOut)` (D284):
/// `FSCTL_PIPE_WAIT` to `\Device\NamedPipe\`.
#[unsafe(no_mangle)]
pub extern "system" fn WaitNamedPipeW(name: Ptr, timeout_ms: u32) -> u32 {
    let name = nt_types::wide(name);
    let (units, n) = match pipe_name(name) {
        Ok(v) => v,
        Err(e) => return base::fail(e),
    };
    let bytes = 2 * n;
    let total = size_of::<FilePipeWaitForBuffer>() + bytes;
    let Some(wait) = HeapBlock::new(total as u64) else {
        return base::fail(err::NOT_ENOUGH_MEMORY);
    };
    let buf = wait.addr();
    let header = GuestPtr::<FilePipeWaitForBuffer>::new(buf);
    let (timeout, specified) = match timeout_ms {
        NMPWAIT_USE_DEFAULT_WAIT => (0i64, 0u8),
        NMPWAIT_WAIT_FOREVER => (i64::MIN, 1),
        ms => (-(ms as i64 * 10_000), 1),
    };
    // The fixed part's 14 bytes, the zero after `TimeoutSpecified` included,
    // then `Name`.
    header.write(FilePipeWaitForBuffer {
        timeout,
        name_length: bytes as u32,
        timeout_specified: specified,
        _pad: Default::default(),
    });
    ptr::copy(header.add(1).addr(), units, bytes as u64);
    let mut root_name = string_of(&ROOT);
    let mut root_oa = ObjectAttributes::new(addr_of(&mut root_name), OBJ_CASE_INSENSITIVE);
    let (mut root, mut iosb) = (0u64, IoStatusBlock::default());
    let mut s = imports::NtOpenFile(
        addr_of(&mut root),
        acc::GENERIC_READ | acc::SYNCHRONIZE,
        addr_of(&mut root_oa),
        addr_of(&mut iosb),
        SHARE_READ_WRITE,
        opt::FILE_SYNCHRONOUS_IO_NONALERT,
    );
    if s == 0 {
        s = imports::NtFsControlFile(root, 0, 0, 0, addr_of(&mut iosb), pipe::FSCTL_PIPE_WAIT, buf, total as u32, 0, 0);
        imports::NtClose(root);
    }
    base::bool_of(s)
}

/// `BOOL WaitNamedPipeA(LPCSTR lpNamedPipeName, DWORD nTimeOut)`
#[unsafe(no_mangle)]
pub extern "system" fn WaitNamedPipeA(name: Ptr, timeout_ms: u32) -> u32 {
    let name = nt_types::wide(name);
    let Some(w) = base::Wide::from_ansi(name) else {
        return base::fail(err::NOT_ENOUGH_MEMORY);
    };
    WaitNamedPipeW(nt_types::narrow(w.ptr()), timeout_ms)
}

/// The local information of a pipe handle, or the failure's status.
fn local_info(h: u64) -> Result<FilePipeLocalInformation, u32> {
    let mut info = FilePipeLocalInformation::default();
    let mut iosb = IoStatusBlock::default();
    let s = imports::NtQueryInformationFile(
        h,
        addr_of(&mut iosb),
        addr_of(&mut info),
        size_of::<FilePipeLocalInformation>() as u32,
        ic::FILE_PIPE_LOCAL_INFORMATION,
    );
    if s != 0 { Err(s) } else { Ok(info) }
}

/// The read and completion modes of a pipe handle, or the failure's status.
fn pipe_modes(h: u64) -> Result<FilePipeInformation, u32> {
    let mut modes = FilePipeInformation::default();
    let mut iosb = IoStatusBlock::default();
    let size = size_of::<FilePipeInformation>() as u32;
    let s =
        imports::NtQueryInformationFile(h, addr_of(&mut iosb), addr_of(&mut modes), size, ic::FILE_PIPE_INFORMATION);
    if s != 0 { Err(s) } else { Ok(modes) }
}

/// `BOOL TransactNamedPipe(HANDLE hNamedPipe, LPVOID lpInBuffer, DWORD
/// nInBufferSize, LPVOID lpOutBuffer, DWORD nOutBufferSize, LPDWORD
/// lpBytesRead, LPOVERLAPPED lpOverlapped)` (D284): after the observed
/// checks (a byte pipe or byte read mode 230, unread data 231), a write of
/// the message, then a read of the reply as `ReadFile` makes it.
#[unsafe(no_mangle)]
pub extern "system" fn TransactNamedPipe(
    h: SPtr,
    input: Ptr,
    input_len: u32,
    output: Ptr,
    output_len: u32,
    read: Ptr,
    ov: Ptr,
) -> u32 {
    let h = nt_types::wide_s(h);
    let input = nt_types::wide(input);
    let output = nt_types::wide(output);
    let read = nt_types::wide(read);
    let ov = nt_types::wide(ov);
    let info = match local_info(h) {
        Ok(i) => i,
        Err(s) => return fail_nt(s),
    };
    let modes = match pipe_modes(h) {
        Ok(m) => m,
        Err(s) => return fail_nt(s),
    };
    if info.named_pipe_type != pipe::MESSAGE_TYPE || modes.read_mode != pipe::MESSAGE_MODE {
        return fail_nt(NtStatus::INVALID_PIPE_STATE.to_raw());
    }
    if info.read_data_available != 0 {
        return fail_nt(NtStatus::PIPE_BUSY.to_raw());
    }
    // The write, whole, before the read begins.
    let mut n = 0u32;
    let wrote = if ov != 0 {
        let ev = event();
        if ev == 0 {
            return base::fail(err::NOT_ENOUGH_MEMORY);
        }
        // The low bit: no completion-port packet for this private write.
        let mut wov = nt_types::abi::Overlapped { event: nt_types::narrow(ev | 1), ..Default::default() };
        let ok = crate::file::WriteFile(
            nt_types::narrow(h),
            nt_types::narrow(input),
            input_len,
            nt_types::narrow(addr_of(&mut n)),
            nt_types::narrow(addr_of(&mut wov)),
        );
        let ok = ok != 0
            || (ptr::last_error() == ERROR_IO_PENDING
                && crate::file::GetOverlappedResult(
                    nt_types::narrow(h),
                    nt_types::narrow(addr_of(&mut wov)),
                    nt_types::narrow(addr_of(&mut n)),
                    TRUE,
                ) != 0);
        imports::NtClose(ev);
        ok
    } else {
        crate::file::WriteFile(
            nt_types::narrow(h),
            nt_types::narrow(input),
            input_len,
            nt_types::narrow(addr_of(&mut n)),
            0,
        ) != 0
    };
    if !wrote {
        return FALSE;
    }
    crate::file::ReadFile(
        nt_types::narrow(h),
        nt_types::narrow(output),
        output_len,
        nt_types::narrow(read),
        nt_types::narrow(ov),
    )
}

/// A private notification event, not signalled.
fn event() -> u64 {
    let mut h = 0u64;
    let s = imports::NtCreateEvent(addr_of(&mut h), 0x1F_0003, 0, 0, 0);
    if s != 0 { 0 } else { h }
}

/// `BOOL CallNamedPipeW(LPCWSTR lpNamedPipeName, LPVOID lpInBuffer, DWORD
/// nInBufferSize, LPVOID lpOutBuffer, DWORD nOutBufferSize, LPDWORD
/// lpBytesRead, DWORD nTimeOut)` (D284, observed): open (a busy pipe:
/// wait, then one more open, whose error is returned), message read mode,
/// transact, close.
#[unsafe(no_mangle)]
pub extern "system" fn CallNamedPipeW(
    name: Ptr,
    input: Ptr,
    input_len: u32,
    output: Ptr,
    output_len: u32,
    read: Ptr,
    timeout_ms: u32,
) -> u32 {
    let name = nt_types::wide(name);
    let input = nt_types::wide(input);
    let output = nt_types::wide(output);
    let read = nt_types::wide(read);
    let open =
        || crate::file::CreateFileW(nt_types::narrow(name), acc::GENERIC_READ | acc::GENERIC_WRITE, 0, 0, 3, 0, 0);
    let mut h = open();
    if h == base::INVALID_HANDLE_VALUE {
        if ptr::last_error() != ERROR_PIPE_BUSY {
            return FALSE;
        }
        WaitNamedPipeW(nt_types::narrow(name), timeout_ms);
        h = open();
        if h == base::INVALID_HANDLE_VALUE {
            return FALSE;
        }
    }
    let mut mode = PIPE_READMODE_MESSAGE;
    let ok = SetNamedPipeHandleState(nt_types::narrow(h), nt_types::narrow(addr_of(&mut mode)), 0, 0) != 0
        && TransactNamedPipe(
            nt_types::narrow(h),
            nt_types::narrow(input),
            input_len,
            nt_types::narrow(output),
            output_len,
            nt_types::narrow(read),
            0,
        ) != 0;
    let e = ptr::last_error();
    imports::NtClose(h);
    if !ok {
        return base::fail(e);
    }
    TRUE
}

/// `BOOL CallNamedPipeA(...)`
#[unsafe(no_mangle)]
pub extern "system" fn CallNamedPipeA(
    name: Ptr,
    input: Ptr,
    input_len: u32,
    output: Ptr,
    output_len: u32,
    read: Ptr,
    timeout_ms: u32,
) -> u32 {
    let name = nt_types::wide(name);
    let input = nt_types::wide(input);
    let output = nt_types::wide(output);
    let read = nt_types::wide(read);
    let Some(w) = base::Wide::from_ansi(name) else {
        return base::fail(err::NOT_ENOUGH_MEMORY);
    };
    CallNamedPipeW(
        nt_types::narrow(w.ptr()),
        nt_types::narrow(input),
        input_len,
        nt_types::narrow(output),
        output_len,
        nt_types::narrow(read),
        timeout_ms,
    )
}

/// `BOOL GetNamedPipeHandleStateW(HANDLE hNamedPipe, LPDWORD lpState,
/// LPDWORD lpCurInstances, LPDWORD lpMaxCollectionCount, LPDWORD
/// lpCollectDataTimeout, LPWSTR lpUserName, DWORD nMaxUserNameSize)`
/// (observed, D284): a collection count or timeout is 87 on a local pipe;
/// the user name is answered on a server end only (an empty name here,
/// default), a client's is `ERROR_INVALID_FUNCTION`.
#[unsafe(no_mangle)]
pub extern "system" fn GetNamedPipeHandleStateW(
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
    if max_count != 0 || collect_timeout != 0 {
        return base::fail(err::INVALID_PARAMETER);
    }
    let mut modes = FilePipeInformation::default();
    if state != 0 {
        modes = match pipe_modes(h) {
            Ok(m) => m,
            Err(s) => return fail_nt(s),
        };
    }
    let info = if cur != 0 || user != 0 {
        match local_info(h) {
            Ok(i) => Some(i),
            Err(s) => return fail_nt(s),
        }
    } else {
        None
    };
    if user != 0 {
        if info.is_some_and(|i| i.named_pipe_end != pipe::SERVER_END) {
            return fail_nt(NtStatus::ILLEGAL_FUNCTION.to_raw());
        }
        if user_size == 0 {
            return base::fail(err::INSUFFICIENT_BUFFER);
        }
        ptr::write_u16(user, 0);
    }
    if state != 0 {
        let mut st = 0;
        if modes.completion_mode == pipe::COMPLETE_OPERATION {
            st |= PIPE_NOWAIT;
        }
        if modes.read_mode == pipe::MESSAGE_MODE {
            st |= PIPE_READMODE_MESSAGE;
        }
        write_u32(state, st);
    }
    if cur != 0
        && let Some(i) = info
    {
        write_u32(cur, i.current_instances.min(PIPE_UNLIMITED_INSTANCES));
    }
    TRUE
}

/// `BOOL GetNamedPipeAttribute(HANDLE Pipe, PIPE_ATTRIBUTE_TYPE AttributeType,
/// PSTR AttributeName, PVOID AttributeValue, PSIZE_T AttributeValueLength)`
/// (D1121): one attribute of the pipe (0), the connection (1) or the handle
/// (2), through the matching `FSCTL_PIPE_GET_*_ATTRIBUTE`. Undocumented on
/// Learn: the prototype is the SDK's `namedpipeapi.h`'s. An unknown name is
/// `ERROR_NOT_FOUND`, an unknown type `ERROR_INVALID_PARAMETER`, and the length
/// is written on success only (native run 51756426351, D1261).
#[unsafe(no_mangle)]
pub extern "system" fn GetNamedPipeAttribute(h: SPtr, kind: u32, name: Ptr, value: Ptr, length: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let name = nt_types::wide(name);
    let value = nt_types::wide(value);
    let length = nt_types::wide(length);
    let code = match kind {
        0 => pipe::FSCTL_PIPE_GET_PIPE_ATTRIBUTE,
        1 => pipe::FSCTL_PIPE_GET_CONNECTION_ATTRIBUTE,
        2 => pipe::FSCTL_PIPE_GET_HANDLE_ATTRIBUTE,
        _ => return base::fail(err::INVALID_PARAMETER),
    };
    if name == 0 || length == 0 {
        return base::fail(err::INVALID_PARAMETER);
    }
    let room = if value == 0 { 0 } else { ptr::read_ptr(length).min(u32::MAX as u64) as u32 };
    let mut iosb = IoStatusBlock::default();
    let input = ptr::strlen(name) as u32 + 1;
    let s = imports::NtFsControlFile(h, 0, 0, 0, addr_of(&mut iosb), code, name, input, value, room);
    if s != 0 {
        return fail_nt(s);
    }
    ptr::write_ptr(length, nt_types::wide(iosb.information));
    TRUE
}
