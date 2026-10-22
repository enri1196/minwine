//! Shared runtime for the guest DLLs. `no_std`, no allocator.
//!
//! - [`rt`]: panic handler and fail-fast.
//! - [`intrinsics`]: `DllMainCRTStartup`, `memcpy`/`memmove`/`memset`/
//!   `memcmp`/`bcmp`/`strlen`, and the unwinding symbols `core` references.
//!   Written in `global_asm!` so rustc does not export them from every DLL
//!   (it exports every `#[no_mangle]` item of every crate in a cdylib).
//! - [`ptr`]: the only module here that touches raw guest state: the gate
//!   call and TEB fields.

#![no_std]

pub mod intrinsics;
pub mod ptr;
pub mod rt;

pub use nt_types;
