//! `VariantChangeType`'s scalar conversions (D321, native run r5's
//! variant family): the value rules, number text out, date parts.
//!
//! BSTRs are the caller's: it parses them with the `automation` crate and
//! [`parse_bool`] and formats with [`format`]; interface and array types
//! never reach this module.

use crate::decimal::Dec;
use crate::hr;

/// `VARTYPE` values.
pub mod vt {
    pub const EMPTY: u16 = 0;
    pub const NULL: u16 = 1;
    pub const I2: u16 = 2;
    pub const I4: u16 = 3;
    pub const R4: u16 = 4;
    pub const R8: u16 = 5;
    pub const CY: u16 = 6;
    pub const DATE: u16 = 7;
    pub const BSTR: u16 = 8;
    pub const DISPATCH: u16 = 9;
    pub const ERROR: u16 = 10;
    pub const BOOL: u16 = 11;
    pub const VARIANT: u16 = 12;
    pub const UNKNOWN: u16 = 13;
    pub const DECIMAL: u16 = 14;
    pub const I1: u16 = 16;
    pub const UI1: u16 = 17;
    pub const UI2: u16 = 18;
    pub const UI4: u16 = 19;
    pub const I8: u16 = 20;
    pub const UI8: u16 = 21;
    pub const INT: u16 = 22;
    pub const UINT: u16 = 23;
    pub const RECORD: u16 = 36;
    pub const ARRAY: u16 = 0x2000;
    pub const BYREF: u16 = 0x4000;
    pub const TYPEMASK: u16 = 0x0FFF;
}

/// The size of a scalar type's value, `None` for any other type.
pub fn scalar_size(t: u16) -> Option<usize> {
    Some(match t {
        vt::I1 | vt::UI1 => 1,
        vt::I2 | vt::UI2 | vt::BOOL => 2,
        vt::I4 | vt::UI4 | vt::INT | vt::UINT | vt::R4 | vt::ERROR => 4,
        vt::I8 | vt::UI8 | vt::R8 | vt::CY | vt::DATE => 8,
        _ => return None,
    })
}

/// Types a VARIANT may hold, by themselves (`VariantClear`'s check).
pub fn known(t: u16) -> bool {
    let base = t & vt::TYPEMASK;
    let flags = t & !vt::TYPEMASK;
    if flags & !(vt::ARRAY | vt::BYREF) != 0 {
        return false;
    }
    matches!(base, 0..=14 | 16..=23 | vt::RECORD)
        && !(t & vt::ARRAY != 0 && base == vt::EMPTY)
        && !(t & vt::BYREF != 0 && (base == vt::EMPTY || base == vt::NULL))
}

/// A scalar value.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Val {
    Empty,
    Null,
    /// A signed or unsigned integer of type `t`.
    Int(i128, u16),
    R4(f32),
    R8(f64),
    Date(f64),
    /// Currency: the value times 10,000.
    Cy(i64),
    Dec(Dec),
    Bool(i16),
    Error(u32),
}

impl Val {
    /// The value of type `t` from its little-endian bytes.
    pub fn read(t: u16, b: &[u8; 8]) -> Option<Val> {
        let i64_ = i64::from_le_bytes(*b);
        Some(match t {
            vt::EMPTY => Val::Empty,
            vt::NULL => Val::Null,
            vt::I1 => Val::Int(i128::from(b[0] as i8), t),
            vt::UI1 => Val::Int(i128::from(b[0]), t),
            vt::I2 => Val::Int(i128::from(i16::from_le_bytes([b[0], b[1]])), t),
            vt::UI2 => Val::Int(i128::from(u16::from_le_bytes([b[0], b[1]])), t),
            vt::I4 | vt::INT => Val::Int(i128::from(i32::from_le_bytes([b[0], b[1], b[2], b[3]])), t),
            vt::UI4 | vt::UINT => Val::Int(i128::from(u32::from_le_bytes([b[0], b[1], b[2], b[3]])), t),
            vt::I8 => Val::Int(i128::from(i64_), t),
            vt::UI8 => Val::Int(i128::from(i64_ as u64), t),
            vt::R4 => Val::R4(f32::from_le_bytes([b[0], b[1], b[2], b[3]])),
            vt::R8 => Val::R8(f64::from_bits(i64_ as u64)),
            vt::DATE => Val::Date(f64::from_bits(i64_ as u64)),
            vt::CY => Val::Cy(i64_),
            vt::BOOL => Val::Bool(i16::from_le_bytes([b[0], b[1]])),
            vt::ERROR => Val::Error(u32::from_le_bytes([b[0], b[1], b[2], b[3]])),
            _ => return None,
        })
    }

    pub fn vartype(&self) -> u16 {
        match *self {
            Val::Empty => vt::EMPTY,
            Val::Null => vt::NULL,
            Val::Int(_, t) => t,
            Val::R4(_) => vt::R4,
            Val::R8(_) => vt::R8,
            Val::Date(_) => vt::DATE,
            Val::Cy(_) => vt::CY,
            Val::Dec(_) => vt::DECIMAL,
            Val::Bool(_) => vt::BOOL,
            Val::Error(_) => vt::ERROR,
        }
    }

    /// The 8 bytes of the VARIANT's value field (unused bytes 0). A DECIMAL
    /// is not there: it covers the 16 bytes from `vt` on.
    pub fn bytes(&self) -> [u8; 8] {
        match *self {
            Val::Empty | Val::Null | Val::Dec(_) => [0; 8],
            Val::Int(v, t) => {
                let n = scalar_size(t).unwrap_or(8);
                let mut b = [0u8; 8];
                b[..n].copy_from_slice(&(v as i64).to_le_bytes()[..n]);
                b
            }
            Val::R4(f) => {
                let mut b = [0u8; 8];
                b[..4].copy_from_slice(&f.to_le_bytes()); // byte-offset: a VARIANT arm in its union's low bytes
                b
            }
            Val::R8(f) | Val::Date(f) => f.to_le_bytes(),
            Val::Cy(c) => c.to_le_bytes(),
            Val::Bool(v) => {
                let mut b = [0u8; 8];
                b[..2].copy_from_slice(&v.to_le_bytes()); // byte-offset: a VARIANT arm in its union's low bytes
                b
            }
            Val::Error(e) => {
                let mut b = [0u8; 8];
                b[..4].copy_from_slice(&e.to_le_bytes()); // byte-offset: a VARIANT arm in its union's low bytes
                b
            }
        }
    }
}

/// The least and the largest value of an integer type.
pub fn int_range(t: u16) -> Option<(i128, i128)> {
    Some(match t {
        vt::I1 => (-128, 127),
        vt::UI1 => (0, 255),
        vt::I2 => (-32768, 32767),
        vt::UI2 => (0, 65535),
        vt::I4 | vt::INT => (i128::from(i32::MIN), i128::from(i32::MAX)),
        vt::UI4 | vt::UINT => (0, i128::from(u32::MAX)),
        vt::I8 => (i128::from(i64::MIN), i128::from(i64::MAX)),
        vt::UI8 => (0, i128::from(u64::MAX)),
        _ => return None,
    })
}

/// Round half to even (2.5 to 2, 3.5 to 4, -2.5 to -2, run r5); `None`
/// for a NaN or a value no `i128` holds.
pub fn round_even(x: f64) -> Option<i128> {
    if x.is_nan() || x.abs() >= 1.6e38 {
        return None;
    }
    let t = x as i128; // toward zero
    let frac = x - t as f64;
    let half = 0.5;
    let r = if frac > half || (frac == half && t % 2 != 0) {
        t + 1
    } else if frac < -half || (frac == -half && t % 2 != 0) {
        t - 1
    } else {
        t
    };
    Some(r)
}

/// Integer division of a currency value by 10,000, rounding half to even.
fn cy_round(c: i64) -> i128 {
    let c = i128::from(c);
    let q = c / 10_000;
    let r = c % 10_000;
    if r.abs() > 5000 || (r.abs() == 5000 && q % 2 != 0) { q + r.signum() } else { q }
}

/// DATE's range: 1 January 100 to 31 December 9999. The first day's times
/// count on from it, away from zero.
pub const DATE_MIN: f64 = -657_434.0;
pub const DATE_MAX: f64 = 2_958_466.0;

/// Whether a DATE is in its range.
pub fn in_range(d: f64) -> bool {
    d > DATE_MIN - 1.0 && d < DATE_MAX
}

fn date_ok(d: f64) -> Result<f64, u32> {
    if in_range(d) { Ok(d) } else { Err(hr::DISP_E_OVERFLOW) }
}

/// The largest currency value, 922,337,203,685,477.5807, as an f64.
const CY_LIMIT: f64 = 922_337_203_685_477.6;

/// Convert a scalar to type `to` (not BSTR: the caller formats).
pub fn convert(src: Val, to: u16) -> Result<Val, u32> {
    use Val::*;
    match (src, to) {
        (Error(e), vt::ERROR) => return Ok(Error(e)),
        (Error(_), _) | (_, vt::ERROR) => return Err(hr::DISP_E_TYPEMISMATCH),
        (_, vt::NULL) => return Ok(Null),
        (Null, _) => return Err(hr::DISP_E_TYPEMISMATCH),
        (_, vt::EMPTY) => return Ok(Empty),
        _ => {}
    }
    // As a number: integer, real, currency, or decimal.
    enum N {
        I(i128),
        F(f64),
        C(i64),
        D(crate::decimal::Dec),
    }
    let n = match src {
        Empty => N::I(0),
        Int(v, _) => N::I(v),
        Bool(b) => N::I(i128::from(b)),
        R4(f) => N::F(f64::from(f)),
        R8(f) | Date(f) => N::F(f),
        Cy(c) => N::C(c),
        Dec(d) => N::D(d),
        Null | Error(_) => return Err(hr::DISP_E_TYPEMISMATCH),
    };
    if let Some((lo, hi)) = int_range(to) {
        let v = match (&src, n) {
            // I4 and UI4 hold the same 32 bits (run r5: -1 is 0xFFFFFFFF,
            // 0xFFFFFFFF is -1).
            (Int(v, from), _)
                if matches!(
                    (*from, to),
                    (vt::I4 | vt::INT, vt::UI4 | vt::UINT) | (vt::UI4 | vt::UINT, vt::I4 | vt::INT)
                ) =>
            {
                let bits = *v as u32;
                if to == vt::I4 || to == vt::INT { i128::from(bits as i32) } else { i128::from(bits) }
            }
            // TRUE is all ones in an unsigned type (run r5: 0xFF as UI1).
            (Bool(b), _) => {
                let w = i128::from(*b);
                if lo == 0 { w & hi } else { w }
            }
            (_, N::I(v)) => v,
            (_, N::F(f)) => round_even(f).ok_or(hr::DISP_E_OVERFLOW)?,
            (_, N::C(c)) => cy_round(c),
            // Without a scale the sign is not looked at (native run r2,
            // `m11_b_p15_convert`: -1 is 1, and -1.5 an overflow).
            (_, N::D(d)) if to == vt::UI8 && d.scale == 0 => d.mant as i128,
            (_, N::D(d)) => d.to_int(),
        };
        return if v < lo || v > hi { Err(hr::DISP_E_OVERFLOW) } else { Ok(Int(v, to)) };
    }
    let as_f = |n: &N| match *n {
        N::I(v) => v as f64,
        N::F(f) => f,
        N::C(c) => c as f64 / 10_000.0,
        N::D(d) => d.to_f64(),
    };
    match to {
        vt::R8 => Ok(R8(as_f(&n))),
        vt::R4 => {
            let f = as_f(&n);
            if f.is_finite() && f.abs() > f64::from(f32::MAX) { Err(hr::DISP_E_OVERFLOW) } else { Ok(R4(f as f32)) }
        }
        vt::DATE => Ok(Date(date_ok(as_f(&n))?)),
        vt::BOOL => Ok(Bool(match n {
            N::I(v) => -i16::from(v != 0),
            N::F(f) => -i16::from(f != 0.0),
            N::C(c) => -i16::from(c != 0),
            N::D(d) => -i16::from(!d.is_zero()),
        })),
        vt::CY => match n {
            N::C(c) => Ok(Cy(c)),
            N::D(d) => d.to_cy().map(Cy),
            N::I(v) => {
                let c = v.checked_mul(10_000).ok_or(hr::DISP_E_OVERFLOW)?;
                i64::try_from(c).map(Cy).map_err(|_| hr::DISP_E_OVERFLOW)
            }
            N::F(f) => {
                if f.is_nan() || f.abs() > CY_LIMIT {
                    return Err(hr::DISP_E_OVERFLOW);
                }
                let c = round_even(f * 10_000.0).ok_or(hr::DISP_E_OVERFLOW)?;
                i64::try_from(c).map(Cy).map_err(|_| hr::DISP_E_OVERFLOW)
            }
        },
        // A float has 7 digits, a double 15 (inferred from .NET's
        // `Decimal(Single)` and `Decimal(Double)`).
        vt::DECIMAL => match n {
            N::D(d) => Ok(Dec(d)),
            N::C(c) => Ok(Dec(crate::decimal::Dec::from_cy(c))),
            N::I(v) => crate::decimal::Dec::from_int(v).map(Dec).ok_or(hr::DISP_E_OVERFLOW),
            N::F(f) => crate::decimal::Dec::from_f64(f, if matches!(src, R4(_)) { 7 } else { 15 }).map(Dec),
        },
        _ => Err(hr::DISP_E_BADVARTYPE),
    }
}

// ------------------------------------------------------------ text in

/// The separators of a locale.
#[derive(Clone, Copy, Debug)]
pub struct Locale {
    pub decimal: u16,
}

pub const EN_US: Locale = Locale { decimal: b'.' as u16 };

/// The spaces allowed around a number, a date or a word.
pub fn is_space(c: u16) -> bool {
    matches!(c, 0x20 | 0x09 | 0x0A | 0x0B | 0x0C | 0x0D | 0xA0)
}

/// `True` or `False` in any case, `#TRUE#` or `#FALSE#` as they are, with
/// spaces around ([MS-VBAL] 5.5.1.2.4).
pub fn parse_bool(s: &[u16]) -> Option<bool> {
    let mut a = 0;
    let mut b = s.len();
    while a < b && is_space(s[a]) {
        a += 1;
    }
    while b > a && is_space(s[b - 1]) {
        b -= 1;
    }
    let t = &s[a..b];
    let is = |w: &str| {
        t.len() == w.len() && t.iter().zip(w.bytes()).all(|(&c, b)| c < 128 && (c as u8).eq_ignore_ascii_case(&b))
    };
    let exactly = |w: &str| t.iter().copied().eq(w.bytes().map(u16::from));
    if is("True") || exactly("#TRUE#") {
        Some(true)
    } else if is("False") || exactly("#FALSE#") {
        Some(false)
    } else {
        None
    }
}

// ------------------------------------------------------------ text out

/// Up to 64 units of text.
#[derive(Clone, Copy, Debug)]
pub struct Text {
    pub units: [u16; 64],
    pub len: usize,
}

impl Text {
    pub fn new() -> Text {
        Text { units: [0; 64], len: 0 }
    }
    fn push(&mut self, c: u8) {
        if self.len < 64 {
            self.units[self.len] = u16::from(c);
            self.len += 1;
        }
    }
    fn push_str(&mut self, s: &str) {
        for b in s.bytes() {
            self.push(b);
        }
    }
    pub fn as_slice(&self) -> &[u16] {
        &self.units[..self.len]
    }
}

impl Default for Text {
    fn default() -> Self {
        Self::new()
    }
}

struct Ascii {
    b: [u8; 64],
    n: usize,
}

impl core::fmt::Write for Ascii {
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        for &c in s.as_bytes() {
            if self.n >= self.b.len() {
                return Err(core::fmt::Error);
            }
            self.b[self.n] = c;
            self.n += 1;
        }
        Ok(())
    }
}

/// A floating-point number with at most `digits` significant digits
/// ([MS-VBAL] 5.5.1.2.4): plain while its first digit is within `digits`
/// places of the point, else with an exponent (`1E+20`, run r5). Where a
/// small number turns to the exponent is inferred: the specification asks
/// for the plain form and "a maximum of 15" digits.
fn general(x: f64, digits: usize, loc: Locale, out: &mut Text) {
    use core::fmt::Write;
    if x == 0.0 {
        out.push(b'0');
        return;
    }
    if !x.is_finite() {
        // The sign of minus infinity is inferred: the specification prints
        // both infinities alike.
        out.push_str(if x.is_nan() { "-1.#IND" } else { ["1.#INF", "-1.#INF"][usize::from(x < 0.0)] });
        return;
    }
    let mut a = Ascii { b: [0; 64], n: 0 };
    let _ = write!(a, "{:.*e}", digits - 1, x);
    let s = core::str::from_utf8(&a.b[..a.n]).unwrap_or("0e0");
    let (mant, exp) = s.split_once('e').unwrap_or((s, "0"));
    let exp: i32 = exp.parse().unwrap_or(0);
    let neg = mant.starts_with('-');
    let m: &str = mant.trim_start_matches('-');
    // The significant digits, trailing zeros dropped.
    let mut ds = [0u8; 40];
    let mut nd = 0;
    for b in m.bytes().filter(u8::is_ascii_digit) {
        if nd < ds.len() {
            ds[nd] = b;
            nd += 1;
        }
    }
    while nd > 1 && ds[nd - 1] == b'0' {
        nd -= 1;
    }
    if neg {
        out.push(b'-');
    }
    let dec = loc.decimal as u8;
    if exp.unsigned_abs() as usize >= digits {
        out.push(ds[0]);
        if nd > 1 {
            out.push(dec);
            for &d in &ds[1..nd] {
                out.push(d);
            }
        }
        out.push(b'E');
        out.push(if exp < 0 { b'-' } else { b'+' });
        let e = exp.unsigned_abs();
        if e < 10 {
            out.push(b'0');
        }
        let mut t = Text::new();
        let mut e2 = e;
        loop {
            t.push(b'0' + (e2 % 10) as u8);
            e2 /= 10;
            if e2 == 0 {
                break;
            }
        }
        for k in (0..t.len).rev() {
            out.push(t.units[k] as u8);
        }
    } else if exp < 0 {
        out.push(b'0');
        out.push(dec);
        for _ in 0..(-exp - 1) {
            out.push(b'0');
        }
        for &d in &ds[..nd] {
            out.push(d);
        }
    } else {
        let int_digits = exp as usize + 1;
        for &d in ds.iter().take(nd.min(int_digits)) {
            out.push(d);
        }
        for _ in nd..int_digits {
            out.push(b'0');
        }
        if nd > int_digits {
            out.push(dec);
            for &d in &ds[int_digits..nd] {
                out.push(d);
            }
        }
    }
}

fn integer(v: i128, out: &mut Text) {
    if v < 0 {
        out.push(b'-');
    }
    let mut u = v.unsigned_abs();
    let mut t = [0u8; 48];
    let mut n = 0;
    loop {
        t[n] = b'0' + (u % 10) as u8;
        n += 1;
        u /= 10;
        if u == 0 {
            break;
        }
    }
    for k in (0..n).rev() {
        out.push(t[k]);
    }
}

/// A fixed-point value with all its digits but the zeros at the end of its
/// fraction.
fn fixed(d: Dec, loc: Locale, out: &mut Text) {
    let d = d.trimmed();
    if d.neg && !d.is_zero() {
        out.push(b'-');
    }
    let unit = 10u128.pow(u32::from(d.scale));
    integer((d.mant / unit) as i128, out);
    if d.scale > 0 {
        out.push(loc.decimal as u8);
        let mut rest = d.mant % unit;
        for place in (0..d.scale).rev() {
            let unit = 10u128.pow(u32::from(place));
            out.push(b'0' + (rest / unit) as u8);
            rest %= unit;
        }
    }
}

/// A scalar as `VariantChangeType` writes it into a BSTR; `None` for DATE
/// (the caller formats dates), ERROR, NULL. `alpha_bool` is
/// `VARIANT_ALPHABOOL`.
pub fn format(v: Val, loc: Locale, alpha_bool: bool) -> Option<Text> {
    let mut t = Text::new();
    match v {
        Val::Empty => {}
        Val::Int(i, _) => integer(i, &mut t),
        Val::R8(f) => general(f, 15, loc, &mut t),
        Val::R4(f) => general(f64::from(f), 7, loc, &mut t),
        Val::Cy(c) => fixed(Dec::from_cy(c), loc, &mut t),
        Val::Dec(d) => fixed(d, loc, &mut t),
        Val::Bool(b) => {
            if alpha_bool {
                t.push_str(if b != 0 { "True" } else { "False" });
            } else {
                integer(if b != 0 { -1 } else { 0 }, &mut t);
            }
        }
        Val::Date(_) | Val::Error(_) | Val::Null => return None,
    }
    Some(t)
}

// ------------------------------------------------------------ dates

/// A DATE's calendar parts; `has_date`/`has_time` say what Windows prints
/// (day 0 prints only its time, a whole day only its date).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DateParts {
    pub year: u16,
    pub month: u16,
    pub day: u16,
    pub hour: u16,
    pub minute: u16,
    pub second: u16,
    pub day_of_week: u16,
    pub has_date: bool,
    pub has_time: bool,
}

/// Split a DATE (days since 30 December 1899; the fraction is the time of
/// day whatever the sign) into its parts, to the nearest second. That of the
/// last day there is, 31 December 9999, is not rounded up (native run r2,
/// `m11_b_p15_dates`: 23:58:33.6 is 23:58:33).
pub fn date_parts(d: f64) -> Option<DateParts> {
    if !in_range(d) {
        return None;
    }
    let whole = d as i64; // toward zero
    let time = (d - whole as f64).abs() * 86_400.0;
    let mut secs = if d < DATE_MAX - 1.0 { round_even(time)? as i64 } else { time as i64 };
    let mut day = whole;
    if secs >= 86_400 {
        // The time of day counts forward before 1899 too.
        secs -= 86_400;
        day += 1;
    }
    if day >= DATE_MAX as i64 {
        return None;
    }
    // Civil date from days since 1899-12-30 (Howard Hinnant's algorithm).
    // 30 December 1899 is 25,569 days before 1 January 1970, which is
    // day 719,468 of the algorithm's era count (from 1 March 0000).
    let z = day - 25_569 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let dd = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    // 1 January 1970 was a Thursday (4); Sunday is 0.
    let dow = (day - 25_569 + 4).rem_euclid(7);
    Some(DateParts {
        year: y as u16,
        month: m as u16,
        day: dd as u16,
        hour: (secs / 3600) as u16,
        minute: (secs / 60 % 60) as u16,
        second: (secs % 60) as u16,
        day_of_week: dow as u16,
        has_date: day != 0,
        has_time: secs != 0,
    })
}
