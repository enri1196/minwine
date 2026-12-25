//! `qsort`, `bsearch`, `_lfind`, `_lsearch` and their `_s` forms (D178, D796,
//! D894) over `crt::sort`, for the calling runtime (D1329).

use core::cmp::Ordering;

use crt::sort;
use guest_common::ptr;

use crate::Crt;
use crate::invalid;

/// Whether `number` elements of `width` bytes from `base` on lie in the
/// address space.
fn addressable(base: u64, number: u64, width: u64) -> bool {
    number.checked_mul(width).and_then(|n| base.checked_add(n)).is_some_and(|end| end <= usize::MAX as u64)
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
    (ptr::cdecl::call2(f, a, b) as i32).cmp(&0)
}

pub fn qsort_in(st: impl Crt, base: u64, number: u64, width: u64, cmp: u64) {
    if number == 0 {
        return;
    }
    if base == 0 || width == 0 || cmp == 0 || !addressable(base, number, width) {
        invalid::fail_in(st, ());
        return;
    }
    let at = |i: usize| base + i as u64 * width;
    sort::heapsort(
        number as usize,
        |i, j| compare(cmp, at(i), at(j)) == Ordering::Less,
        |i, j| swap(at(i), at(j), width),
    );
}

pub fn qsort_s_in(st: impl Crt, base: u64, number: u64, width: u64, cmp: u64, context: u64) {
    if cmp == 0 || width == 0 || (base == 0 && number != 0) || !addressable(base, number, width) {
        invalid::fail_in(st, ());
        return;
    }
    let at = |i: usize| base + i as u64 * width;
    sort::heapsort(
        number as usize,
        |i, j| (ptr::cdecl::call3(cmp, context, at(i), at(j)) as i32) < 0,
        |i, j| swap(at(i), at(j), width),
    );
}

pub fn bsearch_in(st: impl Crt, key: u64, base: u64, number: u64, width: u64, cmp: u64) -> u64 {
    if number == 0 {
        return 0;
    }
    if key == 0 || base == 0 || width == 0 || cmp == 0 || !addressable(base, number, width) {
        return invalid::fail_in(st, 0);
    }
    let at = |i: usize| base + i as u64 * width;
    sort::bsearch(number as usize, |i| compare(cmp, key, at(i))).map_or(0, at)
}

pub fn bsearch_s_in(st: impl Crt, key: u64, base: u64, number: u64, width: u64, cmp: u64, context: u64) -> u64 {
    if key == 0 || (base == 0 && number != 0) || width == 0 || cmp == 0 || !addressable(base, number, width) {
        return invalid::fail_in(st, 0);
    }
    let at = |i: usize| base + i as u64 * width;
    sort::bsearch(number as usize, |i| (ptr::cdecl::call3(cmp, context, key, at(i)) as i32).cmp(&0)).map_or(0, at)
}

/// The linear searches `_lfind` and `_lsearch` and their `_s` forms (D894,
/// Learn "_lfind", "_lsearch", "_lfind_s", "_lsearch_s"): `test(element)`
/// is the comparison's result for the key against an element, 0 for a
/// match. A NULL key or count pointer, a NULL base with elements, a zero
/// width, a NULL comparison or an array past the address space is an invalid
/// parameter: NULL and `EINVAL`.
/// `_lsearch` appends the key when no element matches and counts it.
fn linear(st: impl Crt, array: (u64, u64, u64), width: u64, cmp: u64, append: bool, test: impl Fn(u64) -> u64) -> u64 {
    let (key, base, num) = array;
    if key == 0 || num == 0 || cmp == 0 || width == 0 {
        return invalid::fail_in(st, 0);
    }
    let count = u64::from(ptr::read_u32(num));
    if (base == 0 && count != 0) || !addressable(base, count + u64::from(append), width) {
        return invalid::fail_in(st, 0);
    }
    for i in 0..count {
        let e = base + i * width;
        if test(e) as i32 == 0 {
            return e;
        }
    }
    if !append {
        return 0;
    }
    let e = base + count * width;
    ptr::copy(e, key, width);
    ptr::write_u32(num, (count as u32).wrapping_add(1));
    e
}

pub fn lfind_in(st: impl Crt, key: u64, base: u64, num: u64, width: u32, cmp: u64) -> u64 {
    linear(st, (key, base, num), u64::from(width), cmp, false, |e| ptr::cdecl::call2(cmp, key, e))
}

pub fn lsearch_in(st: impl Crt, key: u64, base: u64, num: u64, width: u32, cmp: u64) -> u64 {
    linear(st, (key, base, num), u64::from(width), cmp, true, |e| ptr::cdecl::call2(cmp, key, e))
}

pub fn lfind_s_in(st: impl Crt, key: u64, base: u64, num: u64, width: u64, cmp: u64, context: u64) -> u64 {
    linear(st, (key, base, num), width, cmp, false, |e| ptr::cdecl::call3(cmp, context, key, e))
}

pub fn lsearch_s_in(st: impl Crt, key: u64, base: u64, num: u64, width: u64, cmp: u64, context: u64) -> u64 {
    linear(st, (key, base, num), width, cmp, true, |e| ptr::cdecl::call3(cmp, context, key, e))
}
