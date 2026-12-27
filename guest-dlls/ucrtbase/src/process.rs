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

use crt_text::environ::{EnvUnit, Table};
use guest_common::handle::{HModule, Handle};
use guest_common::ptr::{self, FnPtr, GuestPtr};
use nt_types::Ptr;
use nt_types::abi::SecurityAttributes;

use crate::errno::{self, EBADF, EMFILE, State};
use crate::imports::{FreeLibrary, GetLastError, GetProcAddress, LoadLibraryA};
use crate::old::{CloseHandle, CreatePipe, DuplicateHandle, GetCurrentProcess, GetStdHandle};
use crate::{invalid, lowio, startup, stdio};
use crt::spawn::{self, Text};
// The cores this DLL shares with msvcrt.dll (D1329).
pub(crate) use crt_text::process::*;
use crt_text::unit::Unit;

// ------------------------------------------------------------- exports

/// The `v` forms: `(mode, name, argv[, envp])`; each plain name with its
/// `_o_` twin (D154).
macro_rules! spawn_v {
    ($($name:ident, $twin:ident, $unit:ty, $path:literal;)*) => {$(
        #[doc = concat!("`intptr_t ", stringify!($name), "(int mode, name, argv)`")]
        #[unsafe(no_mangle)]
        pub extern "C" fn $name(mode: i32, name: GuestPtr<$unit>, argv: Table<$unit>) -> isize {
            spawn_in(State::App, mode, name, argv, GuestPtr::null(), $path)
        }
        #[doc = concat!("`", stringify!($name), "` with the OS CRT state (D154)")]
        #[unsafe(no_mangle)]
        pub extern "C" fn $twin(mode: i32, name: GuestPtr<$unit>, argv: Table<$unit>) -> isize {
            spawn_in(State::Os, mode, name, argv, GuestPtr::null(), $path)
        }
    )*};
}

macro_rules! spawn_ve {
    ($($name:ident, $twin:ident, $unit:ty, $path:literal;)*) => {$(
        #[doc = concat!("`intptr_t ", stringify!($name), "(int mode, name, argv, envp)`")]
        #[unsafe(no_mangle)]
        pub extern "C" fn $name(mode: i32, name: GuestPtr<$unit>, argv: Table<$unit>, envp: Table<$unit>) -> isize {
            spawn_in(State::App, mode, name, argv, envp, $path)
        }
        #[doc = concat!("`", stringify!($name), "` with the OS CRT state (D154)")]
        #[unsafe(no_mangle)]
        pub extern "C" fn $twin(mode: i32, name: GuestPtr<$unit>, argv: Table<$unit>, envp: Table<$unit>) -> isize {
            spawn_in(State::Os, mode, name, argv, envp, $path)
        }
    )*};
}

/// The exec forms: `_P_OVERLAY` spawns.
macro_rules! exec_v {
    ($($name:ident, $twin:ident, $unit:ty, $path:literal;)*) => {$(
        #[doc = concat!("`intptr_t ", stringify!($name), "(name, argv)`")]
        #[unsafe(no_mangle)]
        pub extern "C" fn $name(name: GuestPtr<$unit>, argv: Table<$unit>) -> isize {
            spawn_in(State::App, P_OVERLAY, name, argv, GuestPtr::null(), $path)
        }
        #[doc = concat!("`", stringify!($name), "` with the OS CRT state (D154)")]
        #[unsafe(no_mangle)]
        pub extern "C" fn $twin(name: GuestPtr<$unit>, argv: Table<$unit>) -> isize {
            spawn_in(State::Os, P_OVERLAY, name, argv, GuestPtr::null(), $path)
        }
    )*};
}

macro_rules! exec_ve {
    ($($name:ident, $twin:ident, $unit:ty, $path:literal;)*) => {$(
        #[doc = concat!("`intptr_t ", stringify!($name), "(name, argv, envp)`")]
        #[unsafe(no_mangle)]
        pub extern "C" fn $name(name: GuestPtr<$unit>, argv: Table<$unit>, envp: Table<$unit>) -> isize {
            spawn_in(State::App, P_OVERLAY, name, argv, envp, $path)
        }
        #[doc = concat!("`", stringify!($name), "` with the OS CRT state (D154)")]
        #[unsafe(no_mangle)]
        pub extern "C" fn $twin(name: GuestPtr<$unit>, argv: Table<$unit>, envp: Table<$unit>) -> isize {
            spawn_in(State::Os, P_OVERLAY, name, argv, envp, $path)
        }
    )*};
}

spawn_v! {
    _spawnv, _o__spawnv, u8, false;
    _spawnvp, _o__spawnvp, u8, true;
    _wspawnv, _o__wspawnv, u16, false;
    _wspawnvp, _o__wspawnvp, u16, true;
}

spawn_ve! {
    _spawnve, _o__spawnve, u8, false;
    _spawnvpe, _o__spawnvpe, u8, true;
    _wspawnve, _o__wspawnve, u16, false;
    _wspawnvpe, _o__wspawnvpe, u16, true;
}

exec_v! {
    _execv, _o__execv, u8, false;
    _execvp, _o__execvp, u8, true;
    _wexecv, _o__wexecv, u16, false;
    _wexecvp, _o__wexecvp, u16, true;
}

exec_ve! {
    _execve, _o__execve, u8, false;
    _execvpe, _o__execvpe, u8, true;
    _wexecve, _o__wexecve, u16, false;
    _wexecvpe, _o__wexecvpe, u16, true;
}

// The variadic forms: `ptr.rs`'s entry thunks pass the address of the
// list (the slot of `arg0`) as `va` (D103). They have no `_o_` twins.

/// No `envp`: the child gets the process's environment.
fn no_envp<U>(_args: Table<U>) -> Table<U> {
    GuestPtr::null()
}

macro_rules! spawn_l {
    ($($name:ident: $unit:ty, $envp:ident, $path:literal;)*) => {$(
        pub extern "C" fn $name(mode: i32, name: GuestPtr<$unit>, args: Table<$unit>) -> isize {
            spawn_in(State::App, mode, name, args, $envp(args), $path)
        }
    )*};
}

macro_rules! exec_l {
    ($($name:ident: $unit:ty, $envp:ident, $path:literal;)*) => {$(
        pub extern "C" fn $name(name: GuestPtr<$unit>, args: Table<$unit>) -> isize {
            spawn_in(State::App, P_OVERLAY, name, args, $envp(args), $path)
        }
    )*};
}

spawn_l! {
    spawnl_va: u8, no_envp, false;
    spawnle_va: u8, envp_after, false;
    spawnlp_va: u8, no_envp, true;
    spawnlpe_va: u8, envp_after, true;
    wspawnl_va: u16, no_envp, false;
    wspawnle_va: u16, envp_after, false;
    wspawnlp_va: u16, no_envp, true;
    wspawnlpe_va: u16, envp_after, true;
}

exec_l! {
    execl_va: u8, no_envp, false;
    execle_va: u8, envp_after, false;
    execlp_va: u8, no_envp, true;
    execlpe_va: u8, envp_after, true;
    wexecl_va: u16, no_envp, false;
    wexecle_va: u16, envp_after, false;
    wexeclp_va: u16, no_envp, true;
    wexeclpe_va: u16, envp_after, true;
}

// ------------------------------------------------------------- _cwait

fn cwait_in(st: State, termstat: GuestPtr<i32>, h: Handle, _action: i32) -> isize {
    cwait(st, termstat, h)
}

twin! {
    /// `intptr_t _cwait(int *termstat, intptr_t handle, int action)`
    _cwait, _o__cwait => cwait_in(termstat: GuestPtr<i32>, h: Handle, action: i32) -> isize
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

twin! {
    /// `int system(const char *command)`: the twin has the OS state's errno and
    /// environment tables, whose narrow one is the startup snapshot (D154, D676
    /// item 3).
    system, _o_system => run_system(command: GuestPtr<u8>) -> i32
}

twin! {
    /// `int _wsystem(const wchar_t *command)`: the twin as [`_o_system`].
    _wsystem, _o__wsystem => run_system(command: GuestPtr<u16>) -> i32
}

/// A mode string in guest memory, its length measured once, as [`Text`].
struct Mode<U> {
    text: GuestPtr<U>,
    len: usize,
}

impl<U: Unit> Text for Mode<U> {
    fn len(&self) -> usize {
        self.len
    }
    fn unit(&self, i: usize) -> u16 {
        self.text.add(i).read().code()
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
fn popen<U: EnvUnit>(state: State, command: GuestPtr<U>, mode: GuestPtr<U>) -> u64 {
    if command.is_null() || mode.is_null() {
        return invalid::fail_in(state, 0);
    }
    let parsed = spawn::popen_mode(&Mode { text: mode, len: U::length(mode) });
    let Some(m) = parsed else { return invalid::fail_in(state, 0) };
    if m.stray {
        // r3 popen-rplus: the handler runs, and the stream is still made.
        invalid::fail_in(state, ());
    }
    let text = m.text.unwrap_or(startup::fmode_in(state) & lowio::O_BINARY == 0);
    let Some(command) = widen(state, command) else { return 0 };
    popen_on::<U>(state, command.ptr(), m.write, text)
}

/// `U` gives the environment the command interpreter is looked up in.
fn popen_on<U: EnvUnit>(state: State, command: GuestPtr<u16>, write: bool, text: bool) -> u64 {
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
    let process = interpret::<U>(state, command, P_NOWAIT, Some(&std.map(Handle::from_wide)), false);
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

twin! {
    /// `FILE *_popen(const char *command, const char *mode)`: the twin with the
    /// OS CRT state (D154, D676 item 3).
    _popen, _o__popen => popen(command: GuestPtr<u8>, mode: GuestPtr<u8>) -> u64
}

twin! {
    /// `FILE *_wpopen(const wchar_t *command, const wchar_t *mode)`: the twin
    /// with the OS CRT state (D154, D676 item 3).
    _wpopen, _o__wpopen => popen(command: GuestPtr<u16>, mode: GuestPtr<u16>) -> u64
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
    let mut code = 0i32;
    if cwait(state, GuestPtr::of(&mut code), Handle::from_wide(h)) == -1 {
        return -1;
    }
    code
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

/// `int (__cdecl *)()`, what `_getdllprocaddr` gives.
pub type LibraryFunction = extern "C" fn() -> i32;

/// `intptr_t _loaddll(char *name)`: `LoadLibraryA`; `errno` untouched
/// (D675 item 8).
#[unsafe(no_mangle)]
pub extern "C" fn _loaddll(name: GuestPtr<u8>) -> HModule {
    LoadLibraryA(name)
}

/// `int _unloaddll(intptr_t handle)`: 0, or `GetLastError` when
/// `FreeLibrary` fails (r2: 126 for a bad handle).
#[unsafe(no_mangle)]
pub extern "C" fn _unloaddll(module: HModule) -> i32 {
    if FreeLibrary(module) != 0 { 0 } else { GetLastError() as i32 }
}

/// `int (*_getdllprocaddr(intptr_t handle, char *name, intptr_t
/// ordinal))(void)`: a name with ordinal -1, or an ordinal (0 to 65,535)
/// with a NULL name; any other combination is NULL (D675 item 8).
#[unsafe(no_mangle)]
pub extern "C" fn _getdllprocaddr(module: HModule, name: GuestPtr<u8>, ordinal: isize) -> FnPtr<LibraryFunction> {
    match (name.is_null(), ordinal) {
        // An ordinal goes where a name's address would.
        (true, 0..=0xFFFF) => GetProcAddress(module, GuestPtr::new(ordinal as u64)), // raw-address: an ordinal
        (false, -1) => GetProcAddress(module, name),
        _ => FnPtr::null(),
    }
}
