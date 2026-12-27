//! Number text in: `VarParseNumFromStr`, `VarNumFromParseNum`, and through
//! them every conversion from a string to a number (Learn: "Standard
//! Automation parsing (for example, as used by VarI2FromStr) has all flags
//! set").
//!
//! The grammar is that of [MS-VBAL] 5.5.1.2.4 (white space, a sign, the
//! number with the locale's separators, an exponent with `e` or `d`, white
//! space) with what the flags of `NUMPARSE` add: a currency symbol,
//! parentheses for a negative number, a sign after the number, and `&H` or
//! `&O` with digits.

use com::decimal::Dec;
use com::hr;
use com::variant::{Val, convert, int_range, is_space, vt};

use crate::locale::{Locale, lctype};

/// `NUMPRS_*` (`oleauto.h`).
pub mod flag {
    pub const LEADING_WHITE: u32 = 0x1;
    pub const TRAILING_WHITE: u32 = 0x2;
    pub const LEADING_PLUS: u32 = 0x4;
    pub const TRAILING_PLUS: u32 = 0x8;
    pub const LEADING_MINUS: u32 = 0x10;
    pub const TRAILING_MINUS: u32 = 0x20;
    pub const HEX_OCT: u32 = 0x40;
    pub const PARENS: u32 = 0x80;
    pub const DECIMAL: u32 = 0x100;
    pub const THOUSANDS: u32 = 0x200;
    pub const CURRENCY: u32 = 0x400;
    pub const EXPONENT: u32 = 0x800;
    pub const USE_ALL: u32 = 0x1000;
    pub const STD: u32 = 0x1FFF;
    pub const NEG: u32 = 0x1_0000;
    pub const INEXACT: u32 = 0x2_0000;
}

/// The digits kept of a number that becomes a value. Learn asks for 30, one
/// more than a DECIMAL has.
pub const DIGITS: usize = 30;

/// An exponent past this is refused (inferred: Learn says "the exponent
/// exceeds the maximum possible" without the number; no type's reaches it).
const MAX_EXPONENT: i32 = 32767;

/// What `NUMPARSE` tells of a parsed number, its digits aside.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Parsed {
    pub digits: usize,
    pub out: u32,
    pub used: usize,
    pub base_shift: i32,
    pub power: i32,
}

/// The text being read: `at` gives its unit at an index, 0 at the end.
struct Reader<'a, F> {
    at: F,
    locale: &'a dyn Locale,
    flags: u32,
    out: u32,
    i: usize,
}

impl<F: Fn(usize) -> u16> Reader<'_, F> {
    fn peek(&self) -> u16 {
        (self.at)(self.i)
    }

    fn is(&self, c: u8) -> bool {
        self.peek() == u16::from(c)
    }

    /// Take `n` units when `flag` allows it.
    fn take(&mut self, flag: u32, n: usize) -> bool {
        let allowed = self.flags & flag != 0;
        if allowed {
            self.out |= flag;
            self.i += n;
        }
        allowed
    }

    fn whites(&mut self, flag: u32) -> bool {
        let mut any = false;
        while is_space(self.peek()) && self.take(flag, 1) {
            any = true;
        }
        any
    }

    /// Take a text of the locale if it is here and `flag` allows it.
    fn locale_text(&mut self, flag: u32, item: u32) -> bool {
        if self.flags & flag == 0 || self.peek() == 0 {
            return false;
        }
        let text = self.locale.text(item);
        let text = text.as_slice();
        !text.is_empty()
            && text.iter().enumerate().all(|(k, &c)| (self.at)(self.i + k) == c)
            && self.take(flag, text.len())
    }
}

/// Parse the number at the start of the text into `digits`, whose length is
/// the most that are kept.
pub fn parse(
    at: impl Fn(usize) -> u16,
    flags: u32,
    locale: &dyn Locale,
    digits: &mut [u8],
) -> (Parsed, Result<(), u32>) {
    const NONE: (Parsed, Result<(), u32>) =
        (Parsed { digits: 0, out: 0, used: 0, base_shift: 0, power: 0 }, Err(hr::DISP_E_TYPEMISMATCH));
    let mut r = Reader { at, locale, flags, out: 0, i: 0 };
    let (mut signed, mut open, mut symbol) = (false, false, false);
    loop {
        let sign = !signed && !open;
        if sign && r.is(b'-') && r.take(flag::LEADING_MINUS, 1) {
            signed = true;
            r.out |= flag::NEG;
        } else if sign && r.is(b'+') && r.take(flag::LEADING_PLUS, 1) {
            signed = true;
        } else if sign && r.is(b'(') && r.take(flag::PARENS, 1) {
            open = true;
            r.out |= flag::NEG;
        } else if !symbol && r.locale_text(flag::CURRENCY, lctype::SCURRENCY) {
            symbol = true;
        } else if !r.whites(flag::LEADING_WHITE) {
            break;
        }
    }
    let mut p = Parsed::default();
    let mut result = Ok(());
    if r.is(b'&') && r.flags & flag::HEX_OCT != 0 {
        let (shift, radix) = match (r.at)(r.i + 1) | 0x20 {
            0x68 => (4, 16),
            0x6F => (3, 8),
            _ => return NONE,
        };
        r.take(flag::HEX_OCT, 2);
        let start = r.i;
        p.base_shift = shift;
        while let Some(d) = char::from_u32(r.peek().into()).and_then(|c| c.to_digit(radix)) {
            r.i += 1;
            if p.digits == 0 && d == 0 {
                continue;
            }
            match digits.get_mut(p.digits) {
                Some(slot) => {
                    *slot = d as u8;
                    p.digits += 1;
                }
                None => result = Err(hr::DISP_E_OVERFLOW),
            }
        }
        if r.i == start {
            return NONE;
        }
    } else {
        let (mut any, mut fraction) = (false, false);
        loop {
            let c = r.peek();
            if let Some(d) = c.checked_sub(0x30).filter(|&d| d < 10) {
                r.i += 1;
                any = true;
                if p.digits == 0 && d == 0 {
                    p.power -= i32::from(fraction);
                    continue;
                }
                match digits.get_mut(p.digits) {
                    Some(slot) => {
                        *slot = d as u8;
                        p.digits += 1;
                        p.power -= i32::from(fraction);
                    }
                    None => {
                        if d != 0 {
                            r.out |= flag::INEXACT;
                        }
                        p.power += i32::from(!fraction);
                    }
                }
            } else if !fraction
                && any
                && r.flags & flag::CURRENCY != 0
                && (r.locale_text(flag::THOUSANDS, lctype::STHOUSAND)
                    || symbol && r.locale_text(flag::THOUSANDS, lctype::SMONTHOUSANDSEP))
            {
                // One makes an amount of money of it, and has to be allowed as
                // that (native run r2, `m11_b_p15_dates`: 1,234,567).
                r.out |= flag::CURRENCY;
            } else if !fraction
                && (r.locale_text(flag::DECIMAL, lctype::SDECIMAL)
                    // An amount of money may have the separators of one.
                    || symbol && r.locale_text(flag::DECIMAL, lctype::SMONDECIMALSEP))
            {
                fraction = true;
            } else {
                break;
            }
        }
        if !any {
            return NONE;
        }
        while p.digits > 0 && digits[p.digits - 1] == 0 {
            p.digits -= 1;
            p.power += 1;
        }
        if r.flags & flag::EXPONENT != 0 && matches!(r.peek() | 0x20, 0x64 | 0x65) {
            let mut i = r.i + 1;
            let minus = (r.at)(i) == u16::from(b'-');
            i += usize::from(minus || (r.at)(i) == u16::from(b'+'));
            let start = i;
            let mut e = 0i32;
            while let Some(d) = (r.at)(i).checked_sub(0x30).filter(|&d| d < 10) {
                e = e.saturating_mul(10).saturating_add(i32::from(d));
                i += 1;
            }
            if i > start {
                r.out |= flag::EXPONENT;
                if e > MAX_EXPONENT && !minus {
                    result = Err(hr::DISP_E_OVERFLOW);
                } else {
                    p.power = p.power.saturating_add(if minus { -e } else { e });
                    r.i = i;
                }
            }
        }
    }
    if p.digits == 0 {
        p.power = 0;
        if let Some(slot) = digits.first_mut() {
            *slot = 0;
            p.digits = 1;
        }
    }
    if result.is_ok() {
        loop {
            let sign = !signed && r.out & flag::PARENS == 0;
            if sign && r.is(b'-') && r.take(flag::TRAILING_MINUS, 1) {
                signed = true;
                r.out |= flag::NEG;
            } else if sign && r.is(b'+') && r.take(flag::TRAILING_PLUS, 1) {
                signed = true;
            } else if open && r.is(b')') {
                r.i += 1;
                open = false;
            } else if !symbol && r.locale_text(flag::CURRENCY, lctype::SCURRENCY) {
                symbol = true;
            } else if !r.whites(flag::TRAILING_WHITE) {
                break;
            }
        }
        if open || r.flags & flag::USE_ALL != 0 && r.peek() != 0 {
            result = Err(hr::DISP_E_TYPEMISMATCH);
        }
    }
    p.out = r.out;
    p.used = r.i;
    (p, result)
}

/// The integer types, the narrowest first and a signed one before its
/// unsigned twin.
const INTEGERS: [u16; 8] = [vt::I1, vt::UI1, vt::I2, vt::UI2, vt::I4, vt::UI4, vt::I8, vt::UI8];

/// The value of parsed digits as one of the types whose `VTBIT_*` (1 shifted
/// by the type) is in `types`: `VarNumFromParseNum`.
///
/// Learn does not say which type of several is taken. Native run r2
/// (`m11_b_p15_dates`) has five sets: an integer becomes the narrowest integer
/// type that holds it, or else a double before a currency; a number with a
/// fraction a currency before a double. Inferred: that it does where a
/// currency holds it exactly, the places of float and DECIMAL among them, and
/// that an integer type comes last, rounded.
pub fn value(p: &Parsed, digits: &[u8], types: u32) -> Result<Val, u32> {
    let allowed = |t: u16| types & (1 << t) != 0;
    let digits = digits.get(..p.digits).unwrap_or(digits);
    let neg = p.out & flag::NEG != 0;
    if p.base_shift != 0 {
        let mut bits = 0u64;
        for &d in digits {
            if bits >> (64 - p.base_shift.clamp(1, 4)) != 0 {
                return Err(hr::DISP_E_OVERFLOW);
            }
            bits = bits << p.base_shift.clamp(1, 4) | u64::from(d);
        }
        // Digits of a base give the bits of an integer of 16, 32 or 64 bits:
        // &HFFFF is -1 as VT_I1 and VT_I2, &HFFFFFFFF as VT_I2 and VT_I4, but
        // &HFF is 255 and no VT_I1 (native run r2).
        for t in INTEGERS.into_iter().filter(|&t| allowed(t)) {
            let (lo, hi) = int_range(t).unwrap_or((0, 0));
            let signed = [
                (lo >= -0x8000, i64::from(bits as i16), 16),
                (lo >= -0x8000_0000, i64::from(bits as i32), 32),
                (true, bits as i64, 64),
            ];
            let found = signed
                .into_iter()
                .filter(|&(narrow, _, width)| lo < 0 && narrow && (width == 64 || bits >> width == 0))
                .map(|(_, v, _)| i128::from(v))
                .chain([bits.into()])
                .map(|v| if neg { -v } else { v })
                .find(|v| (lo..=hi).contains(v));
            if let Some(v) = found {
                return Ok(Val::Int(v, t));
            }
        }
        let v = if neg { -i128::from(bits) } else { bits.into() };
        return others(allowed, |t| convert(Val::Int(v, vt::I8), t));
    }
    let mant = digits.iter().take(DIGITS).fold(0u128, |v, &d| v * 10 + u128::from(d));
    let power = p.power.saturating_add(digits.len().saturating_sub(DIGITS) as i32);
    let whole = mant == 0 || power >= 0;
    let integer = || integer(neg, mant, power);
    if whole && let Some(v) = integer() {
        for t in INTEGERS.into_iter().filter(|&t| allowed(t)) {
            if let Ok(v) = convert_int(v, t) {
                return Ok(v);
            }
        }
    }
    let as_type = |t| match t {
        vt::DECIMAL => Dec::from_digits(neg, mant, power).map(Val::Dec),
        vt::CY => {
            let units = self::integer(neg, mant, power.saturating_add(4)).ok_or(hr::DISP_E_OVERFLOW)?;
            i64::try_from(units).map(Val::Cy).map_err(|_| hr::DISP_E_OVERFLOW)
        }
        _ => {
            let x = double(neg, mant, power);
            if x.is_infinite() { Err(hr::DISP_E_OVERFLOW) } else { convert(Val::R8(x), t) }
        }
    };
    if !whole
        && allowed(vt::CY)
        && power >= -4
        && let Ok(v) = as_type(vt::CY)
    {
        return Ok(v);
    }
    let r = others(allowed, as_type);
    if r.is_ok() || whole {
        return r;
    }
    let v = integer().ok_or(hr::DISP_E_OVERFLOW)?;
    INTEGERS.into_iter().filter(|&t| allowed(t)).find_map(|t| convert_int(v, t).ok()).ok_or(hr::DISP_E_OVERFLOW)
}

fn convert_int(v: i128, t: u16) -> Result<Val, u32> {
    match int_range(t) {
        Some((lo, hi)) if v >= lo && v <= hi => Ok(Val::Int(v, t)),
        _ => Err(hr::DISP_E_OVERFLOW),
    }
}

/// The first type that is no integer and takes the value.
fn others(allowed: impl Fn(u16) -> bool, to: impl Fn(u16) -> Result<Val, u32>) -> Result<Val, u32> {
    [vt::R8, vt::R4, vt::CY, vt::DECIMAL]
        .into_iter()
        .filter(|&t| allowed(t))
        .find_map(|t| to(t).ok())
        .ok_or(hr::DISP_E_OVERFLOW)
}

/// `mant * 10^power`, rounded half to even; `None` when it is out of any
/// type's range.
fn integer(neg: bool, mant: u128, power: i32) -> Option<i128> {
    let v = if power >= 0 {
        10u128.checked_pow(power.unsigned_abs()).and_then(|m| mant.checked_mul(m)).or((mant == 0).then_some(0))?
    } else {
        match 10u128.checked_pow(power.unsigned_abs()) {
            None => 0,
            Some(unit) => {
                let (q, rest) = (mant / unit, mant % unit);
                let up = rest > unit - rest || rest == unit - rest && !q.is_multiple_of(2);
                q + u128::from(up)
            }
        }
    };
    let v = i128::try_from(v).ok()?;
    Some(if neg { -v } else { v })
}

/// The double nearest to `mant * 10^power`.
fn double(neg: bool, mant: u128, power: i32) -> f64 {
    use core::fmt::Write;
    struct Ascii([u8; 64], usize);
    impl Write for Ascii {
        fn write_str(&mut self, s: &str) -> core::fmt::Result {
            self.0.get_mut(self.1..self.1 + s.len()).ok_or(core::fmt::Error)?.copy_from_slice(s.as_bytes());
            self.1 += s.len();
            Ok(())
        }
    }
    let mut t = Ascii([0; 64], 0);
    let _ = write!(t, "{mant}e{power}");
    let x: f64 = core::str::from_utf8(&t.0[..t.1]).ok().and_then(|s| s.parse().ok()).unwrap_or(f64::INFINITY);
    if neg { -x } else { x }
}

/// The value of a whole string as type `t`: `VarI4FromStr` and its kin.
pub fn from_text(at: impl Fn(usize) -> u16, locale: &dyn Locale, t: u16) -> Result<Val, u32> {
    let mut digits = [0; DIGITS];
    let (p, r) = parse(at, flag::STD, locale, &mut digits);
    r?;
    // INT and UINT have no `VTBIT_*`: they are I4 and UI4 by another name.
    let as_bit = match t {
        vt::INT => vt::I4,
        vt::UINT => vt::UI4,
        t => t,
    };
    Ok(match value(&p, &digits, 1 << as_bit)? {
        Val::Int(v, _) if as_bit != t => Val::Int(v, t),
        v => v,
    })
}
