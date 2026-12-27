//! Shared runtime for the guest DLLs. `no_std`; no global allocator of its
//! own (D682 item 3).
//!
//! - [`rt`]: panic handler and fail-fast.
//! - [`intrinsics`]: the mem functions (`memcpy`, `memmove`, `memset`,
//!   `memcmp`, `bcmp`, `strlen`) and the unwinding symbols `core` references. Written in `global_asm!`
//!   so rustc does not export them from every DLL (it exports every
//!   `#[no_mangle]` item of every crate in a cdylib).
//! - [`dll_entry!`]: each DLL's `DllMainCRTStartup`, the same way.
//! - [`own_entry!`]: exports a DLL writes as assembly labels of its own.
//! - [`exports!`], [`exports_aw!`]: exports whose bodies work on `u64`
//!   addresses (D1324).
//! - [`imports!`]: the safe wrappers of a DLL's imports from another of
//!   minwine's DLLs.
//! - [`ptr`]: the only module here that touches raw guest state: the gate
//!   call and TEB fields.
//! - [`fastsync`]: the guest side of the fast path for events and
//!   semaphores (D421), over the arena's fixed address.
//! - [`heap`]: minwine's allocators (`ProcessHeap`, `SecretHeap`) and the
//!   owner of a block the guest will free (`HeapBlock`), D682.
//! - [`atomic`]: `load`, `store` and `fetch_add` on the words of guest memory
//!   that threads share (D1337).
//! - [`handle`]: a kernel object's handle as a type of its own (D1336);
//!   [`hwnd`]: a window handle (D1330); [`win32`]: a Windows error code
//!   (D1421).
//! - [`log`]: minwine's own log lines (D66).
//! - [`object`]: COM objects a DLL implements, and calls through others'
//!   interfaces (D1318).
//! - [`pended`]: the wait for a request that writes to its call's own stack
//!   (D1415).
//! - [`stdexcept`]: the `std::exception` message helpers vcruntime140
//!   and ucrtbase export (D894).
//! - [`typeinfo`]: `__std_type_info_name`, which vcruntime140 and ucrtbase
//!   export (D897).
//! - [`com`]: COM interfaces as types, their methods called by name (D1334).
//! - [`dllversion`]: the answer of the DLLs that export `DllGetVersion`.
//! - [`sync`]: a spin lock for minwine's own state; [`handles`]: the table
//!   of live objects behind the handles a DLL hands out (D682 item 6).

#![no_std]

pub mod atomic;
pub mod com;
pub mod dllversion;
pub mod entry32;
pub mod exports;
pub mod fastsync;
pub mod handle;
pub mod handles;
pub mod heap;
pub mod hwnd;
pub mod imports;
pub mod intrinsics;
pub mod late;
pub mod log;
pub mod math;
pub mod message;
pub mod object;
pub mod pended;
pub mod pool;
pub mod ptr;
pub mod rt;
pub mod stdexcept;
pub mod sync;
pub mod typeinfo;
pub mod win32;

pub use nt_types;

/// Exports a DLL writes as assembly labels of its own (D682 item 11): the
/// labels stay, because they are how a DLL exports code at Windows'
/// placement (D346, D667 item 1), and this is their one definition.
///
/// - `own_entry! { Name => path, … }`: a label `Name` that jumps to the
///   Rust function at `path`, exported by `exports.def`'s `Name @N` line:
///   rustc would export a `#[no_mangle]` function itself, at an ordinal of
///   its own choosing (D321, D434).
/// - `own_entry! { Name, … }`: the same, the function being `Name` (not
///   `#[no_mangle]`, so its symbol is not the label).
/// - `own_entry! { import "prefix_": Name, … }`: a label `prefix_Name`
///   that jumps through the DLL's import of `Name`, exported by
///   `exports.def`'s `Name = prefix_Name` line: a DLL's own entry that runs
///   another DLL's function of the same name. A Rust function `Name` would
///   be the import's own symbol, so the entry would call itself.
///
/// Elsewhere than the guest target (a host type-check) the labels are not
/// emitted, and the functions they jump to count as used.
#[macro_export]
macro_rules! own_entry {
    (import $prefix:literal: $($name:ident),* $(,)?) => {
        $(
            #[cfg(all(windows, not(target_arch = "x86")))]
            core::arch::global_asm!(
                ".text",
                concat!(".globl ", $prefix, stringify!($name)),
                concat!(".def ", $prefix, stringify!($name), "; .scl 2; .type 32; .endef"),
                ".p2align 4",
                concat!($prefix, stringify!($name), ":"),
                concat!("jmp qword ptr [rip + __imp_", stringify!($name), "]"),
            );
            // On i686 a C symbol carries a leading underscore, as in
            // guest-build's `import_entries_asm_for` (D1126).
            #[cfg(all(windows, target_arch = "x86"))]
            core::arch::global_asm!(
                ".text",
                concat!(".globl _", $prefix, stringify!($name)),
                concat!(".def _", $prefix, stringify!($name), "; .scl 2; .type 32; .endef"),
                ".p2align 4",
                concat!("_", $prefix, stringify!($name), ":"),
                concat!("jmp dword ptr [__imp__", stringify!($name), "]"),
            );
        )*
    };
    ($($name:ident => $f:path),* $(,)?) => {
        $(
            #[cfg(all(windows, target_arch = "x86"))]
            core::arch::global_asm!(
                ".text",
                concat!(".globl _", stringify!($name)),
                concat!(".def _", stringify!($name), "; .scl 2; .type 32; .endef"),
                concat!("_", stringify!($name), ":"),
                "jmp {f}",
                f = sym $f,
            );
            #[cfg(all(windows, not(target_arch = "x86")))]
            core::arch::global_asm!(
                ".text",
                concat!(".globl ", stringify!($name)),
                concat!(".def ", stringify!($name), "; .scl 2; .type 32; .endef"),
                concat!(stringify!($name), ":"),
                "jmp {f}",
                f = sym $f,
            );
        )*
        #[cfg(not(windows))]
        const _: () = {
            // A root of the dead-code analysis: the functions it names are
            // used.
            #[allow(dead_code)]
            fn exported() {
                $(let _ = $f as *const ();)*
            }
        };
    };
    ($($name:ident),* $(,)?) => {
        $crate::own_entry! { $($name => $name),* }
    };
}

/// `f!(function)`: the guest address of a function of the DLL, for a
/// vtable, a thread or a callback (what five DLLs each defined as `f!`).
#[macro_export]
macro_rules! fn_addr {
    ($f:expr) => {
        $crate::ptr::fn_addr($f as *const ())
    };
}

/// Define the DLL entry point `DllMainCRTStartup` in `global_asm!`, so
/// rustc does not export it (D11). Without an argument the entry returns
/// TRUE. With the path of an `extern "system" fn(instance: Ptr, reason:
/// u32, reserved: Ptr) -> u32`, the entry jumps there, arguments untouched.
/// On i686 the label carries the C underscore and the bare entry pops its
/// 12 bytes of `stdcall` arguments (D1127).
#[macro_export]
macro_rules! dll_entry {
    () => {
        #[cfg(all(windows, target_arch = "x86_64"))]
        core::arch::global_asm!(
            ".text",
            ".globl DllMainCRTStartup",
            ".def DllMainCRTStartup; .scl 2; .type 32; .endef",
            "DllMainCRTStartup:",
            "mov eax, 1",
            "ret",
        );
        #[cfg(all(windows, target_arch = "x86"))]
        core::arch::global_asm!(
            ".text",
            ".globl _DllMainCRTStartup",
            ".def _DllMainCRTStartup; .scl 2; .type 32; .endef",
            "_DllMainCRTStartup:",
            "mov eax, 1",
            "ret 12",
        );
    };
    ($f:path) => {
        #[cfg(all(windows, target_arch = "x86_64"))]
        core::arch::global_asm!(
            ".text",
            ".globl DllMainCRTStartup",
            ".def DllMainCRTStartup; .scl 2; .type 32; .endef",
            "DllMainCRTStartup:",
            "jmp {f}",
            f = sym $f,
        );
        #[cfg(all(windows, target_arch = "x86"))]
        core::arch::global_asm!(
            ".text",
            ".globl _DllMainCRTStartup",
            ".def _DllMainCRTStartup; .scl 2; .type 32; .endef",
            "_DllMainCRTStartup:",
            "jmp {f}",
            f = sym $f,
        );
        // Check the signature on every target: on i686 a `u64` parameter
        // would take 8 stack bytes (D1127).
        const _: extern "system" fn($crate::nt_types::Ptr, u32, $crate::nt_types::Ptr) -> u32 = $f;
    };
}

pub mod locale;

pub mod platform;
