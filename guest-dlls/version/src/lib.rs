//! Our version.dll (M9 Task 41, D667 item 1): two forwarders to kernel32,
//! `VerLanguageNameA` and `VerLanguageNameW`, at Windows' ordinals 14 and
//! 15 (`exports.def`). It replaces the loader's synthesized stand-in
//! (D54); the other version.dll functions are post-M9 and not exported.

#![no_std]

#[cfg(windows)]
core::arch::global_asm!(include_str!(concat!(env!("OUT_DIR"), "/forwarders.s")));

// Forwarders only: nothing to initialise.
guest_common::dll_entry!();
