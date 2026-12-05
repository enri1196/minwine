//! xaudio2_9's guest-pointer boundary: guest_common's helpers, a function's
//! address for a vtable, the one call into the program with a float, and
//! the DLL's own request block read back by the engine thread.

pub use guest_common::ptr::*;

/// An f32 as its bits, read from the program's `float *` (a bad pointer
/// faults in the program, as on Windows).
pub fn read_f32(addr: u64) -> f32 {
    f32::from_bits(read_u32(addr))
}

// SAFETY: `#[repr(C)]`, five `u64`s and no padding (its layout asserts):
// every bit pattern is a value.
unsafe impl Pod for crate::engine::MasterRequest {}
