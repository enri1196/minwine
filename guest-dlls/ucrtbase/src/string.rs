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
use nt_types::Ptr;

use guest_common::ptr::{self, GuestPtr};
// The cores this DLL shares with msvcrt.dll (D1322).
use crt::errtext::{MESSAGES, message};
pub(crate) use crt_text::string::*;

use crate::errno::{self, State};
use crate::ptr::{cstr, strlen};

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

twin! {
    /// `int _isctype(int c, int mask)`
    _isctype, _o__isctype => isctype_in(c: i32, mask: i32) -> i32
}

// The `_l` forms of the class and case functions (D895): their plain
// function's core in the `_locale_t`'s `LC_CTYPE` locale, or in the calling
// state's for NULL; the plain function is that core with NULL.

twin! {
    /// `int _isctype_l(int c, int mask, _locale_t locale)` (D895)
    _isctype_l, _o__isctype_l => isctype_l_in(c: i32, mask: i32, locale: Ptr) -> i32
}

twin! {
    /// `int _isleadbyte_l(int c, _locale_t locale)` (D895, Learn
    /// "isleadbyte, _isleadbyte_l"): the `_LEADBYTE` bit of `(unsigned
    /// char)c` in the locale's class table. No `LC_CTYPE` code page minwine
    /// has ("C", 1252, UTF-8) is a double-byte one, so no byte has it
    /// (inferred for UTF-8: its `GetCPInfo` names no lead-byte ranges).
    _isleadbyte_l, _o__isleadbyte_l => isleadbyte_l_in(c: i32, locale: Ptr) -> i32
}

twin! {
    /// `int tolower(int c)`
    tolower, _o_tolower => tolower_in(c: i32) -> i32
}

twin! {
    /// `int _tolower_l(int c, _locale_t locale)` (D895)
    _tolower_l, _o__tolower_l => tolower_l_in(c: i32, locale: Ptr) -> i32
}

twin! {
    /// `int toupper(int c)`
    toupper, _o_toupper => toupper_in(c: i32) -> i32
}

twin! {
    /// `int _toupper_l(int c, _locale_t locale)` (D895)
    _toupper_l, _o__toupper_l => toupper_l_in(c: i32, locale: Ptr) -> i32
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

twin_l! {
    /// `int _iswctype_l(wint_t c, wctype_t mask, _locale_t locale)` (D895):
    /// `iswctype`, whose Unicode classes no locale changes (D889).
    _iswctype_l, _o__iswctype_l => iswctype_in(c: u16, mask: u16) -> i32
}

/// `wctype_t wctype(const char *property)` (D738): the mask of one of the
/// twelve C class names for `iswctype`, 0 for any other name. A NULL name
/// faults, as `strcmp` would (inferred).
#[unsafe(no_mangle)]
pub extern "C" fn wctype(name: Ptr) -> u16 {
    let name = nt_types::wide(name);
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

twin! {
    /// `wint_t towupper(wint_t c)`: as `towlower`.
    towupper, _o_towupper => towupper_in(c: u16) -> u16
}

twin! {
    /// `wint_t _towlower_l(wint_t c, _locale_t locale)` (D895)
    _towlower_l, _o__towlower_l => towlower_l_in(c: u16, locale: Ptr) -> u16
}

twin! {
    /// `wint_t _towupper_l(wint_t c, _locale_t locale)` (D895)
    _towupper_l, _o__towupper_l => towupper_l_in(c: u16, locale: Ptr) -> u16
}

// ------------------------------------------------------------ narrow strings

/// `int strcmp(const char *a, const char *b)`
#[unsafe(no_mangle)]
pub extern "C" fn strcmp(a: Ptr, b: Ptr) -> i32 {
    let a = nt_types::wide(a);
    let b = nt_types::wide(b);
    sign(cstr(a).cmp(cstr(b)))
}

/// `int strncmp(const char *a, const char *b, size_t n)`
#[unsafe(no_mangle)]
pub extern "C" fn strncmp(a: Ptr, b: Ptr, n: Ptr) -> i32 {
    let a = nt_types::wide(a);
    let b = nt_types::wide(b);
    let n = nt_types::wide(n);
    let (a, b) = (bounded(a, n), bounded(b, n));
    sign(a.cmp(b))
}

// The case-insensitive and collating compares and their OS-mode twins
// (D888 moved them to the locale class; D889). Ours fold A to Z only and
// collate by code unit in every locale (partial, as the plain functions:
// r1 `locale-app-stricmp-e4-c4` 0 under de-DE, a locale ours lacks), so the
// twins differ from the plain functions in their errno and handler only.
twin! {
    /// `int _stricmp(const char *a, const char *b)`
    _stricmp, _o__stricmp => stricmp_in(a: Ptr, b: Ptr) -> i32
}

twin! {
    /// `int _strnicmp(const char *a, const char *b, size_t n)`
    _strnicmp, _o__strnicmp => strnicmp_in(a: Ptr, b: Ptr, n: Ptr) -> i32
}

twin! {
    /// `int _memicmp(const void *a, const void *b, size_t count)` (D892):
    /// the first `count` bytes, NULs included, folded as `_strnicmp` folds
    /// them (A to Z, D889); a count of 0 is 0, a NULL buffer otherwise an
    /// invalid parameter, `_NLSCMPERROR` with `EINVAL` (Learn "_memicmp,
    /// _memicmp_l").
    _memicmp, _o__memicmp => memicmp_in(a: Ptr, b: Ptr, n: Ptr) -> i32
}

// The compares' `_l` forms (D895): their plain function's core, which folds
// A to Z and orders by code unit in every locale minwine has (D889), so the
// `_locale_t` is not read; the twins report in the OS state.

twin_l! {
    /// `int _stricmp_l(const char *a, const char *b, _locale_t locale)`
    _stricmp_l, _o__stricmp_l => stricmp_in(a: Ptr, b: Ptr) -> i32
}

twin_l! {
    /// `int _strnicmp_l(const char *a, const char *b, size_t n, _locale_t
    /// locale)`
    _strnicmp_l, _o__strnicmp_l => strnicmp_in(a: Ptr, b: Ptr, n: Ptr) -> i32
}

twin_l! {
    /// `int _memicmp_l(const void *a, const void *b, size_t count, _locale_t
    /// locale)`
    _memicmp_l, _o__memicmp_l => memicmp_in(a: Ptr, b: Ptr, n: Ptr) -> i32
}

/// `size_t strnlen(const char *s, size_t n)`
#[unsafe(no_mangle)]
pub extern "C" fn strnlen(s: Ptr, n: Ptr) -> u64 {
    let s = nt_types::wide(s);
    let n = nt_types::wide(n);
    bounded(s, n).len() as u64
}

/// `size_t __strncnt(const char *str, size_t count)` (D1178), `tchar.h`'s
/// `_strncnt`: the characters before the terminator, at most `count`. NULL
/// is not checked: with a `count` of 0 it is an access violation (native run
/// 51756426351, D1265), so the first byte is read whatever `count` is; with
/// another `count` that is inferred.
#[unsafe(no_mangle)]
pub extern "C" fn __strncnt(s: Ptr, count: Ptr) -> u64 {
    let s = nt_types::wide(s);
    let count = nt_types::wide(count);
    core::hint::black_box(GuestPtr::<u8>::new(s).read());
    bounded(s, count).len() as u64
}

/// `char *strcpy(char *dst, const char *src)`
#[unsafe(no_mangle)]
pub extern "C" fn strcpy(dst: Ptr, src: Ptr) -> u64 {
    let dst = nt_types::wide(dst);
    let src = nt_types::wide(src);
    ptr::copy(dst, src, strlen(src) as u64 + 1);
    dst
}

/// `char *strncpy(char *dst, const char *src, size_t n)`: pads with NULs.
#[unsafe(no_mangle)]
pub extern "C" fn strncpy(dst: Ptr, src: Ptr, n: Ptr) -> u64 {
    let dst = nt_types::wide(dst);
    let src = nt_types::wide(src);
    let n = nt_types::wide(n);
    let k = bounded(src, n).len() as u64;
    ptr::copy(dst, src, k);
    ptr::fill(dst + k, n - k, 0);
    dst
}

/// `char *strcat(char *dst, const char *src)`
#[unsafe(no_mangle)]
pub extern "C" fn strcat(dst: Ptr, src: Ptr) -> u64 {
    let dst = nt_types::wide(dst);
    let src = nt_types::wide(src);
    strcpy(nt_types::narrow(dst + strlen(dst) as u64), nt_types::narrow(src));
    dst
}

/// `char *strncat(char *dst, const char *src, size_t n)`
#[unsafe(no_mangle)]
pub extern "C" fn strncat(dst: Ptr, src: Ptr, n: Ptr) -> u64 {
    crt_text::string::strncat(nt_types::wide(dst), nt_types::wide(src), nt_types::wide(n))
}

/// `char *strchr(const char *s, int c)`: the terminator counts.
#[unsafe(no_mangle)]
pub extern "C" fn strchr(s: Ptr, c: i32) -> u64 {
    let s = nt_types::wide(s);
    let c = c as u8;
    let t = cstr(s);
    if c == 0 {
        return s + t.len() as u64;
    }
    t.iter().position(|&b| b == c).map_or(0, |i| s + i as u64)
}

/// `char *strrchr(const char *s, int c)`
#[unsafe(no_mangle)]
pub extern "C" fn strrchr(s: Ptr, c: i32) -> u64 {
    let s = nt_types::wide(s);
    let c = c as u8;
    let t = cstr(s);
    if c == 0 {
        return s + t.len() as u64;
    }
    t.iter().rposition(|&b| b == c).map_or(0, |i| s + i as u64)
}

/// `char *strstr(const char *s, const char *sub)`
#[unsafe(no_mangle)]
pub extern "C" fn strstr(s: Ptr, sub: Ptr) -> u64 {
    let s = nt_types::wide(s);
    let sub = nt_types::wide(sub);
    let (h, n) = (cstr(s), cstr(sub));
    if n.is_empty() {
        return s;
    }
    h.windows(n.len()).position(|w| w == n).map_or(0, |i| s + i as u64)
}

/// `void *memchr(const void *s, int c, size_t n)`
#[unsafe(no_mangle)]
pub extern "C" fn memchr(s: Ptr, c: i32, n: Ptr) -> u64 {
    let s = nt_types::wide(s);
    let n = nt_types::wide(n);
    if n == 0 {
        return 0;
    }
    ptr::bytes(s, n as usize).iter().position(|&b| b == c as u8).map_or(0, |i| s + i as u64)
}

/// `size_t strspn(const char *s, const char *accept)`
#[unsafe(no_mangle)]
pub extern "C" fn strspn(s: Ptr, accept: Ptr) -> u64 {
    let s = nt_types::wide(s);
    let accept = nt_types::wide(accept);
    let set = set_of(accept);
    cstr(s).iter().take_while(|&&b| set[usize::from(b)]).count() as u64
}

/// `size_t strcspn(const char *s, const char *reject)`
#[unsafe(no_mangle)]
pub extern "C" fn strcspn(s: Ptr, reject: Ptr) -> u64 {
    let s = nt_types::wide(s);
    let reject = nt_types::wide(reject);
    let set = set_of(reject);
    cstr(s).iter().take_while(|&&b| !set[usize::from(b)]).count() as u64
}

/// `char *strpbrk(const char *s, const char *accept)`
#[unsafe(no_mangle)]
pub extern "C" fn strpbrk(s: Ptr, accept: Ptr) -> u64 {
    let s = nt_types::wide(s);
    let accept = nt_types::wide(accept);
    let set = set_of(accept);
    cstr(s).iter().position(|&b| set[usize::from(b)]).map_or(0, |i| s + i as u64)
}

/// `char *_strrev(char *s)` (D435): the bytes reversed in place. It does
/// not validate `s` (a NULL string is an access violation; Learn names
/// parameter validation for `_mbsrev` only).
#[unsafe(no_mangle)]
pub extern "C" fn _strrev(s: Ptr) -> u64 {
    strrev(nt_types::wide(s))
}

twin! {
    /// `char *_strlwr(char *s)`
    _strlwr, _o__strlwr => strlwr_in(s: Ptr) -> u64
}

twin! {
    /// `char *_strlwr_l(char *s, _locale_t locale)` (D895)
    _strlwr_l, _o__strlwr_l => strlwr_l_in(s: Ptr, locale: Ptr) -> u64
}

twin! {
    /// `char *_strupr(char *s)`
    _strupr, _o__strupr => strupr_in(s: Ptr) -> u64
}

twin! {
    /// `char *_strupr_l(char *s, _locale_t locale)` (D895)
    _strupr_l, _o__strupr_l => strupr_l_in(s: Ptr, locale: Ptr) -> u64
}

twin! {
    /// `errno_t _strlwr_s(char *str, size_t numberOfElements)` (D894)
    _strlwr_s, _o__strlwr_s => strlwr_s_in(s: Ptr, size: Ptr) -> i32
}

twin! {
    /// `errno_t _strlwr_s_l(char *str, size_t numberOfElements, _locale_t
    /// locale)` (D895)
    _strlwr_s_l, _o__strlwr_s_l => strlwr_s_l_in(s: Ptr, size: Ptr, locale: Ptr) -> i32
}

twin! {
    /// `errno_t _strupr_s(char *str, size_t numberOfElements)` (D894)
    _strupr_s, _o__strupr_s => strupr_s_in(s: Ptr, size: Ptr) -> i32
}

twin! {
    /// `errno_t _strupr_s_l(char *str, size_t numberOfElements, _locale_t
    /// locale)` (D895)
    _strupr_s_l, _o__strupr_s_l => strupr_s_l_in(s: Ptr, size: Ptr, locale: Ptr) -> i32
}

twin! {
    /// `wchar_t *_wcsupr(wchar_t *str)` (D796), Learn "_strupr, ..., _wcsupr":
    /// each unit through the locale's `towupper`, in place, the string
    /// returned. A NULL string is an invalid parameter: Learn says the
    /// original string (NULL) comes back with `EINVAL`.
    _wcsupr, _o__wcsupr => wcsupr_in(s: Ptr) -> u64
}

twin! {
    /// `wchar_t *_wcsupr_l(wchar_t *str, _locale_t locale)` (D895): `_wcsupr`
    /// in the `_locale_t`'s `LC_CTYPE` locale, or the calling state's for
    /// NULL.
    _wcsupr_l, _o__wcsupr_l => wcsupr_l_in(s: Ptr, locale: Ptr) -> u64
}

twin! {
    /// `char *_strdup(const char *s)`: NULL gives NULL.
    _strdup, _o__strdup => strdup_in(s: Ptr) -> u64
}

twin! {
    /// `char *strtok(char *s, const char *delim)`: the position is kept per
    /// thread. The twin keeps the OS state's own (D888, r1 `token-*`). A
    /// NULL `s` with no position saved is NULL in both; Windows' twin
    /// faults there (r1 `family-exception-token`), ours does as the plain
    /// function does for a fresh position.
    strtok, _o_strtok => strtok_in(s: Ptr, delim: Ptr) -> u64
}

twin! {
    /// `char *strtok_s(char *s, const char *delim, char **context)`
    strtok_s, _o_strtok_s => strtok_s_in(s: Ptr, delim: Ptr, context: Ptr) -> u64
}

/// `char *strerror(int errnum)`
#[unsafe(no_mangle)]
pub extern "C" fn strerror(errnum: i32) -> u64 {
    message(errnum).as_ptr() as u64
}

twin! {
    /// `errno_t strerror_s(char *buffer, size_t size, int errnum)`: truncates.
    strerror_s, _o_strerror_s => strerror_s_in(buffer: Ptr, size: Ptr, errnum: i32) -> i32
}

// The `_strerror` and `_wcserror` families (D894). The message is the one
// `strerror` gives; the `errno` read is the calling state's, and the
// buffers that `_strerror`, `_wcserror` and `__wcserror` return are the
// calling state's own (Learn's "Global state in the CRT" lists the
// `strerror` buffers; r1 `buffers-strerror-*`, D888).

twin! {
    /// `char *_strerror(const char *strErrMsg)` (D894, Learn "strerror,
    /// _strerror, _wcserror, __wcserror"): "strErrMsg: message\n" for the
    /// state's `errno`, or "message\n" when `strErrMsg` is NULL, in the
    /// state's own buffer, which each call overwrites. A prefix longer than
    /// Learn's 94 characters is cut there (inferred).
    _strerror, _o__strerror => strerror_prefixed_in(prefix: Ptr) -> u64
}

twin! {
    /// `errno_t _strerror_s(char *buffer, size_t sizeInBytes, const char
    /// *strErrMsg)` (D894): `_strerror`'s text in the caller's buffer, with
    /// `strerror_s`'s checks; the state's `errno`.
    _strerror_s, _o__strerror_s => strerror_prefixed_s_in(buffer: Ptr, size: Ptr, prefix: Ptr) -> i32
}

twin! {
    /// `wchar_t *_wcserror(int errnum)` (D894): `strerror`'s message in
    /// UTF-16, in the state's own buffer, which `__wcserror` shares
    /// (inferred).
    _wcserror, _o__wcserror => wcserror_in(errnum: i32) -> u64
}

twin! {
    /// `wchar_t *__wcserror(const wchar_t *strErrMsg)` (D894): `_strerror`
    /// in UTF-16.
    __wcserror, _o___wcserror => wcserror_prefixed_in(prefix: Ptr) -> u64
}

/// `errno_t __wcserror_s(wchar_t *buffer, size_t sizeInWords, const wchar_t
/// *strErrMsg)` (D1271): `_strerror_s` in UTF-16 units.
#[unsafe(no_mangle)]
pub extern "C" fn __wcserror_s(buffer: Ptr, size: Ptr, prefix: Ptr) -> i32 {
    let (text, n) = error_text(nt_types::wide(prefix), 2, errno::get_in(State::App), true);
    error_text_s(State::App, nt_types::wide(buffer), nt_types::wide(size), &text[..n], 2)
}

twin! {
    /// `errno_t _wcserror_s(wchar_t *buffer, size_t sizeInWords, int errnum)`
    /// (D894): `strerror_s` in UTF-16 units.
    _wcserror_s, _o__wcserror_s => wcserror_s_in(buffer: Ptr, size: Ptr, errnum: i32) -> i32
}

/// `void perror(const char *prefix)`: "prefix: message\n" on stderr.
#[unsafe(no_mangle)]
pub extern "C" fn perror(prefix: Ptr) {
    let prefix = nt_types::wide(prefix);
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
    _wperror, _o__wperror => wperror_in(prefix: Ptr)
}

// -------------------------------------------------------------- wide strings

/// `size_t wcslen(const wchar_t *s)`
#[unsafe(no_mangle)]
pub extern "C" fn wcslen(s: Ptr) -> u64 {
    let s = nt_types::wide(s);
    wlen(s)
}

/// `size_t wcsnlen(const wchar_t *s, size_t n)`
#[unsafe(no_mangle)]
pub extern "C" fn wcsnlen(s: Ptr, n: Ptr) -> u64 {
    let s = nt_types::wide(s);
    let n = nt_types::wide(n);
    wbounded(s, n)
}

/// `int wcscmp(const wchar_t *a, const wchar_t *b)`
#[unsafe(no_mangle)]
pub extern "C" fn wcscmp(a: Ptr, b: Ptr) -> i32 {
    let a = nt_types::wide(a);
    let b = nt_types::wide(b);
    wcmp(a, b, u64::MAX, false)
}

/// `int wcsncmp(const wchar_t *a, const wchar_t *b, size_t n)`
#[unsafe(no_mangle)]
pub extern "C" fn wcsncmp(a: Ptr, b: Ptr, n: Ptr) -> i32 {
    let a = nt_types::wide(a);
    let b = nt_types::wide(b);
    let n = nt_types::wide(n);
    wcmp(a, b, n, false)
}

twin! {
    /// `int _wcsicmp(const wchar_t *a, const wchar_t *b)`: A to Z folded.
    _wcsicmp, _o__wcsicmp => wcsicmp_in(a: Ptr, b: Ptr) -> i32
}

twin! {
    /// `int _wcsnicmp(const wchar_t *a, const wchar_t *b, size_t n)`
    _wcsnicmp, _o__wcsnicmp => wcsnicmp_in(a: Ptr, b: Ptr, n: Ptr) -> i32
}

twin_l! {
    /// `int _wcsicmp_l(const wchar_t *a, const wchar_t *b, _locale_t locale)`
    /// (D895): A to Z folded in every locale minwine has (D889).
    _wcsicmp_l, _o__wcsicmp_l => wcsicmp_in(a: Ptr, b: Ptr) -> i32
}

twin_l! {
    /// `int _wcsnicmp_l(const wchar_t *a, const wchar_t *b, size_t n,
    /// _locale_t locale)` (D895): as `_wcsicmp_l`.
    _wcsnicmp_l, _o__wcsnicmp_l => wcsnicmp_in(a: Ptr, b: Ptr, n: Ptr) -> i32
}

/// `wchar_t *wcscpy(wchar_t *dst, const wchar_t *src)`
#[unsafe(no_mangle)]
pub extern "C" fn wcscpy(dst: Ptr, src: Ptr) -> u64 {
    let dst = nt_types::wide(dst);
    let src = nt_types::wide(src);
    ptr::copy(dst, src, 2 * (wlen(src) + 1));
    dst
}

/// `wchar_t *wcsncpy(wchar_t *dst, const wchar_t *src, size_t n)`
#[unsafe(no_mangle)]
pub extern "C" fn wcsncpy(dst: Ptr, src: Ptr, n: Ptr) -> u64 {
    crt_text::string::wcsncpy(nt_types::wide(dst), nt_types::wide(src), nt_types::wide(n))
}

/// `wchar_t *wcscat(wchar_t *dst, const wchar_t *src)`
#[unsafe(no_mangle)]
pub extern "C" fn wcscat(dst: Ptr, src: Ptr) -> u64 {
    crt_text::string::wcscat(nt_types::wide(dst), nt_types::wide(src))
}

/// `wchar_t *wcschr(const wchar_t *s, wchar_t c)`
#[unsafe(no_mangle)]
pub extern "C" fn wcschr(s: Ptr, c: u16) -> u64 {
    crt_text::string::wcschr(nt_types::wide(s), c)
}

/// `wchar_t *wcsrchr(const wchar_t *s, wchar_t c)`
#[unsafe(no_mangle)]
pub extern "C" fn wcsrchr(s: Ptr, c: u16) -> u64 {
    crt_text::string::wcsrchr(nt_types::wide(s), c)
}

/// `wchar_t *wcsstr(const wchar_t *s, const wchar_t *sub)`
#[unsafe(no_mangle)]
pub extern "C" fn wcsstr(s: Ptr, sub: Ptr) -> u64 {
    let s = nt_types::wide(s);
    let sub = nt_types::wide(sub);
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

/// `size_t wcsspn(const wchar_t *str, const wchar_t *strCharSet)` (D865):
/// no parameter validation (Learn).
#[unsafe(no_mangle)]
pub extern "C" fn wcsspn(s: Ptr, set: Ptr) -> u64 {
    crt_text::string::wcsspn(nt_types::wide(s), nt_types::wide(set))
}

/// `size_t wcscspn(const wchar_t *str, const wchar_t *strCharSet)` (D865):
/// no parameter validation (Learn).
#[unsafe(no_mangle)]
pub extern "C" fn wcscspn(s: Ptr, set: Ptr) -> u64 {
    crt_text::string::wcscspn(nt_types::wide(s), nt_types::wide(set))
}

/// `wchar_t *wcspbrk(const wchar_t *str, const wchar_t *strCharSet)`
/// (D865): NULL when no unit of `str` is in the set; no parameter
/// validation (Learn).
#[unsafe(no_mangle)]
pub extern "C" fn wcspbrk(s: Ptr, set: Ptr) -> u64 {
    crt_text::string::wcspbrk(nt_types::wide(s), nt_types::wide(set))
}

/// `wchar_t *_wcsrev(wchar_t *str)` (D865): the units reversed in place,
/// the terminator kept; no parameter validation (Learn, as `_strrev`).
#[unsafe(no_mangle)]
pub extern "C" fn _wcsrev(s: Ptr) -> u64 {
    wcsrev(nt_types::wide(s))
}

twin! {
    /// `int _wcsicoll(const wchar_t *a, const wchar_t *b)` (D865): `_wcsicmp`'s
    /// order, as `wcscoll` is ordinal (D182); NULL is an invalid parameter
    /// (`_NLSCMPERROR`).
    _wcsicoll, _o__wcsicoll => wcsicmp_in(a: Ptr, b: Ptr) -> i32
}

// The bounded and case-insensitive collations (D894, Learn "strcoll
// functions"): the orders of `strcoll`, `_stricmp` and `wcscoll` here (every
// locale minwine has collates by code unit and folds A to Z only, D889). A
// NULL string, or a count above `INT_MAX`, is an invalid parameter:
// `_NLSCMPERROR` with `EINVAL`. A count of 0 compares nothing (0).

twin! {
    /// `int _stricoll(const char *a, const char *b)` (D894): `_stricmp`'s
    /// order.
    _stricoll, _o__stricoll => stricmp_in(a: Ptr, b: Ptr) -> i32
}

twin! {
    /// `int _strncoll(const char *a, const char *b, size_t count)` (D894)
    _strncoll, _o__strncoll => strncoll_in(a: Ptr, b: Ptr, n: Ptr) -> i32
}

twin! {
    /// `int _strnicoll(const char *a, const char *b, size_t count)` (D894)
    _strnicoll, _o__strnicoll => strnicoll_in(a: Ptr, b: Ptr, n: Ptr) -> i32
}

twin! {
    /// `int _wcsncoll(const wchar_t *a, const wchar_t *b, size_t count)` (D894)
    _wcsncoll, _o__wcsncoll => wcsncoll_in(a: Ptr, b: Ptr, n: Ptr) -> i32
}

twin! {
    /// `int _wcsnicoll(const wchar_t *a, const wchar_t *b, size_t count)` (D894)
    _wcsnicoll, _o__wcsnicoll => wcsnicoll_in(a: Ptr, b: Ptr, n: Ptr) -> i32
}

// The collations' `_l` forms (D895): their plain function's core; every
// locale minwine has collates by code unit and folds A to Z only (D889), so
// the `_locale_t` is not read.

twin_l! {
    /// `int _stricoll_l(const char *a, const char *b, _locale_t locale)`
    _stricoll_l, _o__stricoll_l => stricmp_in(a: Ptr, b: Ptr) -> i32
}

twin_l! {
    /// `int _strncoll_l(const char *a, const char *b, size_t count, _locale_t
    /// locale)`
    _strncoll_l, _o__strncoll_l => strncoll_in(a: Ptr, b: Ptr, n: Ptr) -> i32
}

twin_l! {
    /// `int _strnicoll_l(const char *a, const char *b, size_t count,
    /// _locale_t locale)`
    _strnicoll_l, _o__strnicoll_l => strnicoll_in(a: Ptr, b: Ptr, n: Ptr) -> i32
}

twin_l! {
    /// `int _wcsicoll_l(const wchar_t *a, const wchar_t *b, _locale_t locale)`
    _wcsicoll_l, _o__wcsicoll_l => wcsicmp_in(a: Ptr, b: Ptr) -> i32
}

twin_l! {
    /// `int _wcsncoll_l(const wchar_t *a, const wchar_t *b, size_t count,
    /// _locale_t locale)`
    _wcsncoll_l, _o__wcsncoll_l => wcsncoll_in(a: Ptr, b: Ptr, n: Ptr) -> i32
}

twin_l! {
    /// `int _wcsnicoll_l(const wchar_t *a, const wchar_t *b, size_t count,
    /// _locale_t locale)`
    _wcsnicoll_l, _o__wcsnicoll_l => wcsnicoll_in(a: Ptr, b: Ptr, n: Ptr) -> i32
}

twin! {
    /// `wchar_t *_wcslwr(wchar_t *str)` (D894): `_wcsupr`'s rules with
    /// `towlower`.
    _wcslwr, _o__wcslwr => wcslwr_in(s: Ptr) -> u64
}

twin! {
    /// `wchar_t *_wcslwr_l(wchar_t *str, _locale_t locale)` (D895): `_wcslwr`
    /// in the `_locale_t`'s `LC_CTYPE` locale, or the calling state's for
    /// NULL.
    _wcslwr_l, _o__wcslwr_l => wcslwr_l_in(s: Ptr, locale: Ptr) -> u64
}

// `_strset`, `_strnset` and their wide and `_s` forms (D894, Learn "_strset,
// ...", "_strnset, ...", "_strset_s, ...", "_strnset_s, ..."): every
// character, or the first `count`, of the string set to `c`, the terminator
// kept. A NULL string is an invalid parameter: NULL (the plain forms) or
// `EINVAL`. The `_s` forms also refuse a size of 0 (`EINVAL`) and a string
// not terminated within its size (`EINVAL`, the string emptied; inferred, as
// the other in-place `_s` functions here).

twin! {
    /// `wchar_t *_wcsset(wchar_t *str, wchar_t c)` (D894)
    _wcsset, _o__wcsset => wcsset_in(s: Ptr, c: u16) -> u64
}

twin! {
    /// `wchar_t *_wcsnset(wchar_t *str, wchar_t c, size_t count)` (D894)
    _wcsnset, _o__wcsnset => wcsnset_in(s: Ptr, c: u16, count: Ptr) -> u64
}

/// `char *_strset(char *str, int c)` (D1271, Learn "_strset, ...")
#[unsafe(no_mangle)]
pub extern "C" fn _strset(s: Ptr, c: i32) -> u64 {
    strset(State::App, nt_types::wide(s), c, u64::MAX)
}

/// `char *_strnset(char *str, int c, size_t count)` (D1271, Learn "_strnset,
/// ...")
#[unsafe(no_mangle)]
pub extern "C" fn _strnset(s: Ptr, c: i32, count: Ptr) -> u64 {
    strset(State::App, nt_types::wide(s), c, nt_types::wide(count))
}

/// `wchar_t *wcsncat(wchar_t *dest, const wchar_t *src, size_t count)`
/// (D1271): at most `count` units and a NUL after `dest`'s.
#[unsafe(no_mangle)]
pub extern "C" fn wcsncat(dest: Ptr, src: Ptr, count: Ptr) -> u64 {
    crt_text::string::wcsncat(nt_types::wide(dest), nt_types::wide(src), nt_types::wide(count))
}

/// `size_t __wcsncnt(const wchar_t *str, size_t count)` (D1271): see
/// [`__strncnt`].
#[unsafe(no_mangle)]
pub extern "C" fn __wcsncnt(s: Ptr, count: Ptr) -> u64 {
    let (s, count) = (GuestPtr::<u16>::new(nt_types::wide(s)), nt_types::wide(count));
    (0..count).find(|&i| s.add(i as usize).read() == 0).unwrap_or(count)
}

/// `void *_memccpy(void *dest, const void *src, int c, size_t count)`
/// (D1271, Learn "_memccpy"): bytes up to and including the first `c`, at
/// most `count`; the byte after the copied `c`, or NULL when there was none.
#[unsafe(no_mangle)]
pub extern "C" fn _memccpy(dest: Ptr, src: Ptr, c: i32, count: Ptr) -> u64 {
    memccpy(nt_types::wide(dest), nt_types::wide(src), c, nt_types::wide(count))
}

twin! {
    /// `errno_t _strset_s(char *str, size_t numberOfElements, int c)` (D894)
    _strset_s, _o__strset_s => strset_s_in(s: Ptr, size: Ptr, c: i32) -> i32
}

twin! {
    /// `errno_t _strnset_s(char *str, size_t numberOfElements, int c, size_t
    /// count)` (D894)
    _strnset_s, _o__strnset_s => strnset_s_in(s: Ptr, size: Ptr, c: i32, count: Ptr) -> i32
}

twin! {
    /// `errno_t _wcsset_s(wchar_t *str, size_t numberOfElements, wchar_t c)`
    /// (D894)
    _wcsset_s, _o__wcsset_s => wcsset_s_in(s: Ptr, size: Ptr, c: u16) -> i32
}

twin! {
    /// `errno_t _wcsnset_s(wchar_t *str, size_t numberOfElements, wchar_t c,
    /// size_t count)` (D894)
    _wcsnset_s, _o__wcsnset_s => wcsnset_s_in(s: Ptr, size: Ptr, c: u16, count: Ptr) -> i32
}

twin! {
    /// `void _swab(char *src, char *dest, int n)` (D894, Learn "_swab"):
    /// each pair of the first `n` bytes swapped into `dest`; an odd last
    /// byte is not copied. A NULL buffer or a negative `n` is an invalid
    /// parameter (`EINVAL`).
    _swab, _o__swab => swab_in(src: Ptr, dst: Ptr, n: i32)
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
    _wcsdup, _o__wcsdup => wcsdup_in(s: Ptr) -> u64
}

// ------------------------------------------------ collation and error table (D182)

twin! {
    /// `int wcscoll(const wchar_t *a, const wchar_t *b)`: ordinal in D107's
    /// locales ("C" order; the English locale's linguistic order is not
    /// implemented). NULL is an invalid parameter (`_NLSCMPERROR`).
    wcscoll, _o_wcscoll => wcscoll_in(a: Ptr, b: Ptr) -> i32
}

twin_l! {
    /// `int _wcscoll_l(const wchar_t *a, const wchar_t *b, _locale_t locale)`
    /// (D895): `wcscoll`'s code-unit order, which no locale changes here.
    _wcscoll_l, _o__wcscoll_l => wcscoll_in(a: Ptr, b: Ptr) -> i32
}

/// `size_t wcsxfrm(wchar_t *dst, const wchar_t *src, size_t count)`: the
/// English-US key transform (D214); other locales retain identity. Returns
/// required units, with bounded copy and NUL only when count > required.
#[unsafe(no_mangle)]
pub extern "C" fn wcsxfrm(dst: Ptr, src: Ptr, count: Ptr) -> u64 {
    let dst = nt_types::wide(dst);
    let src = nt_types::wide(src);
    let count = nt_types::wide(count);
    wcsxfrm_l_in(State::App, dst, src, count, 0)
}

twin! {
    /// `size_t _wcsxfrm_l(wchar_t *dst, const wchar_t *src, size_t count,
    /// _locale_t locale)` (D895): `wcsxfrm` in the `_locale_t`'s
    /// `LC_COLLATE` locale, or the calling state's for NULL.
    _wcsxfrm_l, _o__wcsxfrm_l => wcsxfrm_l_in(dst: Ptr, src: Ptr, count: Ptr, locale: Ptr) -> u64
}

twin! {
    /// `int strcoll(const char *a, const char *b)` (D764): byte order in every
    /// locale minwine has, as `wcscoll` is ordinal (the English locale's
    /// linguistic order is not implemented). NULL is an invalid parameter
    /// (`_NLSCMPERROR`). The twin reports through the OS state (D889; it was
    /// an alias of the plain function, against D154).
    strcoll, _o_strcoll => strcoll_in(a: Ptr, b: Ptr) -> i32
}

twin_l! {
    /// `int _strcoll_l(const char *a, const char *b, _locale_t locale)`
    /// (D895): `strcoll`'s byte order, which no locale changes here.
    _strcoll_l, _o__strcoll_l => strcoll_in(a: Ptr, b: Ptr) -> i32
}

/// `size_t strxfrm(char *dst, const char *src, size_t count)` (D764): the
/// identity transform, which `strcoll`'s byte order needs: the length of
/// `src`; the string and its terminator are copied when `count` exceeds
/// it, else `dst` is left as it was.
#[unsafe(no_mangle)]
pub extern "C" fn strxfrm(dst: Ptr, src: Ptr, count: Ptr) -> u64 {
    let dst = nt_types::wide(dst);
    let src = nt_types::wide(src);
    let count = nt_types::wide(count);
    strxfrm_in(State::App, dst, src, count)
}

twin_l! {
    /// `size_t _strxfrm_l(char *dst, const char *src, size_t count, _locale_t
    /// locale)` (D895): `strxfrm`'s identity transform in every locale
    /// minwine has, so the `_locale_t` is not read.
    _strxfrm_l, _o__strxfrm_l => strxfrm_in(dst: Ptr, src: Ptr, count: Ptr) -> u64
}

/// `_sys_errlist`'s storage: pointers to [`MESSAGES`], filled on first use.
static ERRLIST: [guest_common::sync::AtomicPointer; MESSAGES.len()] =
    [const { guest_common::sync::AtomicPointer::new(0) }; MESSAGES.len()];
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
