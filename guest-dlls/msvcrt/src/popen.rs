//! `_popen`, `_wpopen` and `_pclose` (D1328): a command run by the interpreter
//! `ComSpec` names, with one end of a pipe as its standard input or output and
//! the other end as a stream here.
//!
//! The rules are ucrtbase's, observed on Windows (D674, D675, D679); that
//! msvcrt.dll has the same ones is inferred. The child gets the pipe and the
//! standard handles, not the parent's other descriptors.

use crt::spawn::{self, SWITCH};
use guest_common::ptr::{self, GuestPtr};
use nt_types::abi::{ProcessInformation, StartupInfoW};
use nt_types::{Ptr, narrow, wide};

use crate::errno::{self, EBADF, EINVAL};
use crate::files;
use crate::heap;
use crate::imports::{
    CloseHandle, CreatePipe, CreateProcessW, DuplicateHandle, GetCurrentProcess, GetExitCodeProcess, GetLastError,
    GetStdHandle, WaitForSingleObject,
};
use crate::lowio::{self, FNOINHERIT, FPIPE, FTEXT, INVALID_HANDLE, O_BINARY};
use crate::stdio::{self, IOREAD, IOWRT, Text};

const STARTF_USESTDHANDLES: u32 = 0x100;
const DUPLICATE_CLOSE_SOURCE: u32 = 1;
const DUPLICATE_SAME_ACCESS: u32 = 2;
/// `STD_INPUT_HANDLE`; the output and error handles are one less each.
const STD_INPUT_HANDLE: u32 = -10i32 as u32;
const INFINITE: u32 = u32::MAX;

/// An inheritable duplicate of `h`; `options` may close `h`.
fn inheritable(h: u64, options: u32) -> Option<u64> {
    let me = GetCurrentProcess();
    let mut new = 0u64;
    let ok = DuplicateHandle(me, h, me, ptr::addr_of(&mut new), 0, 1, DUPLICATE_SAME_ACCESS | options);
    (ok != 0).then_some(new)
}

/// Start `<ComSpec> /c <command>`, or `cmd.exe` from `PATH` without a `ComSpec`,
/// with the handles `std`: the process, or `None`.
fn start(command: u64, std: [u64; 3]) -> Option<u64> {
    let comspec = files::variable(crate::wide!(b"ComSpec").as_ptr() as u64);
    let name = if comspec == 0 { spawn::INTERPRETER.as_ptr() as u64 } else { comspec };
    let parts = [name, SWITCH.as_ptr() as u64, command];
    let len: u64 = parts.iter().map(|&p| ptr::wcslen(p) as u64 + 1).sum();
    let line = heap::alloc(2 * len, false);
    let mut process = None;
    if line != 0 {
        let mut at = GuestPtr::<u16>::new(line);
        for (i, p) in parts.into_iter().enumerate() {
            let n = ptr::wcslen(p);
            ptr::copy(at.addr(), p, 2 * n as u64);
            at.add(n).write(if i < 2 { u16::from(b' ') } else { 0 });
            at = at.add(n + 1);
        }
        let mut si = StartupInfoW {
            cb: size_of::<StartupInfoW>() as u32,
            flags: STARTF_USESTDHANDLES,
            std_input: narrow(std[0]),
            std_output: narrow(std[1]),
            std_error: narrow(std[2]),
            ..StartupInfoW::default()
        };
        let mut pi = ProcessInformation::default();
        let (si, pi_at) = (ptr::addr_of(&mut si), ptr::addr_of(&mut pi));
        if CreateProcessW(comspec, line, 0, 0, 1, 0, 0, 0, si, pi_at) != 0 {
            CloseHandle(nt_types::wide_s(pi.thread));
            process = Some(nt_types::wide_s(pi.process));
        }
        heap::release(line);
    }
    heap::release(comspec);
    process
}

/// `_popen` on a wide command.
fn open(command: u64, write: bool, text: bool) -> u64 {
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
    let process = start(command, std);
    for h in std {
        if h != 0 && h != INVALID_HANDLE {
            CloseHandle(h);
        }
    }
    match process {
        Some(p) => {
            stdio::set_child(file, p);
            file
        }
        None => {
            // No interpreter: `EBADF`, `_doserrno` 0.
            stdio::fclose(narrow(file));
            errno::set(EBADF);
            errno::set_doserrno(0);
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
        return open(command.addr, m.write, text);
    }
    let Some(w) = files::widen(command.addr) else { return 0 };
    let r = open(w, m.write, text);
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
    let mut code = 0u32;
    let ok = WaitForSingleObject(process, INFINITE) == 0 && GetExitCodeProcess(process, ptr::addr_of(&mut code)) != 0;
    let e = GetLastError();
    CloseHandle(process);
    if !ok {
        errno::set_os_error(e);
        return -1;
    }
    code as i32
}
