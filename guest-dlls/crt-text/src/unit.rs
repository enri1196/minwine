//! The unit a text is made of, for what is one function over narrow and wide
//! strings: `char` (`u8`) or `wchar_t` (`u16`).

use guest_common::ptr::{GuestPtr, Pod};

/// A `char` or a `wchar_t`; `WIDE`, which `crt::printf` has, says which.
pub trait Unit: Pod + Eq + crt::printf::Unit {
    const NUL: Self;
    /// Its value.
    fn code(self) -> u16;
    /// The unit of value `code`, whose upper half a `char` loses.
    fn of(code: u16) -> Self;
    /// The length of `s` in units: `strlen`, `wcslen`.
    fn length(s: GuestPtr<Self>) -> usize;
}

impl Unit for u8 {
    const NUL: u8 = 0;

    fn code(self) -> u16 {
        self.into()
    }

    fn of(code: u16) -> u8 {
        code as u8
    }

    fn length(s: GuestPtr<u8>) -> usize {
        crate::ptr::strlen(s)
    }
}

impl Unit for u16 {
    const NUL: u16 = 0;

    fn code(self) -> u16 {
        self
    }

    fn of(code: u16) -> u16 {
        code
    }

    fn length(s: GuestPtr<u16>) -> usize {
        guest_common::ptr::wcslen(s.addr())
    }
}

/// The length of `s` in units, but at most `max` (`strnlen`).
pub fn length_within<U: Unit>(s: GuestPtr<U>, max: usize) -> usize {
    let mut n = 0;
    while n < max && s.add(n).read() != U::NUL {
        n += 1;
    }
    n
}

/// Read all of `s`, before another of the program's texts is copied: a fault at `s` after
/// that would leave the copy.
pub fn touch<U: Unit>(s: GuestPtr<U>) {
    core::hint::black_box(U::length(s));
}

/// Set the `n` units at `dst` to NUL.
pub fn clear_units<U: Unit>(dst: GuestPtr<U>, n: usize) {
    guest_common::ptr::fill(dst.addr(), n.saturating_mul(size_of::<U>()) as u64, 0);
}

/// Copy `n` units from `src` to `dst`; the two may overlap.
pub fn copy_units<U: Unit>(dst: GuestPtr<U>, src: GuestPtr<U>, n: usize) {
    guest_common::ptr::copy(dst.addr(), src.addr(), n.saturating_mul(size_of::<U>()) as u64);
}

/// Store `text` at `dst`, terminated.
pub fn put_text<U: Unit>(dst: GuestPtr<U>, text: &[u16]) {
    for (i, &u) in text.iter().enumerate() {
        dst.add(i).write(U::of(u));
    }
    dst.add(text.len()).write(U::NUL);
}

/// Store the few units of `text` at `dst`, without a terminator.
pub fn put<U: Unit>(dst: GuestPtr<U>, text: &[U]) {
    for (i, &u) in text.iter().enumerate() {
        dst.add(i).write(u);
    }
}

/// Store an answer the program may not want: NULL is no place for it.
pub fn answer<T: Pod>(to: GuestPtr<T>, v: T) {
    if !to.is_null() {
        to.write(v);
    }
}
