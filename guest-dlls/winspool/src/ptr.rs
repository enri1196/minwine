//! What is read and written through a `GuestPtr` here (D1506).

use guest_common::ptr::Pod;

// SAFETY: a transparent pointer-sized number; every bit pattern is one.
unsafe impl Pod for crate::HPrinter {}
