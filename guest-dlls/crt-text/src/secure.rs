//! The `_s` copies, concatenations, moves and token functions, over
//! `crt::secure`'s reading of Learn's error tables.

use crt::secure::{self, Outcome};
use guest_common::ptr::{self, GuestPtr};

use crate::locale::LocalePtr;
use crate::string::{in_wide_set, wide_map_case};
use crate::unit::{Unit, copy_units, length_within};
use crate::{Crt, errno, invalid};

/// Carry out `o`: copy `src` and terminate `dst`, or report the invalid
/// parameter in `st`.
fn apply<U: Unit>(st: impl Crt, o: Outcome, dst: GuestPtr<U>, src: GuestPtr<U>) -> i32 {
    match o {
        Outcome::Write { at, n, ret } => {
            let (end, n) = (dst.add(at as usize), n as usize);
            copy_units(end, src, n);
            end.add(n).write(U::NUL);
            ret
        }
        Outcome::Fail { errno: e, clear } => {
            if clear {
                dst.write(U::NUL);
            }
            invalid::fail_with(st, e, e)
        }
    }
}

/// `strcpy_s` and `wcscpy_s`. msvcrt's has copied what fits when it finds the
/// buffer too small, and clears the first unit only (r1, D1402).
pub fn copy_s<S: Crt, U: Unit>(st: S, dst: GuestPtr<U>, size: usize, src: GuestPtr<U>) -> i32 {
    let measured = !src.is_null() && !dst.is_null() && size != 0;
    let len = if measured { length_within(src, size) } else { 0 };
    let o = secure::copy(!dst.is_null(), size as u64, (!src.is_null()).then_some(len as u64));
    if S::LEGACY_TEXT && matches!(o, Outcome::Fail { errno: errno::ERANGE, .. }) {
        copy_units(dst, src, size);
    }
    apply(st, o, dst, src)
}

/// `strncpy_s` and `wcsncpy_s`.
pub fn ncopy_s<U: Unit>(st: impl Crt, dst: GuestPtr<U>, size: usize, src: GuestPtr<U>, count: usize) -> i32 {
    let (room, count) = (size as u64, count as u64);
    let measured = !src.is_null() && !dst.is_null() && size != 0;
    let avail = if measured { length_within(src, secure::ncopy_limit(room, count) as usize) } else { 0 };
    let o = secure::ncopy(!dst.is_null(), room, (!src.is_null()).then_some(avail as u64), count);
    apply(st, o, dst, src)
}

/// `strcat_s` and `wcscat_s`. msvcrt's also clears a destination without an
/// end (r1, D1402).
pub fn concat_s<S: Crt, U: Unit>(st: S, dst: GuestPtr<U>, size: usize, src: GuestPtr<U>) -> i32 {
    let measured = !dst.is_null() && size != 0 && !src.is_null();
    let dst_len = if measured { length_within(dst, size) } else { 0 };
    let src_len = (!src.is_null()).then(|| if dst_len < size { length_within(src, size - dst_len) } else { 0 });
    if S::LEGACY_TEXT && dst_len != 0 && dst_len == size {
        dst.write(U::NUL);
    }
    let o = secure::concat(!dst.is_null(), size as u64, dst_len as u64, src_len.map(|n| n as u64));
    apply(st, o, dst, src)
}

/// `strncat_s` and `wcsncat_s`.
pub fn nconcat_s<U: Unit>(st: impl Crt, dst: GuestPtr<U>, size: usize, src: GuestPtr<U>, count: usize) -> i32 {
    let (room, count) = (size as u64, count as u64);
    let measured = !dst.is_null() && size != 0 && !src.is_null();
    let dst_len = if measured { length_within(dst, size) as u64 } else { 0 };
    let avail = if !dst.is_null() && dst_len < room && !src.is_null() {
        length_within(src, secure::nconcat_limit(room, dst_len, count) as usize)
    } else {
        0
    };
    let o = secure::nconcat(!dst.is_null(), room, dst_len, (!src.is_null()).then_some(avail as u64), count);
    apply(st, o, dst, src)
}

/// The checks of the `_s` functions that change a string in place
/// (`crt::secure::in_place`): the length of `s`, or the `errno` of the invalid
/// parameter to report. A string not terminated within its `size` is emptied.
///
/// The caller changes no more than that length. When the program's other
/// threads move the terminator meanwhile, what lies past `size` stays as it is
/// (D1461).
pub(crate) fn in_place<U: Unit>(s: GuestPtr<U>, size: usize) -> Result<usize, i32> {
    let len = if !s.is_null() && size != 0 { length_within(s, size) } else { 0 };
    match secure::in_place(!s.is_null(), size as u64, len as u64) {
        Err(Outcome::Fail { errno, clear }) => {
            if clear {
                s.write(U::NUL);
            }
            Err(errno)
        }
        _ => Ok(len),
    }
}

/// `_wcslwr_s` and `_wcsupr_s` (D865): [`in_place`]'s checks, then each unit
/// through `towlower` or `towupper` in place, as `_wcsupr` (D796).
/// The `_l` forms (D895) map in the `_locale_t`'s `LC_CTYPE` locale, or the
/// calling state's for NULL; the plain functions are them with NULL.
pub fn wide_case_s(st: impl Crt, s: GuestPtr<u16>, size: usize, upper: bool, locale: LocalePtr) -> i32 {
    match in_place(s, size) {
        Ok(len) => {
            wide_map_case(st, s, len, upper, locale);
            0
        }
        Err(e) => invalid::fail_with(st, e, e),
    }
}

pub fn wcslwr_s_in(st: impl Crt, s: GuestPtr<u16>, size: usize) -> i32 {
    wcslwr_s_l_in(st, s, size, LocalePtr::null())
}

pub fn wcslwr_s_l_in(st: impl Crt, s: GuestPtr<u16>, size: usize, locale: LocalePtr) -> i32 {
    wide_case_s(st, s, size, false, locale)
}

pub fn wcsupr_s_in(st: impl Crt, s: GuestPtr<u16>, size: usize) -> i32 {
    wcsupr_s_l_in(st, s, size, LocalePtr::null())
}

pub fn wcsupr_s_l_in(st: impl Crt, s: GuestPtr<u16>, size: usize, locale: LocalePtr) -> i32 {
    wide_case_s(st, s, size, true, locale)
}

pub fn wmemcpy_s_in(st: impl Crt, dst: GuestPtr<u16>, size: usize, src: GuestPtr<u16>, count: usize) -> i32 {
    mem_copy_s(st, dst, size, src, count)
}

pub fn memcpy_s_in(st: impl Crt, dst: GuestPtr<u8>, size: usize, src: GuestPtr<u8>, count: usize) -> i32 {
    mem_copy_s(st, dst, size, src, count)
}

/// `memcpy_s` and `wmemcpy_s`: `count` units by `crt::secure::mem_copy`'s rules.
fn mem_copy_s<U: Unit>(st: impl Crt, dst: GuestPtr<U>, size: usize, src: GuestPtr<U>, count: usize) -> i32 {
    match secure::mem_copy(!dst.is_null(), size as u64, !src.is_null(), count as u64) {
        secure::MemCopy::Nothing => 0,
        secure::MemCopy::Copy => {
            copy_units(dst, src, count);
            0
        }
        secure::MemCopy::Fail { errno: e, zero } => {
            if zero {
                ptr::fill(dst.addr(), size.saturating_mul(size_of::<U>()) as u64, 0);
            }
            invalid::fail_with(st, e, e)
        }
    }
}

/// `memmove_s` and `wmemmove_s` (D894, D1271).
pub fn move_s<U: Unit>(st: impl Crt, dst: GuestPtr<U>, size: usize, src: GuestPtr<U>, count: usize) -> i32 {
    let e = if count == 0 {
        return 0;
    } else if dst.is_null() || src.is_null() {
        errno::EINVAL
    } else if size < count {
        errno::ERANGE
    } else {
        copy_units(dst, src, count);
        return 0;
    };
    invalid::fail_with(st, e, e)
}

pub fn wcstok_s_in(
    st: impl Crt,
    s: GuestPtr<u16>,
    delim: GuestPtr<u16>,
    context: GuestPtr<GuestPtr<u16>>,
) -> GuestPtr<u16> {
    if delim.is_null() || context.is_null() {
        return invalid::fail_in(st, GuestPtr::null());
    }
    let start = if s.is_null() { context.read() } else { s };
    if start.is_null() {
        return invalid::fail_in(st, GuestPtr::null());
    }
    wide_token(start, delim, context)
}

/// `wchar_t *wcstok(wchar_t *str, const wchar_t *delimiters, wchar_t
/// **context)` (D796), Learn "strtok, ..., wcstok": UCRT's conforming
/// form with a context. A NULL context is the thread's own saved position,
/// the per-thread variable Learn describes for the two-argument form
/// (inferred). A NULL `delimiters` is an invalid parameter, as `strtok`
/// here; a NULL `str` with nothing saved is the end, NULL without the
/// handler (unlike `wcstok_s`). The twin's NULL context is the OS state's
/// own position (D888, r1 `token-*`).
pub fn wcstok_in(
    st: impl Crt,
    s: GuestPtr<u16>,
    delim: GuestPtr<u16>,
    context: GuestPtr<GuestPtr<u16>>,
) -> GuestPtr<u16> {
    if delim.is_null() {
        return invalid::fail_in(st, GuestPtr::null());
    }
    let context = if context.is_null() { st.wcstok_slot() } else { context };
    let start = if s.is_null() { context.read() } else { s };
    if start.is_null() {
        return start;
    }
    wide_token(start, delim, context)
}

/// The next token from `start` on; the position after it is saved in `context`
/// (at the terminator after the last).
fn wide_token(start: GuestPtr<u16>, delim: GuestPtr<u16>, context: GuestPtr<GuestPtr<u16>>) -> GuestPtr<u16> {
    let mut start = start;
    loop {
        match start.read() {
            0 => {
                context.write(start);
                return GuestPtr::null();
            }
            c if in_wide_set(delim, c) => start = start.add(1),
            _ => break,
        }
    }
    let mut end = start;
    let last = loop {
        match end.read() {
            c if c == 0 || in_wide_set(delim, c) => break c,
            _ => end = end.add(1),
        }
    };
    if last != 0 {
        end.write(0);
        end = end.add(1);
    }
    context.write(end);
    start
}
