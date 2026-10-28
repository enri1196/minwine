//! Our msvcrt.dll (plan M8b, D107, D115, D118): the legacy C runtime that
//! mingw's msvcrt flavour and older MSVC programs import directly. It has
//! its own state, independent of ucrtbase's, and allocates from the
//! process heap. Only the startup subset of Task 07 exists so far:
//!
//! - [`startup`]: `__set_app_type`, `__getmainargs`, `__initenv`,
//!   `_commode`, and the environment copy;
//! - [`exit`]: `__dllonexit` and `_amsg_exit`;
//! - [`lock`]: `_lock` and `_unlock` over the lock table;
//! - [`locale`]: `__lconv_init` and the "C" locale's `lconv`;
//! - [`heap`]: allocations on the process heap.
//!
//! Every OS call goes through kernelbase or ntdll ([`imports`]); stateless
//! logic is in `crates/crt`.

#![no_std]
#![allow(non_snake_case)]

pub mod exit;
pub mod heap;
mod imports;
pub mod locale;
pub mod lock;
pub mod startup;

#[cfg(windows)]
core::arch::global_asm!(include_str!(concat!(env!("OUT_DIR"), "/forwarders.s")));

guest_common::dll_entry!(dll_main);

const DLL_PROCESS_ATTACH: u32 = 1;

/// msvcrt's entry point: its state is set up once at process attach, and
/// a failure undoes what was done and fails the load.
extern "system" fn dll_main(_instance: u64, reason: u32, _reserved: u64) -> u32 {
    if reason != DLL_PROCESS_ATTACH {
        return 1;
    }
    heap::init();
    locale::init();
    if !lock::init() {
        return 0;
    }
    if !startup::init() {
        lock::rollback();
        return 0;
    }
    1
}
