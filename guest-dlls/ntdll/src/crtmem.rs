//! ntdll's C runtime over guest memory: [`Guest`], and `memchr`,
//! `memcpy_s`, `memmove_s`, `_memccpy` and `_memicmp` (M11, D1271).
//!
//! `memcpy`, `memmove`, `memset`, `memcmp` and `strlen` are guest-common's
//! symbols, exported by alias lines (`exports.def`, D11, D972), but for
//! `memcmp`, a thunk in `ptr.rs` that keeps the result's sign alone (D1330).
//! ntdll's C runtime has the "C" locale and no invalid parameter handler, and
//! only `strtol` and its relatives set `errno` (D987, D1330): what Learn
//! reports through the handler is the value it gives when execution goes on.
//! A bad pointer faults in the caller (D14).

use crt::cstring::{self, Char, Mem};
use crt::secure::{self, MemCopy};
use nt_types::{Ptr, wide};

use crate::ptr::{self, GuestPtr};

/// Guest memory as `crt::cstring` reads and writes it.
pub(crate) struct Guest;

impl Mem for Guest {
    fn get<C: Char>(&self, at: u64, i: usize) -> C {
        C::from_u32(if C::WIDE {
            u32::from(GuestPtr::<u16>::new(at).add(i).read())
        } else {
            u32::from(GuestPtr::<u8>::new(at).add(i).read())
        })
    }
    fn put<C: Char>(&mut self, at: u64, i: usize, c: C) {
        let v: u32 = c.into();
        if C::WIDE {
            GuestPtr::<u16>::new(at).add(i).write(v as u16);
        } else {
            GuestPtr::<u8>::new(at).add(i).write(v as u8);
        }
    }
}

/// The pointer to unit `i` of the string at `at`, or NULL.
pub(crate) fn place<C: Char>(at: u64, i: Option<usize>) -> u64 {
    i.map_or(0, |i| at + (i * size_of::<C>()) as u64)
}

/// `void *memchr(const void *buffer, int c, size_t count)`
#[unsafe(no_mangle)]
pub extern "C" fn memchr(buffer: Ptr, c: i32, count: Ptr) -> u64 {
    let buffer = wide(buffer);
    place::<u8>(buffer, cstring::mem_find(&Guest, buffer, c as u8, wide(count)))
}

/// `int _memicmp(const void *buffer1, const void *buffer2, size_t count)`:
/// the difference of the first bytes that differ, A to Z as a to z; its sign
/// alone in the 32-bit ntdll (run r1).
#[unsafe(no_mangle)]
pub extern "C" fn _memicmp(a: Ptr, b: Ptr, count: Ptr) -> i32 {
    let v = cstring::mem_compare_fold(&Guest, wide(a), wide(b), wide(count));
    if cfg!(target_arch = "x86") { v.signum() } else { v }
}

/// `void *_memccpy(void *dest, const void *src, int c, size_t count)`: the
/// byte after the copied `c`, or NULL when all `count` bytes were copied.
#[unsafe(no_mangle)]
pub extern "C" fn _memccpy(dest: Ptr, src: Ptr, c: i32, count: Ptr) -> u64 {
    let dest = wide(dest);
    place::<u8>(dest, cstring::mem_copy_to(&mut Guest, dest, wide(src), c as u8, wide(count)))
}

fn copy_checked(what: MemCopy, dest: u64, size: u64, src: u64, count: u64) -> i32 {
    match what {
        MemCopy::Nothing => 0,
        MemCopy::Copy => {
            ptr::copy(dest, src, count);
            0
        }
        MemCopy::Fail { errno, zero } => {
            if zero {
                ptr::fill(dest, size, 0);
            }
            errno
        }
    }
}

/// `errno_t memcpy_s(void *dest, size_t destSize, const void *src, size_t
/// count)`: Learn's table, the destination zeroed for a NULL source or a
/// size too small.
#[unsafe(no_mangle)]
pub extern "C" fn memcpy_s(dest: Ptr, size: Ptr, src: Ptr, count: Ptr) -> i32 {
    let (dest, size, src, count) = (wide(dest), wide(size), wide(src), wide(count));
    copy_checked(secure::mem_copy(dest != 0, size, src != 0, count), dest, size, src, count)
}

/// `errno_t memmove_s(void *dest, size_t destSize, const void *src, size_t
/// count)`: the destination unchanged on failure.
#[unsafe(no_mangle)]
pub extern "C" fn memmove_s(dest: Ptr, size: Ptr, src: Ptr, count: Ptr) -> i32 {
    let (dest, size, src, count) = (wide(dest), wide(size), wide(src), wide(count));
    copy_checked(cstring::mem_move(dest != 0, size, src != 0, count), dest, size, src, count)
}
