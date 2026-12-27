//! The strings and memory functions msvcrt exports besides [`crate::string`]'s
//! (D1322): `crt_text`'s cores over msvcrt's state.
//!
//! `_strcmpi` is `_stricmp` under its older name, by an `exports.def` alias.

use crt_text::secure::*;
use crt_text::string::*;
use nt_types::Ptr;

use super::Vc;

text! {
    __wcserror => wcserror_prefixed_in(prefix: Ptr) -> u64;
    __wcserror_s => wcserror_prefixed_s_in(buffer: Ptr, size: Ptr, prefix: Ptr) -> i32;
    _memicmp => memicmp_in(a: Ptr, b: Ptr, n: Ptr) -> i32;
    _strerror => strerror_prefixed_in(prefix: Ptr) -> u64;
    _strerror_s => strerror_prefixed_s_in(buffer: Ptr, size: Ptr, prefix: Ptr) -> i32;
    _strlwr => strlwr_in(s: Ptr) -> u64;
    _strlwr_l => strlwr_l_in(s: Ptr, locale: Ptr) -> u64;
    _strlwr_s => strlwr_s_in(s: Ptr, size: Ptr) -> i32;
    _strlwr_s_l => strlwr_s_l_in(s: Ptr, size: Ptr, locale: Ptr) -> i32;
    _strncoll => strncoll_in(a: Ptr, b: Ptr, n: Ptr) -> i32;
    _strnicoll => strnicoll_in(a: Ptr, b: Ptr, n: Ptr) -> i32;
    _strnset_s => strnset_s_in(s: Ptr, size: Ptr, c: i32, count: Ptr) -> i32;
    _strset_s => strset_s_in(s: Ptr, size: Ptr, c: i32) -> i32;
    _strupr => strupr_in(s: Ptr) -> u64;
    _strupr_l => strupr_l_in(s: Ptr, locale: Ptr) -> u64;
    _strupr_s => strupr_s_in(s: Ptr, size: Ptr) -> i32;
    _strupr_s_l => strupr_s_l_in(s: Ptr, size: Ptr, locale: Ptr) -> i32;
    _swab => swab_in(src: Ptr, dst: Ptr, n: i32);
    _wcsdup => wcsdup_in(s: Ptr) -> u64;
    _wcserror => wcserror_in(errnum: i32) -> u64;
    _wcserror_s => wcserror_s_in(buffer: Ptr, size: Ptr, errnum: i32) -> i32;
    _wcsicmp => wcsicmp_in(a: Ptr, b: Ptr) -> i32;
    _wcslwr => wcslwr_in(s: Ptr) -> u64;
    _wcslwr_l => wcslwr_l_in(s: Ptr, locale: Ptr) -> u64;
    _wcsncoll => wcsncoll_in(a: Ptr, b: Ptr, n: Ptr) -> i32;
    _wcsnicoll => wcsnicoll_in(a: Ptr, b: Ptr, n: Ptr) -> i32;
    _wcsnset => wcsnset_in(s: Ptr, c: u16, count: Ptr) -> u64;
    _wcsnset_s => wcsnset_s_in(s: Ptr, size: Ptr, c: u16, count: Ptr) -> i32;
    _wcsset => wcsset_in(s: Ptr, c: u16) -> u64;
    _wcsset_s => wcsset_s_in(s: Ptr, size: Ptr, c: u16) -> i32;
    _wcsupr => wcsupr_in(s: Ptr) -> u64;
    _wcsupr_l => wcsupr_l_in(s: Ptr, locale: Ptr) -> u64;
    _wcsxfrm_l => wcsxfrm_l_in(dst: Ptr, src: Ptr, count: Ptr, locale: Ptr) -> u64;
    strtok_s => strtok_s_in(s: Ptr, delim: Ptr, context: Ptr) -> u64;
    wcscoll => wcscoll_in(a: Ptr, b: Ptr) -> i32;
    _wcslwr_s => wcslwr_s_in(s: Ptr, size: Ptr) -> i32;
    _wcslwr_s_l => wcslwr_s_l_in(s: Ptr, size: Ptr, locale: Ptr) -> i32;
    _wcsupr_s => wcsupr_s_in(s: Ptr, size: Ptr) -> i32;
    _wcsupr_s_l => wcsupr_s_l_in(s: Ptr, size: Ptr, locale: Ptr) -> i32;
    wcstok_s => wcstok_s_in(s: Ptr, delim: Ptr, context: Ptr) -> u64;
}

text! {
    _memicmp_l => memicmp_l_in(a: Ptr, b: Ptr, n: Ptr, locale: Ptr) -> i32;
    _strcoll_l => strcoll_l_in(a: Ptr, b: Ptr, locale: Ptr) -> i32;
    _stricmp_l => stricmp_l_in(a: Ptr, b: Ptr, locale: Ptr) -> i32;
    _stricoll_l => stricoll_l_in(a: Ptr, b: Ptr, locale: Ptr) -> i32;
    _strncoll_l => strncoll_l_in(a: Ptr, b: Ptr, n: Ptr, locale: Ptr) -> i32;
    _strnicmp_l => strnicmp_l_in(a: Ptr, b: Ptr, n: Ptr, locale: Ptr) -> i32;
    _strnicoll_l => strnicoll_l_in(a: Ptr, b: Ptr, n: Ptr, locale: Ptr) -> i32;
    _wcscoll_l => wcscoll_l_in(a: Ptr, b: Ptr, locale: Ptr) -> i32;
    _wcsicmp_l => wcsicmp_l_in(a: Ptr, b: Ptr, locale: Ptr) -> i32;
    _wcsicoll_l => wcsicoll_l_in(a: Ptr, b: Ptr, locale: Ptr) -> i32;
    _wcsncoll_l => wcsncoll_l_in(a: Ptr, b: Ptr, n: Ptr, locale: Ptr) -> i32;
    _wcsnicmp_l => wcsnicmp_l_in(a: Ptr, b: Ptr, n: Ptr, locale: Ptr) -> i32;
    _wcsnicoll_l => wcsnicoll_l_in(a: Ptr, b: Ptr, n: Ptr, locale: Ptr) -> i32;
}

// The `_locale_t` is not read: the key is the "C" one in every locale.
text_l! {
    _strxfrm_l => strxfrm_in(dst: Ptr, src: Ptr, count: Ptr) -> u64;
}

/// `int _stricoll(const char *string1, const char *string2)`
#[unsafe(no_mangle)]
pub extern "C" fn _stricoll(a: Ptr, b: Ptr) -> i32 {
    stricoll_l_in(Vc, nt_types::wide(a), nt_types::wide(b), 0)
}

/// `int _wcsicoll(const wchar_t *string1, const wchar_t *string2)`
#[unsafe(no_mangle)]
pub extern "C" fn _wcsicoll(a: Ptr, b: Ptr) -> i32 {
    wcsicoll_l_in(Vc, nt_types::wide(a), nt_types::wide(b), 0)
}

/// The `_s` copies and concatenations: one core over one unit size.
macro_rules! bounded_s {
    ($($name:ident => $core:ident($($a:ident),*), $unit:expr;)*) => {$(
        #[doc = concat!("`errno_t ", stringify!($name), "`")]
        #[unsafe(no_mangle)]
        pub extern "C" fn $name($($a: Ptr),*) -> i32 {
            $core(Vc, $(nt_types::wide($a),)* $unit)
        }
    )*};
}

bounded_s! {
    strcpy_s => copy_s(dst, size, src), 1;
    wcscpy_s => copy_s(dst, size, src), 2;
    strncpy_s => ncopy_s(dst, size, src, count), 1;
    wcsncpy_s => ncopy_s(dst, size, src, count), 2;
    strcat_s => concat_s(dst, size, src), 1;
    wcscat_s => concat_s(dst, size, src), 2;
    strncat_s => nconcat_s(dst, size, src, count), 1;
    wcsncat_s => nconcat_s(dst, size, src, count), 2;
}

/// `wchar_t *wcstok(wchar_t *str, const wchar_t *delim)`: msvcrt's has no
/// context argument, which came with Visual Studio 2015 (Learn, "strtok,
/// _strtok_l, wcstok, ..."); the position is the thread's.
#[unsafe(no_mangle)]
pub extern "C" fn wcstok(s: Ptr, delim: Ptr) -> u64 {
    wcstok_in(Vc, nt_types::wide(s), nt_types::wide(delim), 0)
}

/// Exports over the cores that have no state.
macro_rules! stateless {
    ($($name:ident => $core:path, ($($a:ident: $t:tt),*);)*) => {$(
        #[doc = concat!("`", stringify!($name), "`")]
        #[unsafe(no_mangle)]
        pub extern "C" fn $name($($a: $t),*) -> u64 {
            $core($(crt_text::arg!($t, $a)),*)
        }
    )*};
}

stateless! {
    strncat => crt_text::string::strncat, (dst: Ptr, src: Ptr, n: Ptr);
    _strrev => strrev, (s: Ptr);
    _wcsrev => wcsrev, (s: Ptr);
    _memccpy => memccpy, (dst: Ptr, src: Ptr, c: i32, count: Ptr);
    wcscat => crt_text::string::wcscat, (dst: Ptr, src: Ptr);
    wcsncat => crt_text::string::wcsncat, (dst: Ptr, src: Ptr, count: Ptr);
    wcsncpy => crt_text::string::wcsncpy, (dst: Ptr, src: Ptr, n: Ptr);
    wcschr => crt_text::string::wcschr, (s: Ptr, c: u16);
    wcsrchr => crt_text::string::wcsrchr, (s: Ptr, c: u16);
    wcsspn => crt_text::string::wcsspn, (s: Ptr, set: Ptr);
    wcscspn => crt_text::string::wcscspn, (s: Ptr, set: Ptr);
    wcspbrk => crt_text::string::wcspbrk, (s: Ptr, set: Ptr);
}

/// `char *_strset(char *str, int c)`
#[unsafe(no_mangle)]
pub extern "C" fn _strset(s: Ptr, c: i32) -> u64 {
    strset(Vc, nt_types::wide(s), c, u64::MAX)
}

/// `char *_strnset(char *str, int c, size_t count)`
#[unsafe(no_mangle)]
pub extern "C" fn _strnset(s: Ptr, c: i32, count: Ptr) -> u64 {
    strset(Vc, nt_types::wide(s), c, nt_types::wide(count))
}

/// `size_t strxfrm(char *strDest, const char *strSource, size_t count)`
#[unsafe(no_mangle)]
pub extern "C" fn strxfrm(dst: Ptr, src: Ptr, count: Ptr) -> u64 {
    strxfrm_in(Vc, nt_types::wide(dst), nt_types::wide(src), nt_types::wide(count))
}

/// `size_t wcsxfrm(wchar_t *strDest, const wchar_t *strSource, size_t count)`
#[unsafe(no_mangle)]
pub extern "C" fn wcsxfrm(dst: Ptr, src: Ptr, count: Ptr) -> u64 {
    wcsxfrm_l_in(Vc, nt_types::wide(dst), nt_types::wide(src), nt_types::wide(count), 0)
}
