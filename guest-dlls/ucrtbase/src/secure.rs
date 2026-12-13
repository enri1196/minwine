//! The bounded `_s` string copies and `wcstok_s` (D182), `strncat_s`,
//! `wcsncat_s` and `wcstok` (D796). `crt::secure`
//! decides; this module measures and copies guest units. Strings are read
//! unit by unit and never past the destination size, because a too-small
//! destination is an error, not an overrun.

use crt::secure::{self, Outcome};
use guest_common::field;
use guest_common::ptr::{self, GuestPtr};

use crate::errno::Ptd;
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

fn nconcat_s(dst: u64, size: u64, src: u64, count: u64, unit: u64) -> i32 {
    let dst_len = if dst != 0 && size != 0 && src != 0 { bounded(dst, size, unit) } else { 0 };
    let src_avail = (src != 0).then(|| {
        if dst != 0 && dst_len < size { bounded(src, secure::nconcat_limit(size, dst_len, count), unit) } else { 0 }
    });
    apply(secure::nconcat(dst != 0, size, dst_len, src_avail, count), dst, src, unit)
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

/// `errno_t strncat_s(char *dest, size_t size, const char *src, size_t
/// count)` (D796): `crt::secure::nconcat`'s reading of Learn.
#[unsafe(no_mangle)]
pub extern "C" fn strncat_s(dst: u64, size: u64, src: u64, count: u64) -> i32 {
    nconcat_s(dst, size, src, count, 1)
}

/// `errno_t wcsncat_s(wchar_t *dest, size_t size, const wchar_t *src,
/// size_t count)` (D796): as `strncat_s`, in UTF-16 units.
#[unsafe(no_mangle)]
pub extern "C" fn wcsncat_s(dst: u64, size: u64, src: u64, count: u64) -> i32 {
    nconcat_s(dst, size, src, count, 2)
}

/// `_wcslwr_s` and `_wcsupr_s` (D865): `crt::secure::in_place`'s checks,
/// then each unit through `towlower` or `towupper` in place, as `_wcsupr`
/// (D796).
fn wide_case_s(s: u64, size: u64, upper: bool) -> i32 {
    let len = if s != 0 && size != 0 { bounded(s, size, 2) } else { 0 };
    if let Err(o) = secure::in_place(s != 0, size, len) {
        return apply(o, s, 0, 2);
    }
    let p = GuestPtr::<u16>::new(s);
    for i in 0..len as usize {
        let c = p.add(i).read();
        let m = if upper { crate::string::towupper(c) } else { crate::string::towlower(c) };
        if m != c {
            p.add(i).write(m);
        }
    }
    0
}

/// `errno_t _wcslwr_s(wchar_t *str, size_t numberOfElements)` (D865)
#[unsafe(no_mangle)]
pub extern "C" fn _wcslwr_s(s: u64, size: u64) -> i32 {
    wide_case_s(s, size, false)
}

/// `errno_t _wcsupr_s(wchar_t *str, size_t numberOfElements)` (D865)
#[unsafe(no_mangle)]
pub extern "C" fn _wcsupr_s(s: u64, size: u64) -> i32 {
    wide_case_s(s, size, true)
}

/// `errno_t wmemcpy_s(wchar_t *dest, size_t destSize, const wchar_t *src,
/// size_t count)` (D865): `crt::secure::mem_copy`'s reading of Learn's
/// table, in `wchar_t` units; a rejected destination is zeroed over its
/// `destSize` units when Learn says so.
#[unsafe(no_mangle)]
pub extern "C" fn wmemcpy_s(dst: u64, size: u64, src: u64, count: u64) -> i32 {
    match secure::mem_copy(dst != 0, size, src != 0, count) {
        secure::MemCopy::Nothing => 0,
        secure::MemCopy::Copy => {
            ptr::copy(dst, src, count.saturating_mul(2));
            0
        }
        secure::MemCopy::Fail { errno: e, zero } => {
            if zero {
                ptr::fill(dst, size.saturating_mul(2), 0);
            }
            invalid::parameter();
            errno::set(e);
            e
        }
    }
}

/// `wchar_t *wcstok_s(wchar_t *str, const wchar_t *delimiters, wchar_t **context)`:
/// `strtok_s`'s error table, over UTF-16 units.
#[unsafe(no_mangle)]
pub extern "C" fn wcstok_s(s: u64, delim: u64, context: u64) -> u64 {
    if delim == 0 || context == 0 || (s == 0 && ptr::read_u64(context) == 0) {
        return invalid::fail(0);
    }
    wide_token(s, delim, context)
}

/// `wchar_t *wcstok(wchar_t *str, const wchar_t *delimiters, wchar_t
/// **context)` (D796), Learn "strtok, ..., wcstok": UCRT's conforming
/// form with a context. A NULL context is the thread's own saved position,
/// the per-thread variable Learn describes for the two-argument form
/// (inferred). A NULL `delimiters` is an invalid parameter, as `strtok`
/// here; a NULL `str` with nothing saved is the end, NULL without the
/// handler (unlike `wcstok_s`).
#[unsafe(no_mangle)]
pub extern "C" fn wcstok(s: u64, delim: u64, context: u64) -> u64 {
    if delim == 0 {
        return invalid::fail(0);
    }
    let context = if context != 0 { context } else { field!(errno::ptd(), Ptd.wcstok).addr() };
    if s == 0 && GuestPtr::<u64>::new(context).read() == 0 {
        return 0;
    }
    wide_token(s, delim, context)
}

/// The next token from `s`, or from the position saved at `context`; the
/// position after it is saved there (at the terminator after the last).
fn wide_token(s: u64, delim: u64, context: u64) -> u64 {
    let set = GuestPtr::<u16>::new(delim);
    let is_delim = |c: u16| {
        let mut i = 0usize;
        loop {
            let d = set.add(i).read();
            if d == 0 {
                return false;
            }
            if d == c {
                return true;
            }
            i += 1;
        }
    };
    let ctx = GuestPtr::<u64>::new(context);
    let base = GuestPtr::<u16>::new(if s != 0 { s } else { ctx.read() });
    let mut i = 0usize;
    while base.add(i).read() != 0 && is_delim(base.add(i).read()) {
        i += 1;
    }
    if base.add(i).read() == 0 {
        ctx.write(base.add(i).addr());
        return 0;
    }
    let start = base.add(i).addr();
    while base.add(i).read() != 0 && !is_delim(base.add(i).read()) {
        i += 1;
    }
    if base.add(i).read() != 0 {
        base.add(i).write(0);
        i += 1;
    }
    ctx.write(base.add(i).addr());
    start
}
