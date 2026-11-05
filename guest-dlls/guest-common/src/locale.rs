//! Stateless guest-memory adapters for the CRT-owned locale state (D177).
use crate::ptr;
use crt::locale::{self, State};

pub fn lconv(at: u64, state: State, unsigned_char: bool) -> u64 {
    let (strings, chars) = locale::conventions(state, unsigned_char);
    for (i, &s) in strings.iter().enumerate() {
        ptr::write_u64(at + 8 * i as u64, locale::NARROW[s].as_ptr() as u64);
    }
    for (i, &value) in chars.iter().enumerate() {
        ptr::write_u8(at + 80 + i as u64, value);
    }
    for (i, &field) in locale::WIDE_FIELDS.iter().enumerate() {
        ptr::write_u64(at + 88 + 8 * i as u64, locale::WIDE[strings[field]].as_ptr() as u64);
    }
    at
}

pub fn describe(at: u64, state: State) -> u64 {
    let mut buf = [0; 256];
    let n = state.describe(&mut buf);
    for (i, &b) in buf[..n].iter().enumerate() {
        ptr::write_u8(at + i as u64, b);
    }
    at
}
