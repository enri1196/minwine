//! ntdll's UTF-16 string functions (M11, D1271) over [`crate::crtmem`], which
//! also says what ntdll's C runtime lacks. `wcsncat` is in [`crate::crtstr`]
//! (D987).

use crt::cstring::{ascii_lower, ascii_upper};

use crate::crtmem::{self, ALL};
use crate::ptr::{GuestPtr, seek_last};

/// `wchar_t *wcscat(wchar_t *dest, const wchar_t *src)`
#[unsafe(no_mangle)]
pub extern "C" fn wcscat(dest: GuestPtr<u16>, src: GuestPtr<u16>) -> GuestPtr<u16> {
    crtmem::concat(dest, src, ALL)
}

/// `errno_t wcscat_s(wchar_t *dest, size_t size, const wchar_t *src)`
#[unsafe(no_mangle)]
pub extern "C" fn wcscat_s(dest: GuestPtr<u16>, size: usize, src: GuestPtr<u16>) -> i32 {
    crtmem::concat_s(dest, size, src)
}

/// `wchar_t *wcschr(const wchar_t *str, wchar_t c)`
#[unsafe(no_mangle)]
pub extern "C" fn wcschr(s: GuestPtr<u16>, c: u16) -> GuestPtr<u16> {
    crtmem::find(s, c)
}

/// `wchar_t *wcsrchr(const wchar_t *str, wchar_t c)`
#[unsafe(no_mangle)]
pub extern "C" fn wcsrchr(s: GuestPtr<u16>, c: u16) -> GuestPtr<u16> {
    seek_last(s, c).map_or(GuestPtr::null(), |i| s.add(i))
}

/// `int wcscmp(const wchar_t *string1, const wchar_t *string2)`: -1, 0 or 1
/// (run r1, D1400).
#[unsafe(no_mangle)]
pub extern "C" fn wcscmp(a: GuestPtr<u16>, b: GuestPtr<u16>) -> i32 {
    crtmem::compare::<u16, false>(a, b, ALL).signum()
}

/// `int wcsncmp(const wchar_t *string1, const wchar_t *string2, size_t
/// count)`
#[unsafe(no_mangle)]
pub extern "C" fn wcsncmp(a: GuestPtr<u16>, b: GuestPtr<u16>, count: usize) -> i32 {
    crtmem::compare::<u16, false>(a, b, count)
}

/// `int _wcsicmp(const wchar_t *string1, const wchar_t *string2)`: A to Z
/// as a to z, nothing else folded; the difference of the units.
#[unsafe(no_mangle)]
pub extern "C" fn _wcsicmp(a: GuestPtr<u16>, b: GuestPtr<u16>) -> i32 {
    crtmem::compare::<u16, true>(a, b, ALL)
}

/// `int _wcsnicmp(const wchar_t *string1, const wchar_t *string2, size_t
/// count)`: see [`_wcsicmp`].
#[unsafe(no_mangle)]
pub extern "C" fn _wcsnicmp(a: GuestPtr<u16>, b: GuestPtr<u16>, count: usize) -> i32 {
    crtmem::compare::<u16, true>(a, b, count)
}

/// `size_t wcslen(const wchar_t *str)`
#[unsafe(no_mangle)]
pub extern "C" fn wcslen(s: GuestPtr<u16>) -> usize {
    crtmem::length(s, ALL)
}

/// `wchar_t *wcscpy(wchar_t *dest, const wchar_t *src)`
#[unsafe(no_mangle)]
pub extern "C" fn wcscpy(dest: GuestPtr<u16>, src: GuestPtr<u16>) -> GuestPtr<u16> {
    crtmem::copy(dest, src)
}

/// `errno_t wcscpy_s(wchar_t *dest, size_t size, const wchar_t *src)`
#[unsafe(no_mangle)]
pub extern "C" fn wcscpy_s(dest: GuestPtr<u16>, size: usize, src: GuestPtr<u16>) -> i32 {
    crtmem::copy_s(dest, size, src)
}

/// `size_t wcscspn(const wchar_t *str, const wchar_t *set)`
#[unsafe(no_mangle)]
pub extern "C" fn wcscspn(s: GuestPtr<u16>, set: GuestPtr<u16>) -> usize {
    crtmem::span(s, set, false)
}

/// `size_t wcsspn(const wchar_t *str, const wchar_t *set)`
#[unsafe(no_mangle)]
pub extern "C" fn wcsspn(s: GuestPtr<u16>, set: GuestPtr<u16>) -> usize {
    crtmem::span(s, set, true)
}

/// `wchar_t *wcspbrk(const wchar_t *str, const wchar_t *set)`
#[unsafe(no_mangle)]
pub extern "C" fn wcspbrk(s: GuestPtr<u16>, set: GuestPtr<u16>) -> GuestPtr<u16> {
    crtmem::find_any(s, set)
}

/// `wchar_t *wcsstr(const wchar_t *str, const wchar_t *sub)`
#[unsafe(no_mangle)]
pub extern "C" fn wcsstr(s: GuestPtr<u16>, sub: GuestPtr<u16>) -> GuestPtr<u16> {
    crtmem::find_text(s, sub)
}

/// `errno_t wcsncat_s(wchar_t *dest, size_t size, const wchar_t *src, size_t
/// count)`
#[unsafe(no_mangle)]
pub extern "C" fn wcsncat_s(dest: GuestPtr<u16>, size: usize, src: GuestPtr<u16>, count: usize) -> i32 {
    crtmem::concat_n_s(dest, size, src, count)
}

/// `wchar_t *wcsncpy(wchar_t *dest, const wchar_t *src, size_t count)`
#[unsafe(no_mangle)]
pub extern "C" fn wcsncpy(dest: GuestPtr<u16>, src: GuestPtr<u16>, count: usize) -> GuestPtr<u16> {
    crtmem::copy_n(dest, src, count)
}

/// `errno_t wcsncpy_s(wchar_t *dest, size_t size, const wchar_t *src, size_t
/// count)`
#[unsafe(no_mangle)]
pub extern "C" fn wcsncpy_s(dest: GuestPtr<u16>, size: usize, src: GuestPtr<u16>, count: usize) -> i32 {
    crtmem::copy_n_s(dest, size, src, count)
}

/// `size_t wcsnlen(const wchar_t *str, size_t max)`
#[unsafe(no_mangle)]
pub extern "C" fn wcsnlen(s: GuestPtr<u16>, max: usize) -> usize {
    crtmem::length(s, max)
}

/// `wchar_t *wcstok_s(wchar_t *str, const wchar_t *delimiters, wchar_t **context)`: a NULL
/// `delimiters` or `context`, or nothing to go on with, is NULL.
#[unsafe(no_mangle)]
pub extern "C" fn wcstok_s(
    s: GuestPtr<u16>,
    delimiters: GuestPtr<u16>,
    context: GuestPtr<GuestPtr<u16>>,
) -> GuestPtr<u16> {
    crtmem::token(s, delimiters, context)
}

/// `wchar_t *_wcslwr(wchar_t *str)`: A to Z only.
#[unsafe(no_mangle)]
pub extern "C" fn _wcslwr(s: GuestPtr<u16>) -> GuestPtr<u16> {
    crtmem::map(s, ascii_lower)
}

/// `errno_t _wcslwr_s(wchar_t *str, size_t size)`: A to Z only.
#[unsafe(no_mangle)]
pub extern "C" fn _wcslwr_s(s: GuestPtr<u16>, size: usize) -> i32 {
    crtmem::map_s(s, size, ascii_lower)
}

/// `wchar_t *_wcsupr(wchar_t *str)`: a to z only.
#[unsafe(no_mangle)]
pub extern "C" fn _wcsupr(s: GuestPtr<u16>) -> GuestPtr<u16> {
    crtmem::map(s, ascii_upper)
}

/// `errno_t _wcsupr_s(wchar_t *str, size_t size)`: a to z only.
#[unsafe(no_mangle)]
pub extern "C" fn _wcsupr_s(s: GuestPtr<u16>, size: usize) -> i32 {
    crtmem::map_s(s, size, ascii_upper)
}

/// `errno_t _wcsset_s(wchar_t *str, size_t size, wchar_t c)`
#[unsafe(no_mangle)]
pub extern "C" fn _wcsset_s(s: GuestPtr<u16>, size: usize, c: u16) -> i32 {
    crtmem::set_s(s, size, c, ALL)
}

/// `errno_t _wcsnset_s(wchar_t *str, size_t size, wchar_t c, size_t count)`
#[unsafe(no_mangle)]
pub extern "C" fn _wcsnset_s(s: GuestPtr<u16>, size: usize, c: u16, count: usize) -> i32 {
    crtmem::set_s(s, size, c, count)
}
