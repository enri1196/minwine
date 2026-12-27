//! The `_s` copies, concatenations, moves and token functions, over
//! `crt::secure`'s reading of Learn's error tables.

use crt::secure::{self, Outcome};
use guest_common::ptr::{self, GuestPtr};

use crate::{Crt, errno, invalid};

pub fn unit_at(s: u64, i: u64, unit: u64) -> u32 {
    let i = i as usize;
    if unit == 2 {
        u32::from(GuestPtr::<u16>::new(s).add(i).read())
    } else {
        u32::from(GuestPtr::<u8>::new(s).add(i).read())
    }
}

/// The length of `s` in units, but at most `max`.
pub fn bounded(s: u64, max: u64, unit: u64) -> u64 {
    let mut k = 0;
    while k < max && unit_at(s, k, unit) != 0 {
        k += 1;
    }
    k
}

pub fn clear(dst: u64, unit: u64) {
    if unit == 2 { ptr::write_u16(dst, 0) } else { ptr::write_u8(dst, 0) }
}

/// Carry out `o`: copy and terminate, or report the invalid parameter in
/// `st`.
pub fn apply(st: impl Crt, o: Outcome, dst: u64, src: u64, unit: u64) -> i32 {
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

/// `strcpy_s` and `wcscpy_s`. msvcrt's has copied what fits when it finds the
/// buffer too small, and clears the first unit only (r1, D1332).
pub fn copy_s<S: Crt>(st: S, dst: u64, size: u64, src: u64, unit: u64) -> i32 {
    let len = (src != 0 && dst != 0 && size != 0).then(|| bounded(src, size, unit));
    let o = secure::copy(dst != 0, size, if src == 0 { None } else { Some(len.unwrap_or(0)) });
    if S::LEGACY_TEXT && matches!(o, Outcome::Fail { errno: errno::ERANGE, .. }) {
        ptr::copy(dst, src, unit * size);
    }
    apply(st, o, dst, src, unit)
}

pub fn ncopy_s(st: impl Crt, dst: u64, size: u64, src: u64, count: u64, unit: u64) -> i32 {
    let avail = if src == 0 || dst == 0 || size == 0 {
        if src == 0 { None } else { Some(0) }
    } else {
        Some(bounded(src, secure::ncopy_limit(size, count), unit))
    };
    apply(st, secure::ncopy(dst != 0, size, avail, count), dst, src, unit)
}

/// `strcat_s` and `wcscat_s`. msvcrt's also clears a destination without an
/// end (r1, D1332).
pub fn concat_s<S: Crt>(st: S, dst: u64, size: u64, src: u64, unit: u64) -> i32 {
    let dst_len = if dst != 0 && size != 0 && src != 0 { bounded(dst, size, unit) } else { 0 };
    let src_len = (src != 0).then(|| if dst_len < size { bounded(src, secure::room(size, dst_len), unit) } else { 0 });
    if S::LEGACY_TEXT && dst_len != 0 && dst_len == size {
        clear(dst, unit);
    }
    apply(st, secure::concat(dst != 0, size, dst_len, src_len), dst, src, unit)
}

pub fn nconcat_s(st: impl Crt, dst: u64, size: u64, src: u64, count: u64, unit: u64) -> i32 {
    let dst_len = if dst != 0 && size != 0 && src != 0 { bounded(dst, size, unit) } else { 0 };
    let src_avail = (src != 0).then(|| {
        if dst != 0 && dst_len < size { bounded(src, secure::nconcat_limit(size, dst_len, count), unit) } else { 0 }
    });
    apply(st, secure::nconcat(dst != 0, size, dst_len, src_avail, count), dst, src, unit)
}

/// `_wcslwr_s` and `_wcsupr_s` (D865): `crt::secure::in_place`'s checks,
/// then each unit through `towlower` or `towupper` in place, as `_wcsupr`
/// (D796).
/// The `_l` forms (D895) map in the `_locale_t`'s `LC_CTYPE` locale, or the
/// calling state's for NULL; the plain functions are them with NULL.
pub fn wide_case_s(st: impl Crt, s: u64, size: u64, upper: bool, locale: u64) -> i32 {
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

pub fn wcslwr_s_in(st: impl Crt, s: u64, size: u64) -> i32 {
    wcslwr_s_l_in(st, s, size, 0)
}

pub fn wcslwr_s_l_in(st: impl Crt, s: u64, size: u64, locale: u64) -> i32 {
    wide_case_s(st, s, size, false, locale)
}

pub fn wcsupr_s_in(st: impl Crt, s: u64, size: u64) -> i32 {
    wcsupr_s_l_in(st, s, size, 0)
}

pub fn wcsupr_s_l_in(st: impl Crt, s: u64, size: u64, locale: u64) -> i32 {
    wide_case_s(st, s, size, true, locale)
}

pub fn wmemcpy_s_in(st: impl Crt, dst: u64, size: u64, src: u64, count: u64) -> i32 {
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

pub fn memcpy_s_in(st: impl Crt, dst: u64, size: u64, src: u64, count: u64) -> i32 {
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

pub fn wmemmove_s_in(st: impl Crt, dst: u64, size: u64, src: u64, count: u64) -> i32 {
    move_s(st, dst, size, src, count, 2)
}

/// Move `count` units of `unit` bytes, by the rules at [`wmemmove_s`].
pub fn move_s(st: impl Crt, dst: u64, size: u64, src: u64, count: u64, unit: u64) -> i32 {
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

pub fn wcstok_s_in(st: impl Crt, s: u64, delim: u64, context: u64) -> u64 {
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
pub fn wcstok_in(st: impl Crt, s: u64, delim: u64, context: u64) -> u64 {
    if delim == 0 {
        return invalid::fail_in(st, 0);
    }
    let context = if context != 0 { context } else { st.wcstok_slot() };
    if s == 0 && ptr::read_ptr(context) == 0 {
        return 0;
    }
    wide_token(s, delim, context)
}

/// The next token from `s`, or from the position saved at `context`; the
/// position after it is saved there (at the terminator after the last).
pub fn wide_token(s: u64, delim: u64, context: u64) -> u64 {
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
