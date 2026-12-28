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

use core::sync::atomic::Ordering;

use crt::errtext;
use crt::locale::Locale;
use guest_common::ptr::{self, GuestPtr, GuestSlice};

use crate::block::Block;
use crate::errno::{self, EILSEQ, EINVAL, ENOMEM, ERANGE};
use crate::locale::{LocalePtr, letter_of, wide_to_mb_at};
use crate::mbcs::lead_of;
use crate::ptr::{cstr, strlen};
use crate::unit::{Unit, copy_units, length_within, put_text};
use crate::{Crt, invalid};

pub const UPPER: u32 = 0x1;

pub const LOWER: u32 = 0x2;

pub const DIGIT: u32 = 0x4;

pub const SPACE: u32 = 0x8;

pub const PUNCT: u32 = 0x10;

pub const CONTROL: u32 = 0x20;

pub const BLANK: u32 = 0x40;

pub const HEX: u32 = 0x80;

const ALPHABETIC: u32 = 0x100;

pub const ALPHA: u32 = ALPHABETIC | UPPER | LOWER;

/// `C1_DEFINED`
const DEFINED: u32 = 0x200;

pub use crt::classification::{class, wide_class};

/// The class bits of byte `c` in state `st`'s `LC_CTYPE` locale: bytes
/// above 0x7F have classes only in the locales whose code page has one byte
/// for a character (r1 `locale-os-isalpha-e4` 0 in the OS state's "C"; of code
/// page 437 inferred from 1252).
pub fn narrow(st: impl Crt, c: i32, mask: u32) -> i32 {
    narrow_at(st, crate::locale::state_in(st).get(2), c, mask)
}

/// [`narrow`] in the `LC_CTYPE` locale `ctype` (D895: a `_locale_t`'s).
/// A tab is also blank there (D1402, D1418).
pub fn narrow_at<S: Crt>(_st: S, ctype: Locale, c: i32, mask: u32) -> i32 {
    u8::try_from(c).map_or(0, |b| (byte_class(ctype, b) & mask) as i32)
}

/// The class table's entry of byte `b`, every bit as native run C13 has it: the "C"
/// locale's letters have no alphabetic bit, the other locales' bytes all have
/// [`DEFINED`], and above 0x7F UTF-8 has only its lead bytes.
fn byte_class(ctype: Locale, b: u8) -> u32 {
    match ctype {
        Locale::C => class(b.into()) & !ALPHABETIC,
        _ if b < 0x80 => class(b.into()) | if b == 0x09 { BLANK | DEFINED } else { DEFINED },
        Locale::Utf8 => {
            if matches!(b, 0xc2..=0xf4) {
                LEADBYTE
            } else {
                0
            }
        }
        Locale::Ansi | Locale::Oem => letter_of(ctype, b).map_or(0, |u| wide_class(u.into())) | DEFINED,
    }
}

pub fn isblank_in(st: impl Crt, c: i32) -> i32 {
    if c == 0x09 { BLANK as i32 } else { narrow(st, c, BLANK) }
}

pub fn isctype_in(st: impl Crt, c: i32, mask: i32) -> i32 {
    isctype_l_in(st, c, mask, LocalePtr::null())
}

pub fn isctype_l_in(st: impl Crt, c: i32, mask: i32, locale: LocalePtr) -> i32 {
    narrow_at(st, crate::locale::ctype_of(st, locale), c, mask as u32)
}

/// `_LEADBYTE`: a multibyte lead byte's class bit.
pub const LEADBYTE: u32 = 0x8000;

pub fn isleadbyte_l_in(st: impl Crt, c: i32, locale: LocalePtr) -> i32 {
    narrow_at(st, crate::locale::ctype_of(st, locale), c & 0xff, LEADBYTE)
}

pub fn tolower_in(st: impl Crt, c: i32) -> i32 {
    tolower_l_in(st, c, LocalePtr::null())
}

pub fn tolower_l_in(st: impl Crt, c: i32, locale: LocalePtr) -> i32 {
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
    toupper_l_in(st, c, LocalePtr::null())
}

pub fn toupper_l_in(st: impl Crt, c: i32, locale: LocalePtr) -> i32 {
    old_eof(st, c, true).unwrap_or_else(|| toupper_at(crate::locale::ctype_of(st, locale), c))
}

/// `toupper` in the `LC_CTYPE` locale `ctype`.
pub fn toupper_at(ctype: Locale, c: i32) -> i32 {
    if (0x61..=0x7a).contains(&c) { c - 0x20 } else { case_byte(ctype, c, true) }
}

/// A byte above 0x7F maps only where it is a letter ([`letter_of`]; r1
/// `locale-os-toupper-e4` 228 in the OS state's "C"). Where the code page has no byte
/// for the other case, it is the nearest one, as the unaccented capitals of code page
/// 437, or `?` (native run C13).
pub fn case_byte(ctype: Locale, c: i32, upper: bool) -> i32 {
    let letter = u8::try_from(c).ok().filter(|&b| b >= 0x80).and_then(|b| letter_of(ctype, b));
    let Some(letter) = letter else { return c };
    let other = wide_case_at(ctype, letter, upper);
    if other == letter {
        return c;
    }
    match wide_to_mb_at(ctype, other.into()) {
        Some((b, _)) => b[0].into(),
        None => crt::mbstring::best_fit(ctype.codepage(), other).into(),
    }
}

/// From U+0100 a mask may also ask for [`DEFINED`] (native run C21).
pub fn iswctype_in<S: Crt>(_st: S, c: u16, mask: u16) -> i32 {
    if c == 0xffff {
        return 0;
    }
    let mask = u32::from(mask);
    let mut class = S::wide_class(c.into());
    if mask & DEFINED != 0 && c >= 0x100 {
        class |= u32::from(crt::classification::ctype1(c).unwrap_or(0)) & DEFINED;
    }
    (class & mask) as i32
}

pub fn towlower_in(st: impl Crt, c: u16) -> u16 {
    wide_case(st, c, false)
}

pub fn towupper_in(st: impl Crt, c: u16) -> u16 {
    wide_case(st, c, true)
}

pub fn towlower_l_in(st: impl Crt, c: u16, locale: LocalePtr) -> u16 {
    wide_case_in(crate::locale::ctype_of(st, locale), c, false)
}

pub fn towupper_l_in(st: impl Crt, c: u16, locale: LocalePtr) -> u16 {
    wide_case_in(crate::locale::ctype_of(st, locale), c, true)
}

/// The wide case mapping in state `st`'s `LC_CTYPE` locale (D889).
pub fn wide_case(st: impl Crt, c: u16, upper: bool) -> u16 {
    wide_case_in(crate::locale::state_in(st).get(2), c, upper)
}

/// [`wide_case_at`] as `towupper` and `towlower` have it: a letter from U+0080 to U+00FF
/// that has another case goes by the code page's byte of the same number, unless that is
/// UTF-8. So U+00FF becomes U+009F with 1252, and U+00E5 U+00E4 with 437 (native runs C11
/// and C13; D1402). `_wcsupr` does not.
fn wide_case_in(ctype: Locale, c: u16, upper: bool) -> u16 {
    if !matches!(ctype, Locale::Ansi | Locale::Oem) || !(0x80..0x100).contains(&c) {
        return wide_case_at(ctype, c, upper);
    }
    if wide_class(c.into()) & if upper { LOWER } else { UPPER } == 0 {
        c
    } else {
        case_byte(ctype, c.into(), upper) as u16
    }
}

/// The wide case mapping in the `LC_CTYPE` locale `ctype` (D889, D895): in
/// "C" only A to Z and a to z map; in the others Windows' own table, every
/// unit as native run C11 has it (D1463): U+00B5, U+0131 and U+017F have no
/// upper case, and a letter that is no other's upper case no lower one.
pub fn wide_case_at(ctype: Locale, c: u16, upper: bool) -> u16 {
    match u8::try_from(c) {
        Ok(b) if b < 0x80 => return u16::from(if upper { b.to_ascii_uppercase() } else { b.to_ascii_lowercase() }),
        _ if ctype == Locale::C => return c,
        _ if upper => return rtl::case::upcase(c),
        _ => {}
    }
    let lower = rtl::case::downcase(c);
    if rtl::case::upcase(lower) == c { lower } else { c }
}

pub fn sign(o: core::cmp::Ordering) -> i32 {
    o as i32
}

/// The string at `addr`, at most `n` bytes.
pub fn bounded<'a>(addr: GuestPtr<u8>, n: usize) -> &'a [u8] {
    ptr::bytes(addr.addr(), length_within(addr, n))
}

/// `a` and `b` without their case, in `st`'s locale or the `_locale_t`'s: the
/// difference of the first two bytes whose `tolower` differs. In the "C" locale
/// the 32-bit runtimes give only its sign: msvcrt always (D1402), ucrtbase in
/// the functions with a count, `counted` (D1418), until the program has chosen a locale or a
/// code page, and never for a `_locale_t` (native run C27).
pub fn fold_in<S: Crt>(st: S, a: &[u8], b: &[u8], counted: bool, locale: LocalePtr) -> i32 {
    let ctype = crate::locale::ctype_of(st, locale);
    let lower = |c: u8| tolower_at(ctype, c.into());
    let i = a.iter().zip(b).position(|(&x, &y)| x != y && lower(x) != lower(y)).unwrap_or(a.len().min(b.len()));
    let at = |s: &[u8]| lower(s.get(i).copied().unwrap_or(0));
    let d = at(a) - at(b);
    let sign_only = cfg!(target_arch = "x86")
        && ctype == Locale::C
        && (S::LEGACY_TEXT || counted && locale.is_null() && !crate::locale::CHANGED.load(Ordering::Relaxed));
    if sign_only { d.signum() } else { d }
}

/// [`fold_in`] of the wide strings `a` and `b`, at most `n` units: always the
/// difference. Of code page 65001 it knows no letters from U+0080 to U+00FF, though
/// `towlower` does (native run C26).
fn wide_fold_in(st: impl Crt, a: GuestPtr<u16>, b: GuestPtr<u16>, n: usize, locale: LocalePtr) -> i32 {
    let ctype = crate::locale::ctype_of(st, locale);
    let lower = |c| match c {
        0x80..0x100 if ctype == Locale::Utf8 => c,
        _ => wide_case_in(ctype, c, false),
    };
    let at = |s: GuestPtr<u16>, i: usize| i32::from(lower(s.add(i).read()));
    for i in 0..n {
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
fn collates(st: impl Crt, locale: LocalePtr) -> Option<Locale> {
    Some(crate::locale::locale_of(st, locale).get(1)).filter(|&l| l != Locale::C)
}

/// `CompareString`'s flags for it: `SORT_STRINGSORT` (inferred), and
/// `NORM_IGNORECASE`.
fn collation_flags(ignore_case: bool) -> u32 {
    0x1000 | u32::from(ignore_case)
}

/// A UTF-8 string's UTF-16 units.
struct Utf16<S: Crt> {
    units: Block<S, u16>,
    len: usize,
}

impl<S: Crt> Utf16<S> {
    /// Of the string `s`; `None` with `ENOMEM` in `st`, or with `invalid` for what is no
    /// UTF-8. In a block, for the runtimes have no global allocator (D1461).
    fn of(st: S, s: &[u8], invalid: i32) -> Option<Utf16<S>> {
        // The program may write its string meanwhile.
        let copy = Block::<_, u8>::new(st, s.len())?;
        copy_units(copy.ptr(), ptr::start_of(s), s.len());
        let Ok(text) = core::str::from_utf8(bounded(copy.ptr(), s.len())) else {
            errno::set_in(st, invalid);
            return None;
        };
        // No character has more units than bytes.
        let units = Block::new(st, s.len())?;
        let mut len = 0;
        for unit in text.encode_utf16() {
            units.ptr().add(len).write(unit);
            len += 1;
        }
        Some(Utf16 { units, len })
    }

    fn at(&self, i: usize) -> u16 {
        self.units.ptr().add(i).read()
    }
}

/// `strcoll`'s and `_stricoll`'s order of `a` and `b`, and that of the
/// functions with a count. In the "C" locale it is that of the functions that
/// know no locale, and the 32-bit msvcrt's `_strncoll` gives the difference
/// (run 52106714478). Where one of the texts of a counted function is empty the
/// other's bytes do not matter (native run C26).
pub(crate) fn collate<S: Crt>(st: S, a: &[u8], b: &[u8], ignore_case: bool, counted: bool, locale: LocalePtr) -> i32 {
    match collates(st, locale) {
        Some(_) if counted && (a.is_empty() || b.is_empty()) => sign(a.len().cmp(&b.len())),
        Some(page) => {
            let flags = collation_flags(ignore_case);
            if page.codepage() == 65001 {
                // No invalid parameter (native run C13).
                let Some(a) = Utf16::of(st, a, EINVAL) else { return NLSCMPERROR };
                let Some(b) = Utf16::of(st, b, EINVAL) else { return NLSCMPERROR };
                return sign(crt::collation::compare(|i| a.at(i), a.len, |i| b.at(i), b.len, flags));
            }
            let at = |s: &[u8], i: usize| letter_of(page, s[i]).unwrap_or(0);
            sign(crt::collation::compare(|i| at(a, i), a.len(), |i| at(b, i), b.len(), flags))
        }
        None if ignore_case => fold_in(st, a, b, counted, locale),
        None => byte_order(st, a, b, counted),
    }
}

/// The order of the bytes of `a` and `b`: its sign, or the difference of the first two
/// that differ in the functions of the 32-bit msvcrt with a count (native run C26).
pub fn byte_order<S: Crt>(_st: S, a: &[u8], b: &[u8], counted: bool) -> i32 {
    if cfg!(target_arch = "x86") && S::LEGACY_TEXT && counted {
        let i = a.iter().zip(b).position(|(x, y)| x != y).unwrap_or(a.len().min(b.len()));
        let at = |s: &[u8]| i32::from(s.get(i).copied().unwrap_or(0));
        return at(a) - at(b);
    }
    sign(a.cmp(b))
}

/// [`collate`] of wide strings, at most `n` units.
fn wide_collate(
    st: impl Crt,
    a: GuestPtr<u16>,
    b: GuestPtr<u16>,
    n: usize,
    ignore_case: bool,
    locale: LocalePtr,
) -> i32 {
    if collates(st, locale).is_some() {
        let at = |s: GuestPtr<u16>, i: usize| s.add(i).read();
        let (la, lb) = (length_within(a, n), length_within(b, n));
        let flags = collation_flags(ignore_case);
        return sign(crt::collation::compare(|i| at(a, i), la, |i| at(b, i), lb, flags));
    }
    match n {
        _ if ignore_case => wide_fold_in(st, a, b, n, locale),
        usize::MAX => wcmp(a, b),
        _ => wncmp(a, b, n),
    }
}

/// `_NLSCMPERROR`.
pub const NLSCMPERROR: i32 = i32::MAX;

pub fn stricmp_in(st: impl Crt, a: GuestPtr<u8>, b: GuestPtr<u8>) -> i32 {
    stricmp_l_in(st, a, b, LocalePtr::null())
}

pub fn stricmp_l_in(st: impl Crt, a: GuestPtr<u8>, b: GuestPtr<u8>, locale: LocalePtr) -> i32 {
    if a.is_null() || b.is_null() {
        return invalid::fail_in(st, NLSCMPERROR);
    }
    fold_in(st, cstr(a), cstr(b), false, locale)
}

pub fn strnicmp_in(st: impl Crt, a: GuestPtr<u8>, b: GuestPtr<u8>, n: usize) -> i32 {
    strnicmp_l_in(st, a, b, n, LocalePtr::null())
}

pub fn strnicmp_l_in(st: impl Crt, a: GuestPtr<u8>, b: GuestPtr<u8>, n: usize, locale: LocalePtr) -> i32 {
    if n == 0 {
        return 0;
    }
    if a.is_null() || b.is_null() {
        return invalid::fail_in(st, NLSCMPERROR);
    }
    fold_in(st, bounded(a, n), bounded(b, n), true, locale)
}

pub fn memicmp_in(st: impl Crt, a: GuestPtr<u8>, b: GuestPtr<u8>, n: usize) -> i32 {
    memicmp_l_in(st, a, b, n, LocalePtr::null())
}

pub fn memicmp_l_in(st: impl Crt, a: GuestPtr<u8>, b: GuestPtr<u8>, n: usize, locale: LocalePtr) -> i32 {
    if n == 0 {
        return 0;
    }
    if a.is_null() || b.is_null() {
        return invalid::fail_in(st, NLSCMPERROR);
    }
    fold_in(st, ptr::bytes(a.addr(), n), ptr::bytes(b.addr(), n), true, locale)
}

pub fn set_of(addr: GuestPtr<u8>) -> [bool; 256] {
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
pub fn map_case_in_place(st: impl Crt, s: GuestPtr<u8>, upper: bool, locale: LocalePtr) -> GuestPtr<u8> {
    if s.is_null() {
        return invalid::fail_in(st, GuestPtr::null());
    }
    map_case(st, s, strlen(s), usize::MAX, upper, locale);
    s
}

/// The string of `len` bytes at `s`, in the case `upper` says: 0, or an error, which `errno`
/// is then too. A string of UTF-8 may take up to `size` bytes in its other case.
fn map_case(st: impl Crt, s: GuestPtr<u8>, len: usize, size: usize, upper: bool, locale: LocalePtr) -> i32 {
    let ctype = crate::locale::ctype_of(st, locale);
    if ctype == Locale::Utf8 && !bounded(s, len).is_ascii() {
        return utf8_case(st, s, len, size, upper);
    }
    for i in 0..len {
        let p = s.add(i);
        let c = i32::from(p.read());
        let m = if upper { toupper_at(ctype, c) } else { tolower_at(ctype, c) };
        if m != c {
            p.write(m as u8);
        }
    }
    0
}

/// `c` in its other case, by Windows' table; beyond U+FFFF see [`low_case`].
fn other_case(c: char, upper: bool) -> char {
    let c = u32::from(c);
    let mut units = [0; 2];
    let other = match char::from_u32(c).unwrap_or_default().encode_utf16(&mut units) {
        [unit] => wide_case_at(Locale::Utf8, *unit, upper).into(),
        [high, low] => c - u32::from(*low) + u32::from(low_case(*high, *low, upper)),
        _ => c,
    };
    char::from_u32(other).unwrap_or_default()
}

/// The second unit of a pair in the case `upper` says; the first stays. Of the characters
/// beyond U+FFFF Windows has a case for the Deseret letters, U+10400 to U+1044F, alone (native
/// run C33).
fn low_case(high: u16, low: u16, upper: bool) -> u16 {
    match (high, low) {
        (0xd801, 0xdc00..=0xdc27) if !upper => low + 0x28,
        (0xd801, 0xdc28..=0xdc4f) if upper => low - 0x28,
        _ => low,
    }
}

/// [`map_case`] of UTF-8 (native runs C26 and C27): `EILSEQ` for what is none. A text that is
/// longer in its other case is written whole, wherever it ends, but for the `_s` functions,
/// which refuse one longer than `size`.
fn utf8_case(st: impl Crt, s: GuestPtr<u8>, len: usize, size: usize, upper: bool) -> i32 {
    // The program may write its string meanwhile.
    let Some(copy) = Block::<_, u8>::new(st, len) else { return ENOMEM };
    copy_units(copy.ptr(), s, len);
    let Ok(text) = core::str::from_utf8(bounded(copy.ptr(), len)) else {
        errno::set_in(st, EILSEQ);
        return EILSEQ;
    };
    let mapped = || text.chars().map(|c| other_case(c, upper));
    let long = mapped().map(char::len_utf8).sum::<usize>();
    if long >= size {
        s.write(0);
        return invalid::fail_with(st, ERANGE, ERANGE);
    }
    let mut at = 0;
    for c in mapped() {
        let mut bytes = [0; 4];
        let c = c.encode_utf8(&mut bytes).as_bytes();
        GuestSlice::new(s.add(at), c.len()).copy_from(c);
        at += c.len();
    }
    s.add(at).write(0);
    0
}

pub fn strlwr_in(st: impl Crt, s: GuestPtr<u8>) -> GuestPtr<u8> {
    strlwr_l_in(st, s, LocalePtr::null())
}

pub fn strlwr_l_in(st: impl Crt, s: GuestPtr<u8>, locale: LocalePtr) -> GuestPtr<u8> {
    map_case_in_place(st, s, false, locale)
}

pub fn strupr_in(st: impl Crt, s: GuestPtr<u8>) -> GuestPtr<u8> {
    strupr_l_in(st, s, LocalePtr::null())
}

pub fn strupr_l_in(st: impl Crt, s: GuestPtr<u8>, locale: LocalePtr) -> GuestPtr<u8> {
    map_case_in_place(st, s, true, locale)
}

/// `_strlwr_s` and `_strupr_s` (D894): `_wcslwr_s`'s checks
/// (`crt::secure::in_place`: a NULL string or a size of 0 `EINVAL`, a string
/// not terminated within its size `EINVAL` and emptied, each with the
/// handler), then each byte as `_strlwr`/`_strupr` maps it in the state's
/// locale.
pub fn narrow_case_s(st: impl Crt, s: GuestPtr<u8>, size: usize, upper: bool, locale: LocalePtr) -> i32 {
    match crate::secure::in_place(s, size) {
        Ok(len) => map_case(st, s, len, size, upper, locale),
        Err(e) => invalid::fail_in(st, e),
    }
}

pub fn strlwr_s_in(st: impl Crt, s: GuestPtr<u8>, size: usize) -> i32 {
    strlwr_s_l_in(st, s, size, LocalePtr::null())
}

pub fn strlwr_s_l_in(st: impl Crt, s: GuestPtr<u8>, size: usize, locale: LocalePtr) -> i32 {
    narrow_case_s(st, s, size, false, locale)
}

pub fn strupr_s_in(st: impl Crt, s: GuestPtr<u8>, size: usize) -> i32 {
    strupr_s_l_in(st, s, size, LocalePtr::null())
}

pub fn strupr_s_l_in(st: impl Crt, s: GuestPtr<u8>, size: usize, locale: LocalePtr) -> i32 {
    narrow_case_s(st, s, size, true, locale)
}

pub fn wcsupr_in(st: impl Crt, s: GuestPtr<u16>) -> GuestPtr<u16> {
    wide_case_in_place(st, s, true, LocalePtr::null())
}

pub fn wcsupr_l_in(st: impl Crt, s: GuestPtr<u16>, locale: LocalePtr) -> GuestPtr<u16> {
    wide_case_in_place(st, s, true, locale)
}

/// `_wcsupr` and `_wcslwr` (D796, D894) and their `_l` forms (D895): each
/// unit through the `towupper` or `towlower` of the `_locale_t`'s
/// `LC_CTYPE` locale (the calling state's for NULL), in place.
pub fn wide_case_in_place(st: impl Crt, s: GuestPtr<u16>, upper: bool, locale: LocalePtr) -> GuestPtr<u16> {
    if s.is_null() {
        return invalid::fail_in(st, GuestPtr::null());
    }
    wide_map_case(st, s, usize::MAX, upper, locale);
    s
}

/// The wide string at `s`, at most `n` units of it, in the case `upper` says, the
/// characters of two units but in "C" too.
pub(crate) fn wide_map_case(st: impl Crt, s: GuestPtr<u16>, n: usize, upper: bool, locale: LocalePtr) {
    let ctype = crate::locale::ctype_of(st, locale);
    let mut before = 0;
    for i in 0..n {
        let p = s.add(i);
        let c = p.read();
        if c == 0 {
            return;
        }
        let pair = c & 0xfc00 == 0xdc00 && ctype != Locale::C;
        let u = if pair { low_case(before, c, upper) } else { wide_case_at(ctype, c, upper) };
        before = c;
        if u != c {
            p.write(u);
        }
    }
}

pub fn strdup_in(st: impl Crt, s: GuestPtr<u8>) -> GuestPtr<u8> {
    if s.is_null() {
        return GuestPtr::null();
    }
    duplicate(st, s, strlen(s))
}

/// The `len` units at `s` and a terminator in a new block, for `free`; NULL
/// without memory.
fn duplicate<U: Unit>(st: impl Crt, s: GuestPtr<U>, len: usize) -> GuestPtr<U> {
    let p = st.alloc((len + 1) * size_of::<U>(), false).cast::<U>();
    if !p.is_null() {
        copy_units(p, s, len);
        p.add(len).write(U::NUL);
    }
    p
}

/// `strtok`'s scan from `s` (or the saved position at `ctx`), which goes on from where it
/// ended, at the end of the string too (native run C25).
pub fn tok(s: GuestPtr<u8>, delim: GuestPtr<u8>, ctx: GuestPtr<GuestPtr<u8>>) -> GuestPtr<u8> {
    let set = set_of(delim);
    let start = if s.is_null() { ctx.read() } else { s };
    if start.is_null() {
        return GuestPtr::null();
    }
    // The terminator is in no set.
    let start = start.add((0..).take_while(|&i| set[usize::from(start.add(i).read())]).count());
    if start.read() == 0 {
        ctx.write(start);
        return GuestPtr::null();
    }
    let mut end = start;
    let last = loop {
        match end.read() {
            c if c == 0 || set[usize::from(c)] => break c,
            _ => end = end.add(1),
        }
    };
    if last != 0 {
        end.write(0);
        end = end.add(1);
    }
    ctx.write(end);
    start
}

pub fn strtok_in(st: impl Crt, s: GuestPtr<u8>, delim: GuestPtr<u8>) -> GuestPtr<u8> {
    if delim.is_null() {
        return invalid::fail_in(st, GuestPtr::null());
    }
    tok(s, delim, st.strtok_slot())
}

pub fn strtok_s_in(
    st: impl Crt,
    s: GuestPtr<u8>,
    delim: GuestPtr<u8>,
    context: GuestPtr<GuestPtr<u8>>,
) -> GuestPtr<u8> {
    if delim.is_null() || context.is_null() || (s.is_null() && context.read().is_null()) {
        return invalid::fail_in(st, GuestPtr::null());
    }
    tok(s, delim, context)
}

/// The text of `errno` value `e` in `_st`'s runtime, with its NUL.
pub fn message<S: Crt>(_st: S, e: i32) -> &'static [u8] {
    if S::LEGACY_TEXT { errtext::message(e) } else { errtext::ucrt_message(e) }
}

/// `strerror_s`: what fits of the text, and 0 also when that is not all of it (native run
/// C13).
pub fn strerror_s_in(st: impl Crt, buffer: GuestPtr<u8>, size: usize, errnum: i32) -> i32 {
    if buffer.is_null() || size == 0 {
        return invalid::fail_in(st, EINVAL);
    }
    let m = message(st, errnum);
    let k = (m.len() - 1).min(size - 1);
    GuestSlice::new(buffer, k).copy_from(&m[..k]);
    buffer.add(k).write(0);
    0
}

/// The longest prefix Learn allows `_strerror` ("at most 94 characters");
/// a longer one is cut there (inferred).
pub const PREFIX_MAX: usize = 94;

/// The units of the `_strerror` texts' buffers.
pub const ERROR_TEXT: usize = 136;
// The prefix, ": ", the message, a newline and the NUL.
const _: () = assert!(PREFIX_MAX + 2 + errtext::LONGEST + 2 <= ERROR_TEXT);

/// A text of [`error_text`]: at most `ERROR_TEXT - 1` units.
pub struct ErrorText {
    units: [u16; ERROR_TEXT],
    len: usize,
}

impl ErrorText {
    fn push(&mut self, u: u16) {
        self.units[self.len] = u;
        self.len += 1;
    }

    pub fn as_slice(&self) -> &[u16] {
        &self.units[..self.len]
    }
}

/// "prefix: message\n" (Learn "_strerror, _wcserror, ..."), or "message\n"
/// for a NULL or an empty prefix (native run C16), or the bare message when `newline` is
/// false (the `_wcserror` forms).
pub fn error_text<U: Unit>(st: impl Crt, prefix: GuestPtr<U>, e: i32, newline: bool) -> ErrorText {
    let prefix = Some(prefix).filter(|p| !p.is_null() && p.read() != U::NUL);
    labelled(st, prefix.map(|p| (p, PREFIX_MAX)), e, newline)
}

/// [`error_text`] behind at most so many units of a prefix and `": "`.
fn labelled<U: Unit>(st: impl Crt, prefix: Option<(GuestPtr<U>, usize)>, e: i32, newline: bool) -> ErrorText {
    let mut out = ErrorText { units: [0; ERROR_TEXT], len: 0 };
    if let Some((prefix, most)) = prefix {
        for i in 0..most {
            let u = prefix.add(i).read();
            if u == U::NUL {
                break;
            }
            out.push(u.code());
        }
        out.push(b':'.into());
        out.push(b' '.into());
    }
    let m = message(st, e);
    for &b in &m[..m.len() - 1] {
        out.push(b.into());
    }
    if newline {
        out.push(b'\n'.into());
    }
    out
}

/// Half a character at the prefix's end is left out in msvcrt, and is the error the
/// message then names (native run C24).
pub fn strerror_prefixed_in<S: Crt>(st: S, prefix: GuestPtr<u8>) -> GuestPtr<u8> {
    let len = if prefix.is_null() { 0 } else { length_within(prefix, PREFIX_MAX) };
    let mut whole = len;
    if S::LEGACY_TEXT {
        let lead = lead_of(st, LocalePtr::null());
        let mut at = 0;
        while at < len {
            at += if lead(prefix.add(at).read()) { 2 } else { 1 };
        }
        if at > len {
            whole -= 1;
            errno::set_in(st, EILSEQ);
        }
    }
    let text = labelled(st, (len != 0).then_some((prefix, whole)), errno::get_in(st), true);
    let buf = st.strerror_buf().cast();
    put_text(buf, text.as_slice());
    buf
}

/// What fits of `text` in the caller's `size`-unit buffer, by `strerror_s`'s rules: 0
/// also when that is not all of it (native run C15).
fn error_text_s<U: Unit>(st: impl Crt, buffer: GuestPtr<U>, size: usize, text: &ErrorText) -> i32 {
    if buffer.is_null() || size == 0 {
        return invalid::fail_in(st, EINVAL);
    }
    let text = text.as_slice();
    put_text(buffer, &text[..text.len().min(size - 1)]);
    0
}

/// `_strerror_s` and `__wcserror_s`: the text of the thread's `errno`, without a newline.
/// The prefix is left out unless there is room for it, its colon and space, and five
/// units more (native runs C14 and C15). Windows' reckoning of that wraps below a size of
/// 7, where the prefix is always taken (C16); one that does not fit then ends the program in
/// ucrtbase, and here it is left out.
pub fn error_prefixed_s_in<S: Crt, U: Unit>(st: S, buffer: GuestPtr<U>, size: usize, prefix: GuestPtr<U>) -> i32 {
    if S::LEGACY_TEXT {
        return old_error_prefixed_s(st, buffer, size, prefix);
    }
    let fits = !prefix.is_null()
        && (0..size.saturating_sub(if size < 7 { 3 } else { 7 })).any(|i| prefix.add(i).read() == U::NUL);
    let prefix = if fits { prefix } else { GuestPtr::null() };
    error_text_s(st, buffer, size, &error_text(st, prefix, errno::get_in(st), false))
}

/// msvcrt's [`error_prefixed_s_in`] puts the parts there one by one. A part that does not
/// fit empties the buffer and is an `ERANGE`, which the message then names; what there is
/// room for of the message is no error (native run C24).
fn old_error_prefixed_s<S: Crt, U: Unit>(st: S, buffer: GuestPtr<U>, size: usize, prefix: GuestPtr<U>) -> i32 {
    if buffer.is_null() || size == 0 {
        return invalid::fail_in(st, EINVAL);
    }
    // Behind the `at` units there: the new length.
    let append = |at: usize, n: usize, unit: &dyn Fn(usize) -> U| {
        if n >= size - at {
            buffer.write(U::NUL);
            errno::set_in(st, ERANGE);
            return 0;
        }
        for i in 0..n {
            buffer.add(at + i).write(unit(i));
        }
        buffer.add(at + n).write(U::NUL);
        at + n
    };
    let room = size.wrapping_sub(7);
    let prefix_len = if prefix.is_null() { 0 } else { length_within(prefix, room) };
    let mut len = 0;
    if prefix_len != 0 && prefix_len < room {
        len = append(0, prefix_len, &|i| prefix.add(i).read());
        len = append(len, 2, &|i| U::of(b": "[i].into()));
    }
    let m = message(st, errno::get_in(st));
    append(len, (m.len() - 1).min(size - 1 - len), &|i| U::of(m[i].into()));
    0
}

pub fn wcserror_in(st: impl Crt, errnum: i32) -> GuestPtr<u16> {
    let buf = st.wcserror_buf().cast();
    put_text(buf, error_text(st, GuestPtr::<u16>::null(), errnum, false).as_slice());
    buf
}

pub fn wcserror_prefixed_in(st: impl Crt, prefix: GuestPtr<u16>) -> GuestPtr<u16> {
    let text = error_text(st, prefix, errno::get_in(st), true);
    let buf = st.wcserror_buf().cast();
    put_text(buf, text.as_slice());
    buf
}

pub fn wcserror_s_in(st: impl Crt, buffer: GuestPtr<u16>, size: usize, errnum: i32) -> i32 {
    error_text_s(st, buffer, size, &error_text(st, GuestPtr::<u16>::null(), errnum, false))
}

pub fn wlen(s: GuestPtr<u16>) -> usize {
    ptr::wcslen(s.addr())
}

/// `wcsncmp`: the difference of the first two units that differ of the wide strings `a`
/// and `b`, at most `n` (native run C26).
pub fn wncmp(a: GuestPtr<u16>, b: GuestPtr<u16>, n: usize) -> i32 {
    for i in 0..n {
        let (x, y) = (a.add(i).read(), b.add(i).read());
        if x != y || x == 0 {
            return i32::from(x) - i32::from(y);
        }
    }
    0
}

/// `wcscmp`: the sign of it.
pub fn wcmp(a: GuestPtr<u16>, b: GuestPtr<u16>) -> i32 {
    wncmp(a, b, usize::MAX).signum()
}

pub fn wcsicmp_in(st: impl Crt, a: GuestPtr<u16>, b: GuestPtr<u16>) -> i32 {
    wcsicmp_l_in(st, a, b, LocalePtr::null())
}

pub fn wcsicmp_l_in(st: impl Crt, a: GuestPtr<u16>, b: GuestPtr<u16>, locale: LocalePtr) -> i32 {
    if a.is_null() || b.is_null() {
        return invalid::fail_in(st, NLSCMPERROR);
    }
    wide_fold_in(st, a, b, usize::MAX, locale)
}

pub fn wcsnicmp_in(st: impl Crt, a: GuestPtr<u16>, b: GuestPtr<u16>, n: usize) -> i32 {
    wcsnicmp_l_in(st, a, b, n, LocalePtr::null())
}

pub fn wcsnicmp_l_in(st: impl Crt, a: GuestPtr<u16>, b: GuestPtr<u16>, n: usize, locale: LocalePtr) -> i32 {
    if n == 0 {
        return 0;
    }
    if a.is_null() || b.is_null() {
        return invalid::fail_in(st, NLSCMPERROR);
    }
    wide_fold_in(st, a, b, n, locale)
}

/// Whether unit `c` is one of the units of the wide string `set`.
pub fn in_wide_set(set: GuestPtr<u16>, c: u16) -> bool {
    let mut i = 0;
    loop {
        match set.add(i).read() {
            0 => return false,
            d if d == c => return true,
            _ => i += 1,
        }
    }
}

/// The index of the first unit of `s` for which `stop` holds, or of its
/// terminator.
pub fn wide_scan(s: GuestPtr<u16>, stop: impl Fn(u16) -> bool) -> usize {
    let mut i = 0;
    loop {
        let c = s.add(i).read();
        if c == 0 || stop(c) {
            return i;
        }
        i += 1;
    }
}

/// A bounded collation's checks: `Some(result)` when they decide it.
pub fn bounded_checks<U: Unit>(st: impl Crt, a: GuestPtr<U>, b: GuestPtr<U>, n: usize) -> Option<i32> {
    if n == 0 {
        return Some(0);
    }
    if a.is_null() || b.is_null() || n > i32::MAX as usize {
        return Some(invalid::fail_in(st, NLSCMPERROR));
    }
    None
}

pub fn strncoll_in(st: impl Crt, a: GuestPtr<u8>, b: GuestPtr<u8>, n: usize) -> i32 {
    strncoll_l_in(st, a, b, n, LocalePtr::null())
}

pub fn strncoll_l_in(st: impl Crt, a: GuestPtr<u8>, b: GuestPtr<u8>, n: usize, locale: LocalePtr) -> i32 {
    bounded_checks(st, a, b, n).unwrap_or_else(|| collate(st, bounded(a, n), bounded(b, n), false, true, locale))
}

pub fn strnicoll_in(st: impl Crt, a: GuestPtr<u8>, b: GuestPtr<u8>, n: usize) -> i32 {
    strnicoll_l_in(st, a, b, n, LocalePtr::null())
}

pub fn strnicoll_l_in(st: impl Crt, a: GuestPtr<u8>, b: GuestPtr<u8>, n: usize, locale: LocalePtr) -> i32 {
    bounded_checks(st, a, b, n).unwrap_or_else(|| collate(st, bounded(a, n), bounded(b, n), true, true, locale))
}

pub fn wcsncoll_in(st: impl Crt, a: GuestPtr<u16>, b: GuestPtr<u16>, n: usize) -> i32 {
    wcsncoll_l_in(st, a, b, n, LocalePtr::null())
}

pub fn wcsncoll_l_in(st: impl Crt, a: GuestPtr<u16>, b: GuestPtr<u16>, n: usize, locale: LocalePtr) -> i32 {
    bounded_checks(st, a, b, n).unwrap_or_else(|| wide_collate(st, a, b, n, false, locale))
}

pub fn wcsnicoll_in(st: impl Crt, a: GuestPtr<u16>, b: GuestPtr<u16>, n: usize) -> i32 {
    wcsnicoll_l_in(st, a, b, n, LocalePtr::null())
}

pub fn wcsnicoll_l_in<S: Crt>(st: S, a: GuestPtr<u16>, b: GuestPtr<u16>, n: usize, locale: LocalePtr) -> i32 {
    // msvcrt compares the whole strings for a count of 0 in the "C" locale (native run C24).
    let whole = S::LEGACY_TEXT && n == 0 && !a.is_null() && !b.is_null() && collates(st, locale).is_none();
    let n = if whole { i32::MAX as usize } else { n };
    bounded_checks(st, a, b, n).unwrap_or_else(|| wide_collate(st, a, b, n, true, locale))
}

pub fn stricoll_in(st: impl Crt, a: GuestPtr<u8>, b: GuestPtr<u8>) -> i32 {
    stricoll_l_in(st, a, b, LocalePtr::null())
}

/// `_stricoll`.
pub fn stricoll_l_in(st: impl Crt, a: GuestPtr<u8>, b: GuestPtr<u8>, locale: LocalePtr) -> i32 {
    if a.is_null() || b.is_null() {
        return invalid::fail_in(st, NLSCMPERROR);
    }
    collate(st, cstr(a), cstr(b), true, false, locale)
}

pub fn wcsicoll_in(st: impl Crt, a: GuestPtr<u16>, b: GuestPtr<u16>) -> i32 {
    wcsicoll_l_in(st, a, b, LocalePtr::null())
}

/// `_wcsicoll`.
pub fn wcsicoll_l_in(st: impl Crt, a: GuestPtr<u16>, b: GuestPtr<u16>, locale: LocalePtr) -> i32 {
    if a.is_null() || b.is_null() {
        return invalid::fail_in(st, NLSCMPERROR);
    }
    wide_collate(st, a, b, usize::MAX, true, locale)
}

pub fn wcslwr_in(st: impl Crt, s: GuestPtr<u16>) -> GuestPtr<u16> {
    wide_case_in_place(st, s, false, LocalePtr::null())
}

pub fn wcslwr_l_in(st: impl Crt, s: GuestPtr<u16>, locale: LocalePtr) -> GuestPtr<u16> {
    wide_case_in_place(st, s, false, locale)
}

/// Set the first `count` units (at most the length) of the string at `s` to
/// `c`.
pub fn set_units<U: Unit>(s: GuestPtr<U>, c: U, count: usize) {
    for i in 0..count {
        let p = s.add(i);
        if p.read() == U::NUL {
            return;
        }
        p.write(c);
    }
}

pub fn wcsset_in(st: impl Crt, s: GuestPtr<u16>, c: u16) -> GuestPtr<u16> {
    wcsnset_in(st, s, c, usize::MAX)
}

pub fn wcsnset_in(st: impl Crt, s: GuestPtr<u16>, c: u16, count: usize) -> GuestPtr<u16> {
    if s.is_null() {
        return invalid::fail_in(st, GuestPtr::null());
    }
    set_units(s, c, count);
    s
}

/// `_strset` (every byte, `count` the largest) and `_strnset` (D1271).
pub fn strset(st: impl Crt, s: GuestPtr<u8>, c: i32, count: usize) -> GuestPtr<u8> {
    if s.is_null() {
        return invalid::fail_in(st, GuestPtr::null());
    }
    set_units(s, c as u8, count);
    s
}

/// The `_s` forms' checks, then [`set_units`]. The narrow ones look for the end
/// while they write: without one, all but the last of the `size` characters are
/// set, then the first is NUL (native run C2, D1461).
pub fn set_s<U: Unit>(st: impl Crt, s: GuestPtr<U>, size: usize, c: U, count: usize) -> i32 {
    match crate::secure::in_place(s, size) {
        Ok(len) => {
            set_units(s, c, count.min(len));
            0
        }
        Err(e) => {
            if !U::WIDE && !s.is_null() && size > 1 {
                // The first is NUL by now.
                set_units(s.add(1), c, count.min(size - 1).saturating_sub(1));
            }
            invalid::fail_in(st, e)
        }
    }
}

pub fn strset_s_in(st: impl Crt, s: GuestPtr<u8>, size: usize, c: i32) -> i32 {
    set_s(st, s, size, c as u8, usize::MAX)
}

pub fn strnset_s_in(st: impl Crt, s: GuestPtr<u8>, size: usize, c: i32, count: usize) -> i32 {
    set_s(st, s, size, c as u8, count)
}

pub fn wcsset_s_in(st: impl Crt, s: GuestPtr<u16>, size: usize, c: u16) -> i32 {
    set_s(st, s, size, c, usize::MAX)
}

pub fn wcsnset_s_in(st: impl Crt, s: GuestPtr<u16>, size: usize, c: u16, count: usize) -> i32 {
    set_s(st, s, size, c, count)
}

pub fn swab_in(st: impl Crt, src: GuestPtr<u8>, dst: GuestPtr<u8>, n: i32) {
    if src.is_null() || dst.is_null() || n < 0 {
        invalid::fail_in(st, ());
        return;
    }
    for i in (0..n as usize / 2).map(|pair| 2 * pair) {
        let (a, b) = (src.add(i).read(), src.add(i + 1).read());
        dst.add(i).write(b);
        dst.add(i + 1).write(a);
    }
}

pub fn wcsdup_in(st: impl Crt, s: GuestPtr<u16>) -> GuestPtr<u16> {
    if s.is_null() {
        return GuestPtr::null();
    }
    duplicate(st, s, wlen(s))
}

pub fn wcscoll_in(st: impl Crt, a: GuestPtr<u16>, b: GuestPtr<u16>) -> i32 {
    wcscoll_l_in(st, a, b, LocalePtr::null())
}

pub fn wcscoll_l_in(st: impl Crt, a: GuestPtr<u16>, b: GuestPtr<u16>, locale: LocalePtr) -> i32 {
    if a.is_null() || b.is_null() {
        return invalid::fail_in(st, NLSCMPERROR);
    }
    wide_collate(st, a, b, usize::MAX, false, locale)
}

pub fn wcsxfrm_l_in(st: impl Crt, dst: GuestPtr<u16>, src: GuestPtr<u16>, count: usize, locale: LocalePtr) -> usize {
    if src.is_null() || (dst.is_null() && count != 0) {
        return invalid::fail_in(st, i32::MAX as usize);
    }
    if collates(st, locale).is_none() {
        ncpy(dst, src, count);
        return wlen(src);
    }
    sort_key(st, |i| src.add(i).read(), wlen(src), dst, count)
}

/// The key by which the English order sorts the `len` units that `at` gives, for
/// `strxfrm` and `wcsxfrm`: its length. One that does not fit in the `count` units at
/// `dst` with its terminator is `ERANGE`, and leaves an empty text (native run C26).
fn sort_key<U: Unit>(
    st: impl Crt,
    at: impl Fn(usize) -> u16 + Copy,
    len: usize,
    dst: GuestPtr<U>,
    count: usize,
) -> usize {
    let key = |count, put: &mut dyn FnMut(usize, u16)| crt::windows_collation::transform(at, len, true, count, put);
    let need = key(0, &mut |_, _| {});
    if count > need {
        key(count, &mut |i, w| dst.add(i).write(U::of(w)));
    } else if count > 0 {
        dst.write(U::NUL);
        errno::set_in(st, ERANGE);
    }
    need
}

pub fn strcoll_in(st: impl Crt, a: GuestPtr<u8>, b: GuestPtr<u8>) -> i32 {
    strcoll_l_in(st, a, b, LocalePtr::null())
}

pub fn strcoll_l_in(st: impl Crt, a: GuestPtr<u8>, b: GuestPtr<u8>, locale: LocalePtr) -> i32 {
    if a.is_null() || b.is_null() {
        return invalid::fail_in(st, NLSCMPERROR);
    }
    collate(st, cstr(a), cstr(b), false, false, locale)
}

pub fn strxfrm_in(st: impl Crt, dst: GuestPtr<u8>, src: GuestPtr<u8>, count: usize) -> usize {
    if src.is_null() || (dst.is_null() && count != 0) || count > i32::MAX as usize {
        return invalid::fail_in(st, i32::MAX as usize);
    }
    let Some(page) = collates(st, LocalePtr::null()) else {
        ncpy(dst, src, count);
        return strlen(src);
    };
    let text = cstr(src);
    if page != Locale::Utf8 {
        return sort_key(st, |i| letter_of(page, text[i]).unwrap_or(0), text.len(), dst, count);
    }
    match Utf16::of(st, text, EILSEQ) {
        Some(units) => sort_key(st, |i| units.at(i), units.len, dst, count),
        None => {
            if count > 0 {
                dst.write(0);
            }
            i32::MAX as usize
        }
    }
}

// ------------------------------------------------ functions without a state

/// `strncat`: at most `n` bytes of `src` and a NUL after `dst`'s.
pub fn strncat(dst: GuestPtr<u8>, src: GuestPtr<u8>, n: usize) -> GuestPtr<u8> {
    append(dst.add(strlen(dst)), src, n);
    dst
}

/// `src`, at most `n` units of it, and a terminator at `end`.
fn append<U: Unit>(end: GuestPtr<U>, src: GuestPtr<U>, n: usize) {
    let k = length_within(src, n);
    copy_units(end, src, k);
    end.add(k).write(U::NUL);
}

/// `_strrev` (D435): the bytes reversed in place. It does not validate `s` (a
/// NULL string is an access violation; Learn names parameter validation for
/// `_mbsrev` only).
pub fn strrev(s: GuestPtr<u8>) -> GuestPtr<u8> {
    reverse(s, strlen(s));
    s
}

/// The `n` units at `s` in the opposite order.
fn reverse<U: Unit>(s: GuestPtr<U>, n: usize) {
    for i in 0..n / 2 {
        let (first, last) = (s.add(i), s.add(n - 1 - i));
        let (a, b) = (first.read(), last.read());
        first.write(b);
        last.write(a);
    }
}

/// `_wcsrev` (D865): the units reversed in place, the terminator kept; no
/// parameter validation (Learn, as `_strrev`).
pub fn wcsrev(s: GuestPtr<u16>) -> GuestPtr<u16> {
    reverse(s, wlen(s));
    s
}

/// `strcpy`, of `len` units: the NUL is not `src`'s, which the program may have written over
/// since they were counted.
fn copy_whole<U: Unit>(dst: GuestPtr<U>, src: GuestPtr<U>, len: usize) {
    copy_units(dst, src, len);
    dst.add(len).write(U::NUL);
}

/// `strcpy`.
pub fn strcpy(dst: GuestPtr<u8>, src: GuestPtr<u8>) -> GuestPtr<u8> {
    copy_whole(dst, src, strlen(src));
    dst
}

/// `strcat`.
pub fn strcat(dst: GuestPtr<u8>, src: GuestPtr<u8>) -> GuestPtr<u8> {
    strcpy(dst.add(strlen(dst)), src);
    dst
}

/// `wcscpy`.
pub fn wcscpy(dst: GuestPtr<u16>, src: GuestPtr<u16>) -> GuestPtr<u16> {
    copy_whole(dst, src, wlen(src));
    dst
}

/// `wcscat`.
pub fn wcscat(dst: GuestPtr<u16>, src: GuestPtr<u16>) -> GuestPtr<u16> {
    wcscpy(dst.add(wlen(dst)), src);
    dst
}

/// `strncpy` and `wcsncpy`: pads with NULs up to `n` units.
pub fn ncpy<U: Unit>(dst: GuestPtr<U>, src: GuestPtr<U>, n: usize) -> GuestPtr<U> {
    let k = length_within(src, n);
    copy_units(dst, src, k);
    ptr::fill(dst.add(k).addr(), (size_of::<U>() * (n - k)) as u64, 0);
    dst
}

/// `wcsncpy`.
pub fn wcsncpy(dst: GuestPtr<u16>, src: GuestPtr<u16>, n: usize) -> GuestPtr<u16> {
    ncpy(dst, src, n)
}

/// `wcsncat` (D1271): at most `count` units and a NUL after `dst`'s.
pub fn wcsncat(dst: GuestPtr<u16>, src: GuestPtr<u16>, count: usize) -> GuestPtr<u16> {
    append(dst.add(wlen(dst)), src, count);
    dst
}

/// `wcschr`: the terminator counts.
pub fn wcschr(s: GuestPtr<u16>, c: u16) -> GuestPtr<u16> {
    let mut p = s;
    loop {
        let u = p.read();
        if u == c {
            return p;
        }
        if u == 0 {
            return GuestPtr::null();
        }
        p = p.add(1);
    }
}

/// `wcsrchr`: the terminator counts.
pub fn wcsrchr(s: GuestPtr<u16>, c: u16) -> GuestPtr<u16> {
    (0..=wlen(s)).rev().map(|i| s.add(i)).find(|p| p.read() == c).unwrap_or(GuestPtr::null())
}

/// `wcsspn` (D865): no parameter validation (Learn).
pub fn wcsspn(s: GuestPtr<u16>, set: GuestPtr<u16>) -> usize {
    wide_scan(s, |c| !in_wide_set(set, c))
}

/// `wcscspn` (D865): no parameter validation (Learn).
pub fn wcscspn(s: GuestPtr<u16>, set: GuestPtr<u16>) -> usize {
    wide_scan(s, |c| in_wide_set(set, c))
}

/// `wcspbrk` (D865): NULL when no unit of `s` is in the set; no parameter
/// validation (Learn).
pub fn wcspbrk(s: GuestPtr<u16>, set: GuestPtr<u16>) -> GuestPtr<u16> {
    let at = s.add(wcscspn(s, set));
    if at.read() == 0 { GuestPtr::null() } else { at }
}

/// `_memccpy` (D1271, Learn "_memccpy"): bytes up to and including the first
/// `c`, at most `count`; the byte after the copied `c`, or NULL when there
/// was none.
pub fn memccpy(dst: GuestPtr<u8>, src: GuestPtr<u8>, c: i32, count: usize) -> GuestPtr<u8> {
    for i in 0..count {
        let b = src.add(i).read();
        dst.add(i).write(b);
        if b == c as u8 {
            return dst.add(i + 1);
        }
    }
    GuestPtr::null()
}
