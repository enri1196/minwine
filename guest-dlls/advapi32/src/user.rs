//! `GetUserNameA/W` (M10, D782): the name of the user the process runs as,
//! which The target program's crash handler asks for.
//!
//! Windows takes it from the thread's or process's token (inferred). Minwine's
//! one user is the one whose profile the loader set up, and whose name it
//! put in the `USERNAME` variable, so the name is read from there: partial
//! against Windows, as a program that changes `USERNAME` changes the answer.

use crate::error::{Win32, done};
use crate::imports as k;
use crate::ptr::{self, GuestPtr, GuestSlice};

/// No name to give (inferred: Windows' token always has one).
const NONE_MAPPED: Win32 = Win32(1332);
/// `UNLEN`.
pub const UNLEN: usize = 256;
const CP_ACP: u32 = 0;

/// The user's name in `buf`, its length in units (no NUL), or `None`.
pub fn name(buf: &mut [u16; UNLEN + 1]) -> Option<usize> {
    let var: [u16; 9] = [b'U', b'S', b'E', b'R', b'N', b'A', b'M', b'E', 0].map(u16::from);
    let size = buf.len() as u32;
    let n = k::GetEnvironmentVariableW(ptr::start_of(&var), ptr::start_of_mut(buf), size) as usize;
    (n != 0 && n <= UNLEN).then_some(n)
}

/// `name` and its NUL into the program's buffer of `*size` characters.
fn give<T: ptr::Pod>(name: &[T], out: GuestPtr<T>, size: GuestPtr<u32>) -> Result<(), Win32> {
    let need = name.len() as u32;
    let room = size.read();
    size.write(need);
    if room < need || out.is_null() {
        return Err(Win32::INSUFFICIENT_BUFFER);
    }
    GuestSlice::new(out, name.len()).copy_from(name);
    Ok(())
}

/// `BOOL GetUserNameW(LPWSTR lpBuffer, LPDWORD pcbBuffer)`: on success
/// `*pcbBuffer` is the count copied with the NUL; a buffer too small fails
/// with ERROR_INSUFFICIENT_BUFFER and `*pcbBuffer` the count needed, the NUL
/// included (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn GetUserNameW(out: GuestPtr<u16>, size: GuestPtr<u32>) -> u32 {
    let mut buf = [0u16; UNLEN + 1];
    done(name(&mut buf).ok_or(NONE_MAPPED).and_then(|n| give(&buf[..=n], out, size)))
}

/// `BOOL GetUserNameA(LPSTR lpBuffer, LPDWORD pcbBuffer)`: the name in the
/// ANSI code page, counted in bytes as `GetUserNameW` counts units.
#[unsafe(no_mangle)]
pub extern "system" fn GetUserNameA(out: GuestPtr<u8>, size: GuestPtr<u32>) -> u32 {
    done(ansi_name(out, size))
}

fn ansi_name(out: GuestPtr<u8>, size: GuestPtr<u32>) -> Result<(), Win32> {
    let mut wide = [0u16; UNLEN + 1];
    let n = name(&mut wide).ok_or(NONE_MAPPED)?;
    // No code page has more than four bytes for a unit; the last byte stays 0.
    let mut buf = [0u8; 4 * UNLEN + 1];
    let (no, used) = (GuestPtr::null(), GuestPtr::null());
    let room = (4 * UNLEN) as i32;
    let bytes =
        k::WideCharToMultiByte(CP_ACP, 0, ptr::start_of(&wide), n as i32, ptr::start_of_mut(&mut buf), room, no, used);
    give(&buf[..=bytes.max(0) as usize], out, size)
}
