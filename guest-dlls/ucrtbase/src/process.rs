//! Spawn, exec, `_cwait`, `_pipe` and the module helpers (M9 Task 42
//! slice 3; D674, as native probe runs r1 to r3 corrected it in D675 and
//! D676).
//!
//! Every spawn and exec form runs one wide core (`crt_text::process`):
//! - the command line is `argv` joined with single spaces, unquoted, at
//!   most 32,766 units (`crt::spawn::join`, D675 item 2);
//! - an `envp` becomes a UTF-16 block: the process's `=` variables, the
//!   list as given, then `SystemRoot` from the calling state's table when
//!   the list lacks it (`crt::spawn::env_block`, D676 items 1 and 6);
//!   `envp` NULL passes the process environment;
//! - the program is found by `crt::spawn::search` (D675 item 6): `.com`,
//!   `.exe`, `.bat`, `.cmd` for a name without an extension, and for the
//!   `p` forms the working directory, then `PATH` from the calling state's
//!   environment table of the caller's width (D676 items 2 and 3);
//! - `CreateProcessW` gets `bInheritHandles` TRUE and the descriptor table
//!   in `STARTUPINFO.lpReserved2` (`crt::fdinherit`, at least 64 entries,
//!   D675 item 8);
//! - the mode (D675 item 4): `_P_WAIT` waits and returns the full exit
//!   code, `_P_NOWAIT` and `_P_NOWAITO` return the process handle,
//!   `_P_DETACH` starts the child with `DETACHED_PROCESS` and returns 0,
//!   `_P_OVERLAY` is exec (D676 item 4): on success every stream is
//!   flushed and the process ends with code 0, without the on-exit tables.
//!
//! Failures set `_doserrno` to the Win32 error and `errno` from the CRT's
//! table (`crt::dosmap`, D675 item 7); a batch file fails with
//! `CreateProcessW`'s 216 (`EINVAL`), since no `cmd.exe` ships (D674 item
//! 2, D676 item 5). Invalid parameters (a NULL or empty name, a NULL
//! `argv`, a NULL or empty `argv[0]`, a bad mode) go through the
//! invalid-parameter handler with `EINVAL`. Narrow forms convert with the
//! CRT's code page (ACP, or UTF-8 under a UTF-8 locale) and run the wide
//! core.
//!
//! Each `_o_` twin that touches CRT state is its own export running the
//! same core with `errno::State::Os`: the OS `errno`, `_doserrno`,
//! invalid-parameter handler and environment tables (D154, D674 item 4,
//! D676 item 3). The module helpers touch no CRT state, so their twins are
//! `exports.def` aliases.

use guest_common::ptr::{self, GuestPtr};
use nt_types::abi::SecurityAttributes;
use nt_types::{Ptr, SPtr};

use crate::errno::{self, EBADF, EMFILE, State};
use crate::imports::{
    CloseHandle, CreatePipe, DuplicateHandle, FreeLibrary, GetCurrentProcess, GetLastError, GetProcAddress,
    GetStdHandle, LoadLibraryA,
};
use crate::{invalid, lowio, startup, stdio};
use crt::spawn::{self, Text};
// The cores this DLL shares with msvcrt.dll (D1329).
pub(crate) use crt_text::process::*;

// ------------------------------------------------------------- exports

/// The `v` forms: `(mode, name, argv[, envp])`; each plain name with its
/// `_o_` twin (D154).
macro_rules! spawn_v {
    ($($name:ident, $twin:ident, $core:ident, $path:literal;)*) => {$(
        #[doc = concat!("`intptr_t ", stringify!($name), "(int mode, name, argv)`")]
        #[unsafe(no_mangle)]
        pub extern "C" fn $name(mode: i32, name: Ptr, argv: Ptr) -> i64 {
            $core(State::App, mode, nt_types::wide(name), nt_types::wide(argv), 0, $path)
        }
        #[doc = concat!("`", stringify!($name), "` with the OS CRT state (D154)")]
        #[unsafe(no_mangle)]
        pub extern "C" fn $twin(mode: i32, name: Ptr, argv: Ptr) -> i64 {
            $core(State::Os, mode, nt_types::wide(name), nt_types::wide(argv), 0, $path)
        }
    )*};
}

macro_rules! spawn_ve {
    ($($name:ident, $twin:ident, $core:ident, $path:literal;)*) => {$(
        #[doc = concat!("`intptr_t ", stringify!($name), "(int mode, name, argv, envp)`")]
        #[unsafe(no_mangle)]
        pub extern "C" fn $name(mode: i32, name: Ptr, argv: Ptr, envp: Ptr) -> i64 {
            $core(State::App, mode, nt_types::wide(name), nt_types::wide(argv), nt_types::wide(envp), $path)
        }
        #[doc = concat!("`", stringify!($name), "` with the OS CRT state (D154)")]
        #[unsafe(no_mangle)]
        pub extern "C" fn $twin(mode: i32, name: Ptr, argv: Ptr, envp: Ptr) -> i64 {
            $core(State::Os, mode, nt_types::wide(name), nt_types::wide(argv), nt_types::wide(envp), $path)
        }
    )*};
}

/// The exec forms: `_P_OVERLAY` spawns.
macro_rules! exec_v {
    ($($name:ident, $twin:ident, $core:ident, $path:literal;)*) => {$(
        #[doc = concat!("`intptr_t ", stringify!($name), "(name, argv)`")]
        #[unsafe(no_mangle)]
        pub extern "C" fn $name(name: Ptr, argv: Ptr) -> i64 {
            $core(State::App, P_OVERLAY, nt_types::wide(name), nt_types::wide(argv), 0, $path)
        }
        #[doc = concat!("`", stringify!($name), "` with the OS CRT state (D154)")]
        #[unsafe(no_mangle)]
        pub extern "C" fn $twin(name: Ptr, argv: Ptr) -> i64 {
            $core(State::Os, P_OVERLAY, nt_types::wide(name), nt_types::wide(argv), 0, $path)
        }
    )*};
}

macro_rules! exec_ve {
    ($($name:ident, $twin:ident, $core:ident, $path:literal;)*) => {$(
        #[doc = concat!("`intptr_t ", stringify!($name), "(name, argv, envp)`")]
        #[unsafe(no_mangle)]
        pub extern "C" fn $name(name: Ptr, argv: Ptr, envp: Ptr) -> i64 {
            $core(State::App, P_OVERLAY, nt_types::wide(name), nt_types::wide(argv), nt_types::wide(envp), $path)
        }
        #[doc = concat!("`", stringify!($name), "` with the OS CRT state (D154)")]
        #[unsafe(no_mangle)]
        pub extern "C" fn $twin(name: Ptr, argv: Ptr, envp: Ptr) -> i64 {
            $core(State::Os, P_OVERLAY, nt_types::wide(name), nt_types::wide(argv), nt_types::wide(envp), $path)
        }
    )*};
}

spawn_v! {
    _spawnv, _o__spawnv, spawn_a, false;
    _spawnvp, _o__spawnvp, spawn_a, true;
    _wspawnv, _o__wspawnv, spawn_w, false;
    _wspawnvp, _o__wspawnvp, spawn_w, true;
}

spawn_ve! {
    _spawnve, _o__spawnve, spawn_a, false;
    _spawnvpe, _o__spawnvpe, spawn_a, true;
    _wspawnve, _o__wspawnve, spawn_w, false;
    _wspawnvpe, _o__wspawnvpe, spawn_w, true;
}

exec_v! {
    _execv, _o__execv, spawn_a, false;
    _execvp, _o__execvp, spawn_a, true;
    _wexecv, _o__wexecv, spawn_w, false;
    _wexecvp, _o__wexecvp, spawn_w, true;
}

exec_ve! {
    _execve, _o__execve, spawn_a, false;
    _execvpe, _o__execvpe, spawn_a, true;
    _wexecve, _o__wexecve, spawn_w, false;
    _wexecvpe, _o__wexecvpe, spawn_w, true;
}

// The variadic forms: `ptr.rs`'s entry thunks pass the address of the
// list (the slot of `arg0`) as `va` (D103). They have no `_o_` twins.

pub extern "C" fn spawnl_va(mode: i32, name: Ptr, va: Ptr) -> i64 {
    let name = nt_types::wide(name);
    let va = nt_types::wide(va);
    spawn_a(State::App, mode, name, va, 0, false)
}
pub extern "C" fn spawnle_va(mode: i32, name: Ptr, va: Ptr) -> i64 {
    let name = nt_types::wide(name);
    let va = nt_types::wide(va);
    spawn_a(State::App, mode, name, va, envp_after(va), false)
}
pub extern "C" fn spawnlp_va(mode: i32, name: Ptr, va: Ptr) -> i64 {
    let name = nt_types::wide(name);
    let va = nt_types::wide(va);
    spawn_a(State::App, mode, name, va, 0, true)
}
pub extern "C" fn spawnlpe_va(mode: i32, name: Ptr, va: Ptr) -> i64 {
    let name = nt_types::wide(name);
    let va = nt_types::wide(va);
    spawn_a(State::App, mode, name, va, envp_after(va), true)
}
pub extern "C" fn wspawnl_va(mode: i32, name: Ptr, va: Ptr) -> i64 {
    let name = nt_types::wide(name);
    let va = nt_types::wide(va);
    spawn_w(State::App, mode, name, va, 0, false)
}
pub extern "C" fn wspawnle_va(mode: i32, name: Ptr, va: Ptr) -> i64 {
    let name = nt_types::wide(name);
    let va = nt_types::wide(va);
    spawn_w(State::App, mode, name, va, envp_after(va), false)
}
pub extern "C" fn wspawnlp_va(mode: i32, name: Ptr, va: Ptr) -> i64 {
    let name = nt_types::wide(name);
    let va = nt_types::wide(va);
    spawn_w(State::App, mode, name, va, 0, true)
}
pub extern "C" fn wspawnlpe_va(mode: i32, name: Ptr, va: Ptr) -> i64 {
    let name = nt_types::wide(name);
    let va = nt_types::wide(va);
    spawn_w(State::App, mode, name, va, envp_after(va), true)
}
pub extern "C" fn execl_va(name: Ptr, va: Ptr) -> i64 {
    let name = nt_types::wide(name);
    let va = nt_types::wide(va);
    spawn_a(State::App, P_OVERLAY, name, va, 0, false)
}
pub extern "C" fn execle_va(name: Ptr, va: Ptr) -> i64 {
    let name = nt_types::wide(name);
    let va = nt_types::wide(va);
    spawn_a(State::App, P_OVERLAY, name, va, envp_after(va), false)
}
pub extern "C" fn execlp_va(name: Ptr, va: Ptr) -> i64 {
    let name = nt_types::wide(name);
    let va = nt_types::wide(va);
    spawn_a(State::App, P_OVERLAY, name, va, 0, true)
}
pub extern "C" fn execlpe_va(name: Ptr, va: Ptr) -> i64 {
    let name = nt_types::wide(name);
    let va = nt_types::wide(va);
    spawn_a(State::App, P_OVERLAY, name, va, envp_after(va), true)
}
pub extern "C" fn wexecl_va(name: Ptr, va: Ptr) -> i64 {
    let name = nt_types::wide(name);
    let va = nt_types::wide(va);
    spawn_w(State::App, P_OVERLAY, name, va, 0, false)
}
pub extern "C" fn wexecle_va(name: Ptr, va: Ptr) -> i64 {
    let name = nt_types::wide(name);
    let va = nt_types::wide(va);
    spawn_w(State::App, P_OVERLAY, name, va, envp_after(va), false)
}
pub extern "C" fn wexeclp_va(name: Ptr, va: Ptr) -> i64 {
    let name = nt_types::wide(name);
    let va = nt_types::wide(va);
    spawn_w(State::App, P_OVERLAY, name, va, 0, true)
}
pub extern "C" fn wexeclpe_va(name: Ptr, va: Ptr) -> i64 {
    let name = nt_types::wide(name);
    let va = nt_types::wide(va);
    spawn_w(State::App, P_OVERLAY, name, va, envp_after(va), true)
}

// ------------------------------------------------------------- _cwait

/// `intptr_t _cwait(int *termstat, intptr_t handle, int action)`
#[unsafe(no_mangle)]
pub extern "C" fn _cwait(termstat: Ptr, h: Ptr, _action: i32) -> i64 {
    let termstat = nt_types::wide(termstat);
    let h = nt_types::wide(h);
    cwait(State::App, termstat, h)
}

/// `_cwait` with the OS CRT state (D154)
#[unsafe(no_mangle)]
pub extern "C" fn _o__cwait(termstat: Ptr, h: Ptr, _action: i32) -> i64 {
    let termstat = nt_types::wide(termstat);
    let h = nt_types::wide(h);
    cwait(State::Os, termstat, h)
}

// ------------------------------------------------------------- _pipe

/// `_pipe` (D675 item 8): `pfds` is set to -1, -1 first; the mode is
/// checked (`crt::spawn::pipe_mode`); `CreatePipe` makes the handles,
/// inheritable unless `_O_NOINHERIT`; the read end and the write end take
/// the two lowest free descriptors, `FPIPE`, `FTEXT` in text mode (0 takes
/// `state`'s `_fmode`, D888) and `FNOINHERIT`. A full table is `EMFILE`,
/// and both handles are closed again.
fn pipe(state: State, pfds: u64, size: u32, textmode: i32) -> i32 {
    if pfds == 0 {
        return invalid::fail_in(state, -1);
    }
    let fds = GuestPtr::<i32>::new(pfds);
    fds.write(-1);
    fds.add(1).write(-1);
    let Some(mode) = spawn::pipe_mode(textmode) else { return invalid::fail_in(state, -1) };
    let text = mode.text.unwrap_or(startup::fmode_in(state) & lowio::O_BINARY == 0);
    let mut sa = SecurityAttributes {
        length: size_of::<SecurityAttributes>() as u32,
        inherit_handle: u32::from(mode.inherit),
        ..SecurityAttributes::default()
    };
    let (mut r, mut w) = (0u64, 0u64);
    if CreatePipe(ptr::addr_of(&mut r), ptr::addr_of(&mut w), ptr::addr_of(&mut sa), size) == 0 {
        lowio::set_os_error_in(state, GetLastError());
        return -1;
    }
    let mut f = lowio::FPIPE;
    if text {
        f |= lowio::FTEXT;
    }
    if !mode.inherit {
        f |= lowio::FNOINHERIT;
    }
    let fd0 = lowio::allocate_in(state, r, f);
    if fd0 < 0 {
        CloseHandle(r);
        CloseHandle(w);
        return -1;
    }
    let fd1 = lowio::allocate_in(state, w, f);
    if fd1 < 0 {
        lowio::_close(fd0);
        CloseHandle(w);
        errno::set_in(state, EMFILE);
        return -1;
    }
    fds.write(fd0);
    fds.add(1).write(fd1);
    0
}

/// `int _pipe(int *pfds, unsigned size, int textmode)`
#[unsafe(no_mangle)]
pub extern "C" fn _pipe(pfds: Ptr, size: u32, textmode: i32) -> i32 {
    let pfds = nt_types::wide(pfds);
    pipe(State::App, pfds, size, textmode)
}

/// `_pipe` with the OS CRT state (D154)
#[unsafe(no_mangle)]
pub extern "C" fn _o__pipe(pfds: Ptr, size: u32, textmode: i32) -> i32 {
    let pfds = nt_types::wide(pfds);
    pipe(State::Os, pfds, size, textmode)
}

// ------------------------------------------------------------- the interpreter

/// `DUPLICATE_CLOSE_SOURCE | DUPLICATE_SAME_ACCESS`.
const DUPLICATE_MOVE: u32 = 3;
const DUPLICATE_SAME_ACCESS: u32 = 2;
const STD_INPUT_HANDLE: u32 = 0xFFFF_FFF6;

/// `int system(const char *command)`
#[unsafe(no_mangle)]
pub extern "C" fn system(command: Ptr) -> i32 {
    let command = nt_types::wide(command);
    run_system(State::App, command, false)
}

/// `int _wsystem(const wchar_t *command)`
#[unsafe(no_mangle)]
pub extern "C" fn _wsystem(command: Ptr) -> i32 {
    let command = nt_types::wide(command);
    run_system(State::App, command, true)
}

/// `system` with the OS CRT state: its errno and its environment tables,
/// whose narrow one is the startup snapshot (D154, D676 item 3)
#[unsafe(no_mangle)]
pub extern "C" fn _o_system(command: Ptr) -> i32 {
    let command = nt_types::wide(command);
    run_system(State::Os, command, false)
}

/// `_wsystem` with the OS CRT state (D154, D676 item 3)
#[unsafe(no_mangle)]
pub extern "C" fn _o__wsystem(command: Ptr) -> i32 {
    let command = nt_types::wide(command);
    run_system(State::Os, command, true)
}

/// A narrow string in guest memory, as [`Text`].
struct A {
    addr: u64,
    len: usize,
}

impl Text for A {
    fn len(&self) -> usize {
        self.len
    }
    fn unit(&self, i: usize) -> u16 {
        u16::from(GuestPtr::<u8>::new(self.addr).add(i).read())
    }
}

/// An inheritable duplicate of descriptor `fd`'s handle (the standard
/// handle `which` when `fd` is not open), or the handle itself when it
/// cannot be duplicated. `(handle, duplicated)`.
fn inheritable_std(fd: i32, which: u32) -> (u64, bool) {
    let h = if lowio::flags(fd) & lowio::FOPEN != 0 { lowio::handle(fd) } else { GetStdHandle(which) };
    if h == 0 || h == u64::MAX {
        return (h, false);
    }
    let me = GetCurrentProcess();
    let mut dup = 0u64;
    if DuplicateHandle(me, h, me, ptr::addr_of(&mut dup), 0, 1, DUPLICATE_SAME_ACCESS) == 0 {
        return (h, false);
    }
    (dup, true)
}

/// The invalid parameter `_popen` reports when no interpreter starts (r3
/// `nocomspec-*-popen`: NULL, `EBADF`, `_doserrno` 0, the handler run).
fn no_interpreter(state: State) -> u64 {
    invalid::parameter_for(state);
    errno::set_in(state, EBADF);
    state.doserrno().write(0);
    0
}

/// `_popen` and `_wpopen` (D674 item 9, D675 item 8): a pipe whose parent
/// end is not inheritable, the interpreter started on the other end as
/// its standard output (`r`) or input (`w`) with the other standard
/// handles inherited, and a stream over the parent end in the mode's text
/// or binary mode (`state`'s `_fmode` when it names neither, D888) that remembers the
/// child for `_pclose`.
fn popen(state: State, command: u64, mode: u64, wide: bool) -> u64 {
    if command == 0 || mode == 0 {
        return invalid::fail_in(state, 0);
    }
    let parsed = if wide {
        spawn::popen_mode(&W::at(mode))
    } else {
        spawn::popen_mode(&A { addr: mode, len: ptr::strlen(mode) })
    };
    let Some(m) = parsed else { return invalid::fail_in(state, 0) };
    if m.stray {
        // r3 popen-rplus: the handler runs, and the stream is still made.
        invalid::fail_in(state, ());
    }
    let text = m.text.unwrap_or(startup::fmode_in(state) & lowio::O_BINARY == 0);
    // The narrow command's UTF-16 copy, freed on return.
    let copy = if wide {
        None
    } else {
        let Some(w) = widen(state, command) else { return 0 };
        Some(w)
    };
    let w = copy.as_ref().map_or(command, |w| w.addr());
    let r = popen_wide(state, w, m.write, text, !wide);
    drop(copy);
    r
}

fn popen_wide(state: State, command: u64, write: bool, text: bool, narrow: bool) -> u64 {
    let (mut read_end, mut write_end) = (0u64, 0u64);
    if CreatePipe(ptr::addr_of(&mut read_end), ptr::addr_of(&mut write_end), 0, 0) == 0 {
        lowio::set_os_error_in(state, GetLastError());
        return 0;
    }
    let (parent, child_end) = if write { (write_end, read_end) } else { (read_end, write_end) };
    // The child's end becomes inheritable; the parent's stays private, so
    // no child holds it and the reader sees the end of the pipe.
    let me = GetCurrentProcess();
    let mut child = 0u64;
    if DuplicateHandle(me, child_end, me, ptr::addr_of(&mut child), 0, 1, DUPLICATE_MOVE) == 0 {
        lowio::set_os_error_in(state, GetLastError());
        CloseHandle(child_end);
        CloseHandle(parent);
        return 0;
    }
    let mut f = lowio::FPIPE | lowio::FNOINHERIT;
    if text {
        f |= lowio::FTEXT;
    }
    let fd = lowio::allocate_in(state, parent, f);
    if fd < 0 {
        CloseHandle(child);
        CloseHandle(parent);
        return 0;
    }
    let file = stdio::open_child_stream(fd, write);
    if file == 0 {
        lowio::_close(fd);
        CloseHandle(child);
        errno::set_in(state, EMFILE);
        return 0;
    }
    // The child's standard input (`w`) or output (`r`) is the pipe.
    let piped = if write { 0 } else { 1 };
    let mut std = [0u64; 3];
    let mut owned = [false; 3];
    for i in 0..3 {
        if i == piped {
            std[i] = child;
        } else {
            (std[i], owned[i]) = inheritable_std(i as i32, STD_INPUT_HANDLE - i as u32);
        }
    }
    let process = interpret(state, narrow, command, P_NOWAIT, Some(&std), false);
    CloseHandle(child);
    for i in 0..3 {
        if owned[i] {
            CloseHandle(std[i]);
        }
    }
    match process {
        Some(h) => {
            stdio::set_child(file, h as u64);
            file
        }
        None => {
            stdio::fclose(nt_types::narrow(file));
            no_interpreter(state)
        }
    }
}

/// `FILE *_popen(const char *command, const char *mode)`
#[unsafe(no_mangle)]
pub extern "C" fn _popen(command: Ptr, mode: Ptr) -> u64 {
    let command = nt_types::wide(command);
    let mode = nt_types::wide(mode);
    popen(State::App, command, mode, false)
}

/// `FILE *_wpopen(const wchar_t *command, const wchar_t *mode)`
#[unsafe(no_mangle)]
pub extern "C" fn _wpopen(command: Ptr, mode: Ptr) -> u64 {
    let command = nt_types::wide(command);
    let mode = nt_types::wide(mode);
    popen(State::App, command, mode, true)
}

/// `_popen` with the OS CRT state (D154, D676 item 3)
#[unsafe(no_mangle)]
pub extern "C" fn _o__popen(command: Ptr, mode: Ptr) -> u64 {
    let command = nt_types::wide(command);
    let mode = nt_types::wide(mode);
    popen(State::Os, command, mode, false)
}

/// `_wpopen` with the OS CRT state (D154, D676 item 3)
#[unsafe(no_mangle)]
pub extern "C" fn _o__wpopen(command: Ptr, mode: Ptr) -> u64 {
    let command = nt_types::wide(command);
    let mode = nt_types::wide(mode);
    popen(State::Os, command, mode, true)
}

/// `_pclose` (D675 item 8): close the stream, wait for its child and give
/// its full exit status. NULL is an invalid parameter (`EINVAL`); a
/// stream `_popen` did not make is -1 with `EBADF` and stays open (r3
/// `interp-pclose-fopen`). A failed wait is `_cwait`'s -1.
fn pclose(state: State, file: u64) -> i32 {
    if file == 0 {
        return invalid::fail_in(state, -1);
    }
    let Some(h) = stdio::close_child_stream(file) else {
        errno::set_in(state, EBADF);
        return -1;
    };
    let mut code = 0u32;
    if cwait(state, ptr::addr_of(&mut code), h) == -1 {
        return -1;
    }
    code as i32
}

/// `int _pclose(FILE *stream)`
#[unsafe(no_mangle)]
pub extern "C" fn _pclose(file: Ptr) -> i32 {
    let file = nt_types::wide(file);
    pclose(State::App, file)
}

/// `_pclose` with the OS CRT state (D154)
#[unsafe(no_mangle)]
pub extern "C" fn _o__pclose(file: Ptr) -> i32 {
    let file = nt_types::wide(file);
    pclose(State::Os, file)
}

// ------------------------------------------------------------- modules

/// `intptr_t _loaddll(char *name)`: `LoadLibraryA`; `errno` untouched
/// (D675 item 8).
#[unsafe(no_mangle)]
pub extern "C" fn _loaddll(name: Ptr) -> u64 {
    let name = nt_types::wide(name);
    LoadLibraryA(name)
}

/// `int _unloaddll(intptr_t handle)`: 0, or `GetLastError` when
/// `FreeLibrary` fails (r2: 126 for a bad handle).
#[unsafe(no_mangle)]
pub extern "C" fn _unloaddll(h: Ptr) -> i32 {
    let h = nt_types::wide(h);
    if FreeLibrary(h) != 0 { 0 } else { GetLastError() as i32 }
}

/// `int (*_getdllprocaddr(intptr_t handle, char *name, intptr_t
/// ordinal))(void)`: a name with ordinal -1, or an ordinal (0 to 65,535)
/// with a NULL name; any other combination is NULL (D675 item 8).
#[unsafe(no_mangle)]
pub extern "C" fn _getdllprocaddr(h: Ptr, name: Ptr, ordinal: SPtr) -> u64 {
    let h = nt_types::wide(h);
    let name = nt_types::wide(name);
    let ordinal = nt_types::wide_s(ordinal) as i64;
    match (name, ordinal) {
        (0, 0..=0xFFFF) => GetProcAddress(h, ordinal as u64),
        (0, _) => 0,
        (_, -1) => GetProcAddress(h, name),
        _ => 0,
    }
}
