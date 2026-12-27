//! `_ecvt`, `_fcvt`, `_gcvt` and their `_s` forms (D894, D1329), over
//! `crt::float`'s digits. `_ecvt` and `_fcvt` return the calling runtime's own
//! buffer.

use crt::float::{CVT_BUF, OLD_DIGITS, cvt_digits, gcvt, gcvt_room, nonfinite};
use guest_common::ptr::GuestPtr;

use crate::errno::{self, EINVAL, ERANGE};
use crate::invalid;
use crate::runtime::Runtime;
use crate::unit::put;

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
fn put_text(buf: GuestPtr<u8>, text: &[u8]) {
    put(buf, text);
    buf.add(text.len()).write(0);
}

/// Where `_ecvt` and `_fcvt` store the position of the point and the sign.
#[derive(Clone, Copy)]
struct Point {
    dec: GuestPtr<i32>,
    sign: GuestPtr<i32>,
}

impl Point {
    /// The program has to give both.
    fn is_missing(self) -> bool {
        self.dec.is_null() || self.sign.is_null()
    }
}

/// Store the digits at `buf`, terminated, and the point and sign.
fn put_cvt(buf: GuestPtr<u8>, digits: &[u8], dec: i32, neg: bool, to: Point) {
    put_text(buf, digits);
    to.dec.write(dec);
    to.sign.write(neg.into());
}

fn ecvt_fcvt_in(st: impl Runtime, value: f64, count: i32, to: Point, fraction: bool) -> GuestPtr<u8> {
    if to.is_missing() {
        return invalid::fail_in(st, GuestPtr::null());
    }
    let (out, n, dec, neg) = cvt(st, value, count, fraction);
    let buf = st.cvt_buf().cast();
    put_cvt(buf, &out[..n], dec, neg, to);
    buf
}

pub fn ecvt_in(st: impl Runtime, value: f64, count: i32, dec: GuestPtr<i32>, sign: GuestPtr<i32>) -> GuestPtr<u8> {
    ecvt_fcvt_in(st, value, count, Point { dec, sign }, false)
}

pub fn fcvt_in(st: impl Runtime, value: f64, count: i32, dec: GuestPtr<i32>, sign: GuestPtr<i32>) -> GuestPtr<u8> {
    ecvt_fcvt_in(st, value, count, Point { dec, sign }, true)
}

fn ecvt_fcvt_s(
    st: impl Runtime,
    buf: GuestPtr<u8>,
    size: usize,
    value: f64,
    count: i32,
    to: Point,
    fraction: bool,
) -> i32 {
    if buf.is_null() || size == 0 || size > isize::MAX as usize || to.is_missing() {
        return invalid::fail_late(st, EINVAL);
    }
    let (out, n, dec, neg) = cvt(st, value, count, fraction);
    if n + 2 > size {
        // There has to be room for a digit that rounding adds (native run C12).
        buf.write(0);
        return invalid::fail_late_with(st, ERANGE, ERANGE);
    }
    put_cvt(buf, &out[..n], dec, neg, to);
    0
}

pub fn ecvt_s_in(
    st: impl Runtime,
    buf: GuestPtr<u8>,
    size: usize,
    value: f64,
    count: i32,
    dec: GuestPtr<i32>,
    sign: GuestPtr<i32>,
) -> i32 {
    ecvt_fcvt_s(st, buf, size, value, count, Point { dec, sign }, false)
}

pub fn fcvt_s_in(
    st: impl Runtime,
    buf: GuestPtr<u8>,
    size: usize,
    value: f64,
    count: i32,
    dec: GuestPtr<i32>,
    sign: GuestPtr<i32>,
) -> i32 {
    ecvt_fcvt_s(st, buf, size, value, count, Point { dec, sign }, true)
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
pub fn gcvt_in(st: impl Runtime, value: f64, digits: i32, buf: GuestPtr<u8>) -> GuestPtr<u8> {
    if buf.is_null() {
        return invalid::fail_in(st, GuestPtr::null());
    }
    if digits == -1 {
        errno::set_in(st, ERANGE);
        return GuestPtr::null();
    }
    let (out, n) = gcvt_text(st, value, digits);
    put_text(buf, &out[..n]);
    buf
}

/// A buffer without room for all the digits is `ERANGE`, also when the text is shorter
/// for want of the zeros at its end (native runs 52106714478, D1418, C11 and C12). The
/// handler finds the old `errno`.
pub fn gcvt_s_in(st: impl Runtime, buf: GuestPtr<u8>, size: usize, value: f64, digits: i32) -> i32 {
    if buf.is_null() || size == 0 || digits < 0 {
        return invalid::fail_late(st, EINVAL);
    }
    let (out, n) = gcvt_text(st, value, digits);
    let room = if value.is_finite() { gcvt_room(value, digits, most(st)) } else { n + 1 };
    if digits as usize >= size || room > size {
        buf.write(0);
        return invalid::fail_late_with(st, ERANGE, ERANGE);
    }
    put_text(buf, &out[..n]);
    0
}
