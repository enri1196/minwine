//! msi.dll's `unsafe`: that its handles can be copied to and from guest
//! memory (D1350).

pub(crate) use guest_common::ptr::*;

use crate::handle::MsiHandle;

// SAFETY: a `#[repr(transparent)]` `u32`: no padding, and any bits are a value.
unsafe impl Pod for MsiHandle {}

// SAFETY: a `#[repr(transparent)]` pointer-sized integer: no padding, and any
// bits are a value.
unsafe impl Pod for crate::handle::RedirectionState {}
