//! `memchr`, the one memory export that is not guest-common's assembly.

use guest_common::ptr::read_u8;
use nt_types::Ptr;

/// `void *memchr(const void *buf, int c, size_t count)`: the first of the
/// `count` bytes at `buf` equal to `c` converted to `unsigned char`, or
/// NULL. The bytes are read one at a time and the search stops at the
/// match (C11 7.24.5.1), so a `count` larger than the readable buffer is
/// fine when the byte is found first. A bad pointer faults in the guest,
/// as on Windows (D14).
#[unsafe(no_mangle)]
pub extern "C" fn memchr(buf: Ptr, c: i32, count: Ptr) -> u64 {
    let buf = nt_types::wide(buf);
    let count = nt_types::wide(count);
    let c = c as u8;
    let mut i = 0;
    while i < count {
        let at = buf.wrapping_add(i);
        if read_u8(at) == c {
            return at;
        }
        i += 1;
    }
    0
}
