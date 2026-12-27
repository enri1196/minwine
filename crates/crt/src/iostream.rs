//! The number conversions of msvcp140's iostreams (D169): what the classic
//! locale's `num_put` writes ([facet.num.put.virtuals], stages 1 to 3) and
//! what its `num_get` reads for a `double` ([facet.num.get.virtuals]).
//!
//! - Stage 1 is the `printf` conversion the standard's tables name for the
//!   stream's flags; the digits come from [`crate::float`] and are UCRT's.
//! - Stage 2 is the classic `numpunct`: the decimal point is `.` and there
//!   is no grouping, so the text is unchanged.
//! - Stage 3 pads to `width()` with the fill character: after the text for
//!   `left`, after a sign or a `0x`/`0X` for `internal`, before it otherwise.
//!
//! The caller resets `width()` to zero afterwards, as the standard says.

use crate::float::{self, Body, Rounding, Style};
use crate::strto;

/// `ios_base::fmtflags` (`xiosbase`'s `_Iosb`).
pub mod flags {
    pub const SKIPWS: i32 = 0x0001;
    pub const UNITBUF: i32 = 0x0002;
    pub const UPPERCASE: i32 = 0x0004;
    pub const SHOWBASE: i32 = 0x0008;
    pub const SHOWPOINT: i32 = 0x0010;
    pub const SHOWPOS: i32 = 0x0020;
    pub const LEFT: i32 = 0x0040;
    pub const RIGHT: i32 = 0x0080;
    pub const INTERNAL: i32 = 0x0100;
    pub const DEC: i32 = 0x0200;
    pub const OCT: i32 = 0x0400;
    pub const HEX: i32 = 0x0800;
    pub const SCIENTIFIC: i32 = 0x1000;
    pub const FIXED: i32 = 0x2000;
    pub const BOOLALPHA: i32 = 0x4000;
    pub const ADJUSTFIELD: i32 = LEFT | RIGHT | INTERNAL;
    pub const BASEFIELD: i32 = DEC | OCT | HEX;
    pub const FLOATFIELD: i32 = SCIENTIFIC | FIXED;
}

use flags::*;

/// The stream state a conversion reads.
#[derive(Clone, Copy, Debug)]
pub struct Field {
    pub flags: i32,
    pub width: i64,
    pub precision: i64,
    pub fill: u8,
}

/// Where the characters go: a stream buffer. `put` returns false once the
/// buffer failed, and the conversion then reports failure (`badbit`).
pub trait Sink {
    fn put(&mut self, s: &[u8]) -> bool;

    fn repeat(&mut self, c: u8, mut n: usize) -> bool {
        let chunk = [c; 32];
        while n > 0 {
            let k = n.min(chunk.len());
            if !self.put(&chunk[..k]) {
                return false;
            }
            n -= k;
        }
        true
    }
}

/// An integer as `num_put::do_put` receives it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Int {
    /// A `long` (32 bits on Windows): `%ld`, or its 32-bit pattern for
    /// `%lo` and `%lx`.
    Long(i32),
    /// An `unsigned long`.
    ULong(u32),
    /// A `long long`.
    Signed(i64),
    /// An `unsigned long long`.
    Unsigned(u64),
}

/// Write `prefix` (sign, `0x`), then `len` characters through `body`, padded
/// to the field width as stage 3 says.
fn padded(
    f: &Field,
    out: &mut impl Sink,
    prefix: &[u8],
    len: usize,
    body: impl FnOnce(&mut dyn FnMut(&[u8]) -> bool, usize) -> bool,
) -> bool {
    let total = prefix.len() + len;
    let pad = if f.width > 0 && (f.width as u64) > total as u64 { f.width as usize - total } else { 0 };
    let adjust = f.flags & ADJUSTFIELD;
    let mut ok = true;
    if pad > 0 && adjust != LEFT && adjust != INTERNAL {
        ok &= out.repeat(f.fill, pad);
    }
    ok &= out.put(prefix);
    if pad > 0 && adjust == INTERNAL {
        ok &= out.repeat(f.fill, pad);
    }
    {
        let mut emit = |s: &[u8]| out.put(s);
        ok &= body(&mut emit, len);
    }
    if pad > 0 && adjust == LEFT {
        ok &= out.repeat(f.fill, pad);
    }
    ok
}

/// `num_put::do_put` for an integer: `%d`, `%u`, `%o`, `%x` or `%X` with
/// `+` for `showpos` (signed conversions only, as in C) and `#` for
/// `showbase`.
pub fn put_int(f: &Field, v: Int, out: &mut impl Sink) -> bool {
    let base = f.flags & BASEFIELD;
    let upper = f.flags & UPPERCASE != 0;
    let showbase = f.flags & SHOWBASE != 0;
    let mut prefix = [0u8; 2];
    let mut plen = 0;
    // The magnitude; only a signed decimal conversion has a sign.
    let v = match v {
        Int::Long(x) if base == OCT || base == HEX => Int::Unsigned(u64::from(x as u32)),
        Int::Long(x) => Int::Signed(i64::from(x)),
        Int::ULong(x) => Int::Unsigned(u64::from(x)),
        v => v,
    };
    let mag = match (base, v) {
        (OCT | HEX, Int::Signed(x)) => x as u64,
        (_, Int::Unsigned(x)) => x,
        // Converted to the 64-bit forms above.
        (_, Int::Long(_) | Int::ULong(_)) => 0,
        (_, Int::Signed(x)) => {
            if x < 0 {
                prefix[0] = b'-';
                plen = 1;
            } else if f.flags & SHOWPOS != 0 {
                prefix[0] = b'+';
                plen = 1;
            }
            x.unsigned_abs()
        }
    };
    let mut digits = [0u8; 24];
    let mut n = 0;
    let radix = match base {
        OCT => 8,
        HEX => 16,
        _ => 10,
    };
    let table = if upper { b"0123456789ABCDEF" } else { b"0123456789abcdef" };
    let mut m = mag;
    loop {
        digits[n] = table[(m % radix) as usize];
        n += 1;
        m /= radix;
        if m == 0 {
            break;
        }
    }
    digits[..n].reverse();
    if showbase && mag != 0 {
        if base == HEX {
            prefix = [b'0', if upper { b'X' } else { b'x' }];
            plen = 2;
        } else if base == OCT {
            // `%#o` makes the first digit a zero.
            digits.copy_within(0..n, 1);
            digits[0] = b'0';
            n += 1;
        }
    }
    padded(f, out, &prefix[..plen], n, |emit, _| emit(&digits[..n]))
}

/// `num_put::do_put` for a `bool`: as a `long` without `boolalpha`, else
/// the classic `numpunct`'s `true` or `false`.
pub fn put_bool(f: &Field, v: bool, out: &mut impl Sink) -> bool {
    if f.flags & BOOLALPHA == 0 {
        return put_int(f, Int::Long(v as i32), out);
    }
    let s: &[u8] = if v { b"true" } else { b"false" };
    padded(f, out, &[], s.len(), |emit, _| emit(s))
}

/// `num_put::do_put` for a `double`: `%f` (`%F`) for `fixed`, `%e` (`%E`)
/// for `scientific`, `%a` (`%A`) for both, `%g` (`%G`) otherwise; `+` for
/// `showpos`, `#` for `showpoint`, and the precision unless both float
/// flags are set. A negative precision is an omitted one.
pub fn put_float(f: &Field, x: f64, rounding: Rounding, out: &mut impl Sink) -> bool {
    let bits = x.to_bits();
    let neg = bits >> 63 != 0;
    let upper = f.flags & UPPERCASE != 0;
    let field = f.flags & FLOATFIELD;
    let prec =
        if field == FLOATFIELD || f.precision < 0 { None } else { Some(f.precision.min(i32::MAX as i64) as usize) };
    let style =
        Style { hash: f.flags & SHOWPOINT != 0, upper, three_digit_exponent: false, rounding, digits: usize::MAX };
    let mut prefix = [0u8; 3];
    let mut plen = 0;
    if neg {
        prefix[0] = b'-';
        plen = 1;
    } else if f.flags & SHOWPOS != 0 {
        prefix[0] = b'+';
        plen = 1;
    }
    let mag = f64::from_bits(bits & !(1u64 << 63));
    if !mag.is_finite() {
        let s = float::nonfinite(bits, upper);
        return padded(f, out, &prefix[..plen], s.len(), |emit, _| emit(s.as_bytes()));
    }
    let body: Body = match field {
        FIXED => float::fixed(mag, neg, prec.unwrap_or(6), style),
        SCIENTIFIC => float::exp(mag, neg, prec.unwrap_or(6), style),
        FLOATFIELD => {
            prefix[plen] = b'0';
            prefix[plen + 1] = if upper { b'X' } else { b'x' };
            plen += 2;
            float::hex(bits, None, style)
        }
        _ => float::general(mag, neg, prec.unwrap_or(6), style),
    };
    padded(f, out, &prefix[..plen], body.len(), |emit, _| {
        let mut ok = emit(body.head());
        let zeros = [b'0'; 32];
        let mut n = body.zeros;
        while n > 0 {
            let k = n.min(zeros.len());
            ok &= emit(&zeros[..k]);
            n -= k;
        }
        ok & emit(body.tail())
    })
}

/// The classic `ctype<char>`'s `space` class: `' '` and `\t` to `\r`.
pub fn is_space(c: u8) -> bool {
    strto::is_space(u32::from(c))
}

/// Characters a floating field may hold before it is converted. A longer
/// field is a conversion failure (D169).
pub const FLOAT_FIELD_MAX: usize = 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum S {
    Start,
    Sign,
    Zero,
    Int,
    Frac0,
    Frac,
    ExpStart,
    ExpSign,
    Exp,
    HexStart,
    HexInt,
    HexFrac0,
    HexFrac,
}

/// Stage 2 of `num_get::do_get` for a `double`: the characters are fed one
/// at a time while [`FloatField::accept`] takes them; the first one it
/// refuses is left in the stream. The field follows the C grammar of a
/// decimal or hexadecimal floating constant (with a sign), the subset of
/// the standard's atoms that `strtod` can convert completely.
#[derive(Clone, Debug)]
pub struct FloatField {
    buf: [u8; FLOAT_FIELD_MAX],
    len: usize,
    too_long: bool,
    s: S,
}

/// The value stage 3 stores, and whether `failbit` is set.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Parsed {
    pub value: f64,
    pub fail: bool,
}

impl Default for FloatField {
    fn default() -> Self {
        Self::new()
    }
}

impl FloatField {
    pub fn new() -> FloatField {
        FloatField { buf: [0; FLOAT_FIELD_MAX], len: 0, too_long: false, s: S::Start }
    }

    /// Take `c` into the field if it continues it.
    pub fn accept(&mut self, c: u8) -> bool {
        let dec = c.is_ascii_digit();
        let hex = c.is_ascii_hexdigit();
        let next = match (self.s, c) {
            (S::Start, b'+' | b'-') => S::Sign,
            (S::Start | S::Sign, b'0') => S::Zero,
            (S::Start | S::Sign, _) if dec => S::Int,
            (S::Start | S::Sign, b'.') => S::Frac0,
            (S::Zero, b'x' | b'X') => S::HexStart,
            (S::Zero | S::Int, _) if dec => S::Int,
            (S::Zero | S::Int, b'.') => S::Frac,
            (S::Zero | S::Int | S::Frac, b'e' | b'E') => S::ExpStart,
            (S::Frac0 | S::Frac, _) if dec => S::Frac,
            (S::ExpStart, b'+' | b'-') => S::ExpSign,
            (S::ExpStart | S::ExpSign | S::Exp, _) if dec => S::Exp,
            (S::HexStart | S::HexInt, _) if hex => S::HexInt,
            (S::HexStart, b'.') => S::HexFrac0,
            (S::HexInt, b'.') => S::HexFrac,
            (S::HexFrac0 | S::HexFrac, _) if hex => S::HexFrac,
            (S::HexInt | S::HexFrac, b'p' | b'P') => S::ExpStart,
            _ => return false,
        };
        self.s = next;
        if self.len < FLOAT_FIELD_MAX {
            self.buf[self.len] = c;
            self.len += 1;
        } else {
            self.too_long = true;
        }
        true
    }

    /// Stage 3: zero and `failbit` unless the whole field converts; a
    /// value out of range is `strtod`'s, with `failbit` (D169, open).
    pub fn finish(&self) -> Parsed {
        let complete = matches!(self.s, S::Zero | S::Int | S::Frac | S::Exp | S::HexInt | S::HexFrac);
        if !complete || self.too_long {
            return Parsed { value: 0.0, fail: true };
        }
        let r = strto::float(|i| if i < self.len { u32::from(self.buf[i]) } else { 0 });
        if r.end != self.len {
            return Parsed { value: 0.0, fail: true };
        }
        Parsed { value: r.value, fail: r.range }
    }
}

/// `num_put::do_put` for a `const void *`: `%p`, 16 upper-case hex digits
/// (8 on x86) with no prefix, padded as stage 3 says.
pub fn put_ptr(f: &Field, p: u64, out: &mut impl Sink) -> bool {
    let table = b"0123456789ABCDEF";
    let mut digits = [0u8; nt_types::pick(16, 8)];
    for (d, shift) in digits.iter_mut().rev().zip((0..).step_by(4)) {
        *d = table[((p >> shift) & 0xF) as usize];
    }
    padded(f, out, &[], digits.len(), |emit, _| emit(&digits))
}

/// Characters an integer field may hold before it is converted; a longer
/// field is a conversion failure (inferred, as [`FLOAT_FIELD_MAX`]).
pub const INT_FIELD_MAX: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum I {
    Start,
    Sign,
    /// A leading `0`.
    Zero,
    /// `0x` or `0X`.
    X,
    Digits,
}

/// Stage 2 of `num_get::do_get` for an integer ([facet.num.get.virtuals]):
/// a sign, then the digits of the stream's `basefield` (with `0x` for
/// `hex`); with no `basefield`, the C rules of `%i` (`0x` hexadecimal, a
/// leading `0` octal). The first character refused stays in the stream.
#[derive(Clone, Debug)]
pub struct IntField {
    buf: [u8; INT_FIELD_MAX],
    len: usize,
    too_long: bool,
    /// 0 (any), 8, 10 or 16, from `basefield`.
    base: u32,
    /// The base the digits are read in, once known.
    eff: u32,
    s: I,
}

/// The value stage 3 stores (its bits; signed values sign-extended), and
/// whether `failbit` is set.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IntParsed {
    pub value: u64,
    pub fail: bool,
}

impl IntField {
    /// A field read under the stream's format flags.
    pub fn new(flags: i32) -> IntField {
        let base = match flags & BASEFIELD {
            OCT => 8,
            HEX => 16,
            0 => 0,
            _ => 10,
        };
        IntField {
            buf: [0; INT_FIELD_MAX],
            len: 0,
            too_long: false,
            base,
            eff: if base == 0 { 10 } else { base },
            s: I::Start,
        }
    }

    fn digit(c: u8, base: u32) -> bool {
        (c as char).is_digit(base)
    }

    /// Take `c` into the field if it continues it.
    pub fn accept(&mut self, c: u8) -> bool {
        let next = match (self.s, c) {
            (I::Start, b'+' | b'-') => I::Sign,
            (I::Start | I::Sign, b'0') => {
                if self.base == 0 {
                    self.eff = 8;
                }
                I::Zero
            }
            (I::Start | I::Sign, _) if Self::digit(c, self.eff) => I::Digits,
            (I::Zero, b'x' | b'X') if self.base == 0 || self.base == 16 => {
                self.eff = 16;
                I::X
            }
            (I::Zero | I::X | I::Digits, _) if Self::digit(c, self.eff) => I::Digits,
            _ => return false,
        };
        self.s = next;
        if self.len < INT_FIELD_MAX {
            self.buf[self.len] = c;
            self.len += 1;
        } else {
            self.too_long = true;
        }
        true
    }

    /// Stage 3 as `strtoll` (`signed`) or `strtoull` of `bits` bits (32 or
    /// 64): zero and `failbit` unless the whole field converts; a value out
    /// of range saturates with `failbit`; a negated unsigned value wraps,
    /// as `strtoull` does.
    pub fn finish(&self, signed: bool, bits: u32) -> IntParsed {
        if !matches!(self.s, I::Zero | I::Digits) || self.too_long {
            return IntParsed { value: 0, fail: true };
        }
        let r = strto::int(|i| if i < self.len { u32::from(self.buf[i]) } else { 0 }, self.eff, signed, bits);
        if r.end != self.len {
            return IntParsed { value: 0, fail: true };
        }
        IntParsed { value: r.value, fail: r.overflow }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Buf {
        b: [u8; 512],
        n: usize,
        limit: usize,
    }

    impl Buf {
        fn new() -> Buf {
            Buf { b: [0; 512], n: 0, limit: usize::MAX }
        }
        fn text(&self) -> &str {
            core::str::from_utf8(&self.b[..self.n]).unwrap()
        }
    }

    impl Sink for Buf {
        fn put(&mut self, s: &[u8]) -> bool {
            for &c in s {
                if self.n >= self.limit {
                    return false;
                }
                self.b[self.n] = c;
                self.n += 1;
            }
            true
        }
    }

    fn field(flags: i32) -> Field {
        Field { flags, width: 0, precision: 6, fill: b' ' }
    }

    fn int(f: Field, v: Int) -> Buf {
        let mut b = Buf::new();
        assert!(put_int(&f, v, &mut b));
        b
    }

    fn flt(f: Field, x: f64) -> Buf {
        let mut b = Buf::new();
        assert!(put_float(&f, x, Rounding::NearestEven, &mut b));
        b
    }

    #[test]
    fn integers_follow_the_printf_conversions() {
        let dec = SKIPWS | DEC;
        assert_eq!(int(field(dec), Int::Signed(-42)).text(), "-42");
        assert_eq!(int(field(dec | SHOWPOS), Int::Signed(42)).text(), "+42");
        assert_eq!(int(field(dec | SHOWPOS), Int::Unsigned(42)).text(), "42");
        assert_eq!(int(field(dec), Int::Signed(i64::MIN)).text(), "-9223372036854775808");
        assert_eq!(int(field(dec), Int::Unsigned(u64::MAX)).text(), "18446744073709551615");
        assert_eq!(int(field(HEX), Int::Signed(255)).text(), "ff");
        assert_eq!(int(field(HEX | UPPERCASE | SHOWBASE), Int::Signed(255)).text(), "0XFF");
        assert_eq!(int(field(HEX | SHOWBASE), Int::Signed(0)).text(), "0");
        assert_eq!(int(field(OCT | SHOWBASE), Int::Signed(8)).text(), "010");
        assert_eq!(int(field(OCT | SHOWBASE), Int::Signed(0)).text(), "0");
        // A negative value in hex is its two's complement bits.
        assert_eq!(int(field(HEX), Int::Signed(-1)).text(), "ffffffffffffffff");
        assert_eq!(int(field(HEX), Int::Long(-1)).text(), "ffffffff");
        assert_eq!(int(field(DEC), Int::Long(-1)).text(), "-1");
        assert_eq!(int(field(DEC | SHOWPOS), Int::ULong(u32::MAX)).text(), "4294967295");
        // No basefield, or two bits of it, is decimal.
        assert_eq!(int(field(0), Int::Signed(7)).text(), "7");
        assert_eq!(int(field(HEX | OCT), Int::Signed(17)).text(), "17");
    }

    #[test]
    fn padding_follows_adjustfield() {
        let mut f = Field { flags: DEC, width: 6, precision: 6, fill: b'*' };
        assert_eq!(int(f, Int::Signed(-42)).text(), "***-42");
        f.flags = DEC | LEFT;
        assert_eq!(int(f, Int::Signed(-42)).text(), "-42***");
        f.flags = DEC | INTERNAL;
        assert_eq!(int(f, Int::Signed(-42)).text(), "-***42");
        f.flags = HEX | SHOWBASE | INTERNAL;
        assert_eq!(int(f, Int::Signed(255)).text(), "0x**ff");
        f.width = 2;
        assert_eq!(int(f, Int::Signed(255)).text(), "0xff");
        f.width = -5;
        assert_eq!(int(f, Int::Signed(255)).text(), "0xff");
        let b = Field { flags: BOOLALPHA | RIGHT, width: 7, precision: 6, fill: b'.' };
        let mut out = Buf::new();
        assert!(put_bool(&b, false, &mut out));
        assert_eq!(out.text(), "..false");
        let mut out = Buf::new();
        assert!(put_bool(&field(DEC), true, &mut out));
        assert_eq!(out.text(), "1");
    }

    #[test]
    fn floats_follow_the_printf_conversions() {
        assert_eq!(flt(field(DEC), 0.1).text(), "0.1");
        assert_eq!(flt(field(DEC), 1e21).text(), "1e+21");
        assert_eq!(flt(field(DEC), 100.0).text(), "100");
        assert_eq!(flt(field(DEC | SHOWPOINT), 100.0).text(), "100.000");
        assert_eq!(flt(field(FIXED), 2.5).text(), "2.500000");
        assert_eq!(flt(Field { precision: 0, ..field(FIXED) }, 2.5).text(), "2");
        assert_eq!(flt(field(SCIENTIFIC | UPPERCASE), 1234.5).text(), "1.234500E+03");
        assert_eq!(flt(field(FLOATFIELD), 1.0).text(), "0x1.0000000000000p+0");
        assert_eq!(flt(field(DEC | SHOWPOS), 3.0).text(), "+3");
        assert_eq!(flt(field(DEC), -0.0).text(), "-0");
        assert_eq!(flt(field(DEC), f64::INFINITY).text(), "inf");
        assert_eq!(flt(field(DEC | UPPERCASE), f64::NEG_INFINITY).text(), "-INF");
        assert_eq!(flt(Field { precision: -1, ..field(DEC) }, 1.0 / 3.0).text(), "0.333333");
        let f = Field { flags: DEC | INTERNAL, width: 8, precision: 3, fill: b'0' };
        assert_eq!(flt(f, -1.5).text(), "-00001.5");
    }

    #[test]
    fn a_failed_sink_reports_failure() {
        let mut b = Buf::new();
        b.limit = 2;
        assert!(!put_int(&field(DEC), Int::Signed(12345), &mut b));
        assert_eq!(b.text(), "12");
    }

    fn parse(s: &str) -> (Parsed, usize) {
        let mut f = FloatField::new();
        let mut n = 0;
        for &c in s.as_bytes() {
            if !f.accept(c) {
                break;
            }
            n += 1;
        }
        (f.finish(), n)
    }

    #[test]
    fn a_floating_field_stops_where_the_number_ends() {
        assert_eq!(parse("1.5e+3x"), (Parsed { value: 1500.0, fail: false }, 6));
        assert_eq!(parse("-0.25 "), (Parsed { value: -0.25, fail: false }, 5));
        assert_eq!(parse(".5"), (Parsed { value: 0.5, fail: false }, 2));
        assert_eq!(parse("0x1.8p1"), (Parsed { value: 3.0, fail: false }, 7));
        assert_eq!(parse("12abc"), (Parsed { value: 12.0, fail: false }, 2));
        // An incomplete field consumed characters but converts to nothing.
        assert_eq!(parse("1e"), (Parsed { value: 0.0, fail: true }, 2));
        assert_eq!(parse("-x"), (Parsed { value: 0.0, fail: true }, 1));
        assert_eq!(parse("."), (Parsed { value: 0.0, fail: true }, 1));
        assert_eq!(parse("inf"), (Parsed { value: 0.0, fail: true }, 0));
        assert_eq!(parse(""), (Parsed { value: 0.0, fail: true }, 0));
        let (p, _) = parse("1e999");
        assert!(p.fail && p.value == f64::INFINITY);
        assert!(is_space(b'\x0b') && is_space(b' ') && !is_space(b'x'));
    }

    fn iparse(flags: i32, s: &str, signed: bool, bits: u32) -> (IntParsed, usize) {
        let mut f = IntField::new(flags);
        let mut n = 0;
        for &c in s.as_bytes() {
            if !f.accept(c) {
                break;
            }
            n += 1;
        }
        (f.finish(signed, bits), n)
    }

    #[test]
    fn an_integer_field_follows_basefield() {
        let ok = |value: u64| IntParsed { value, fail: false };
        assert_eq!(iparse(DEC, "-42 ", true, 32), (ok((-42i64) as u64), 3));
        assert_eq!(iparse(DEC, "+7x", true, 64), (ok(7), 2));
        assert_eq!(iparse(DEC, "0x10", true, 64), (ok(0), 1));
        assert_eq!(iparse(HEX, "0x1Fg", false, 64), (ok(31), 4));
        assert_eq!(iparse(HEX, "ff", false, 64), (ok(255), 2));
        assert_eq!(iparse(OCT, "0178", false, 64), (ok(15), 3));
        // No basefield: the C rules of %i.
        assert_eq!(iparse(0, "0x1a", true, 64), (ok(26), 4));
        assert_eq!(iparse(0, "017", true, 64), (ok(15), 3));
        assert_eq!(iparse(0, "19", true, 64), (ok(19), 2));
        // Nothing, a lone sign or a bare 0x converts to nothing.
        assert_eq!(iparse(DEC, "", true, 64), (IntParsed { value: 0, fail: true }, 0));
        assert_eq!(iparse(DEC, "-", true, 64), (IntParsed { value: 0, fail: true }, 1));
        assert_eq!(iparse(HEX, "0x", true, 64), (IntParsed { value: 0, fail: true }, 2));
        // Out of range saturates with failbit; a negated unsigned wraps.
        assert_eq!(iparse(DEC, "99999999999", true, 32).0, IntParsed { value: i32::MAX as u64, fail: true });
        assert_eq!(iparse(DEC, "99999999999999999999", false, 64).0, IntParsed { value: u64::MAX, fail: true });
        assert_eq!(iparse(DEC, "-1", false, 64).0, ok(u64::MAX));
    }

    #[test]
    fn pointers_are_sixteen_hex_digits() {
        let mut b = Buf::new();
        assert!(put_ptr(&field(DEC), 0xABC, &mut b));
        assert_eq!(b.text(), "0000000000000ABC");
        let mut b = Buf::new();
        assert!(put_ptr(&Field { flags: LEFT, width: 18, precision: 6, fill: b'_' }, 1, &mut b));
        assert_eq!(b.text(), "0000000000000001__");
    }

    #[test]
    fn an_overlong_field_fails() {
        let mut f = FloatField::new();
        for _ in 0..FLOAT_FIELD_MAX + 1 {
            assert!(f.accept(b'1'));
        }
        assert!(f.finish().fail);
    }
}
