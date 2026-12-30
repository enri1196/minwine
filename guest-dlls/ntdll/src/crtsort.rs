//! ntdll's `qsort`, `bsearch`, their `_s` forms and `_lfind` (M11, D1271)
//! over `crt::sort`. Arguments Learn calls invalid sort nothing and find
//! nothing (see [`crate::crtmem`]).

use core::cmp::Ordering;
use core::ffi::c_void;

use crt::sort;

use crate::ptr::{FnPtr, GuestPtr, Pod};

/// `int (__cdecl *compare)(const void *, const void *)`
type Compare = extern "C" fn(GuestPtr<u8>, GuestPtr<u8>) -> i32;
/// `int (__cdecl *compare)(void *context, const void *, const void *)`
type CompareWith = extern "C" fn(GuestPtr<c_void>, GuestPtr<u8>, GuestPtr<u8>) -> i32;

/// Exchange two `T`s.
fn exchange<T: Pod>(a: GuestPtr<T>, b: GuestPtr<T>) {
    let (x, y) = (a.read(), b.read());
    a.write(y);
    b.write(x);
}

/// Exchange the `width`-byte elements at `a` and `b`.
fn swap(a: GuestPtr<u8>, b: GuestPtr<u8>, width: usize) {
    let mut done = 0;
    while width - done >= size_of::<u64>() {
        exchange::<u64>(a.add(done).cast(), b.add(done).cast());
        done += size_of::<u64>();
    }
    if width - done >= size_of::<u32>() {
        exchange::<u32>(a.add(done).cast(), b.add(done).cast());
        done += size_of::<u32>();
    }
    for i in done..width {
        exchange(a.add(i), b.add(i));
    }
}

/// An array argument: `number` elements of `width` bytes at `base`.
struct Array {
    base: GuestPtr<u8>,
    number: usize,
    width: usize,
}

impl Array {
    /// `None` for one that Learn calls invalid.
    fn new(base: GuestPtr<u8>, number: usize, width: usize) -> Option<Array> {
        let valid =
            (!base.is_null() || number == 0) && width != 0 && (number as u64).checked_mul(width as u64).is_some();
        valid.then_some(Array { base, number, width })
    }

    fn at(&self, i: usize) -> GuestPtr<u8> {
        self.base.add(i.wrapping_mul(self.width))
    }

    fn sort(&self, compare: impl Fn(GuestPtr<u8>, GuestPtr<u8>) -> i32) {
        sort::heapsort(
            self.number,
            |i, j| compare(self.at(i), self.at(j)) < 0,
            |i, j| swap(self.at(i), self.at(j), self.width),
        );
    }

    fn search(&self, compare: impl Fn(GuestPtr<u8>) -> Ordering) -> GuestPtr<u8> {
        sort::bsearch(self.number, |i| compare(self.at(i))).map_or(GuestPtr::null(), |i| self.at(i))
    }
}

/// `void qsort(void *base, size_t number, size_t width, int (__cdecl
/// *compare)(const void *, const void *))`
#[unsafe(no_mangle)]
pub extern "C" fn qsort(base: GuestPtr<u8>, number: usize, width: usize, compare: FnPtr<Compare>) {
    if let (Some(compare), Some(array)) = (compare.get(), Array::new(base, number, width)) {
        array.sort(|a, b| compare.call((a, b)));
    }
}

/// `void qsort_s(void *base, size_t number, size_t width, int (__cdecl
/// *compare)(void *, const void *, const void *), void *context)`
#[unsafe(no_mangle)]
pub extern "C" fn qsort_s(
    base: GuestPtr<u8>,
    number: usize,
    width: usize,
    compare: FnPtr<CompareWith>,
    context: GuestPtr<c_void>,
) {
    if let (Some(compare), Some(array)) = (compare.get(), Array::new(base, number, width)) {
        array.sort(|a, b| compare.call((context, a, b)));
    }
}

/// `void *bsearch(const void *key, const void *base, size_t number, size_t
/// width, int (__cdecl *compare)(const void *key, const void *datum))`: the key
/// is `compare`'s to look at, NULL too (native run E2).
#[unsafe(no_mangle)]
pub extern "C" fn bsearch(
    key: GuestPtr<u8>,
    base: GuestPtr<u8>,
    number: usize,
    width: usize,
    compare: FnPtr<Compare>,
) -> GuestPtr<u8> {
    match (compare.get(), Array::new(base, number, width)) {
        (Some(compare), Some(array)) => array.search(|e| compare.call((key, e)).cmp(&0)),
        _ => GuestPtr::null(),
    }
}

/// `void *bsearch_s(const void *key, const void *base, size_t number,
/// size_t width, int (__cdecl *compare)(void *, const void *key, const void
/// *datum), void *context)`: see [`bsearch`].
#[unsafe(no_mangle)]
pub extern "C" fn bsearch_s(
    key: GuestPtr<u8>,
    base: GuestPtr<u8>,
    number: usize,
    width: usize,
    compare: FnPtr<CompareWith>,
    context: GuestPtr<c_void>,
) -> GuestPtr<u8> {
    match (compare.get(), Array::new(base, number, width)) {
        (Some(compare), Some(array)) => array.search(|e| compare.call((context, key, e)).cmp(&0)),
        _ => GuestPtr::null(),
    }
}

/// `void *_lfind(const void *key, const void *base, unsigned int *num,
/// unsigned int width, int (__cdecl *compare)(const void *, const void *))`:
/// the first element `compare` finds equal.
#[unsafe(no_mangle)]
pub extern "C" fn _lfind(
    key: GuestPtr<u8>,
    base: GuestPtr<u8>,
    num: GuestPtr<u32>,
    width: u32,
    compare: FnPtr<Compare>,
) -> GuestPtr<u8> {
    let Some(compare) = compare.get().filter(|_| !key.is_null() && !num.is_null()) else {
        return GuestPtr::null();
    };
    let Some(array) = Array::new(base, num.read() as usize, width as usize) else { return GuestPtr::null() };
    (0..array.number).map(|i| array.at(i)).find(|&e| compare.call((key, e)) == 0).unwrap_or(GuestPtr::null())
}
