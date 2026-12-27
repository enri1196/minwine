//! The bounded `_s` string copies and `wcstok_s` (D182), `strncat_s`,
//! `wcsncat_s` and `wcstok` (D796). `crt::secure`
//! decides; this module measures and copies guest units. Strings are read
//! unit by unit and never past the destination size, because a too-small
//! destination is an error, not an overrun. Each `_o_` twin runs the same
//! core on the OS CRT state (D154, D887).

// The cores this DLL shares with msvcrt.dll (D1322).
use crt_text::locale::LocalePtr;
pub(crate) use crt_text::secure::*;
use guest_common::ptr::GuestPtr;

use crate::errno::State;

// The `_s` copies and concatenations: one core for both widths.

twin! {
    /// `errno_t strcpy_s(char *dest, rsize_t dest_size, const char *src)`
    strcpy_s, _o_strcpy_s => copy_s(dst: GuestPtr<u8>, size: usize, src: GuestPtr<u8>) -> i32
}

twin! {
    /// `errno_t wcscpy_s(wchar_t *dest, rsize_t dest_size, const wchar_t *src)`
    wcscpy_s, _o_wcscpy_s => copy_s(dst: GuestPtr<u16>, size: usize, src: GuestPtr<u16>) -> i32
}

twin! {
    /// `errno_t strncpy_s(char *dest, size_t size, const char *src, size_t count)`
    strncpy_s, _o_strncpy_s => ncopy_s(dst: GuestPtr<u8>, size: usize, src: GuestPtr<u8>, count: usize) -> i32
}

twin! {
    /// `errno_t wcsncpy_s(wchar_t *dest, size_t size, const wchar_t *src,
    /// size_t count)`
    wcsncpy_s, _o_wcsncpy_s => ncopy_s(dst: GuestPtr<u16>, size: usize, src: GuestPtr<u16>, count: usize) -> i32
}

twin! {
    /// `errno_t strcat_s(char *dest, size_t size, const char *src)`
    strcat_s, _o_strcat_s => concat_s(dst: GuestPtr<u8>, size: usize, src: GuestPtr<u8>) -> i32
}

twin! {
    /// `errno_t wcscat_s(wchar_t *dest, size_t size, const wchar_t *src)`
    wcscat_s, _o_wcscat_s => concat_s(dst: GuestPtr<u16>, size: usize, src: GuestPtr<u16>) -> i32
}

twin! {
    /// `errno_t strncat_s(char *dest, size_t size, const char *src, size_t
    /// count)` (D796): `crt::secure::nconcat`'s reading of Learn.
    strncat_s, _o_strncat_s => nconcat_s(dst: GuestPtr<u8>, size: usize, src: GuestPtr<u8>, count: usize) -> i32
}

twin! {
    /// `errno_t wcsncat_s(wchar_t *dest, size_t size, const wchar_t *src,
    /// size_t count)` (D796): as `strncat_s`, in UTF-16 units.
    wcsncat_s, _o_wcsncat_s => nconcat_s(dst: GuestPtr<u16>, size: usize, src: GuestPtr<u16>, count: usize) -> i32
}

// The twins map in the OS state's locale and report through it (D889).
twin! {
    /// `errno_t _wcslwr_s(wchar_t *str, size_t numberOfElements)` (D865)
    _wcslwr_s, _o__wcslwr_s => wcslwr_s_in(s: GuestPtr<u16>, size: usize) -> i32
}

twin! {
    /// `errno_t _wcslwr_s_l(wchar_t *str, size_t numberOfElements, _locale_t
    /// locale)` (D895)
    _wcslwr_s_l, _o__wcslwr_s_l => wcslwr_s_l_in(s: GuestPtr<u16>, size: usize, locale: LocalePtr) -> i32
}

twin! {
    /// `errno_t _wcsupr_s(wchar_t *str, size_t numberOfElements)` (D865)
    _wcsupr_s, _o__wcsupr_s => wcsupr_s_in(s: GuestPtr<u16>, size: usize) -> i32
}

twin! {
    /// `errno_t _wcsupr_s_l(wchar_t *str, size_t numberOfElements, _locale_t
    /// locale)` (D895)
    _wcsupr_s_l, _o__wcsupr_s_l => wcsupr_s_l_in(s: GuestPtr<u16>, size: usize, locale: LocalePtr) -> i32
}

twin! {
    /// `errno_t wmemcpy_s(wchar_t *dest, size_t destSize, const wchar_t *src,
    /// size_t count)` (D865): `crt::secure::mem_copy`'s reading of Learn's
    /// table, in `wchar_t` units; a rejected destination is zeroed over its
    /// `destSize` units when Learn says so.
    wmemcpy_s, _o_wmemcpy_s => wmemcpy_s_in(dst: GuestPtr<u16>, size: usize, src: GuestPtr<u16>, count: usize) -> i32
}

twin! {
    /// `errno_t memcpy_s(void *dest, size_t destSize, const void *src, size_t
    /// count)` (D894): `wmemcpy_s`'s rules in bytes (Learn "memcpy_s,
    /// wmemcpy_s": a NULL source or a destination too small zeroes the
    /// destination's `destSize` bytes).
    memcpy_s, _o_memcpy_s => memcpy_s_in(dst: GuestPtr<u8>, size: usize, src: GuestPtr<u8>, count: usize) -> i32
}

/// `errno_t memmove_s(void *dest, size_t numberOfElements, const void *src,
/// size_t count)` (D1271): `wmemmove_s`'s rules in bytes.
#[unsafe(no_mangle)]
pub extern "C" fn memmove_s(dst: GuestPtr<u8>, size: usize, src: GuestPtr<u8>, count: usize) -> i32 {
    move_s(State::App, dst, size, src, count)
}

twin! {
    /// `errno_t wmemmove_s(wchar_t *dest, size_t numberOfElements, const
    /// wchar_t *src, size_t count)` (D894, Learn "memmove_s, wmemmove_s"):
    /// the ranges may overlap; a NULL buffer is `EINVAL`, a count above the
    /// size `ERANGE`, each with the handler and the destination left alone.
    /// A count of 0 does nothing (inferred, as `wmemcpy_s`).
    wmemmove_s, _o_wmemmove_s => move_s(dst: GuestPtr<u16>, size: usize, src: GuestPtr<u16>, count: usize) -> i32
}

twin! {
    /// `wchar_t *wcstok_s(wchar_t *str, const wchar_t *delimiters, wchar_t **context)`:
    /// `strtok_s`'s error table, over UTF-16 units.
    wcstok_s, _o_wcstok_s => wcstok_s_in(s: GuestPtr<u16>, delim: GuestPtr<u16>, context: GuestPtr<GuestPtr<u16>>) -> GuestPtr<u16>
}

twin! {
    /// `wchar_t *wcstok(wchar_t *str, const wchar_t *delimiters, wchar_t
    /// **context)`: see [`wcstok_in`].
    wcstok, _o_wcstok => wcstok_in(s: GuestPtr<u16>, delim: GuestPtr<u16>, context: GuestPtr<GuestPtr<u16>>) -> GuestPtr<u16>
}
