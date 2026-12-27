//! `_popen`, `_wpopen` and `_pclose` (D1328): a command run by the interpreter
//! `ComSpec` names, with one end of a pipe as its standard input or output and
//! the other end as a stream here.
//!
//! The rules are ucrtbase's, observed on Windows (D674, D675, D679), and native
//! run 52106714478 found them in msvcrt.dll too, but for the error without an
//! interpreter (D1418). The child gets the pipe and the
//! standard handles, not the parent's other descriptors.

use crt::spawn;
use crt_text::process::{P_NOWAIT, cwait, interpret};
use guest_common::handle::Handle;
use guest_common::ptr::{self, GuestPtr};
use nt_types::{Ptr, wide};

use crate::errno::{self, EBADF, EINVAL};
use crate::files;
use crate::heap;
use crate::imports::{CloseHandle, CreatePipe, DuplicateHandle, GetCurrentProcess, GetLastError, GetStdHandle};
use crate::lowio::{self, FNOINHERIT, FPIPE, FTEXT, INVALID_HANDLE, O_BINARY};
use crate::stdio::{self, IOREAD, IOWRT, Text};
use crate::text::Vc;

const DUPLICATE_CLOSE_SOURCE: u32 = 1;
const ERROR_INVALID_NAME: u32 = 123;
const DUPLICATE_SAME_ACCESS: u32 = 2;
/// `STD_INPUT_HANDLE`; the output and error handles are one less each.
const STD_INPUT_HANDLE: u32 = -10i32 as u32;

/// An inheritable duplicate of `h`; `options` may close `h`.
fn inheritable(h: u64, options: u32) -> Option<u64> {
    let me = GetCurrentProcess();
    let mut new = 0u64;
    let ok = DuplicateHandle(me, h, me, ptr::addr_of(&mut new), 0, 1, DUPLICATE_SAME_ACCESS | options);
    (ok != 0).then_some(new)
}

/// `_popen` on a wide command; `narrow` is the width of the caller's.
fn open(command: u64, write: bool, text: bool, narrow: bool) -> u64 {
    let before = errno::get();
    let (mut read_end, mut write_end) = (0u64, 0u64);
    if CreatePipe(ptr::addr_of(&mut read_end), ptr::addr_of(&mut write_end), 0, 0) == 0 {
        errno::set_os_error(GetLastError());
        return 0;
    }
    let (ours, theirs) = if write { (write_end, read_end) } else { (read_end, write_end) };
    // The child's end becomes inheritable; ours does not, so that no child
    // holds it and the reader sees the end of the pipe.
    let Some(theirs) = inheritable(theirs, DUPLICATE_CLOSE_SOURCE) else {
        errno::set_os_error(GetLastError());
        CloseHandle(ours);
        return 0;
    };
    let fd = lowio::allocate(ours, FPIPE | FNOINHERIT | if text { FTEXT } else { 0 });
    if fd < 0 {
        CloseHandle(ours);
        CloseHandle(theirs);
        return 0;
    }
    let file = stdio::new_stream(fd, if write { IOWRT } else { IOREAD });
    if file == 0 {
        lowio::_close(fd);
        CloseHandle(theirs);
        return 0;
    }
    let piped = if write { 0 } else { 1 };
    // The other two are the caller's, as duplicates the child may inherit.
    let std: [u64; 3] = core::array::from_fn(|i| {
        if i == piped {
            return theirs;
        }
        let h = lowio::info(i as i32).map_or_else(|| GetStdHandle(STD_INPUT_HANDLE - i as u32), |(h, _)| h);
        if h == 0 || h == INVALID_HANDLE { h } else { inheritable(h, 0).unwrap_or(0) }
    });
    let (command, child_std) = (GuestPtr::new(command), std.map(Handle::from_wide));
    let process = if narrow {
        interpret::<u8>(Vc, command, P_NOWAIT, Some(&child_std), false)
    } else {
        interpret::<u16>(Vc, command, P_NOWAIT, Some(&child_std), false)
    };
    for h in std {
        if h != 0 && h != INVALID_HANDLE {
            CloseHandle(h);
        }
    }
    match process {
        Some(p) => {
            stdio::set_child(file, p as u64);
            file
        }
        None => {
            // No interpreter: `errno` stays, `_doserrno` is 123 (run 52106714478).
            stdio::fclose(nt_types::narrow(file));
            errno::set(before);
            errno::set_doserrno(ERROR_INVALID_NAME);
            0
        }
    }
}

fn popen(command: Text, mode: Text) -> u64 {
    let parsed = if command.addr == 0 || mode.addr == 0 { None } else { spawn::popen_mode(&mode) };
    let Some(m) = parsed else {
        errno::set(EINVAL);
        return 0;
    };
    let text = m.text.unwrap_or(lowio::_fmode.load(core::sync::atomic::Ordering::Relaxed) & O_BINARY == 0);
    if command.wide {
        return open(command.addr, m.write, text, false);
    }
    let Some(w) = files::widen(command.addr) else { return 0 };
    let r = open(w, m.write, text, true);
    heap::release(w);
    r
}

/// `FILE *_popen(const char *command, const char *mode)`: `r` or `w`, then `t`
/// or `b`.
#[unsafe(no_mangle)]
pub extern "C" fn _popen(command: Ptr, mode: Ptr) -> u64 {
    popen(Text::narrow(wide(command)), Text::narrow(wide(mode)))
}

/// `FILE *_wpopen(const wchar_t *command, const wchar_t *mode)`
#[unsafe(no_mangle)]
pub extern "C" fn _wpopen(command: Ptr, mode: Ptr) -> u64 {
    popen(Text::wide(wide(command)), Text::wide(wide(mode)))
}

/// `int _pclose(FILE *stream)`: close the stream, wait for the interpreter and
/// return its exit code; -1 for a stream that is not `_popen`'s, which stays
/// open.
#[unsafe(no_mangle)]
pub extern "C" fn _pclose(file: Ptr) -> i32 {
    if file == 0 {
        errno::set(EINVAL);
        return -1;
    }
    let process = stdio::take_child(wide(file));
    if process == 0 {
        errno::set(EBADF);
        return -1;
    }
    stdio::fclose(file);
    let mut code = 0i32;
    if cwait(Vc, GuestPtr::of(&mut code), Handle::from_wide(process)) == -1 {
        return -1;
    }
    code
}
