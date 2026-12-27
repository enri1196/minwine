//! uxtheme's guest-pointer boundary: guest_common's helpers, and the `Pod`
//! impls of what the DLL reads and writes in the program's memory.

pub(crate) use guest_common::ptr::*;

// SAFETY: a `#[repr(transparent)]` pointer-sized number, whatever it stands
// for.
unsafe impl Pod for crate::handle::HDc {}

// SAFETY: a `#[repr(transparent)]` `u32`, whatever it says.
unsafe impl Pod for crate::buffer::Blend {}
