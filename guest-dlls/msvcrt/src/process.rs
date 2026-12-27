//! Child processes (D1329): the spawn, exec and `system` families and
//! `_cwait`, over `crt_text::process`, which ucrtbase uses too (D674, D675,
//! D676), with msvcrt's own environment and `errno`.
//!
//! A child gets the open descriptors that are not `_O_NOINHERIT`
//! (`crt::fdinherit`), for whichever C runtime it has: on Windows (run r1,
//! `spawn`) a child finds msvcrt's in msvcrt and in ucrtbase, and the other way
//! round.

use crt_text::environ::Table;
use crt_text::process::{P_OVERLAY, cwait, envp_after, run_system, spawn_in};
use guest_common::handle::Handle;
use guest_common::ptr::GuestPtr;

use crate::text::Vc;

/// Exports `name(mode, name, argv[, envp])` and `name(name, argv[, envp])`
/// over [`spawn_in`], `path` saying whether it searches `PATH`.
macro_rules! family {
    ($($(#[$doc:meta])* $spawn:ident, $spawn_e:ident, $exec:ident, $exec_e:ident => $unit:ty, $path:literal;)*) => {$(
        $(#[$doc])*
        #[unsafe(no_mangle)]
        pub extern "C" fn $spawn(mode: i32, name: GuestPtr<$unit>, argv: Table<$unit>) -> isize {
            spawn_in(Vc, mode, name, argv, GuestPtr::null(), $path)
        }
        $(#[$doc])*
        #[unsafe(no_mangle)]
        pub extern "C" fn $spawn_e(mode: i32, name: GuestPtr<$unit>, argv: Table<$unit>, envp: Table<$unit>) -> isize {
            spawn_in(Vc, mode, name, argv, envp, $path)
        }
        $(#[$doc])*
        #[unsafe(no_mangle)]
        pub extern "C" fn $exec(name: GuestPtr<$unit>, argv: Table<$unit>) -> isize {
            spawn_in(Vc, P_OVERLAY, name, argv, GuestPtr::null(), $path)
        }
        $(#[$doc])*
        #[unsafe(no_mangle)]
        pub extern "C" fn $exec_e(name: GuestPtr<$unit>, argv: Table<$unit>, envp: Table<$unit>) -> isize {
            spawn_in(Vc, P_OVERLAY, name, argv, envp, $path)
        }
    )*};
}

family! {
    /// The narrow `v` forms by path.
    _spawnv, _spawnve, _execv, _execve => u8, false;
    /// The narrow `v` forms that search `PATH`.
    _spawnvp, _spawnvpe, _execvp, _execvpe => u8, true;
    /// The wide `v` forms by path.
    _wspawnv, _wspawnve, _wexecv, _wexecve => u16, false;
    /// The wide `v` forms that search `PATH`.
    _wspawnvp, _wspawnvpe, _wexecvp, _wexecvpe => u16, true;
}

/// The `l` forms, whose list is the caller's arguments at `va` (`ptr.rs`'s
/// entry thunks export them): `argv` ends in NULL, and the `e` forms have
/// `envp` after it.
macro_rules! lists {
    ($($spawn:ident, $spawn_e:ident, $exec:ident, $exec_e:ident => $unit:ty, $path:literal;)*) => {$(
        pub extern "C" fn $spawn(mode: i32, name: GuestPtr<$unit>, va: Table<$unit>) -> isize {
            spawn_in(Vc, mode, name, va, GuestPtr::null(), $path)
        }
        pub extern "C" fn $spawn_e(mode: i32, name: GuestPtr<$unit>, va: Table<$unit>) -> isize {
            spawn_in(Vc, mode, name, va, envp_after(va), $path)
        }
        pub extern "C" fn $exec(name: GuestPtr<$unit>, va: Table<$unit>) -> isize {
            spawn_in(Vc, P_OVERLAY, name, va, GuestPtr::null(), $path)
        }
        pub extern "C" fn $exec_e(name: GuestPtr<$unit>, va: Table<$unit>) -> isize {
            spawn_in(Vc, P_OVERLAY, name, va, envp_after(va), $path)
        }
    )*};
}

lists! {
    spawnl_va, spawnle_va, execl_va, execle_va => u8, false;
    spawnlp_va, spawnlpe_va, execlp_va, execlpe_va => u8, true;
    wspawnl_va, wspawnle_va, wexecl_va, wexecle_va => u16, false;
    wspawnlp_va, wspawnlpe_va, wexeclp_va, wexeclpe_va => u16, true;
}

/// `intptr_t _cwait(int *termstat, intptr_t handle, int action)`
#[unsafe(no_mangle)]
pub extern "C" fn _cwait(termstat: GuestPtr<i32>, handle: Handle, _action: i32) -> isize {
    cwait(Vc, termstat, handle)
}

/// `int system(const char *command)`
#[unsafe(no_mangle)]
pub extern "C" fn system(command: GuestPtr<u8>) -> i32 {
    run_system(Vc, command)
}

/// `int _wsystem(const wchar_t *command)`
#[unsafe(no_mangle)]
pub extern "C" fn _wsystem(command: GuestPtr<u16>) -> i32 {
    run_system(Vc, command)
}
