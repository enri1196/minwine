//! ntdll's byte string functions (M11, D1271): `crt::cstring` over guest
//! memory. `strlen` is an alias (`exports.def`). See [`crate::crtmem`] for
//! what ntdll's C runtime lacks.

use crt::cstring::{self, ALL, ascii_lower, ascii_upper};
use nt_types::{Ptr, wide};

use crate::crtmem::{Guest, place};
use crate::ptr;

/// `char *strcat(char *dest, const char *src)`
#[unsafe(no_mangle)]
pub extern "C" fn strcat(dest: Ptr, src: Ptr) -> u64 {
    let dest = wide(dest);
    cstring::concat::<u8>(&mut Guest, dest, wide(src), ALL);
    dest
}

/// `errno_t strcat_s(char *dest, size_t size, const char *src)`
#[unsafe(no_mangle)]
pub extern "C" fn strcat_s(dest: Ptr, size: Ptr, src: Ptr) -> i32 {
    cstring::concat_s::<u8>(&mut Guest, wide(dest), wide(size), wide(src))
}

/// `char *strchr(const char *str, int c)`
#[unsafe(no_mangle)]
pub extern "C" fn strchr(s: Ptr, c: i32) -> u64 {
    let s = wide(s);
    place::<u8>(s, cstring::find(&Guest, s, c as u8))
}

/// `char *strrchr(const char *str, int c)`
#[unsafe(no_mangle)]
pub extern "C" fn strrchr(s: Ptr, c: i32) -> u64 {
    let s = wide(s);
    place::<u8>(s, cstring::rfind(&Guest, s, c as u8))
}

/// A comparison's sign alone.
fn sign(v: i32) -> i32 {
    v.signum()
}

/// `int strcmp(const char *string1, const char *string2)`: -1, 0 or 1.
#[unsafe(no_mangle)]
pub extern "C" fn strcmp(a: Ptr, b: Ptr) -> i32 {
    sign(cstring::compare::<u8>(&Guest, wide(a), wide(b), ALL, false))
}

/// `int strncmp(const char *string1, const char *string2, size_t count)`:
/// -1, 0 or 1 in the 64-bit ntdll, the difference of the bytes in the 32-bit
/// one (run r1, D1330).
#[unsafe(no_mangle)]
pub extern "C" fn strncmp(a: Ptr, b: Ptr, count: Ptr) -> i32 {
    let v = cstring::compare::<u8>(&Guest, wide(a), wide(b), wide(count), false);
    if cfg!(target_arch = "x86") { v } else { sign(v) }
}

/// `_stricmp`, `_strcmpi` and `_strnicmp`: A to Z as a to z. The 64-bit
/// ntdll returns the difference of the bytes, the 32-bit one its sign
/// (D1271).
fn compare_fold(a: Ptr, b: Ptr, count: u64) -> i32 {
    let v = cstring::compare::<u8>(&Guest, wide(a), wide(b), count, true);
    if cfg!(target_arch = "x86") { sign(v) } else { v }
}

/// `int _stricmp(const char *string1, const char *string2)`
#[unsafe(no_mangle)]
pub extern "C" fn _stricmp(a: Ptr, b: Ptr) -> i32 {
    compare_fold(a, b, ALL)
}

/// `int _strcmpi(const char *string1, const char *string2)`: `_stricmp`.
#[unsafe(no_mangle)]
pub extern "C" fn _strcmpi(a: Ptr, b: Ptr) -> i32 {
    compare_fold(a, b, ALL)
}

/// `int _strnicmp(const char *string1, const char *string2, size_t count)`
#[unsafe(no_mangle)]
pub extern "C" fn _strnicmp(a: Ptr, b: Ptr, count: Ptr) -> i32 {
    compare_fold(a, b, wide(count))
}

/// `char *strcpy(char *dest, const char *src)`
#[unsafe(no_mangle)]
pub extern "C" fn strcpy(dest: Ptr, src: Ptr) -> u64 {
    let dest = wide(dest);
    cstring::copy::<u8>(&mut Guest, dest, wide(src));
    dest
}

/// `errno_t strcpy_s(char *dest, size_t size, const char *src)`
#[unsafe(no_mangle)]
pub extern "C" fn strcpy_s(dest: Ptr, size: Ptr, src: Ptr) -> i32 {
    cstring::copy_s::<u8>(&mut Guest, wide(dest), wide(size), wide(src))
}

/// `size_t strcspn(const char *str, const char *set)`
#[unsafe(no_mangle)]
pub extern "C" fn strcspn(s: Ptr, set: Ptr) -> u64 {
    cstring::span::<u8>(&Guest, wide(s), wide(set), false) as u64
}

/// `size_t strspn(const char *str, const char *set)`
#[unsafe(no_mangle)]
pub extern "C" fn strspn(s: Ptr, set: Ptr) -> u64 {
    cstring::span::<u8>(&Guest, wide(s), wide(set), true) as u64
}

/// `char *strpbrk(const char *str, const char *set)`
#[unsafe(no_mangle)]
pub extern "C" fn strpbrk(s: Ptr, set: Ptr) -> u64 {
    let s = wide(s);
    place::<u8>(s, cstring::find_any::<u8>(&Guest, s, wide(set)))
}

/// `char *strstr(const char *str, const char *sub)`
#[unsafe(no_mangle)]
pub extern "C" fn strstr(s: Ptr, sub: Ptr) -> u64 {
    let s = wide(s);
    place::<u8>(s, cstring::find_str::<u8>(&Guest, s, wide(sub)))
}

/// `char *strncat(char *dest, const char *src, size_t count)`
#[unsafe(no_mangle)]
pub extern "C" fn strncat(dest: Ptr, src: Ptr, count: Ptr) -> u64 {
    let dest = wide(dest);
    cstring::concat::<u8>(&mut Guest, dest, wide(src), wide(count));
    dest
}

/// `errno_t strncat_s(char *dest, size_t size, const char *src, size_t
/// count)`
#[unsafe(no_mangle)]
pub extern "C" fn strncat_s(dest: Ptr, size: Ptr, src: Ptr, count: Ptr) -> i32 {
    cstring::nconcat_s::<u8>(&mut Guest, wide(dest), wide(size), wide(src), wide(count))
}

/// `char *strncpy(char *dest, const char *src, size_t count)`
#[unsafe(no_mangle)]
pub extern "C" fn strncpy(dest: Ptr, src: Ptr, count: Ptr) -> u64 {
    let dest = wide(dest);
    cstring::ncopy::<u8>(&mut Guest, dest, wide(src), wide(count));
    dest
}

/// `errno_t strncpy_s(char *dest, size_t size, const char *src, size_t
/// count)`
#[unsafe(no_mangle)]
pub extern "C" fn strncpy_s(dest: Ptr, size: Ptr, src: Ptr, count: Ptr) -> i32 {
    cstring::ncopy_s::<u8>(&mut Guest, wide(dest), wide(size), wide(src), wide(count))
}

/// `size_t strnlen(const char *str, size_t max)`
#[unsafe(no_mangle)]
pub extern "C" fn strnlen(s: Ptr, max: Ptr) -> u64 {
    cstring::nlen::<u8>(&Guest, wide(s), wide(max)) as u64
}

/// `char *strtok_s(char *str, const char *delimiters, char **context)`: a NULL
/// `delimiters` or `context`, or nothing to go on with, is NULL.
#[unsafe(no_mangle)]
pub extern "C" fn strtok_s(s: Ptr, delimiters: Ptr, context: Ptr) -> u64 {
    let (delimiters, context) = (wide(delimiters), wide(context));
    let Ok(from) = cstring::token_arguments(wide(s), delimiters, context, || ptr::read_ptr(context)) else {
        return 0;
    };
    let (start, next) = cstring::token::<u8>(&mut Guest, from, delimiters);
    ptr::write_ptr(context, place::<u8>(from, Some(next)));
    place::<u8>(from, start)
}

/// `char *_strlwr(char *str)`: A to Z only.
#[unsafe(no_mangle)]
pub extern "C" fn _strlwr(s: Ptr) -> u64 {
    let s = wide(s);
    cstring::map::<u8>(&mut Guest, s, ALL, ascii_lower);
    s
}

/// `errno_t _strlwr_s(char *str, size_t size)`: A to Z only.
#[unsafe(no_mangle)]
pub extern "C" fn _strlwr_s(s: Ptr, size: Ptr) -> i32 {
    cstring::map_s::<u8>(&mut Guest, wide(s), wide(size), ALL, ascii_lower)
}

/// `char *_strupr(char *str)`: a to z only.
#[unsafe(no_mangle)]
pub extern "C" fn _strupr(s: Ptr) -> u64 {
    let s = wide(s);
    cstring::map::<u8>(&mut Guest, s, ALL, ascii_upper);
    s
}

/// `errno_t _strupr_s(char *str, size_t size)`: a to z only.
#[unsafe(no_mangle)]
pub extern "C" fn _strupr_s(s: Ptr, size: Ptr) -> i32 {
    cstring::map_s::<u8>(&mut Guest, wide(s), wide(size), ALL, ascii_upper)
}

/// `errno_t _strset_s(char *str, size_t size, int c)`
#[unsafe(no_mangle)]
pub extern "C" fn _strset_s(s: Ptr, size: Ptr, c: i32) -> i32 {
    cstring::map_s::<u8>(&mut Guest, wide(s), wide(size), ALL, |_| c as u8)
}

/// `errno_t _strnset_s(char *str, size_t size, int c, size_t count)`
#[unsafe(no_mangle)]
pub extern "C" fn _strnset_s(s: Ptr, size: Ptr, c: i32, count: Ptr) -> i32 {
    cstring::map_s::<u8>(&mut Guest, wide(s), wide(size), wide(count), |_| c as u8)
}
