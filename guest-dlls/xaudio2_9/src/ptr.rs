//! xaudio2_9's guest-pointer boundary: guest_common's helpers, and the DLL's
//! own request block read back by the engine thread.

pub use guest_common::ptr::*;

// SAFETY: `#[repr(C)]`, `GuestPtr`s and `u32`s: every bit pattern is a
// value.
unsafe impl Pod for crate::engine::MasterRequest {}

// SAFETY: `#[repr(C)]` with addresses only: every bit pattern is a value.
unsafe impl Pod for crate::faudio::Fapo {}
