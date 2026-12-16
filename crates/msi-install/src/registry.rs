//! The Registry table's value forms (Microsoft's "Registry Table") and the
//! raw values `AppSearch` reads (Microsoft's "RegLocator Table").
//!
//! The documented rules, applied to the value after it is formatted (the
//! Value column is Formatted, so `[~]` arrives as a NUL):
//! - `#x` then hexadecimal digits is `REG_BINARY`;
//! - `#%` then text is `REG_EXPAND_SZ`;
//! - `#` then an integer is `REG_DWORD`;
//! - two or more `#` at the start: the first is dropped, and the rest is a
//!   `REG_SZ`;
//! - a value with `[~]` in it is `REG_MULTI_SZ`. A `[~]` at the start
//!   appends the strings to the existing value, one at the end prepends
//!   them, both or neither replace it; a string already present is moved,
//!   not repeated;
//! - anything else is `REG_SZ`.
//!
//! Inferred, not stated (D925):
//! - `#x` with an odd number of digits takes a leading 0; a non-hex digit
//!   makes the row fail.
//! - `#` with text that is not a decimal integer is a `REG_SZ` of the
//!   whole value.
//! - `REG_DWORD` takes the integer's low 32 bits (a negative one in two's
//!   complement).
//! - Raw values read by `AppSearch`: `REG_SZ` as it is, with a `#` in
//!   front when it starts with `#`; `REG_DWORD` as `#` and its decimal
//!   value; `REG_EXPAND_SZ` as `#%` and the unexpanded text; `REG_BINARY`
//!   as `#x` and lowercase hex; `REG_MULTI_SZ` as its strings each
//!   followed by `[~]`.

use alloc::vec::Vec;

use crate::{Alloc, Text, value_type};

/// A Registry row's value, ready to write.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Value<A: Alloc> {
    pub ty: u32,
    /// The data as the registry stores it (UTF-16LE strings with their NULs).
    pub data: Vec<u8, A>,
    /// For `REG_MULTI_SZ`: how the strings combine with an existing value.
    pub combine: Combine,
}

/// How a `REG_MULTI_SZ` row combines with the value already there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Combine {
    Replace,
    Append,
    Prepend,
}

/// A value whose `#x` digits are not hexadecimal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BadBinary;

fn utf16_into<A: Alloc>(s: &str, out: &mut Vec<u8, A>) {
    for u in s.encode_utf16() {
        out.extend_from_slice(&u.to_le_bytes());
    }
}

fn hex(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// A decimal integer, optionally signed, as the low 32 bits.
fn integer(s: &str) -> Option<u32> {
    let (neg, digits) = match s.as_bytes().first() {
        Some(b'-') => (true, &s[1..]),
        Some(b'+') => (false, &s[1..]),
        _ => (false, s),
    };
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let mut v: i64 = 0;
    for b in digits.bytes() {
        v = v.checked_mul(10)?.checked_add(i64::from(b - b'0'))?;
        if v > i64::from(u32::MAX) + 1 {
            return None;
        }
    }
    Some((if neg { -v } else { v }) as u32)
}

/// The value a Registry row writes, from its formatted Value.
pub fn encode<A: Alloc>(a: &A, value: &str) -> Result<Value<A>, BadBinary> {
    let mut data = Vec::new_in(a.clone());
    let done = |ty, data| Ok(Value { ty, data, combine: Combine::Replace });
    if let Some(digits) = value.strip_prefix("#x").or_else(|| value.strip_prefix("#X")) {
        let bytes = digits.as_bytes();
        let mut at = 0;
        if bytes.len() % 2 == 1 {
            data.push(hex(bytes[0]).ok_or(BadBinary)?);
            at = 1;
        }
        while at < bytes.len() {
            data.push(hex(bytes[at]).ok_or(BadBinary)? << 4 | hex(bytes[at + 1]).ok_or(BadBinary)?);
            at += 2;
        }
        return done(value_type::BINARY, data);
    }
    if let Some(rest) = value.strip_prefix("#%") {
        utf16_into(rest, &mut data);
        data.extend_from_slice(&[0, 0]);
        return done(value_type::EXPAND_SZ, data);
    }
    if let Some(rest) = value.strip_prefix("##") {
        utf16_into("#", &mut data);
        utf16_into(rest, &mut data);
        data.extend_from_slice(&[0, 0]);
        return done(value_type::SZ, data);
    }
    if let Some(rest) = value.strip_prefix('#')
        && let Some(v) = integer(rest)
    {
        data.extend_from_slice(&v.to_le_bytes());
        return done(value_type::DWORD, data);
    }
    if value.contains('\0') {
        let starts = value.starts_with('\0');
        let ends = value.ends_with('\0') && value.len() > 1;
        let combine = match (starts, ends) {
            (true, false) => Combine::Append,
            (false, true) => Combine::Prepend,
            _ => Combine::Replace,
        };
        for s in value.split('\0').filter(|s| !s.is_empty()) {
            utf16_into(s, &mut data);
            data.extend_from_slice(&[0, 0]);
        }
        data.extend_from_slice(&[0, 0]);
        return Ok(Value { ty: value_type::MULTI_SZ, data, combine });
    }
    utf16_into(value, &mut data);
    data.extend_from_slice(&[0, 0]);
    done(value_type::SZ, data)
}

/// The strings of `REG_MULTI_SZ` data, each as its UTF-16LE bytes
/// without the NUL. Empty strings are skipped.
pub fn multi_strings(data: &[u8]) -> MultiStrings<'_> {
    MultiStrings { rest: &data[..data.len() & !1] }
}

/// The iterator of [`multi_strings`].
#[derive(Clone, Debug)]
pub struct MultiStrings<'a> {
    rest: &'a [u8],
}

impl<'a> Iterator for MultiStrings<'a> {
    type Item = &'a [u8];

    fn next(&mut self) -> Option<&'a [u8]> {
        while !self.rest.is_empty() {
            let end = self.rest.as_chunks::<2>().0.iter().position(|u| *u == [0, 0]).map_or(self.rest.len(), |i| i * 2);
            let s = &self.rest[..end];
            self.rest = &self.rest[(end + 2).min(self.rest.len())..];
            if !s.is_empty() {
                return Some(s);
            }
        }
        None
    }
}

fn push_multi<A: Alloc>(out: &mut Vec<u8, A>, s: &[u8]) {
    out.extend_from_slice(s);
    out.extend_from_slice(&[0, 0]);
}

/// `new`'s strings combined with `old` (`REG_MULTI_SZ` data) as `combine`
/// says: a string of `new` already in `old` is taken out of `old` first.
pub fn combine_multi<A: Alloc>(a: &A, old: &[u8], new: &[u8], combine: Combine) -> Vec<u8, A> {
    let mut out = Vec::new_in(a.clone());
    let kept = || multi_strings(old).filter(|s| !multi_strings(new).any(|n| n == *s));
    match combine {
        Combine::Replace => multi_strings(new).for_each(|s| push_multi(&mut out, s)),
        Combine::Append => {
            kept().for_each(|s| push_multi(&mut out, s));
            multi_strings(new).for_each(|s| push_multi(&mut out, s));
        }
        Combine::Prepend => {
            multi_strings(new).for_each(|s| push_multi(&mut out, s));
            kept().for_each(|s| push_multi(&mut out, s));
        }
    }
    out.extend_from_slice(&[0, 0]);
    out
}

/// `old` (`REG_MULTI_SZ` data) without `new`'s strings: what removing an
/// appended or prepended row leaves.
pub fn remove_multi<A: Alloc>(a: &A, old: &[u8], new: &[u8]) -> Vec<u8, A> {
    let mut out = Vec::new_in(a.clone());
    for s in multi_strings(old).filter(|s| !multi_strings(new).any(|n| n == *s)) {
        push_multi(&mut out, s);
    }
    out.extend_from_slice(&[0, 0]);
    out
}

fn push_utf16_lossy<A: Alloc>(data: &[u8], out: &mut Text<A>) {
    let units = data.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).take_while(|&u| u != 0);
    for c in char::decode_utf16(units) {
        let c = c.unwrap_or(char::REPLACEMENT_CHARACTER);
        out.extend_from_slice(c.encode_utf8(&mut [0; 4]).as_bytes());
    }
}

/// The text of `REG_SZ` or `REG_EXPAND_SZ` data, up to its NUL.
pub fn string_of<A: Alloc>(a: &A, data: &[u8]) -> Text<A> {
    let mut out = Vec::new_in(a.clone());
    push_utf16_lossy(data, &mut out);
    out
}

/// A value of type `ty` as `AppSearch`'s raw form; `None` for a type it
/// has no form for.
pub fn raw<A: Alloc>(a: &A, ty: u32, data: &[u8]) -> Option<Text<A>> {
    let mut out = Vec::new_in(a.clone());
    match ty {
        value_type::SZ => {
            let s = string_of(a, data);
            if s.first() == Some(&b'#') {
                out.push(b'#');
            }
            out.extend_from_slice(&s);
        }
        value_type::EXPAND_SZ => {
            out.extend_from_slice(b"#%");
            push_utf16_lossy(data, &mut out);
        }
        value_type::DWORD if data.len() >= 4 => {
            let v = u32::from_le_bytes([data[0], data[1], data[2], data[3]]);
            out.push(b'#');
            push_decimal(&mut out, u64::from(v));
        }
        value_type::BINARY => {
            out.extend_from_slice(b"#x");
            for b in data {
                out.push(b"0123456789abcdef"[usize::from(b >> 4)]);
                out.push(b"0123456789abcdef"[usize::from(b & 15)]);
            }
        }
        value_type::MULTI_SZ => {
            for s in multi_strings(data) {
                push_utf16_lossy(s, &mut out);
                out.extend_from_slice(b"[~]");
            }
        }
        _ => return None,
    }
    Some(out)
}

/// `v` in decimal, appended.
pub fn push_decimal<A: Alloc>(out: &mut Text<A>, v: u64) {
    let mut digits = [0u8; 20];
    let mut n = 0;
    let mut v = v;
    loop {
        digits[n] = b'0' + (v % 10) as u8;
        n += 1;
        v /= 10;
        if v == 0 {
            break;
        }
    }
    out.extend(digits[..n].iter().rev());
}

#[cfg(test)]
mod tests;
