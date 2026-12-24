//! ntdll's `qsort`, `bsearch`, their `_s` forms and `_lfind` (M11, D1161)
//! over `crt::sort`. Arguments Learn calls invalid sort nothing and find
//! nothing (see [`crate::crtmem`]).

use core::cmp::Ordering;

use crt::sort;
use nt_types::{Ptr, wide};

use crate::ptr::{self, cdecl};

/// Exchange the `width`-byte elements at `a` and `b`.
fn swap(a: u64, b: u64, width: u64) {
    let mut block = [0u8; 128];
    let mut done = 0;
    while done < width {
        let n = (width - done).min(block.len() as u64);
        let t = ptr::addr_of(&mut block);
        ptr::copy(t, a + done, n);
        ptr::copy(a + done, b + done, n);
        ptr::copy(b + done, t, n);
        done += n;
    }
}

/// An array argument: `number` elements of `width` bytes at `base`.
struct Array {
    base: u64,
    number: u64,
    width: u64,
}

impl Array {
    fn new(base: Ptr, number: Ptr, width: Ptr) -> Array {
        Array { base: wide(base), number: wide(number), width: wide(width) }
    }

    fn valid(&self) -> bool {
        (self.base != 0 || self.number == 0) && self.width != 0 && self.number.checked_mul(self.width).is_some()
    }

    fn at(&self, i: usize) -> u64 {
        self.base + i as u64 * self.width
    }

    fn sort(&self, compare: impl Fn(u64, u64) -> i32) {
        if self.valid() {
            sort::heapsort(
                self.number as usize,
                |i, j| compare(self.at(i), self.at(j)) < 0,
                |i, j| swap(self.at(i), self.at(j), self.width),
            );
        }
    }

    fn search(&self, compare: impl Fn(u64) -> Ordering) -> u64 {
        if !self.valid() {
            return 0;
        }
        sort::bsearch(self.number as usize, |i| compare(self.at(i))).map_or(0, |i| self.at(i))
    }
}

/// `void qsort(void *base, size_t number, size_t width, int (__cdecl
/// *compare)(const void *, const void *))`
#[unsafe(no_mangle)]
pub extern "C" fn qsort(base: Ptr, number: Ptr, width: Ptr, compare: Ptr) {
    if compare != 0 {
        Array::new(base, number, width).sort(|a, b| cdecl::call2(wide(compare), a, b) as i32);
    }
}

/// `void qsort_s(void *base, size_t number, size_t width, int (__cdecl
/// *compare)(void *, const void *, const void *), void *context)`
#[unsafe(no_mangle)]
pub extern "C" fn qsort_s(base: Ptr, number: Ptr, width: Ptr, compare: Ptr, context: Ptr) {
    if compare != 0 {
        let context = wide(context);
        Array::new(base, number, width).sort(|a, b| cdecl::call3(wide(compare), context, a, b) as i32);
    }
}

/// `void *bsearch(const void *key, const void *base, size_t number, size_t
/// width, int (__cdecl *compare)(const void *key, const void *datum))`
#[unsafe(no_mangle)]
pub extern "C" fn bsearch(key: Ptr, base: Ptr, number: Ptr, width: Ptr, compare: Ptr) -> u64 {
    if key == 0 || compare == 0 {
        return 0;
    }
    let key = wide(key);
    Array::new(base, number, width).search(|e| (cdecl::call2(wide(compare), key, e) as i32).cmp(&0))
}

/// `void *bsearch_s(const void *key, const void *base, size_t number,
/// size_t width, int (__cdecl *compare)(void *, const void *key, const void
/// *datum), void *context)`
#[unsafe(no_mangle)]
pub extern "C" fn bsearch_s(key: Ptr, base: Ptr, number: Ptr, width: Ptr, compare: Ptr, context: Ptr) -> u64 {
    if key == 0 || compare == 0 {
        return 0;
    }
    let (key, context) = (wide(key), wide(context));
    Array::new(base, number, width).search(|e| (cdecl::call3(wide(compare), context, key, e) as i32).cmp(&0))
}

/// `void *_lfind(const void *key, const void *base, unsigned int *num,
/// unsigned int width, int (__cdecl *compare)(const void *, const void *))`:
/// the first element `compare` finds equal.
#[unsafe(no_mangle)]
pub extern "C" fn _lfind(key: Ptr, base: Ptr, num: Ptr, width: u32, compare: Ptr) -> u64 {
    if key == 0 || num == 0 || compare == 0 {
        return 0;
    }
    let (key, compare) = (wide(key), wide(compare));
    let array = Array { base: wide(base), number: u64::from(ptr::read_u32(wide(num))), width: u64::from(width) };
    if !array.valid() {
        return 0;
    }
    (0..array.number as usize).map(|i| array.at(i)).find(|&e| cdecl::call2(compare, key, e) as i32 == 0).unwrap_or(0)
}
