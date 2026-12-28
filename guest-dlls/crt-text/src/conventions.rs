//! The objects that `localeconv` gives.

use core::sync::atomic::AtomicUsize;

use crt::abi::Lconv;
use crt::locale::{Locale, NARROW, State, WIDE, WIDE_FIELDS, conventions};
use guest_common::field;
use guest_common::ptr::{self, GuestPtr, GuestSlice};

const WORDS: usize = size_of::<Lconv>().div_ceil(size_of::<usize>());

/// The `lconv` objects of one CRT state, for all threads: "C"'s, English numbers, English
/// money, and both. As on Windows (native run C14) `localeconv` gives the same one until
/// `setlocale` changes the numbers or the money, what the program writes into it
/// stays until then, and "C" always has its first one. Windows frees the others;
/// here an old one stays as it was.
pub struct Conventions([[AtomicUsize; WORDS]; 4]);

impl Conventions {
    pub const fn new() -> Self {
        Self([const { [const { AtomicUsize::new(0) }; WORDS] }; 4])
    }

    fn index(state: State) -> usize {
        usize::from(state.get(4) != Locale::C) | usize::from(state.get(3) != Locale::C) << 1
    }

    fn at(&'static self, index: usize) -> GuestPtr<Lconv> {
        ptr::start_of(&self.0[index]).cast()
    }

    /// For the DLL's start, before anything else is asked of it, and again when "C"'s
    /// `char` fields become `UCHAR_MAX`.
    pub fn build(&'static self, unsigned_char: bool) {
        for index in 0..self.0.len() {
            let of = |bit: usize| if index & bit != 0 { Locale::Ansi } else { Locale::C };
            fill(self.at(index), State(0).set(4, of(1)).set(3, of(2)), unsigned_char);
        }
    }

    /// `localeconv` in the locale `state`.
    pub fn of(&'static self, state: State) -> GuestPtr<Lconv> {
        self.at(Self::index(state))
    }

    /// `setlocale` went from `old` to `new`: other conventions than "C"'s are an object
    /// as new.
    pub fn changed(&'static self, old: State, new: State, unsigned_char: bool) {
        let index = Self::index(new);
        if index != 0 && index != Self::index(old) {
            fill(self.at(index), new, unsigned_char);
        }
    }
}

impl Default for Conventions {
    fn default() -> Self {
        Self::new()
    }
}

/// The `lconv` for `state` at `at`: the narrow strings, the eight `char` fields, then
/// the wide strings.
fn fill(at: GuestPtr<Lconv>, state: State, unsigned_char: bool) {
    let (strings, chars) = conventions(state, unsigned_char);
    let narrow = GuestSlice::from(field!(at, Lconv.narrow));
    for (i, &s) in strings.iter().enumerate() {
        narrow.set(i, ptr::start_of(NARROW[s]).arg());
    }
    let fields = GuestSlice::from(field!(at, Lconv.chars));
    for (i, &value) in chars.iter().enumerate() {
        fields.set(i, value);
    }
    let wide = GuestSlice::from(field!(at, Lconv.wide));
    for (i, &s) in WIDE_FIELDS.iter().enumerate() {
        wide.set(i, ptr::start_of(WIDE[strings[s]]).arg());
    }
}
