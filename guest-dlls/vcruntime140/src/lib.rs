//! Our vcruntime140.dll (plan M8b Task 12, D103, D164): the part of the
//! Visual C++ runtime that C programs built with `/MD` import directly.
//!
//! - `memcpy`, `memmove`, `memset` and `memcmp` are guest-common's single
//!   assembly copy (D11, D103), exported by `exports.def` aliases; no
//!   second Rust copy exists that compiler lowering could call back into.
//! - `memchr` is in [`memory`].
//! - `__C_specific_handler` is an export forwarder to ntdll's (M7).
//!
//! The DLL imports nothing at this checkpoint. D103 allows ntdll and
//! ucrtbase when later tasks (C++ exceptions, Tasks 13 and 14) need them.

#![no_std]

pub mod memory;

#[cfg(windows)]
core::arch::global_asm!(include_str!(concat!(env!("OUT_DIR"), "/forwarders.s")));

// No process state: the entry point only returns TRUE.
guest_common::dll_entry!();
