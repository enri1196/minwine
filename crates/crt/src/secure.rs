//! Decisions of the bounded `_s` string functions, restartable UTF-8 and
//! `clock`'s arithmetic (D182).
//!
//! The DLLs measure the guest strings (never past the destination size)
//! and copy the units; this module only decides what to copy and what to
//! report, following Microsoft Learn's error tables for `strcpy_s`,
//! `strcat_s` and `strncpy_s` (and their wide forms).

pub const EINVAL: i32 = 22;
pub const ERANGE: i32 = 34;
pub const EILSEQ: i32 = 42;
pub const STRUNCATE: i32 = 80;
/// `_TRUNCATE`: `(size_t)-1`.
pub const TRUNCATE: u64 = usize::MAX as u64;

/// What a bounded copy does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Copy `n` source units to the destination at unit `at`, terminate
    /// them, and return `ret` (0 or `STRUNCATE`).
    Write { at: u64, n: u64, ret: i32 },
    /// Report an invalid parameter, then return and set `errno`; `clear`
    /// sets the destination's first unit to 0.
    Fail { errno: i32, clear: bool },
}

use Outcome::{Fail, Write};

const fn fail(errno: i32, clear: bool) -> Outcome {
    Fail { errno, clear }
}

/// `strcpy_s`: `src_len` is the source length measured up to `size`
/// units (`None` for a NULL source).
pub fn copy(dst: bool, size: u64, src_len: Option<u64>) -> Outcome {
    if !dst || size == 0 {
        return fail(EINVAL, false);
    }
    match src_len {
        None => fail(EINVAL, true),
        Some(n) if n >= size => fail(ERANGE, true),
        Some(n) => Write { at: 0, n, ret: 0 },
    }
}

/// How many source units `strncpy_s` must measure: up to the size, or
/// the count when that is smaller.
pub fn ncopy_limit(size: u64, count: u64) -> u64 {
    if count == TRUNCATE { size } else { count.min(size) }
}

/// `strncpy_s`: `avail` is the source length measured up to
/// [`ncopy_limit`].
pub fn ncopy(dst: bool, size: u64, src_avail: Option<u64>, count: u64) -> Outcome {
    if !dst || size == 0 {
        return fail(EINVAL, false);
    }
    let Some(avail) = src_avail else { return fail(EINVAL, true) };
    if count == TRUNCATE {
        return if avail >= size {
            Write { at: 0, n: size - 1, ret: STRUNCATE }
        } else {
            Write { at: 0, n: avail, ret: 0 }
        };
    }
    if avail >= size { fail(ERANGE, true) } else { Write { at: 0, n: avail, ret: 0 } }
}

/// `strcat_s`: `dst_len` is the destination length measured up to `size`
/// (equal to `size` when it is not terminated within it), `src_len` the
/// source length measured up to the room left.
pub fn concat(dst: bool, size: u64, dst_len: u64, src_len: Option<u64>) -> Outcome {
    if !dst || size == 0 {
        return fail(EINVAL, false);
    }
    let Some(n) = src_len else { return fail(EINVAL, true) };
    if dst_len >= size {
        return fail(EINVAL, false);
    }
    if n >= size - dst_len { fail(ERANGE, true) } else { Write { at: dst_len, n, ret: 0 } }
}

/// The room left after `dst_len` units of a `size`-unit buffer.
pub fn room(size: u64, dst_len: u64) -> u64 {
    size.saturating_sub(dst_len)
}

/// How many source units `strncat_s` must measure: the room left after
/// the destination's `dst_len` units, or the count when that is smaller.
pub fn nconcat_limit(size: u64, dst_len: u64, count: u64) -> u64 {
    ncopy_limit(room(size, dst_len), count)
}

/// `strncat_s` and `wcsncat_s` (D796, Learn "strncat_s, ..."): `dst_len`
/// as for [`concat`], `src_avail` the source length measured up to
/// [`nconcat_limit`] (`None` for a NULL source). Learn's table: a NULL or
/// unterminated destination and a NULL source are `EINVAL` with the
/// destination unchanged; Learn's remarks: a zero size is `EINVAL`
/// unchanged (the table's `ERANGE` row disagrees; the remarks and
/// [`concat`] agree), and `D = min(count, strlen(src))` units that leave no
/// room for the terminator clear the destination with `ERANGE`, which
/// Learn's example output shows. `_TRUNCATE` appends what fits and returns
/// `STRUNCATE` when it cut.
pub fn nconcat(dst: bool, size: u64, dst_len: u64, src_avail: Option<u64>, count: u64) -> Outcome {
    if !dst || size == 0 {
        return fail(EINVAL, false);
    }
    let Some(avail) = src_avail else { return fail(EINVAL, false) };
    if dst_len >= size {
        return fail(EINVAL, false);
    }
    let room = size - dst_len;
    if avail < room {
        return Write { at: dst_len, n: avail, ret: 0 };
    }
    if count == TRUNCATE { Write { at: dst_len, n: room - 1, ret: STRUNCATE } } else { fail(ERANGE, true) }
}

/// D204 / Windows run 42213276670: single-wchar APIs replace non-BMP scalars.
pub fn single_wchar(ch: u32) -> u16 {
    if ch > 0xffff { 0xfffd } else { ch as u16 }
}

/// wcstombs_s converts complete sequences into the full byte capacity before
/// appending (or overwriting the final byte with) NUL. This can leave a partial
/// sequence after termination; it does not split a sequence that cannot fit.
pub fn conversion_fits(capacity: u64, stored: u64, bytes: u64) -> bool {
    bytes <= capacity.saturating_sub(stored)
}

/// One step of restartable UTF-8 decoding.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// A complete scalar value, `used` bytes of this call's input.
    Done { ch: u32, used: usize },
    /// All the input was a valid but incomplete prefix; the state holds it.
    Incomplete,
    /// An encoding error; the state is reset.
    Invalid,
}

/// The pending bytes of a restartable UTF-8 conversion: up to three bytes
/// and their count, packed in the low 32 bits and the next 16 of a
/// `mbstate_t` by the DLLs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Pending {
    pub bytes: [u8; 3],
    pub len: u8,
}

impl Pending {
    pub fn pack(self) -> (u32, u16) {
        (u32::from_le_bytes([self.bytes[0], self.bytes[1], self.bytes[2], 0]), u16::from(self.len))
    }
    /// The state from its packed form; an impossible one reads as initial.
    pub fn unpack(word: u32, len: u16) -> Pending {
        let b = word.to_le_bytes();
        if len > 3 { Pending::default() } else { Pending { bytes: [b[0], b[1], b[2]], len: len as u8 } }
    }
}

fn needed(lead: u8) -> Option<usize> {
    match lead {
        0..=0x7f => Some(1),
        0xc2..=0xdf => Some(2),
        0xe0..=0xef => Some(3),
        0xf0..=0xf4 => Some(4),
        _ => None,
    }
}

/// Whether `bytes` (a prefix of one sequence) can still become a valid
/// scalar value: the second byte's range depends on the lead (no overlong
/// forms, surrogates or values above U+10FFFF).
fn valid_prefix(bytes: &[u8]) -> bool {
    let Some(&lead) = bytes.first() else { return true };
    if needed(lead).is_none() {
        return false;
    }
    if let Some(&second) = bytes.get(1) {
        let ok = match lead {
            0xe0 => (0xa0..=0xbf).contains(&second),
            0xed => (0x80..=0x9f).contains(&second),
            0xf0 => (0x90..=0xbf).contains(&second),
            0xf4 => (0x80..=0x8f).contains(&second),
            _ => (0x80..=0xbf).contains(&second),
        };
        if !ok {
            return false;
        }
    }
    bytes.iter().skip(2).all(|b| (0x80..=0xbf).contains(b))
}

/// Feed `input` to the pending state, reading at most one character.
pub fn utf8_step(state: &mut Pending, input: &[u8]) -> Step {
    let mut seq = [0u8; 4];
    let have = usize::from(state.len);
    seq[..have].copy_from_slice(&state.bytes[..have]);
    let mut k = have;
    let mut used = 0;
    loop {
        if k > 0 {
            if !valid_prefix(&seq[..k]) {
                *state = Pending::default();
                return Step::Invalid;
            }
            let need = needed(seq[0]).unwrap_or(1);
            if k == need {
                *state = Pending::default();
                let ch = match core::str::from_utf8(&seq[..k]) {
                    Ok(s) => s.chars().next().map_or(0, u32::from),
                    Err(_) => return Step::Invalid,
                };
                return Step::Done { ch, used };
            }
        }
        let Some(&b) = input.get(used) else { break };
        seq[k] = b;
        k += 1;
        used += 1;
    }
    state.bytes = [seq[0], seq[1], seq[2]];
    state.len = k as u8;
    Step::Incomplete
}

/// `clock`'s result: elapsed counter ticks in 1000ths of a second, or -1
/// when the frequency is unusable or the result does not fit a `clock_t`.
pub fn clock_value(now: i64, start: i64, frequency: i64) -> i32 {
    if frequency <= 0 {
        return -1;
    }
    let ms = (i128::from(now) - i128::from(start)) * 1000 / i128::from(frequency);
    if (0..=i128::from(i32::MAX)).contains(&ms) { ms as i32 } else { -1 }
}

/// `_strlwr_s`, `_wcslwr_s`, `_mbslwr_s` and their `upr` forms (D865,
/// Learn "_strlwr_s, ..."): may the string be changed in place? `len` is
/// its length measured up to `size` units (`size` when it is not
/// terminated within them). Learn: a NULL string, and a size less than the
/// string's length, are `EINVAL`. Inferred: a size of 0 is `EINVAL` too and
/// leaves the buffer alone; an unterminated string is cleared, as the
/// other `_s` functions clear a destination they reject.
pub fn in_place(s: bool, size: u64, len: u64) -> Result<(), Outcome> {
    if !s || size == 0 {
        return Err(fail(EINVAL, false));
    }
    if len >= size {
        return Err(fail(EINVAL, true));
    }
    Ok(())
}

/// What `memcpy_s` and `wmemcpy_s` do (D865, Learn's error table).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MemCopy {
    /// A count of 0: nothing, and 0.
    Nothing,
    /// Copy `count` units.
    Copy,
    /// Report an invalid parameter, return and set `errno`; `zero` clears
    /// the destination's `size` units.
    Fail { errno: i32, zero: bool },
}

/// `memcpy_s(dest, size, src, count)`, `size` and `count` in the same units.
pub fn mem_copy(dst: bool, size: u64, src: bool, count: u64) -> MemCopy {
    if count == 0 {
        MemCopy::Nothing
    } else if !dst {
        MemCopy::Fail { errno: EINVAL, zero: false }
    } else if !src {
        MemCopy::Fail { errno: EINVAL, zero: true }
    } else if size < count {
        MemCopy::Fail { errno: ERANGE, zero: true }
    } else {
        MemCopy::Copy
    }
}

/// The text of `v` in `radix` (2 to 36), a minus sign first when `neg`,
/// lowercase digits, as `_itoa` writes it: its length in `out`.
pub fn int_text(mut v: u64, neg: bool, radix: u32, out: &mut [u8; 66]) -> usize {
    let mut tmp = [0u8; 64];
    let mut n = 0;
    loop {
        let d = (v % u64::from(radix)) as u8;
        tmp[n] = if d < 10 { b'0' + d } else { b'a' + d - 10 };
        n += 1;
        v /= u64::from(radix);
        if v == 0 {
            break;
        }
    }
    let mut k = 0;
    if neg {
        out[0] = b'-';
        k = 1;
    }
    for &c in tmp[..n].iter().rev() {
        out[k] = c;
        k += 1;
    }
    k
}

/// `_itoa_s` and its forms (Learn "_itoa_s, _itow_s functions"): a NULL
/// buffer or a size of 0 is `EINVAL`, the buffer untouched; a radix outside
/// 2 to 36 `EINVAL` and text of `len` units that does not fit with its
/// terminator `ERANGE`, both with an empty string left in the buffer.
pub fn int_text_s(buf: bool, size: u64, radix: i32, len: u64) -> Outcome {
    if !buf || size == 0 {
        fail(EINVAL, false)
    } else if !(2..=36).contains(&radix) {
        fail(EINVAL, true)
    } else if len + 1 > size {
        fail(ERANGE, true)
    } else {
        Write { at: 0, n: len, ret: 0 }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copy_follows_the_error_table() {
        assert_eq!(copy(false, 8, Some(1)), Fail { errno: EINVAL, clear: false });
        assert_eq!(copy(true, 0, Some(1)), Fail { errno: EINVAL, clear: false });
        assert_eq!(copy(true, 8, None), Fail { errno: EINVAL, clear: true });
        assert_eq!(copy(true, 4, Some(4)), Fail { errno: ERANGE, clear: true });
        assert_eq!(copy(true, 4, Some(3)), Write { at: 0, n: 3, ret: 0 });
        assert_eq!(copy(true, 1, Some(0)), Write { at: 0, n: 0, ret: 0 });
    }

    #[test]
    fn ncopy_counts_and_truncates() {
        // "howdy" into 10 units: counts 4, 5, 6 (Learn's example).
        for (count, want) in [(4, 4), (5, 5), (6, 5)] {
            let avail = 5u64.min(ncopy_limit(10, count));
            assert_eq!(ncopy(true, 10, Some(avail), count), Write { at: 0, n: want, ret: 0 });
        }
        // "Hi there!!" (10) with count 10 into 10: too small.
        assert_eq!(ncopy(true, 10, Some(10u64.min(ncopy_limit(10, 10))), 10), Fail { errno: ERANGE, clear: true });
        // _TRUNCATE: cut, or not.
        assert_eq!(ncopy(true, 10, Some(10), TRUNCATE), Write { at: 0, n: 9, ret: STRUNCATE });
        assert_eq!(ncopy(true, 10, Some(6), TRUNCATE), Write { at: 0, n: 6, ret: 0 });
        assert_eq!(ncopy(true, 5, Some(0), 0), Write { at: 0, n: 0, ret: 0 });
        assert_eq!(ncopy(false, 5, Some(1), 1), Fail { errno: EINVAL, clear: false });
        assert_eq!(ncopy(true, 0, Some(1), 1), Fail { errno: EINVAL, clear: false });
        assert_eq!(ncopy(true, 5, None, 1), Fail { errno: EINVAL, clear: true });
        assert_eq!(ncopy_limit(10, TRUNCATE), 10);
        assert_eq!(ncopy_limit(10, 3), 3);
    }

    #[test]
    fn concat_checks_the_destination_first() {
        assert_eq!(concat(true, 16, 5, Some(4)), Write { at: 5, n: 4, ret: 0 });
        assert_eq!(concat(true, 16, 5, Some(11)), Fail { errno: ERANGE, clear: true });
        assert_eq!(concat(true, 16, 5, Some(10)), Write { at: 5, n: 10, ret: 0 });
        assert_eq!(concat(true, 4, 4, Some(0)), Fail { errno: EINVAL, clear: false });
        assert_eq!(concat(true, 4, 0, None), Fail { errno: EINVAL, clear: true });
        assert_eq!(concat(false, 4, 0, Some(0)), Fail { errno: EINVAL, clear: false });
        assert_eq!(concat(true, 0, 0, Some(0)), Fail { errno: EINVAL, clear: false });
        assert_eq!(room(16, 5), 11);
        assert_eq!(room(4, 9), 0);
    }

    #[test]
    fn nconcat_follows_learns_examples() {
        // Learn's 10-unit examples: "hi " + 4, 5 and 6 of "there".
        for (count, want) in [(4, 4), (5, 5), (6, 5)] {
            let avail = 5u64.min(nconcat_limit(10, 3, count));
            assert_eq!(nconcat(true, 10, 3, Some(avail), count), Write { at: 3, n: want, ret: 0 });
        }
        // "hello " + 4 of "there" into 10: no room for the terminator.
        let avail = 5u64.min(nconcat_limit(10, 6, 4));
        assert_eq!(nconcat(true, 10, 6, Some(avail), 4), Fail { errno: ERANGE, clear: true });
        // _TRUNCATE: "hello " + "there" cuts to "hello the"; "!" fits.
        let avail = 5u64.min(nconcat_limit(10, 6, TRUNCATE));
        assert_eq!(nconcat(true, 10, 6, Some(avail), TRUNCATE), Write { at: 6, n: 3, ret: STRUNCATE });
        assert_eq!(nconcat(true, 10, 6, Some(1), TRUNCATE), Write { at: 6, n: 1, ret: 0 });
        // Learn's "12" + 3 of "34567" into 5 units.
        assert_eq!(nconcat(true, 5, 2, Some(3u64.min(nconcat_limit(5, 2, 3))), 3), Fail { errno: ERANGE, clear: true });
        // The table: NULL or unterminated destination, NULL source, size 0.
        assert_eq!(nconcat(false, 10, 0, Some(1), 1), Fail { errno: EINVAL, clear: false });
        assert_eq!(nconcat(true, 4, 4, Some(0), 1), Fail { errno: EINVAL, clear: false });
        assert_eq!(nconcat(true, 10, 0, None, 1), Fail { errno: EINVAL, clear: false });
        assert_eq!(nconcat(true, 0, 0, Some(0), 1), Fail { errno: EINVAL, clear: false });
        // A count of 0 appends nothing.
        assert_eq!(nconcat(true, 4, 3, Some(0), 0), Write { at: 3, n: 0, ret: 0 });
        assert_eq!(nconcat_limit(10, 3, 4), 4);
        assert_eq!(nconcat_limit(10, 3, TRUNCATE), 7);
    }

    #[test]
    fn windows_single_wchar_and_secure_byte_boundaries() {
        // run-42213276670: mbtowc/mbrtowc U+1F600, and A + e-acute + emoji + B.
        assert_eq!(single_wchar(0x1f600), 0xfffd);
        assert_eq!(single_wchar(0x20ac), 0x20ac);
        assert!(conversion_fits(3, 1, 2)); // fills capacity; final A9 overwritten by NUL
        assert!(!conversion_fits(6, 3, 4)); // pair cannot fit: A C3 A9 NUL
        assert!(conversion_fits(12, 3, 4));
        assert!(conversion_fits(12, 7, 1));
    }

    fn feed(state: &mut Pending, bytes: &[u8]) -> Step {
        utf8_step(state, bytes)
    }

    #[test]
    fn utf8_restarts_byte_by_byte() {
        let mut s = Pending::default();
        assert_eq!(feed(&mut s, b"A"), Step::Done { ch: 0x41, used: 1 });
        assert_eq!(feed(&mut s, &[0]), Step::Done { ch: 0, used: 1 });
        // U+20AC (E2 82 AC), one byte at a time.
        assert_eq!(feed(&mut s, &[0xe2]), Step::Incomplete);
        assert_eq!(feed(&mut s, &[0x82]), Step::Incomplete);
        let (w, n) = s.pack();
        let mut s = Pending::unpack(w, n);
        assert_eq!(feed(&mut s, &[0xac, b'x']), Step::Done { ch: 0x20ac, used: 1 });
        assert_eq!(s, Pending::default());
        // Whole at once, and a four-byte character.
        assert_eq!(feed(&mut s, &[0xc3, 0xa9, 0]), Step::Done { ch: 0xe9, used: 2 });
        assert_eq!(feed(&mut s, &[0xf0, 0x9f, 0x98, 0x80]), Step::Done { ch: 0x1f600, used: 4 });
        // Empty input with an initial state is incomplete.
        assert_eq!(feed(&mut s, &[]), Step::Incomplete);
    }

    #[test]
    fn utf8_rejects_invalid_sequences() {
        for bad in [&[0x80][..], &[0xc0, 0x80], &[0xe0, 0x80], &[0xed, 0xa0], &[0xf4, 0x90], &[0xf5], &[0xc3, 0x41]] {
            let mut s = Pending::default();
            assert_eq!(feed(&mut s, bad), Step::Invalid, "{bad:x?}");
            assert_eq!(s, Pending::default());
        }
        assert_eq!(Pending::unpack(0x1234, 9), Pending::default());
    }

    #[test]
    fn clock_scales_and_reports_overflow() {
        assert_eq!(clock_value(1500, 500, 1000), 1000);
        assert_eq!(clock_value(10_000_000, 0, 10_000_000), 1000);
        assert_eq!(clock_value(0, 0, 0), -1);
        assert_eq!(clock_value(i64::MAX, 0, 1000), -1);
        assert_eq!(clock_value(0, 10, 1000), -1);
        assert_eq!(clock_value(i64::from(i32::MAX), 0, 1000), i32::MAX);
    }

    #[test]
    fn in_place_case_checks() {
        assert_eq!(in_place(true, 8, 7), Ok(()));
        assert_eq!(in_place(true, 1, 0), Ok(()));
        assert_eq!(in_place(false, 8, 0), Err(Fail { errno: EINVAL, clear: false }));
        assert_eq!(in_place(true, 0, 0), Err(Fail { errno: EINVAL, clear: false }));
        // Not terminated within the size (Learn's "less than the length").
        assert_eq!(in_place(true, 4, 4), Err(Fail { errno: EINVAL, clear: true }));
    }

    #[test]
    fn mem_copy_follows_the_error_table() {
        assert_eq!(mem_copy(false, 0, false, 0), MemCopy::Nothing);
        assert_eq!(mem_copy(true, 4, true, 0), MemCopy::Nothing);
        assert_eq!(mem_copy(false, 8, true, 4), MemCopy::Fail { errno: EINVAL, zero: false });
        assert_eq!(mem_copy(true, 8, false, 4), MemCopy::Fail { errno: EINVAL, zero: true });
        assert_eq!(mem_copy(true, 3, true, 4), MemCopy::Fail { errno: ERANGE, zero: true });
        assert_eq!(mem_copy(true, 0, true, 1), MemCopy::Fail { errno: ERANGE, zero: true });
        assert_eq!(mem_copy(true, 4, true, 4), MemCopy::Copy);
    }

    fn text(v: u64, neg: bool, radix: u32) -> ([u8; 66], usize) {
        let mut out = [0u8; 66];
        let n = int_text(v, neg, radix, &mut out);
        (out, n)
    }

    #[test]
    fn integer_text() {
        let (o, n) = text(0, false, 10);
        assert_eq!(&o[..n], b"0");
        let (o, n) = text(12345, true, 10);
        assert_eq!(&o[..n], b"-12345");
        let (o, n) = text(255, false, 16);
        assert_eq!(&o[..n], b"ff");
        let (o, n) = text(u64::MAX, false, 2);
        assert_eq!(n, 64);
        assert!(o[..64].iter().all(|&c| c == b'1'));
        let (o, n) = text(1u64 << 63, true, 2);
        assert_eq!(n, 65);
        assert_eq!(o[0], b'-');
        let (o, n) = text(35, false, 36);
        assert_eq!(&o[..n], b"z");
    }

    #[test]
    fn integer_text_s_checks() {
        assert_eq!(int_text_s(false, 8, 10, 1), Fail { errno: EINVAL, clear: false });
        assert_eq!(int_text_s(true, 0, 10, 1), Fail { errno: EINVAL, clear: false });
        assert_eq!(int_text_s(true, 8, 1, 1), Fail { errno: EINVAL, clear: true });
        assert_eq!(int_text_s(true, 8, 37, 1), Fail { errno: EINVAL, clear: true });
        assert_eq!(int_text_s(true, 3, 10, 3), Fail { errno: ERANGE, clear: true });
        assert_eq!(int_text_s(true, 4, 10, 3), Write { at: 0, n: 3, ret: 0 });
        assert_eq!(int_text_s(true, 2, 36, 1), Write { at: 0, n: 1, ret: 0 });
    }
}
