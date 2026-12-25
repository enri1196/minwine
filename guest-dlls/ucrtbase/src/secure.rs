//! The bounded `_s` string copies and `wcstok_s` (D182), `strncat_s`,
//! `wcsncat_s` and `wcstok` (D796). `crt::secure`
//! decides; this module measures and copies guest units. Strings are read
//! unit by unit and never past the destination size, because a too-small
//! destination is an error, not an overrun. Each `_o_` twin runs the same
//! core on the OS CRT state (D154, D887).

// The cores this DLL shares with msvcrt.dll (D1191).
pub(crate) use crt_text::secure::*;
use nt_types::Ptr;

use crate::errno::State;

/// The `_s` copies and concatenations: each export (and its twin, D887)
/// is one core over one unit size.
macro_rules! bounded_s {
    ($($name:ident, $o_name:ident => $core:ident($($a:ident),*), $unit:expr;)*) => {$(
        #[doc = concat!("`errno_t ", stringify!($name), "`")]
        #[unsafe(no_mangle)]
        pub extern "C" fn $name($($a: nt_types::Ptr),*) -> i32 {
            $core(State::App, $(nt_types::wide($a),)* $unit)
        }

        #[doc = concat!("`", stringify!($name), "`'s OS-mode twin (D154, D887).")]
        #[unsafe(no_mangle)]
        pub extern "C" fn $o_name($($a: nt_types::Ptr),*) -> i32 {
            $core(State::Os, $(nt_types::wide($a),)* $unit)
        }
    )*};
}

bounded_s! {
    // `errno_t strcpy_s(char *dest, rsize_t dest_size, const char *src)`
    strcpy_s, _o_strcpy_s => copy_s(dst, size, src), 1;
    // `errno_t wcscpy_s(wchar_t *dest, rsize_t dest_size, const wchar_t *src)`
    wcscpy_s, _o_wcscpy_s => copy_s(dst, size, src), 2;
    // `errno_t strncpy_s(char *dest, size_t size, const char *src, size_t count)`
    strncpy_s, _o_strncpy_s => ncopy_s(dst, size, src, count), 1;
    // `errno_t wcsncpy_s(wchar_t *dest, size_t size, const wchar_t *src, size_t count)`
    wcsncpy_s, _o_wcsncpy_s => ncopy_s(dst, size, src, count), 2;
    // `errno_t strcat_s(char *dest, size_t size, const char *src)`
    strcat_s, _o_strcat_s => concat_s(dst, size, src), 1;
    // `errno_t wcscat_s(wchar_t *dest, size_t size, const wchar_t *src)`
    wcscat_s, _o_wcscat_s => concat_s(dst, size, src), 2;
    // `errno_t strncat_s(char *dest, size_t size, const char *src, size_t
    // count)` (D796): `crt::secure::nconcat`'s reading of Learn.
    strncat_s, _o_strncat_s => nconcat_s(dst, size, src, count), 1;
    // `errno_t wcsncat_s(wchar_t *dest, size_t size, const wchar_t *src,
    // size_t count)` (D796): as `strncat_s`, in UTF-16 units.
    wcsncat_s, _o_wcsncat_s => nconcat_s(dst, size, src, count), 2;
}

// The twins map in the OS state's locale and report through it (D889).
twin! {
    /// `errno_t _wcslwr_s(wchar_t *str, size_t numberOfElements)` (D865)
    _wcslwr_s, _o__wcslwr_s => wcslwr_s_in(s: Ptr, size: Ptr) -> i32
}

twin! {
    /// `errno_t _wcslwr_s_l(wchar_t *str, size_t numberOfElements, _locale_t
    /// locale)` (D895)
    _wcslwr_s_l, _o__wcslwr_s_l => wcslwr_s_l_in(s: Ptr, size: Ptr, locale: Ptr) -> i32
}

twin! {
    /// `errno_t _wcsupr_s(wchar_t *str, size_t numberOfElements)` (D865)
    _wcsupr_s, _o__wcsupr_s => wcsupr_s_in(s: Ptr, size: Ptr) -> i32
}

twin! {
    /// `errno_t _wcsupr_s_l(wchar_t *str, size_t numberOfElements, _locale_t
    /// locale)` (D895)
    _wcsupr_s_l, _o__wcsupr_s_l => wcsupr_s_l_in(s: Ptr, size: Ptr, locale: Ptr) -> i32
}

twin! {
    /// `errno_t wmemcpy_s(wchar_t *dest, size_t destSize, const wchar_t *src,
    /// size_t count)` (D865): `crt::secure::mem_copy`'s reading of Learn's
    /// table, in `wchar_t` units; a rejected destination is zeroed over its
    /// `destSize` units when Learn says so.
    wmemcpy_s, _o_wmemcpy_s => wmemcpy_s_in(dst: Ptr, size: Ptr, src: Ptr, count: Ptr) -> i32
}

twin! {
    /// `errno_t memcpy_s(void *dest, size_t destSize, const void *src, size_t
    /// count)` (D894): `wmemcpy_s`'s rules in bytes (Learn "memcpy_s,
    /// wmemcpy_s": a NULL source or a destination too small zeroes the
    /// destination's `destSize` bytes).
    memcpy_s, _o_memcpy_s => memcpy_s_in(dst: Ptr, size: Ptr, src: Ptr, count: Ptr) -> i32
}

/// `errno_t memmove_s(void *dest, size_t numberOfElements, const void *src,
/// size_t count)` (D1161): `wmemmove_s`'s rules in bytes.
#[unsafe(no_mangle)]
pub extern "C" fn memmove_s(dst: Ptr, size: Ptr, src: Ptr, count: Ptr) -> i32 {
    let [dst, size, src, count] = [dst, size, src, count].map(nt_types::wide);
    move_s(State::App, dst, size, src, count, 1)
}

twin! {
    /// `errno_t wmemmove_s(wchar_t *dest, size_t numberOfElements, const
    /// wchar_t *src, size_t count)` (D894, Learn "memmove_s, wmemmove_s"):
    /// the ranges may overlap; a NULL buffer is `EINVAL`, a count above the
    /// size `ERANGE`, each with the handler and the destination left alone.
    /// A count of 0 does nothing (inferred, as `wmemcpy_s`).
    wmemmove_s, _o_wmemmove_s => wmemmove_s_in(dst: Ptr, size: Ptr, src: Ptr, count: Ptr) -> i32
}

twin! {
    /// `wchar_t *wcstok_s(wchar_t *str, const wchar_t *delimiters, wchar_t **context)`:
    /// `strtok_s`'s error table, over UTF-16 units.
    wcstok_s, _o_wcstok_s => wcstok_s_in(s: Ptr, delim: Ptr, context: Ptr) -> u64
}

twin! {
    /// `wchar_t *wcstok(wchar_t *str, const wchar_t *delimiters, wchar_t
    /// **context)`: see [`wcstok_in`].
    wcstok, _o_wcstok => wcstok_in(s: Ptr, delim: Ptr, context: Ptr) -> u64
}
