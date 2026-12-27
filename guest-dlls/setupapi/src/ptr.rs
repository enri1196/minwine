//! setupapi's guest-pointer boundary: guest_common's helpers, and the `Pod`
//! impls of what the DLL reads and writes in the program's memory.

pub use guest_common::ptr::*;

// SAFETY: a `#[repr(transparent)]` `u32`, whatever it says.
unsafe impl Pod for crate::node::DevInst {}

// SAFETY: a `GUID` and a `u32`, whatever they say.
unsafe impl Pod for crate::di::DevPropKey {}
