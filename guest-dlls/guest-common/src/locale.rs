//! Stateless guest-memory adapters for the CRT-owned locale state (D177).
use crate::field;
use crate::ptr::{GuestPtr, GuestSlice};
use crt::abi::Lconv;
use crt::locale::{self, State};

/// Build the public `lconv` at `at` (a CRT's per-thread slot) for `state`:
/// the narrow strings, the eight `char` fields, then the wide strings, each
/// element in order. Returns `at`.
pub fn lconv(at: u64, state: State, unsigned_char: bool) -> u64 {
    let (strings, chars) = locale::conventions(state, unsigned_char);
    let p = GuestPtr::<Lconv>::new(at);
    let narrow = GuestSlice::from(field!(p, Lconv.narrow));
    for (i, &s) in strings.iter().enumerate() {
        narrow.set(i, nt_types::narrow(locale::NARROW[s].as_ptr() as u64));
    }
    let out = GuestSlice::from(field!(p, Lconv.chars));
    for (i, &value) in chars.iter().enumerate() {
        out.set(i, value);
    }
    let wide = GuestSlice::from(field!(p, Lconv.wide));
    for (i, &field) in locale::WIDE_FIELDS.iter().enumerate() {
        wide.set(i, nt_types::narrow(locale::WIDE[strings[field]].as_ptr() as u64));
    }
    at
}

/// Write `setlocale(LC_ALL, NULL)`'s answer for `state` at `at` (a CRT's
/// per-thread query buffer of 256 bytes), byte by byte. Returns `at`.
pub fn describe(at: u64, state: State) -> u64 {
    let mut buf = [0; 256];
    let n = state.describe(&mut buf);
    let out = GuestSlice::new(GuestPtr::<u8>::new(at), n);
    for (i, &b) in buf[..n].iter().enumerate() {
        out.set(i, b);
    }
    at
}
