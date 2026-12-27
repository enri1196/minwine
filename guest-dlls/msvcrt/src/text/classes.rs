//! Character classes and case (D1322): the `_l` forms, the wide classes and
//! the case functions msvcrt exports besides [`crate::string`]'s.
//!
//! `is_wctype` is `iswctype` under its older name, by an `exports.def` alias.

use crt_text::locale::LocalePtr;
use crt_text::string::*;

use super::Vc;

/// Learn "isalpha, iswalpha, _isalpha_l, _iswalpha_l" and its siblings.
macro_rules! narrow_l {
    ($($name:ident = $mask:expr;)*) => {$(
        #[doc = concat!("`int ", stringify!($name), "(int c, _locale_t locale)`")]
        #[unsafe(no_mangle)]
        pub extern "C" fn $name(c: i32, locale: LocalePtr) -> i32 {
            narrow_at(Vc, crt_text::locale::ctype_of(Vc, locale), c, $mask)
        }
    )*};
}

narrow_l! {
    _isalpha_l = ALPHA;
    _isupper_l = UPPER;
    _islower_l = LOWER;
    _isdigit_l = DIGIT;
    _isxdigit_l = HEX;
    _isspace_l = SPACE;
    _isalnum_l = ALPHA | DIGIT;
    _isprint_l = BLANK | PUNCT | ALPHA | DIGIT;
    _isgraph_l = PUNCT | ALPHA | DIGIT;
    _iscntrl_l = CONTROL;
}

/// The wide classes, which are the same in every locale (D107).
macro_rules! wide {
    ($($name:ident = $mask:expr;)*) => {$(
        #[doc = concat!("`int ", stringify!($name), "(wint_t c)`")]
        #[unsafe(no_mangle)]
        pub extern "C" fn $name(c: u16) -> i32 {
            iswctype_in(Vc, c, ($mask) as u16)
        }
    )*};
}

wide! {
    iswalpha = ALPHA;
    iswupper = UPPER;
    iswlower = LOWER;
    iswdigit = DIGIT;
    iswxdigit = HEX;
    iswspace = SPACE;
    iswpunct = PUNCT;
    iswalnum = ALPHA | DIGIT;
    iswprint = BLANK | PUNCT | ALPHA | DIGIT;
    iswgraph = PUNCT | ALPHA | DIGIT;
    iswcntrl = CONTROL;
}

macro_rules! wide_l {
    ($($name:ident = $mask:expr;)*) => {$(
        #[doc = concat!("`int ", stringify!($name), "(wint_t c, _locale_t locale)`")]
        #[unsafe(no_mangle)]
        pub extern "C" fn $name(c: u16, _locale: LocalePtr) -> i32 {
            iswctype_in(Vc, c, ($mask) as u16)
        }
    )*};
}

wide_l! {
    _iswalpha_l = ALPHA;
    _iswupper_l = UPPER;
    _iswlower_l = LOWER;
    _iswdigit_l = DIGIT;
    _iswxdigit_l = HEX;
    _iswspace_l = SPACE;
    _iswpunct_l = PUNCT;
    _iswalnum_l = ALPHA | DIGIT;
    _iswprint_l = BLANK | PUNCT | ALPHA | DIGIT;
    _iswgraph_l = PUNCT | ALPHA | DIGIT;
    _iswcntrl_l = CONTROL;
}

text! {
    _isctype => isctype_in(c: i32, mask: i32) -> i32;
    _isctype_l => isctype_l_in(c: i32, mask: i32, locale: LocalePtr) -> i32;
    _isleadbyte_l => isleadbyte_l_in(c: i32, locale: LocalePtr) -> i32;
    _tolower_l => tolower_l_in(c: i32, locale: LocalePtr) -> i32;
    _toupper_l => toupper_l_in(c: i32, locale: LocalePtr) -> i32;
    _towlower_l => towlower_l_in(c: u16, locale: LocalePtr) -> u16;
    _towupper_l => towupper_l_in(c: u16, locale: LocalePtr) -> u16;
    iswctype => iswctype_in(c: u16, mask: u16) -> i32;
    towlower => towlower_in(c: u16) -> u16;
    towupper => towupper_in(c: u16) -> u16;
}

text_l! {
    _iswctype_l => iswctype_in(c: u16, mask: u16) -> i32;
}

/// `int iswascii(wint_t c)`: 1 below 0x80, else 0.
#[unsafe(no_mangle)]
pub extern "C" fn iswascii(c: u16) -> i32 {
    i32::from(c < 0x80)
}

/// `int _tolower(int c)`: for an uppercase letter only (Learn); any other `c`
/// is moved the same way.
#[unsafe(no_mangle)]
pub extern "C" fn _tolower(c: i32) -> i32 {
    c.wrapping_add(0x20)
}

/// `int _toupper(int c)`: for a lowercase letter only (Learn); see
/// [`_tolower`].
#[unsafe(no_mangle)]
pub extern "C" fn _toupper(c: i32) -> i32 {
    c.wrapping_sub(0x20)
}

/// Learn "iscsym, iscsymf, __iscsym, __iswcsym, __iscsymf, __iswcsymf": a
/// letter, an underscore or, unless it is the first (`f`), a digit; 1, where
/// Learn has "a nonzero value".
fn symbol(c: i32, mask: u32) -> i32 {
    i32::from(narrow(Vc, c, mask) != 0 || c == i32::from(b'_'))
}

/// `int __iscsym(int c)`
#[unsafe(no_mangle)]
pub extern "C" fn __iscsym(c: i32) -> i32 {
    symbol(c, ALPHA | DIGIT)
}

/// `int __iscsymf(int c)`
#[unsafe(no_mangle)]
pub extern "C" fn __iscsymf(c: i32) -> i32 {
    symbol(c, ALPHA)
}

/// `int _chvalidator(int c, int mask)`: what the class functions of Visual
/// C++'s debug `<ctype.h>` call, the classes of `mask` that `c` has. The debug
/// runtime asserts that `c` is EOF or a byte; msvcrt.dll is no debug one.
#[unsafe(no_mangle)]
pub extern "C" fn _chvalidator(c: i32, mask: i32) -> i32 {
    isctype_in(Vc, c, mask)
}

/// `int _chvalidator_l(_locale_t locale, int c, int mask)`: the locale comes
/// first.
#[unsafe(no_mangle)]
pub extern "C" fn _chvalidator_l(locale: LocalePtr, c: i32, mask: i32) -> i32 {
    isctype_l_in(Vc, c, mask, locale)
}
