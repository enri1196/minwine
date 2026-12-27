//! mpr's `unsafe`: that its handle can be written to guest memory (D1440).

pub use guest_common::ptr::*;

// SAFETY: a `#[repr(transparent)]` `Ptr`: no padding, and any bits are a value.
unsafe impl Pod for crate::HEnum {}
