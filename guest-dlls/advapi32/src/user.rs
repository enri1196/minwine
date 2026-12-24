//! `GetUserNameA/W` (M10, D782): the name of the user the process runs as,
//! which The target program's crash handler asks for.
//!
//! Windows takes it from the thread's or process's token (inferred). Minwine's
//! one user is the one whose profile the loader set up, and whose name it
//! put in the `USERNAME` variable, so the name is read from there: partial
//! against Windows, as a program that changes `USERNAME` changes the answer.

use guest_common::ptr::{GuestPtr, read_u32, write_u32};

use crate::imports as k;
use nt_types::Ptr;

const TRUE: u32 = 1;
const FALSE: u32 = 0;
const ERROR_INSUFFICIENT_BUFFER: u32 = 122;
/// No name to give (inferred: Windows' token always has one).
const ERROR_NONE_MAPPED: u32 = 1332;
/// `UNLEN`.
pub(crate) const UNLEN: usize = 256;
const CP_ACP: u32 = 0;

fn fail(e: u32) -> u32 {
    k::SetLastError(e);
    FALSE
}

/// The user's name in `buf`, its length in units (no NUL), or `None`.
pub(crate) fn name(buf: &mut [u16; UNLEN + 1]) -> Option<usize> {
    let var: [u16; 9] = [b'U', b'S', b'E', b'R', b'N', b'A', b'M', b'E', 0].map(u16::from);
    let n = k::GetEnvironmentVariableW(var.as_ptr() as u64, buf.as_mut_ptr() as u64, buf.len() as u32) as usize;
    (n != 0 && n <= UNLEN).then_some(n)
}

/// `BOOL GetUserNameW(LPWSTR lpBuffer, LPDWORD pcbBuffer)`: on success
/// `*pcbBuffer` is the count copied with the NUL; a buffer too small fails
/// with ERROR_INSUFFICIENT_BUFFER and `*pcbBuffer` the count needed, the NUL
/// included (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn GetUserNameW(out: Ptr, size: Ptr) -> u32 {
    let out = nt_types::wide(out);
    let size = nt_types::wide(size);
    let mut buf = [0u16; UNLEN + 1];
    let Some(n) = name(&mut buf) else { return fail(ERROR_NONE_MAPPED) };
    let need = n as u32 + 1;
    if read_u32(size) < need || out == 0 {
        write_u32(size, need);
        return fail(ERROR_INSUFFICIENT_BUFFER);
    }
    let dst = GuestPtr::<u16>::new(out);
    for (i, &c) in buf[..=n].iter().enumerate() {
        dst.add(i).write(c);
    }
    write_u32(size, need);
    TRUE
}

/// `BOOL GetUserNameA(LPSTR lpBuffer, LPDWORD pcbBuffer)`: the name in the
/// ANSI code page, counted in bytes as `GetUserNameW` counts units.
#[unsafe(no_mangle)]
pub extern "system" fn GetUserNameA(out: Ptr, size: Ptr) -> u32 {
    let out = nt_types::wide(out);
    let size = nt_types::wide(size);
    let mut buf = [0u16; UNLEN + 1];
    let Some(n) = name(&mut buf) else { return fail(ERROR_NONE_MAPPED) };
    let w = buf.as_ptr() as u64;
    let bytes = k::WideCharToMultiByte(CP_ACP, 0, w, n as i32, 0, 0, 0, 0);
    let need = bytes.max(0) as u32 + 1;
    if read_u32(size) < need || out == 0 {
        write_u32(size, need);
        return fail(ERROR_INSUFFICIENT_BUFFER);
    }
    k::WideCharToMultiByte(CP_ACP, 0, w, n as i32, out, bytes, 0, 0);
    GuestPtr::<u8>::new(out).add(bytes as usize).write(0);
    write_u32(size, need);
    TRUE
}
