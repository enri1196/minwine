//! `memchr`, the one memory export that is not guest-common's assembly.

use guest_common::ptr::GuestPtr;

/// `void *memchr(const void *buf, int c, size_t count)`: the first of the
/// `count` bytes at `buf` equal to `c` converted to `unsigned char`, or
/// NULL. The bytes are read one at a time and the search stops at the
/// match (C11 7.24.5.1), so a `count` larger than the readable buffer is
/// fine when the byte is found first. A bad pointer faults in the guest,
/// as on Windows (D14).
#[unsafe(no_mangle)]
pub extern "C" fn memchr(buf: GuestPtr<u8>, c: i32, count: usize) -> GuestPtr<u8> {
    // A plain loop: over an iterator's `find` the compiler's code is a quarter
    // slower (D1460).
    let (mut at, mut left) = (buf, count);
    while left != 0 {
        if at.read() == c as u8 {
            return at;
        }
        at = at.add(1);
        left -= 1;
    }
    GuestPtr::null()
}
