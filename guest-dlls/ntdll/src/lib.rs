//! Our ntdll.dll (plan M3, §3.1).
//!
//! - [`stubs`]: the syscall stubs. They build a `RawCall` and call through
//!   the gate page; they never issue a `syscall` instruction. `Zw*` are
//!   aliases (`exports.def`). The `Ldr*` stubs are `Local` calls into the
//!   runtime's loader.
//! - Rtl basics: [`strings`], [`convert`] (ANSI 1252 and UTF-8),
//!   [`misc`] (memory, integers, errors), [`heap`], [`critsec`]. Their
//!   logic lives in the host-tested `rtl` crate.
//! - M4: DOS paths and the current directory ([`path`]), environment
//!   blocks ([`env`]), time ([`time`]), the process-wide state
//!   ([`process`]: PEB lock, exit, pointer encoding, version) and image
//!   headers and the LDR lists ([`image`]).
//! - The process initialization: the runtime calls this DLL's entry point
//!   with `DLL_PROCESS_ATTACH` before every other DLL's (D46), which
//!   creates the process heap, the PEB lock and the TLS bitmaps.
//!
//! ntdll imports nothing (checked by `cargo xtask check-guest-binaries`).

#![no_std]
#![allow(non_snake_case)]

pub mod convert;
pub mod critsec;
pub mod env;
pub mod heap;
pub mod image;
pub mod misc;
pub mod path;
pub mod process;
mod ptr;
pub mod strings;
pub mod stubs;
pub mod time;

#[cfg(windows)]
core::arch::global_asm!(include_str!(concat!(env!("OUT_DIR"), "/forwarders.s")));

guest_common::dll_entry!(dll_main);

/// `DLL_PROCESS_ATTACH`.
const DLL_PROCESS_ATTACH: u32 = 1;

/// The PEB (`gs:[0x60]`, through the TEB).
pub(crate) fn peb() -> u64 {
    ptr::read_u64(ptr::teb() + nt_types::layout::teb::PEB as u64)
}

/// ntdll's entry point: process initialization on `DLL_PROCESS_ATTACH`.
/// Creates the process heap unless the PEB already has one, then the PEB
/// lock and the TLS bitmaps. Returns FALSE (the runtime then refuses to
/// start the exe) if that fails.
extern "system" fn dll_main(_instance: u64, reason: u32, _reserved: u64) -> u32 {
    if reason == DLL_PROCESS_ATTACH {
        let slot = peb() + nt_types::layout::peb::PROCESS_HEAP as u64;
        if ptr::read_u64(slot) == 0 {
            let h = heap::create(rtl::heap::HEAP_GROWABLE, 0);
            if h == 0 {
                return 0;
            }
            ptr::write_u64(slot, h);
        }
        if !process::init() {
            return 0;
        }
    }
    1
}
