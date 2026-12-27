//! C's string and memory functions over a caller's memory (M11, D1271):
//! what ntdll exports of `string.h` and `wchar.h`, without a locale, an
//! `errno` or an invalid parameter handler.
//!
//! A string is an address; [`Mem`] reads and writes its unit `i`, a byte or
//! a UTF-16 unit by the type parameter. Each function touches the units C
//! says it does and no others, in ascending order, so a bad pointer faults
//! in the caller at the unit that is bad. Results that are places in a
//! string are indexes; the DLL turns them into pointers.
//!
//! The bounded `_s` forms take their decisions from [`crate::secure`]
//! (D182, D796, D865) and return the `errno_t` alone. A failure empties the
//! buffer whatever was wrong, and text that does not fit leaves behind that
//! what did (run r1, D1330).

use crate::printf::Unit;
use crate::secure::{self, EINVAL, ERANGE, MemCopy, Outcome, TRUNCATE};

/// A string's unit: `u8` or `u16`.
pub trait Char: Unit + Eq + Into<u32> {}
impl<T: Unit + Eq + Into<u32>> Char for T {}

/// The caller's memory.
pub trait Mem {
    /// Unit `i` of the string at `at`.
    fn get<C: Char>(&self, at: u64, i: usize) -> C;
    fn put<C: Char>(&mut self, at: u64, i: usize, c: C);
}

fn nul<C: Char>() -> C {
    C::from_u32(0)
}

/// `c` with A to Z made lowercase; nothing else changes.
pub fn ascii_lower<C: Char>(c: C) -> C {
    let v: u32 = c.into();
    if (0x41..=0x5a).contains(&v) { C::from_u32(v + 0x20) } else { c }
}

/// `c` with a to z made uppercase; nothing else changes.
pub fn ascii_upper<C: Char>(c: C) -> C {
    let v: u32 = c.into();
    if (0x61..=0x7a).contains(&v) { C::from_u32(v - 0x20) } else { c }
}

/// `strlen`.
pub fn len<C: Char>(m: &impl Mem, s: u64) -> usize {
    let mut n = 0;
    while m.get::<C>(s, n) != nul() {
        n += 1;
    }
    n
}

/// `strnlen`: at most `max` units are read.
pub fn nlen<C: Char>(m: &impl Mem, s: u64, max: u64) -> usize {
    let mut n = 0;
    while (n as u64) < max && m.get::<C>(s, n) != nul() {
        n += 1;
    }
    n
}

/// `strncmp` (`strcmp` with no bound): the difference of the first units
/// that differ within `n`, unsigned units compared; 0 when none does. With
/// `fold`, A to Z compare as a to z.
pub fn compare<C: Char>(m: &impl Mem, a: u64, b: u64, n: u64, fold: bool) -> i32 {
    let mut i = 0;
    while (i as u64) < n {
        let (mut x, mut y): (C, C) = (m.get(a, i), m.get(b, i));
        if fold {
            (x, y) = (ascii_lower(x), ascii_lower(y));
        }
        if x != y {
            return Into::<u32>::into(x) as i32 - Into::<u32>::into(y) as i32;
        }
        if x == nul() {
            break;
        }
        i += 1;
    }
    0
}

/// `_memicmp`: [`compare`] folded, with no terminator.
pub fn mem_compare_fold(m: &impl Mem, a: u64, b: u64, n: u64) -> i32 {
    let mut i = 0;
    while (i as u64) < n {
        let (x, y) = (ascii_lower(m.get::<u8>(a, i)), ascii_lower(m.get::<u8>(b, i)));
        if x != y {
            return i32::from(x) - i32::from(y);
        }
        i += 1;
    }
    0
}

/// `strchr`: the first `c`; the terminator is part of the string.
pub fn find<C: Char>(m: &impl Mem, s: u64, c: C) -> Option<usize> {
    let mut i = 0;
    loop {
        let x: C = m.get(s, i);
        if x == c {
            return Some(i);
        }
        if x == nul() {
            return None;
        }
        i += 1;
    }
}

/// `strrchr`: the last `c`, the terminator included.
pub fn rfind<C: Char>(m: &impl Mem, s: u64, c: C) -> Option<usize> {
    let mut last = None;
    let mut i = 0;
    loop {
        let x: C = m.get(s, i);
        if x == c {
            last = Some(i);
        }
        if x == nul() {
            return last;
        }
        i += 1;
    }
}

/// `memchr`.
pub fn mem_find(m: &impl Mem, s: u64, c: u8, n: u64) -> Option<usize> {
    let mut i = 0;
    while (i as u64) < n {
        if m.get::<u8>(s, i) == c {
            return Some(i);
        }
        i += 1;
    }
    None
}

/// Whether the string at `set` holds `c`, which is not NUL.
fn holds<C: Char>(m: &impl Mem, set: u64, c: C) -> bool {
    find(m, set, c).is_some()
}

/// The length of the start of `s` whose units are all in `set` (`member`,
/// `strspn`) or all outside it (`strcspn`).
pub fn span<C: Char>(m: &impl Mem, s: u64, set: u64, member: bool) -> usize {
    let mut i = 0;
    loop {
        let x: C = m.get(s, i);
        if x == nul() || holds(m, set, x) != member {
            return i;
        }
        i += 1;
    }
}

/// `strpbrk`: the first unit of `s` that is in `set`.
pub fn find_any<C: Char>(m: &impl Mem, s: u64, set: u64) -> Option<usize> {
    let i = span::<C>(m, s, set, false);
    (m.get::<C>(s, i) != nul()).then_some(i)
}

/// `strstr`: the first place `sub` occurs in `s`. An empty `sub` is found
/// at the start, of an empty string too (Learn "strstr").
pub fn find_str<C: Char>(m: &impl Mem, s: u64, sub: u64) -> Option<usize> {
    let first: C = m.get(sub, 0);
    if first == nul() {
        return Some(0);
    }
    let mut i = 0;
    loop {
        let x: C = m.get(s, i);
        if x == nul() {
            return None;
        }
        if x == first {
            let mut k = 1;
            loop {
                let want: C = m.get(sub, k);
                if want == nul() {
                    return Some(i);
                }
                let have: C = m.get(s, i + k);
                if have == nul() {
                    // What is left of `s` is shorter than `sub`.
                    return None;
                }
                if have != want {
                    break;
                }
                k += 1;
            }
        }
        i += 1;
    }
}

/// `strcpy`.
pub fn copy<C: Char>(m: &mut impl Mem, d: u64, s: u64) {
    append::<C>(m, d, 0, s, u64::MAX);
}

/// `strncpy`: exactly `n` units written, NULs after a shorter string, no
/// terminator after a longer one.
pub fn ncopy<C: Char>(m: &mut impl Mem, d: u64, s: u64, n: u64) {
    let mut i = 0;
    while (i as u64) < n {
        let c: C = m.get(s, i);
        if c == nul() {
            break;
        }
        m.put(d, i, c);
        i += 1;
    }
    while (i as u64) < n {
        m.put(d, i, nul::<C>());
        i += 1;
    }
}

/// At most `n` units of `s` at unit `at` of `d`, then a terminator.
fn append<C: Char>(m: &mut impl Mem, d: u64, at: usize, s: u64, n: u64) {
    let mut i = 0;
    while (i as u64) < n {
        let c: C = m.get(s, i);
        if c == nul() {
            break;
        }
        m.put(d, at + i, c);
        i += 1;
    }
    m.put(d, at + i, nul::<C>());
}

/// `strncat` (`strcat` with no bound): at most `n` units of `s` after the
/// string at `d`, always terminated.
pub fn concat<C: Char>(m: &mut impl Mem, d: u64, s: u64, n: u64) {
    let at = len::<C>(m, d);
    append::<C>(m, d, at, s, n);
}

/// `_memccpy`: bytes up to and with the first `c`, at most `n`: the index
/// past the copied `c`, or `None` when it was not among them.
pub fn mem_copy_to(m: &mut impl Mem, d: u64, s: u64, c: u8, n: u64) -> Option<usize> {
    let mut i = 0;
    while (i as u64) < n {
        let b: u8 = m.get(s, i);
        m.put(d, i, b);
        i += 1;
        if b == c {
            return Some(i);
        }
    }
    None
}

/// Every unit of the string at `s`, at most `n`, through `f` (`_strlwr`,
/// `_strset`, `_strnset`): the terminator stays.
pub fn map<C: Char>(m: &mut impl Mem, s: u64, n: u64, f: impl Fn(C) -> C) {
    let mut i = 0;
    while (i as u64) < n {
        let c: C = m.get(s, i);
        if c == nul() {
            break;
        }
        m.put(s, i, f(c));
        i += 1;
    }
}

/// The step of `strtok_s` at `s`: the token's first unit, or `None` when
/// only delimiters are left, and where the next step starts. The delimiter
/// after the token becomes a NUL.
pub fn token<C: Char>(m: &mut impl Mem, s: u64, delimiters: u64) -> (Option<usize>, usize) {
    let start = span::<C>(m, s, delimiters, true);
    if m.get::<C>(s, start) == nul() {
        return (None, start);
    }
    let mut end = start;
    loop {
        let c: C = m.get(s, end);
        if c == nul() {
            return (Some(start), end);
        }
        if holds(m, delimiters, c) {
            m.put(s, end, nul::<C>());
            return (Some(start), end + 1);
        }
        end += 1;
    }
}

/// Do what [`crate::secure`] decided for a copy from `s` to unit `at` of the
/// `size` units at `d`.
fn apply<C: Char>(m: &mut impl Mem, d: u64, size: u64, at: u64, s: u64, outcome: Outcome) -> i32 {
    match outcome {
        Outcome::Write { at, n, ret } => {
            append::<C>(m, d, at as usize, s, n);
            ret
        }
        Outcome::Fail { errno, .. } => {
            if d != 0 && size != 0 {
                if errno == ERANGE {
                    for i in 0..size.saturating_sub(at) as usize {
                        let c: C = m.get(s, i);
                        m.put(d, at as usize + i, c);
                    }
                }
                m.put(d, 0, nul::<C>());
            }
            errno
        }
    }
}

/// `strcpy_s`.
pub fn copy_s<C: Char>(m: &mut impl Mem, d: u64, size: u64, s: u64) -> i32 {
    let measured = (d != 0 && s != 0).then(|| nlen::<C>(m, s, size) as u64);
    apply::<C>(m, d, size, 0, s, secure::copy(d != 0, size, measured))
}

/// `strncpy_s`. A `count` of 0 empties `d` and is 0, whatever `s` is; with
/// no destination of no size it is 0 too (Learn "strncpy_s, ...").
pub fn ncopy_s<C: Char>(m: &mut impl Mem, d: u64, size: u64, s: u64, count: u64) -> i32 {
    if count == 0 && (d == 0) == (size == 0) {
        if d != 0 {
            m.put(d, 0, nul::<C>());
        }
        return 0;
    }
    let measured = (d != 0 && s != 0).then(|| nlen::<C>(m, s, secure::ncopy_limit(size, count)) as u64);
    apply::<C>(m, d, size, 0, s, secure::ncopy(d != 0, size, measured, count))
}

/// `strcat_s`.
pub fn concat_s<C: Char>(m: &mut impl Mem, d: u64, size: u64, s: u64) -> i32 {
    let at = if d == 0 { 0 } else { nlen::<C>(m, d, size) as u64 };
    let measured = (d != 0 && s != 0).then(|| nlen::<C>(m, s, secure::room(size, at)) as u64);
    apply::<C>(m, d, size, at, s, secure::concat(d != 0, size, at, measured))
}

/// `strncat_s`.
pub fn nconcat_s<C: Char>(m: &mut impl Mem, d: u64, size: u64, s: u64, count: u64) -> i32 {
    let at = if d == 0 { 0 } else { nlen::<C>(m, d, size) as u64 };
    let measured = (d != 0 && s != 0).then(|| nlen::<C>(m, s, secure::nconcat_limit(size, at, count)) as u64);
    apply::<C>(m, d, size, at, s, secure::nconcat(d != 0, size, at, measured, count))
}

/// [`map`] under the checks of the in-place `_s` functions (`_strlwr_s`,
/// `_strset_s`, `_strnset_s`).
pub fn map_s<C: Char>(m: &mut impl Mem, s: u64, size: u64, n: u64, f: impl Fn(C) -> C) -> i32 {
    let measured = if s == 0 { 0 } else { nlen::<C>(m, s, size) as u64 };
    match secure::in_place(s != 0, size, measured) {
        Ok(()) => {
            map(m, s, n, f);
            0
        }
        Err(outcome) => apply::<C>(m, s, size, 0, 0, outcome),
    }
}

/// What `memmove_s(dest, size, src, count)` does (Learn "memmove_s,
/// wmemmove_s"): the checks of `memcpy_s`, the destination left alone
/// when one fails.
pub fn mem_move(dst: bool, size: u64, src: bool, count: u64) -> MemCopy {
    match secure::mem_copy(dst, size, src, count) {
        MemCopy::Fail { errno, .. } => MemCopy::Fail { errno, zero: false },
        other => other,
    }
}

/// `strtok_s`'s arguments: with one of them missing there is no token
/// (`EINVAL` on UCRT, which ntdll has no way to report).
pub fn token_arguments(s: u64, delimiters: u64, context: u64, saved: impl FnOnce() -> u64) -> Result<u64, i32> {
    if delimiters == 0 || context == 0 {
        return Err(EINVAL);
    }
    let from = if s != 0 { s } else { saved() };
    if from == 0 { Err(EINVAL) } else { Ok(from) }
}

/// A count that means the whole string.
pub const ALL: u64 = TRUNCATE;

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use crate::secure::STRUNCATE;
    use std::vec::Vec;

    /// Memory at address `BASE`; an access outside it panics.
    struct V(Vec<u8>);
    const BASE: u64 = 0x1000;

    impl Mem for V {
        fn get<C: Char>(&self, at: u64, i: usize) -> C {
            let k = at as usize - BASE as usize;
            if C::WIDE {
                C::from_u32(u32::from(u16::from_le_bytes([self.0[k + 2 * i], self.0[k + 2 * i + 1]])))
            } else {
                C::from_u32(u32::from(self.0[k + i]))
            }
        }
        fn put<C: Char>(&mut self, at: u64, i: usize, c: C) {
            let k = at as usize - BASE as usize;
            let v: u32 = c.into();
            if C::WIDE {
                self.0[k + 2 * i..k + 2 * i + 2].copy_from_slice(&(v as u16).to_le_bytes());
            } else {
                self.0[k + i] = v as u8;
            }
        }
    }

    /// The strings one after another, each at the returned address.
    fn mem<const N: usize>(parts: [&[u8]; N]) -> (V, [u64; N]) {
        let mut v = Vec::new();
        let at = parts.map(|p| {
            let a = BASE + v.len() as u64;
            v.extend_from_slice(p);
            a
        });
        (V(v), at)
    }

    fn wide(s: &str) -> Vec<u8> {
        s.encode_utf16().flat_map(u16::to_le_bytes).collect()
    }

    #[test]
    fn lengths_read_no_further_than_they_may() {
        let (m, [s]) = mem([b"abc\0"]);
        assert_eq!(len::<u8>(&m, s), 3);
        assert_eq!(nlen::<u8>(&m, s, 2), 2);
        assert_eq!(nlen::<u8>(&m, s, 99), 3);
        let (m, [s]) = mem([b"abcd"]);
        assert_eq!(nlen::<u8>(&m, s, 4), 4);
        let w = wide("h\u{100}\0");
        let (m, [s]) = mem([&w]);
        assert_eq!(len::<u16>(&m, s), 2);
        // No address is read for a bound of 0.
        assert_eq!(nlen::<u16>(&m, 0, 0), 0);
    }

    #[test]
    fn comparisons_are_unsigned_and_stop_at_the_terminator() {
        let (m, [a, b, c, d]) = mem([b"abc\0X", b"abc\0Y", b"ABd\0", b"ab\xff\0"]);
        assert_eq!(compare::<u8>(&m, a, b, 5, false), 0);
        assert_eq!(compare::<u8>(&m, a, c, 9, false), 0x20);
        assert_eq!(compare::<u8>(&m, a, c, 9, true), -1);
        assert_eq!(compare::<u8>(&m, a, c, 2, true), 0);
        assert_eq!(compare::<u8>(&m, a, d, 9, false), i32::from(b'c') - 0xff);
        assert_eq!(compare::<u8>(&m, 0, 0, 0, false), 0);
        assert_eq!(mem_compare_fold(&m, a, b, 4), 0);
        assert_eq!(mem_compare_fold(&m, a, b, 5), -1);
        // `[` to backquote do not fold.
        let (m, [a, b]) = mem([b"[\0", b"{\0"]);
        assert_eq!(compare::<u8>(&m, a, b, 9, true), -0x20);
    }

    #[test]
    fn searches_include_the_terminator() {
        let (m, [s, set, none]) = mem([b"hello\0", b"xol\0", b"\0"]);
        assert_eq!(find::<u8>(&m, s, b'l'), Some(2));
        assert_eq!(rfind::<u8>(&m, s, b'l'), Some(3));
        assert_eq!(find::<u8>(&m, s, 0), Some(5));
        assert_eq!(rfind::<u8>(&m, s, 0), Some(5));
        assert_eq!(find::<u8>(&m, s, b'z'), None);
        assert_eq!(rfind::<u8>(&m, s, b'z'), None);
        assert_eq!(mem_find(&m, s, b'o', 4), None);
        assert_eq!(mem_find(&m, s, b'o', 5), Some(4));
        assert_eq!(span::<u8>(&m, s, set, false), 2);
        assert_eq!(span::<u8>(&m, s + 2, set, true), 3);
        assert_eq!(span::<u8>(&m, s, none, false), 5);
        assert_eq!(span::<u8>(&m, s, none, true), 0);
        assert_eq!(find_any::<u8>(&m, s, set), Some(2));
        assert_eq!(find_any::<u8>(&m, s, none), None);
    }

    #[test]
    fn substrings() {
        let (m, [s, a, b, none, long]) = mem([b"aabaab\0", b"aab\0", b"abab\0", b"\0", b"abx\0"]);
        assert_eq!(find_str::<u8>(&m, s, a), Some(0));
        assert_eq!(find_str::<u8>(&m, s + 1, a), Some(2));
        assert_eq!(find_str::<u8>(&m, s, b), None);
        assert_eq!(find_str::<u8>(&m, s, none), Some(0));
        assert_eq!(find_str::<u8>(&m, none, none), Some(0));
        assert_eq!(find_str::<u8>(&m, none, a), None);
        assert_eq!(find_str::<u8>(&m, s, long), None);
    }

    #[test]
    fn copies_write_what_c_says() {
        let (mut m, [d, s]) = mem([b"########", b"abc\0"]);
        copy::<u8>(&mut m, d, s);
        assert_eq!(&m.0[..8], b"abc\0####");
        ncopy::<u8>(&mut m, d, s, 2);
        assert_eq!(&m.0[..8], b"abc\0####");
        ncopy::<u8>(&mut m, d + 2, s, 5);
        assert_eq!(&m.0[..8], b"ababc\0\0#");
        concat::<u8>(&mut m, d, s, 1);
        assert_eq!(&m.0[..8], b"ababca\0#");
        concat::<u8>(&mut m, d, s, 0);
        assert_eq!(&m.0[..8], b"ababca\0#");
        assert_eq!(mem_copy_to(&mut m, d, s, b'b', 4), Some(2));
        assert_eq!(mem_copy_to(&mut m, d, s, b'z', 3), None);
        assert_eq!(&m.0[..8], b"abcbca\0#");
        assert_eq!(mem_copy_to(&mut m, 0, 0, b'z', 0), None);
    }

    #[test]
    fn wide_copies_use_whole_units() {
        let (w, fill) = (wide("a\u{4e00}\0"), wide("####"));
        let (mut m, [d, s]) = mem([&fill, &w]);
        copy::<u16>(&mut m, d, s);
        assert_eq!(m.0[..8], wide("a\u{4e00}\0#"));
        assert_eq!(ncopy_s::<u16>(&mut m, d, 4, s, 1), 0);
        assert_eq!(m.0[..8], wide("a\0\0#"));
    }

    #[test]
    fn in_place_changes() {
        let (mut m, [s]) = mem([b"aB\xc4z\0A"]);
        map::<u8>(&mut m, s, ALL, ascii_upper);
        assert_eq!(m.0, b"AB\xc4Z\0A");
        map::<u8>(&mut m, s, ALL, ascii_lower);
        assert_eq!(m.0, b"ab\xc4z\0A");
        map::<u8>(&mut m, s, 2, |_| b'-');
        assert_eq!(m.0, b"--\xc4z\0A");
        assert_eq!(map_s::<u8>(&mut m, s, 5, ALL, |_| b'x'), 0);
        assert_eq!(m.0, b"xxxx\0A");
        assert_eq!(map_s::<u8>(&mut m, s, 4, ALL, |_| b'y'), EINVAL);
        assert_eq!(m.0, b"\0xxx\0A");
        assert_eq!(map_s::<u8>(&mut m, s, 0, ALL, |_| b'y'), EINVAL);
        assert_eq!(map_s::<u8>(&mut m, 0, 4, ALL, |_| b'y'), EINVAL);
    }

    #[test]
    fn tokens() {
        let (mut m, [s, d]) = mem([b",,a,bc,\0", b",;\0"]);
        assert_eq!(token::<u8>(&mut m, s, d), (Some(2), 4));
        assert_eq!(m.0[3], 0);
        assert_eq!(token::<u8>(&mut m, s + 4, d), (Some(0), 3));
        assert_eq!(token::<u8>(&mut m, s + 7, d), (None, 0));
        let (mut m, [s, d]) = mem([b"ab\0", b"\0"]);
        assert_eq!(token::<u8>(&mut m, s, d), (Some(0), 2));
        assert_eq!(token_arguments(0, 1, 1, || 0), Err(EINVAL));
        assert_eq!(token_arguments(0, 1, 1, || 9), Ok(9));
        assert_eq!(token_arguments(5, 1, 1, || 9), Ok(5));
        assert_eq!(token_arguments(5, 0, 1, || 9), Err(EINVAL));
        assert_eq!(token_arguments(5, 1, 0, || panic!("read a NULL context")), Err(EINVAL));
    }

    #[test]
    fn secure_copies_and_their_bad_arguments() {
        let (mut m, [d, s]) = mem([b"####", b"abc\0"]);
        assert_eq!(copy_s::<u8>(&mut m, d, 4, s), 0);
        assert_eq!(&m.0[..4], b"abc\0");
        assert_eq!(copy_s::<u8>(&mut m, d, 3, s), ERANGE);
        assert_eq!(&m.0[..4], b"\0bc\0");
        assert_eq!(copy_s::<u8>(&mut m, 0, 3, s), EINVAL);
        assert_eq!(copy_s::<u8>(&mut m, d, 0, s), EINVAL);
        m.0[0] = b'q';
        assert_eq!(copy_s::<u8>(&mut m, d, 3, 0), EINVAL);
        assert_eq!(m.0[0], 0);

        assert_eq!(ncopy_s::<u8>(&mut m, d, 4, s, 2), 0);
        assert_eq!(&m.0[..3], b"ab\0");
        assert_eq!(ncopy_s::<u8>(&mut m, d, 3, s, TRUNCATE), STRUNCATE);
        assert_eq!(&m.0[..3], b"ab\0");
        assert_eq!(ncopy_s::<u8>(&mut m, d, 3, s, 3), ERANGE);
        assert_eq!(m.0[0], 0);
        m.0[0] = b'q';
        assert_eq!(ncopy_s::<u8>(&mut m, d, 3, 0, 0), 0);
        assert_eq!(m.0[0], 0);
        assert_eq!(ncopy_s::<u8>(&mut m, 0, 0, 0, 0), 0);
        assert_eq!(ncopy_s::<u8>(&mut m, 0, 4, s, 0), EINVAL);
        assert_eq!(ncopy_s::<u8>(&mut m, d, 0, s, 0), EINVAL);
    }

    #[test]
    fn secure_concatenation() {
        let (mut m, [d, s]) = mem([b"x\0####", b"abc\0"]);
        assert_eq!(concat_s::<u8>(&mut m, d, 5, s), 0);
        assert_eq!(&m.0[..6], b"xabc\0#");
        assert_eq!(concat_s::<u8>(&mut m, d, 6, s), ERANGE);
        assert_eq!(m.0[0], 0);
        assert_eq!(concat_s::<u8>(&mut m, 0, 6, s), EINVAL);
        assert_eq!(nconcat_s::<u8>(&mut m, d, 6, s, 2), 0);
        assert_eq!(&m.0[..3], b"ab\0");
        assert_eq!(nconcat_s::<u8>(&mut m, d, 4, s, TRUNCATE), STRUNCATE);
        assert_eq!(&m.0[..4], b"aba\0");
        assert_eq!(nconcat_s::<u8>(&mut m, d, 4, s, 3), ERANGE);
        assert_eq!(m.0[0], 0);
        assert_eq!(nconcat_s::<u8>(&mut m, d, 0, s, 3), EINVAL);
        // Not terminated within its size.
        let (mut m, [d, s]) = mem([b"xxx", b"a\0"]);
        assert_eq!(concat_s::<u8>(&mut m, d, 3, s), EINVAL);
        assert_eq!(&m.0[..3], b"\0xx");
        m.0[0] = b'x';
        assert_eq!(nconcat_s::<u8>(&mut m, d, 3, s, 1), EINVAL);
        assert_eq!(&m.0[..3], b"\0xx");
        // The lines of run r1's crt-invalid.
        let (mut m, [d, s]) = mem([b"######", b"abcdef\0"]);
        assert_eq!(copy_s::<u8>(&mut m, d, 3, s), ERANGE);
        assert_eq!(&m.0[..6], b"\0bc###");
        assert_eq!(ncopy_s::<u8>(&mut m, d, 5, s, 6), ERANGE);
        assert_eq!(&m.0[..6], b"\0bcde#");
        m.0[..2].copy_from_slice(b"q\0");
        assert_eq!(nconcat_s::<u8>(&mut m, d, 6, 0, 1), EINVAL);
        assert_eq!(m.0[0], 0);
    }

    #[test]
    fn memmove_s_leaves_the_destination_alone() {
        assert_eq!(mem_move(true, 4, true, 4), MemCopy::Copy);
        assert_eq!(mem_move(false, 0, false, 0), MemCopy::Nothing);
        assert_eq!(mem_move(true, 4, true, 5), MemCopy::Fail { errno: ERANGE, zero: false });
        assert_eq!(mem_move(true, 4, false, 1), MemCopy::Fail { errno: EINVAL, zero: false });
        assert_eq!(mem_move(false, 4, true, 1), MemCopy::Fail { errno: EINVAL, zero: false });
    }
}
