//! The bounded `_s` string copies and `wcstok_s` (D182). `crt::secure`
//! decides; this module measures and copies guest units. Strings are read
//! unit by unit and never past the destination size, because a too-small
//! destination is an error, not an overrun.

use crt::secure::{self, Outcome};
use guest_common::ptr::{self, GuestPtr};

use crate::{errno, invalid};

fn unit_at(s: u64, i: u64, unit: u64) -> u32 {
    let i = i as usize;
    if unit == 2 {
        u32::from(GuestPtr::<u16>::new(s).add(i).read())
    } else {
        u32::from(GuestPtr::<u8>::new(s).add(i).read())
    }
}

/// The length of `s` in units, but at most `max`.
fn bounded(s: u64, max: u64, unit: u64) -> u64 {
    let mut k = 0;
    while k < max && unit_at(s, k, unit) != 0 {
        k += 1;
    }
    k
}

fn clear(dst: u64, unit: u64) {
    if unit == 2 { ptr::write_u16(dst, 0) } else { ptr::write_u8(dst, 0) }
}

/// Carry out `o`: copy and terminate, or report the invalid parameter.
fn apply(o: Outcome, dst: u64, src: u64, unit: u64) -> i32 {
    match o {
        Outcome::Write { at, n, ret } => {
            ptr::copy(dst + unit * at, src, unit * n);
            clear(dst + unit * (at + n), unit);
            ret
        }
        Outcome::Fail { errno: e, clear: c } => {
            if c {
                clear(dst, unit);
            }
            invalid::parameter();
            errno::set(e);
            e
        }
    }
}

fn copy_s(dst: u64, size: u64, src: u64, unit: u64) -> i32 {
    let len = (src != 0 && dst != 0 && size != 0).then(|| bounded(src, size, unit));
    let o = secure::copy(dst != 0, size, if src == 0 { None } else { Some(len.unwrap_or(0)) });
    apply(o, dst, src, unit)
}

fn ncopy_s(dst: u64, size: u64, src: u64, count: u64, unit: u64) -> i32 {
    let avail = if src == 0 || dst == 0 || size == 0 {
        if src == 0 { None } else { Some(0) }
    } else {
        Some(bounded(src, secure::ncopy_limit(size, count), unit))
    };
    apply(secure::ncopy(dst != 0, size, avail, count), dst, src, unit)
}

fn concat_s(dst: u64, size: u64, src: u64, unit: u64) -> i32 {
    let dst_len = if dst != 0 && size != 0 && src != 0 { bounded(dst, size, unit) } else { 0 };
    let src_len = (src != 0).then(|| if dst_len < size { bounded(src, secure::room(size, dst_len), unit) } else { 0 });
    apply(secure::concat(dst != 0, size, dst_len, src_len), dst, src, unit)
}

/// `errno_t strcpy_s(char *dest, rsize_t dest_size, const char *src)`
#[unsafe(no_mangle)]
pub extern "C" fn strcpy_s(dst: u64, size: u64, src: u64) -> i32 {
    copy_s(dst, size, src, 1)
}

/// `errno_t wcscpy_s(wchar_t *dest, rsize_t dest_size, const wchar_t *src)`
#[unsafe(no_mangle)]
pub extern "C" fn wcscpy_s(dst: u64, size: u64, src: u64) -> i32 {
    copy_s(dst, size, src, 2)
}

/// `errno_t strncpy_s(char *dest, size_t size, const char *src, size_t count)`
#[unsafe(no_mangle)]
pub extern "C" fn strncpy_s(dst: u64, size: u64, src: u64, count: u64) -> i32 {
    ncopy_s(dst, size, src, count, 1)
}

/// `errno_t wcsncpy_s(wchar_t *dest, size_t size, const wchar_t *src, size_t count)`
#[unsafe(no_mangle)]
pub extern "C" fn wcsncpy_s(dst: u64, size: u64, src: u64, count: u64) -> i32 {
    ncopy_s(dst, size, src, count, 2)
}

/// `errno_t strcat_s(char *dest, size_t size, const char *src)`
#[unsafe(no_mangle)]
pub extern "C" fn strcat_s(dst: u64, size: u64, src: u64) -> i32 {
    concat_s(dst, size, src, 1)
}

/// `errno_t wcscat_s(wchar_t *dest, size_t size, const wchar_t *src)`
#[unsafe(no_mangle)]
pub extern "C" fn wcscat_s(dst: u64, size: u64, src: u64) -> i32 {
    concat_s(dst, size, src, 2)
}

/// `wchar_t *wcstok_s(wchar_t *str, const wchar_t *delimiters, wchar_t **context)`:
/// `strtok_s`'s error table, over UTF-16 units.
#[unsafe(no_mangle)]
pub extern "C" fn wcstok_s(s: u64, delim: u64, context: u64) -> u64 {
    if delim == 0 || context == 0 || (s == 0 && ptr::read_u64(context) == 0) {
        return invalid::fail(0);
    }
    let is_delim = |c: u16| {
        let mut p = delim;
        loop {
            let d = ptr::read_u16(p);
            if d == 0 {
                return false;
            }
            if d == c {
                return true;
            }
            p += 2;
        }
    };
    let mut p = if s != 0 { s } else { ptr::read_u64(context) };
    while ptr::read_u16(p) != 0 && is_delim(ptr::read_u16(p)) {
        p += 2;
    }
    if ptr::read_u16(p) == 0 {
        ptr::write_u64(context, p);
        return 0;
    }
    let start = p;
    while ptr::read_u16(p) != 0 && !is_delim(ptr::read_u16(p)) {
        p += 2;
    }
    if ptr::read_u16(p) != 0 {
        ptr::write_u16(p, 0);
        p += 2;
    }
    ptr::write_u64(context, p);
    start
}
