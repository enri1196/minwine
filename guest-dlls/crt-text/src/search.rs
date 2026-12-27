//! `qsort`, `bsearch`, `_lfind`, `_lsearch` and their `_s` forms (D178, D796,
//! D894) over `crt::sort`, for the calling runtime (D1329).

use core::ffi::c_void;

use crt::sort;
use guest_common::ptr::{self, FnPtr, GuestFn, GuestPtr};

use crate::Crt;
use crate::invalid;

/// The comparison of `qsort`, `bsearch`, `_lfind` and `_lsearch`:
/// `int (__cdecl *)(const void *, const void *)`.
pub type Compare = extern "C" fn(GuestPtr<c_void>, GuestPtr<c_void>) -> i32;

/// The comparison of their `_s` forms, the program's context first:
/// `int (__cdecl *)(void *, const void *, const void *)`.
pub type CompareWith = extern "C" fn(GuestPtr<c_void>, GuestPtr<c_void>, GuestPtr<c_void>) -> i32;

/// The program's array: `width`-byte elements from `base` on.
#[derive(Clone, Copy)]
struct Elements {
    base: GuestPtr<c_void>,
    width: usize,
}

impl Elements {
    /// The array of `number` elements; `None` if it is none: a NULL base with
    /// elements, a zero width, or an end past the address space.
    fn new(base: GuestPtr<c_void>, number: usize, width: usize) -> Option<Elements> {
        let array = Elements { base, width };
        ((!base.is_null() || number == 0) && width != 0 && array.fits(number as u64)).then_some(array)
    }

    /// Whether `number` elements end in the address space.
    fn fits(self, number: u64) -> bool {
        crt::allocation::addressable(self.base.addr(), number, self.width as u64, usize::MAX as u64)
    }

    fn at(self, i: usize) -> GuestPtr<c_void> {
        self.base.add(i * self.width)
    }

    /// Exchange elements `i` and `j`.
    fn swap(self, i: usize, j: usize) {
        let (a, b) = (self.at(i).addr(), self.at(j).addr());
        let mut tmp = [0u8; 256];
        for done in (0..self.width).step_by(tmp.len()) {
            let k = (self.width - done).min(tmp.len()) as u64;
            let (a, b) = (a + done as u64, b + done as u64);
            let t = ptr::addr_of(&mut tmp);
            ptr::copy(t, a, k);
            ptr::copy(a, b, k);
            ptr::copy(b, t, k);
        }
    }

    /// Sort the first `number` elements by `compare`.
    fn sort(self, number: usize, compare: impl Fn(GuestPtr<c_void>, GuestPtr<c_void>) -> i32) {
        sort::heapsort(number, |i, j| compare(self.at(i), self.at(j)) < 0, |i, j| self.swap(i, j));
    }

    /// The element among the first `number`, sorted ones, for which `compare`
    /// gives 0; NULL if there is none.
    fn search(self, number: usize, compare: impl Fn(GuestPtr<c_void>) -> i32) -> GuestPtr<c_void> {
        sort::bsearch(number, |i| compare(self.at(i)).cmp(&0)).map_or(GuestPtr::null(), |i| self.at(i))
    }
}

pub fn qsort_in(st: impl Crt, base: GuestPtr<c_void>, number: usize, width: usize, cmp: FnPtr<Compare>) {
    if number == 0 {
        return;
    }
    match (Elements::new(base, number, width), cmp.get()) {
        (Some(array), Some(cmp)) => array.sort(number, |a, b| cmp.call((a, b))),
        _ => invalid::fail_in(st, ()),
    }
}

pub fn qsort_s_in(
    st: impl Crt,
    base: GuestPtr<c_void>,
    number: usize,
    width: usize,
    cmp: FnPtr<CompareWith>,
    context: GuestPtr<c_void>,
) {
    match (Elements::new(base, number, width), cmp.get()) {
        (Some(array), Some(cmp)) => array.sort(number, |a, b| cmp.call((context, a, b))),
        _ => invalid::fail_in(st, ()),
    }
}

pub fn bsearch_in(
    st: impl Crt,
    key: GuestPtr<c_void>,
    base: GuestPtr<c_void>,
    number: usize,
    width: usize,
    cmp: FnPtr<Compare>,
) -> GuestPtr<c_void> {
    if number == 0 {
        return GuestPtr::null();
    }
    match (Elements::new(base, number, width), cmp.get()) {
        (Some(array), Some(cmp)) if !key.is_null() => array.search(number, |e| cmp.call((key, e))),
        _ => invalid::fail_in(st, GuestPtr::null()),
    }
}

pub fn bsearch_s_in(
    st: impl Crt,
    key: GuestPtr<c_void>,
    base: GuestPtr<c_void>,
    number: usize,
    width: usize,
    cmp: FnPtr<CompareWith>,
    context: GuestPtr<c_void>,
) -> GuestPtr<c_void> {
    match (Elements::new(base, number, width), cmp.get()) {
        (Some(array), Some(cmp)) if !key.is_null() => array.search(number, |e| cmp.call((context, key, e))),
        _ => invalid::fail_in(st, GuestPtr::null()),
    }
}

/// The linear searches `_lfind` and `_lsearch` and their `_s` forms (D894,
/// Learn "_lfind", "_lsearch", "_lfind_s", "_lsearch_s"): `test(compare, element)`
/// is the comparison's result for the key against an element, 0 for a
/// match. A NULL key or count pointer, a NULL base with elements, a zero
/// width, a NULL comparison or an array past the address space is an invalid
/// parameter: NULL and `EINVAL`.
/// `_lsearch` appends the key when no element matches and counts it.
fn linear<F: ptr::Signature>(
    st: impl Crt,
    (key, base, num): (GuestPtr<c_void>, GuestPtr<c_void>, GuestPtr<u32>),
    width: usize,
    cmp: FnPtr<F>,
    append: bool,
    test: impl Fn(GuestFn<F>, GuestPtr<c_void>) -> i32,
) -> GuestPtr<c_void> {
    let Some(cmp) = cmp.get().filter(|_| !key.is_null() && !num.is_null()) else {
        return invalid::fail_in(st, GuestPtr::null());
    };
    let count = num.read();
    let Some(array) =
        Elements::new(base, count as usize, width).filter(|array| array.fits(u64::from(count) + u64::from(append)))
    else {
        return invalid::fail_in(st, GuestPtr::null());
    };
    if let Some(found) = (0..count as usize).map(|i| array.at(i)).find(|&e| test(cmp, e) == 0) {
        return found;
    }
    if !append {
        return GuestPtr::null();
    }
    let e = array.at(count as usize);
    ptr::copy(e.addr(), key.addr(), width as u64);
    num.write(count.wrapping_add(1));
    e
}

pub fn lfind_in(
    st: impl Crt,
    key: GuestPtr<c_void>,
    base: GuestPtr<c_void>,
    num: GuestPtr<u32>,
    width: u32,
    cmp: FnPtr<Compare>,
) -> GuestPtr<c_void> {
    linear(st, (key, base, num), width as usize, cmp, false, |cmp, e| cmp.call((key, e)))
}

pub fn lsearch_in(
    st: impl Crt,
    key: GuestPtr<c_void>,
    base: GuestPtr<c_void>,
    num: GuestPtr<u32>,
    width: u32,
    cmp: FnPtr<Compare>,
) -> GuestPtr<c_void> {
    linear(st, (key, base, num), width as usize, cmp, true, |cmp, e| cmp.call((key, e)))
}

pub fn lfind_s_in(
    st: impl Crt,
    key: GuestPtr<c_void>,
    base: GuestPtr<c_void>,
    num: GuestPtr<u32>,
    width: usize,
    cmp: FnPtr<CompareWith>,
    context: GuestPtr<c_void>,
) -> GuestPtr<c_void> {
    linear(st, (key, base, num), width, cmp, false, |cmp, e| cmp.call((context, key, e)))
}

pub fn lsearch_s_in(
    st: impl Crt,
    key: GuestPtr<c_void>,
    base: GuestPtr<c_void>,
    num: GuestPtr<u32>,
    width: usize,
    cmp: FnPtr<CompareWith>,
    context: GuestPtr<c_void>,
) -> GuestPtr<c_void> {
    linear(st, (key, base, num), width, cmp, true, |cmp, e| cmp.call((context, key, e)))
}
