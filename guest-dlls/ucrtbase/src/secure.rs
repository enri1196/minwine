//! The bounded `_s` string copies and `wcstok_s` (D182), `strncat_s`,
//! `wcsncat_s` and `wcstok` (D796). `crt::secure`
//! decides; this module measures and copies guest units. Strings are read
//! unit by unit and never past the destination size, because a too-small
//! destination is an error, not an overrun. Each `_o_` twin runs the same
//! core on the OS CRT state (D154, D887).

use crt::secure::{self, Outcome};
use guest_common::ptr::{self, GuestPtr};
use nt_types::Ptr;

use crate::errno::State;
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

/// Carry out `o`: copy and terminate, or report the invalid parameter in
/// `st`.
fn apply(st: State, o: Outcome, dst: u64, src: u64, unit: u64) -> i32 {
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
            invalid::parameter_for(st);
            errno::set_in(st, e);
            e
        }
    }
}

pub(crate) fn copy_s(st: State, dst: u64, size: u64, src: u64, unit: u64) -> i32 {
    let len = (src != 0 && dst != 0 && size != 0).then(|| bounded(src, size, unit));
    let o = secure::copy(dst != 0, size, if src == 0 { None } else { Some(len.unwrap_or(0)) });
    apply(st, o, dst, src, unit)
}

pub(crate) fn ncopy_s(st: State, dst: u64, size: u64, src: u64, count: u64, unit: u64) -> i32 {
    let avail = if src == 0 || dst == 0 || size == 0 {
        if src == 0 { None } else { Some(0) }
    } else {
        Some(bounded(src, secure::ncopy_limit(size, count), unit))
    };
    apply(st, secure::ncopy(dst != 0, size, avail, count), dst, src, unit)
}

pub(crate) fn concat_s(st: State, dst: u64, size: u64, src: u64, unit: u64) -> i32 {
    let dst_len = if dst != 0 && size != 0 && src != 0 { bounded(dst, size, unit) } else { 0 };
    let src_len = (src != 0).then(|| if dst_len < size { bounded(src, secure::room(size, dst_len), unit) } else { 0 });
    apply(st, secure::concat(dst != 0, size, dst_len, src_len), dst, src, unit)
}

pub(crate) fn nconcat_s(st: State, dst: u64, size: u64, src: u64, count: u64, unit: u64) -> i32 {
    let dst_len = if dst != 0 && size != 0 && src != 0 { bounded(dst, size, unit) } else { 0 };
    let src_avail = (src != 0).then(|| {
        if dst != 0 && dst_len < size { bounded(src, secure::nconcat_limit(size, dst_len, count), unit) } else { 0 }
    });
    apply(st, secure::nconcat(dst != 0, size, dst_len, src_avail, count), dst, src, unit)
}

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

/// `_wcslwr_s` and `_wcsupr_s` (D865): `crt::secure::in_place`'s checks,
/// then each unit through `towlower` or `towupper` in place, as `_wcsupr`
/// (D796).
/// The `_l` forms (D895) map in the `_locale_t`'s `LC_CTYPE` locale, or the
/// calling state's for NULL; the plain functions are them with NULL.
fn wide_case_s(st: State, s: u64, size: u64, upper: bool, locale: u64) -> i32 {
    let len = if s != 0 && size != 0 { bounded(s, size, 2) } else { 0 };
    if let Err(o) = secure::in_place(s != 0, size, len) {
        return apply(st, o, s, 0, 2);
    }
    let ctype = crate::locale::ctype_of(st, locale);
    let p = GuestPtr::<u16>::new(s);
    for i in 0..len as usize {
        let c = p.add(i).read();
        let m = crate::string::wide_case_at(ctype, c, upper);
        if m != c {
            p.add(i).write(m);
        }
    }
    0
}

// The twins map in the OS state's locale and report through it (D889).
twin! {
    /// `errno_t _wcslwr_s(wchar_t *str, size_t numberOfElements)` (D865)
    _wcslwr_s, _o__wcslwr_s => wcslwr_s_in(s: Ptr, size: Ptr) -> i32
}

fn wcslwr_s_in(st: State, s: u64, size: u64) -> i32 {
    wcslwr_s_l_in(st, s, size, 0)
}

twin! {
    /// `errno_t _wcslwr_s_l(wchar_t *str, size_t numberOfElements, _locale_t
    /// locale)` (D895)
    _wcslwr_s_l, _o__wcslwr_s_l => wcslwr_s_l_in(s: Ptr, size: Ptr, locale: Ptr) -> i32
}

fn wcslwr_s_l_in(st: State, s: u64, size: u64, locale: u64) -> i32 {
    wide_case_s(st, s, size, false, locale)
}

twin! {
    /// `errno_t _wcsupr_s(wchar_t *str, size_t numberOfElements)` (D865)
    _wcsupr_s, _o__wcsupr_s => wcsupr_s_in(s: Ptr, size: Ptr) -> i32
}

fn wcsupr_s_in(st: State, s: u64, size: u64) -> i32 {
    wcsupr_s_l_in(st, s, size, 0)
}

twin! {
    /// `errno_t _wcsupr_s_l(wchar_t *str, size_t numberOfElements, _locale_t
    /// locale)` (D895)
    _wcsupr_s_l, _o__wcsupr_s_l => wcsupr_s_l_in(s: Ptr, size: Ptr, locale: Ptr) -> i32
}

fn wcsupr_s_l_in(st: State, s: u64, size: u64, locale: u64) -> i32 {
    wide_case_s(st, s, size, true, locale)
}

twin! {
    /// `errno_t wmemcpy_s(wchar_t *dest, size_t destSize, const wchar_t *src,
    /// size_t count)` (D865): `crt::secure::mem_copy`'s reading of Learn's
    /// table, in `wchar_t` units; a rejected destination is zeroed over its
    /// `destSize` units when Learn says so.
    wmemcpy_s, _o_wmemcpy_s => wmemcpy_s_in(dst: Ptr, size: Ptr, src: Ptr, count: Ptr) -> i32
}

fn wmemcpy_s_in(st: State, dst: u64, size: u64, src: u64, count: u64) -> i32 {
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
            invalid::parameter_for(st);
            errno::set_in(st, e);
            e
        }
    }
}

fn memcpy_s_in(st: State, dst: u64, size: u64, src: u64, count: u64) -> i32 {
    match secure::mem_copy(dst != 0, size, src != 0, count) {
        secure::MemCopy::Nothing => 0,
        secure::MemCopy::Copy => {
            ptr::copy(dst, src, count);
            0
        }
        secure::MemCopy::Fail { errno: e, zero } => {
            if zero {
                ptr::fill(dst, size, 0);
            }
            invalid::parameter_for(st);
            errno::set_in(st, e);
            e
        }
    }
}

twin! {
    /// `errno_t memcpy_s(void *dest, size_t destSize, const void *src, size_t
    /// count)` (D894): `wmemcpy_s`'s rules in bytes (Learn "memcpy_s,
    /// wmemcpy_s": a NULL source or a destination too small zeroes the
    /// destination's `destSize` bytes).
    memcpy_s, _o_memcpy_s => memcpy_s_in(dst: Ptr, size: Ptr, src: Ptr, count: Ptr) -> i32
}

/// `errno_t memmove_s(void *dest, size_t numberOfElements, const void *src,
/// size_t count)` (D1271): `wmemmove_s`'s rules in bytes.
#[unsafe(no_mangle)]
pub extern "C" fn memmove_s(dst: Ptr, size: Ptr, src: Ptr, count: Ptr) -> i32 {
    let [dst, size, src, count] = [dst, size, src, count].map(nt_types::wide);
    move_s(State::App, dst, size, src, count, 1)
}

fn wmemmove_s_in(st: State, dst: u64, size: u64, src: u64, count: u64) -> i32 {
    move_s(st, dst, size, src, count, 2)
}

/// Move `count` units of `unit` bytes, by the rules at [`wmemmove_s`].
fn move_s(st: State, dst: u64, size: u64, src: u64, count: u64, unit: u64) -> i32 {
    let e = if count == 0 {
        return 0;
    } else if dst == 0 || src == 0 {
        errno::EINVAL
    } else if size < count {
        errno::ERANGE
    } else {
        ptr::copy(dst, src, count.saturating_mul(unit));
        return 0;
    };
    invalid::parameter_for(st);
    errno::set_in(st, e);
    e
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

fn wcstok_s_in(st: State, s: u64, delim: u64, context: u64) -> u64 {
    if delim == 0 || context == 0 || (s == 0 && ptr::read_ptr(context) == 0) {
        return invalid::fail_in(st, 0);
    }
    wide_token(s, delim, context)
}

/// `wchar_t *wcstok(wchar_t *str, const wchar_t *delimiters, wchar_t
/// **context)` (D796), Learn "strtok, ..., wcstok": UCRT's conforming
/// form with a context. A NULL context is the thread's own saved position,
/// the per-thread variable Learn describes for the two-argument form
/// (inferred). A NULL `delimiters` is an invalid parameter, as `strtok`
/// here; a NULL `str` with nothing saved is the end, NULL without the
/// handler (unlike `wcstok_s`). The twin's NULL context is the OS state's
/// own position (D888, r1 `token-*`).
fn wcstok_in(st: State, s: u64, delim: u64, context: u64) -> u64 {
    if delim == 0 {
        return invalid::fail_in(st, 0);
    }
    let context = if context != 0 { context } else { st.wcstok().addr() };
    if s == 0 && ptr::read_ptr(context) == 0 {
        return 0;
    }
    wide_token(s, delim, context)
}

twin! {
    /// `wchar_t *wcstok(wchar_t *str, const wchar_t *delimiters, wchar_t
    /// **context)`: see [`wcstok_in`].
    wcstok, _o_wcstok => wcstok_in(s: Ptr, delim: Ptr, context: Ptr) -> u64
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
    let base = GuestPtr::<u16>::new(if s != 0 { s } else { ptr::read_ptr(context) });
    let mut i = 0usize;
    while base.add(i).read() != 0 && is_delim(base.add(i).read()) {
        i += 1;
    }
    if base.add(i).read() == 0 {
        ptr::write_ptr(context, base.add(i).addr());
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
    ptr::write_ptr(context, base.add(i).addr());
    start
}
