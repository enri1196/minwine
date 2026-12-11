//! Exact binary32/binary64 operations and certified reduction (D107, D122–D124).
//!
//! All arithmetic except the provider's square-root instruction uses integers.
//! A value is an encoding, not a host float: optimizer assumptions, host libm,
//! excess precision and the caller's FTZ/DAZ cannot change these algorithms.

mod analytic_constants;
mod big;
mod circular;
mod complex;
mod complex_analytic;
mod complex_precision;
pub mod control;
pub mod except_support;
pub mod fpieee;
pub mod polynomial;
pub mod private_class;
pub mod private_construct;
pub mod private_environment;
pub mod private_scale;
pub mod private_transcendental;
pub use complex::{ComplexFunction, complex_evaluate};
mod bessel;
mod elementary;
mod elementary_constants;
mod error_constants;
mod error_functions;
mod exp_fast;
mod exponential;
mod fixed;
mod gamma;
mod gamma_constants;
mod high_precision;
mod integer;
pub use integer::{fpclass, integer_as_double, integer_from_double, nan_payload, quotient32, quotient64};
mod logarithm;
mod logarithm_constants;
mod reduction;
mod reduction_constants;
mod wide;

pub use reduction::{Reduction, ReductionError, reduce_pi_2};

use big::Big;
use core::cmp::Ordering;

pub use crate::float::Rounding;

pub const INVALID: u32 = 1;
pub const DENORMAL: u32 = 2;
pub const DIVZERO: u32 = 4;
pub const OVERFLOW: u32 = 8;
pub const UNDERFLOW: u32 = 16;
pub const INEXACT: u32 = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Binary32,
    Binary64,
}

impl Format {
    pub const fn fraction(self) -> u32 {
        match self {
            Self::Binary32 => 23,
            Self::Binary64 => 52,
        }
    }

    pub const fn bias(self) -> i32 {
        match self {
            Self::Binary32 => 127,
            Self::Binary64 => 1023,
        }
    }

    pub const fn sign(self) -> u64 {
        match self {
            Self::Binary32 => 1 << 31,
            Self::Binary64 => 1 << 63,
        }
    }

    pub const fn infinity(self) -> u64 {
        match self {
            Self::Binary32 => 0x7f80_0000,
            Self::Binary64 => 0x7ff0_0000_0000_0000,
        }
    }

    pub const fn fraction_mask(self) -> u64 {
        (1 << self.fraction()) - 1
    }

    pub const fn quiet(self) -> u64 {
        1 << (self.fraction() - 1)
    }

    pub const fn magnitude(self, bits: u64) -> u64 {
        bits & (self.sign() - 1)
    }

    pub const fn is_nan(self, bits: u64) -> bool {
        self.magnitude(bits) > self.infinity()
    }

    pub const fn is_subnormal(self, bits: u64) -> bool {
        self.magnitude(bits) != 0 && self.magnitude(bits) < 1 << self.fraction()
    }

    fn negative(self, bits: u64) -> bool {
        bits & self.sign() != 0
    }

    fn signed(self, bits: u64, negative: bool) -> u64 {
        bits | if negative { self.sign() } else { 0 }
    }

    fn decode(self, bits: u64) -> (u64, i32) {
        let e = (self.magnitude(bits) >> self.fraction()) as i32;
        let fraction = bits & self.fraction_mask();
        if e == 0 {
            (fraction, 1 - self.bias() - self.fraction() as i32)
        } else {
            (fraction | 1 << self.fraction(), e - self.bias() - self.fraction() as i32)
        }
    }

    fn normalized(self, bits: u64) -> (u64, i32) {
        let (m, e) = self.decode(bits);
        let shift = m.leading_zeros() - (63 - self.fraction());
        (m << shift, e - shift as i32)
    }

    fn less(self, x: u64, y: u64) -> bool {
        if self.magnitude(x) == 0 && self.magnitude(y) == 0 {
            false
        } else if self.negative(x) != self.negative(y) {
            self.negative(x)
        } else if self.negative(x) {
            self.magnitude(x) > self.magnitude(y)
        } else {
            self.magnitude(x) < self.magnitude(y)
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Environment {
    pub rounding: Rounding,
    pub daz: bool,
    pub ftz: bool,
}

impl Environment {
    pub const NEAREST: Self = Self { rounding: Rounding::NearestEven, daz: false, ftz: false };

    pub fn from_mxcsr(mxcsr: u32) -> Self {
        Self { rounding: Rounding::from_mxcsr(mxcsr), daz: mxcsr & 0x40 != 0, ftz: mxcsr & 0x8000 != 0 }
    }

    fn input(self, f: Format, bits: u64) -> u64 {
        if self.daz && f.is_subnormal(bits) { bits & f.sign() } else { bits }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    None,
    Domain,
    Pole,
    Overflow,
    Underflow,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Outcome {
    pub bits: u64,
    /// `modf`'s integral part, a complex imaginary component, otherwise zero.
    pub extra: u64,
    /// `frexp`'s exponent or `remquo`'s signed low quotient bits.
    pub integer: i32,
    /// MXCSR-compatible exception deltas; never control bits.
    pub flags: u32,
    pub error: Error,
}

impl Outcome {
    pub const fn exact(bits: u64) -> Self {
        Self { bits, extra: 0, integer: 0, flags: 0, error: Error::None }
    }

    fn flags(bits: u64, flags: u32, error: Error) -> Self {
        Self { flags, error, ..Self::exact(bits) }
    }
}

/// Safe instruction access supplied by the embedding DLL or host harness.
/// `sqrt` is called only for positive finite nonzero inputs. It must round in
/// the requested mode, preserve caller controls and return observed deltas.
pub trait Operations {
    fn sqrt(&self, format: Format, bits: u64, rounding: Rounding) -> Outcome;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Function {
    Sqrt,
    Fma,
    Floor,
    Ceil,
    Trunc,
    Round,
    Nearbyint,
    Rint,
    Fmod,
    Remainder,
    Frexp,
    Ldexp,
    Modf,
    Fmin,
    Fmax,
    Fdim,
    Copysign,
    Nextafter,
    Fabs,
    Scalbn,
    Scalbln,
    Logb,
    Log,
    Log2,
    Log10,
    Log1p,
    Exp,
    Exp2,
    Expm1,
    Atan,
    Atan2,
    Asin,
    Acos,
    Cbrt,
    Hypot,
    Sinh,
    Cosh,
    Tanh,
    Asinh,
    Acosh,
    Atanh,
    Pow,
    Sin,
    Cos,
    Tan,
    Remquo,
    Ilogb,
    Lrint,
    Llrint,
    Lround,
    Llround,
    Erf,
    Erfc,
    Tgamma,
    Lgamma,
    J0,
    J1,
    Jn,
    Y0,
    Y1,
    Yn,
}

impl Function {
    pub const fn approximate(self) -> bool {
        matches!(
            self,
            Self::Log
                | Self::Log2
                | Self::Log10
                | Self::Log1p
                | Self::Exp
                | Self::Exp2
                | Self::Expm1
                | Self::Atan
                | Self::Atan2
                | Self::Asin
                | Self::Acos
                | Self::Cbrt
                | Self::Hypot
                | Self::Sinh
                | Self::Cosh
                | Self::Tanh
                | Self::Asinh
                | Self::Acosh
                | Self::Atanh
                | Self::Pow
                | Self::Sin
                | Self::Cos
                | Self::Tan
                | Self::Erf
                | Self::Erfc
                | Self::Tgamma
                | Self::Lgamma
                | Self::J0
                | Self::J1
                | Self::Jn
                | Self::Y0
                | Self::Y1
                | Self::Yn
        )
    }

    /// Integer return encodings live in Outcome.bits, sign-extended to u64.
    pub const fn integer_width(self) -> Option<u32> {
        match self {
            Self::Ilogb | Self::Lrint | Self::Lround => Some(32),
            Self::Llrint | Self::Llround => Some(64),
            _ => None,
        }
    }

    pub const fn takes_exponent(self) -> bool {
        matches!(self, Self::Ldexp | Self::Scalbn | Self::Scalbln)
    }

    pub const fn takes_order(self) -> bool {
        matches!(self, Self::Jn | Self::Yn)
    }

    pub const fn arity(self) -> usize {
        match self {
            Self::Fma => 3,
            Self::Fmod
            | Self::Remainder
            | Self::Fmin
            | Self::Fmax
            | Self::Fdim
            | Self::Copysign
            | Self::Nextafter
            | Self::Atan2
            | Self::Hypot
            | Self::Pow
            | Self::Remquo => 2,
            _ => 1,
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::Sqrt => "sqrt",
            Self::Fma => "fma",
            Self::Floor => "floor",
            Self::Ceil => "ceil",
            Self::Trunc => "trunc",
            Self::Round => "round",
            Self::Nearbyint => "nearbyint",
            Self::Rint => "rint",
            Self::Fmod => "fmod",
            Self::Remainder => "remainder",
            Self::Frexp => "frexp",
            Self::Ldexp => "ldexp",
            Self::Modf => "modf",
            Self::Fmin => "fmin",
            Self::Fmax => "fmax",
            Self::Fdim => "fdim",
            Self::Copysign => "copysign",
            Self::Nextafter => "nextafter",
            Self::Fabs => "fabs",
            Self::Scalbn => "scalbn",
            Self::Scalbln => "scalbln",
            Self::Logb => "logb",
            Self::Log => "log",
            Self::Log2 => "log2",
            Self::Log10 => "log10",
            Self::Log1p => "log1p",
            Self::Exp => "exp",
            Self::Exp2 => "exp2",
            Self::Expm1 => "expm1",
            Self::Atan => "atan",
            Self::Atan2 => "atan2",
            Self::Asin => "asin",
            Self::Acos => "acos",
            Self::Cbrt => "cbrt",
            Self::Hypot => "hypot",
            Self::Sinh => "sinh",
            Self::Cosh => "cosh",
            Self::Tanh => "tanh",
            Self::Asinh => "asinh",
            Self::Acosh => "acosh",
            Self::Atanh => "atanh",
            Self::Pow => "pow",
            Self::Sin => "sin",
            Self::Cos => "cos",
            Self::Tan => "tan",
            Self::Remquo => "remquo",
            Self::Ilogb => "ilogb",
            Self::Lrint => "lrint",
            Self::Llrint => "llrint",
            Self::Lround => "lround",
            Self::Llround => "llround",
            Self::Erf => "erf",
            Self::Erfc => "erfc",
            Self::Tgamma => "tgamma",
            Self::Lgamma => "lgamma",
            Self::J0 => "j0",
            Self::J1 => "j1",
            Self::Jn => "jn",
            Self::Y0 => "y0",
            Self::Y1 => "y1",
            Self::Yn => "yn",
        }
    }
}

/// Representation-only sign reversal; preserves NaN payload/signaling bits.
pub fn change_sign(format: Format, bits: u64) -> u64 {
    let bits = if format == Format::Binary32 { bits & 0xffff_ffff } else { bits };
    bits ^ format.sign()
}

/// Representation-only finite classification, independent of FTZ/DAZ.
pub fn is_finite(format: Format, bits: u64) -> bool {
    let bits = if format == Format::Binary32 { bits & 0xffff_ffff } else { bits };
    format.magnitude(bits) < format.infinity()
}

fn invalid(f: Format) -> Outcome {
    Outcome::flags(f.sign() | f.infinity() | f.quiet(), INVALID, Error::Domain)
}

fn nan(f: Format, args: &[u64]) -> Option<Outcome> {
    let first = args.iter().copied().find(|&a| f.is_nan(a))?;
    let flags = if args.iter().any(|&a| f.is_nan(a) && a & f.quiet() == 0) { INVALID } else { 0 };
    Some(Outcome::flags(first | f.quiet(), flags, Error::None))
}

fn increment(mode: Rounding, neg: bool, value: u64, half: bool, sticky: bool) -> bool {
    match mode {
        Rounding::NearestEven => half && (sticky || value & 1 != 0),
        Rounding::NearestAway => half,
        Rounding::Up => !neg && (half || sticky),
        Rounding::Down => neg && (half || sticky),
        Rounding::TowardZero => false,
    }
}

fn overflow(f: Format, neg: bool, mode: Rounding) -> Outcome {
    let infinite = match mode {
        Rounding::NearestEven | Rounding::NearestAway => true,
        Rounding::Up => !neg,
        Rounding::Down => neg,
        Rounding::TowardZero => false,
    };
    Outcome::flags(f.signed(f.infinity() - u64::from(!infinite), neg), OVERFLOW | INEXACT, Error::Overflow)
}

/// Round an exact magnitude times 2^exponent once. Tininess is after rounding.
fn pack(f: Format, value: &Big, exponent: i32, neg: bool, mode: Rounding) -> Outcome {
    let bits = value.bits() as i32;
    if bits == 0 {
        return Outcome::exact(f.signed(0, neg));
    }
    let top = bits - 1 + exponent;
    if top > f.bias() {
        return overflow(f, neg, mode);
    }
    let unit = top.max(1 - f.bias()) - f.fraction() as i32;
    let cut = unit - exponent;
    let (mut significand, half, sticky) = if cut > 0 {
        (value.shifted(cut as usize), value.bit(cut as usize - 1), value.sticky(cut as usize - 1))
    } else {
        (value.shifted(0) << (-cut as u32), false, false)
    };
    let inexact = half || sticky;
    if increment(mode, neg, significand, half, sticky) {
        significand += 1;
    }
    let mut e = unit + f.fraction() as i32;
    if significand >= 2 << f.fraction() {
        significand >>= 1;
        e += 1;
    }
    if e > f.bias() {
        return overflow(f, neg, mode);
    }
    let magnitude = if significand < 1 << f.fraction() {
        significand
    } else {
        ((e + f.bias()) as u64) << f.fraction() | (significand & f.fraction_mask())
    };
    let tiny = magnitude < 1 << f.fraction();
    Outcome::flags(
        f.signed(magnitude, neg),
        if inexact { INEXACT | if tiny { UNDERFLOW } else { 0 } } else { 0 },
        if inexact && tiny { Error::Underflow } else { Error::None },
    )
}

fn small(f: Format, m: u128, e: i32, neg: bool, rounding: Rounding) -> Outcome {
    pack(f, &Big::new(m, 0), e, neg, rounding)
}

/// Controlled format conversion for ABI marshalling. This avoids an ordinary
/// Rust float cast changing caller flags/trapping before final publication.
pub fn convert(from: Format, to: Format, bits: u64, environment: Environment) -> Outcome {
    let bits = if from == Format::Binary32 { bits & 0xffff_ffff } else { bits };
    if from == to {
        return Outcome::exact(bits);
    }
    let neg = from.negative(bits);
    if from.is_nan(bits) {
        let fraction = bits & from.fraction_mask();
        let payload = if from.fraction() < to.fraction() {
            fraction << (to.fraction() - from.fraction())
        } else {
            fraction >> (from.fraction() - to.fraction())
        };
        return Outcome::flags(
            to.signed(to.infinity() | to.quiet() | payload, neg),
            if bits & from.quiet() == 0 { INVALID } else { 0 },
            Error::None,
        );
    }
    if from.magnitude(bits) == from.infinity() {
        return Outcome::exact(to.signed(to.infinity(), neg));
    }
    let bits = environment.input(from, bits);
    let (m, exponent) = from.decode(bits);
    let mut out = small(to, u128::from(m), exponent, neg, environment.rounding);
    if environment.ftz && to.is_subnormal(out.bits) {
        out.bits &= to.sign();
        out.flags |= UNDERFLOW | INEXACT;
        out.error = Error::Underflow;
    }
    out
}

fn integral(f: Format, x: u64, mode: Rounding, inexact_flag: bool) -> Outcome {
    let (m, e) = f.decode(x);
    if e >= 0 || m == 0 {
        return Outcome::exact(x);
    }
    let cut = (-e) as u32;
    let value = if cut < 64 { m >> cut } else { 0 };
    let half = cut <= 64 && m & (1 << (cut - 1)) != 0;
    let sticky = if cut >= 64 { m != 0 && !half } else { m & ((1 << (cut - 1)) - 1) != 0 };
    let q = value + u64::from(increment(mode, f.negative(x), value, half, sticky));
    let mut out = small(f, u128::from(q), 0, f.negative(x), Rounding::NearestEven);
    if inexact_flag && (half || sticky) {
        out.flags |= INEXACT;
    }
    out
}

fn fused(f: Format, x: u64, y: u64, z: u64, mode: Rounding) -> Outcome {
    let ax = f.magnitude(x);
    let ay = f.magnitude(y);
    let az = f.magnitude(z);
    let neg = f.negative(x ^ y);
    let bad_product = (ax == 0 && ay == f.infinity()) || (ay == 0 && ax == f.infinity());
    if let Some(mut out) = nan(f, &[x, y, z]) {
        if bad_product {
            out.flags |= INVALID;
            out.error = Error::Domain;
        }
        return out;
    }
    if bad_product {
        return invalid(f);
    }
    if ax == f.infinity() || ay == f.infinity() {
        return if az == f.infinity() && neg != f.negative(z) {
            invalid(f)
        } else {
            Outcome::exact(f.signed(f.infinity(), neg))
        };
    }
    if az == f.infinity() {
        return Outcome::exact(z);
    }
    let (mx, ex) = f.decode(x);
    let (my, ey) = f.decode(y);
    let (mz, ez) = f.decode(z);
    let exponent = (ex + ey).min(ez);
    let mut product = Big::new(u128::from(mx) * u128::from(my), (ex + ey - exponent) as usize);
    let mut addend = Big::new(u128::from(mz), (ez - exponent) as usize);
    let sign = if neg == f.negative(z) {
        product.add(&addend);
        neg
    } else {
        match product.cmp(&addend) {
            Ordering::Greater => {
                product.sub(&addend);
                neg
            }
            Ordering::Less => {
                addend.sub(&product);
                product = addend;
                f.negative(z)
            }
            Ordering::Equal => {
                product.sub(&addend);
                mode == Rounding::Down
            }
        }
    };
    pack(f, &product, exponent, sign, mode)
}

fn residual(f: Format, x: u64, y: u64, nearest: bool, quotient: bool) -> Outcome {
    if f.magnitude(x) == f.infinity() || f.magnitude(y) == 0 {
        return invalid(f);
    }
    if f.magnitude(x) == 0 || f.magnitude(y) == f.infinity() {
        return Outcome::exact(x);
    }
    let (mut r, ex) = f.normalized(x);
    let (d, ey) = f.normalized(y);
    let mut odd = false;
    let mut low = 0i32;
    let mut e = ey;
    if ex >= ey {
        for k in (0..=(ex - ey)).rev() {
            odd = r >= d;
            low = ((low << 1) | i32::from(odd)) & 7;
            if odd {
                r -= d;
            }
            if k != 0 {
                r <<= 1;
            }
        }
    } else {
        e = ex;
    }
    let adjust = nearest && if ex >= ey { r * 2 > d || (r * 2 == d && odd) } else { ex == ey - 1 && r > d };
    let mut neg = f.negative(x);
    if adjust {
        low = (low + 1) & 7;
        r = if ex >= ey { d - r } else { 2 * d - r };
        neg = !neg;
    }
    let mut out = small(f, u128::from(r), e, neg, Rounding::NearestEven);
    if quotient {
        out.integer = if f.negative(x ^ y) { -low } else { low };
    }
    out
}

fn decomposition(f: Format, x: u64, fraction: bool) -> Outcome {
    if f.magnitude(x) == 0 {
        return Outcome { extra: if fraction { x } else { 0 }, ..Outcome::exact(x) };
    }
    if fraction {
        let integer = integral(f, x, Rounding::TowardZero, false).bits;
        if integer == x {
            return Outcome { extra: integer, ..Outcome::exact(x & f.sign()) };
        }
        let (m, e) = f.decode(x);
        let cut = (-e) as u32;
        let rem = if cut >= 64 { m } else { m & ((1 << cut) - 1) };
        Outcome { extra: integer, ..small(f, u128::from(rem), e, f.negative(x), Rounding::NearestEven) }
    } else {
        let (m, e) = f.normalized(x);
        Outcome {
            integer: e + f.fraction() as i32 + 1,
            ..Outcome::exact(f.signed(((f.bias() - 1) as u64) << f.fraction() | (m & f.fraction_mask()), f.negative(x)))
        }
    }
}

fn stepping(f: Format, x: u64, y: u64) -> Outcome {
    if x == y || (f.magnitude(x) == 0 && f.magnitude(y) == 0) {
        return Outcome::exact(y);
    }
    let next = if f.magnitude(x) == 0 {
        (y & f.sign()) | 1
    } else if f.less(x, y) != f.negative(x) {
        x + 1
    } else {
        x - 1
    };
    if f.magnitude(x) < f.infinity() && f.magnitude(next) == f.infinity() {
        Outcome::flags(next, OVERFLOW | INEXACT, Error::Overflow)
    } else if f.magnitude(next) < 1 << f.fraction() {
        Outcome::flags(next, UNDERFLOW | INEXACT, Error::Underflow)
    } else {
        Outcome::exact(next)
    }
}

/// Evaluate one operation. `integer` is the `ldexp` exponent; unused slots in
/// `args` must be zero. Binary32 encodings occupy the low 32 bits.
pub fn evaluate<O: Operations>(
    format: Format,
    function: Function,
    mut args: [u64; 3],
    integer: i32,
    environment: Environment,
    operations: &O,
) -> Outcome {
    let f = format;
    if f == Format::Binary32 {
        args = args.map(|v| v & 0xffff_ffff);
    }
    let [x, y, _] = args;
    if function.integer_width().is_some() {
        return integer::conversion(f, function, environment.input(f, x), environment.rounding);
    }
    if function == Function::Fabs {
        return Outcome::exact(f.magnitude(x));
    }
    if function == Function::Copysign {
        return Outcome::exact(f.magnitude(x) | (y & f.sign()));
    }
    if matches!(function, Function::Fmin | Function::Fmax) {
        if f.is_nan(x) {
            return Outcome::exact(if f.is_nan(y) { x | f.quiet() } else { y });
        }
        if f.is_nan(y) {
            return Outcome::exact(x);
        }
        if f.magnitude(x) == 0 && f.magnitude(y) == 0 {
            return Outcome::exact(if function == Function::Fmin { x | y } else { x & y });
        }
        return Outcome::exact(if f.less(x, y) == (function == Function::Fmin) { x } else { y });
    }
    if function == Function::Pow {
        // Arithmetic signaling NaNs are quieted before quiet-NaN identities.
        if args[..2].iter().any(|&a| f.is_nan(a) && a & f.quiet() == 0) {
            return nan(f, &args[..2]).expect("signaling operand");
        }
        let one = (f.bias() as u64) << f.fraction();
        if f.magnitude(y) == 0 || x == one {
            return Outcome::exact(one);
        }
    }
    if function == Function::Hypot
        && (f.magnitude(x) == f.infinity() || f.magnitude(y) == f.infinity())
        && !args[..2].iter().any(|&a| f.is_nan(a) && a & f.quiet() == 0)
    {
        return Outcome::exact(f.infinity());
    }
    if function != Function::Fma
        && let Some(mut out) = nan(f, &args[..function.arity()])
    {
        if function == Function::Modf {
            out.extra = out.bits;
        }
        return out;
    }
    if function == Function::Nextafter {
        return stepping(f, x, y);
    }
    let arithmetic = !matches!(function, Function::Frexp | Function::Modf);
    if arithmetic {
        args = args.map(|v| environment.input(f, v));
    }
    let [x, y, z] = args;
    let infinite = f.magnitude(x) == f.infinity();
    let mut out = match function {
        Function::Fma => fused(f, x, y, z, environment.rounding),
        Function::Sqrt if f.magnitude(x) == 0 => Outcome::exact(x),
        Function::Sqrt if f.negative(x) => invalid(f),
        Function::Sqrt if infinite => Outcome::exact(x),
        Function::Sqrt => operations.sqrt(f, x, environment.rounding),
        Function::Floor | Function::Ceil | Function::Trunc | Function::Round | Function::Nearbyint | Function::Rint => {
            if infinite {
                Outcome::exact(x)
            } else {
                let mode = match function {
                    Function::Floor => Rounding::Down,
                    Function::Ceil => Rounding::Up,
                    Function::Trunc => Rounding::TowardZero,
                    Function::Round => Rounding::NearestAway,
                    _ => environment.rounding,
                };
                integral(f, x, mode, function == Function::Rint)
            }
        }
        Function::Fmod | Function::Remainder | Function::Remquo => {
            residual(f, x, y, function != Function::Fmod, function == Function::Remquo)
        }
        Function::Frexp if infinite => Outcome::exact(x),
        Function::Modf if infinite => Outcome { extra: x, ..Outcome::exact(x & f.sign()) },
        Function::Frexp | Function::Modf => decomposition(f, x, function == Function::Modf),
        Function::Ldexp | Function::Scalbn | Function::Scalbln if infinite || f.magnitude(x) == 0 => Outcome::exact(x),
        Function::Ldexp | Function::Scalbn | Function::Scalbln => {
            let (m, e) = f.decode(x);
            small(
                f,
                u128::from(m),
                (i64::from(e) + i64::from(integer)).clamp(-8192, 8192) as i32,
                f.negative(x),
                environment.rounding,
            )
        }
        Function::Log | Function::Log2 | Function::Log10 | Function::Log1p => {
            logarithm::logarithm(f, function, x, environment.rounding)
        }
        Function::Erf | Function::Erfc => error_functions::error_function(f, function, x, environment.rounding),
        Function::Tgamma | Function::Lgamma => gamma::gamma(f, function, x, environment.rounding),
        Function::J0 | Function::J1 | Function::Jn | Function::Y0 | Function::Y1 | Function::Yn => {
            bessel::bessel(f, function, x, integer, environment.rounding)
        }
        Function::Exp | Function::Exp2 | Function::Expm1 => {
            exponential::exponential(f, function, x, environment.rounding)
        }
        Function::Atan
        | Function::Atan2
        | Function::Asin
        | Function::Acos
        | Function::Cbrt
        | Function::Hypot
        | Function::Sinh
        | Function::Cosh
        | Function::Tanh
        | Function::Asinh
        | Function::Acosh
        | Function::Atanh
        | Function::Pow => elementary::elementary(f, function, x, y, environment.rounding),
        Function::Sin | Function::Cos | Function::Tan => circular::circular(f, function, x, environment.rounding),
        Function::Logb if infinite => Outcome::exact(f.infinity()),
        Function::Logb if f.magnitude(x) == 0 => Outcome::flags(f.sign() | f.infinity(), DIVZERO, Error::Pole),
        Function::Logb => {
            let (m, e) = f.decode(x);
            let exponent = e + 63 - m.leading_zeros() as i32;
            small(f, u128::from(exponent.unsigned_abs()), 0, exponent < 0, environment.rounding)
        }
        Function::Fdim => {
            if f.less(y, x) {
                fused(f, x, (f.bias() as u64) << f.fraction(), y ^ f.sign(), environment.rounding)
            } else {
                Outcome::exact(0)
            }
        }
        Function::Fabs
        | Function::Copysign
        | Function::Fmin
        | Function::Fmax
        | Function::Nextafter
        | Function::Ilogb
        | Function::Lrint
        | Function::Llrint
        | Function::Lround
        | Function::Llround => unreachable!(),
    };
    if arithmetic && environment.ftz && f.is_subnormal(out.bits) {
        out.bits &= f.sign();
        out.flags |= UNDERFLOW | INEXACT;
        out.error = Error::Underflow;
    }
    out
}

#[cfg(test)]
mod tests;
