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

use crt_text::environ::Table;
use crt_text::pipes::{pclose_in, pipe_in, popen_in};
// The cores this DLL shares with msvcrt.dll (D1329).
pub(crate) use crt_text::process::*;
use crt_text::stdio::FilePtr;
use guest_common::handle::{HModule, Handle};
use guest_common::ptr::{FnPtr, GuestPtr};

use crate::errno::State;
use crate::imports::{FreeLibrary, GetLastError, GetProcAddress, LoadLibraryA};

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

// ------------------------------------------------------ the interpreter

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

// ------------------------------------------------- _pipe, _popen, _pclose

twin! {
    /// `int _pipe(int *pfds, unsigned size, int textmode)`
    _pipe, _o__pipe => pipe_in(fds: GuestPtr<i32>, size: u32, mode: i32) -> i32
}

twin! {
    /// `FILE *_popen(const char *command, const char *mode)`
    _popen, _o__popen => popen_in(command: GuestPtr<u8>, mode: GuestPtr<u8>) -> FilePtr
}

twin! {
    /// `FILE *_wpopen(const wchar_t *command, const wchar_t *mode)`
    _wpopen, _o__wpopen => popen_in(command: GuestPtr<u16>, mode: GuestPtr<u16>) -> FilePtr
}

twin! {
    /// `int _pclose(FILE *stream)`
    _pclose, _o__pclose => pclose_in(file: FilePtr) -> i32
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
