//! Strings, memory and character classes (D107, D889), the cores of both C
//! runtimes' exports.
//!
//! Narrow strings are read as slices after an assembly `strlen`; wide
//! strings unit by unit, because guest buffers may be unaligned. Character
//! classes return the C runtime's table bits (`_UPPER` 0x1, `_LOWER` 0x2,
//! `_DIGIT` 0x4, `_SPACE` 0x8, `_PUNCT` 0x10, `_CONTROL` 0x20, `_BLANK` 0x40,
//! `_HEX` 0x80, alphabetic 0x100) masked by the class asked for. Bytes above
//! 0x7F have no class in the "C" locale; wide characters above 0x7F are
//! classified by Unicode (partial: Windows uses its own NLS tables).

use alloc::vec::Vec;

use crt::errtext::message;
use crt::locale::Locale;
use guest_common::ptr::{self, GuestPtr};

use crate::errno::{self, EINVAL, ERANGE};
use crate::ptr::{cstr, strlen};
use crate::{Crt, heap, invalid};

pub const UPPER: u32 = 0x1;

pub const LOWER: u32 = 0x2;

pub const DIGIT: u32 = 0x4;

pub const SPACE: u32 = 0x8;

pub const PUNCT: u32 = 0x10;

pub const CONTROL: u32 = 0x20;

pub const BLANK: u32 = 0x40;

pub const HEX: u32 = 0x80;

pub const ALPHA: u32 = 0x100 | UPPER | LOWER;

pub use crt::classification::{class, wide_class};

/// The class bits of byte `c` in state `st`'s `LC_CTYPE` locale: bytes
/// above 0x7F have classes only in a code page 1252 locale (r1
/// `locale-os-isalpha-e4` 0 in the OS state's "C").
pub fn narrow(st: impl Crt, c: i32, mask: u32) -> i32 {
    narrow_at(st, crate::locale::state_in(st).get(2), c, mask)
}

/// [`narrow`] in the `LC_CTYPE` locale `ctype` (D895: a `_locale_t`'s).
/// A tab is also blank in a code page 1252 locale (D1402, D1418).
pub fn narrow_at<S: Crt>(_st: S, ctype: Locale, c: i32, mask: u32) -> i32 {
    if (0..0x80).contains(&c) {
        let blank = if c == 0x09 && ctype.codepage() == 1252 { BLANK } else { 0 };
        return ((class(c as u32) | blank) & mask) as i32;
    }
    if (0x80..=0xff).contains(&c) && ctype.codepage() == 1252 {
        let u = rtl::cp1252::to_unicode(c as u8);
        return (wide_class(u32::from(u)) & mask) as i32;
    }
    0
}

pub fn isblank_in(st: impl Crt, c: i32) -> i32 {
    if c == 0x09 { BLANK as i32 } else { narrow(st, c, BLANK) }
}

pub fn isctype_in(st: impl Crt, c: i32, mask: i32) -> i32 {
    isctype_l_in(st, c, mask, 0)
}

pub fn isctype_l_in(st: impl Crt, c: i32, mask: i32, locale: u64) -> i32 {
    narrow_at(st, crate::locale::ctype_of(st, locale), c, mask as u32)
}

/// `_LEADBYTE`: a multibyte lead byte's class bit.
pub const LEADBYTE: u32 = 0x8000;

pub fn isleadbyte_l_in(st: impl Crt, c: i32, locale: u64) -> i32 {
    narrow_at(st, crate::locale::ctype_of(st, locale), c & 0xff, LEADBYTE)
}

pub fn tolower_in(st: impl Crt, c: i32) -> i32 {
    tolower_l_in(st, c, 0)
}

pub fn tolower_l_in(st: impl Crt, c: i32, locale: u64) -> i32 {
    old_eof(st, c, false).unwrap_or_else(|| tolower_at(crate::locale::ctype_of(st, locale), c))
}

/// msvcrt's `tolower` and `toupper` of EOF: byte 0xFF's cases in code page
/// 1252, 255 and 159, also in the "C" locale (D1402).
fn old_eof<S: Crt>(_st: S, c: i32, upper: bool) -> Option<i32> {
    (S::LEGACY_TEXT && c == -1).then(|| case_byte(Locale::Ansi, 0xff, upper))
}

/// `tolower` in the `LC_CTYPE` locale `ctype`.
pub fn tolower_at(ctype: Locale, c: i32) -> i32 {
    if (0x41..=0x5a).contains(&c) { c + 0x20 } else { case_byte(ctype, c, false) }
}

pub fn toupper_in(st: impl Crt, c: i32) -> i32 {
    toupper_l_in(st, c, 0)
}

pub fn toupper_l_in(st: impl Crt, c: i32, locale: u64) -> i32 {
    old_eof(st, c, true).unwrap_or_else(|| toupper_at(crate::locale::ctype_of(st, locale), c))
}

/// `toupper` in the `LC_CTYPE` locale `ctype`.
pub fn toupper_at(ctype: Locale, c: i32) -> i32 {
    if (0x61..=0x7a).contains(&c) { c - 0x20 } else { case_byte(ctype, c, true) }
}

/// A byte above 0x7F maps only in a code page 1252 locale (r1
/// `locale-os-toupper-e4` 228 in the OS state's "C").
pub fn case_byte(ctype: Locale, c: i32, upper: bool) -> i32 {
    if !(128..=255).contains(&c) || ctype.codepage() != 1252 {
        return c;
    }
    let u = rtl::cp1252::to_unicode(c as u8);
    let mapped = wide_case_at(ctype, u, upper);
    rtl::cp1252::from_unicode(mapped).map(i32::from).unwrap_or(c)
}

pub fn iswctype_in<S: Crt>(_st: S, c: u16, mask: u16) -> i32 {
    if c == 0xffff { 0 } else { (S::wide_class(u32::from(c)) & u32::from(mask)) as i32 }
}

pub fn towlower_in(st: impl Crt, c: u16) -> u16 {
    wide_case(st, c, false)
}

pub fn towupper_in(st: impl Crt, c: u16) -> u16 {
    wide_case(st, c, true)
}

pub fn towlower_l_in(st: impl Crt, c: u16, locale: u64) -> u16 {
    wide_case_in(st, crate::locale::ctype_of(st, locale), c, false)
}

pub fn towupper_l_in(st: impl Crt, c: u16, locale: u64) -> u16 {
    wide_case_in(st, crate::locale::ctype_of(st, locale), c, true)
}

/// The wide case mapping in state `st`'s `LC_CTYPE` locale (D889).
pub fn wide_case(st: impl Crt, c: u16, upper: bool) -> u16 {
    wide_case_in(st, crate::locale::state_in(st).get(2), c, upper)
}

/// [`wide_case_at`], or in msvcrt what `towupper` and `towlower` do there: a
/// letter below U+0100 maps as the byte it is in the locale's code page, so
/// that U+00FF becomes U+009F; U+0131 and U+017F have no upper case (D1402).
fn wide_case_in<S: Crt>(_st: S, ctype: Locale, c: u16, upper: bool) -> u16 {
    if S::LEGACY_TEXT && upper && matches!(c, 0x131 | 0x17f) {
        return c;
    }
    if !S::LEGACY_TEXT || ctype.codepage() != 1252 || !(0x80..0x100).contains(&c) {
        return wide_case_at(ctype, c, upper);
    }
    let from = if upper { LOWER } else { UPPER };
    if S::wide_class(c.into()) & from == 0 { c } else { case_byte(ctype, c.into(), upper) as u16 }
}

/// The wide case mapping in the `LC_CTYPE` locale `ctype` (D889, D895): in
/// "C" only A to Z and a to z map (r1 `locale-c-towlower-c4` and
/// `locale-c-o-towlower-c4` 196; `towupper` and the units above U+00FF
/// inferred from them); in the other locales the Unicode simple mapping
/// (partial: Windows uses its own NLS tables).
pub fn wide_case_at(ctype: Locale, c: u16, upper: bool) -> u16 {
    if ctype == Locale::C {
        return match c {
            0x41..=0x5a if !upper => c + 0x20,
            0x61..=0x7a if upper => c - 0x20,
            _ => c,
        };
    }
    let Some(ch) = char::from_u32(u32::from(c)).filter(|_| c != 0xffff) else { return c };
    let pair = if upper {
        let mut m = ch.to_uppercase();
        (m.next(), m.next())
    } else {
        let mut m = ch.to_lowercase();
        (m.next(), m.next())
    };
    match pair {
        (Some(x), None) if (x as u32) < 0x10000 => x as u32 as u16,
        _ => c,
    }
}

pub fn sign(o: core::cmp::Ordering) -> i32 {
    o as i32
}

/// The string at `addr`, at most `n` bytes.
pub fn bounded<'a>(addr: u64, n: u64) -> &'a [u8] {
    if n == 0 {
        return &[];
    }
    let s = GuestPtr::<u8>::new(addr);
    let mut len = 0u64;
    while len < n && s.add(len as usize).read() != 0 {
        len += 1;
    }
    ptr::bytes(addr, len as usize)
}

/// `a` and `b` without their case, in `st`'s locale or the `_locale_t`'s: the
/// difference of the first two bytes whose `tolower` differs. In the "C" locale
/// the 32-bit runtimes give only its sign: msvcrt always (D1402), ucrtbase in
/// the functions with a count, `counted` (D1418).
pub fn fold_in<S: Crt>(st: S, a: &[u8], b: &[u8], counted: bool, locale: u64) -> i32 {
    let ctype = crate::locale::ctype_of(st, locale);
    let lower = |c: u8| tolower_at(ctype, c.into());
    let i = a.iter().zip(b).position(|(&x, &y)| x != y && lower(x) != lower(y)).unwrap_or(a.len().min(b.len()));
    let at = |s: &[u8]| lower(s.get(i).copied().unwrap_or(0));
    let d = at(a) - at(b);
    let sign_only = cfg!(target_arch = "x86") && ctype == Locale::C && (S::LEGACY_TEXT || counted);
    if sign_only { d.signum() } else { d }
}

/// [`fold_in`] of the wide strings `a` and `b`, at most `n` units: always the
/// difference (of ucrtbase inferred from its narrow functions).
fn wide_fold_in(st: impl Crt, a: u64, b: u64, n: u64, locale: u64) -> i32 {
    let ctype = crate::locale::ctype_of(st, locale);
    let at = |s: u64, i: usize| i32::from(wide_case_in(st, ctype, GuestPtr::<u16>::new(s).add(i).read(), false));
    for i in 0..n as usize {
        let (x, y) = (at(a, i), at(b, i));
        if x != y || x == 0 {
            return x - y;
        }
    }
    0
}

/// The `LC_COLLATE` locale if it has an order of its own, as the English one
/// has in both runtimes (r1 and run 52106714478: `strcoll("ab", "AE")` is -1;
/// D1402, D1418).
fn collates(st: impl Crt, locale: u64) -> Option<Locale> {
    Some(crate::locale::locale_of(st, locale).get(1)).filter(|&l| l != Locale::C)
}

/// `CompareString`'s flags for it: `SORT_STRINGSORT` (inferred), and
/// `NORM_IGNORECASE`.
fn collation_flags(ignore_case: bool) -> u32 {
    0x1000 | u32::from(ignore_case)
}

/// `strcoll`'s and `_stricoll`'s order of `a` and `b`, and that of the
/// functions with a count. In the "C" locale it is that of the functions that
/// know no locale, and the 32-bit msvcrt's `_strncoll` gives the difference
/// (run 52106714478).
fn collate<S: Crt>(st: S, a: &[u8], b: &[u8], ignore_case: bool, counted: bool, locale: u64) -> i32 {
    match collates(st, locale) {
        Some(page) => {
            let flags = collation_flags(ignore_case);
            if page.codepage() == 65001 {
                let units = |s: &[u8]| alloc::string::String::from_utf8_lossy(s).encode_utf16().collect::<Vec<u16>>();
                let (a, b) = (units(a), units(b));
                return sign(crt::collation::compare(|i| a[i], a.len(), |i| b[i], b.len(), flags));
            }
            let at = |s: &[u8], i: usize| rtl::cp1252::to_unicode(s[i]);
            sign(crt::collation::compare(|i| at(a, i), a.len(), |i| at(b, i), b.len(), flags))
        }
        None if ignore_case => fold_in(st, a, b, counted, locale),
        None if cfg!(target_arch = "x86") && S::LEGACY_TEXT && counted => {
            let i = a.iter().zip(b).position(|(x, y)| x != y).unwrap_or(a.len().min(b.len()));
            let at = |s: &[u8]| i32::from(s.get(i).copied().unwrap_or(0));
            at(a) - at(b)
        }
        None => sign(a.cmp(b)),
    }
}

/// [`collate`] of wide strings, at most `n` units.
fn wide_collate(st: impl Crt, a: u64, b: u64, n: u64, ignore_case: bool, locale: u64) -> i32 {
    if collates(st, locale).is_some() {
        let at = |s: u64, i: usize| GuestPtr::<u16>::new(s).add(i).read();
        let (la, lb) = (wbounded(a, n) as usize, wbounded(b, n) as usize);
        let flags = collation_flags(ignore_case);
        return sign(crt::collation::compare(|i| at(a, i), la, |i| at(b, i), lb, flags));
    }
    if ignore_case { wide_fold_in(st, a, b, n, locale) } else { wcmp(a, b, n) }
}

/// `_NLSCMPERROR`.
pub const NLSCMPERROR: i32 = i32::MAX;

pub fn stricmp_in(st: impl Crt, a: u64, b: u64) -> i32 {
    stricmp_l_in(st, a, b, 0)
}

pub fn stricmp_l_in(st: impl Crt, a: u64, b: u64, locale: u64) -> i32 {
    if a == 0 || b == 0 {
        return invalid::fail_in(st, NLSCMPERROR);
    }
    fold_in(st, cstr(a), cstr(b), false, locale)
}

pub fn strnicmp_in(st: impl Crt, a: u64, b: u64, n: u64) -> i32 {
    strnicmp_l_in(st, a, b, n, 0)
}

pub fn strnicmp_l_in(st: impl Crt, a: u64, b: u64, n: u64, locale: u64) -> i32 {
    if n == 0 {
        return 0;
    }
    if a == 0 || b == 0 {
        return invalid::fail_in(st, NLSCMPERROR);
    }
    fold_in(st, bounded(a, n), bounded(b, n), true, locale)
}

pub fn memicmp_in(st: impl Crt, a: u64, b: u64, n: u64) -> i32 {
    memicmp_l_in(st, a, b, n, 0)
}

pub fn memicmp_l_in(st: impl Crt, a: u64, b: u64, n: u64, locale: u64) -> i32 {
    if n == 0 {
        return 0;
    }
    if a == 0 || b == 0 {
        return invalid::fail_in(st, NLSCMPERROR);
    }
    fold_in(st, ptr::bytes(a, n as usize), ptr::bytes(b, n as usize), true, locale)
}

pub fn set_of(addr: u64) -> [bool; 256] {
    let mut set = [false; 256];
    for &b in cstr(addr) {
        set[usize::from(b)] = true;
    }
    set
}

/// `_strlwr`/`_strupr` (D435): each byte through the locale's `tolower` or
/// `toupper` (ASCII in the "C" locale, cp1252's letters in a 1252
/// locale). A NULL string is an invalid parameter: NULL and `EINVAL`.
/// The `_l` forms (D895) map in the `_locale_t`'s `LC_CTYPE` locale, or the
/// calling state's for NULL; the plain functions are them with NULL.
pub fn map_case_in_place(st: impl Crt, s: u64, upper: bool, locale: u64) -> u64 {
    if s == 0 {
        return invalid::fail_in(st, 0);
    }
    let ctype = crate::locale::ctype_of(st, locale);
    let mut p = s;
    loop {
        let c = ptr::read_u8(p);
        if c == 0 {
            return s;
        }
        let m = if upper { toupper_at(ctype, i32::from(c)) } else { tolower_at(ctype, i32::from(c)) };
        if m != i32::from(c) {
            ptr::write_u8(p, m as u8);
        }
        p += 1;
    }
}

pub fn strlwr_in(st: impl Crt, s: u64) -> u64 {
    strlwr_l_in(st, s, 0)
}

pub fn strlwr_l_in(st: impl Crt, s: u64, locale: u64) -> u64 {
    map_case_in_place(st, s, false, locale)
}

pub fn strupr_in(st: impl Crt, s: u64) -> u64 {
    strupr_l_in(st, s, 0)
}

pub fn strupr_l_in(st: impl Crt, s: u64, locale: u64) -> u64 {
    map_case_in_place(st, s, true, locale)
}

/// `_strlwr_s` and `_strupr_s` (D894): `_wcslwr_s`'s checks
/// (`crt::secure::in_place`: a NULL string or a size of 0 `EINVAL`, a string
/// not terminated within its size `EINVAL` and emptied, each with the
/// handler), then each byte as `_strlwr`/`_strupr` maps it in the state's
/// locale.
pub fn narrow_case_s(st: impl Crt, s: u64, size: u64, upper: bool, locale: u64) -> i32 {
    let len = if s != 0 && size != 0 { bounded(s, size).len() as u64 } else { 0 };
    if let Err(crt::secure::Outcome::Fail { errno: e, clear }) = crt::secure::in_place(s != 0, size, len) {
        if clear {
            ptr::write_u8(s, 0);
        }
        return invalid::fail_in(st, e);
    }
    map_case_in_place(st, s, upper, locale);
    0
}

pub fn strlwr_s_in(st: impl Crt, s: u64, size: u64) -> i32 {
    strlwr_s_l_in(st, s, size, 0)
}

pub fn strlwr_s_l_in(st: impl Crt, s: u64, size: u64, locale: u64) -> i32 {
    narrow_case_s(st, s, size, false, locale)
}

pub fn strupr_s_in(st: impl Crt, s: u64, size: u64) -> i32 {
    strupr_s_l_in(st, s, size, 0)
}

pub fn strupr_s_l_in(st: impl Crt, s: u64, size: u64, locale: u64) -> i32 {
    narrow_case_s(st, s, size, true, locale)
}

pub fn wcsupr_in(st: impl Crt, s: u64) -> u64 {
    wide_case_in_place(st, s, true, 0)
}

pub fn wcsupr_l_in(st: impl Crt, s: u64, locale: u64) -> u64 {
    wide_case_in_place(st, s, true, locale)
}

/// `_wcsupr` and `_wcslwr` (D796, D894) and their `_l` forms (D895): each
/// unit through the `towupper` or `towlower` of the `_locale_t`'s
/// `LC_CTYPE` locale (the calling state's for NULL), in place.
pub fn wide_case_in_place(st: impl Crt, s: u64, upper: bool, locale: u64) -> u64 {
    if s == 0 {
        return invalid::fail_in(st, 0);
    }
    let ctype = crate::locale::ctype_of(st, locale);
    let p = GuestPtr::<u16>::new(s);
    let mut i = 0usize;
    loop {
        let c = p.add(i).read();
        if c == 0 {
            return s;
        }
        let u = wide_case_at(ctype, c, upper);
        if u != c {
            p.add(i).write(u);
        }
        i += 1;
    }
}

pub fn strdup_in(st: impl Crt, s: u64) -> u64 {
    if s == 0 {
        return 0;
    }
    let n = strlen(s) as u64 + 1;
    let p = heap::alloc_in(st, n, false);
    if p != 0 {
        ptr::copy(p, s, n);
    }
    p
}

/// `strtok`'s scan from `s` (or the saved position at `ctx`).
pub fn tok(s: u64, delim: u64, ctx: u64) -> u64 {
    let set = set_of(delim);
    let mut p = if s != 0 { s } else { ptr::read_ptr(ctx) };
    if p == 0 {
        return 0;
    }
    while ptr::read_u8(p) != 0 && set[usize::from(ptr::read_u8(p))] {
        p += 1;
    }
    if ptr::read_u8(p) == 0 {
        ptr::write_ptr(ctx, 0);
        return 0;
    }
    let start = p;
    while ptr::read_u8(p) != 0 && !set[usize::from(ptr::read_u8(p))] {
        p += 1;
    }
    if ptr::read_u8(p) != 0 {
        ptr::write_u8(p, 0);
        p += 1;
    }
    ptr::write_ptr(ctx, p);
    start
}

pub fn strtok_in(st: impl Crt, s: u64, delim: u64) -> u64 {
    if delim == 0 {
        return invalid::fail_in(st, 0);
    }
    tok(s, delim, st.strtok_slot())
}

pub fn strtok_s_in(st: impl Crt, s: u64, delim: u64, context: u64) -> u64 {
    if delim == 0 || context == 0 || (s == 0 && ptr::read_ptr(context) == 0) {
        return invalid::fail_in(st, 0);
    }
    tok(s, delim, context)
}

pub fn strerror_s_in(st: impl Crt, buffer: u64, size: u64, errnum: i32) -> i32 {
    if buffer == 0 || size == 0 {
        return invalid::fail_in(st, EINVAL);
    }
    let m = message(errnum);
    let k = (m.len() as u64 - 1).min(size - 1);
    ptr::copy(buffer, m.as_ptr() as u64, k);
    GuestPtr::<u8>::new(buffer).add(k as usize).write(0);
    if k < m.len() as u64 - 1 { ERANGE } else { 0 }
}

/// The longest prefix Learn allows `_strerror` ("at most 94 characters");
/// a longer one is cut there (inferred).
pub const PREFIX_MAX: usize = 94;

/// The units of the `_strerror` texts' buffers.
pub const ERROR_TEXT: usize = 136;

/// "prefix: message\n" (Learn "_strerror, _wcserror, ..."), or "message\n"
/// for a NULL prefix, or the bare message when `newline` is false (the
/// `_wcserror` forms): the units, at most `ERROR_TEXT - 1`, and how many.
/// The prefix is read in `unit`-byte units.
pub fn error_text(prefix: u64, unit: u64, e: i32, newline: bool) -> ([u16; ERROR_TEXT], usize) {
    let mut out = [0u16; ERROR_TEXT];
    let mut n = 0;
    if prefix != 0 {
        let at = |i: usize| {
            if unit == 2 {
                GuestPtr::<u16>::new(prefix).add(i).read()
            } else {
                u16::from(GuestPtr::<u8>::new(prefix).add(i).read())
            }
        };
        while n < PREFIX_MAX && at(n) != 0 {
            out[n] = at(n);
            n += 1;
        }
        out[n] = u16::from(b':');
        out[n + 1] = u16::from(b' ');
        n += 2;
    }
    let m = message(e);
    for &b in &m[..m.len() - 1] {
        out[n] = u16::from(b);
        n += 1;
    }
    if newline {
        out[n] = u16::from(b'\n');
        n += 1;
    }
    (out, n)
}

/// Store `text` at `dst` in `unit`-byte units, terminated.
pub fn put_units(dst: u64, text: &[u16], unit: u64) {
    for (i, &u) in text.iter().chain(core::iter::once(&0)).enumerate() {
        if unit == 2 {
            GuestPtr::<u16>::new(dst).add(i).write(u);
        } else {
            GuestPtr::<u8>::new(dst).add(i).write(u as u8);
        }
    }
}

pub fn strerror_prefixed_in(st: impl Crt, prefix: u64) -> u64 {
    let (text, n) = error_text(prefix, 1, errno::get_in(st), true);
    let buf = st.strerror_buf();
    put_units(buf, &text[..n], 1);
    buf
}

/// Copy `text` into the caller's `size`-unit buffer, cut to fit: `strerror_s`'s
/// rules (a NULL buffer or a size of 0 an invalid parameter, `EINVAL`; a cut
/// text `ERANGE` without the handler, as `strerror_s` here).
pub fn error_text_s(st: impl Crt, buffer: u64, size: u64, text: &[u16], unit: u64) -> i32 {
    if buffer == 0 || size == 0 {
        return invalid::fail_in(st, EINVAL);
    }
    let k = (text.len() as u64).min(size - 1) as usize;
    put_units(buffer, &text[..k], unit);
    if k < text.len() { ERANGE } else { 0 }
}

/// `_strerror_s`. msvcrt's text has no newline, and it leaves the prefix out
/// when the buffer has no room for all of it (r1: 8 bytes for "open: No such
/// file or directory" get "No such"; that the limit is the whole text is
/// inferred; D1402).
pub fn strerror_prefixed_s_in<S: Crt>(st: S, buffer: u64, size: u64, prefix: u64) -> i32 {
    if S::LEGACY_TEXT {
        let e = errno::get_in(st);
        let (mut text, mut n) = error_text(prefix, 1, e, false);
        if n as u64 >= size {
            (text, n) = error_text(0, 1, e, false);
        }
        return error_text_s(st, buffer, size, &text[..n], 1);
    }
    let (text, n) = error_text(prefix, 1, errno::get_in(st), true);
    error_text_s(st, buffer, size, &text[..n], 1)
}

pub fn wcserror_in(st: impl Crt, errnum: i32) -> u64 {
    let (text, n) = error_text(0, 2, errnum, false);
    let buf = st.wcserror_buf();
    put_units(buf, &text[..n], 2);
    buf
}

pub fn wcserror_prefixed_in(st: impl Crt, prefix: u64) -> u64 {
    let (text, n) = error_text(prefix, 2, errno::get_in(st), true);
    let buf = st.wcserror_buf();
    put_units(buf, &text[..n], 2);
    buf
}

/// `__wcserror_s`. msvcrt's text has no newline (native run 52106714478, D1418),
/// as `_strerror_s`'s has none.
pub fn wcserror_prefixed_s_in<S: Crt>(st: S, buffer: u64, size: u64, prefix: u64) -> i32 {
    let (text, n) = error_text(prefix, 2, errno::get_in(st), !S::LEGACY_TEXT);
    error_text_s(st, buffer, size, &text[..n], 2)
}

pub fn wcserror_s_in(st: impl Crt, buffer: u64, size: u64, errnum: i32) -> i32 {
    let (text, n) = error_text(0, 2, errnum, false);
    error_text_s(st, buffer, size, &text[..n], 2)
}

pub fn wlen(s: u64) -> u64 {
    ptr::wcslen(s) as u64
}

pub fn wbounded(s: u64, n: u64) -> u64 {
    let mut k = 0;
    while k < n && GuestPtr::<u16>::new(s).add(k as usize).read() != 0 {
        k += 1;
    }
    k
}

/// The order of the units of the wide strings `a` and `b`, at most `n`.
pub fn wcmp(a: u64, b: u64, n: u64) -> i32 {
    let (a, b) = (GuestPtr::<u16>::new(a), GuestPtr::<u16>::new(b));
    for i in 0..n as usize {
        let (x, y) = (a.add(i).read(), b.add(i).read());
        if x != y {
            return if x < y { -1 } else { 1 };
        }
        if x == 0 {
            return 0;
        }
    }
    0
}

pub fn wcsicmp_in(st: impl Crt, a: u64, b: u64) -> i32 {
    wcsicmp_l_in(st, a, b, 0)
}

pub fn wcsicmp_l_in(st: impl Crt, a: u64, b: u64, locale: u64) -> i32 {
    if a == 0 || b == 0 {
        return invalid::fail_in(st, NLSCMPERROR);
    }
    wide_fold_in(st, a, b, u64::MAX, locale)
}

pub fn wcsnicmp_in(st: impl Crt, a: u64, b: u64, n: u64) -> i32 {
    wcsnicmp_l_in(st, a, b, n, 0)
}

pub fn wcsnicmp_l_in(st: impl Crt, a: u64, b: u64, n: u64, locale: u64) -> i32 {
    if n == 0 {
        return 0;
    }
    if a == 0 || b == 0 {
        return invalid::fail_in(st, NLSCMPERROR);
    }
    wide_fold_in(st, a, b, n, locale)
}

/// Whether unit `c` is one of the units of the wide string `set`.
pub fn in_wide_set(set: u64, c: u16) -> bool {
    let p = GuestPtr::<u16>::new(set);
    let mut i = 0usize;
    loop {
        match p.add(i).read() {
            0 => return false,
            d if d == c => return true,
            _ => i += 1,
        }
    }
}

/// The index of the first unit of `s` for which `stop` holds, or of its
/// terminator.
pub fn wide_scan(s: u64, stop: impl Fn(u16) -> bool) -> u64 {
    let p = GuestPtr::<u16>::new(s);
    let mut i = 0usize;
    loop {
        let c = p.add(i).read();
        if c == 0 || stop(c) {
            return i as u64;
        }
        i += 1;
    }
}

/// A bounded collation's checks: `Some(result)` when they decide it.
pub fn bounded_checks(st: impl Crt, a: u64, b: u64, n: u64) -> Option<i32> {
    if n == 0 {
        return Some(0);
    }
    if a == 0 || b == 0 || n > i32::MAX as u64 {
        return Some(invalid::fail_in(st, NLSCMPERROR));
    }
    None
}

pub fn strncoll_in(st: impl Crt, a: u64, b: u64, n: u64) -> i32 {
    strncoll_l_in(st, a, b, n, 0)
}

pub fn strncoll_l_in(st: impl Crt, a: u64, b: u64, n: u64, locale: u64) -> i32 {
    bounded_checks(st, a, b, n).unwrap_or_else(|| collate(st, bounded(a, n), bounded(b, n), false, true, locale))
}

pub fn strnicoll_in(st: impl Crt, a: u64, b: u64, n: u64) -> i32 {
    strnicoll_l_in(st, a, b, n, 0)
}

pub fn strnicoll_l_in(st: impl Crt, a: u64, b: u64, n: u64, locale: u64) -> i32 {
    bounded_checks(st, a, b, n).unwrap_or_else(|| collate(st, bounded(a, n), bounded(b, n), true, true, locale))
}

pub fn wcsncoll_in(st: impl Crt, a: u64, b: u64, n: u64) -> i32 {
    wcsncoll_l_in(st, a, b, n, 0)
}

pub fn wcsncoll_l_in(st: impl Crt, a: u64, b: u64, n: u64, locale: u64) -> i32 {
    bounded_checks(st, a, b, n).unwrap_or_else(|| wide_collate(st, a, b, n, false, locale))
}

pub fn wcsnicoll_in(st: impl Crt, a: u64, b: u64, n: u64) -> i32 {
    wcsnicoll_l_in(st, a, b, n, 0)
}

pub fn wcsnicoll_l_in(st: impl Crt, a: u64, b: u64, n: u64, locale: u64) -> i32 {
    bounded_checks(st, a, b, n).unwrap_or_else(|| wide_collate(st, a, b, n, true, locale))
}

pub fn stricoll_in(st: impl Crt, a: u64, b: u64) -> i32 {
    stricoll_l_in(st, a, b, 0)
}

/// `_stricoll`.
pub fn stricoll_l_in(st: impl Crt, a: u64, b: u64, locale: u64) -> i32 {
    if a == 0 || b == 0 {
        return invalid::fail_in(st, NLSCMPERROR);
    }
    collate(st, cstr(a), cstr(b), true, false, locale)
}

pub fn wcsicoll_in(st: impl Crt, a: u64, b: u64) -> i32 {
    wcsicoll_l_in(st, a, b, 0)
}

/// `_wcsicoll`.
pub fn wcsicoll_l_in(st: impl Crt, a: u64, b: u64, locale: u64) -> i32 {
    if a == 0 || b == 0 {
        return invalid::fail_in(st, NLSCMPERROR);
    }
    wide_collate(st, a, b, u64::MAX, true, locale)
}

pub fn wcslwr_in(st: impl Crt, s: u64) -> u64 {
    wide_case_in_place(st, s, false, 0)
}

pub fn wcslwr_l_in(st: impl Crt, s: u64, locale: u64) -> u64 {
    wide_case_in_place(st, s, false, locale)
}

/// Set the first `count` units (at most the length) of the `unit`-byte
/// string at `s` to `c`.
pub fn set_units(s: u64, c: u16, count: u64, unit: u64) {
    let mut i = 0u64;
    while i < count {
        if unit == 2 {
            let p = GuestPtr::<u16>::new(s).add(i as usize);
            if p.read() == 0 {
                return;
            }
            p.write(c);
        } else {
            let p = GuestPtr::<u8>::new(s).add(i as usize);
            if p.read() == 0 {
                return;
            }
            p.write(c as u8);
        }
        i += 1;
    }
}

pub fn wcsset_in(st: impl Crt, s: u64, c: u16) -> u64 {
    if s == 0 {
        return invalid::fail_in(st, 0);
    }
    set_units(s, c, u64::MAX, 2);
    s
}

pub fn wcsnset_in(st: impl Crt, s: u64, c: u16, count: u64) -> u64 {
    if s == 0 {
        return invalid::fail_in(st, 0);
    }
    set_units(s, c, count, 2);
    s
}

/// `_strset` (every byte, `count` the largest) and `_strnset` (D1271).
pub fn strset(st: impl Crt, s: u64, c: i32, count: u64) -> u64 {
    if s == 0 {
        return invalid::fail_in(st, 0);
    }
    set_units(s, (c as u8).into(), count, 1);
    s
}

/// The `_s` forms' checks, then [`set_units`].
pub fn set_s(st: impl Crt, s: u64, size: u64, c: u16, count: u64, unit: u64) -> i32 {
    let mut len = 0u64;
    if s != 0 && size != 0 {
        while len < size {
            let u = if unit == 2 {
                GuestPtr::<u16>::new(s).add(len as usize).read()
            } else {
                u16::from(GuestPtr::<u8>::new(s).add(len as usize).read())
            };
            if u == 0 {
                break;
            }
            len += 1;
        }
    }
    if let Err(crt::secure::Outcome::Fail { errno: e, clear }) = crt::secure::in_place(s != 0, size, len) {
        if clear {
            if unit == 2 { ptr::write_u16(s, 0) } else { ptr::write_u8(s, 0) }
        }
        return invalid::fail_in(st, e);
    }
    set_units(s, c, count, unit);
    0
}

pub fn strset_s_in(st: impl Crt, s: u64, size: u64, c: i32) -> i32 {
    set_s(st, s, size, u16::from(c as u8), u64::MAX, 1)
}

pub fn strnset_s_in(st: impl Crt, s: u64, size: u64, c: i32, count: u64) -> i32 {
    set_s(st, s, size, u16::from(c as u8), count, 1)
}

pub fn wcsset_s_in(st: impl Crt, s: u64, size: u64, c: u16) -> i32 {
    set_s(st, s, size, c, u64::MAX, 2)
}

pub fn wcsnset_s_in(st: impl Crt, s: u64, size: u64, c: u16, count: u64) -> i32 {
    set_s(st, s, size, c, count, 2)
}

pub fn swab_in(st: impl Crt, src: u64, dst: u64, n: i32) {
    if src == 0 || dst == 0 || n < 0 {
        invalid::fail_in(st, ());
        return;
    }
    let (from, to) = (GuestPtr::<u8>::new(src), GuestPtr::<u8>::new(dst));
    let mut i = 0usize;
    while i + 1 < n as usize {
        let (a, b) = (from.add(i).read(), from.add(i + 1).read());
        to.add(i).write(b);
        to.add(i + 1).write(a);
        i += 2;
    }
}

pub fn wcsdup_in(st: impl Crt, s: u64) -> u64 {
    if s == 0 {
        return 0;
    }
    let n = 2 * (wlen(s) + 1);
    let p = heap::alloc_in(st, n, false);
    if p != 0 {
        ptr::copy(p, s, n);
    }
    p
}

pub fn wcscoll_in(st: impl Crt, a: u64, b: u64) -> i32 {
    wcscoll_l_in(st, a, b, 0)
}

pub fn wcscoll_l_in(st: impl Crt, a: u64, b: u64, locale: u64) -> i32 {
    if a == 0 || b == 0 {
        return invalid::fail_in(st, NLSCMPERROR);
    }
    wide_collate(st, a, b, u64::MAX, false, locale)
}

pub fn wcsxfrm_l_in(st: impl Crt, dst: u64, src: u64, count: u64, locale: u64) -> u64 {
    if src == 0 || (dst == 0 && count != 0) {
        return invalid::fail_in(st, i32::MAX as u64);
    }
    let n = wlen(src) as usize;
    // Both ANSI and UTF-8 are English-US; inspect LC_COLLATE, not LC_CTYPE.
    let english = crate::locale::locale_of(st, locale).get(1) != Locale::C;
    crt::windows_collation::transform(
        |i| GuestPtr::<u16>::new(src).add(i).read(),
        n,
        english,
        count as usize,
        |i, w| GuestPtr::<u16>::new(dst).add(i).write(w),
    ) as u64
}

pub fn strcoll_in(st: impl Crt, a: u64, b: u64) -> i32 {
    strcoll_l_in(st, a, b, 0)
}

pub fn strcoll_l_in(st: impl Crt, a: u64, b: u64, locale: u64) -> i32 {
    if a == 0 || b == 0 {
        return invalid::fail_in(st, NLSCMPERROR);
    }
    collate(st, cstr(a), cstr(b), false, false, locale)
}

pub fn strxfrm_in(st: impl Crt, dst: u64, src: u64, count: u64) -> u64 {
    if src == 0 || (dst == 0 && count != 0) || count > i32::MAX as u64 {
        return invalid::fail_in(st, i32::MAX as u64);
    }
    let n = strlen(src) as u64;
    if count > n {
        ptr::copy(dst, src, n + 1);
    }
    n
}

// ------------------------------------------------ functions without a state

/// `strncat`: at most `n` bytes of `src` and a NUL after `dst`'s.
pub fn strncat(dst: u64, src: u64, n: u64) -> u64 {
    let end = dst + strlen(dst) as u64;
    let k = bounded(src, n).len() as u64;
    ptr::copy(end, src, k);
    GuestPtr::<u8>::new(end).add(k as usize).write(0);
    dst
}

/// `_strrev` (D435): the bytes reversed in place. It does not validate `s` (a
/// NULL string is an access violation; Learn names parameter validation for
/// `_mbsrev` only).
pub fn strrev(s: u64) -> u64 {
    let p = GuestPtr::<u8>::new(s);
    let (mut i, mut j) = (0, strlen(s));
    while i + 1 < j {
        j -= 1;
        let (a, b) = (p.add(i).read(), p.add(j).read());
        p.add(i).write(b);
        p.add(j).write(a);
        i += 1;
    }
    s
}

/// `_wcsrev` (D865): the units reversed in place, the terminator kept; no
/// parameter validation (Learn, as `_strrev`).
pub fn wcsrev(s: u64) -> u64 {
    let p = GuestPtr::<u16>::new(s);
    let (mut i, mut j) = (0usize, wlen(s) as usize);
    while i + 1 < j {
        j -= 1;
        let (a, b) = (p.add(i).read(), p.add(j).read());
        p.add(i).write(b);
        p.add(j).write(a);
        i += 1;
    }
    s
}

/// `wcscat`.
pub fn wcscat(dst: u64, src: u64) -> u64 {
    ptr::copy(dst + 2 * wlen(dst), src, 2 * (wlen(src) + 1));
    dst
}

/// `wcsncpy`: pads with NULs up to `n` units.
pub fn wcsncpy(dst: u64, src: u64, n: u64) -> u64 {
    let k = wbounded(src, n);
    ptr::copy(dst, src, 2 * k);
    ptr::fill(dst + 2 * k, 2 * (n - k), 0);
    dst
}

/// `wcsncat` (D1271): at most `count` units and a NUL after `dst`'s.
pub fn wcsncat(dst: u64, src: u64, count: u64) -> u64 {
    let n = wbounded(src, count);
    let end = dst + 2 * wlen(dst);
    ptr::copy(end, src, 2 * n);
    GuestPtr::<u16>::new(end).add(n as usize).write(0);
    dst
}

/// `wcschr`: the terminator counts.
pub fn wcschr(s: u64, c: u16) -> u64 {
    let mut p = s;
    loop {
        let u = ptr::read_u16(p);
        if u == c {
            return p;
        }
        if u == 0 {
            return 0;
        }
        p += 2;
    }
}

/// `wcsrchr`: the terminator counts.
pub fn wcsrchr(s: u64, c: u16) -> u64 {
    (0..=wlen(s)).rev().map(|i| s + 2 * i).find(|&p| ptr::read_u16(p) == c).unwrap_or(0)
}

/// `wcsspn` (D865): no parameter validation (Learn).
pub fn wcsspn(s: u64, set: u64) -> u64 {
    wide_scan(s, |c| !in_wide_set(set, c))
}

/// `wcscspn` (D865): no parameter validation (Learn).
pub fn wcscspn(s: u64, set: u64) -> u64 {
    wide_scan(s, |c| in_wide_set(set, c))
}

/// `wcspbrk` (D865): NULL when no unit of `s` is in the set; no parameter
/// validation (Learn).
pub fn wcspbrk(s: u64, set: u64) -> u64 {
    let at = GuestPtr::<u16>::new(s).add(wcscspn(s, set) as usize);
    if at.read() == 0 { 0 } else { at.addr() }
}

/// `_memccpy` (D1271, Learn "_memccpy"): bytes up to and including the first
/// `c`, at most `count`; the byte after the copied `c`, or NULL when there
/// was none.
pub fn memccpy(dst: u64, src: u64, c: i32, count: u64) -> u64 {
    let (dst, src) = (GuestPtr::<u8>::new(dst), GuestPtr::<u8>::new(src));
    for i in 0..count as usize {
        let b = src.add(i).read();
        dst.add(i).write(b);
        if b == c as u8 {
            return dst.add(i + 1).addr();
        }
    }
    0
}
