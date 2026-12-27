//! cfgmgr32's `unsafe`: that a device node can be written to guest memory
//! (D1440).

pub use guest_common::ptr::*;

// SAFETY: a `#[repr(transparent)]` `u32`: no padding, and any bits are a value.
unsafe impl Pod for crate::DevInst {}
