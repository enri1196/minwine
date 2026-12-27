//! hid's guest-pointer boundary: guest_common's helpers, and the `Pod` impls
//! of the structures the DLL writes in the program's memory.

pub use guest_common::ptr::*;

// SAFETY: `#[repr(C)]` integers without padding, whatever they say.
unsafe impl Pod for crate::device::Attributes {}

// SAFETY: bytes in a `#[repr(transparent)]` struct, whatever they say.
unsafe impl Pod for crate::report::Caps {}

// SAFETY: as `Caps`.
unsafe impl Pod for crate::report::ButtonCaps {}

// SAFETY: as `Caps`.
unsafe impl Pod for crate::report::ValueCaps {}

// SAFETY: as `Attributes`.
unsafe impl Pod for crate::report::LinkNode {}

// SAFETY: as `Attributes`.
unsafe impl Pod for crate::report::UsageAndPage {}
