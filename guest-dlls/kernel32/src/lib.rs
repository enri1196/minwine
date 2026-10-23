//! Our kernel32.dll: forwarders to kernelbase, declared in `exports.def`.
//! Functions that Windows implements in kernel32 itself (rather than
//! forwarding) will live here.

#![no_std]

// Link the shared runtime (entry point, panic handler).
use guest_common as _;

#[cfg(windows)]
core::arch::global_asm!(include_str!(concat!(env!("OUT_DIR"), "/forwarders.s")));

// Nothing to initialise yet; per-DLL initialisation arrives in M4.
guest_common::dll_entry!();
