//! wintrust's guest-pointer boundary: guest_common's helpers, and that its
//! handles can be copied to and from guest memory.

pub use guest_common::ptr::*;

use crate::handle::{HBcryptHash, HBcryptKey, HWvtState};

// SAFETY: a `#[repr(transparent)]` `Ptr`: no padding, and any bits are a value.
unsafe impl Pod for HWvtState {}
// SAFETY: as above.
unsafe impl Pod for HBcryptHash {}
// SAFETY: as above.
unsafe impl Pod for HBcryptKey {}
