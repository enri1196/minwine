//! The strings and memory functions msvcrt exports besides [`crate::string`]'s
//! (D1322): `crt_text`'s cores over msvcrt's state.
//!
//! `_strcmpi` is `_stricmp` under its older name, by an `exports.def` alias.

use crt_text::locale::LocalePtr;
use crt_text::secure::*;
use crt_text::string::*;
use guest_common::ptr::GuestPtr;

use super::Vc;

text! {
    __wcserror => wcserror_prefixed_in(prefix: GuestPtr<u16>) -> GuestPtr<u16>;
    __wcserror_s => wcserror_prefixed_s_in(buffer: GuestPtr<u16>, size: usize, prefix: GuestPtr<u16>) -> i32;
    _memicmp => memicmp_in(a: GuestPtr<u8>, b: GuestPtr<u8>, n: usize) -> i32;
    _strerror => strerror_prefixed_in(prefix: GuestPtr<u8>) -> GuestPtr<u8>;
    _strerror_s => strerror_prefixed_s_in(buffer: GuestPtr<u8>, size: usize, prefix: GuestPtr<u8>) -> i32;
    _strlwr => strlwr_in(s: GuestPtr<u8>) -> GuestPtr<u8>;
    _strlwr_l => strlwr_l_in(s: GuestPtr<u8>, locale: LocalePtr) -> GuestPtr<u8>;
    _strlwr_s => strlwr_s_in(s: GuestPtr<u8>, size: usize) -> i32;
    _strlwr_s_l => strlwr_s_l_in(s: GuestPtr<u8>, size: usize, locale: LocalePtr) -> i32;
    _strncoll => strncoll_in(a: GuestPtr<u8>, b: GuestPtr<u8>, n: usize) -> i32;
    _strnicoll => strnicoll_in(a: GuestPtr<u8>, b: GuestPtr<u8>, n: usize) -> i32;
    _strnset_s => strnset_s_in(s: GuestPtr<u8>, size: usize, c: i32, count: usize) -> i32;
    _strset_s => strset_s_in(s: GuestPtr<u8>, size: usize, c: i32) -> i32;
    _strupr => strupr_in(s: GuestPtr<u8>) -> GuestPtr<u8>;
    _strupr_l => strupr_l_in(s: GuestPtr<u8>, locale: LocalePtr) -> GuestPtr<u8>;
    _strupr_s => strupr_s_in(s: GuestPtr<u8>, size: usize) -> i32;
    _strupr_s_l => strupr_s_l_in(s: GuestPtr<u8>, size: usize, locale: LocalePtr) -> i32;
    _swab => swab_in(src: GuestPtr<u8>, dst: GuestPtr<u8>, n: i32);
    _wcsdup => wcsdup_in(s: GuestPtr<u16>) -> GuestPtr<u16>;
    _wcserror => wcserror_in(errnum: i32) -> GuestPtr<u16>;
    _wcserror_s => wcserror_s_in(buffer: GuestPtr<u16>, size: usize, errnum: i32) -> i32;
    _wcsicmp => wcsicmp_in(a: GuestPtr<u16>, b: GuestPtr<u16>) -> i32;
    _wcslwr => wcslwr_in(s: GuestPtr<u16>) -> GuestPtr<u16>;
    _wcslwr_l => wcslwr_l_in(s: GuestPtr<u16>, locale: LocalePtr) -> GuestPtr<u16>;
    _wcsncoll => wcsncoll_in(a: GuestPtr<u16>, b: GuestPtr<u16>, n: usize) -> i32;
    _wcsnicoll => wcsnicoll_in(a: GuestPtr<u16>, b: GuestPtr<u16>, n: usize) -> i32;
    _wcsnset => wcsnset_in(s: GuestPtr<u16>, c: u16, count: usize) -> GuestPtr<u16>;
    _wcsnset_s => wcsnset_s_in(s: GuestPtr<u16>, size: usize, c: u16, count: usize) -> i32;
    _wcsset => wcsset_in(s: GuestPtr<u16>, c: u16) -> GuestPtr<u16>;
    _wcsset_s => wcsset_s_in(s: GuestPtr<u16>, size: usize, c: u16) -> i32;
    _wcsupr => wcsupr_in(s: GuestPtr<u16>) -> GuestPtr<u16>;
    _wcsupr_l => wcsupr_l_in(s: GuestPtr<u16>, locale: LocalePtr) -> GuestPtr<u16>;
    _wcsxfrm_l => wcsxfrm_l_in(dst: GuestPtr<u16>, src: GuestPtr<u16>, count: usize, locale: LocalePtr) -> usize;
    strtok_s => strtok_s_in(s: GuestPtr<u8>, delim: GuestPtr<u8>, context: GuestPtr<GuestPtr<u8>>) -> GuestPtr<u8>;
    wcscoll => wcscoll_in(a: GuestPtr<u16>, b: GuestPtr<u16>) -> i32;
    _wcslwr_s => wcslwr_s_in(s: GuestPtr<u16>, size: usize) -> i32;
    _wcslwr_s_l => wcslwr_s_l_in(s: GuestPtr<u16>, size: usize, locale: LocalePtr) -> i32;
    _wcsupr_s => wcsupr_s_in(s: GuestPtr<u16>, size: usize) -> i32;
    _wcsupr_s_l => wcsupr_s_l_in(s: GuestPtr<u16>, size: usize, locale: LocalePtr) -> i32;
    wcstok_s => wcstok_s_in(s: GuestPtr<u16>, delim: GuestPtr<u16>, context: GuestPtr<GuestPtr<u16>>) -> GuestPtr<u16>;
}

text! {
    _memicmp_l => memicmp_l_in(a: GuestPtr<u8>, b: GuestPtr<u8>, n: usize, locale: LocalePtr) -> i32;
    _strcoll_l => strcoll_l_in(a: GuestPtr<u8>, b: GuestPtr<u8>, locale: LocalePtr) -> i32;
    _stricmp_l => stricmp_l_in(a: GuestPtr<u8>, b: GuestPtr<u8>, locale: LocalePtr) -> i32;
    _stricoll_l => stricoll_l_in(a: GuestPtr<u8>, b: GuestPtr<u8>, locale: LocalePtr) -> i32;
    _strncoll_l => strncoll_l_in(a: GuestPtr<u8>, b: GuestPtr<u8>, n: usize, locale: LocalePtr) -> i32;
    _strnicmp_l => strnicmp_l_in(a: GuestPtr<u8>, b: GuestPtr<u8>, n: usize, locale: LocalePtr) -> i32;
    _strnicoll_l => strnicoll_l_in(a: GuestPtr<u8>, b: GuestPtr<u8>, n: usize, locale: LocalePtr) -> i32;
    _wcscoll_l => wcscoll_l_in(a: GuestPtr<u16>, b: GuestPtr<u16>, locale: LocalePtr) -> i32;
    _wcsicmp_l => wcsicmp_l_in(a: GuestPtr<u16>, b: GuestPtr<u16>, locale: LocalePtr) -> i32;
    _wcsicoll_l => wcsicoll_l_in(a: GuestPtr<u16>, b: GuestPtr<u16>, locale: LocalePtr) -> i32;
    _wcsncoll_l => wcsncoll_l_in(a: GuestPtr<u16>, b: GuestPtr<u16>, n: usize, locale: LocalePtr) -> i32;
    _wcsnicmp_l => wcsnicmp_l_in(a: GuestPtr<u16>, b: GuestPtr<u16>, n: usize, locale: LocalePtr) -> i32;
    _wcsnicoll_l => wcsnicoll_l_in(a: GuestPtr<u16>, b: GuestPtr<u16>, n: usize, locale: LocalePtr) -> i32;
}

// The `_locale_t` is not read: the key is the "C" one in every locale.
text_l! {
    _strxfrm_l => strxfrm_in(dst: GuestPtr<u8>, src: GuestPtr<u8>, count: usize) -> usize;
}

/// `int _stricoll(const char *string1, const char *string2)`
#[unsafe(no_mangle)]
pub extern "C" fn _stricoll(a: GuestPtr<u8>, b: GuestPtr<u8>) -> i32 {
    stricoll_in(Vc, a, b)
}

/// `int _wcsicoll(const wchar_t *string1, const wchar_t *string2)`
#[unsafe(no_mangle)]
pub extern "C" fn _wcsicoll(a: GuestPtr<u16>, b: GuestPtr<u16>) -> i32 {
    wcsicoll_in(Vc, a, b)
}

// The `_s` copies and concatenations: one core over both units.
text! {
    strcpy_s => copy_s(dst: GuestPtr<u8>, size: usize, src: GuestPtr<u8>) -> i32;
    wcscpy_s => copy_s(dst: GuestPtr<u16>, size: usize, src: GuestPtr<u16>) -> i32;
    strncpy_s => ncopy_s(dst: GuestPtr<u8>, size: usize, src: GuestPtr<u8>, count: usize) -> i32;
    wcsncpy_s => ncopy_s(dst: GuestPtr<u16>, size: usize, src: GuestPtr<u16>, count: usize) -> i32;
    strcat_s => concat_s(dst: GuestPtr<u8>, size: usize, src: GuestPtr<u8>) -> i32;
    wcscat_s => concat_s(dst: GuestPtr<u16>, size: usize, src: GuestPtr<u16>) -> i32;
    strncat_s => nconcat_s(dst: GuestPtr<u8>, size: usize, src: GuestPtr<u8>, count: usize) -> i32;
    wcsncat_s => nconcat_s(dst: GuestPtr<u16>, size: usize, src: GuestPtr<u16>, count: usize) -> i32;
}

/// `wchar_t *wcstok(wchar_t *str, const wchar_t *delim)`: msvcrt's has no
/// context argument, which came with Visual Studio 2015 (Learn, "strtok,
/// _strtok_l, wcstok, ..."); the position is the thread's.
#[unsafe(no_mangle)]
pub extern "C" fn wcstok(s: GuestPtr<u16>, delim: GuestPtr<u16>) -> GuestPtr<u16> {
    wcstok_in(Vc, s, delim, GuestPtr::null())
}

/// Exports over the cores that have no state.
macro_rules! stateless {
    ($($name:ident => $core:path, ($($a:ident: $t:ty),*) -> $r:ty;)*) => {$(
        #[doc = concat!("`", stringify!($name), "`")]
        #[unsafe(no_mangle)]
        pub extern "C" fn $name($($a: $t),*) -> $r {
            $core($($a),*)
        }
    )*};
}

stateless! {
    strncat => crt_text::string::strncat, (dst: GuestPtr<u8>, src: GuestPtr<u8>, n: usize) -> GuestPtr<u8>;
    _strrev => strrev, (s: GuestPtr<u8>) -> GuestPtr<u8>;
    _wcsrev => wcsrev, (s: GuestPtr<u16>) -> GuestPtr<u16>;
    _memccpy => memccpy, (dst: GuestPtr<u8>, src: GuestPtr<u8>, c: i32, count: usize) -> GuestPtr<u8>;
    wcscat => crt_text::string::wcscat, (dst: GuestPtr<u16>, src: GuestPtr<u16>) -> GuestPtr<u16>;
    wcsncat => crt_text::string::wcsncat, (dst: GuestPtr<u16>, src: GuestPtr<u16>, count: usize) -> GuestPtr<u16>;
    wcsncpy => crt_text::string::wcsncpy, (dst: GuestPtr<u16>, src: GuestPtr<u16>, n: usize) -> GuestPtr<u16>;
    wcschr => crt_text::string::wcschr, (s: GuestPtr<u16>, c: u16) -> GuestPtr<u16>;
    wcsrchr => crt_text::string::wcsrchr, (s: GuestPtr<u16>, c: u16) -> GuestPtr<u16>;
    wcsspn => crt_text::string::wcsspn, (s: GuestPtr<u16>, set: GuestPtr<u16>) -> usize;
    wcscspn => crt_text::string::wcscspn, (s: GuestPtr<u16>, set: GuestPtr<u16>) -> usize;
    wcspbrk => crt_text::string::wcspbrk, (s: GuestPtr<u16>, set: GuestPtr<u16>) -> GuestPtr<u16>;
}

/// `char *_strset(char *str, int c)`
#[unsafe(no_mangle)]
pub extern "C" fn _strset(s: GuestPtr<u8>, c: i32) -> GuestPtr<u8> {
    strset(Vc, s, c, usize::MAX)
}

/// `char *_strnset(char *str, int c, size_t count)`
#[unsafe(no_mangle)]
pub extern "C" fn _strnset(s: GuestPtr<u8>, c: i32, count: usize) -> GuestPtr<u8> {
    strset(Vc, s, c, count)
}

/// `size_t strxfrm(char *strDest, const char *strSource, size_t count)`
#[unsafe(no_mangle)]
pub extern "C" fn strxfrm(dst: GuestPtr<u8>, src: GuestPtr<u8>, count: usize) -> usize {
    strxfrm_in(Vc, dst, src, count)
}

/// `size_t wcsxfrm(wchar_t *strDest, const wchar_t *strSource, size_t count)`
#[unsafe(no_mangle)]
pub extern "C" fn wcsxfrm(dst: GuestPtr<u16>, src: GuestPtr<u16>, count: usize) -> usize {
    wcsxfrm_l_in(Vc, dst, src, count, GuestPtr::null())
}
