//! ntdll's character classes and case mappings, and `_errno` (M11, D1161):
//! `crt::ntcrt`'s classes, ASCII for the byte functions and Latin-1 for
//! the wide ones.

use crt::ntcrt::{self, ALNUM, ALPHA, CONTROL, DIGIT, GRAPH, HEX, LETTER, LOWER, PRINT, PUNCT, SPACE, UPPER};
use guest_common::field;
use nt_types::abi::TebBlock;
use rtl::{case, cp1252};

use crate::ptr::{self, GuestPtr};

/// `int isalnum(int c)`
#[unsafe(no_mangle)]
pub extern "C" fn isalnum(c: i32) -> i32 {
    ntcrt::narrow_is(c, ALNUM)
}

/// `int isalpha(int c)`
#[unsafe(no_mangle)]
pub extern "C" fn isalpha(c: i32) -> i32 {
    ntcrt::narrow_is(c, ALPHA)
}

/// `int iscntrl(int c)`
#[unsafe(no_mangle)]
pub extern "C" fn iscntrl(c: i32) -> i32 {
    ntcrt::narrow_is(c, CONTROL)
}

/// `int isdigit(int c)`
#[unsafe(no_mangle)]
pub extern "C" fn isdigit(c: i32) -> i32 {
    ntcrt::narrow_is(c, DIGIT)
}

/// `int isgraph(int c)`
#[unsafe(no_mangle)]
pub extern "C" fn isgraph(c: i32) -> i32 {
    ntcrt::narrow_is(c, GRAPH)
}

/// `int islower(int c)`
#[unsafe(no_mangle)]
pub extern "C" fn islower(c: i32) -> i32 {
    ntcrt::narrow_is(c, LOWER)
}

/// `int isprint(int c)`
#[unsafe(no_mangle)]
pub extern "C" fn isprint(c: i32) -> i32 {
    ntcrt::narrow_is(c, PRINT)
}

/// `int ispunct(int c)`
#[unsafe(no_mangle)]
pub extern "C" fn ispunct(c: i32) -> i32 {
    ntcrt::narrow_is(c, PUNCT)
}

/// `int isspace(int c)`
#[unsafe(no_mangle)]
pub extern "C" fn isspace(c: i32) -> i32 {
    ntcrt::narrow_is(c, SPACE)
}

/// `int isupper(int c)`
#[unsafe(no_mangle)]
pub extern "C" fn isupper(c: i32) -> i32 {
    ntcrt::narrow_is(c, UPPER)
}

/// `int isxdigit(int c)`
#[unsafe(no_mangle)]
pub extern "C" fn isxdigit(c: i32) -> i32 {
    ntcrt::narrow_is(c, HEX)
}

/// `int __isascii(int c)`
#[unsafe(no_mangle)]
pub extern "C" fn __isascii(c: i32) -> i32 {
    i32::from((0..0x80).contains(&c))
}

/// `int __toascii(int c)`: the low seven bits.
#[unsafe(no_mangle)]
pub extern "C" fn __toascii(c: i32) -> i32 {
    c & 0x7f
}

/// `int __iscsym(int c)`: a letter, a digit or an underscore.
#[unsafe(no_mangle)]
pub extern "C" fn __iscsym(c: i32) -> i32 {
    i32::from(ntcrt::is_symbol(c, false))
}

/// `int __iscsymf(int c)`: a letter or an underscore.
#[unsafe(no_mangle)]
pub extern "C" fn __iscsymf(c: i32) -> i32 {
    i32::from(ntcrt::is_symbol(c, true))
}

/// `int iswctype(wint_t c, wctype_t type)`: the bits of `type` that `c`
/// has.
#[unsafe(no_mangle)]
pub extern "C" fn iswctype(c: u16, class: u16) -> i32 {
    ntcrt::wide_is(u32::from(c), class)
}

/// `int iswalnum(wint_t c)`
#[unsafe(no_mangle)]
pub extern "C" fn iswalnum(c: u16) -> i32 {
    iswctype(c, LETTER | ALNUM)
}

/// `int iswalpha(wint_t c)`
#[unsafe(no_mangle)]
pub extern "C" fn iswalpha(c: u16) -> i32 {
    iswctype(c, LETTER | ALPHA)
}

/// `int iswascii(wint_t c)`
#[unsafe(no_mangle)]
pub extern "C" fn iswascii(c: u16) -> i32 {
    i32::from(c < 0x80)
}

/// `int iswdigit(wint_t c)`
#[unsafe(no_mangle)]
pub extern "C" fn iswdigit(c: u16) -> i32 {
    iswctype(c, DIGIT)
}

/// `int iswgraph(wint_t c)`
#[unsafe(no_mangle)]
pub extern "C" fn iswgraph(c: u16) -> i32 {
    iswctype(c, LETTER | GRAPH)
}

/// `int iswlower(wint_t c)`
#[unsafe(no_mangle)]
pub extern "C" fn iswlower(c: u16) -> i32 {
    iswctype(c, LOWER)
}

/// `int iswprint(wint_t c)`
#[unsafe(no_mangle)]
pub extern "C" fn iswprint(c: u16) -> i32 {
    iswctype(c, LETTER | PRINT)
}

/// `int iswspace(wint_t c)`
#[unsafe(no_mangle)]
pub extern "C" fn iswspace(c: u16) -> i32 {
    iswctype(c, SPACE)
}

/// `int iswxdigit(wint_t c)`
#[unsafe(no_mangle)]
pub extern "C" fn iswxdigit(c: u16) -> i32 {
    iswctype(c, HEX)
}

/// `int tolower(int c)`: A to Z of the low byte, the rest of `c` kept.
#[unsafe(no_mangle)]
pub extern "C" fn tolower(c: i32) -> i32 {
    ntcrt::lower(c)
}

/// `int _tolower(int c)`: for an uppercase letter, unchecked (Learn).
#[unsafe(no_mangle)]
pub extern "C" fn _tolower(c: i32) -> i32 {
    c.wrapping_add(0x20)
}

/// `int _toupper(int c)`: for a lowercase letter, unchecked (Learn).
#[unsafe(no_mangle)]
pub extern "C" fn _toupper(c: i32) -> i32 {
    c.wrapping_sub(0x20)
}

/// `int toupper(int c)`: the low byte in the ANSI code page, through the
/// uppercase of `RtlUpcaseUnicodeChar`. A byte whose uppercase the code
/// page lacks, and under a UTF-8 code page a byte that is no character,
/// stays (inferred). -1 (`EOF`) is -1, as C says.
#[unsafe(no_mangle)]
pub extern "C" fn toupper(c: i32) -> i32 {
    if c == -1 {
        return c;
    }
    let byte = c as u8;
    let upper = if byte < 0x80 || crate::actctx::utf8_ansi() {
        byte.to_ascii_uppercase()
    } else {
        cp1252::from_unicode(case::upcase(cp1252::to_unicode(byte))).unwrap_or(byte)
    };
    i32::from(upper)
}

/// `wint_t towlower(wint_t c)`: Latin-1's capitals only.
#[unsafe(no_mangle)]
pub extern "C" fn towlower(c: u16) -> u16 {
    ntcrt::wide_lower(c)
}

/// `wint_t towupper(wint_t c)`: `RtlUpcaseUnicodeChar`.
#[unsafe(no_mangle)]
pub extern "C" fn towupper(c: u16) -> u16 {
    case::upcase(c)
}

/// `int *_errno(void)`: the thread's `errno`, 0 until the program writes
/// it. No function of ntdll does (D987, D1161). It is in minwine's own part
/// of the TEB's pages, not in a TLS slot (D1162).
#[unsafe(no_mangle)]
pub extern "C" fn _errno() -> u64 {
    field!(GuestPtr::<TebBlock>::new(ptr::teb()), TebBlock.crt_errno).addr()
}
