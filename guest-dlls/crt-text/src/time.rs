//! `strftime`, `wcsftime`, `_strdate` and `_strtime` over `crt::calendar`
//! (D106, D764, D893, D895).

use crt::calendar::{self, Context, FtimeError, Names, TimeLocale, Tm};
use guest_common::ptr::{self, GuestPtr};

use crate::errno::{self, EINVAL, ERANGE};
use crate::ptr::cstr;
use crate::{Crt, invalid};

/// `MM/DD/YY` (`time` false) or `HH:MM:SS` of the operating system's local
/// time, with its terminator (Learn "_strdate, ...", "_strtime, ...").
pub fn date_or_time(st: impl Crt, time: bool) -> [u8; 9] {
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

/// Store `text` (with its terminator) at `out` as bytes or UTF-16 units.
pub fn put_text(out: u64, text: &[u8], wide: bool) {
    for (i, &c) in text.iter().enumerate() {
        if wide {
            GuestPtr::<u16>::new(out).add(i).write(u16::from(c));
        } else {
            GuestPtr::<u8>::new(out).add(i).write(c);
        }
    }
}

/// `_strdate`, `_strtime` and their wide forms (D893): the text into
/// `out`, which must hold 9 characters; NULL is an invalid parameter
/// returning NULL (Learn).
pub fn strdate_at(st: impl Crt, out: u64, time: bool, wide: bool) -> u64 {
    if out == 0 {
        return invalid::fail_in(st, 0);
    }
    put_text(out, &date_or_time(st, time), wide);
    out
}

/// The `_s` forms (D893, Learn's error tables): NULL or size 0 is
/// `EINVAL` with the buffer untouched; a size below 9 `EINVAL` with an
/// empty string; all through the invalid-parameter handler.
pub fn strdate_s_at(st: impl Crt, out: u64, size: u64, time: bool, wide: bool) -> i32 {
    if out == 0 || size == 0 {
        return invalid::fail_in(st, EINVAL);
    }
    if size < 9 {
        put_text(out, b"\0", wide);
        return invalid::fail_in(st, EINVAL);
    }
    put_text(out, &date_or_time(st, time), wide);
    0
}

pub fn strdate_in(st: impl Crt, out: u64) -> u64 {
    strdate_at(st, out, false, false)
}

pub fn wstrdate_in(st: impl Crt, out: u64) -> u64 {
    strdate_at(st, out, false, true)
}

pub fn strtime_in(st: impl Crt, out: u64) -> u64 {
    strdate_at(st, out, true, false)
}

pub fn wstrtime_in(st: impl Crt, out: u64) -> u64 {
    strdate_at(st, out, true, true)
}

pub fn strdate_s_in(st: impl Crt, out: u64, size: u64) -> i32 {
    strdate_s_at(st, out, size, false, false)
}

pub fn wstrdate_s_in(st: impl Crt, out: u64, size: u64) -> i32 {
    strdate_s_at(st, out, size, false, true)
}

pub fn strtime_s_in(st: impl Crt, out: u64, size: u64) -> i32 {
    strdate_s_at(st, out, size, true, false)
}

pub fn wstrtime_s_in(st: impl Crt, out: u64, size: u64) -> i32 {
    strdate_s_at(st, out, size, true, true)
}

/// The program's buffer as `strftime`'s output: each piece copied into it
/// when it is formatted, where it lands (D688 rule 7's streaming sink: the
/// size can be up to `i32::MAX`, so no copy of it is allocated).
pub struct ProgramBuffer {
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
pub fn ftime(st: impl Crt, buf: u64, size: u64, format: u64, tm: u64, locale: u64) -> u64 {
    ftime_tl(st, buf, size, format, tm, st.time_locale(locale), None)
}

/// [`ftime`] with the conventions `tl`, or a block's `names`. The runtimes before
/// Visual Studio 2015 need no `tm` for a format without a conversion (known only
/// from Wine).
pub fn ftime_tl<C: Crt>(
    st: C,
    buf: u64,
    size: u64,
    format: u64,
    tm: u64,
    tl: TimeLocale,
    names: Option<&Names<'_>>,
) -> u64 {
    if buf == 0 || size == 0 {
        return invalid::fail_in(st, 0);
    }
    if C::LEGACY_DATES
        && format != 0
        && tm == 0
        && let Some(n) = cstr(format).iter().position(|&b| b == b'%')
    {
        // msvcrt has written what stands before the conversion, without an end
        // (native run 52106714478, D1418).
        ptr::copy(buf, format, (n as u64).min(size));
        return invalid::fail_in(st, 0);
    }
    ptr::write_u8(buf, 0);
    if format == 0 || (tm == 0 && !C::LEGACY_DATES) {
        return invalid::fail_in(st, 0);
    }
    let t = if tm == 0 { Tm::default() } else { GuestPtr::<Tm>::new(tm).read() };
    let z = st.zone();
    let cx = Context {
        locale: tl,
        names,
        zone: &z,
        std_name: cstr(st.zone_name(0)),
        dst_name: cstr(st.zone_name(1)),
        legacy: C::LEGACY_DATES,
    };
    let size = size.min(i32::MAX as u64) as usize;
    let mut out = ProgramBuffer { at: GuestPtr::new(buf), len: size - 1 };
    match calendar::strftime(&mut out, cstr(format), &t, &cx) {
        Ok(n) => {
            GuestPtr::<u8>::new(buf).add(n).write(0);
            n as u64
        }
        Err(FtimeError::Full) => {
            ptr::write_u8(buf, 0);
            errno::set_in(st, ERANGE);
            0
        }
        Err(FtimeError::Invalid) => {
            ptr::write_u8(buf, 0);
            invalid::fail_in(st, 0)
        }
    }
}

pub fn strftime_in(st: impl Crt, buf: u64, size: u64, format: u64, tm: u64) -> u64 {
    ftime(st, buf, size, format, tm, 0)
}

pub fn wcsftime_in(st: impl Crt, buf: u64, size: u64, format: u64, tm: u64) -> u64 {
    wcsftime_l_in(st, buf, size, format, tm, 0)
}

pub fn wcsftime_l_in(st: impl Crt, buf: u64, size: u64, format: u64, tm: u64, locale: u64) -> u64 {
    wcsftime_tl(st, buf, size, format, tm, st.time_locale(locale), None)
}

/// [`wcsftime_l_in`] with the conventions `tl`, or a block's `names`.
pub fn wcsftime_tl<C: Crt>(
    st: C,
    buf: u64,
    size: u64,
    format: u64,
    tm: u64,
    tl: TimeLocale,
    names: Option<&Names<'_>>,
) -> u64 {
    if buf == 0 || size == 0 {
        return invalid::fail_in(st, 0);
    }
    let out = GuestPtr::<u16>::new(buf);
    out.write(0);
    // A conversion without a `tm` fails in `ftime_tl`.
    if format == 0 || (tm == 0 && !C::LEGACY_DATES) {
        return invalid::fail_in(st, 0);
    }
    let cap = size.min(i32::MAX as u64);
    let fmt = GuestPtr::<u16>::new(format);
    let (mut i, mut n) = (0usize, 0u64);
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
            out.add(n as usize).write(c);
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
        let m = ftime_tl(st, ptr::addr_of(&mut narrow), narrow.len() as u64, spec.as_ptr() as u64, tm, tl, names);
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
        let room = (cap - 1 - n).min(i32::MAX as u64) as i32;
        // 0 units would ask MultiByteToWideChar for the size instead.
        if room == 0 {
            return full();
        }
        let w = st.ansi_to_wide(narrow.as_ptr() as u64, m as i32, out.add(n as usize).addr(), room);
        if w <= 0 {
            return full();
        }
        n += w as u64;
    }
    out.add(n as usize).write(0);
    n
}
