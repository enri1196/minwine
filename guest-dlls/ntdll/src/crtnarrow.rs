//! ntdll's byte string functions (M11, D1271) over [`crate::crtmem`], which
//! also says what ntdll's C runtime lacks. `strlen` is an alias
//! (`exports.def`).

use crt::cstring::{ascii_lower, ascii_upper};

use crate::crtmem::{self, ALL};
use crate::ptr::{GuestPtr, seek_last};

/// `char *strcat(char *dest, const char *src)`
#[unsafe(no_mangle)]
pub extern "C" fn strcat(dest: GuestPtr<u8>, src: GuestPtr<u8>) -> GuestPtr<u8> {
    crtmem::concat(dest, src, ALL)
}

/// `errno_t strcat_s(char *dest, size_t size, const char *src)`
#[unsafe(no_mangle)]
pub extern "C" fn strcat_s(dest: GuestPtr<u8>, size: usize, src: GuestPtr<u8>) -> i32 {
    crtmem::concat_s(dest, size, src)
}

/// `char *strchr(const char *str, int c)`
#[unsafe(no_mangle)]
pub extern "C" fn strchr(s: GuestPtr<u8>, c: i32) -> GuestPtr<u8> {
    crtmem::find(s, c as u8)
}

/// `char *strrchr(const char *str, int c)`
#[unsafe(no_mangle)]
pub extern "C" fn strrchr(s: GuestPtr<u8>, c: i32) -> GuestPtr<u8> {
    seek_last(s, c as u8).map_or(GuestPtr::null(), |i| s.add(i))
}

/// `int strcmp(const char *string1, const char *string2)`: -1, 0 or 1.
#[unsafe(no_mangle)]
pub extern "C" fn strcmp(a: GuestPtr<u8>, b: GuestPtr<u8>) -> i32 {
    crtmem::compare::<u8, false>(a, b, ALL).signum()
}

/// `int strncmp(const char *string1, const char *string2, size_t count)`:
/// -1, 0 or 1 in the 64-bit ntdll, the difference of the bytes in the 32-bit
/// one (run r1, D1400).
#[unsafe(no_mangle)]
pub extern "C" fn strncmp(a: GuestPtr<u8>, b: GuestPtr<u8>, count: usize) -> i32 {
    let v = crtmem::compare::<u8, false>(a, b, count);
    if cfg!(target_arch = "x86") { v } else { v.signum() }
}

/// `_stricmp`, `_strcmpi` and `_strnicmp`: A to Z as a to z. The 64-bit
/// ntdll returns the difference of the bytes, the 32-bit one its sign
/// (D1271).
fn compare_fold(a: GuestPtr<u8>, b: GuestPtr<u8>, count: usize) -> i32 {
    let v = crtmem::compare::<u8, true>(a, b, count);
    if cfg!(target_arch = "x86") { v.signum() } else { v }
}

/// `int _stricmp(const char *string1, const char *string2)`
#[unsafe(no_mangle)]
pub extern "C" fn _stricmp(a: GuestPtr<u8>, b: GuestPtr<u8>) -> i32 {
    compare_fold(a, b, ALL)
}

/// `int _strcmpi(const char *string1, const char *string2)`: `_stricmp`.
#[unsafe(no_mangle)]
pub extern "C" fn _strcmpi(a: GuestPtr<u8>, b: GuestPtr<u8>) -> i32 {
    compare_fold(a, b, ALL)
}

/// `int _strnicmp(const char *string1, const char *string2, size_t count)`
#[unsafe(no_mangle)]
pub extern "C" fn _strnicmp(a: GuestPtr<u8>, b: GuestPtr<u8>, count: usize) -> i32 {
    compare_fold(a, b, count)
}

/// `char *strcpy(char *dest, const char *src)`
#[unsafe(no_mangle)]
pub extern "C" fn strcpy(dest: GuestPtr<u8>, src: GuestPtr<u8>) -> GuestPtr<u8> {
    crtmem::copy(dest, src)
}

/// `errno_t strcpy_s(char *dest, size_t size, const char *src)`
#[unsafe(no_mangle)]
pub extern "C" fn strcpy_s(dest: GuestPtr<u8>, size: usize, src: GuestPtr<u8>) -> i32 {
    crtmem::copy_s(dest, size, src)
}

/// `size_t strcspn(const char *str, const char *set)`
#[unsafe(no_mangle)]
pub extern "C" fn strcspn(s: GuestPtr<u8>, set: GuestPtr<u8>) -> usize {
    crtmem::span(s, set, false)
}

/// `size_t strspn(const char *str, const char *set)`
#[unsafe(no_mangle)]
pub extern "C" fn strspn(s: GuestPtr<u8>, set: GuestPtr<u8>) -> usize {
    crtmem::span(s, set, true)
}

/// `char *strpbrk(const char *str, const char *set)`
#[unsafe(no_mangle)]
pub extern "C" fn strpbrk(s: GuestPtr<u8>, set: GuestPtr<u8>) -> GuestPtr<u8> {
    crtmem::find_any(s, set)
}

/// `char *strstr(const char *str, const char *sub)`
#[unsafe(no_mangle)]
pub extern "C" fn strstr(s: GuestPtr<u8>, sub: GuestPtr<u8>) -> GuestPtr<u8> {
    crtmem::find_text(s, sub)
}

/// `char *strncat(char *dest, const char *src, size_t count)`
#[unsafe(no_mangle)]
pub extern "C" fn strncat(dest: GuestPtr<u8>, src: GuestPtr<u8>, count: usize) -> GuestPtr<u8> {
    crtmem::concat(dest, src, count)
}

/// `errno_t strncat_s(char *dest, size_t size, const char *src, size_t
/// count)`
#[unsafe(no_mangle)]
pub extern "C" fn strncat_s(dest: GuestPtr<u8>, size: usize, src: GuestPtr<u8>, count: usize) -> i32 {
    crtmem::concat_n_s(dest, size, src, count)
}

/// `char *strncpy(char *dest, const char *src, size_t count)`
#[unsafe(no_mangle)]
pub extern "C" fn strncpy(dest: GuestPtr<u8>, src: GuestPtr<u8>, count: usize) -> GuestPtr<u8> {
    crtmem::copy_n(dest, src, count)
}

/// `errno_t strncpy_s(char *dest, size_t size, const char *src, size_t
/// count)`
#[unsafe(no_mangle)]
pub extern "C" fn strncpy_s(dest: GuestPtr<u8>, size: usize, src: GuestPtr<u8>, count: usize) -> i32 {
    crtmem::copy_n_s(dest, size, src, count)
}

/// `size_t strnlen(const char *str, size_t max)`
#[unsafe(no_mangle)]
pub extern "C" fn strnlen(s: GuestPtr<u8>, max: usize) -> usize {
    crtmem::length(s, max)
}

/// `char *strtok_s(char *str, const char *delimiters, char **context)`: a NULL
/// `delimiters` or `context`, or nothing to go on with, is NULL.
#[unsafe(no_mangle)]
pub extern "C" fn strtok_s(s: GuestPtr<u8>, delimiters: GuestPtr<u8>, context: GuestPtr<GuestPtr<u8>>) -> GuestPtr<u8> {
    crtmem::token(s, delimiters, context)
}

/// `char *_strlwr(char *str)`: A to Z only.
#[unsafe(no_mangle)]
pub extern "C" fn _strlwr(s: GuestPtr<u8>) -> GuestPtr<u8> {
    crtmem::map(s, ascii_lower)
}

/// `errno_t _strlwr_s(char *str, size_t size)`: A to Z only.
#[unsafe(no_mangle)]
pub extern "C" fn _strlwr_s(s: GuestPtr<u8>, size: usize) -> i32 {
    crtmem::map_s(s, size, ascii_lower)
}

/// `char *_strupr(char *str)`: a to z only.
#[unsafe(no_mangle)]
pub extern "C" fn _strupr(s: GuestPtr<u8>) -> GuestPtr<u8> {
    crtmem::map(s, ascii_upper)
}

/// `errno_t _strupr_s(char *str, size_t size)`: a to z only.
#[unsafe(no_mangle)]
pub extern "C" fn _strupr_s(s: GuestPtr<u8>, size: usize) -> i32 {
    crtmem::map_s(s, size, ascii_upper)
}

/// `errno_t _strset_s(char *str, size_t size, int c)`
#[unsafe(no_mangle)]
pub extern "C" fn _strset_s(s: GuestPtr<u8>, size: usize, c: i32) -> i32 {
    crtmem::set_s(s, size, c as u8, ALL)
}

/// `errno_t _strnset_s(char *str, size_t size, int c, size_t count)`
#[unsafe(no_mangle)]
pub extern "C" fn _strnset_s(s: GuestPtr<u8>, size: usize, c: i32, count: usize) -> i32 {
    crtmem::set_s(s, size, c as u8, count)
}
