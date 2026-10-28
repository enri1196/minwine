//! The stateless string and memory functions of the subset (Task 07's
//! "stateless strings/memory"), in the "C" locale. `memcpy`, `memmove`,
//! `memset` and `strlen` are guest-common's single assembly copy, exported
//! by `exports.def` aliases, as ucrtbase does (D103); the rest are thin
//! wrappers over guest memory, which compare bytes as `unsigned char`.

use guest_common::ptr;

/// The NUL-terminated string at `addr`, without its terminator.
fn cstr<'a>(addr: u64) -> &'a [u8] {
    ptr::bytes(addr, ptr::strlen(addr))
}

/// `int strcmp(const char *a, const char *b)`: -1, 0 or 1.
#[unsafe(no_mangle)]
pub extern "C" fn strcmp(a: u64, b: u64) -> i32 {
    cstr(a).cmp(cstr(b)) as i32
}

/// The string at `addr`, at most `n` bytes of it.
fn bounded<'a>(addr: u64, n: u64) -> &'a [u8] {
    let mut len = 0u64;
    while len < n && ptr::read_u8(addr + len) != 0 {
        len += 1;
    }
    ptr::bytes(addr, len as usize)
}

/// `int strncmp(const char *a, const char *b, size_t n)`: -1, 0 or 1.
#[unsafe(no_mangle)]
pub extern "C" fn strncmp(a: u64, b: u64, n: u64) -> i32 {
    bounded(a, n).cmp(bounded(b, n)) as i32
}

/// `char *strchr(const char *s, int c)`: `c` converted to `char`; the
/// terminator counts.
#[unsafe(no_mangle)]
pub extern "C" fn strchr(s: u64, c: i32) -> u64 {
    let c = c as u8;
    let t = cstr(s);
    if c == 0 {
        return s + t.len() as u64;
    }
    t.iter().position(|&b| b == c).map_or(0, |i| s + i as u64)
}

/// `char *strrchr(const char *s, int c)`: as `strchr`, the last one.
#[unsafe(no_mangle)]
pub extern "C" fn strrchr(s: u64, c: i32) -> u64 {
    let c = c as u8;
    let t = cstr(s);
    if c == 0 {
        return s + t.len() as u64;
    }
    t.iter().rposition(|&b| b == c).map_or(0, |i| s + i as u64)
}
