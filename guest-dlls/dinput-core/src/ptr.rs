//! dinput-core's guest-pointer boundary: guest_common's helpers, and a
//! function's address for a vtable.

pub use guest_common::ptr::*;

/// The guest address of a function of the DLL.
pub fn fn_addr(f: *const ()) -> u64 {
    f as u64
}
