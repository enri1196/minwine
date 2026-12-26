//! Child processes (D1329): the spawn, exec and `system` families and
//! `_cwait`, over `crt_text::process`, which ucrtbase uses too (D674, D675,
//! D676), with msvcrt's own environment and `errno`.
//!
//! A child gets the open descriptors that are not `_O_NOINHERIT`
//! (`crt::fdinherit`), for whichever C runtime it has: on Windows (run r1,
//! `spawn`) a child finds msvcrt's in msvcrt and in ucrtbase, and the other way
//! round.

use crt_text::process::{P_OVERLAY, cwait, envp_after, run_system, spawn_a, spawn_w};
use nt_types::Ptr;

use crate::text::Vc;

/// `intptr_t` as the function returns it: the process handle, the exit code
/// or -1.
type IntPtr = i64;

/// Exports `name(mode, name, argv[, envp])` and `name(name, argv[, envp])`
/// over a core, `path` saying whether it searches `PATH`.
macro_rules! family {
    ($($(#[$doc:meta])* $spawn:ident, $spawn_e:ident, $exec:ident, $exec_e:ident => $core:ident, $path:literal;)*) => {$(
        $(#[$doc])*
        #[unsafe(no_mangle)]
        pub extern "C" fn $spawn(mode: i32, name: Ptr, argv: Ptr) -> IntPtr {
            $core(Vc, mode, nt_types::wide(name), nt_types::wide(argv), 0, $path)
        }
        $(#[$doc])*
        #[unsafe(no_mangle)]
        pub extern "C" fn $spawn_e(mode: i32, name: Ptr, argv: Ptr, envp: Ptr) -> IntPtr {
            $core(Vc, mode, nt_types::wide(name), nt_types::wide(argv), nt_types::wide(envp), $path)
        }
        $(#[$doc])*
        #[unsafe(no_mangle)]
        pub extern "C" fn $exec(name: Ptr, argv: Ptr) -> IntPtr {
            $core(Vc, P_OVERLAY, nt_types::wide(name), nt_types::wide(argv), 0, $path)
        }
        $(#[$doc])*
        #[unsafe(no_mangle)]
        pub extern "C" fn $exec_e(name: Ptr, argv: Ptr, envp: Ptr) -> IntPtr {
            $core(Vc, P_OVERLAY, nt_types::wide(name), nt_types::wide(argv), nt_types::wide(envp), $path)
        }
    )*};
}

family! {
    /// The narrow `v` forms by path.
    _spawnv, _spawnve, _execv, _execve => spawn_a, false;
    /// The narrow `v` forms that search `PATH`.
    _spawnvp, _spawnvpe, _execvp, _execvpe => spawn_a, true;
    /// The wide `v` forms by path.
    _wspawnv, _wspawnve, _wexecv, _wexecve => spawn_w, false;
    /// The wide `v` forms that search `PATH`.
    _wspawnvp, _wspawnvpe, _wexecvp, _wexecvpe => spawn_w, true;
}

/// The `l` forms, whose list is the caller's arguments at `va` (`ptr.rs`'s
/// entry thunks export them): `argv` ends in NULL, and the `e` forms have
/// `envp` after it.
macro_rules! lists {
    ($($spawn:ident, $spawn_e:ident, $exec:ident, $exec_e:ident => $core:ident, $path:literal;)*) => {$(
        pub extern "C" fn $spawn(mode: i32, name: Ptr, va: Ptr) -> IntPtr {
            $core(Vc, mode, nt_types::wide(name), nt_types::wide(va), 0, $path)
        }
        pub extern "C" fn $spawn_e(mode: i32, name: Ptr, va: Ptr) -> IntPtr {
            let va = nt_types::wide(va);
            $core(Vc, mode, nt_types::wide(name), va, envp_after(va), $path)
        }
        pub extern "C" fn $exec(name: Ptr, va: Ptr) -> IntPtr {
            $core(Vc, P_OVERLAY, nt_types::wide(name), nt_types::wide(va), 0, $path)
        }
        pub extern "C" fn $exec_e(name: Ptr, va: Ptr) -> IntPtr {
            let va = nt_types::wide(va);
            $core(Vc, P_OVERLAY, nt_types::wide(name), va, envp_after(va), $path)
        }
    )*};
}

lists! {
    spawnl_va, spawnle_va, execl_va, execle_va => spawn_a, false;
    spawnlp_va, spawnlpe_va, execlp_va, execlpe_va => spawn_a, true;
    wspawnl_va, wspawnle_va, wexecl_va, wexecle_va => spawn_w, false;
    wspawnlp_va, wspawnlpe_va, wexeclp_va, wexeclpe_va => spawn_w, true;
}

/// `intptr_t _cwait(int *termstat, intptr_t handle, int action)`
#[unsafe(no_mangle)]
pub extern "C" fn _cwait(termstat: Ptr, handle: Ptr, _action: i32) -> IntPtr {
    cwait(Vc, nt_types::wide(termstat), nt_types::wide(handle))
}

/// `int system(const char *command)`
#[unsafe(no_mangle)]
pub extern "C" fn system(command: Ptr) -> i32 {
    run_system(Vc, nt_types::wide(command), false)
}

/// `int _wsystem(const wchar_t *command)`
#[unsafe(no_mangle)]
pub extern "C" fn _wsystem(command: Ptr) -> i32 {
    run_system(Vc, nt_types::wide(command), true)
}
