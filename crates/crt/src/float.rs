//! Floating-point conversions of the printf engine (D106).
//!
//! Decimal digits come from `core::fmt`, which produces the exact decimal
//! value of a double at any precision and rounds ties to even. That is
//! UCRT's rounding with `STANDARD_ROUNDING` under the default MXCSR mode,
//! and the fast path here. For the other rules (legacy ties away from
//! zero, directed MXCSR modes) the exact expansion is taken from
//! `core::fmt` and rounded by [`Digits::round`].
//!
//! A conversion produces a [`Body`]: the text after the sign and before
//! any padding, split so that huge precisions (`%.5000f`) need no huge
//! buffer: `head`, then `zeros` zero digits, then `tail` (the exponent).

use core::fmt::Write;

/// How a value is rounded to the digits a conversion keeps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rounding {
    /// IEEE 754 round to nearest, ties to even.
    NearestEven,
    /// To nearest, ties away from zero: UCRT without `STANDARD_ROUNDING`.
    NearestAway,
    /// Toward +infinity.
    Up,
    /// Toward -infinity.
    Down,
    /// Toward zero.
    TowardZero,
}

impl Rounding {
    /// The rounding of MXCSR's RC field (bits 13 and 14).
    pub fn from_mxcsr(mxcsr: u32) -> Rounding {
        match (mxcsr >> 13) & 3 {
            0 => Rounding::NearestEven,
            1 => Rounding::Down,
            2 => Rounding::Up,
            _ => Rounding::TowardZero,
        }
    }

    /// The rule on the magnitude of a value with sign `neg`.
    fn on_magnitude(self, neg: bool) -> Mag {
        match self {
            Rounding::NearestEven => Mag::Even,
            Rounding::NearestAway => Mag::Away,
            Rounding::TowardZero => Mag::Trunc,
            Rounding::Up if neg => Mag::Trunc,
            Rounding::Up => Mag::Ceil,
            Rounding::Down if neg => Mag::Ceil,
            Rounding::Down => Mag::Trunc,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mag {
    Even,
    Away,
    Ceil,
    Trunc,
}

/// Fraction digits a fixed conversion asks `core` for. The exact value of
/// a double has no non-zero digit past the 1,074th, so the rest are zeros.
const FRAC_CAP: usize = 1100;
/// Significant digits asked for in the exponent form. The exact value of
/// a double has at most 767.
const SIG_CAP: usize = 780;
/// Integer digits of the largest double (309), a point, the fraction.
const HEAD: usize = 310 + 1 + FRAC_CAP + 8;

/// Decimal digits with a decimal point: the value is `d[..point]`, a
/// point, `d[point..]`. `point` may be negative (leading zeros implied) or
/// past the end (trailing zeros implied).
struct Digits {
    d: [u8; HEAD],
    len: usize,
    point: i32,
}

/// Digits and their point, borrowed: a [`Digits`] or the integer path's
/// few digits.
#[derive(Clone, Copy)]
struct View<'a> {
    d: &'a [u8],
    point: i32,
}

impl View<'_> {
    /// Digit at index `i` of the infinite expansion.
    fn at(&self, i: i32) -> u8 {
        if i >= 0 && (i as usize) < self.d.len() { self.d[i as usize] } else { b'0' }
    }
}

/// The integer path's digits (at most 20: below 2^64).
struct Small {
    d: [u8; 20],
    len: usize,
    point: i32,
}

impl Small {
    fn view(&self) -> View<'_> {
        View { d: &self.d[..self.len], point: self.point }
    }
}

struct Buf<'a> {
    b: &'a mut [u8],
    n: usize,
}

impl Write for Buf<'_> {
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        let s = s.as_bytes();
        let dst = self.b.get_mut(self.n..self.n + s.len()).ok_or(core::fmt::Error)?;
        dst.copy_from_slice(s);
        self.n += s.len();
        Ok(())
    }
}

impl Digits {
    fn new() -> Digits {
        Digits { d: [b'0'; HEAD], len: 0, point: 0 }
    }

    /// `x` (finite, non-negative) with `prec` fraction digits, rounded to
    /// nearest even, in integer arithmetic: `x * 10^prec` is computed
    /// exactly as `m * 10^prec / 2^k` and rounded on its exact remainder.
    /// `None` when that does not fit (huge or tiny values, `prec` past 19,
    /// or a result of 2^64 or more); [`Digits::fixed_even`] covers those.
    fn fixed_even_small(x: f64, prec: usize) -> Option<Small> {
        const POW10: [u64; 20] = {
            let mut p = [1u64; 20];
            let mut i = 1;
            while i < 20 {
                p[i] = p[i - 1] * 10;
                i += 1;
            }
            p
        };
        let scale = u128::from(*POW10.get(prec)?);
        let bits = x.to_bits();
        let field = ((bits >> 52) & 0x7ff) as i32;
        let frac = bits & ((1u64 << 52) - 1);
        let (m, e) = if field == 0 { (frac, -1074) } else { (frac | (1u64 << 52), field - 1075) };
        let q = if e >= 0 {
            // An integer: m * 2^e * 10^prec, exact if it fits.
            if e > 11 {
                return None;
            }
            u128::from(m << e).checked_mul(scale)?
        } else {
            let k = -e as u32;
            if k > 127 {
                return None;
            }
            // m < 2^53 and 10^prec < 2^64: the product fits in 117 bits.
            let n = u128::from(m) * scale;
            let q = n >> k;
            let rem = n & ((1u128 << k) - 1);
            let half = 1u128 << (k - 1);
            if rem > half || (rem == half && q & 1 == 1) { q + 1 } else { q }
        };
        let mut v = u64::try_from(q).ok()?;
        let mut tmp = [0u8; 20];
        let mut n = 0;
        loop {
            tmp[n] = b'0' + (v % 10) as u8;
            v /= 10;
            n += 1;
            if v == 0 {
                break;
            }
        }
        let mut out = Small { d: [0; 20], len: n, point: n as i32 - prec as i32 };
        for (i, &c) in tmp[..n].iter().rev().enumerate() {
            out.d[i] = c;
        }
        Some(out)
    }

    /// `x` (finite, non-negative) with `prec` fraction digits, rounded to
    /// nearest even by `core`, for any value and precision.
    fn fixed_even_core(x: f64, prec: usize) -> Digits {
        let mut raw = [0u8; HEAD];
        let mut b = Buf { b: &mut raw, n: 0 };
        let _ = write!(b, "{:.*}", prec.min(FRAC_CAP), x);
        let n = b.n;
        let mut out = Digits::new();
        let mut point = None;
        for &c in &raw[..n] {
            if c == b'.' {
                point = Some(out.len as i32);
            } else {
                out.d[out.len] = c;
                out.len += 1;
            }
        }
        out.point = point.unwrap_or(out.len as i32);
        out
    }

    /// `x` (finite, non-negative) with `sig` significant digits (at least
    /// one), rounded to nearest even by `core`. The first digit is not
    /// zero unless `x` is zero.
    fn sci_even(x: f64, sig: usize) -> Digits {
        let mut raw = [0u8; SIG_CAP + 16];
        let mut b = Buf { b: &mut raw, n: 0 };
        let _ = write!(b, "{:.*e}", sig.clamp(1, SIG_CAP) - 1, x);
        let n = b.n;
        let mut out = Digits::new();
        // One digit, and a point before the others if there are any.
        let i = raw[..n].iter().rposition(|&c| c == b'e').unwrap_or(n);
        out.d[0] = raw[0];
        out.len = 1;
        if i > 2 {
            out.len = i - 1;
            out.d[1..i - 1].copy_from_slice(&raw[2..i]);
        }
        let mut exp: i32 = 0;
        let mut neg = false;
        for &c in &raw[i + 1..n] {
            if c == b'-' {
                neg = true;
            } else {
                exp = exp * 10 + i32::from(c - b'0');
            }
        }
        out.point = if neg { -exp } else { exp } + 1;
        out
    }

    /// The exact decimal value of `x` (finite, non-negative), without
    /// trailing zeros.
    fn exact(x: f64) -> Digits {
        let mut out = Digits::sci_even(x, SIG_CAP);
        out.len = out.d[..out.len].iter().rposition(|&c| c != b'0').map_or(1, |last| last + 1);
        out
    }

    fn is_zero(&self) -> bool {
        self.d[..self.len].iter().all(|&c| c == b'0')
    }

    /// Keep the digits before index `keep` (which may be zero or negative:
    /// a position left of the first digit) and round by `rule`. The result
    /// has its last kept digit at index `keep - 1` of the old digits.
    fn round(&mut self, keep: i32, rule: Mag) {
        if keep >= self.len as i32 {
            return;
        }
        let (first, rest_from) = if keep >= 0 { (self.d[keep as usize] - b'0', keep as usize + 1) } else { (0, 0) };
        let rest = self.d[rest_from..self.len].iter().any(|&c| c != b'0');
        let odd = keep > 0 && (self.d[keep as usize - 1] - b'0') % 2 == 1;
        let up = match rule {
            Mag::Trunc => false,
            Mag::Ceil => first != 0 || rest,
            Mag::Away => first >= 5,
            Mag::Even => first > 5 || (first == 5 && (rest || odd)),
        };
        if keep <= 0 {
            self.point -= keep - 1;
            self.d[0] = if up { b'1' } else { b'0' };
            self.len = 1;
            return;
        }
        self.len = keep as usize;
        if !up {
            return;
        }
        let mut i = self.len;
        while i > 0 {
            i -= 1;
            if self.d[i] == b'9' {
                self.d[i] = b'0';
            } else {
                self.d[i] += 1;
                return;
            }
        }
        // 9…9 became 10…0: the same digits stand for ten times as much.
        self.d[0] = b'1';
        self.point += 1;
    }

    /// Digit at index `i` of the infinite expansion.
    fn at(&self, i: i32) -> u8 {
        self.view().at(i)
    }

    fn view(&self) -> View<'_> {
        View { d: &self.d[..self.len], point: self.point }
    }
}

/// The text of a conversion between the sign and any padding.
#[derive(Debug)]
pub struct Body {
    head: [u8; HEAD],
    head_len: usize,
    /// Zero digits after `head`.
    pub zeros: usize,
    tail: [u8; 8],
    tail_len: usize,
}

impl Body {
    fn new() -> Body {
        Body { head: [0; HEAD], head_len: 0, zeros: 0, tail: [0; 8], tail_len: 0 }
    }

    fn push(&mut self, c: u8) {
        self.head[self.head_len] = c;
        self.head_len += 1;
    }

    /// `n` more fraction digits: in `head` while it has room, then counted.
    fn push_zeros(&mut self, n: usize) {
        self.zeros += n;
    }

    pub fn head(&self) -> &[u8] {
        &self.head[..self.head_len]
    }

    pub fn tail(&self) -> &[u8] {
        &self.tail[..self.tail_len]
    }

    pub fn len(&self) -> usize {
        self.head_len + self.zeros + self.tail_len
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    fn set_exponent(&mut self, marker: u8, exp: i32, min_digits: usize) {
        let mut t = [0u8; 8];
        let mut n = 0;
        t[n] = marker;
        n += 1;
        t[n] = if exp < 0 { b'-' } else { b'+' };
        n += 1;
        let mut digits = [0u8; 5];
        let mut k = 0;
        let mut v = exp.unsigned_abs();
        while v > 0 || k < min_digits {
            digits[k] = b'0' + (v % 10) as u8;
            v /= 10;
            k += 1;
        }
        while k > 0 {
            k -= 1;
            t[n] = digits[k];
            n += 1;
        }
        self.tail = t;
        self.tail_len = n;
    }

    /// Drop trailing zeros of the fraction, and the point if nothing is
    /// left after it (`%g` without `#`).
    fn strip_fraction_zeros(&mut self) {
        if !self.head().contains(&b'.') {
            return;
        }
        self.zeros = 0;
        while self.head_len > 0 && self.head[self.head_len - 1] == b'0' {
            self.head_len -= 1;
        }
        if self.head_len > 0 && self.head[self.head_len - 1] == b'.' {
            self.head_len -= 1;
        }
    }
}

/// Fixed layout of `digits` with `prec` fraction digits.
fn layout_fixed(digits: View<'_>, prec: usize, hash: bool) -> Body {
    let mut body = Body::new();
    if digits.point <= 0 {
        body.push(b'0');
    } else {
        for i in 0..digits.point {
            body.push(digits.at(i));
        }
    }
    if prec > 0 || hash {
        body.push(b'.');
    }
    // Digits past the expansion are zeros, counted rather than stored.
    let last = digits.d.len() as i32;
    let mut i = 0;
    while i < prec {
        let idx = digits.point + i as i32;
        if idx >= last || body.head_len == HEAD {
            body.push_zeros(prec - i);
            break;
        }
        body.push(digits.at(idx));
        i += 1;
    }
    body
}

/// Exponent layout of normalized `digits` with `prec` fraction digits.
fn layout_exp(digits: &Digits, prec: usize, hash: bool, marker: u8, min_exp: usize) -> Body {
    let mut body = Body::new();
    let zero = digits.is_zero();
    body.push(digits.at(0));
    if prec > 0 || hash {
        body.push(b'.');
    }
    let mut i = 0;
    while i < prec {
        let idx = 1 + i as i32;
        if idx >= digits.len as i32 || body.head_len == HEAD {
            body.push_zeros(prec - i);
            break;
        }
        body.push(digits.at(idx));
        i += 1;
    }
    body.set_exponent(marker, if zero { 0 } else { digits.point - 1 }, min_exp);
    body
}

/// Options shared by the decimal conversions.
#[derive(Clone, Copy, Debug)]
pub struct Style {
    /// `#`: keep the point (and, for `%g`, trailing zeros).
    pub hash: bool,
    /// `%E`, `%G`, `%A`.
    pub upper: bool,
    /// Exponents with at least three digits (`LEGACY_THREE_DIGIT_EXPONENTS`).
    pub three_digit_exponent: bool,
    pub rounding: Rounding,
    /// The most significant digits a decimal conversion makes; zeros follow.
    pub digits: usize,
}

/// [`Style::digits`] of the C runtimes before Visual Studio 2015 (D1328).
/// Learn ("Visual C++ change history 2003 - 2015") says that they made "only
/// a limited number of digits, then would fill the remaining decimal places
/// with zero", and shows 2^80 as 1208925819614629200000000: 17 digits, the
/// last one rounded.
pub const OLD_DIGITS: usize = 17;

impl Style {
    fn min_exp(&self) -> usize {
        if self.three_digit_exponent { 3 } else { 2 }
    }

    fn marker(&self, lower: u8) -> u8 {
        if self.upper { lower.to_ascii_uppercase() } else { lower }
    }
}

/// `x` rounded to `sig` significant digits as `style` says.
fn significant(x: f64, neg: bool, sig: usize, style: Style) -> Digits {
    let rounding = style.rounding;
    if rounding == Rounding::NearestEven && style.digits == usize::MAX {
        return Digits::sci_even(x, sig);
    }
    let mut d = made(x, neg, style);
    if !d.is_zero() {
        d.round(sig as i32, rounding.on_magnitude(neg));
    }
    d
}

/// The digits a decimal conversion rounds: all of them, or the first [`Style::digits`], the
/// last one rounded. msvcrt so rounds twice (native run C24).
fn made(x: f64, neg: bool, style: Style) -> Digits {
    let mut d = Digits::exact(x);
    if style.digits != usize::MAX && !d.is_zero() {
        d.round(style.digits as i32, style.rounding.on_magnitude(neg));
    }
    d
}

/// `%f` of the magnitude `x` (finite), whose sign is `neg`.
pub fn fixed(x: f64, neg: bool, prec: usize, style: Style) -> Body {
    if style.rounding == Rounding::NearestEven
        && style.digits == usize::MAX
        && let Some(d) = Digits::fixed_even_small(x, prec)
    {
        return layout_fixed(d.view(), prec, style.hash);
    }
    let digits = if style.rounding == Rounding::NearestEven && style.digits == usize::MAX {
        Digits::fixed_even_core(x, prec)
    } else {
        let mut d = made(x, neg, style);
        let most = style.digits.min(i32::MAX as usize) as i64;
        let keep = (d.point as i64 + prec as i64).min(most) as i32;
        d.round(keep, style.rounding.on_magnitude(neg));
        d
    };
    layout_fixed(digits.view(), prec, style.hash)
}

/// `%e` of the magnitude `x` (finite), whose sign is `neg`.
pub fn exp(x: f64, neg: bool, prec: usize, style: Style) -> Body {
    let digits = significant(x, neg, prec.saturating_add(1).min(style.digits), style);
    layout_exp(&digits, prec, style.hash, style.marker(b'e'), style.min_exp())
}

/// `%g` of the magnitude `x` (finite), whose sign is `neg`: `%e` or `%f`
/// as C chooses, with trailing zeros removed unless `#`.
pub fn general(x: f64, neg: bool, prec: usize, style: Style) -> Body {
    let p = prec.max(1);
    let digits = significant(x, neg, p.min(style.digits), style);
    let x_exp = if digits.is_zero() { 0 } else { digits.point as i64 - 1 };
    let mut body = if (p as i64) > x_exp && x_exp >= -4 {
        // The digits are already rounded at the place this precision ends.
        layout_fixed(digits.view(), (p as i64 - 1 - x_exp) as usize, style.hash)
    } else {
        layout_exp(&digits, p - 1, style.hash, style.marker(b'e'), style.min_exp())
    };
    if !style.hash {
        body.strip_fraction_zeros();
    }
    body
}

/// `%a` of the magnitude with bits `bits` (finite, sign ignored), without
/// the `0x` prefix. Without a precision all 13 hexadecimal digits are
/// written; with one, the mantissa is rounded to nearest even.
pub fn hex(bits: u64, prec: Option<usize>, style: Style) -> Body {
    hex_rounded(bits, prec, style, |rem, half, odd| rem > half || (rem == half && odd))
}

/// msvcrt's [`hex`] rounds up from a first dropped digit of 9 on: `%.0a` of 1.5 is
/// `0x1p+0` (native run r1, 51923981536) and so are other 8s cut (C24).
pub fn old_hex(bits: u64, prec: Option<usize>, style: Style) -> Body {
    hex_rounded(bits, prec, style, |rem, half, _| rem / (half / 8) >= 9)
}

/// [`hex`], where `up` says of the digits dropped, half of the last kept one and whether
/// that is odd if it is rounded up.
fn hex_rounded(bits: u64, prec: Option<usize>, style: Style, up: impl Fn(u64, u64, bool) -> bool) -> Body {
    let digits_of = if style.upper { b"0123456789ABCDEF" } else { b"0123456789abcdef" };
    let biased = ((bits >> 52) & 0x7ff) as i32;
    let mut mant = bits & ((1u64 << 52) - 1);
    let mut lead: u64 = if biased == 0 { 0 } else { 1 };
    let exp = if biased == 0 { if mant == 0 { 0 } else { -1022 } } else { biased - 1023 };
    let prec_digits = prec.unwrap_or(13);
    if prec_digits < 13 {
        let drop = 4 * (13 - prec_digits) as u32;
        let kept = mant >> drop;
        let rem = mant & ((1u64 << drop) - 1);
        let half = 1u64 << (drop - 1);
        // The last kept digit is the leading one when no fraction is kept.
        let odd = if drop == 52 { lead & 1 == 1 } else { kept & 1 == 1 };
        let mut m = kept + u64::from(up(rem, half, odd));
        if m >> (52 - drop) != 0 {
            m &= (1u64 << (52 - drop)) - 1;
            lead += 1;
        }
        mant = m << drop;
    }
    let mut body = Body::new();
    body.push(digits_of[lead as usize]);
    if prec_digits > 0 || style.hash {
        body.push(b'.');
    }
    for i in 0..prec_digits.min(13) {
        let nibble = (mant >> (48 - 4 * i)) & 0xf;
        body.push(digits_of[nibble as usize]);
    }
    body.push_zeros(prec_digits.saturating_sub(13));
    body.set_exponent(style.marker(b'p'), exp, 1);
    body
}

/// UCRT's spelling of an infinity or NaN with bits `bits`, without the
/// sign: `inf`, `nan`, `nan(ind)` for the default NaN (sign set, quiet
/// bit only) and `nan(snan)` for a signaling NaN.
pub fn nonfinite(bits: u64, upper: bool) -> &'static str {
    let mant = bits & ((1u64 << 52) - 1);
    let quiet = mant & (1u64 << 51) != 0;
    let s: (&'static str, &'static str) = if mant == 0 {
        ("inf", "INF")
    } else if !quiet {
        ("nan(snan)", "NAN(SNAN)")
    } else if bits == 0xfff8_0000_0000_0000 {
        ("nan(ind)", "NAN(IND)")
    } else {
        ("nan", "NAN")
    };
    if upper { s.1 } else { s.0 }
}

/// The characters msvcrt has in place of the digits of an infinity or NaN with
/// bits `bits`, its point after the first.
fn legacy_spelling(bits: u64) -> &'static [u8] {
    let mant = bits & ((1u64 << 52) - 1);
    if mant == 0 {
        b"1#INF"
    } else if mant & (1u64 << 51) == 0 {
        b"1#SNAN"
    } else if bits == 0xfff8_0000_0000_0000 {
        b"1#IND"
    } else {
        b"1#QNAN"
    }
}

/// msvcrt's spelling of an infinity or NaN with bits `bits`, without the
/// sign (`LEGACY_MSVCRT_COMPATIBILITY`). The value is written as if
/// `1.#INF`, `1.#QNAN`, `1.#IND` (the default NaN) or `1.#SNAN` were a
/// number: its characters after the `1` are the fraction, padded with
/// zeros to the precision, and cut at the precision with msvcrt's digit
/// rounding, which adds one to the last kept character when the next one
/// is `5` or more (so `%.2f` of infinity is `1.#J`). `%e` and `%a` add a
/// zero exponent; `%g` keeps `prec` characters in all and drops trailing
/// zeros. `conv` is the lowercase conversion letter.
pub fn legacy_nonfinite(bits: u64, conv: u8, prec: Option<usize>, style: Style) -> Body {
    let rest = &legacy_spelling(bits)[1..];
    let at = |i: usize| rest.get(i).copied().unwrap_or(b'0');
    // Characters kept after the leading `1`.
    let keep = match conv {
        b'g' => prec.unwrap_or(6).max(1) - 1,
        b'a' => prec.unwrap_or(13),
        _ => prec.unwrap_or(6),
    };
    let mut body = Body::new();
    body.push(b'1');
    if keep > 0 || style.hash {
        body.push(b'.');
    }
    let stored = keep.min(rest.len() + 1);
    for i in 0..stored {
        body.push(at(i));
    }
    body.push_zeros(keep - stored);
    // Only a letter rounds (the character after the `1` is `#`, and past
    // the spelling come zeros), so the kept character before it is a
    // stored one, and never a `9`.
    if at(keep) >= b'5' {
        body.head[body.head_len - 1] += 1;
    }
    match conv {
        b'e' => body.set_exponent(style.marker(b'e'), 0, style.min_exp()),
        b'a' => body.set_exponent(style.marker(b'p'), 0, 1),
        b'g' if !style.hash => body.strip_fraction_zeros(),
        _ => {}
    }
    body
}

/// The bytes `_gcvt_s` wants for [`gcvt`]'s text of the finite `x`: those of all `count`
/// digits, with a point, before the zeros at the end go, and of a NUL (native run C12).
pub fn gcvt_room(x: f64, count: i32, most: usize) -> usize {
    let before = cvt_digits(x, i32::MIN, false, most, &mut [0u8; CVT_BUF]).1;
    let form = if before - 1 < -1 || before > count {
        "e+000".len()
    } else {
        // The zero before the point of a value below 1.
        usize::from(before <= 0)
    };
    usize::from(x.is_sign_negative()) + count.max(0) as usize + 1 + form + 1
}

/// `_CVTBUFSIZE`: `_ecvt`'s and `_fcvt`'s buffer, its terminator included
/// (309 + 40).
pub const CVT_BUF: usize = 349;

/// The digits `_ecvt` (`fraction` false: `count` significant digits) or
/// `_fcvt` (`fraction` true: `count` digits after the point) give for `x`
/// without its sign, and the decimal point's position from the first digit: at
/// most `CVT_BUF - 1` digits, written to `out`, and their count. As Windows
/// does in both C runtimes (native run 51923981536, `ecvt`), which differ only
/// in `most`, the significant digits before zeros follow: [`OLD_DIGITS`] in
/// msvcrt, all in ucrtbase.
///
/// The digits are rounded half away from zero at the place the count names;
/// only a carry moves the point. A place before the first digit gives none, and
/// one at it `1` if the value rounds up to that. Zero has zeros and position 0.
/// An infinity or NaN has the characters `1#INF`, `1#QNAN` or `1#IND` for its
/// digits, rounded as if they were some: before a letter the one kept last is
/// one more.
pub fn cvt_digits(x: f64, count: i32, fraction: bool, most: usize, out: &mut [u8; CVT_BUF]) -> (usize, i32) {
    const CAP: i32 = CVT_BUF as i32 - 1;
    if x == 0.0 {
        let n = count.clamp(0, CAP) as usize;
        out[..n].fill(b'0');
        return (n, 0);
    }
    let mut exact;
    let digits = if x.is_finite() {
        exact = Digits::exact(x.abs());
        exact.round(most.min(SIG_CAP) as i32, Mag::Away);
        exact.view()
    } else {
        View { d: legacy_spelling(x.to_bits()), point: 1 }
    };
    let mut point = digits.point;
    let keep = if fraction { point.saturating_add(count) } else { count };
    if keep < 0 {
        return (0, point);
    }
    let mut n = keep.min(CAP) as usize;
    for (i, o) in out[..n].iter_mut().enumerate() {
        *o = digits.at(i as i32);
    }
    if digits.at(keep) >= b'5' {
        let nines = out[..n].iter().rev().take_while(|&&c| c == b'9').count();
        out[n - nines..n].fill(b'0');
        if nines < n {
            out[n - nines - 1] += 1;
        } else {
            // 9...9 became 10...0, one digit more before the point.
            point += 1;
            if fraction && n < CAP as usize {
                out[n] = b'0';
                n += 1;
            }
            if n > 0 {
                out[0] = b'1';
            }
        }
    }
    (n, point)
}

/// `_gcvt`'s text of `x` with `count` significant digits, its sign included, at
/// the start of `out`: how long it is. `most` and an infinity or NaN are as
/// [`cvt_digits`] has them. As Windows does in both C runtimes (native run
/// 51923981536, `ecvt`): the exponent form, with three exponent digits, when the
/// value's exponent before rounding is below -1 or above `count` - 1, otherwise
/// the fixed form with the decimals `count` leaves it. A form with decimals
/// loses their trailing zeros but not its point.
///
/// Below 0 Windows writes the exponent that far before the end of the sign, so
/// that only its end is at the caller's address or after it. That end is the
/// result here, and nothing goes before the buffer; for -1 Windows' function
/// fails, which is the caller's to do.
pub fn gcvt(x: f64, count: i32, most: usize, out: &mut [u8; CVT_BUF]) -> usize {
    let sign = usize::from(x.is_sign_negative());
    out[0] = b'-';
    let mut digits = [0u8; CVT_BUF];
    // The sign, a zero and a point before the digits, or the exponent after.
    let count = count.min((CVT_BUF - 16) as i32);
    let before = cvt_digits(x, i32::MIN, false, most, &mut digits).1;
    if before - 1 < -1 || before > count {
        let (n, after) = cvt_digits(x, count, false, most, &mut digits);
        let mut tail = Body::new();
        tail.set_exponent(b'e', if x == 0.0 { 0 } else { after - 1 }, 3);
        let tail = tail.tail();
        if count < 0 {
            let hidden = (count + sign as i32).unsigned_abs() as usize;
            // Past the end of the text its NUL is hidden too, and the sign stays.
            return if hidden > tail.len() {
                sign
            } else {
                out[..tail.len() - hidden].copy_from_slice(&tail[hidden..]);
                tail.len() - hidden
            };
        }
        let mut len = sign;
        put_decimals(out, &mut len, &digits[..n], n.min(1));
        out[len..len + tail.len()].copy_from_slice(tail);
        return len + tail.len();
    }
    let (n, point) = cvt_digits(x, count - before, true, most, &mut digits);
    let mut len = sign;
    if point > 0 {
        put_decimals(out, &mut len, &digits[..n], point as usize);
        return len;
    }
    // A zero before the point, and one after it for a value below 0.1.
    out[len] = b'0';
    len += 1;
    let mut fraction = [b'0'; CVT_BUF];
    let zeros = point.unsigned_abs() as usize;
    fraction[zeros..zeros + n].copy_from_slice(&digits[..n]);
    put_decimals(out, &mut len, &fraction[..zeros + n], 0);
    len
}

/// Append `digits` to the `len` characters of `out`, with a point after the
/// first `whole` if any follow, less the zeros those end in.
fn put_decimals(out: &mut [u8; CVT_BUF], len: &mut usize, digits: &[u8], whole: usize) {
    let mut put = |c: u8| {
        out[*len] = c;
        *len += 1;
    };
    let (whole, fraction) = digits.split_at(whole);
    whole.iter().for_each(|&c| put(c));
    if !fraction.is_empty() {
        put(b'.');
        let end = fraction.iter().rposition(|&c| c != b'0').map_or(0, |i| i + 1);
        fraction[..end].iter().for_each(|&c| put(c));
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;

    fn cvt(x: f64, count: i32, fraction: bool) -> (String, i32) {
        let mut out = [0u8; CVT_BUF];
        let (n, dec) = cvt_digits(x, count, fraction, usize::MAX, &mut out);
        (String::from_utf8(out[..n].to_vec()).unwrap(), dec)
    }

    fn gcvt_text(x: f64, count: i32, most: usize) -> String {
        let mut out = [0u8; CVT_BUF];
        let n = gcvt(x, count, most, &mut out);
        String::from_utf8(out[..n].to_vec()).unwrap()
    }

    #[test]
    fn the_room_of_gcvt_as_the_native_run_has_it() {
        for (x, count, fits) in [(123.456, 6, true), (1e100, 5, false), (-1.5, 7, false), (-1.5, 5, true)] {
            assert_eq!(gcvt_room(x, count, usize::MAX) <= 8, fits, "{x} {count}");
        }
        assert_eq!(gcvt_room(0.5, 3, usize::MAX), "0.500".len() + 1);
        assert_eq!(gcvt_room(-1e100, 2, usize::MAX), "-1.0e+100".len() + 1);
    }

    /// The `ecvt` section of the filed native run, whose lines are
    /// `<bits> count <n>: ecvt <text> <point> <sign>, fcvt ..., gcvt <text>`.
    #[test]
    fn ecvt_fcvt_and_gcvt_as_the_native_run_has_them() {
        let run = include_str!("../../../docs/m11-evidence/base-api-waves/r1/probes/m11_waves_crt_probe-stdout.txt");
        let section = run.split("[ecvt]").nth(1).unwrap().split("[math]").next().unwrap();
        let mut most = 0;
        let mut checked = 0;
        for line in section.lines() {
            let line = line.trim_end();
            let Some((bits, rest)) = line.split_once(" count ") else {
                match line {
                    "msvcrt" => most = OLD_DIGITS,
                    "ucrtbase" => most = usize::MAX,
                    other => assert_eq!(other, ""),
                }
                continue;
            };
            let x = f64::from_bits(u64::from_str_radix(bits, 16).unwrap());
            let (count, rest) = rest.split_once(": ecvt ").unwrap();
            let count: i32 = count.parse().unwrap();
            let (ecvt, rest) = rest.split_once(", fcvt ").unwrap();
            let (fcvt, gcvt) = rest.split_once(", gcvt ").unwrap();
            for (fraction, want) in [(false, ecvt), (true, fcvt)] {
                let mut out = [0u8; CVT_BUF];
                let (n, dec) = cvt_digits(x, count, fraction, most, &mut out);
                let text = core::str::from_utf8(&out[..n]).unwrap();
                let got = std::format!("\"{text}\" {dec} {}", u8::from(x.is_sign_negative()));
                assert_eq!(got, want, "{line}");
            }
            // The callers have -1, and ucrtbase's infinities and NaNs.
            if count != -1 && (x.is_finite() || most == OLD_DIGITS) {
                assert_eq!(std::format!("\"{}\"", gcvt_text(x, count, most)), gcvt, "{line}");
            }
            checked += 1;
        }
        assert!(checked > 200, "{checked} lines");
    }

    #[test]
    fn gcvt_shows_the_end_of_an_exponent_written_before_the_buffer() {
        let g = |x: f64, count: i32| gcvt_text(x, count, usize::MAX);
        assert_eq!(g(2e7, -3), "07");
        assert_eq!(g(2e7, -5), "");
        assert_eq!(g(2e7, i32::MIN), "");
        assert_eq!(g(-2e7, -5), "7");
        assert_eq!(g(-2e7, -6), "");
        assert_eq!(g(-2e7, -7), "-");
        // Large counts end with the digits there are.
        assert_eq!(g(-0.0625, i32::MAX), "-6.25e-002");
        assert_eq!(g(-0.125, i32::MAX), "-0.125");
        assert_eq!(g(1e300, i32::MAX).len(), 302);
    }

    #[test]
    // Learn's examples use 3.1415926535, not pi.
    #[allow(clippy::approx_constant)]
    fn ecvt_and_fcvt_follow_learns_examples() {
        // Learn "_ecvt": 3.1415926535 with 10 digits.
        assert_eq!(cvt(3.1415926535, 10, false), ("3141592654".into(), 1));
        // Learn "_fcvt": 3.1415926535 with 7 fraction digits.
        assert_eq!(cvt(3.1415926535, 7, true), ("31415927".into(), 1));
        assert_eq!(cvt(-1234.5, 2, false), ("12".into(), 4));
        assert_eq!(cvt(9.96, 2, false), ("10".into(), 2));
        assert_eq!(cvt(0.00125, 3, false), ("125".into(), -2));
        assert_eq!(cvt(0.25, 1, true), ("3".into(), 0), "ties away");
        assert_eq!(cvt(0.0, 3, false), ("000".into(), 0));
        assert_eq!(cvt(1e300, 400, false).0.len(), CVT_BUF - 1);
    }

    #[test]
    fn ecvt_and_fcvt_for_any_count() {
        let is = |got: (String, i32), text: &str, dec: i32| assert_eq!(got, (text.into(), dec));
        for count in [0, -1, -9] {
            is(cvt(28.75, count, false), "", 2);
            is(cvt(0.03125, count, false), "", -1);
            is(cvt(0.0, count, false), "", 0);
        }
        is(cvt(613.0, -1, false), "", 3);
        is(cvt(613.0, 0, false), "", 4);
        is(cvt(6.5e-9, 4, true), "", -8);
        is(cvt(0.3, 0, true), "", 0);
        is(cvt(0.7, 0, true), "1", 1);
        is(cvt(0.7, -1, true), "", 0);
        is(cvt(28.75, 0, true), "29", 2);
        is(cvt(28.75, -1, true), "3", 2);
        is(cvt(28.75, -2, true), "", 2);
        is(cvt(28.75, i32::MIN, true), "", 2);
        is(cvt(99.5, -1, true), "10", 3);
        assert_eq!(cvt(1e300, 400, true).0.len(), CVT_BUF - 1);
        assert_eq!(cvt(-f64::MAX, i32::MAX, true).0.len(), CVT_BUF - 1);
    }

    #[test]
    fn gcvt_follows_learns_example() {
        let g = |x: f64, p: i32| gcvt_text(x.abs(), p, usize::MAX);
        let mut v = -1234567890.123;
        assert_eq!(g(v, 12), "1234567890.12");
        v *= 10.0;
        assert_eq!(g(v, 12), "12345678901.2");
        v *= 10.0;
        assert_eq!(g(v, 12), "123456789012");
        v *= 10.0;
        assert_eq!(g(v, 12), "1.23456789012e+012");
        let mut w = -12.34567890123;
        assert_eq!(g(w, 12), "12.3456789012");
        w /= 10.0;
        assert_eq!(g(w, 12), "1.23456789012");
        w /= 10.0;
        assert_eq!(g(w, 12), "0.123456789012");
        w /= 10.0;
        assert_eq!(g(w, 12), "1.23456789012e-002");
        assert_eq!(g(0.5, 3), "0.5");
    }
    use std::string::String;
    use std::vec::Vec;

    fn text(b: &Body) -> String {
        let mut v: Vec<u8> = b.head().to_vec();
        v.extend(core::iter::repeat_n(b'0', b.zeros));
        v.extend_from_slice(b.tail());
        String::from_utf8(v).unwrap()
    }

    const EVEN: Style = Style {
        hash: false,
        upper: false,
        three_digit_exponent: false,
        rounding: Rounding::NearestEven,
        digits: usize::MAX,
    };
    const AWAY: Style = Style { rounding: Rounding::NearestAway, ..EVEN };

    fn f(x: f64, p: usize, s: Style) -> String {
        text(&fixed(x.abs(), x.is_sign_negative(), p, s))
    }
    fn e(x: f64, p: usize, s: Style) -> String {
        text(&exp(x.abs(), x.is_sign_negative(), p, s))
    }
    fn g(x: f64, p: usize, s: Style) -> String {
        text(&general(x.abs(), x.is_sign_negative(), p, s))
    }

    #[test]
    fn fixed_rounds_ties_to_even_or_away() {
        assert_eq!(f(0.125, 2, EVEN), "0.12");
        assert_eq!(f(0.125, 2, AWAY), "0.13");
        assert_eq!(f(1.5, 0, EVEN), "2");
        assert_eq!(f(2.5, 0, EVEN), "2");
        assert_eq!(f(2.5, 0, AWAY), "3");
        // 2.35 is 2.35000000000000008882: not a tie, up under both rules.
        assert_eq!(f(2.35, 1, EVEN), "2.4");
        assert_eq!(f(2.35, 1, AWAY), "2.4");
        assert_eq!(f(9.995, 2, AWAY), "9.99"); // 9.99499999999999957367
        assert_eq!(f(99.5, 0, AWAY), "100");
        assert_eq!(f(0.0, 6, EVEN), "0.000000");
        assert_eq!(f(0.0, 6, AWAY), "0.000000");
        assert_eq!(f(1.0, 0, Style { hash: true, ..EVEN }), "1.");
        assert_eq!(f(0.001, 2, AWAY), "0.00");
        assert_eq!(f(0.005, 2, AWAY), "0.01"); // 0.005000000000000000104
        assert_eq!(f(0.0005, 2, AWAY), "0.00");
    }

    #[test]
    fn the_old_runtimes_make_17_digits() {
        let old = Style { digits: OLD_DIGITS, ..AWAY };
        // Learn, "Visual C++ change history 2003 - 2015".
        let x = 1208925819614629174706176.0;
        assert_eq!(f(x, 0, old), "1208925819614629200000000");
        assert_eq!(f(x, 0, AWAY), "1208925819614629174706176");
        assert_eq!(f(0.1, 20, old), "0.10000000000000001000");
        assert_eq!(e(0.1, 20, old), "1.00000000000000010000e-01");
        assert_eq!(g(0.1, 25, old), "0.10000000000000001");
        assert_eq!(f(0.1, 20, Style { digits: OLD_DIGITS, ..EVEN }), "0.10000000000000001000");
        // Fewer digits are rounded once, from the exact value.
        assert_eq!(f(2.675, 2, old), "2.67");
        assert_eq!(f(0.5, 0, old), "1");
    }

    #[test]
    fn the_integer_fast_path_matches_core() {
        let mut seed = 0x9E37_79B9_7F4A_7C15u64;
        let mut next = || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        let mut values: Vec<f64> = std::vec![
            0.0,
            0.5,
            1.5,
            2.5,
            1.25,
            0.125,
            1e-7,
            5e-7,
            0.000_000_5,
            9.999_999_5,
            1e18,
            1.8e19,
            4503599627370495.5
        ];
        values.extend([f64::MIN_POSITIVE, 4.9e-324, 2f64.powi(63), 2f64.powi(64) - 2048.0, 123_456.789]);
        for _ in 0..20_000 {
            let r = next();
            // Mostly ordinary magnitudes, some anywhere.
            let x = if r & 3 == 0 { f64::from_bits(r >> 1) } else { (r >> 11) as f64 / (1u64 << (r & 63)) as f64 };
            if x.is_finite() {
                values.push(x);
                // Ties: values with few fraction bits.
                values.push(((r >> 20) as f64 / 64.0).floor() / 64.0);
            }
        }
        let mut fast = 0;
        for &x in &values {
            for prec in 0..=20 {
                let core = text(&layout_fixed(Digits::fixed_even_core(x, prec).view(), prec, false));
                if let Some(d) = Digits::fixed_even_small(x, prec) {
                    fast += 1;
                    assert_eq!(text(&layout_fixed(d.view(), prec, false)), core, "{x:e} at {prec}");
                }
            }
        }
        assert!(fast > values.len() * 10, "the fast path ran {fast} times");
    }

    #[test]
    fn fixed_is_exact_at_any_precision() {
        assert_eq!(f(0.1, 30, EVEN), "0.100000000000000005551115123126");
        assert_eq!(f(0.1, 30, AWAY), "0.100000000000000005551115123126");
        assert_eq!(f(1e22, 0, EVEN), "10000000000000000000000");
        let long = f(1.0, 5000, EVEN);
        assert_eq!(long.len(), 5002);
        assert!(long.ends_with("000"));
        assert_eq!(f(f64::MAX, 0, AWAY).len(), 309);
        assert_eq!(f(f64::MAX, 0, EVEN), f(f64::MAX, 0, AWAY));
        let tiny = f(5e-324, 1100, AWAY);
        assert_eq!(tiny, f(5e-324, 1100, EVEN));
        assert!(tiny.trim_end_matches('0').ends_with("47265625"), "{tiny}");
        assert!(tiny.starts_with("0.000"));
    }

    #[test]
    fn directed_rounding_depends_on_the_sign() {
        let up = Style { rounding: Rounding::Up, ..EVEN };
        let down = Style { rounding: Rounding::Down, ..EVEN };
        let zero = Style { rounding: Rounding::TowardZero, ..EVEN };
        assert_eq!(f(0.1, 2, up), "0.11");
        assert_eq!(f(-0.1, 2, up), "0.10");
        assert_eq!(f(0.1, 2, down), "0.10");
        assert_eq!(f(-0.1, 2, down), "0.11");
        assert_eq!(f(0.19, 1, zero), "0.1");
        assert_eq!(f(1e-10, 2, up), "0.01");
        assert_eq!(e(0.1, 2, up), "1.01e-01");
    }

    #[test]
    fn exponent_form() {
        assert_eq!(e(12345.6789, 3, EVEN), "1.235e+04");
        assert_eq!(e(0.0, 6, EVEN), "0.000000e+00");
        assert_eq!(e(1e-300, 2, EVEN), "1.00e-300");
        assert_eq!(e(25.0, 0, EVEN), "2e+01");
        assert_eq!(e(25.0, 0, AWAY), "3e+01");
        assert_eq!(e(9.99, 1, EVEN), "1.0e+01");
        assert_eq!(e(1.0, 2, Style { three_digit_exponent: true, ..EVEN }), "1.00e+000");
        assert_eq!(e(1.0, 0, Style { hash: true, upper: true, ..EVEN }), "1.E+00");
        assert_eq!(e(1.0, 900, EVEN).len(), 906);
    }

    #[test]
    fn general_form() {
        assert_eq!(g(0.0, 6, EVEN), "0");
        assert_eq!(g(100000.0, 6, EVEN), "100000");
        assert_eq!(g(1000000.0, 6, EVEN), "1e+06");
        assert_eq!(g(0.0001, 6, EVEN), "0.0001");
        assert_eq!(g(0.00001, 6, EVEN), "1e-05");
        assert_eq!(g(1.5, 6, EVEN), "1.5");
        assert_eq!(g(2.34567891, 3, EVEN), "2.35");
        assert_eq!(g(999999.5, 6, EVEN), "1e+06");
        assert_eq!(g(123456789.0, 0, EVEN), "1e+08");
        assert_eq!(g(1.5, 6, Style { hash: true, ..EVEN }), "1.50000");
        assert_eq!(g(0.1, 17, EVEN), "0.10000000000000001");
    }

    #[test]
    fn hexadecimal_form() {
        let h = |x: f64, p: Option<usize>| text(&hex(x.to_bits(), p, EVEN));
        assert_eq!(h(1.0, None), "1.0000000000000p+0");
        assert_eq!(h(-3.0, None), "1.8000000000000p+1");
        assert_eq!(h(0.0, None), "0.0000000000000p+0");
        assert_eq!(h(5e-324, None), "0.0000000000001p-1022");
        assert_eq!(h(1.5, Some(0)), "2p+0");
        assert_eq!(h(1.03125, Some(1)), "1.0p+0"); // 0x1.08: a tie, to even
        assert_eq!(h(1.0, Some(15)), "1.000000000000000p+0");
        assert_eq!(text(&hex(255.0f64.to_bits(), Some(2), Style { upper: true, ..EVEN })), "1.FEP+7");
    }

    #[test]
    fn nonfinite_spellings() {
        assert_eq!(nonfinite(f64::INFINITY.to_bits(), false), "inf");
        assert_eq!(nonfinite(0xfff8_0000_0000_0000, false), "nan(ind)");
        assert_eq!(nonfinite(0x7ff8_0000_0000_0000, true), "NAN");
        assert_eq!(nonfinite(0x7ff0_0000_0000_0001, false), "nan(snan)");
    }

    #[test]
    fn legacy_spellings_round_like_digits() {
        let three = Style { three_digit_exponent: true, ..EVEN };
        let l = |bits: u64, conv: u8, p: Option<usize>, s: Style| text(&legacy_nonfinite(bits, conv, p, s));
        let inf = f64::INFINITY.to_bits();
        let qnan = 0x7ff8_0000_0000_0000;
        let ind = 0xfff8_0000_0000_0000;
        let snan = 0x7ff0_0000_0000_0001;
        assert_eq!(l(inf, b'f', None, EVEN), "1.#INF00");
        assert_eq!(l(qnan, b'f', None, EVEN), "1.#QNAN0");
        assert_eq!(l(ind, b'f', None, EVEN), "1.#IND00");
        assert_eq!(l(snan, b'f', None, EVEN), "1.#SNAN0");
        assert_eq!(l(inf, b'f', Some(0), EVEN), "1");
        assert_eq!(l(inf, b'f', Some(0), Style { hash: true, ..EVEN }), "1.");
        assert_eq!(l(inf, b'f', Some(1), EVEN), "1.$");
        assert_eq!(l(inf, b'f', Some(2), EVEN), "1.#J");
        assert_eq!(l(inf, b'f', Some(3), EVEN), "1.#IO");
        assert_eq!(l(qnan, b'f', Some(2), EVEN), "1.#R");
        assert_eq!(l(inf, b'f', Some(10), EVEN), "1.#INF000000");
        assert_eq!(l(inf, b'e', None, three), "1.#INF00e+000");
        assert_eq!(l(qnan, b'e', None, Style { upper: true, ..three }), "1.#QNAN0E+000");
        assert_eq!(l(inf, b'e', None, EVEN), "1.#INF00e+00");
        assert_eq!(l(inf, b'g', None, three), "1.#INF");
        assert_eq!(l(qnan, b'g', None, three), "1.#QNAN");
        assert_eq!(l(ind, b'g', None, three), "1.#IND");
        assert_eq!(l(inf, b'g', Some(3), three), "1.#J");
        assert_eq!(l(inf, b'g', Some(8), Style { hash: true, ..three }), "1.#INF000");
        assert_eq!(l(inf, b'a', None, EVEN), "1.#INF000000000p+0");
    }
}
