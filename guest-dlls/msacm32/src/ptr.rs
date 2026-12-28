//! Guest memory: `guest_common::ptr`, and this DLL's handles in it.

pub use guest_common::ptr::*;

use crate::HacmStream;

// SAFETY: `repr(transparent)` over a pointer-sized number; every value is one.
unsafe impl Pod for HacmStream {}
