//! Shared runtime for the guest DLLs. `no_std`; no global allocator of its
//! own (D673 item 3).
//!
//! - [`rt`]: panic handler and fail-fast.
//! - [`intrinsics`]: the mem functions (`memcpy`, `memmove`, `memset`,
//!   `memcmp`, `bcmp`, `strlen`) and the unwinding symbols `core` references. Written in `global_asm!`
//!   so rustc does not export them from every DLL (it exports every
//!   `#[no_mangle]` item of every crate in a cdylib).
//! - [`dll_entry!`]: each DLL's `DllMainCRTStartup`, the same way.
//! - [`ptr`]: the only module here that touches raw guest state: the gate
//!   call and TEB fields.
//! - [`fastsync`]: the guest side of the fast path for events and
//!   semaphores (D421), over the arena's fixed address.
//! - [`heap`]: minwine's allocators (`ProcessHeap`, `SecretHeap`) and the
//!   owner of a block the guest will free (`HeapBlock`), D673.
//! - [`sync`]: a spin lock for minwine's own state; [`handles`]: the table
//!   of live objects behind the handles a DLL hands out (D673 item 6).

#![no_std]

pub mod fastsync;
pub mod handles;
pub mod heap;
pub mod intrinsics;
pub mod math;
pub mod pool;
pub mod ptr;
pub mod rt;
pub mod sync;

pub use nt_types;

/// Define the DLL entry point `DllMainCRTStartup` in `global_asm!`, so
/// rustc does not export it (D11). Without an argument the entry returns
/// TRUE. With the path of an `extern "system" fn(instance: u64, reason:
/// u32, reserved: u64) -> u32`, the entry jumps there, arguments untouched.
#[macro_export]
macro_rules! dll_entry {
    () => {
        #[cfg(windows)]
        core::arch::global_asm!(
            ".text",
            ".globl DllMainCRTStartup",
            ".def DllMainCRTStartup; .scl 2; .type 32; .endef",
            "DllMainCRTStartup:",
            "mov eax, 1",
            "ret",
        );
    };
    ($f:path) => {
        #[cfg(windows)]
        core::arch::global_asm!(
            ".text",
            ".globl DllMainCRTStartup",
            ".def DllMainCRTStartup; .scl 2; .type 32; .endef",
            "DllMainCRTStartup:",
            "jmp {f}",
            f = sym $f,
        );
        // Elsewhere (a host type-check), only check the signature.
        #[cfg(not(windows))]
        const _: extern "system" fn(u64, u32, u64) -> u32 = $f;
    };
}

pub mod locale;

pub mod platform;
