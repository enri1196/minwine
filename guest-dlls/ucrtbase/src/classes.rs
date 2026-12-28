//! The `_l` forms of the character class functions, the C identifier classes
//! and `wctrans` (D1271). Each narrow `_l` form is its plain function's core
//! in the `_locale_t`'s `LC_CTYPE` locale, or in the application's for NULL
//! (D895); the wide ones read no locale, as their plain functions (D889).

use crt_text::locale::LocalePtr;
use guest_common::ptr::GuestPtr;

use crate::errno::State;
use crate::string::{ALPHA, BLANK, CONTROL, DIGIT, HEX, LOWER, PUNCT, SPACE, UPPER, iswctype_in, narrow_at};

/// Learn "isalpha, iswalpha, _isalpha_l, _iswalpha_l" and its siblings.
macro_rules! narrow_l {
    ($($name:ident = $mask:expr;)*) => {$(
        #[doc = concat!("`int ", stringify!($name), "(int c, _locale_t locale)`")]
        #[unsafe(no_mangle)]
        pub extern "C" fn $name(c: i32, locale: LocalePtr) -> i32 {
            narrow_l(c, $mask, locale)
        }
    )*};
}

fn narrow_l(c: i32, mask: u32, locale: LocalePtr) -> i32 {
    narrow_at(State::App, crate::locale::ctype_of(State::App, locale), c, mask)
}

narrow_l! {
    _isalpha_l = ALPHA;
    _isupper_l = UPPER;
    _islower_l = LOWER;
    _isdigit_l = DIGIT;
    _isxdigit_l = HEX;
    _isspace_l = SPACE;
    _ispunct_l = PUNCT;
    _isalnum_l = ALPHA | DIGIT;
    _isprint_l = BLANK | PUNCT | ALPHA | DIGIT;
    _isgraph_l = PUNCT | ALPHA | DIGIT;
    _iscntrl_l = CONTROL;
}

/// `int _isblank_l(int c, _locale_t locale)`: not the tab, whose class bits have no
/// `_BLANK` and which only `isblank` knows (native run C17).
#[unsafe(no_mangle)]
pub extern "C" fn _isblank_l(c: i32, locale: LocalePtr) -> i32 {
    narrow_l(c, BLANK, locale)
}

fn wide(c: u16, mask: u32) -> i32 {
    iswctype_in(State::App, c, mask as u16)
}

macro_rules! wide_l {
    ($($name:ident = $mask:expr;)*) => {$(
        #[doc = concat!("`int ", stringify!($name), "(wint_t c, _locale_t locale)`")]
        #[unsafe(no_mangle)]
        pub extern "C" fn $name(c: u16, _locale: LocalePtr) -> i32 {
            wide(c, $mask)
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

/// `int _iswblank_l(wint_t c, _locale_t locale)`: see [`_isblank_l`].
#[unsafe(no_mangle)]
pub extern "C" fn _iswblank_l(c: u16, _locale: LocalePtr) -> i32 {
    if c == 0x09 { BLANK as i32 } else { wide(c, BLANK) }
}

/// Learn "iscsym, iscsymf, __iscsym, __iswcsym, __iscsymf, __iswcsymf": a
/// letter, an underscore or, unless it is the first (`f`), a digit. Learn
/// gives "a nonzero value"; here 1.
fn symbol(class: i32, c: u32) -> i32 {
    i32::from(class != 0 || c == u32::from(b'_'))
}

/// `int __iscsym(int c)`
#[unsafe(no_mangle)]
pub extern "C" fn __iscsym(c: i32) -> i32 {
    symbol(narrow_l(c, ALPHA | DIGIT, GuestPtr::null()), c as u32)
}

/// `int __iscsymf(int c)`
#[unsafe(no_mangle)]
pub extern "C" fn __iscsymf(c: i32) -> i32 {
    symbol(narrow_l(c, ALPHA, GuestPtr::null()), c as u32)
}

/// `int __iswcsym(wint_t c)`
#[unsafe(no_mangle)]
pub extern "C" fn __iswcsym(c: u16) -> i32 {
    symbol(wide(c, ALPHA | DIGIT), c.into())
}

/// `int __iswcsymf(wint_t c)`
#[unsafe(no_mangle)]
pub extern "C" fn __iswcsymf(c: u16) -> i32 {
    symbol(wide(c, ALPHA), c.into())
}

/// `int _iswcsym_l(wint_t c, _locale_t locale)`
#[unsafe(no_mangle)]
pub extern "C" fn _iswcsym_l(c: u16, _locale: LocalePtr) -> i32 {
    __iswcsym(c)
}

/// `int _iswcsymf_l(wint_t c, _locale_t locale)`
#[unsafe(no_mangle)]
pub extern "C" fn _iswcsymf_l(c: u16, _locale: LocalePtr) -> i32 {
    __iswcsymf(c)
}

/// `int __isascii(int c)`: 1 for 0 to 0x7F, else 0.
#[unsafe(no_mangle)]
pub extern "C" fn __isascii(c: i32) -> i32 {
    i32::from((0..0x80).contains(&c))
}

/// `int __toascii(int c)`: the low seven bits.
#[unsafe(no_mangle)]
pub extern "C" fn __toascii(c: i32) -> i32 {
    c & 0x7f
}

/// `wctrans_t wctrans(const char *property)`: 2 for "tolower", 1 for
/// "toupper", 0 for any other name. A NULL name faults, as `wctype`'s does.
#[unsafe(no_mangle)]
pub extern "C" fn wctrans(name: GuestPtr<u8>) -> u16 {
    crt::classification::wctrans(crate::ptr::cstr(name))
}

/// `wint_t towctrans(wint_t c, wctrans_t category)`: `towupper` for
/// `wctrans("toupper")`, `towlower` for any other value (C leaves those
/// undefined).
#[unsafe(no_mangle)]
pub extern "C" fn towctrans(c: u16, category: u16) -> u16 {
    crate::string::wide_case(State::App, c, category == crt::classification::TO_UPPER)
}
