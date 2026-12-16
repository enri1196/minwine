//! String, memory and character-class functions in the "C" locale (D107).
//!
//! Narrow strings are read as slices after an assembly `strlen`; wide
//! strings unit by unit, because guest buffers may be unaligned. Character
//! classes return UCRT's table bits (`_UPPER` 0x1, `_LOWER` 0x2, `_DIGIT`
//! 0x4, `_SPACE` 0x8, `_PUNCT` 0x10, `_CONTROL` 0x20, `_BLANK` 0x40, `_HEX`
//! 0x80, alphabetic 0x100) masked by the class asked for. Bytes above 0x7F
//! have no class in the "C" locale; wide characters above 0x7F are
//! classified by Unicode (partial: Windows uses its own NLS tables).

use core::sync::atomic::{AtomicU16, Ordering};

use crt::locale::Locale;
use guest_common::ptr::{self, GuestPtr};

use crate::errno::{self, EINVAL, ERANGE, State};
use crate::ptr::{cstr, strlen};
use crate::{heap, invalid};

const UPPER: u32 = 0x1;
const LOWER: u32 = 0x2;
const DIGIT: u32 = 0x4;
const SPACE: u32 = 0x8;
const PUNCT: u32 = 0x10;
const CONTROL: u32 = 0x20;
const BLANK: u32 = 0x40;
const HEX: u32 = 0x80;
const ALPHA: u32 = 0x100 | UPPER | LOWER;

/// The table bits of `c` (0 to 0x7F) in the "C" locale.
fn class(c: u32) -> u32 {
    match c {
        0x09..=0x0d => SPACE | CONTROL,
        0x00..=0x1f | 0x7f => CONTROL,
        0x20 => SPACE | BLANK,
        0x30..=0x39 => DIGIT | HEX,
        0x41..=0x46 => 0x100 | UPPER | HEX,
        0x47..=0x5a => 0x100 | UPPER,
        0x61..=0x66 => 0x100 | LOWER | HEX,
        0x67..=0x7a => 0x100 | LOWER,
        0x21..=0x7e => PUNCT,
        _ => 0,
    }
}

/// Unicode classification for wide characters above 0x7F.
fn wide_class(c: u32) -> u32 {
    if c < 0x80 {
        return class(c);
    }
    let Some(ch) = char::from_u32(c) else { return 0 };
    let mut m = 0;
    if ch.is_uppercase() {
        m |= 0x100 | UPPER;
    } else if ch.is_lowercase() {
        m |= 0x100 | LOWER;
    } else if ch.is_alphabetic() {
        m |= 0x100;
    }
    if ch.is_whitespace() {
        m |= SPACE;
        if c == 0xa0 || ch == '\u{3000}' {
            m |= BLANK;
        }
    }
    if ch.is_control() {
        m |= CONTROL;
    }
    if m == 0 && !ch.is_numeric() && c != 0xad {
        m |= PUNCT;
    }
    if ch.is_numeric() && ch.is_ascii_digit() {
        m |= DIGIT;
    }
    m
}

/// The class bits of byte `c` in state `st`'s `LC_CTYPE` locale: bytes
/// above 0x7F have classes only in a code page 1252 locale (r1
/// `locale-os-isalpha-e4` 0 in the OS state's "C").
fn narrow(st: State, c: i32, mask: u32) -> i32 {
    narrow_at(crate::locale::state_in(st).get(2), c, mask)
}

/// [`narrow`] in the `LC_CTYPE` locale `ctype` (D895: a `_locale_t`'s).
fn narrow_at(ctype: Locale, c: i32, mask: u32) -> i32 {
    if (0..0x80).contains(&c) {
        return (class(c as u32) & mask) as i32;
    }
    if (0x80..=0xff).contains(&c) && ctype.codepage() == 1252 {
        let u = rtl::cp1252::to_unicode(c as u8);
        return (wide_class(u32::from(u)) & mask) as i32;
    }
    0
}

/// `__pctype_func`'s tables, indexed from -128 to 255 as UCRT's: the
/// "C" locale's and code page 1252's, both from [`narrow`]'s classes.
/// Entry -1 (EOF) and the negative ones a signed `char` reaches are 0, as
/// for bytes above 0x7F in the "C" locale.
const PCTYPE_LEN: usize = 384;
#[allow(clippy::declare_interior_mutable_const)]
const PCTYPE_ZERO: AtomicU16 = AtomicU16::new(0);
static PCTYPE_C: [AtomicU16; PCTYPE_LEN] = [PCTYPE_ZERO; PCTYPE_LEN];
static PCTYPE_1252: [AtomicU16; PCTYPE_LEN] = [PCTYPE_ZERO; PCTYPE_LEN];

/// Called from `DLL_PROCESS_ATTACH`: fills the `__pctype_func` tables and
/// `__pwctype_func`'s (D894).
pub fn init() {
    for c in 0..256usize {
        let ascii = if c < 0x80 { class(c as u32) } else { 0 };
        PCTYPE_C[128 + c].store(ascii as u16, Ordering::Relaxed);
        let cp1252 = if c < 0x80 { ascii } else { wide_class(u32::from(rtl::cp1252::to_unicode(c as u8))) };
        PCTYPE_1252[128 + c].store(cp1252 as u16, Ordering::Relaxed);
        PWCTYPE[c].store(wide_class(c as u32) as u16, Ordering::Relaxed);
    }
}

twin! {
    /// `const unsigned short *__pctype_func(void)`: the current locale's
    /// character-class table, indexable from -1 (EOF) to 255.
    __pctype_func, _o___pctype_func => pctype_in() -> u64
}

fn pctype_in(st: State) -> u64 {
    pctype_of(crate::locale::codepage_in(st))
}

/// The `__pctype_func` table of an `LC_CTYPE` code page (a `_locale_t`'s
/// too, D892): entry 0 at the address, -128 to -1 before it.
pub(crate) fn pctype_of(codepage: u32) -> u64 {
    let table = if codepage == 1252 { &PCTYPE_1252 } else { &PCTYPE_C };
    &table[128] as *const AtomicU16 as u64
}

/// Each narrow class function and its OS-mode twin, which reads the OS
/// state's locale (D889).
macro_rules! ctype {
    ($($name:ident, $o_name:ident = $mask:expr;)*) => {$(
        #[doc = concat!("`int ", stringify!($name), "(int c)`")]
        #[unsafe(no_mangle)]
        pub extern "C" fn $name(c: i32) -> i32 {
            narrow(State::App, c, $mask)
        }

        #[doc = concat!("`", stringify!($name), "`'s OS-mode twin: the OS state's locale (D889).")]
        #[unsafe(no_mangle)]
        pub extern "C" fn $o_name(c: i32) -> i32 {
            narrow(State::Os, c, $mask)
        }
    )*};
}

ctype! {
    isalpha, _o_isalpha = ALPHA;
    isupper, _o_isupper = UPPER;
    islower, _o_islower = LOWER;
    isdigit, _o_isdigit = DIGIT;
    isxdigit, _o_isxdigit = HEX;
    isspace, _o_isspace = SPACE;
    ispunct, _o_ispunct = PUNCT;
    isalnum, _o_isalnum = ALPHA | DIGIT;
    isprint, _o_isprint = BLANK | PUNCT | ALPHA | DIGIT;
    isgraph, _o_isgraph = PUNCT | ALPHA | DIGIT;
    iscntrl, _o_iscntrl = CONTROL;
}

twin! {
    /// `int isblank(int c)`: space and tab.
    isblank, _o_isblank => isblank_in(c: i32) -> i32
}

fn isblank_in(st: State, c: i32) -> i32 {
    if c == 0x09 { BLANK as i32 } else { narrow(st, c, BLANK) }
}

twin! {
    /// `int _isctype(int c, int mask)`
    _isctype, _o__isctype => isctype_in(c: i32, mask: i32) -> i32
}

fn isctype_in(st: State, c: i32, mask: i32) -> i32 {
    isctype_l_in(st, c, mask, 0)
}

// The `_l` forms of the class and case functions (D895): their plain
// function's core in the `_locale_t`'s `LC_CTYPE` locale, or in the calling
// state's for NULL; the plain function is that core with NULL.

twin! {
    /// `int _isctype_l(int c, int mask, _locale_t locale)` (D895)
    _isctype_l, _o__isctype_l => isctype_l_in(c: i32, mask: i32, locale: u64) -> i32
}

fn isctype_l_in(st: State, c: i32, mask: i32, locale: u64) -> i32 {
    narrow_at(crate::locale::ctype_of(st, locale), c, mask as u32)
}

/// `_LEADBYTE`: a multibyte lead byte's class bit.
const LEADBYTE: u32 = 0x8000;

twin! {
    /// `int _isleadbyte_l(int c, _locale_t locale)` (D895, Learn
    /// "isleadbyte, _isleadbyte_l"): the `_LEADBYTE` bit of `(unsigned
    /// char)c` in the locale's class table. No `LC_CTYPE` code page minwine
    /// has ("C", 1252, UTF-8) is a double-byte one, so no byte has it
    /// (inferred for UTF-8: its `GetCPInfo` names no lead-byte ranges).
    _isleadbyte_l, _o__isleadbyte_l => isleadbyte_l_in(c: i32, locale: u64) -> i32
}

fn isleadbyte_l_in(st: State, c: i32, locale: u64) -> i32 {
    narrow_at(crate::locale::ctype_of(st, locale), c & 0xff, LEADBYTE)
}

twin! {
    /// `int tolower(int c)`
    tolower, _o_tolower => tolower_in(c: i32) -> i32
}

fn tolower_in(st: State, c: i32) -> i32 {
    tolower_at(crate::locale::state_in(st).get(2), c)
}

twin! {
    /// `int _tolower_l(int c, _locale_t locale)` (D895)
    _tolower_l, _o__tolower_l => tolower_l_in(c: i32, locale: u64) -> i32
}

fn tolower_l_in(st: State, c: i32, locale: u64) -> i32 {
    tolower_at(crate::locale::ctype_of(st, locale), c)
}

/// `tolower` in the `LC_CTYPE` locale `ctype`.
fn tolower_at(ctype: Locale, c: i32) -> i32 {
    if (0x41..=0x5a).contains(&c) { c + 0x20 } else { case_byte(ctype, c, false) }
}

twin! {
    /// `int toupper(int c)`
    toupper, _o_toupper => toupper_in(c: i32) -> i32
}

fn toupper_in(st: State, c: i32) -> i32 {
    toupper_at(crate::locale::state_in(st).get(2), c)
}

twin! {
    /// `int _toupper_l(int c, _locale_t locale)` (D895)
    _toupper_l, _o__toupper_l => toupper_l_in(c: i32, locale: u64) -> i32
}

fn toupper_l_in(st: State, c: i32, locale: u64) -> i32 {
    toupper_at(crate::locale::ctype_of(st, locale), c)
}

/// `toupper` in the `LC_CTYPE` locale `ctype`.
fn toupper_at(ctype: Locale, c: i32) -> i32 {
    if (0x61..=0x7a).contains(&c) { c - 0x20 } else { case_byte(ctype, c, true) }
}

/// A byte above 0x7F maps only in a code page 1252 locale (r1
/// `locale-os-toupper-e4` 228 in the OS state's "C").
fn case_byte(ctype: Locale, c: i32, upper: bool) -> i32 {
    if !(128..=255).contains(&c) || ctype.codepage() != 1252 {
        return c;
    }
    let u = rtl::cp1252::to_unicode(c as u8);
    let mapped = wide_case_at(ctype, u, upper);
    rtl::cp1252::from_unicode(mapped).map(i32::from).unwrap_or(c)
}

/// `int _tolower(int c)`: no range check.
#[unsafe(no_mangle)]
pub extern "C" fn _tolower(c: i32) -> i32 {
    c + 0x20
}

/// `int _toupper(int c)`: no range check.
#[unsafe(no_mangle)]
pub extern "C" fn _toupper(c: i32) -> i32 {
    c - 0x20
}

twin! {
    /// `int iswctype(wint_t c, wctype_t mask)`: Unicode classes in every
    /// locale, "C" included (r1 `locale-c-iswalpha-e4` and
    /// `locale-c-o-iswalpha-e4` 1), so the twin reads no locale either.
    iswctype, _o_iswctype => iswctype_in(c: u16, mask: u16) -> i32
}

fn iswctype_in(_st: State, c: u16, mask: u16) -> i32 {
    if c == 0xffff { 0 } else { (wide_class(u32::from(c)) & u32::from(mask)) as i32 }
}

twin_l! {
    /// `int _iswctype_l(wint_t c, wctype_t mask, _locale_t locale)` (D895):
    /// `iswctype`, whose Unicode classes no locale changes (D889).
    _iswctype_l, _o__iswctype_l => iswctype_in(c: u16, mask: u16) -> i32
}

/// `wctype_t wctype(const char *property)` (D738): the mask of one of the
/// twelve C class names for `iswctype`, 0 for any other name. A NULL name
/// faults, as `strcmp` would (inferred).
#[unsafe(no_mangle)]
pub extern "C" fn wctype(name: u64) -> u16 {
    crt::classification::wctype(cstr(name))
}

/// Each wide class function and its OS-mode twin (D889).
macro_rules! wctype {
    ($($name:ident, $o_name:ident = $mask:expr;)*) => {$(
        #[doc = concat!("`int ", stringify!($name), "(wint_t c)`")]
        #[unsafe(no_mangle)]
        pub extern "C" fn $name(c: u16) -> i32 {
            iswctype_in(State::App, c, ($mask) as u16)
        }

        #[doc = concat!("`", stringify!($name), "`'s OS-mode twin (D889).")]
        #[unsafe(no_mangle)]
        pub extern "C" fn $o_name(c: u16) -> i32 {
            iswctype_in(State::Os, c, ($mask) as u16)
        }
    )*};
}

wctype! {
    iswalpha, _o_iswalpha = ALPHA;
    iswupper, _o_iswupper = UPPER;
    iswlower, _o_iswlower = LOWER;
    iswdigit, _o_iswdigit = DIGIT;
    iswxdigit, _o_iswxdigit = HEX;
    iswspace, _o_iswspace = SPACE;
    iswpunct, _o_iswpunct = PUNCT;
    iswalnum, _o_iswalnum = ALPHA | DIGIT;
    iswprint, _o_iswprint = BLANK | PUNCT | ALPHA | DIGIT;
    iswgraph, _o_iswgraph = PUNCT | ALPHA | DIGIT;
    iswcntrl, _o_iswcntrl = CONTROL;
}

twin! {
    /// `wint_t towlower(wint_t c)`: the case mapping of state's
    /// `LC_CTYPE` locale ([`wide_case`]).
    towlower, _o_towlower => towlower_in(c: u16) -> u16
}

fn towlower_in(st: State, c: u16) -> u16 {
    wide_case(st, c, false)
}

twin! {
    /// `wint_t towupper(wint_t c)`: as `towlower`.
    towupper, _o_towupper => towupper_in(c: u16) -> u16
}

fn towupper_in(st: State, c: u16) -> u16 {
    wide_case(st, c, true)
}

twin! {
    /// `wint_t _towlower_l(wint_t c, _locale_t locale)` (D895)
    _towlower_l, _o__towlower_l => towlower_l_in(c: u16, locale: u64) -> u16
}

fn towlower_l_in(st: State, c: u16, locale: u64) -> u16 {
    wide_case_at(crate::locale::ctype_of(st, locale), c, false)
}

twin! {
    /// `wint_t _towupper_l(wint_t c, _locale_t locale)` (D895)
    _towupper_l, _o__towupper_l => towupper_l_in(c: u16, locale: u64) -> u16
}

fn towupper_l_in(st: State, c: u16, locale: u64) -> u16 {
    wide_case_at(crate::locale::ctype_of(st, locale), c, true)
}

/// The wide case mapping in state `st`'s `LC_CTYPE` locale (D889).
pub fn wide_case(st: State, c: u16, upper: bool) -> u16 {
    wide_case_at(crate::locale::state_in(st).get(2), c, upper)
}

/// The wide case mapping in the `LC_CTYPE` locale `ctype` (D889, D895): in
/// "C" only A to Z and a to z map (r1 `locale-c-towlower-c4` and
/// `locale-c-o-towlower-c4` 196; `towupper` and the units above U+00FF
/// inferred from them); in the other locales the Unicode simple mapping
/// (partial: Windows uses its own NLS tables).
pub(crate) fn wide_case_at(ctype: Locale, c: u16, upper: bool) -> u16 {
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

// ------------------------------------------------------------ narrow strings

fn sign(o: core::cmp::Ordering) -> i32 {
    o as i32
}

/// `int strcmp(const char *a, const char *b)`
#[unsafe(no_mangle)]
pub extern "C" fn strcmp(a: u64, b: u64) -> i32 {
    sign(cstr(a).cmp(cstr(b)))
}

/// `int strncmp(const char *a, const char *b, size_t n)`
#[unsafe(no_mangle)]
pub extern "C" fn strncmp(a: u64, b: u64, n: u64) -> i32 {
    let (a, b) = (bounded(a, n), bounded(b, n));
    sign(a.cmp(b))
}

/// The string at `addr`, at most `n` bytes.
fn bounded<'a>(addr: u64, n: u64) -> &'a [u8] {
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

fn fold(a: &[u8], b: &[u8]) -> i32 {
    let l = |c: &u8| c.to_ascii_lowercase();
    sign(a.iter().map(l).cmp(b.iter().map(l)))
}

/// `_NLSCMPERROR`.
const NLSCMPERROR: i32 = i32::MAX;

// The case-insensitive and collating compares and their OS-mode twins
// (D888 moved them to the locale class; D889). Ours fold A to Z only and
// collate by code unit in every locale (partial, as the plain functions:
// r1 `locale-app-stricmp-e4-c4` 0 under de-DE, a locale ours lacks), so the
// twins differ from the plain functions in their errno and handler only.
twin! {
    /// `int _stricmp(const char *a, const char *b)`
    _stricmp, _o__stricmp => stricmp_in(a: u64, b: u64) -> i32
}

fn stricmp_in(st: State, a: u64, b: u64) -> i32 {
    if a == 0 || b == 0 {
        return invalid::fail_in(st, NLSCMPERROR);
    }
    fold(cstr(a), cstr(b))
}

twin! {
    /// `int _strnicmp(const char *a, const char *b, size_t n)`
    _strnicmp, _o__strnicmp => strnicmp_in(a: u64, b: u64, n: u64) -> i32
}

fn strnicmp_in(st: State, a: u64, b: u64, n: u64) -> i32 {
    if n == 0 {
        return 0;
    }
    if a == 0 || b == 0 {
        return invalid::fail_in(st, NLSCMPERROR);
    }
    fold(bounded(a, n), bounded(b, n))
}

twin! {
    /// `int _memicmp(const void *a, const void *b, size_t count)` (D892):
    /// the first `count` bytes, NULs included, folded as `_strnicmp` folds
    /// them (A to Z, D889); a count of 0 is 0, a NULL buffer otherwise an
    /// invalid parameter, `_NLSCMPERROR` with `EINVAL` (Learn "_memicmp,
    /// _memicmp_l").
    _memicmp, _o__memicmp => memicmp_in(a: u64, b: u64, n: u64) -> i32
}

fn memicmp_in(st: State, a: u64, b: u64, n: u64) -> i32 {
    if n == 0 {
        return 0;
    }
    if a == 0 || b == 0 {
        return invalid::fail_in(st, NLSCMPERROR);
    }
    fold(ptr::bytes(a, n as usize), ptr::bytes(b, n as usize))
}

// The compares' `_l` forms (D895): their plain function's core, which folds
// A to Z and orders by code unit in every locale minwine has (D889), so the
// `_locale_t` is not read; the twins report in the OS state.

twin_l! {
    /// `int _stricmp_l(const char *a, const char *b, _locale_t locale)`
    _stricmp_l, _o__stricmp_l => stricmp_in(a: u64, b: u64) -> i32
}

twin_l! {
    /// `int _strnicmp_l(const char *a, const char *b, size_t n, _locale_t
    /// locale)`
    _strnicmp_l, _o__strnicmp_l => strnicmp_in(a: u64, b: u64, n: u64) -> i32
}

twin_l! {
    /// `int _memicmp_l(const void *a, const void *b, size_t count, _locale_t
    /// locale)`
    _memicmp_l, _o__memicmp_l => memicmp_in(a: u64, b: u64, n: u64) -> i32
}

/// `size_t strnlen(const char *s, size_t n)`
#[unsafe(no_mangle)]
pub extern "C" fn strnlen(s: u64, n: u64) -> u64 {
    bounded(s, n).len() as u64
}

/// `char *strcpy(char *dst, const char *src)`
#[unsafe(no_mangle)]
pub extern "C" fn strcpy(dst: u64, src: u64) -> u64 {
    ptr::copy(dst, src, strlen(src) as u64 + 1);
    dst
}

/// `char *strncpy(char *dst, const char *src, size_t n)`: pads with NULs.
#[unsafe(no_mangle)]
pub extern "C" fn strncpy(dst: u64, src: u64, n: u64) -> u64 {
    let k = bounded(src, n).len() as u64;
    ptr::copy(dst, src, k);
    ptr::fill(dst + k, n - k, 0);
    dst
}

/// `char *strcat(char *dst, const char *src)`
#[unsafe(no_mangle)]
pub extern "C" fn strcat(dst: u64, src: u64) -> u64 {
    strcpy(dst + strlen(dst) as u64, src);
    dst
}

/// `char *strncat(char *dst, const char *src, size_t n)`
#[unsafe(no_mangle)]
pub extern "C" fn strncat(dst: u64, src: u64, n: u64) -> u64 {
    let end = dst + strlen(dst) as u64;
    let k = bounded(src, n).len() as u64;
    ptr::copy(end, src, k);
    GuestPtr::<u8>::new(end).add(k as usize).write(0);
    dst
}

/// `char *strchr(const char *s, int c)`: the terminator counts.
#[unsafe(no_mangle)]
pub extern "C" fn strchr(s: u64, c: i32) -> u64 {
    let c = c as u8;
    let t = cstr(s);
    if c == 0 {
        return s + t.len() as u64;
    }
    t.iter().position(|&b| b == c).map_or(0, |i| s + i as u64)
}

/// `char *strrchr(const char *s, int c)`
#[unsafe(no_mangle)]
pub extern "C" fn strrchr(s: u64, c: i32) -> u64 {
    let c = c as u8;
    let t = cstr(s);
    if c == 0 {
        return s + t.len() as u64;
    }
    t.iter().rposition(|&b| b == c).map_or(0, |i| s + i as u64)
}

/// `char *strstr(const char *s, const char *sub)`
#[unsafe(no_mangle)]
pub extern "C" fn strstr(s: u64, sub: u64) -> u64 {
    let (h, n) = (cstr(s), cstr(sub));
    if n.is_empty() {
        return s;
    }
    h.windows(n.len()).position(|w| w == n).map_or(0, |i| s + i as u64)
}

/// `void *memchr(const void *s, int c, size_t n)`
#[unsafe(no_mangle)]
pub extern "C" fn memchr(s: u64, c: i32, n: u64) -> u64 {
    if n == 0 {
        return 0;
    }
    ptr::bytes(s, n as usize).iter().position(|&b| b == c as u8).map_or(0, |i| s + i as u64)
}

fn set_of(addr: u64) -> [bool; 256] {
    let mut set = [false; 256];
    for &b in cstr(addr) {
        set[usize::from(b)] = true;
    }
    set
}

/// `size_t strspn(const char *s, const char *accept)`
#[unsafe(no_mangle)]
pub extern "C" fn strspn(s: u64, accept: u64) -> u64 {
    let set = set_of(accept);
    cstr(s).iter().take_while(|&&b| set[usize::from(b)]).count() as u64
}

/// `size_t strcspn(const char *s, const char *reject)`
#[unsafe(no_mangle)]
pub extern "C" fn strcspn(s: u64, reject: u64) -> u64 {
    let set = set_of(reject);
    cstr(s).iter().take_while(|&&b| !set[usize::from(b)]).count() as u64
}

/// `char *strpbrk(const char *s, const char *accept)`
#[unsafe(no_mangle)]
pub extern "C" fn strpbrk(s: u64, accept: u64) -> u64 {
    let set = set_of(accept);
    cstr(s).iter().position(|&b| set[usize::from(b)]).map_or(0, |i| s + i as u64)
}

/// `char *_strrev(char *s)` (D435): the bytes reversed in place. It does
/// not validate `s` (a NULL string is an access violation; Learn names
/// parameter validation for `_mbsrev` only).
#[unsafe(no_mangle)]
pub extern "C" fn _strrev(s: u64) -> u64 {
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

/// `_strlwr`/`_strupr` (D435): each byte through the locale's `tolower` or
/// `toupper` (ASCII in the "C" locale, cp1252's letters in a 1252
/// locale). A NULL string is an invalid parameter: NULL and `EINVAL`.
/// The `_l` forms (D895) map in the `_locale_t`'s `LC_CTYPE` locale, or the
/// calling state's for NULL; the plain functions are them with NULL.
fn map_case_in_place(st: State, s: u64, upper: bool, locale: u64) -> u64 {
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

twin! {
    /// `char *_strlwr(char *s)`
    _strlwr, _o__strlwr => strlwr_in(s: u64) -> u64
}

fn strlwr_in(st: State, s: u64) -> u64 {
    strlwr_l_in(st, s, 0)
}

twin! {
    /// `char *_strlwr_l(char *s, _locale_t locale)` (D895)
    _strlwr_l, _o__strlwr_l => strlwr_l_in(s: u64, locale: u64) -> u64
}

fn strlwr_l_in(st: State, s: u64, locale: u64) -> u64 {
    map_case_in_place(st, s, false, locale)
}

twin! {
    /// `char *_strupr(char *s)`
    _strupr, _o__strupr => strupr_in(s: u64) -> u64
}

fn strupr_in(st: State, s: u64) -> u64 {
    strupr_l_in(st, s, 0)
}

twin! {
    /// `char *_strupr_l(char *s, _locale_t locale)` (D895)
    _strupr_l, _o__strupr_l => strupr_l_in(s: u64, locale: u64) -> u64
}

fn strupr_l_in(st: State, s: u64, locale: u64) -> u64 {
    map_case_in_place(st, s, true, locale)
}

/// `_strlwr_s` and `_strupr_s` (D894): `_wcslwr_s`'s checks
/// (`crt::secure::in_place`: a NULL string or a size of 0 `EINVAL`, a string
/// not terminated within its size `EINVAL` and emptied, each with the
/// handler), then each byte as `_strlwr`/`_strupr` maps it in the state's
/// locale.
fn narrow_case_s(st: State, s: u64, size: u64, upper: bool, locale: u64) -> i32 {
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

fn strlwr_s_in(st: State, s: u64, size: u64) -> i32 {
    strlwr_s_l_in(st, s, size, 0)
}

twin! {
    /// `errno_t _strlwr_s(char *str, size_t numberOfElements)` (D894)
    _strlwr_s, _o__strlwr_s => strlwr_s_in(s: u64, size: u64) -> i32
}

fn strlwr_s_l_in(st: State, s: u64, size: u64, locale: u64) -> i32 {
    narrow_case_s(st, s, size, false, locale)
}

twin! {
    /// `errno_t _strlwr_s_l(char *str, size_t numberOfElements, _locale_t
    /// locale)` (D895)
    _strlwr_s_l, _o__strlwr_s_l => strlwr_s_l_in(s: u64, size: u64, locale: u64) -> i32
}

fn strupr_s_in(st: State, s: u64, size: u64) -> i32 {
    strupr_s_l_in(st, s, size, 0)
}

twin! {
    /// `errno_t _strupr_s(char *str, size_t numberOfElements)` (D894)
    _strupr_s, _o__strupr_s => strupr_s_in(s: u64, size: u64) -> i32
}

fn strupr_s_l_in(st: State, s: u64, size: u64, locale: u64) -> i32 {
    narrow_case_s(st, s, size, true, locale)
}

twin! {
    /// `errno_t _strupr_s_l(char *str, size_t numberOfElements, _locale_t
    /// locale)` (D895)
    _strupr_s_l, _o__strupr_s_l => strupr_s_l_in(s: u64, size: u64, locale: u64) -> i32
}

// The multibyte-code-page functions and their OS-mode twins (D888, D890):
// each reads its CRT state's own `_setmbcp` page (`locale::mbcp_in`), maps
// single bytes through that state's `tolower`/`toupper`, and reports
// through that state's `errno` and handler.

twin! {
    /// `int _ismbblead(unsigned int c)` (D435, D890): nonzero (1) for a lead
    /// byte of the state's multibyte code page, 0 (single-byte) at start (r1
    /// `settings-app-ismbblead-81 0`); after `_setmbcp(932)` 0x81 leads for
    /// the application and not for the OS state (r1
    /// `settings-app-ismbblead-81-932 1`,
    /// `settings-os-ismbblead-81-after-app-932 0`).
    _ismbblead, _o__ismbblead => ismbblead_in(c: u32) -> i32
}

fn ismbblead_in(st: State, c: u32) -> i32 {
    i32::from(crt::classification::mbb_lead(crate::locale::mbcp_in(st), c))
}

/// The lead-byte test of state `st`'s multibyte code page (`_ismbblead`'s).
fn mb_lead(st: State) -> impl Fn(u8) -> bool + Copy {
    let cp = crate::locale::mbcp_in(st);
    move |b| crt::classification::mbb_lead(cp, u32::from(b))
}

twin! {
    /// `unsigned char *_mbschr(const unsigned char *str, unsigned int c)`
    /// (D796), Learn "strchr, wcschr, _mbschr": the first character equal to
    /// `c` (a lead byte and its trail byte as `lead << 8 | trail`), the
    /// terminator included; NULL when there is none. A NULL string is an
    /// invalid parameter (NULL, `EINVAL`). A lead byte followed by the
    /// terminator ends the search with NULL (inferred: an incomplete character
    /// matches nothing).
    _mbschr, _o__mbschr => mbschr_in(s: u64, c: u32) -> u64
}

fn mbschr_in(st: State, s: u64, c: u32) -> u64 {
    if s == 0 {
        return invalid::fail_in(st, 0);
    }
    let lead = mb_lead(st);
    let p = GuestPtr::<u8>::new(s);
    let mut i = 0usize;
    loop {
        let b = p.add(i).read();
        if b != 0 && lead(b) {
            let trail = p.add(i + 1).read();
            if trail == 0 {
                return 0;
            }
            if (u32::from(b) << 8 | u32::from(trail)) == c {
                return s + i as u64;
            }
            i += 2;
            continue;
        }
        if u32::from(b) == c {
            return s + i as u64;
        }
        if b == 0 {
            return 0;
        }
        i += 1;
    }
}

twin! {
    /// `unsigned char *_mbsnbcpy(unsigned char *dest, const unsigned char
    /// *src, size_t count)` (D796), Learn "_mbsnbcpy, _mbsnbcpy_l": copies
    /// `count` bytes of `src`; as `strncpy` (`_tcsncpy`'s mapping) a shorter
    /// source is padded with NULs to `count` and a longer one is not
    /// terminated. A two-byte character that `count` would split is not
    /// copied: its lead byte becomes a NUL (inferred; Learn only says the
    /// function recognizes multibyte characters). A NULL pointer is an invalid
    /// parameter (NULL, `EINVAL`).
    _mbsnbcpy, _o__mbsnbcpy => mbsnbcpy_in(dst: u64, src: u64, count: u64) -> u64
}

fn mbsnbcpy_in(st: State, dst: u64, src: u64, count: u64) -> u64 {
    if dst == 0 || src == 0 {
        return invalid::fail_in(st, 0);
    }
    let lead = mb_lead(st);
    let (d, s) = (GuestPtr::<u8>::new(dst), GuestPtr::<u8>::new(src));
    let count = count as usize;
    let mut i = 0usize;
    while i < count {
        let b = s.add(i).read();
        if b == 0 {
            break;
        }
        if lead(b) {
            let trail = s.add(i + 1).read();
            if i + 1 == count || trail == 0 {
                // The character does not fit, or is incomplete.
                break;
            }
            d.add(i).write(b);
            d.add(i + 1).write(trail);
            i += 2;
            continue;
        }
        d.add(i).write(b);
        i += 1;
    }
    while i < count {
        d.add(i).write(0);
        i += 1;
    }
    dst
}

// ------------------------------------- multibyte strings (D865, mfc140u.dll)
//
// `crt::mbstring` decides over the bytes up to the terminator, the lead
// bytes `mb_lead`'s (the state's multibyte code page, D435, D890); single
// bytes map through the state's `tolower` and `toupper`. The functions that
// Learn says validate their parameters treat NULL as an invalid parameter
// (`EINVAL`).

/// A guest string, changed in place.
struct GuestBytes(u64);

impl crt::mbstring::Bytes for GuestBytes {
    fn get(&self, i: usize) -> u8 {
        GuestPtr::<u8>::new(self.0).add(i).read()
    }
    fn set(&mut self, i: usize, b: u8) {
        GuestPtr::<u8>::new(self.0).add(i).write(b)
    }
}

/// Byte `b` through state `st`'s `tolower` (`upper` false) or `toupper`.
fn case_of(st: State, b: u8, upper: bool) -> u8 {
    let c = i32::from(b);
    (if upper { toupper_in(st, c) } else { tolower_in(st, c) }) as u8
}

twin! {
    /// `size_t _mbsspn(const unsigned char *str, const unsigned char
    /// *strCharSet)`: NULL is `EINVAL` and 0 (Learn).
    _mbsspn, _o__mbsspn => mbsspn_in(s: u64, set: u64) -> u64
}

fn mbsspn_in(st: State, s: u64, set: u64) -> u64 {
    if s == 0 || set == 0 {
        return invalid::fail_in(st, 0);
    }
    crt::mbstring::spn(cstr(s), cstr(set), mb_lead(st)) as u64
}

twin! {
    /// `size_t _mbscspn(const unsigned char *str, const unsigned char
    /// *strCharSet)`: NULL is `EINVAL` and 0 (Learn "strcspn, ...: _mbscspn
    /// validates").
    _mbscspn, _o__mbscspn => mbscspn_in(s: u64, set: u64) -> u64
}

fn mbscspn_in(st: State, s: u64, set: u64) -> u64 {
    if s == 0 || set == 0 {
        return invalid::fail_in(st, 0);
    }
    crt::mbstring::cspn(cstr(s), cstr(set), mb_lead(st)) as u64
}

twin! {
    /// `unsigned char *_mbspbrk(const unsigned char *str, const unsigned char
    /// *strCharSet)`: NULL is `EINVAL` and NULL (Learn).
    _mbspbrk, _o__mbspbrk => mbspbrk_in(s: u64, set: u64) -> u64
}

fn mbspbrk_in(st: State, s: u64, set: u64) -> u64 {
    if s == 0 || set == 0 {
        return invalid::fail_in(st, 0);
    }
    crt::mbstring::pbrk(cstr(s), cstr(set), mb_lead(st)).map_or(0, |i| s + i as u64)
}

twin! {
    /// `unsigned char *_mbsrchr(const unsigned char *str, unsigned int c)`: the
    /// last character equal to `c` (a double-byte one as `lead << 8 | trail`),
    /// 0 the terminator; NULL is `EINVAL` and NULL (Learn).
    _mbsrchr, _o__mbsrchr => mbsrchr_in(s: u64, c: u32) -> u64
}

fn mbsrchr_in(st: State, s: u64, c: u32) -> u64 {
    if s == 0 {
        return invalid::fail_in(st, 0);
    }
    crt::mbstring::rchr(cstr(s), c, mb_lead(st)).map_or(0, |i| s + i as u64)
}

twin! {
    /// `unsigned char *_mbsstr(const unsigned char *str, const unsigned char
    /// *strSearch)`: a match starts on a character; NULL is `EINVAL` and NULL
    /// (Learn).
    _mbsstr, _o__mbsstr => mbsstr_in(s: u64, sub: u64) -> u64
}

fn mbsstr_in(st: State, s: u64, sub: u64) -> u64 {
    if s == 0 || sub == 0 {
        return invalid::fail_in(st, 0);
    }
    crt::mbstring::find(cstr(s), cstr(sub), mb_lead(st)).map_or(0, |i| s + i as u64)
}

twin! {
    /// `int _mbscmp(const unsigned char *string1, const unsigned char
    /// *string2)`: by character value; NULL is `EINVAL` and `_NLSCMPERROR`
    /// (Learn).
    _mbscmp, _o__mbscmp => mbscmp_in(a: u64, b: u64) -> i32
}

fn mbscmp_in(st: State, a: u64, b: u64) -> i32 {
    if a == 0 || b == 0 {
        return invalid::fail_in(st, NLSCMPERROR);
    }
    crt::mbstring::cmp(cstr(a), cstr(b), mb_lead(st), |c| c)
}

twin! {
    /// `int _mbsicmp(const unsigned char *string1, const unsigned char
    /// *string2)`: single bytes compared in lowercase (Learn), the state's
    /// `tolower`; NULL is `EINVAL` and `_NLSCMPERROR`.
    _mbsicmp, _o__mbsicmp => mbsicmp_in(a: u64, b: u64) -> i32
}

fn mbsicmp_in(st: State, a: u64, b: u64) -> i32 {
    if a == 0 || b == 0 {
        return invalid::fail_in(st, NLSCMPERROR);
    }
    crt::mbstring::cmp(cstr(a), cstr(b), mb_lead(st), |c| case_of(st, c, false))
}

twin! {
    /// `int _mbscoll(const unsigned char *string1, const unsigned char
    /// *string2)`: `_mbscmp`'s order, as `strcoll` is byte order in every
    /// locale minwine has (D764); NULL is `EINVAL` and `_NLSCMPERROR`.
    _mbscoll, _o__mbscoll => mbscmp_in(a: u64, b: u64) -> i32
}

twin! {
    /// `int _mbsicoll(const unsigned char *string1, const unsigned char
    /// *string2)`: `_mbsicmp`'s order, as `_mbscoll` is `_mbscmp`'s.
    _mbsicoll, _o__mbsicoll => mbsicmp_in(a: u64, b: u64) -> i32
}

twin! {
    /// `unsigned char *_mbsrev(unsigned char *str)`: the characters reversed in
    /// place, each double-byte character's bytes in order (Learn); an
    /// incomplete last character is cut (inferred). NULL is `EINVAL` and NULL
    /// (Learn).
    _mbsrev, _o__mbsrev => mbsrev_in(s: u64) -> u64
}

fn mbsrev_in(st: State, s: u64) -> u64 {
    if s == 0 {
        return invalid::fail_in(st, 0);
    }
    crt::mbstring::rev(&mut GuestBytes(s), strlen(s), mb_lead(st));
    s
}

/// `_mbslwr_s`/`_mbsupr_s`: `crt::secure::in_place`'s checks (as
/// `_wcslwr_s`), then each single-byte character through the state's
/// `tolower` or `toupper`.
fn mb_case_s(st: State, s: u64, size: u64, upper: bool) -> i32 {
    let len = if s != 0 && size != 0 { bounded(s, size).len() as u64 } else { 0 };
    if let Err(crt::secure::Outcome::Fail { errno: e, clear }) = crt::secure::in_place(s != 0, size, len) {
        if clear {
            ptr::write_u8(s, 0);
        }
        invalid::parameter_for(st);
        errno::set_in(st, e);
        return e;
    }
    crt::mbstring::map_case(&mut GuestBytes(s), len as usize, mb_lead(st), |b| case_of(st, b, upper));
    0
}

fn mbslwr_s_in(st: State, s: u64, size: u64) -> i32 {
    mb_case_s(st, s, size, false)
}

twin! {
    /// `errno_t _mbslwr_s(unsigned char *str, size_t numberOfElements)`
    _mbslwr_s, _o__mbslwr_s => mbslwr_s_in(s: u64, size: u64) -> i32
}

fn mbsupr_s_in(st: State, s: u64, size: u64) -> i32 {
    mb_case_s(st, s, size, true)
}

twin! {
    /// `errno_t _mbsupr_s(unsigned char *str, size_t numberOfElements)`
    _mbsupr_s, _o__mbsupr_s => mbsupr_s_in(s: u64, size: u64) -> i32
}

twin! {
    /// `unsigned char *_mbsinc(const unsigned char *current)`: the next
    /// character, two bytes past a lead byte (Learn). NULL is the invalid
    /// parameter with `EINVAL`; the answer is NULL (Learn says the function
    /// "returns EINVAL", which a pointer cannot be; NULL inferred).
    _mbsinc, _o__mbsinc => mbsinc_in(s: u64) -> u64
}

fn mbsinc_in(st: State, s: u64) -> u64 {
    if s == 0 {
        return invalid::fail_in(st, 0);
    }
    s + crt::mbstring::width(ptr::read_u8(s), mb_lead(st)) as u64
}

/// `int _ismbcspace(unsigned int c)`: nonzero (`_SPACE`, as `isspace`)
/// for 0x20 and 0x09 to 0x0D (Learn's "_ismbc routines" table).
#[unsafe(no_mangle)]
pub extern "C" fn _ismbcspace(c: u32) -> i32 {
    if crt::mbstring::mbc_space(c) { SPACE as i32 } else { 0 }
}

twin! {
    /// `wchar_t *_wcsupr(wchar_t *str)` (D796), Learn "_strupr, ..., _wcsupr":
    /// each unit through the locale's `towupper`, in place, the string
    /// returned. A NULL string is an invalid parameter: Learn says the
    /// original string (NULL) comes back with `EINVAL`.
    _wcsupr, _o__wcsupr => wcsupr_in(s: u64) -> u64
}

fn wcsupr_in(st: State, s: u64) -> u64 {
    wide_case_in_place(st, s, true, 0)
}

twin! {
    /// `wchar_t *_wcsupr_l(wchar_t *str, _locale_t locale)` (D895): `_wcsupr`
    /// in the `_locale_t`'s `LC_CTYPE` locale, or the calling state's for
    /// NULL.
    _wcsupr_l, _o__wcsupr_l => wcsupr_l_in(s: u64, locale: u64) -> u64
}

fn wcsupr_l_in(st: State, s: u64, locale: u64) -> u64 {
    wide_case_in_place(st, s, true, locale)
}

/// `_wcsupr` and `_wcslwr` (D796, D894) and their `_l` forms (D895): each
/// unit through the `towupper` or `towlower` of the `_locale_t`'s
/// `LC_CTYPE` locale (the calling state's for NULL), in place.
fn wide_case_in_place(st: State, s: u64, upper: bool, locale: u64) -> u64 {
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

twin! {
    /// `char *_strdup(const char *s)`: NULL gives NULL.
    _strdup, _o__strdup => strdup_in(s: u64) -> u64
}

fn strdup_in(st: State, s: u64) -> u64 {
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
fn tok(s: u64, delim: u64, ctx: u64) -> u64 {
    let set = set_of(delim);
    let mut p = if s != 0 { s } else { ptr::read_u64(ctx) };
    if p == 0 {
        return 0;
    }
    while ptr::read_u8(p) != 0 && set[usize::from(ptr::read_u8(p))] {
        p += 1;
    }
    if ptr::read_u8(p) == 0 {
        ptr::write_u64(ctx, 0);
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
    ptr::write_u64(ctx, p);
    start
}

fn strtok_in(st: State, s: u64, delim: u64) -> u64 {
    if delim == 0 {
        return invalid::fail_in(st, 0);
    }
    tok(s, delim, st.strtok().addr())
}

twin! {
    /// `char *strtok(char *s, const char *delim)`: the position is kept per
    /// thread. The twin keeps the OS state's own (D888, r1 `token-*`). A
    /// NULL `s` with no position saved is NULL in both; Windows' twin
    /// faults there (r1 `family-exception-token`), ours does as the plain
    /// function does for a fresh position.
    strtok, _o_strtok => strtok_in(s: u64, delim: u64) -> u64
}

twin! {
    /// `char *strtok_s(char *s, const char *delim, char **context)`
    strtok_s, _o_strtok_s => strtok_s_in(s: u64, delim: u64, context: u64) -> u64
}

fn strtok_s_in(st: State, s: u64, delim: u64, context: u64) -> u64 {
    if delim == 0 || context == 0 || (s == 0 && ptr::read_u64(context) == 0) {
        return invalid::fail_in(st, 0);
    }
    tok(s, delim, context)
}

/// Windows' `strerror` messages, by `errno`.
const MESSAGES: [&[u8]; 43] = [
    b"No error\0",
    b"Operation not permitted\0",
    b"No such file or directory\0",
    b"No such process\0",
    b"Interrupted function call\0",
    b"Input/output error\0",
    b"No such device or address\0",
    b"Arg list too long\0",
    b"Exec format error\0",
    b"Bad file descriptor\0",
    b"No child processes\0",
    b"Resource temporarily unavailable\0",
    b"Not enough space\0",
    b"Permission denied\0",
    b"Bad address\0",
    b"Unknown error\0",
    b"Resource device\0",
    b"File exists\0",
    b"Improper link\0",
    b"No such device\0",
    b"Not a directory\0",
    b"Is a directory\0",
    b"Invalid argument\0",
    b"Too many open files in system\0",
    b"Too many open files\0",
    b"Inappropriate I/O control operation\0",
    b"Unknown error\0",
    b"File too large\0",
    b"No space left on device\0",
    b"Invalid seek\0",
    b"Read-only file system\0",
    b"Too many links\0",
    b"Broken pipe\0",
    b"Domain error\0",
    b"Result too large\0",
    b"Unknown error\0",
    b"Resource deadlock avoided\0",
    b"Unknown error\0",
    b"Filename too long\0",
    b"No locks available\0",
    b"Function not implemented\0",
    b"Directory not empty\0",
    b"Illegal byte sequence\0",
];

pub fn message(e: i32) -> &'static [u8] {
    usize::try_from(e).ok().and_then(|i| MESSAGES.get(i)).copied().unwrap_or(b"Unknown error\0")
}

/// `char *strerror(int errnum)`
#[unsafe(no_mangle)]
pub extern "C" fn strerror(errnum: i32) -> u64 {
    message(errnum).as_ptr() as u64
}

twin! {
    /// `errno_t strerror_s(char *buffer, size_t size, int errnum)`: truncates.
    strerror_s, _o_strerror_s => strerror_s_in(buffer: u64, size: u64, errnum: i32) -> i32
}

fn strerror_s_in(st: State, buffer: u64, size: u64, errnum: i32) -> i32 {
    if buffer == 0 || size == 0 {
        return invalid::fail_in(st, EINVAL);
    }
    let m = message(errnum);
    let k = (m.len() as u64 - 1).min(size - 1);
    ptr::copy(buffer, m.as_ptr() as u64, k);
    GuestPtr::<u8>::new(buffer).add(k as usize).write(0);
    if k < m.len() as u64 - 1 { ERANGE } else { 0 }
}

// The `_strerror` and `_wcserror` families (D894). The message is the one
// `strerror` gives; the `errno` read is the calling state's, and the
// buffers that `_strerror`, `_wcserror` and `__wcserror` return are the
// calling state's own (Learn's "Global state in the CRT" lists the
// `strerror` buffers; r1 `buffers-strerror-*`, D888).

/// The longest prefix Learn allows `_strerror` ("at most 94 characters");
/// a longer one is cut there (inferred).
const PREFIX_MAX: usize = 94;
/// The units of the `_strerror` texts' buffers.
const ERROR_TEXT: usize = 136;

/// "prefix: message\n" (Learn "_strerror, _wcserror, ..."), or "message\n"
/// for a NULL prefix, or the bare message when `newline` is false (the
/// `_wcserror` forms): the units, at most `ERROR_TEXT - 1`, and how many.
/// The prefix is read in `unit`-byte units.
fn error_text(prefix: u64, unit: u64, e: i32, newline: bool) -> ([u16; ERROR_TEXT], usize) {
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
fn put_units(dst: u64, text: &[u16], unit: u64) {
    for (i, &u) in text.iter().chain(core::iter::once(&0)).enumerate() {
        if unit == 2 {
            GuestPtr::<u16>::new(dst).add(i).write(u);
        } else {
            GuestPtr::<u8>::new(dst).add(i).write(u as u8);
        }
    }
}

fn strerror_prefixed_in(st: State, prefix: u64) -> u64 {
    let (text, n) = error_text(prefix, 1, errno::get_in(st), true);
    let buf = st.strerror_buf();
    put_units(buf, &text[..n], 1);
    buf
}

twin! {
    /// `char *_strerror(const char *strErrMsg)` (D894, Learn "strerror,
    /// _strerror, _wcserror, __wcserror"): "strErrMsg: message\n" for the
    /// state's `errno`, or "message\n" when `strErrMsg` is NULL, in the
    /// state's own buffer, which each call overwrites. A prefix longer than
    /// Learn's 94 characters is cut there (inferred).
    _strerror, _o__strerror => strerror_prefixed_in(prefix: u64) -> u64
}

/// Copy `text` into the caller's `size`-unit buffer, cut to fit: `strerror_s`'s
/// rules (a NULL buffer or a size of 0 an invalid parameter, `EINVAL`; a cut
/// text `ERANGE` without the handler, as `strerror_s` here).
fn error_text_s(st: State, buffer: u64, size: u64, text: &[u16], unit: u64) -> i32 {
    if buffer == 0 || size == 0 {
        return invalid::fail_in(st, EINVAL);
    }
    let k = (text.len() as u64).min(size - 1) as usize;
    put_units(buffer, &text[..k], unit);
    if k < text.len() { ERANGE } else { 0 }
}

fn strerror_prefixed_s_in(st: State, buffer: u64, size: u64, prefix: u64) -> i32 {
    let (text, n) = error_text(prefix, 1, errno::get_in(st), true);
    error_text_s(st, buffer, size, &text[..n], 1)
}

twin! {
    /// `errno_t _strerror_s(char *buffer, size_t sizeInBytes, const char
    /// *strErrMsg)` (D894): `_strerror`'s text in the caller's buffer, with
    /// `strerror_s`'s checks; the state's `errno`.
    _strerror_s, _o__strerror_s => strerror_prefixed_s_in(buffer: u64, size: u64, prefix: u64) -> i32
}

fn wcserror_in(st: State, errnum: i32) -> u64 {
    let (text, n) = error_text(0, 2, errnum, false);
    let buf = st.wcserror_buf();
    put_units(buf, &text[..n], 2);
    buf
}

twin! {
    /// `wchar_t *_wcserror(int errnum)` (D894): `strerror`'s message in
    /// UTF-16, in the state's own buffer, which `__wcserror` shares
    /// (inferred).
    _wcserror, _o__wcserror => wcserror_in(errnum: i32) -> u64
}

fn wcserror_prefixed_in(st: State, prefix: u64) -> u64 {
    let (text, n) = error_text(prefix, 2, errno::get_in(st), true);
    let buf = st.wcserror_buf();
    put_units(buf, &text[..n], 2);
    buf
}

twin! {
    /// `wchar_t *__wcserror(const wchar_t *strErrMsg)` (D894): `_strerror`
    /// in UTF-16.
    __wcserror, _o___wcserror => wcserror_prefixed_in(prefix: u64) -> u64
}

fn wcserror_s_in(st: State, buffer: u64, size: u64, errnum: i32) -> i32 {
    let (text, n) = error_text(0, 2, errnum, false);
    error_text_s(st, buffer, size, &text[..n], 2)
}

twin! {
    /// `errno_t _wcserror_s(wchar_t *buffer, size_t sizeInWords, int errnum)`
    /// (D894): `strerror_s` in UTF-16 units.
    _wcserror_s, _o__wcserror_s => wcserror_s_in(buffer: u64, size: u64, errnum: i32) -> i32
}

/// `void perror(const char *prefix)`: "prefix: message\n" on stderr.
#[unsafe(no_mangle)]
pub extern "C" fn perror(prefix: u64) {
    let m = message(errno::get());
    let err = crate::stdio::__acrt_iob_func(2);
    crate::stdio::with(err, (), |s| {
        if prefix != 0 && ptr::read_u8(prefix) != 0 {
            s.write(prefix, strlen(prefix) as u64);
            s.write(b": ".as_ptr() as u64, 2);
        }
        s.write(m.as_ptr() as u64, m.len() as u64 - 1);
        s.write_byte(b'\n');
        s.flush();
    });
}

/// `_wperror` (D893, Learn "perror, _wperror"): `perror` with a wide
/// prefix, converted to the code page of `st`'s `LC_CTYPE` (the ANSI code
/// page in the "C" locale; inferred: Learn says only that it is the wide
/// form). The message is the one for `st`'s `errno`; the twin reads the OS
/// state's. Written to `stderr`, the one stream table (D888).
fn wperror_in(st: State, prefix: u64) {
    let m = message(errno::get_in(st));
    let err = crate::stdio::__acrt_iob_func(2);
    let mut text = 0u64;
    let mut n = 0u64;
    if prefix != 0 && GuestPtr::<u16>::new(prefix).read() != 0 {
        let cp = crate::locale::codepage_in(st);
        let need = crate::imports::WideCharToMultiByte(cp, 0, prefix, -1, 0, 0, 0, 0);
        if need > 0 {
            text = crate::heap::alloc_in(st, need as u64, false);
            if text != 0 {
                crate::imports::WideCharToMultiByte(cp, 0, prefix, -1, text, need, 0, 0);
                n = need as u64 - 1;
            }
        }
    }
    crate::stdio::with_in(st, err, (), |s| {
        if n > 0 {
            s.write_in(st, text, n);
            s.write_in(st, b": ".as_ptr() as u64, 2);
        }
        s.write_in(st, m.as_ptr() as u64, m.len() as u64 - 1);
        s.write_in(st, b"\n".as_ptr() as u64, 1);
        s.flush_in(st);
    });
    if text != 0 {
        crate::heap::release(text);
    }
}

twin! {
    /// `void _wperror(const wchar_t *prefix)`: see [`wperror_in`].
    _wperror, _o__wperror => wperror_in(prefix: u64)
}

// -------------------------------------------------------------- wide strings

fn wlen(s: u64) -> u64 {
    ptr::wcslen(s) as u64
}

fn wbounded(s: u64, n: u64) -> u64 {
    let mut k = 0;
    while k < n && GuestPtr::<u16>::new(s).add(k as usize).read() != 0 {
        k += 1;
    }
    k
}

fn wcmp(a: u64, b: u64, n: u64, fold: bool) -> i32 {
    let f = |c: u16| if fold && (0x41..=0x5a).contains(&c) { c + 0x20 } else { c };
    let (a, b) = (GuestPtr::<u16>::new(a), GuestPtr::<u16>::new(b));
    for i in 0..n as usize {
        let (x, y) = (f(a.add(i).read()), f(b.add(i).read()));
        if x != y {
            return if x < y { -1 } else { 1 };
        }
        if x == 0 {
            return 0;
        }
    }
    0
}

/// `size_t wcslen(const wchar_t *s)`
#[unsafe(no_mangle)]
pub extern "C" fn wcslen(s: u64) -> u64 {
    wlen(s)
}

/// `size_t wcsnlen(const wchar_t *s, size_t n)`
#[unsafe(no_mangle)]
pub extern "C" fn wcsnlen(s: u64, n: u64) -> u64 {
    wbounded(s, n)
}

/// `int wcscmp(const wchar_t *a, const wchar_t *b)`
#[unsafe(no_mangle)]
pub extern "C" fn wcscmp(a: u64, b: u64) -> i32 {
    wcmp(a, b, u64::MAX, false)
}

/// `int wcsncmp(const wchar_t *a, const wchar_t *b, size_t n)`
#[unsafe(no_mangle)]
pub extern "C" fn wcsncmp(a: u64, b: u64, n: u64) -> i32 {
    wcmp(a, b, n, false)
}

twin! {
    /// `int _wcsicmp(const wchar_t *a, const wchar_t *b)`: A to Z folded.
    _wcsicmp, _o__wcsicmp => wcsicmp_in(a: u64, b: u64) -> i32
}

fn wcsicmp_in(st: State, a: u64, b: u64) -> i32 {
    if a == 0 || b == 0 {
        return invalid::fail_in(st, NLSCMPERROR);
    }
    wcmp(a, b, u64::MAX, true)
}

twin! {
    /// `int _wcsnicmp(const wchar_t *a, const wchar_t *b, size_t n)`
    _wcsnicmp, _o__wcsnicmp => wcsnicmp_in(a: u64, b: u64, n: u64) -> i32
}

fn wcsnicmp_in(st: State, a: u64, b: u64, n: u64) -> i32 {
    if n == 0 {
        return 0;
    }
    if a == 0 || b == 0 {
        return invalid::fail_in(st, NLSCMPERROR);
    }
    wcmp(a, b, n, true)
}

twin_l! {
    /// `int _wcsicmp_l(const wchar_t *a, const wchar_t *b, _locale_t locale)`
    /// (D895): A to Z folded in every locale minwine has (D889).
    _wcsicmp_l, _o__wcsicmp_l => wcsicmp_in(a: u64, b: u64) -> i32
}

twin_l! {
    /// `int _wcsnicmp_l(const wchar_t *a, const wchar_t *b, size_t n,
    /// _locale_t locale)` (D895): as `_wcsicmp_l`.
    _wcsnicmp_l, _o__wcsnicmp_l => wcsnicmp_in(a: u64, b: u64, n: u64) -> i32
}

/// `wchar_t *wcscpy(wchar_t *dst, const wchar_t *src)`
#[unsafe(no_mangle)]
pub extern "C" fn wcscpy(dst: u64, src: u64) -> u64 {
    ptr::copy(dst, src, 2 * (wlen(src) + 1));
    dst
}

/// `wchar_t *wcsncpy(wchar_t *dst, const wchar_t *src, size_t n)`
#[unsafe(no_mangle)]
pub extern "C" fn wcsncpy(dst: u64, src: u64, n: u64) -> u64 {
    let k = wbounded(src, n);
    ptr::copy(dst, src, 2 * k);
    ptr::fill(dst + 2 * k, 2 * (n - k), 0);
    dst
}

/// `wchar_t *wcscat(wchar_t *dst, const wchar_t *src)`
#[unsafe(no_mangle)]
pub extern "C" fn wcscat(dst: u64, src: u64) -> u64 {
    wcscpy(dst + 2 * wlen(dst), src);
    dst
}

/// `wchar_t *wcschr(const wchar_t *s, wchar_t c)`
#[unsafe(no_mangle)]
pub extern "C" fn wcschr(s: u64, c: u16) -> u64 {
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

/// `wchar_t *wcsrchr(const wchar_t *s, wchar_t c)`
#[unsafe(no_mangle)]
pub extern "C" fn wcsrchr(s: u64, c: u16) -> u64 {
    let n = wlen(s);
    (0..=n).rev().map(|i| s + 2 * i).find(|&p| ptr::read_u16(p) == c).unwrap_or(0)
}

/// `wchar_t *wcsstr(const wchar_t *s, const wchar_t *sub)`
#[unsafe(no_mangle)]
pub extern "C" fn wcsstr(s: u64, sub: u64) -> u64 {
    let (n, m) = (wlen(s), wlen(sub));
    if m == 0 {
        return s;
    }
    (0..=n.saturating_sub(m))
        .take_while(|_| m <= n)
        .map(|i| s + 2 * i)
        .find(|&p| {
            let (p, sub) = (GuestPtr::<u16>::new(p), GuestPtr::<u16>::new(sub));
            (0..m as usize).all(|k| p.add(k).read() == sub.add(k).read())
        })
        .unwrap_or(0)
}

/// Whether unit `c` is one of the units of the wide string `set`.
fn in_wide_set(set: u64, c: u16) -> bool {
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
fn wide_scan(s: u64, stop: impl Fn(u16) -> bool) -> u64 {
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

/// `size_t wcsspn(const wchar_t *str, const wchar_t *strCharSet)` (D865):
/// no parameter validation (Learn).
#[unsafe(no_mangle)]
pub extern "C" fn wcsspn(s: u64, set: u64) -> u64 {
    wide_scan(s, |c| !in_wide_set(set, c))
}

/// `size_t wcscspn(const wchar_t *str, const wchar_t *strCharSet)` (D865):
/// no parameter validation (Learn).
#[unsafe(no_mangle)]
pub extern "C" fn wcscspn(s: u64, set: u64) -> u64 {
    wide_scan(s, |c| in_wide_set(set, c))
}

/// `wchar_t *wcspbrk(const wchar_t *str, const wchar_t *strCharSet)`
/// (D865): NULL when no unit of `str` is in the set; no parameter
/// validation (Learn).
#[unsafe(no_mangle)]
pub extern "C" fn wcspbrk(s: u64, set: u64) -> u64 {
    let at = GuestPtr::<u16>::new(s).add(wide_scan(s, |c| in_wide_set(set, c)) as usize);
    if at.read() == 0 { 0 } else { at.addr() }
}

/// `wchar_t *_wcsrev(wchar_t *str)` (D865): the units reversed in place,
/// the terminator kept; no parameter validation (Learn, as `_strrev`).
#[unsafe(no_mangle)]
pub extern "C" fn _wcsrev(s: u64) -> u64 {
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

twin! {
    /// `int _wcsicoll(const wchar_t *a, const wchar_t *b)` (D865): `_wcsicmp`'s
    /// order, as `wcscoll` is ordinal (D182); NULL is an invalid parameter
    /// (`_NLSCMPERROR`).
    _wcsicoll, _o__wcsicoll => wcsicmp_in(a: u64, b: u64) -> i32
}

// The bounded and case-insensitive collations (D894, Learn "strcoll
// functions"): the orders of `strcoll`, `_stricmp` and `wcscoll` here (every
// locale minwine has collates by code unit and folds A to Z only, D889). A
// NULL string, or a count above `INT_MAX`, is an invalid parameter:
// `_NLSCMPERROR` with `EINVAL`. A count of 0 compares nothing (0).

twin! {
    /// `int _stricoll(const char *a, const char *b)` (D894): `_stricmp`'s
    /// order.
    _stricoll, _o__stricoll => stricmp_in(a: u64, b: u64) -> i32
}

/// A bounded collation's checks: `Some(result)` when they decide it.
fn bounded_checks(st: State, a: u64, b: u64, n: u64) -> Option<i32> {
    if n == 0 {
        return Some(0);
    }
    if a == 0 || b == 0 || n > i32::MAX as u64 {
        return Some(invalid::fail_in(st, NLSCMPERROR));
    }
    None
}

fn strncoll_in(st: State, a: u64, b: u64, n: u64) -> i32 {
    bounded_checks(st, a, b, n).unwrap_or_else(|| sign(bounded(a, n).cmp(bounded(b, n))))
}

twin! {
    /// `int _strncoll(const char *a, const char *b, size_t count)` (D894)
    _strncoll, _o__strncoll => strncoll_in(a: u64, b: u64, n: u64) -> i32
}

fn strnicoll_in(st: State, a: u64, b: u64, n: u64) -> i32 {
    bounded_checks(st, a, b, n).unwrap_or_else(|| fold(bounded(a, n), bounded(b, n)))
}

twin! {
    /// `int _strnicoll(const char *a, const char *b, size_t count)` (D894)
    _strnicoll, _o__strnicoll => strnicoll_in(a: u64, b: u64, n: u64) -> i32
}

fn wcsncoll_in(st: State, a: u64, b: u64, n: u64) -> i32 {
    bounded_checks(st, a, b, n).unwrap_or_else(|| wcmp(a, b, n, false))
}

twin! {
    /// `int _wcsncoll(const wchar_t *a, const wchar_t *b, size_t count)` (D894)
    _wcsncoll, _o__wcsncoll => wcsncoll_in(a: u64, b: u64, n: u64) -> i32
}

fn wcsnicoll_in(st: State, a: u64, b: u64, n: u64) -> i32 {
    bounded_checks(st, a, b, n).unwrap_or_else(|| wcmp(a, b, n, true))
}

twin! {
    /// `int _wcsnicoll(const wchar_t *a, const wchar_t *b, size_t count)` (D894)
    _wcsnicoll, _o__wcsnicoll => wcsnicoll_in(a: u64, b: u64, n: u64) -> i32
}

// The collations' `_l` forms (D895): their plain function's core; every
// locale minwine has collates by code unit and folds A to Z only (D889), so
// the `_locale_t` is not read.

twin_l! {
    /// `int _stricoll_l(const char *a, const char *b, _locale_t locale)`
    _stricoll_l, _o__stricoll_l => stricmp_in(a: u64, b: u64) -> i32
}

twin_l! {
    /// `int _strncoll_l(const char *a, const char *b, size_t count, _locale_t
    /// locale)`
    _strncoll_l, _o__strncoll_l => strncoll_in(a: u64, b: u64, n: u64) -> i32
}

twin_l! {
    /// `int _strnicoll_l(const char *a, const char *b, size_t count,
    /// _locale_t locale)`
    _strnicoll_l, _o__strnicoll_l => strnicoll_in(a: u64, b: u64, n: u64) -> i32
}

twin_l! {
    /// `int _wcsicoll_l(const wchar_t *a, const wchar_t *b, _locale_t locale)`
    _wcsicoll_l, _o__wcsicoll_l => wcsicmp_in(a: u64, b: u64) -> i32
}

twin_l! {
    /// `int _wcsncoll_l(const wchar_t *a, const wchar_t *b, size_t count,
    /// _locale_t locale)`
    _wcsncoll_l, _o__wcsncoll_l => wcsncoll_in(a: u64, b: u64, n: u64) -> i32
}

twin_l! {
    /// `int _wcsnicoll_l(const wchar_t *a, const wchar_t *b, size_t count,
    /// _locale_t locale)`
    _wcsnicoll_l, _o__wcsnicoll_l => wcsnicoll_in(a: u64, b: u64, n: u64) -> i32
}

fn wcslwr_in(st: State, s: u64) -> u64 {
    wide_case_in_place(st, s, false, 0)
}

twin! {
    /// `wchar_t *_wcslwr(wchar_t *str)` (D894): `_wcsupr`'s rules with
    /// `towlower`.
    _wcslwr, _o__wcslwr => wcslwr_in(s: u64) -> u64
}

twin! {
    /// `wchar_t *_wcslwr_l(wchar_t *str, _locale_t locale)` (D895): `_wcslwr`
    /// in the `_locale_t`'s `LC_CTYPE` locale, or the calling state's for
    /// NULL.
    _wcslwr_l, _o__wcslwr_l => wcslwr_l_in(s: u64, locale: u64) -> u64
}

fn wcslwr_l_in(st: State, s: u64, locale: u64) -> u64 {
    wide_case_in_place(st, s, false, locale)
}

// `_strset`, `_strnset` and their wide and `_s` forms (D894, Learn "_strset,
// ...", "_strnset, ...", "_strset_s, ...", "_strnset_s, ..."): every
// character, or the first `count`, of the string set to `c`, the terminator
// kept. A NULL string is an invalid parameter: NULL (the plain forms) or
// `EINVAL`. The `_s` forms also refuse a size of 0 (`EINVAL`) and a string
// not terminated within its size (`EINVAL`, the string emptied; inferred, as
// the other in-place `_s` functions here).

/// Set the first `count` units (at most the length) of the `unit`-byte
/// string at `s` to `c`.
fn set_units(s: u64, c: u16, count: u64, unit: u64) {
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

fn wcsset_in(st: State, s: u64, c: u16) -> u64 {
    if s == 0 {
        return invalid::fail_in(st, 0);
    }
    set_units(s, c, u64::MAX, 2);
    s
}

twin! {
    /// `wchar_t *_wcsset(wchar_t *str, wchar_t c)` (D894)
    _wcsset, _o__wcsset => wcsset_in(s: u64, c: u16) -> u64
}

fn wcsnset_in(st: State, s: u64, c: u16, count: u64) -> u64 {
    if s == 0 {
        return invalid::fail_in(st, 0);
    }
    set_units(s, c, count, 2);
    s
}

twin! {
    /// `wchar_t *_wcsnset(wchar_t *str, wchar_t c, size_t count)` (D894)
    _wcsnset, _o__wcsnset => wcsnset_in(s: u64, c: u16, count: u64) -> u64
}

/// The `_s` forms' checks, then [`set_units`].
fn set_s(st: State, s: u64, size: u64, c: u16, count: u64, unit: u64) -> i32 {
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

fn strset_s_in(st: State, s: u64, size: u64, c: i32) -> i32 {
    set_s(st, s, size, u16::from(c as u8), u64::MAX, 1)
}

twin! {
    /// `errno_t _strset_s(char *str, size_t numberOfElements, int c)` (D894)
    _strset_s, _o__strset_s => strset_s_in(s: u64, size: u64, c: i32) -> i32
}

fn strnset_s_in(st: State, s: u64, size: u64, c: i32, count: u64) -> i32 {
    set_s(st, s, size, u16::from(c as u8), count, 1)
}

twin! {
    /// `errno_t _strnset_s(char *str, size_t numberOfElements, int c, size_t
    /// count)` (D894)
    _strnset_s, _o__strnset_s => strnset_s_in(s: u64, size: u64, c: i32, count: u64) -> i32
}

fn wcsset_s_in(st: State, s: u64, size: u64, c: u16) -> i32 {
    set_s(st, s, size, c, u64::MAX, 2)
}

twin! {
    /// `errno_t _wcsset_s(wchar_t *str, size_t numberOfElements, wchar_t c)`
    /// (D894)
    _wcsset_s, _o__wcsset_s => wcsset_s_in(s: u64, size: u64, c: u16) -> i32
}

fn wcsnset_s_in(st: State, s: u64, size: u64, c: u16, count: u64) -> i32 {
    set_s(st, s, size, c, count, 2)
}

twin! {
    /// `errno_t _wcsnset_s(wchar_t *str, size_t numberOfElements, wchar_t c,
    /// size_t count)` (D894)
    _wcsnset_s, _o__wcsnset_s => wcsnset_s_in(s: u64, size: u64, c: u16, count: u64) -> i32
}

fn swab_in(st: State, src: u64, dst: u64, n: i32) {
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

twin! {
    /// `void _swab(char *src, char *dest, int n)` (D894, Learn "_swab"):
    /// each pair of the first `n` bytes swapped into `dest`; an odd last
    /// byte is not copied. A NULL buffer or a negative `n` is an invalid
    /// parameter (`EINVAL`).
    _swab, _o__swab => swab_in(src: u64, dst: u64, n: i32)
}

/// `int iswascii(wint_t c)` (D894): nonzero for 0 to 0x7F; no locale.
#[unsafe(no_mangle)]
pub extern "C" fn iswascii(c: u16) -> i32 {
    i32::from(c < 0x80)
}

/// `int iswblank(wint_t c)` (D894): the tab, or a character of the blank
/// class (`_BLANK`), in every locale as `iswctype` (D889).
#[unsafe(no_mangle)]
pub extern "C" fn iswblank(c: u16) -> i32 {
    if c == 0x09 { BLANK as i32 } else { iswctype_in(State::App, c, BLANK as u16) }
}

/// `__pwctype_func`'s table: `_pwctype`, the classes of the wide
/// characters 0 to 255 (D894), filled at attach from `iswctype`'s classes.
static PWCTYPE: [AtomicU16; 256] = [PCTYPE_ZERO; 256];

/// `const unsigned short *__pwctype_func(void)` (D894): `_pwctype`, the
/// class bits of the wide characters 0 to 255; the same in every locale, as
/// `iswctype` (D889).
#[unsafe(no_mangle)]
pub extern "C" fn __pwctype_func() -> u64 {
    PWCTYPE.as_ptr() as u64
}

twin! {
    /// `wchar_t *_wcsdup(const wchar_t *s)`
    _wcsdup, _o__wcsdup => wcsdup_in(s: u64) -> u64
}

fn wcsdup_in(st: State, s: u64) -> u64 {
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

// ------------------------------------------------ collation and error table (D182)

twin! {
    /// `int wcscoll(const wchar_t *a, const wchar_t *b)`: ordinal in D107's
    /// locales ("C" order; the English locale's linguistic order is not
    /// implemented). NULL is an invalid parameter (`_NLSCMPERROR`).
    wcscoll, _o_wcscoll => wcscoll_in(a: u64, b: u64) -> i32
}

fn wcscoll_in(st: State, a: u64, b: u64) -> i32 {
    if a == 0 || b == 0 {
        return invalid::fail_in(st, NLSCMPERROR);
    }
    wcmp(a, b, u64::MAX, false)
}

twin_l! {
    /// `int _wcscoll_l(const wchar_t *a, const wchar_t *b, _locale_t locale)`
    /// (D895): `wcscoll`'s code-unit order, which no locale changes here.
    _wcscoll_l, _o__wcscoll_l => wcscoll_in(a: u64, b: u64) -> i32
}

/// `size_t wcsxfrm(wchar_t *dst, const wchar_t *src, size_t count)`: the
/// English-US key transform (D214); other locales retain identity. Returns
/// required units, with bounded copy and NUL only when count > required.
#[unsafe(no_mangle)]
pub extern "C" fn wcsxfrm(dst: u64, src: u64, count: u64) -> u64 {
    wcsxfrm_l_in(State::App, dst, src, count, 0)
}

twin! {
    /// `size_t _wcsxfrm_l(wchar_t *dst, const wchar_t *src, size_t count,
    /// _locale_t locale)` (D895): `wcsxfrm` in the `_locale_t`'s
    /// `LC_COLLATE` locale, or the calling state's for NULL.
    _wcsxfrm_l, _o__wcsxfrm_l => wcsxfrm_l_in(dst: u64, src: u64, count: u64, locale: u64) -> u64
}

fn wcsxfrm_l_in(st: State, dst: u64, src: u64, count: u64, locale: u64) -> u64 {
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

twin! {
    /// `int strcoll(const char *a, const char *b)` (D764): byte order in every
    /// locale minwine has, as `wcscoll` is ordinal (the English locale's
    /// linguistic order is not implemented). NULL is an invalid parameter
    /// (`_NLSCMPERROR`). The twin reports through the OS state (D889; it was
    /// an alias of the plain function, against D154).
    strcoll, _o_strcoll => strcoll_in(a: u64, b: u64) -> i32
}

fn strcoll_in(st: State, a: u64, b: u64) -> i32 {
    if a == 0 || b == 0 {
        return invalid::fail_in(st, NLSCMPERROR);
    }
    strcmp(a, b)
}

twin_l! {
    /// `int _strcoll_l(const char *a, const char *b, _locale_t locale)`
    /// (D895): `strcoll`'s byte order, which no locale changes here.
    _strcoll_l, _o__strcoll_l => strcoll_in(a: u64, b: u64) -> i32
}

/// `size_t strxfrm(char *dst, const char *src, size_t count)` (D764): the
/// identity transform, which `strcoll`'s byte order needs: the length of
/// `src`; the string and its terminator are copied when `count` exceeds
/// it, else `dst` is left as it was.
#[unsafe(no_mangle)]
pub extern "C" fn strxfrm(dst: u64, src: u64, count: u64) -> u64 {
    strxfrm_in(State::App, dst, src, count)
}

twin_l! {
    /// `size_t _strxfrm_l(char *dst, const char *src, size_t count, _locale_t
    /// locale)` (D895): `strxfrm`'s identity transform in every locale
    /// minwine has, so the `_locale_t` is not read.
    _strxfrm_l, _o__strxfrm_l => strxfrm_in(dst: u64, src: u64, count: u64) -> u64
}

fn strxfrm_in(st: State, dst: u64, src: u64, count: u64) -> u64 {
    if src == 0 || (dst == 0 && count != 0) || count > i32::MAX as u64 {
        return invalid::fail_in(st, i32::MAX as u64);
    }
    let n = strlen(src) as u64;
    if count > n {
        ptr::copy(dst, src, n + 1);
    }
    n
}

/// `_sys_errlist`'s storage: pointers to [`MESSAGES`], filled on first use.
static ERRLIST: [core::sync::atomic::AtomicU64; MESSAGES.len()] =
    [const { core::sync::atomic::AtomicU64::new(0) }; MESSAGES.len()];
static NERR: core::sync::atomic::AtomicI32 = core::sync::atomic::AtomicI32::new(MESSAGES.len() as i32);

/// `char **__sys_errlist(void)`: the `strerror` messages, indexed by `errno`.
#[unsafe(no_mangle)]
pub extern "C" fn __sys_errlist() -> u64 {
    for (slot, m) in ERRLIST.iter().zip(MESSAGES) {
        slot.store(m.as_ptr() as u64, core::sync::atomic::Ordering::Relaxed);
    }
    ERRLIST.as_ptr() as u64
}

/// `int *__sys_nerr(void)`: the number of entries of `_sys_errlist`.
#[unsafe(no_mangle)]
pub extern "C" fn __sys_nerr() -> u64 {
    NERR.as_ptr() as u64
}
