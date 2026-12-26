//! `_ecvt`, `_fcvt`, `_gcvt` and their `_s` forms (D894, D1329, Learn's
//! pages), over `crt::float`'s digits. `_ecvt` and `_fcvt` return the calling
//! runtime's own buffer. An infinity or NaN gives `printf`'s spelling with the
//! point after its first character (inferred). msvcrt's differ
//! ([`Runtime::LEGACY`]): see [`crt::float::legacy_cvt_digits`].

use crt::float::{Rounding, Style};
use guest_common::ptr::{self, GuestPtr};

use crate::errno::{self, EINVAL, ERANGE};
use crate::invalid;
use crate::runtime::Runtime;

/// The digits, their count, the point's position and the sign of `value`.
fn cvt<R: Runtime>(_: R, value: f64, count: i32, fraction: bool) -> ([u8; crt::float::CVT_BUF], usize, i32, bool) {
    let mut out = [0u8; crt::float::CVT_BUF];
    let neg = value.is_sign_negative();
    if R::LEGACY {
        let (n, dec) = crt::float::legacy_cvt_digits(value, count, fraction, &mut out);
        return (out, n, dec, neg);
    }
    if !value.is_finite() {
        let t = crt::float::nonfinite(value.to_bits(), false).as_bytes();
        out[..t.len()].copy_from_slice(t);
        return (out, t.len(), 1, neg);
    }
    let (n, dec) = crt::float::cvt_digits(value, count, fraction, &mut out);
    (out, n, dec, neg)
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

fn ecvt_fcvt_in<R: Runtime>(st: R, value: f64, count: i32, pdec: u64, psign: u64, fraction: bool) -> u64 {
    if pdec == 0 || psign == 0 || (!fraction && count == 0 && !R::LEGACY) {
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

/// The digits of `1#QNAN`.
const LONGEST_SPELLING: usize = 6;

/// `_gcvt`'s text: a sign, then `crt::float::gcvt`'s body or the spelling
/// of an infinity or NaN (inferred), and its length. msvcrt cuts its spelling at
/// `digits` as `printf` does, and has all of it for 0.
fn gcvt_text<R: Runtime>(_: R, value: f64, digits: i32) -> ([u8; crt::float::CVT_BUF], usize) {
    let mut out = [0u8; crt::float::CVT_BUF];
    let mut n = 0;
    if value.is_sign_negative() {
        out[0] = b'-';
        n = 1;
    }
    if !value.is_finite() && R::LEGACY {
        let digits = if digits == 0 { LONGEST_SPELLING } else { digits as usize };
        let style = Style {
            hash: false,
            upper: false,
            three_digit_exponent: true,
            rounding: Rounding::NearestAway,
            digits: crt::float::OLD_DIGITS,
        };
        let body = crt::float::legacy_nonfinite(value.to_bits(), b'g', Some(digits), style);
        let t = body.head();
        out[n..n + t.len()].copy_from_slice(t);
        return (out, n + t.len());
    }
    if !value.is_finite() {
        let t = crt::float::nonfinite(value.to_bits(), false).as_bytes();
        out[n..n + t.len()].copy_from_slice(t);
        return (out, n + t.len());
    }
    let digits = (digits.max(0) as usize).min(crt::float::CVT_BUF - 32);
    let body = crt::float::gcvt(value.abs(), value.is_sign_negative(), digits);
    for &c in body.head().iter().chain(core::iter::repeat_n(&b'0', body.zeros)).chain(body.tail()) {
        if n < out.len() - 1 {
            out[n] = c;
            n += 1;
        }
    }
    (out, n)
}

pub fn gcvt_in<R: Runtime>(st: R, value: f64, digits: i32, buf: u64) -> u64 {
    if buf == 0 {
        return invalid::fail_in(st, 0);
    }
    if R::LEGACY && digits < 0 {
        errno::set_in(st, ERANGE);
        return 0;
    }
    let (out, n) = gcvt_text(st, value, digits);
    put_text(buf, &out[..n]);
    buf
}

pub fn gcvt_s_in(st: impl Runtime, buf: u64, size: u64, value: f64, digits: i32) -> i32 {
    if buf == 0 || size == 0 {
        return invalid::fail_in(st, EINVAL);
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
