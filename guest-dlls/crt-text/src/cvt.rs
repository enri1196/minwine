//! `_ecvt`, `_fcvt`, `_gcvt` and their `_s` forms (D894, D1329), over
//! `crt::float`'s digits. `_ecvt` and `_fcvt` return the calling runtime's own
//! buffer.

use crt::float::{CVT_BUF, OLD_DIGITS, cvt_digits, gcvt, nonfinite};
use guest_common::ptr::{self, GuestPtr};

use crate::errno::{self, EINVAL, ERANGE};
use crate::invalid;
use crate::runtime::Runtime;

/// The significant digits a runtime makes before zeros follow.
fn most<R: Runtime>(_: R) -> usize {
    if R::LEGACY { OLD_DIGITS } else { usize::MAX }
}

/// The digits, their count, the point's position and the sign of `value`.
fn cvt(st: impl Runtime, value: f64, count: i32, fraction: bool) -> ([u8; CVT_BUF], usize, i32, bool) {
    let mut out = [0u8; CVT_BUF];
    let (n, dec) = cvt_digits(value, count, fraction, most(st), &mut out);
    (out, n, dec, value.is_sign_negative())
}

/// Store `text` at `buf`, terminated.
fn put_text(buf: u64, text: &[u8]) {
    let out = GuestPtr::<u8>::new(buf);
    for (i, &c) in text.iter().chain(core::iter::once(&0)).enumerate() {
        out.add(i).write(c);
    }
}

/// Store the digits at `buf`, terminated, and the point and sign.
fn put_cvt(buf: u64, digits: &[u8], dec: i32, neg: bool, pdec: u64, psign: u64) {
    put_text(buf, digits);
    ptr::write_u32(pdec, dec as u32);
    ptr::write_u32(psign, u32::from(neg));
}

fn ecvt_fcvt_in(st: impl Runtime, value: f64, count: i32, pdec: u64, psign: u64, fraction: bool) -> u64 {
    if pdec == 0 || psign == 0 {
        return invalid::fail_in(st, 0);
    }
    let (out, n, dec, neg) = cvt(st, value, count, fraction);
    let buf = st.cvt_buf();
    put_cvt(buf, &out[..n], dec, neg, pdec, psign);
    buf
}

pub fn ecvt_in(st: impl Runtime, value: f64, count: i32, pdec: u64, psign: u64) -> u64 {
    ecvt_fcvt_in(st, value, count, pdec, psign, false)
}

pub fn fcvt_in(st: impl Runtime, value: f64, count: i32, pdec: u64, psign: u64) -> u64 {
    ecvt_fcvt_in(st, value, count, pdec, psign, true)
}

fn ecvt_fcvt_s(st: impl Runtime, buf: u64, size: u64, value: f64, count: i32, out: (u64, u64), fraction: bool) -> i32 {
    let (pdec, psign) = out;
    if buf == 0 || size == 0 || size > isize::MAX as u64 || pdec == 0 || psign == 0 {
        return invalid::fail_in(st, EINVAL);
    }
    let (out, n, dec, neg) = cvt(st, value, count, fraction);
    if n as u64 + 1 > size {
        // Inferred: a buffer too small for the digits is emptied, `ERANGE`.
        ptr::write_u8(buf, 0);
        invalid::parameter_for(st);
        errno::set_in(st, ERANGE);
        return ERANGE;
    }
    put_cvt(buf, &out[..n], dec, neg, pdec, psign);
    0
}

pub fn ecvt_s_in(st: impl Runtime, buf: u64, size: u64, value: f64, count: i32, pdec: u64, psign: u64) -> i32 {
    ecvt_fcvt_s(st, buf, size, value, count, (pdec, psign), false)
}

pub fn fcvt_s_in(st: impl Runtime, buf: u64, size: u64, value: f64, count: i32, pdec: u64, psign: u64) -> i32 {
    ecvt_fcvt_s(st, buf, size, value, count, (pdec, psign), true)
}

/// `_gcvt`'s text and its length. ucrtbase has `printf`'s spelling for an
/// infinity or NaN, whatever the count (native run 51923981536, `ecvt`).
fn gcvt_text<R: Runtime>(st: R, value: f64, digits: i32) -> ([u8; CVT_BUF], usize) {
    let mut out = [0u8; CVT_BUF];
    if value.is_finite() || R::LEGACY {
        let n = gcvt(value, digits, most(st), &mut out);
        return (out, n);
    }
    let sign = usize::from(value.is_sign_negative());
    out[0] = b'-';
    let t = nonfinite(value.to_bits(), false).as_bytes();
    out[sign..sign + t.len()].copy_from_slice(t);
    (out, sign + t.len())
}

/// `_gcvt`: a count of -1 is NULL (native run 51923981536); that `errno` is
/// `ERANGE` then is known only from Wine's msvcrt.
pub fn gcvt_in(st: impl Runtime, value: f64, digits: i32, buf: u64) -> u64 {
    if buf == 0 {
        return invalid::fail_in(st, 0);
    }
    if digits == -1 {
        errno::set_in(st, ERANGE);
        return 0;
    }
    let (out, n) = gcvt_text(st, value, digits);
    put_text(buf, &out[..n]);
    buf
}

/// As many digits as the buffer has bytes, or more, are `ERANGE` in msvcrt (native
/// run 52106714478, D1418).
pub fn gcvt_s_in<R: Runtime>(st: R, buf: u64, size: u64, value: f64, digits: i32) -> i32 {
    if buf == 0 || size == 0 {
        return invalid::fail_in(st, EINVAL);
    }
    if R::LEGACY && digits >= 0 && digits as u64 >= size {
        ptr::write_u8(buf, 0);
        errno::set_in(st, ERANGE);
        return ERANGE;
    }
    if digits < 0 || digits as u64 >= size {
        return invalid::fail_in(st, EINVAL);
    }
    let (out, n) = gcvt_text(st, value, digits);
    if n as u64 + 1 > size {
        ptr::write_u8(buf, 0);
        invalid::parameter_for(st);
        errno::set_in(st, ERANGE);
        return ERANGE;
    }
    put_text(buf, &out[..n]);
    0
}
