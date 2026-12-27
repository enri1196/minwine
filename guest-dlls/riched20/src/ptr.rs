//! riched20's guest-pointer boundary: guest_common's helpers, and the `Pod`
//! impl of the handle that a control's state holds.

pub(crate) use guest_common::ptr::*;

// SAFETY: a `#[repr(transparent)]` pointer-sized number, whatever it stands
// for.
unsafe impl Pod for crate::handle::HFont {}
