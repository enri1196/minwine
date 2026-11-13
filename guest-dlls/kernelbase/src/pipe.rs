//! Anonymous pipes (M9 Task 15 step 1, D282): `CreatePipe`,
//! `PeekNamedPipe`, `GetNamedPipeInfo`, `SetNamedPipeHandleState`, over
//! `NtCreateNamedPipeFile`, the pipe information classes and
//! `FSCTL_PIPE_PEEK`, as Windows' own kernelbase makes them (the access of
//! each end and the quotas are native observations). Named pipes are Task 15
//! step 2.

use guest_common::ptr::{self, addr_of, read_u32, write_u32, write_u64};
use nt_types::NtStatus;
use nt_types::file::{access as acc, disposition as d, info_class as ic, options as opt, pipe};

use crate::base::{
    self, FALSE, IoStatus, OBJ_CASE_INSENSITIVE, OBJ_INHERIT, ObjectAttributes, TRUE, UnicodeString, err,
};
use crate::imports;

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
    UnicodeString { len, max: len + 2, buf: units.as_ptr() as u64 }
}

/// `BOOL CreatePipe(PHANDLE hReadPipe, PHANDLE hWritePipe,
/// LPSECURITY_ATTRIBUTES lpPipeAttributes, DWORD nSize)`
#[unsafe(no_mangle)]
pub extern "system" fn CreatePipe(read: u64, write: u64, sa: u64, size: u32) -> u32 {
    let mut attrs = OBJ_CASE_INSENSITIVE;
    if sa != 0 && read_u32(sa + 16) != 0 {
        attrs |= OBJ_INHERIT;
    }
    // The pipe file system's root.
    let mut root_name = string_of(&ROOT);
    let mut root_oa = ObjectAttributes::new(&mut root_name, OBJ_CASE_INSENSITIVE);
    let (mut root, mut iosb) = (0u64, IoStatus::default());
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
    let mut oa = ObjectAttributes::new(&mut empty, attrs);
    oa.root = root;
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
    oa.root = r;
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
    write_u64(read, r);
    write_u64(write, w);
    TRUE
}

fn fail_nt(s: u32) -> u32 {
    base::nt_error(s);
    FALSE
}

/// `BOOL PeekNamedPipe(HANDLE hNamedPipe, LPVOID lpBuffer, DWORD nBufferSize,
/// LPDWORD lpBytesRead, LPDWORD lpTotalBytesAvail, LPDWORD lpBytesLeftThisMessage)`
#[unsafe(no_mangle)]
pub extern "system" fn PeekNamedPipe(h: u64, buffer: u64, size: u32, read: u64, avail: u64, left: u64) -> u32 {
    let size = if buffer == 0 { 0 } else { size };
    let total = (size as u64).saturating_add(pipe::PEEK_HEADER as u64);
    if total > u32::MAX as u64 {
        return base::fail(err::NOT_ENOUGH_MEMORY);
    }
    let heap = base::process_heap();
    let out = imports::RtlAllocateHeap(heap, 0, total);
    if out == 0 {
        return base::fail(err::NOT_ENOUGH_MEMORY);
    }
    let mut iosb = IoStatus::default();
    let s = imports::NtFsControlFile(h, 0, 0, 0, addr_of(&mut iosb), pipe::FSCTL_PIPE_PEEK, 0, 0, out, total as u32);
    // More data than room is a success: the room is filled.
    if s != 0 && s != NtStatus::BUFFER_OVERFLOW.to_raw() {
        imports::RtlFreeHeap(heap, 0, out);
        return fail_nt(s);
    }
    let got = (iosb.information as u32).saturating_sub(pipe::PEEK_HEADER as u32);
    if got > 0 {
        ptr::copy(buffer, out + pipe::PEEK_HEADER as u64, got as u64);
    }
    if read != 0 {
        write_u32(read, got);
    }
    if avail != 0 {
        write_u32(avail, read_u32(out + 4));
    }
    if left != 0 {
        // The message length less what was read: wraps for a byte pipe, as
        // observed (D282).
        write_u32(left, read_u32(out + 12).wrapping_sub(got));
    }
    imports::RtlFreeHeap(heap, 0, out);
    TRUE
}

/// `BOOL GetNamedPipeInfo(HANDLE hNamedPipe, LPDWORD lpFlags, LPDWORD
/// lpOutBufferSize, LPDWORD lpInBufferSize, LPDWORD lpMaxInstances)`
#[unsafe(no_mangle)]
pub extern "system" fn GetNamedPipeInfo(h: u64, flags: u64, out_size: u64, in_size: u64, max: u64) -> u32 {
    let mut info = [0u32; 10];
    let mut iosb = IoStatus::default();
    let s = imports::NtQueryInformationFile(
        h,
        addr_of(&mut iosb),
        addr_of(&mut info),
        pipe::LOCAL_INFORMATION_SIZE as u32,
        ic::FILE_PIPE_LOCAL_INFORMATION,
    );
    if s != 0 {
        return fail_nt(s);
    }
    // FILE_PIPE_LOCAL_INFORMATION: type, configuration, maximum, current,
    // inbound quota, read available, outbound quota, write quota, state, end.
    if flags != 0 {
        let server = if info[9] == pipe::SERVER_END { 1 } else { 0 };
        let message = if info[0] == pipe::MESSAGE_TYPE { 4 } else { 0 };
        write_u32(flags, server | message);
    }
    // The outbound and inbound quotas (observed equal for CreatePipe's
    // pair at either end).
    if out_size != 0 {
        write_u32(out_size, info[6]);
    }
    if in_size != 0 {
        write_u32(in_size, info[4]);
    }
    if max != 0 {
        write_u32(max, if info[2] == pipe::UNLIMITED_INSTANCES { 255 } else { info[2] });
    }
    TRUE
}

/// `BOOL SetNamedPipeHandleState(HANDLE hNamedPipe, LPDWORD lpMode,
/// LPDWORD lpMaxCollectionCount, LPDWORD lpCollectDataTimeout)`
#[unsafe(no_mangle)]
pub extern "system" fn SetNamedPipeHandleState(h: u64, mode: u64, count: u64, timeout: u64) -> u32 {
    const PIPE_READMODE_MESSAGE: u32 = 2;
    const PIPE_NOWAIT: u32 = 1;
    if mode != 0 {
        let m = read_u32(mode);
        if m & !(PIPE_READMODE_MESSAGE | PIPE_NOWAIT) != 0 {
            return base::fail(err::INVALID_PARAMETER);
        }
        let mut info = [
            if m & PIPE_READMODE_MESSAGE != 0 { pipe::MESSAGE_MODE } else { pipe::BYTE_STREAM_MODE },
            if m & PIPE_NOWAIT != 0 { pipe::COMPLETE_OPERATION } else { pipe::QUEUE_OPERATION },
        ];
        let s = crate::file::set_info(h, ic::FILE_PIPE_INFORMATION, addr_of(&mut info), 8);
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
