//! dbghelp's guest-pointer boundary: guest_common's helpers, and the `Pod`
//! impls of what the DLL reads and writes in the program's memory.

pub(crate) use guest_common::ptr::*;

// SAFETY: a `#[repr(transparent)]` `u64`, whatever it stands for.
unsafe impl Pod for crate::address::Address {}

// SAFETY: `#[repr(C, packed(4))]`: two `u32`s and a `GuestPtr`, without
// padding; any bit pattern is a value of each.
unsafe impl Pod for crate::minidump::ExceptionInformation {}
