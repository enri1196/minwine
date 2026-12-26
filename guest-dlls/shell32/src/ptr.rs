//! shell32's `unsafe`: that its handles and its ID lists' addresses can be
//! copied to and from guest memory (D1343).

pub use guest_common::ptr::*;

use crate::handle::HIcon;
use crate::idl::Pidl;

// SAFETY: a `#[repr(transparent)]` `Ptr`: no padding, and any bits are a value.
unsafe impl Pod for HIcon {}
// SAFETY: a `#[repr(transparent)]` `GuestPtr`, which is `Pod`.
unsafe impl Pod for Pidl {}
