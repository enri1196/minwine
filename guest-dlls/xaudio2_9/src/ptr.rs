//! xaudio2_9's guest-pointer boundary: guest_common's helpers, a function's
//! address for a vtable, and the one call into the program with a float.

pub use guest_common::ptr::*;

/// The guest address of a function of the DLL.
pub fn fn_addr(f: *const ()) -> u64 {
    f as u64
}

/// An f32 as its bits, read from the program's `float *` (a bad pointer
/// faults in the program, as on Windows).
pub fn read_f32(addr: u64) -> f32 {
    f32::from_bits(read_u32(addr))
}
