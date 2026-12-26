//! ntdll's UTF-16 string functions (M11, D1271): `crt::cstring` over guest
//! memory. `wcsncat` is in [`crate::crtstr`]
//! (D987). See [`crate::crtmem`] for
//! what ntdll's C runtime lacks.

use crt::cstring::{self, ALL, ascii_lower, ascii_upper};
use nt_types::{Ptr, wide};

use crate::crtmem::{Guest, place};
use crate::ptr;

/// `wchar_t *wcscat(wchar_t *dest, const wchar_t *src)`
#[unsafe(no_mangle)]
pub extern "C" fn wcscat(dest: Ptr, src: Ptr) -> u64 {
    let dest = wide(dest);
    cstring::concat::<u16>(&mut Guest, dest, wide(src), ALL);
    dest
}

/// `errno_t wcscat_s(wchar_t *dest, size_t size, const wchar_t *src)`
#[unsafe(no_mangle)]
pub extern "C" fn wcscat_s(dest: Ptr, size: Ptr, src: Ptr) -> i32 {
    cstring::concat_s::<u16>(&mut Guest, wide(dest), wide(size), wide(src))
}

/// `wchar_t *wcschr(const wchar_t *str, wchar_t c)`
#[unsafe(no_mangle)]
pub extern "C" fn wcschr(s: Ptr, c: u16) -> u64 {
    let s = wide(s);
    place::<u16>(s, cstring::find(&Guest, s, c))
}

/// `wchar_t *wcsrchr(const wchar_t *str, wchar_t c)`
#[unsafe(no_mangle)]
pub extern "C" fn wcsrchr(s: Ptr, c: u16) -> u64 {
    let s = wide(s);
    place::<u16>(s, cstring::rfind(&Guest, s, c))
}

/// `int wcscmp(const wchar_t *string1, const wchar_t *string2)`: -1, 0 or 1
/// (run r1, D1330).
#[unsafe(no_mangle)]
pub extern "C" fn wcscmp(a: Ptr, b: Ptr) -> i32 {
    cstring::compare::<u16>(&Guest, wide(a), wide(b), ALL, false).signum()
}

/// `int wcsncmp(const wchar_t *string1, const wchar_t *string2, size_t
/// count)`
#[unsafe(no_mangle)]
pub extern "C" fn wcsncmp(a: Ptr, b: Ptr, count: Ptr) -> i32 {
    cstring::compare::<u16>(&Guest, wide(a), wide(b), wide(count), false)
}

/// `int _wcsicmp(const wchar_t *string1, const wchar_t *string2)`: A to Z
/// as a to z, nothing else folded; the difference of the units.
#[unsafe(no_mangle)]
pub extern "C" fn _wcsicmp(a: Ptr, b: Ptr) -> i32 {
    cstring::compare::<u16>(&Guest, wide(a), wide(b), ALL, true)
}

/// `int _wcsnicmp(const wchar_t *string1, const wchar_t *string2, size_t
/// count)`: see [`_wcsicmp`].
#[unsafe(no_mangle)]
pub extern "C" fn _wcsnicmp(a: Ptr, b: Ptr, count: Ptr) -> i32 {
    cstring::compare::<u16>(&Guest, wide(a), wide(b), wide(count), true)
}

/// `size_t wcslen(const wchar_t *str)`
#[unsafe(no_mangle)]
pub extern "C" fn wcslen(s: Ptr) -> u64 {
    ptr::wcslen(wide(s)) as u64
}

/// `wchar_t *wcscpy(wchar_t *dest, const wchar_t *src)`
#[unsafe(no_mangle)]
pub extern "C" fn wcscpy(dest: Ptr, src: Ptr) -> u64 {
    let dest = wide(dest);
    cstring::copy::<u16>(&mut Guest, dest, wide(src));
    dest
}

/// `errno_t wcscpy_s(wchar_t *dest, size_t size, const wchar_t *src)`
#[unsafe(no_mangle)]
pub extern "C" fn wcscpy_s(dest: Ptr, size: Ptr, src: Ptr) -> i32 {
    cstring::copy_s::<u16>(&mut Guest, wide(dest), wide(size), wide(src))
}

/// `size_t wcscspn(const wchar_t *str, const wchar_t *set)`
#[unsafe(no_mangle)]
pub extern "C" fn wcscspn(s: Ptr, set: Ptr) -> u64 {
    cstring::span::<u16>(&Guest, wide(s), wide(set), false) as u64
}

/// `size_t wcsspn(const wchar_t *str, const wchar_t *set)`
#[unsafe(no_mangle)]
pub extern "C" fn wcsspn(s: Ptr, set: Ptr) -> u64 {
    cstring::span::<u16>(&Guest, wide(s), wide(set), true) as u64
}

/// `wchar_t *wcspbrk(const wchar_t *str, const wchar_t *set)`
#[unsafe(no_mangle)]
pub extern "C" fn wcspbrk(s: Ptr, set: Ptr) -> u64 {
    let s = wide(s);
    place::<u16>(s, cstring::find_any::<u16>(&Guest, s, wide(set)))
}

/// `wchar_t *wcsstr(const wchar_t *str, const wchar_t *sub)`
#[unsafe(no_mangle)]
pub extern "C" fn wcsstr(s: Ptr, sub: Ptr) -> u64 {
    let s = wide(s);
    place::<u16>(s, cstring::find_str::<u16>(&Guest, s, wide(sub)))
}

/// `errno_t wcsncat_s(wchar_t *dest, size_t size, const wchar_t *src, size_t
/// count)`
#[unsafe(no_mangle)]
pub extern "C" fn wcsncat_s(dest: Ptr, size: Ptr, src: Ptr, count: Ptr) -> i32 {
    cstring::nconcat_s::<u16>(&mut Guest, wide(dest), wide(size), wide(src), wide(count))
}

/// `wchar_t *wcsncpy(wchar_t *dest, const wchar_t *src, size_t count)`
#[unsafe(no_mangle)]
pub extern "C" fn wcsncpy(dest: Ptr, src: Ptr, count: Ptr) -> u64 {
    let dest = wide(dest);
    cstring::ncopy::<u16>(&mut Guest, dest, wide(src), wide(count));
    dest
}

/// `errno_t wcsncpy_s(wchar_t *dest, size_t size, const wchar_t *src, size_t
/// count)`
#[unsafe(no_mangle)]
pub extern "C" fn wcsncpy_s(dest: Ptr, size: Ptr, src: Ptr, count: Ptr) -> i32 {
    cstring::ncopy_s::<u16>(&mut Guest, wide(dest), wide(size), wide(src), wide(count))
}

/// `size_t wcsnlen(const wchar_t *str, size_t max)`
#[unsafe(no_mangle)]
pub extern "C" fn wcsnlen(s: Ptr, max: Ptr) -> u64 {
    cstring::nlen::<u16>(&Guest, wide(s), wide(max)) as u64
}

/// `wchar_t *wcstok_s(wchar_t *str, const wchar_t *delimiters, wchar_t **context)`: a NULL
/// `delimiters` or `context`, or nothing to go on with, is NULL.
#[unsafe(no_mangle)]
pub extern "C" fn wcstok_s(s: Ptr, delimiters: Ptr, context: Ptr) -> u64 {
    let (delimiters, context) = (wide(delimiters), wide(context));
    let Ok(from) = cstring::token_arguments(wide(s), delimiters, context, || ptr::read_ptr(context)) else {
        return 0;
    };
    let (start, next) = cstring::token::<u16>(&mut Guest, from, delimiters);
    ptr::write_ptr(context, place::<u16>(from, Some(next)));
    place::<u16>(from, start)
}

/// `wchar_t *_wcslwr(wchar_t *str)`: A to Z only.
#[unsafe(no_mangle)]
pub extern "C" fn _wcslwr(s: Ptr) -> u64 {
    let s = wide(s);
    cstring::map::<u16>(&mut Guest, s, ALL, ascii_lower);
    s
}

/// `errno_t _wcslwr_s(wchar_t *str, size_t size)`: A to Z only.
#[unsafe(no_mangle)]
pub extern "C" fn _wcslwr_s(s: Ptr, size: Ptr) -> i32 {
    cstring::map_s::<u16>(&mut Guest, wide(s), wide(size), ALL, ascii_lower)
}

/// `wchar_t *_wcsupr(wchar_t *str)`: a to z only.
#[unsafe(no_mangle)]
pub extern "C" fn _wcsupr(s: Ptr) -> u64 {
    let s = wide(s);
    cstring::map::<u16>(&mut Guest, s, ALL, ascii_upper);
    s
}

/// `errno_t _wcsupr_s(wchar_t *str, size_t size)`: a to z only.
#[unsafe(no_mangle)]
pub extern "C" fn _wcsupr_s(s: Ptr, size: Ptr) -> i32 {
    cstring::map_s::<u16>(&mut Guest, wide(s), wide(size), ALL, ascii_upper)
}

/// `errno_t _wcsset_s(wchar_t *str, size_t size, wchar_t c)`
#[unsafe(no_mangle)]
pub extern "C" fn _wcsset_s(s: Ptr, size: Ptr, c: u16) -> i32 {
    cstring::map_s::<u16>(&mut Guest, wide(s), wide(size), ALL, |_| c)
}

/// `errno_t _wcsnset_s(wchar_t *str, size_t size, wchar_t c, size_t count)`
#[unsafe(no_mangle)]
pub extern "C" fn _wcsnset_s(s: Ptr, size: Ptr, c: u16, count: Ptr) -> i32 {
    cstring::map_s::<u16>(&mut Guest, wide(s), wide(size), wide(count), |_| c)
}
