//! `rand`, `srand`, `rand_s`, `qsort` and `bsearch` (D178), over
//! `crt::sort`. `rand`'s state is per thread, as in UCRT (D104).

use core::cmp::Ordering;

use crt::sort;
use guest_common::ptr;

use crate::errno::{self, ENOMEM, field};
use crate::invalid;

/// `int rand(void)`: 0 to `RAND_MAX` (0x7FFF).
#[unsafe(no_mangle)]
pub extern "C" fn rand() -> i32 {
    let slot = errno::ptd() + field::RAND;
    let (next, r) = sort::rand_step(ptr::read_u32(slot));
    ptr::write_u32(slot, next);
    r
}

/// `void srand(unsigned seed)`
#[unsafe(no_mangle)]
pub extern "C" fn srand(seed: u32) {
    ptr::write_u32(errno::ptd() + field::RAND, seed);
}

/// `errno_t rand_s(unsigned *value)`: 32 random bits from the processor's
/// DRBG, independent of `srand` (Microsoft Learn: "uses the operating
/// system to generate cryptographically secure random numbers"). A NULL
/// pointer is an invalid parameter; when no random bits are available,
/// `*value` is 0 and the result `ENOMEM` (D178).
#[unsafe(no_mangle)]
pub extern "C" fn rand_s(value: u64) -> i32 {
    if value == 0 {
        return invalid::fail(errno::EINVAL);
    }
    match crate::ptr::rdrand32() {
        Some(v) => {
            ptr::write_u32(value, v);
            0
        }
        None => {
            ptr::write_u32(value, 0);
            errno::set(ENOMEM);
            ENOMEM
        }
    }
}

/// Exchange the `width`-byte elements at `a` and `b`.
fn swap(a: u64, b: u64, width: u64) {
    let mut tmp = [0u8; 256];
    let mut done = 0;
    while done < width {
        let k = (width - done).min(tmp.len() as u64);
        let t = ptr::addr_of(&mut tmp);
        ptr::copy(t, a + done, k);
        ptr::copy(a + done, b + done, k);
        ptr::copy(b + done, t, k);
        done += k;
    }
}

/// `int (__cdecl *)(const void *, const void *)`'s result as an ordering.
fn compare(f: u64, a: u64, b: u64) -> Ordering {
    (ptr::call2(f, a, b) as i32).cmp(&0)
}

/// `void qsort(void *base, size_t number, size_t width, int (__cdecl
/// *compare)(const void *, const void *))`: a NULL base with elements, a
/// zero width or a NULL comparison is an invalid parameter.
#[unsafe(no_mangle)]
pub extern "C" fn qsort(base: u64, number: u64, width: u64, cmp: u64) {
    if number == 0 {
        return;
    }
    if base == 0 || width == 0 || cmp == 0 || number.checked_mul(width).is_none() {
        invalid::fail(());
        return;
    }
    let at = |i: usize| base + i as u64 * width;
    sort::heapsort(
        number as usize,
        |i, j| compare(cmp, at(i), at(j)) == Ordering::Less,
        |i, j| swap(at(i), at(j), width),
    );
}

/// `void *bsearch(const void *key, const void *base, size_t number, size_t
/// width, int (__cdecl *compare)(const void *key, const void *datum))`
#[unsafe(no_mangle)]
pub extern "C" fn bsearch(key: u64, base: u64, number: u64, width: u64, cmp: u64) -> u64 {
    if number == 0 {
        return 0;
    }
    if key == 0 || base == 0 || width == 0 || cmp == 0 || number.checked_mul(width).is_none() {
        return invalid::fail(0);
    }
    let at = |i: usize| base + i as u64 * width;
    sort::bsearch(number as usize, |i| compare(cmp, key, at(i))).map_or(0, at)
}
