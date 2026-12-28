//! `strftime`, `wcsftime`, `_strdate` and `_strtime` over `crt::calendar`
//! (D106, D764, D893, D895).

use crt::calendar::{self, Context, FtimeError, Names, TimeLocale, Tm};
use guest_common::ptr::{self, GuestPtr};

use crate::clock::name_text;
use crate::errno::{self, EINVAL, ERANGE};
use crate::locale::LocalePtr;
use crate::ptr::cstr;
use crate::unit::Unit;
use crate::{Crt, invalid};

/// `MM/DD/YY` (`time` false) or `HH:MM:SS` of the operating system's local
/// time, with its terminator (Learn "_strdate, ...", "_strtime, ...").
fn date_or_time(st: impl Crt, time: bool) -> [u8; 9] {
    let [month, day, year, hour, minute, second] = st.local_time();
    let parts = if time { [hour, minute, second] } else { [month, day, year % 100] };
    let sep = if time { b':' } else { b'/' };
    let mut b = [0u8; 9];
    for (i, v) in parts.into_iter().enumerate() {
        b[3 * i] = b'0' + (v / 10) as u8;
        b[3 * i + 1] = b'0' + (v % 10) as u8;
        if i < 2 {
            b[3 * i + 2] = sep;
        }
    }
    b
}

/// Store the ASCII `text` at `out`.
pub(crate) fn put_ascii<U: Unit>(out: GuestPtr<U>, text: &[u8]) {
    for (i, &c) in text.iter().enumerate() {
        out.add(i).write(U::of(c.into()));
    }
}

/// `_strdate`, `_strtime` and their wide forms (D893): the text into
/// `out`, which must hold 9 characters; NULL is an invalid parameter
/// returning NULL (Learn).
fn strdate_at<U: Unit>(st: impl Crt, out: GuestPtr<U>, time: bool) -> GuestPtr<U> {
    if out.is_null() {
        return invalid::fail_in(st, out);
    }
    put_ascii(out, &date_or_time(st, time));
    out
}

/// The `_s` forms (D893, Learn's error tables): NULL or size 0 is
/// `EINVAL` with the buffer untouched; a size below 9 `ERANGE` (native run C11;
/// Learn has `EINVAL`) with an empty string; all through the invalid-parameter
/// handler.
fn strdate_s_at<U: Unit>(st: impl Crt, out: GuestPtr<U>, size: usize, time: bool) -> i32 {
    if out.is_null() || size == 0 {
        return invalid::fail_in(st, EINVAL);
    }
    if size < 9 {
        out.write(U::NUL);
        return invalid::fail_with(st, ERANGE, ERANGE);
    }
    put_ascii(out, &date_or_time(st, time));
    0
}

pub fn strdate_in<U: Unit>(st: impl Crt, out: GuestPtr<U>) -> GuestPtr<U> {
    strdate_at(st, out, false)
}

pub fn strtime_in<U: Unit>(st: impl Crt, out: GuestPtr<U>) -> GuestPtr<U> {
    strdate_at(st, out, true)
}

pub fn strdate_s_in<U: Unit>(st: impl Crt, out: GuestPtr<U>, size: usize) -> i32 {
    strdate_s_at(st, out, size, false)
}

pub fn strtime_s_in<U: Unit>(st: impl Crt, out: GuestPtr<U>, size: usize) -> i32 {
    strdate_s_at(st, out, size, true)
}

/// The program's buffer as `strftime`'s output: each piece copied into it
/// when it is formatted, where it lands (D688 rule 7's streaming sink: the
/// size can be up to `i32::MAX`, so no copy of it is allocated).
struct ProgramBuffer {
    at: GuestPtr<u8>,
    len: usize,
}

impl calendar::Output for ProgramBuffer {
    fn capacity(&self) -> usize {
        self.len
    }

    fn store(&mut self, at: usize, s: &[u8]) {
        ptr::write_bytes(self.at.add(at), s);
    }
}

/// `strftime` into `buf` of `size` bytes in CRT state `st`: its `LC_TIME`
/// locale, its time zone and zone names (D888, D890), its `errno` and
/// handler; 0 when the result and its terminator do not fit. The `_l` forms
/// (D895) take `LC_TIME` from their `_locale_t` (the zone stays the calling
/// state's); NULL is the state's own locale, as the plain functions pass.
pub fn ftime(
    st: impl Crt,
    buf: GuestPtr<u8>,
    size: usize,
    format: GuestPtr<u8>,
    tm: GuestPtr<Tm>,
    locale: LocalePtr,
) -> usize {
    ftime_tl(st, buf, size, format, tm, st.time_locale(locale), None)
}

/// [`ftime`] with the conventions `tl`, or a block's `names`. The runtimes before
/// Visual Studio 2015 need no `tm` for a format without a conversion (known only
/// from Wine).
pub(crate) fn ftime_tl<C: Crt>(
    st: C,
    buf: GuestPtr<u8>,
    size: usize,
    format: GuestPtr<u8>,
    tm: GuestPtr<Tm>,
    tl: TimeLocale,
    names: Option<&Names<'_>>,
) -> usize {
    if buf.is_null() || size == 0 {
        return invalid::fail_in(st, 0);
    }
    if C::LEGACY_DATES
        && !format.is_null()
        && tm.is_null()
        && let Some(n) = cstr(format).iter().position(|&b| b == b'%')
    {
        // msvcrt has written what stands before the conversion, without an end
        // (native run 52106714478, D1418).
        ptr::copy(buf.addr(), format.addr(), n.min(size) as u64);
        return invalid::fail_in(st, 0);
    }
    buf.write(0);
    if format.is_null() || (tm.is_null() && !C::LEGACY_DATES) {
        return invalid::fail_in(st, 0);
    }
    let t = if tm.is_null() { Tm::default() } else { tm.read() };
    let (z, [std, dst]) = st.zone();
    let cx = Context {
        locale: tl,
        names,
        zone: &z,
        std_name: name_text(&std),
        dst_name: name_text(&dst),
        legacy: C::LEGACY_DATES,
    };
    let mut out = ProgramBuffer { at: buf, len: size.min(i32::MAX as usize) - 1 };
    match calendar::strftime(&mut out, cstr(format), &t, &cx) {
        Ok(n) => {
            buf.add(n).write(0);
            n
        }
        Err(FtimeError::Full) => {
            buf.write(0);
            errno::set_in(st, ERANGE);
            0
        }
        Err(FtimeError::Invalid) => {
            buf.write(0);
            invalid::fail_in(st, 0)
        }
    }
}

pub fn strftime_in(st: impl Crt, buf: GuestPtr<u8>, size: usize, format: GuestPtr<u8>, tm: GuestPtr<Tm>) -> usize {
    ftime(st, buf, size, format, tm, GuestPtr::null())
}

pub fn wcsftime_in(st: impl Crt, buf: GuestPtr<u16>, size: usize, format: GuestPtr<u16>, tm: GuestPtr<Tm>) -> usize {
    wcsftime_l_in(st, buf, size, format, tm, GuestPtr::null())
}

pub fn wcsftime_l_in(
    st: impl Crt,
    buf: GuestPtr<u16>,
    size: usize,
    format: GuestPtr<u16>,
    tm: GuestPtr<Tm>,
    locale: LocalePtr,
) -> usize {
    wcsftime_tl(st, buf, size, format, tm, st.time_locale(locale), None)
}

/// [`wcsftime_l_in`] with the conventions `tl`, or a block's `names`.
pub(crate) fn wcsftime_tl<C: Crt>(
    st: C,
    out: GuestPtr<u16>,
    size: usize,
    fmt: GuestPtr<u16>,
    tm: GuestPtr<Tm>,
    tl: TimeLocale,
    names: Option<&Names<'_>>,
) -> usize {
    if out.is_null() || size == 0 {
        return invalid::fail_in(st, 0);
    }
    out.write(0);
    // A conversion without a `tm` fails in `ftime_tl`.
    if fmt.is_null() || (tm.is_null() && !C::LEGACY_DATES) {
        return invalid::fail_in(st, 0);
    }
    let cap = size.min(i32::MAX as usize);
    let (mut i, mut n) = (0, 0);
    let full = || {
        out.write(0);
        errno::set_in(st, ERANGE);
        0
    };
    loop {
        let c = fmt.add(i).read();
        if c == 0 {
            break;
        }
        if c != u16::from(b'%') {
            if n + 1 >= cap {
                return full();
            }
            out.add(n).write(c);
            n += 1;
            i += 1;
            continue;
        }
        // `%`, the `#` flag or an `E`/`O` modifier, then the conversion; a
        // character that is not ASCII is one `strftime` rejects.
        let mut spec = [b'%', 0, 0, 0, 0];
        let mut k = 1;
        i += 1;
        loop {
            let c = fmt.add(i).read();
            spec[k] = if c < 0x80 { c as u8 } else { 0xff };
            k += 1;
            if c == 0 {
                break;
            }
            i += 1;
            if k == 4 || !matches!(c, 0x23 | 0x45 | 0x4f) {
                break;
            }
        }
        spec[k] = 0;
        let mut narrow = [0u8; 256];
        // errno tells an empty conversion (a blank zone name) from a
        // failure; the caller's value stays when there is none.
        let saved = errno::get_in(st);
        errno::set_in(st, 0);
        let m = ftime_tl(st, ptr::start_of_mut(&mut narrow), narrow.len(), ptr::start_of(&spec), tm, tl, names);
        match errno::get_in(st) {
            0 => errno::set_in(st, saved),
            ERANGE => return full(),
            _ => {
                out.write(0);
                return 0;
            }
        }
        if m == 0 {
            continue;
        }
        let room = cap - 1 - n;
        // 0 units would ask MultiByteToWideChar for the size instead.
        if room == 0 {
            return full();
        }
        let w = st.ansi_to_wide(ptr::start_of(&narrow), m as i32, out.add(n), room as i32);
        if w <= 0 {
            return full();
        }
        n += w as usize;
    }
    out.add(n).write(0);
    n
}
