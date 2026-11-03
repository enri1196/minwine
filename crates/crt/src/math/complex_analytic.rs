//! Original cancellation-free principal complex root, D139.
use super::{ComplexFunction, Format, Function, Outcome, Rounding, elementary, exponential::finish, nan, wide::Wide};
use super::{
    analytic_constants,
    complex_precision::{self, Complex},
    high_precision::High,
};
use core::cmp::Ordering;

// D143 exact degree-four dyadic comparison, including corrections below the
// normalized working precision. The accumulator is fixed-size and stack-only.
const LOW: i32 = -4352;
const LIMBS: usize = 112;

fn full_product(a: u128, b: u128) -> [u64; 4] {
    let x = [a as u64, (a >> 64) as u64];
    let y = [b as u64, (b >> 64) as u64];
    let mut out = [0u64; 4];
    for i in 0..2 {
        let mut carry = 0u128;
        for (j, value) in y.into_iter().enumerate() {
            let product = u128::from(x[i]) * u128::from(value) + u128::from(out[i + j]) + carry;
            out[i + j] = product as u64;
            carry = product >> 64;
        }
        out[i + 2] = carry as u64;
    }
    out
}

fn add_word(sum: &mut [u64; LIMBS], mut index: usize, mut word: u64) {
    while word != 0 {
        let (value, carry) = sum[index].overflowing_add(word);
        sum[index] = value;
        word = u64::from(carry);
        index += 1;
    }
}

fn add_term(sum: &mut [u64; LIMBS], coefficient: [u64; 4], exponent: i32) {
    let shift = exponent - LOW;
    debug_assert!(shift >= 0);
    let index = shift as usize / 64;
    let bits = shift as u32 % 64;
    for (i, word) in coefficient.into_iter().enumerate() {
        add_word(sum, index + i, word << bits);
        if bits != 0 {
            add_word(sum, index + i + 1, word >> (64 - bits));
        }
    }
}

fn compare_component(f: Format, input: [u64; 2], imaginary: bool, mantissa: u64, exponent: i32) -> Ordering {
    if mantissa == 0 {
        return Ordering::Less; // b!=0, so both mathematical components are positive.
    }
    let (a, ae) = f.decode(input[0]);
    let (b, be) = f.decode(input[1]);
    let square = u128::from(mantissa) * u128::from(mantissa);
    let mut positive = [0u64; LIMBS];
    let mut negative = [0u64; LIMBS];
    add_term(&mut positive, full_product(square, square), 4 * exponent + 2);
    let a_negative = f.negative(input[0]) != imaginary;
    add_term(
        if a_negative { &mut positive } else { &mut negative },
        full_product(u128::from(a), square),
        ae + 2 * exponent + 2,
    );
    add_term(&mut negative, full_product(u128::from(b), u128::from(b)), 2 * be);
    positive.iter().rev().cmp(negative.iter().rev())
}

fn boundary_component(
    f: Format,
    input: [u64; 2],
    imaginary: bool,
    value: Wide,
    mode: Rounding,
    negative: bool,
) -> Outcome {
    let approximate = value.pack_signed(f, mode, negative);
    let bits = f.magnitude(approximate.bits);
    let normal = 1 << f.fraction();
    if bits > 2 && bits.abs_diff(normal) > 2 {
        return finish(f, approximate);
    }
    let compare = |bits| {
        let (mantissa, exponent) = f.decode(bits);
        compare_component(f, input, imaginary, mantissa, exponent)
    };
    let upper_bound = ((f.bias() + (f.bias() + 3) / 2) as u64) << f.fraction();
    let (mut lower, mut upper) = match compare(bits) {
        Ordering::Equal => return Outcome::exact(f.signed(bits, negative)),
        Ordering::Less => {
            let next = bits + 1;
            (bits, if compare(next).is_lt() { upper_bound } else { next })
        }
        Ordering::Greater => {
            let previous = bits.saturating_sub(1);
            (if compare(previous).is_gt() { 0 } else { previous }, bits)
        }
    };
    while upper - lower > 1 {
        let midpoint = lower + (upper - lower) / 2;
        match compare(midpoint) {
            Ordering::Less => lower = midpoint,
            Ordering::Greater => upper = midpoint,
            Ordering::Equal => return Outcome::exact(f.signed(midpoint, negative)),
        }
    }
    if compare(upper).is_eq() {
        return Outcome::exact(f.signed(upper, negative));
    }
    if lower != 0 && compare(lower).is_eq() {
        return Outcome::exact(f.signed(lower, negative));
    }
    let magnitude_mode = if negative {
        match mode {
            Rounding::Up => Rounding::Down,
            Rounding::Down => Rounding::Up,
            mode => mode,
        }
    } else {
        mode
    };
    let result = match magnitude_mode {
        Rounding::Down | Rounding::TowardZero => lower,
        Rounding::Up => upper,
        Rounding::NearestEven | Rounding::NearestAway => {
            let (a, ae) = f.decode(lower);
            let (b, be) = f.decode(upper);
            let exponent = ae.min(be);
            let mantissa = (a << (ae - exponent)) + (b << (be - exponent));
            match compare_component(f, input, imaginary, mantissa, exponent - 1) {
                Ordering::Less => upper,
                Ordering::Greater => lower,
                Ordering::Equal => {
                    if magnitude_mode == Rounding::NearestAway || lower & 1 != 0 {
                        upper
                    } else {
                        lower
                    }
                }
            }
        }
    };
    let tiny = result < normal;
    Outcome::flags(
        f.signed(result, negative),
        super::INEXACT | if tiny { super::UNDERFLOW } else { 0 },
        if tiny { super::Error::Underflow } else { super::Error::None },
    )
}

/// The fractional position of a finite nonzero value: an integer's parity, or
/// the integer part of an exact half-integer. `None` for any other fraction.
fn integral_class(f: Format, bits: u64) -> Option<(bool, bool)> {
    let magnitude = f.magnitude(bits);
    let exponent = (magnitude >> f.fraction()) as i32 - f.bias();
    if magnitude >> f.fraction() == 0 || exponent < -1 {
        return None;
    }
    let mantissa = (magnitude & f.fraction_mask()) | (1 << f.fraction());
    let fractional = f.fraction() as i32 - exponent;
    if fractional <= 0 {
        return Some((false, fractional == 0 && mantissa & 1 != 0));
    }
    let fractional = fractional as u32;
    let below = mantissa & ((1 << fractional) - 1);
    let odd = fractional < 64 && (mantissa >> fractional) & 1 != 0;
    if below == 0 {
        Some((false, odd))
    } else if below == 1 << (fractional - 1) {
        Some((true, odd))
    } else {
        None
    }
}

// Digits of the wide working precision trusted to hold an exact power.
const POWER_DIGITS: i32 = 2500;

/// Digits from the top of the larger component to the lowest set bit of either.
fn bit_span(f: Format, a: [u64; 2]) -> i32 {
    let position = |bits: u64| (f.magnitude(bits) >> f.fraction()).max(1) as i32 - f.bias();
    let lowest = |bits: u64| {
        let magnitude = f.magnitude(bits);
        let explicit = if magnitude >> f.fraction() == 0 {
            magnitude
        } else {
            (magnitude & f.fraction_mask()) | (1 << f.fraction())
        };
        position(bits) - f.fraction() as i32 + explicit.trailing_zeros() as i32
    };
    let nonzero = a.into_iter().filter(|&bits| f.magnitude(bits) != 0);
    let top = nonzero.clone().map(position).max().unwrap_or(0);
    let bottom = nonzero.map(lowest).min().unwrap_or(0);
    top - bottom + 1
}

/// IEEE sum of two signed values: only two negative zeros sum to a negative zero.
fn signed_sum<const N: usize>(p: High<N>, q: High<N>) -> High<N> {
    let sum = p.add(q);
    if sum.is_zero() { High::ZERO.with_sign(p.is_zero() && q.is_zero() && p.negative && q.negative) } else { sum }
}

fn signed_product<const N: usize>(a: Complex<N>, b: Complex<N>) -> Complex<N> {
    Complex(signed_sum(a.0.mul(b.0), a.1.mul(b.1).negate()), signed_sum(a.0.mul(b.1), a.1.mul(b.0)))
}

/// A nonzero integer exponent evaluated by repeated multiplication: small
/// enough to stay accurate, or any exponent whose exact power fits the digits.
fn small_integer(f: Format, a: [u64; 2], bits: u64) -> Option<i32> {
    let magnitude = f.magnitude(bits);
    let exponent = (magnitude >> f.fraction()) as i32 - f.bias();
    if magnitude >> f.fraction() == 0 || !(0..12).contains(&exponent) {
        return None;
    }
    let mantissa = (magnitude & f.fraction_mask()) | (1 << f.fraction());
    let fractional = f.fraction() as i32 - exponent;
    if fractional < 0 || mantissa & ((1u64 << fractional) - 1) != 0 {
        return None;
    }
    let count = (mantissa >> fractional) as i32;
    (count <= 48 || bit_span(f, a).saturating_mul(count) <= POWER_DIGITS).then_some(if f.negative(bits) {
        -count
    } else {
        count
    })
}

fn perfect_square(f: Format, magnitude: u64) -> bool {
    let biased = magnitude >> f.fraction();
    let explicit = if biased == 0 { magnitude } else { (magnitude & f.fraction_mask()) | (1 << f.fraction()) };
    let shift = explicit.trailing_zeros();
    let odd = explicit >> shift;
    let scale = biased.max(1) as i32 - f.bias() - f.fraction() as i32 + shift as i32;
    let (mut root, mut next) = (odd, odd.div_ceil(2));
    while next < root {
        root = next;
        next = (root + odd / root) / 2;
    }
    scale % 2 == 0 && root * root == odd
}

/// D162: a nonzero real base with a nonzero real exponent has a real or (for a
/// negative base and half-integer exponent) imaginary result. The magnitude is
/// the certified scalar power, keeping exact and tiny results exact. Any other
/// fraction with a negative base returns `None` for the general phase path.
fn real_power(f: Format, a: [u64; 2], b: [u64; 2], mode: Rounding) -> Option<(Outcome, Outcome)> {
    let one = (f.bias() as u64) << f.fraction();
    let magnitude = f.magnitude(a[0]);
    let class = if f.negative(a[0]) { Some(integral_class(f, b[0])?) } else { None };
    let result_negative = match class {
        Some((false, odd)) => odd,
        Some((true, odd)) => odd ^ f.negative(b[0]) ^ f.negative(a[1]),
        None => false,
    };
    let rounding = match mode {
        Rounding::Down if result_negative => Rounding::Up,
        Rounding::Up if result_negative => Rounding::Down,
        other => other,
    };
    let mut value = elementary::elementary(f, Function::Pow, magnitude, b[0], rounding);
    if result_negative {
        value.bits |= f.sign();
    }
    if let Some((true, odd)) = class {
        return Some((Outcome::exact(if odd && perfect_square(f, magnitude) { f.sign() } else { 0 }), value));
    }
    // The phase is Re(Log x)*Im(y) + Im(Log x)*Re(y) with both terms signed zeros.
    let below_one = magnitude < one;
    let scaled = (magnitude != one).then(|| {
        let logarithm = complex_precision::logarithm(High::<6>::from_wide(Wide::from_bits(f, magnitude)));
        logarithm.mul(High::from_wide(Wide::from_bits(f, b[0]))).abs()
    });
    let extreme = scaled.is_some_and(|value| value.cmp_abs(High::integer(EXTREME_GROWTH)).is_gt());
    let modulus_term = below_one ^ f.negative(b[1]);
    let negative = if extreme {
        false
    } else {
        match (class, magnitude == one) {
            (Some(_), true) => true,
            (Some((_, odd)), false) => modulus_term ^ odd,
            (None, true) => (f.negative(b[0]) ^ f.negative(a[1])) || mode == Rounding::Down,
            (None, false) => modulus_term && (f.negative(b[0]) ^ f.negative(a[1])),
        }
    };
    Some((value, Outcome::exact(if negative { f.sign() } else { 0 })))
}

/// D162: the zero sign of z^(+-0 +- i0) for a finite base, from the comparison
/// of the exact |z|^2 with one.
fn zero_exponent_sign(f: Format, a: [u64; 2], b: [u64; 2], mode: Rounding) -> bool {
    if f.magnitude(a[0]) == 0 && f.magnitude(a[1]) == 0 {
        return false;
    }
    let h = |bits| High::<40>::from_wide(Wide::from_bits(f, bits));
    let (x, y) = (h(f.magnitude(a[0])), h(f.magnitude(a[1])));
    let order = x.mul(x).add(y.mul(y)).cmp_abs(High::one());
    let selected = match order {
        Ordering::Less => !f.negative(b[1]),
        Ordering::Equal => f.negative(a[1]) != f.negative(b[0]),
        Ordering::Greater => f.negative(b[1]),
    };
    selected || mode == Rounding::Down
}

// The certified reference's extreme-power certificate starts above this growth.
const EXTREME_GROWTH: i32 = 32768;

fn finite<const N: usize>(
    f: Format,
    fun: ComplexFunction,
    a: [u64; 2],
    b: [u64; 2],
    mode: Rounding,
) -> (Outcome, Outcome) {
    let h = |bits| High::<N>::from_wide(Wide::from_bits(f, bits));
    let z = Complex(h(a[0]), h(a[1]));
    let times_i = |z: Complex<N>| Complex(z.1.negate(), z.0);
    let sinhcosh = |z: Complex<N>, phase: u64| {
        // Compute e^|a| and its reciprocal together to avoid cancellation in
        // sinh for tiny a: the defining odd series supplies that component.
        let e = complex_precision::exponential(z.0.abs());
        let reciprocal = High::one().div(e);
        let ch = e.add(reciprocal).scale(-1);
        let sh = if z.0.abs().exponent < -1 {
            let square = z.0.mul(z.0);
            let mut term = z.0;
            let mut sum = z.0;
            for k in 1..(N * 8 + 32) {
                term = term.mul(square).div_int((2 * k * (2 * k + 1)) as u32);
                let next = sum.add(term);
                if next == sum {
                    break;
                }
                sum = next;
            }
            sum
        } else {
            e.sub(reciprocal).scale(-1).with_sign(z.0.negative)
        };
        let (s, c) = native_sincos::<N>(f, phase, false);
        (Complex(sh.mul(c), ch.mul(s)), Complex(ch.mul(c), sh.mul(s)))
    };
    let mut exact_result = false;
    let mut result = match fun {
        ComplexFunction::Exp => {
            let scale = complex_precision::exponential(z.0);
            let (s, c) = native_sincos::<N>(f, a[1], false);
            Complex(scale.mul(c), scale.mul(s))
        }
        ComplexFunction::Log => z.log(),
        ComplexFunction::Log10 => {
            let value = z.log();
            let ln10 = analytic_constants::constant::<N>(1);
            Complex(value.0.div(ln10), value.1.div(ln10))
        }
        ComplexFunction::Sinh => sinhcosh(z, a[1]).0,
        ComplexFunction::Cosh => sinhcosh(z, a[1]).1,
        ComplexFunction::Tanh => {
            if z.0.abs().exponent < -1 || z.0.is_zero() {
                let (s, c) = sinhcosh(z, a[1]);
                s.div(c)
            } else {
                // Exponentials of 2|a| keep the quotient finite at both infinities.
                let t = complex_precision::exponential(z.0.abs().scale(1).negate());
                let (s, c) = native_sincos::<N>(f, a[1], true);
                let denominator = High::one().add(t.mul(t)).add(t.mul(c).scale(1));
                Complex(
                    High::one().sub(t.mul(t)).div(denominator).with_sign(z.0.negative),
                    t.mul(s).scale(1).div(denominator),
                )
            }
        }
        ComplexFunction::Sin | ComplexFunction::Cos | ComplexFunction::Tan => {
            let rotated = Complex(z.1.negate(), z.0);
            let (sh, ch) = sinhcosh(rotated, a[0]);
            match fun {
                ComplexFunction::Sin => Complex(sh.1, sh.0.negate()),
                ComplexFunction::Cos => ch,
                _ => {
                    if z.1.abs().exponent < -1 || z.1.is_zero() {
                        let q = sh.div(ch);
                        Complex(q.1, q.0.negate())
                    } else {
                        let t = complex_precision::exponential(z.1.abs().scale(1).negate());
                        let (s, c) = native_sincos::<N>(f, a[0], true);
                        let denominator = High::one().add(t.mul(t)).add(t.mul(c).scale(1));
                        Complex(
                            t.mul(s).scale(1).div(denominator),
                            High::one().sub(t.mul(t)).div(denominator).with_sign(z.1.negative),
                        )
                    }
                }
            }
        }
        ComplexFunction::Asinh => {
            let q = times_i(z).inverse_angles().0;
            Complex(q.1, q.0.negate())
        }
        ComplexFunction::Acosh => {
            let q = z.inverse_angles().1;
            if z.1.negative { Complex(q.1, q.0.negate()) } else { Complex(q.1.negate(), q.0) }
        }
        ComplexFunction::Atanh => {
            let q = times_i(z).inverse_tangent();
            Complex(q.1, q.0.negate())
        }
        ComplexFunction::Asin | ComplexFunction::Acos => {
            let (s, c) = z.inverse_angles();
            if fun == ComplexFunction::Asin { s } else { c }
        }
        ComplexFunction::Atan => z.inverse_tangent(),
        ComplexFunction::Pow => {
            let w = Complex(h(b[0]), h(b[1]));
            let exact_power = if f.magnitude(b[1]) == 0 { small_integer(f, a, b[0]) } else { None };
            let half = (((f.bias() - 1) as u64) << f.fraction()) == f.magnitude(b[0]) && f.magnitude(b[1]) == 0;
            let diagonal = f.magnitude(a[0]) == f.magnitude(a[1]);
            if let Some(count) = exact_power {
                // Exact while the digits fit, so an exact zero or tiny component
                // cannot pick up phase noise. Zeros follow signed-zero products.
                let signed = Complex(z.0.with_sign(f.negative(a[0])), z.1.with_sign(f.negative(a[1])));
                let mut power = signed;
                let digits = 31 - count.unsigned_abs().leading_zeros();
                for bit in (0..digits).rev() {
                    power = signed_product(power, power);
                    if count.unsigned_abs() >> bit & 1 != 0 {
                        power = signed_product(power, signed);
                    }
                }
                exact_result = bit_span(f, a).saturating_mul(count.abs()) <= POWER_DIGITS;
                if count < 0 {
                    let norm = power.0.mul(power.0).add(power.1.mul(power.1));
                    let binary = norm.limbs[N - 1] == 1 << 63 && norm.limbs[..N - 1].iter().all(|&word| word == 0);
                    exact_result &= binary;
                    let inverse = Complex(High::one(), High::ZERO).div(power);
                    Complex(
                        if inverse.0.is_zero() { High::ZERO.with_sign(power.0.negative) } else { inverse.0 },
                        if inverse.1.is_zero() {
                            High::ZERO.with_sign((power.1.negative ^ binary) && (binary || !diagonal))
                        } else {
                            inverse.1
                        },
                    )
                } else {
                    power
                }
            } else if half {
                // The principal root has no phase cancellation near the negative axis.
                let (x, y) = (z.0.abs(), z.1.abs());
                let radius = x.mul(x).add(y.mul(y)).sqrt();
                let large = radius.add(x).scale(-1).sqrt();
                let small = y.div(large.scale(1));
                let (real, imaginary) = if f.negative(a[0]) { (small, large) } else { (large, small) };
                let imaginary = imaginary.with_sign(f.negative(a[1]));
                if f.negative(b[0]) {
                    Complex(real.div(radius), imaginary.negate().div(radius))
                } else {
                    Complex(real, imaginary)
                }
            } else {
                let logarithm = z.log();
                let product = logarithm.mul(w);
                let one = (f.bias() as u64) << f.fraction();
                let unit_axis = (f.magnitude(a[0]) == one && f.magnitude(a[1]) == 0)
                    || (f.magnitude(a[1]) == one && f.magnitude(a[0]) == 0);
                if unit_axis || f.magnitude(b[1]) == 0 && (f.magnitude(a[0]) == 0 || f.magnitude(a[1]) == 0 || diagonal)
                {
                    let units = if diagonal {
                        let quarters = if f.negative(a[0]) { w.0.mul(High::integer(3)) } else { w.0 };
                        quarters.scale(-2).with_sign(w.0.negative ^ f.negative(a[1]))
                    } else if f.magnitude(a[0]) == 0 {
                        w.0.scale(-1).with_sign(w.0.negative ^ f.negative(a[1]))
                    } else if f.negative(a[0]) {
                        w.0.with_sign(w.0.negative ^ f.negative(a[1]))
                    } else {
                        High::ZERO
                    };
                    let (s, c) = complex_precision::sincos_pi(units);
                    let scale = complex_precision::exponential(product.0);
                    Complex(scale.mul(c), scale.mul(s))
                } else {
                    product.exp()
                }
            }
        }
        _ => unreachable!("analytic finite dispatch"),
    };
    // Odd principal functions preserve the real/imaginary branch-side zero.
    if f.magnitude(a[0]) == 0
        && matches!(
            fun,
            ComplexFunction::Asin
                | ComplexFunction::Asinh
                | ComplexFunction::Atan
                | ComplexFunction::Atanh
                | ComplexFunction::Tan
                | ComplexFunction::Tanh
        )
    {
        result.0.negative = f.negative(a[0]);
    }
    if f.magnitude(a[1]) == 0 {
        if matches!(
            fun,
            ComplexFunction::Exp
                | ComplexFunction::Sinh
                | ComplexFunction::Tanh
                | ComplexFunction::Atan
                | ComplexFunction::Asinh
        ) || matches!(fun, ComplexFunction::Asin | ComplexFunction::Atanh)
            && f.magnitude(a[0]) <= ((f.bias() as u64) << f.fraction())
            && result.1.is_zero()
        {
            result.1.negative = f.negative(a[1]);
        }
        if matches!(fun, ComplexFunction::Acos) && result.1.is_zero() {
            result.1.negative = !f.negative(a[1]);
        }
    }
    // D162: MPC 1.4.1 selects this zero sign for the exact unit base with a
    // nonreal exponent; real exponents are decided by `real_power`.
    if fun == ComplexFunction::Pow
        && f.magnitude(a[0]) == ((f.bias() as u64) << f.fraction())
        && !f.negative(a[0])
        && f.magnitude(a[1]) == 0
        && result.1.is_zero()
    {
        result.1.negative = (f.negative(b[0]) ^ f.negative(a[1])) || mode == Rounding::Down;
    }
    // D162: -1 and the imaginary unit with a nonreal exponent have the same rule,
    // until the growth phase*|Im(y)| reaches the certified extreme-power range.
    let unit = (f.bias() as u64) << f.fraction();
    let negative_one = f.magnitude(a[0]) == unit && f.negative(a[0]) && f.magnitude(a[1]) == 0;
    let imaginary_unit = f.magnitude(a[0]) == 0 && f.magnitude(a[1]) == unit;
    if fun == ComplexFunction::Pow && (negative_one || imaginary_unit) {
        if f.magnitude(b[1]) != 0 {
            if result.0.is_zero() {
                result.0.negative = false;
            }
            if result.1.is_zero() {
                let phase = analytic_constants::constant::<N>(2).scale(if negative_one { 0 } else { -1 });
                let extreme = h(b[1]).abs().mul(phase).cmp_abs(High::integer(EXTREME_GROWTH)).is_gt();
                result.1.negative = !extreme && ((f.negative(b[0]) ^ f.negative(a[1])) || mode == Rounding::Down);
            }
        } else if imaginary_unit && !exact_result && result.1.is_zero() {
            // An even exponent too large for an exact power.
            result.1.negative = !(f.negative(a[0]) ^ f.negative(a[1]) ^ f.negative(b[0]));
        }
    }
    let pack = |value: High<N>| {
        if value.is_zero() {
            Outcome::exact(if value.negative { f.sign() } else { 0 })
        } else if exact_result {
            value.pack(f, mode)
        } else {
            finish(f, value.pack(f, mode))
        }
    };
    let out = (pack(result.0), pack(result.1));
    if N < 40 {
        let minimum = 1 - f.bias() - f.fraction() as i32;
        let normal = 1 << f.fraction();
        let critical = |value: High<N>, out: Outcome| {
            !value.is_zero() && ((value.exponent - minimum).abs() <= 2 || f.magnitude(out.bits).abs_diff(normal) <= 2)
        };
        if critical(result.0, out.0) || critical(result.1, out.1) {
            return finite::<40>(f, fun, a, b, mode);
        }
    }
    out
}

fn native_sincos<const N: usize>(f: Format, bits: u64, double: bool) -> (High<N>, High<N>) {
    let value = Wide::from_bits(f, bits);
    if N == 40 || value.exponent <= 120 {
        return complex_precision::sincos(High::<N>::from_wide(if double { value.scale(1) } else { value }));
    }
    let native = value.pack(Format::Binary64, Rounding::NearestEven).bits;
    let (quadrant, remainder) = super::reduction::radians(native).expect("certified native complex phase reduction");
    let (s, c) = complex_precision::sincos(High::<N>::from_wide(remainder));
    let (s, c) = match quadrant {
        0 => (s, c),
        1 => (c, s.negate()),
        2 => (s.negate(), c.negate()),
        _ => (c.negate(), s),
    };
    if double { (s.mul(c).scale(1), c.mul(c).sub(s.mul(s))) } else { (s, c) }
}

fn infinite(f: Format, fun: ComplexFunction, a: [u64; 2], mode: Rounding) -> (Outcome, Outcome) {
    let x = f.magnitude(a[0]);
    let y = f.magnitude(a[1]);
    let signed = |magnitude, negative| Outcome::exact(f.signed(magnitude, negative));
    let infinity = |negative| signed(f.infinity(), negative);
    let zero = |negative| signed(0, negative);
    let invalid = || Outcome::flags(f.infinity() | f.quiet(), super::INVALID, super::Error::Domain);
    let arg = |yy, xx| elementary::elementary(f, Function::Atan2, yy, xx, mode);
    let halfpi = |negative| analytic_constants::constant::<6>(2).scale(-1).with_sign(negative).pack(f, mode);
    match fun {
        ComplexFunction::Log | ComplexFunction::Log10 | ComplexFunction::Acosh => {
            let mut imaginary = arg(a[1], a[0]);
            if fun == ComplexFunction::Log10 {
                let angle = if x == f.infinity() && y == f.infinity() {
                    analytic_constants::constant::<6>(2)
                        .scale(-2)
                        .mul(High::integer(if f.negative(a[0]) { 3 } else { 1 }))
                        .with_sign(f.negative(a[1]))
                } else if x == f.infinity() {
                    if f.negative(a[0]) {
                        analytic_constants::constant::<6>(2).with_sign(f.negative(a[1]))
                    } else {
                        High::ZERO.with_sign(f.negative(a[1]))
                    }
                } else {
                    analytic_constants::constant::<6>(2).scale(-1).with_sign(f.negative(a[1]))
                };
                imaginary = angle.div(analytic_constants::constant(1)).pack(f, mode);
            }
            (infinity(false), imaginary)
        }
        ComplexFunction::Asinh => (infinity(f.negative(a[0])), arg(a[1], x)),
        ComplexFunction::Asin => (arg(a[0], y), infinity(f.negative(a[1]))),
        ComplexFunction::Acos => (arg(y, a[0]), infinity(!f.negative(a[1]))),
        ComplexFunction::Atan => (halfpi(f.negative(a[0])), zero(f.negative(a[1]))),
        ComplexFunction::Atanh => (zero(f.negative(a[0])), halfpi(f.negative(a[1]))),
        ComplexFunction::Sin | ComplexFunction::Cos | ComplexFunction::Tan => {
            if fun == ComplexFunction::Cos && x == f.infinity() && y == f.infinity() {
                return (infinity(!(f.negative(a[0]) ^ f.negative(a[1]))), invalid());
            }
            let rotated = [a[1] ^ f.sign(), a[0]];
            let mapped = match fun {
                ComplexFunction::Sin => ComplexFunction::Sinh,
                ComplexFunction::Cos => ComplexFunction::Cosh,
                _ => ComplexFunction::Tanh,
            };
            let (mut real, imaginary) = infinite(f, mapped, rotated, mode);
            if fun == ComplexFunction::Cos {
                (real, imaginary)
            } else {
                real.bits ^= f.sign();
                (imaginary, real)
            }
        }
        ComplexFunction::Exp | ComplexFunction::Sinh | ComplexFunction::Cosh => {
            if y == f.infinity() {
                if x == f.infinity() {
                    let real = if fun == ComplexFunction::Exp && f.negative(a[0]) {
                        zero(false)
                    } else {
                        infinity(if fun == ComplexFunction::Cosh {
                            f.negative(a[0]) ^ f.negative(a[1])
                        } else {
                            fun == ComplexFunction::Sinh && f.negative(a[0])
                        })
                    };
                    return (
                        real,
                        if fun == ComplexFunction::Exp && f.negative(a[0]) { zero(false) } else { invalid() },
                    );
                }
                return if x == 0 && fun == ComplexFunction::Sinh {
                    (zero(f.negative(a[0])), invalid())
                } else if x == 0 && fun == ComplexFunction::Cosh {
                    (invalid(), zero(f.negative(a[0]) ^ f.negative(a[1])))
                } else {
                    (invalid(), invalid())
                };
            }
            let s = super::circular::circular(f, Function::Sin, a[1], mode);
            let c = super::circular::circular(f, Function::Cos, a[1], mode);
            let small = fun == ComplexFunction::Exp && f.negative(a[0]);
            let real_negative = f.negative(c.bits) ^ (fun == ComplexFunction::Sinh && f.negative(a[0]));
            let imag_negative = f.negative(s.bits) ^ (fun == ComplexFunction::Cosh && f.negative(a[0]));
            (
                if small { zero(real_negative) } else { infinity(real_negative) },
                if y == 0 || small { zero(imag_negative) } else { infinity(imag_negative) },
            )
        }
        ComplexFunction::Tanh => {
            if x == f.infinity() {
                let sign = if y == f.infinity() {
                    f.negative(a[1])
                } else {
                    let yy = High::<40>::from_wide(Wide::from_bits(f, a[1])).scale(1);
                    complex_precision::sincos(yy).0.negative
                };
                (signed((f.bias() as u64) << f.fraction(), f.negative(a[0])), zero(sign))
            } else {
                (invalid(), invalid())
            }
        }
        _ => (invalid(), invalid()),
    }
}

pub(super) fn evaluate(
    f: Format,
    fun: ComplexFunction,
    a: [u64; 2],
    b: [u64; 2],
    mode: Rounding,
) -> (Outcome, Outcome) {
    let zero = Outcome::exact(0);
    let x = f.magnitude(a[0]);
    let y = f.magnitude(a[1]);
    let propagated = nan(f, &a);
    if fun == ComplexFunction::Abs {
        if (x == f.infinity() || y == f.infinity()) && propagated.is_none_or(|out| out.flags == 0) {
            return (Outcome::exact(f.infinity()), zero);
        }
        if let Some(out) = nan(f, &a) {
            return (out, zero);
        }
        return (elementary::elementary(f, Function::Hypot, a[0], a[1], mode), zero);
    }
    if fun == ComplexFunction::Argument {
        if let Some(out) = nan(f, &a) {
            return (out, zero);
        }
        return (elementary::elementary(f, Function::Atan2, a[1], a[0], mode), zero);
    }
    if fun != ComplexFunction::Sqrt {
        let operands = [a[0], a[1], b[0], b[1]];
        if let Some(out) = nan(f, if fun == ComplexFunction::Pow { &operands[..] } else { &a[..] }) {
            // Certified policy (D155): a zero base with positive finite real exponent
            // and NaN imaginary exponent keeps the zero limit of |0^u|.
            if fun == ComplexFunction::Pow
                && x == 0
                && y == 0
                && !f.negative(b[0])
                && f.magnitude(b[0]) != 0
                && f.magnitude(b[0]) < f.infinity()
                && f.magnitude(b[1]) > f.infinity()
                && a.iter().chain(&b[..1]).all(|&v| f.magnitude(v) <= f.infinity())
            {
                let flags = Outcome::flags(0, out.flags, super::Error::None);
                return (flags, flags);
            }
            return nan_components(f, fun, a, b, out, mode);
        }
        if fun == ComplexFunction::Pow {
            let one = (f.bias() as u64) << f.fraction();
            if f.magnitude(b[0]) == 0 && f.magnitude(b[1]) == 0 {
                let negative = if x < f.infinity() && y < f.infinity() {
                    zero_exponent_sign(f, a, b, mode)
                } else {
                    mode == Rounding::Down || (f.negative(b[0]) ^ f.negative(a[1]))
                };
                return (Outcome::exact(one), Outcome::exact(if negative { f.sign() } else { 0 }));
            }
            if x == f.infinity()
                && y == 0
                && f.magnitude(b[1]) == f.infinity()
                && !(f.negative(a[0]) && f.negative(b[1]))
                && !f.negative(b[0])
                && f.magnitude(b[0]) != 0
                && f.magnitude(b[0]) < f.infinity()
            {
                let invalid = Outcome::flags(f.infinity() | f.quiet(), super::INVALID, super::Error::Domain);
                return (invalid, invalid);
            }
            if x == f.infinity() || y == f.infinity() {
                if f.negative(b[0]) && f.magnitude(b[0]) != 0 {
                    return (
                        if f.magnitude(b[1]) == 0 {
                            Outcome::flags(0, super::INVALID, super::Error::Domain)
                        } else {
                            zero
                        },
                        zero,
                    );
                }
                let invalid = Outcome::flags(f.infinity() | f.quiet(), super::INVALID, super::Error::Domain);
                return if f.magnitude(b[0]) != 0 {
                    (Outcome::exact(f.infinity()), invalid)
                } else {
                    (invalid, invalid)
                };
            }
            if f.magnitude(b[0]) == f.infinity() || f.magnitude(b[1]) == f.infinity() {
                let invalid = Outcome::flags(f.infinity() | f.quiet(), super::INVALID, super::Error::Domain);
                if x == 0 && y == 0 {
                    // log(0) = -inf + 0i times an infinite imaginary exponent is NaN.
                    if f.magnitude(b[1]) == f.infinity() && (!f.negative(a[0]) || f.negative(b[1])) {
                        let nan = Outcome::flags(
                            f.infinity() | f.quiet(),
                            super::INVALID | super::DIVZERO,
                            super::Error::Domain,
                        );
                        return (nan, nan);
                    }
                    return if !f.negative(b[0]) && f.magnitude(b[0]) != 0 {
                        (
                            if f.magnitude(b[1]) == 0 {
                                Outcome::flags(0, super::INVALID | super::DIVZERO, super::Error::Domain)
                            } else {
                                Outcome::flags(0, super::DIVZERO, super::Error::Pole)
                            },
                            zero,
                        )
                    } else {
                        (invalid, invalid)
                    };
                }
                let log =
                    Complex(High::<40>::from_wide(Wide::from_bits(f, a[0])), High::from_wide(Wide::from_bits(f, a[1])))
                        .log();
                let first = if f.magnitude(b[0]) == f.infinity() && !log.0.is_zero() {
                    Some(f.negative(b[0]) ^ log.0.negative)
                } else {
                    None
                };
                let second = if f.magnitude(b[1]) == f.infinity() && !log.1.is_zero() {
                    Some(!f.negative(b[1]) ^ log.1.negative)
                } else {
                    None
                };
                let growth = match (first, second) {
                    (Some(a), Some(b)) if a != b => None,
                    (Some(a), _) => Some(a),
                    (_, Some(b)) => Some(b),
                    _ => None,
                };
                return match growth {
                    Some(true) => (
                        if log.0.is_zero() || log.1.is_zero() {
                            Outcome::flags(0, super::INVALID, super::Error::Domain)
                        } else {
                            zero
                        },
                        zero,
                    ),
                    Some(false) => (Outcome::exact(f.infinity()), invalid),
                    None => (invalid, invalid),
                };
            }
        }
        if x < f.infinity() && y < f.infinity() {
            let one = (f.bias() as u64) << f.fraction();
            if fun == ComplexFunction::Atanh && x == one && y == 0 {
                return (
                    Outcome::flags(a[0] & f.sign() | f.infinity(), super::DIVZERO, super::Error::Pole),
                    Outcome::exact(a[1]),
                );
            }
            if fun == ComplexFunction::Atan && x == 0 && y == one {
                return (
                    Outcome::exact(a[0]),
                    Outcome::flags(a[1] & f.sign() | f.infinity(), super::DIVZERO, super::Error::Pole),
                );
            }
            if fun == ComplexFunction::Pow {
                if x == 0 && y == 0 {
                    if !f.negative(b[0]) && f.magnitude(b[0]) != 0 {
                        return (
                            if f.magnitude(b[1]) == 0 {
                                Outcome::flags(0, super::DIVZERO | super::INVALID, super::Error::Domain)
                            } else {
                                Outcome::flags(0, super::DIVZERO, super::Error::Pole)
                            },
                            zero,
                        );
                    }
                    let invalid =
                        Outcome::flags(f.infinity() | f.quiet(), super::INVALID | super::DIVZERO, super::Error::Domain);
                    return if f.magnitude(b[0]) != 0 && f.negative(b[0]) {
                        (Outcome::flags(f.infinity(), super::DIVZERO | super::INVALID, super::Error::Domain), invalid)
                    } else {
                        (invalid, invalid)
                    };
                }
                if y == 0
                    && f.magnitude(b[1]) == 0
                    && f.magnitude(b[0]) != 0
                    && let Some(out) = real_power(f, a, b, mode)
                {
                    return out;
                }
            }
            if x == 0 && y == 0 && matches!(fun, ComplexFunction::Log | ComplexFunction::Log10) {
                let real = Outcome::flags(f.sign() | f.infinity(), super::DIVZERO, super::Error::Pole);
                let mut imaginary = elementary::elementary(f, Function::Atan2, a[1], a[0], mode);
                if fun == ComplexFunction::Log10 && f.magnitude(imaginary.bits) != 0 {
                    imaginary = finish(
                        f,
                        Wide::from_bits(f, imaginary.bits)
                            .div(analytic_constants::constant::<6>(1).to_wide())
                            .pack(f, mode),
                    );
                }
                return (real, imaginary);
            }
            // The ordinary tier reserves over 250 guard bits. Extreme native
            // exponents, cancellation and arbitrary powers use the wide tier.
            return if fun == ComplexFunction::Pow {
                finite::<40>(f, fun, a, b, mode)
            } else {
                finite::<6>(f, fun, a, b, mode)
            };
        }
        return infinite(f, fun, a, mode);
    }
    let imaginary_sign = a[1] & f.sign();
    if y == f.infinity() {
        let mut real = Outcome::exact(f.infinity());
        real.flags = propagated.map_or(0, |out| out.flags);
        return (real, Outcome::exact(imaginary_sign | f.infinity()));
    }
    if x == f.infinity() {
        let nan = nan(f, &a);
        return if f.negative(a[0]) {
            (nan.unwrap_or(zero), Outcome::exact(imaginary_sign | f.infinity()))
        } else {
            (Outcome::exact(f.infinity()), nan.unwrap_or(Outcome::exact(imaginary_sign)))
        };
    }
    if let Some(out) = nan(f, &a) {
        return (out, out);
    }
    if y == 0 {
        let root = Wide::from_bits(f, x).sqrt();
        return if f.negative(a[0]) {
            (zero, root.pack_signed(f, mode, imaginary_sign != 0))
        } else {
            (root.pack(f, mode), Outcome::exact(imaginary_sign))
        };
    }
    let real = Wide::from_bits(f, x);
    let imaginary = Wide::from_bits(f, y);
    let radius = real.mul(real).add(imaginary.mul(imaginary)).sqrt();
    let large = radius.add(real).scale(-1).sqrt();
    let small = imaginary.div(large.scale(1));
    let (real, imaginary) = if f.negative(a[0]) { (small, large) } else { (large, small) };
    (
        boundary_component(f, a, false, real, mode, false),
        boundary_component(f, a, true, imaginary, mode, imaginary_sign != 0),
    )
}

fn nan_components(
    f: Format,
    fun: ComplexFunction,
    a: [u64; 2],
    b: [u64; 2],
    out: Outcome,
    mode: Rounding,
) -> (Outcome, Outcome) {
    let x = f.magnitude(a[0]);
    let y = f.magnitude(a[1]);
    let xn = x > f.infinity();
    let yn = y > f.infinity();
    let exact = |bits| Outcome::exact(bits);
    let infinity = |negative| exact(f.signed(f.infinity(), negative));
    let one = (f.bias() as u64) << f.fraction();
    let halfpi = |negative| analytic_constants::constant::<6>(2).scale(-1).with_sign(negative).pack(f, mode);
    let mut result = match fun {
        ComplexFunction::Exp if xn && y == 0 => (out, exact(a[1])),
        ComplexFunction::Exp if x == f.infinity() && yn => {
            if f.negative(a[0]) {
                (exact(0), exact(0))
            } else {
                (infinity(false), out)
            }
        }
        ComplexFunction::Log | ComplexFunction::Log10 | ComplexFunction::Acosh
            if x == f.infinity() || y == f.infinity() =>
        {
            (infinity(false), out)
        }
        ComplexFunction::Sin if xn && y == 0 => (out, exact(a[1])),
        ComplexFunction::Sin if x == 0 && yn => (exact(a[0]), out),
        ComplexFunction::Sin if xn && y == f.infinity() => (out, infinity(f.negative(a[1]))),
        ComplexFunction::Cos if xn && y == 0 => (out, exact(a[1])),
        ComplexFunction::Cos if x == 0 && yn => (out, exact(a[0])),
        ComplexFunction::Cos if xn && y == f.infinity() => (infinity(false), out),
        ComplexFunction::Tan if xn && y == f.infinity() => (exact(0), exact(f.signed(one, f.negative(a[1])))),
        ComplexFunction::Tan if x == 0 && yn => (exact(a[0]), out),
        ComplexFunction::Sinh if xn && y == 0 => (out, exact(a[1])),
        ComplexFunction::Sinh if x == 0 && yn => (exact(a[0]), out),
        ComplexFunction::Sinh if x == f.infinity() && yn => (infinity(f.negative(a[0])), out),
        ComplexFunction::Cosh if xn && y == 0 => (out, exact(a[1] ^ f.sign())),
        ComplexFunction::Cosh if x == 0 && yn => (out, exact(a[0])),
        ComplexFunction::Cosh if x == f.infinity() && yn => (infinity(false), out),
        ComplexFunction::Tanh if xn && y == 0 => (out, exact(a[1])),
        ComplexFunction::Tanh if x == f.infinity() && yn => (exact(f.signed(one, f.negative(a[0]))), exact(0)),
        ComplexFunction::Asin if x == 0 && yn => (exact(a[0]), out),
        ComplexFunction::Asin if xn && y == f.infinity() => (out, infinity(f.negative(a[1]))),
        ComplexFunction::Asin if x == f.infinity() && yn => (out, infinity(f.negative(a[1]))),
        ComplexFunction::Acos if x == 0 && yn => (halfpi(false), out),
        ComplexFunction::Acos if xn && y == f.infinity() => (out, infinity(!f.negative(a[1]))),
        ComplexFunction::Acos if x == f.infinity() && yn => (out, infinity(!f.negative(a[1]))),
        ComplexFunction::Atan if xn && (y == 0 || y == f.infinity()) => (out, exact(a[1] & f.sign())),
        ComplexFunction::Atan if x == f.infinity() && yn => (halfpi(f.negative(a[0])), exact(0)),
        ComplexFunction::Asinh if xn && y == 0 => (out, exact(a[1])),
        ComplexFunction::Asinh if xn && y == f.infinity() => (infinity(f.negative(a[0])), out),
        ComplexFunction::Asinh if x == f.infinity() && yn => (infinity(f.negative(a[0])), out),
        ComplexFunction::Acosh if x == 0 && yn => (out, halfpi(false)),
        ComplexFunction::Atanh if xn && y == f.infinity() => (exact(0), halfpi(f.negative(a[1]))),
        ComplexFunction::Atanh if (x == 0 || x == f.infinity()) && yn => (exact(a[0] & f.sign()), out),
        ComplexFunction::Pow
            if (x == f.infinity() || y == f.infinity())
                && f.magnitude(b[0]) > 0
                && f.magnitude(b[0]) < f.infinity()
                && !f.negative(b[0]) =>
        {
            (infinity(false), out)
        }
        _ => (out, out),
    };
    result.0.flags |= out.flags;
    result
}
