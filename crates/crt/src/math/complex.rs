//! Exact component/polynomial complex helpers, D131. No pointers, FFI or FP ops.
use super::{
    Big, Environment, Error, Format, INEXACT, INVALID, Outcome, Rounding, UNDERFLOW, invalid, nan, pack, small,
};
use core::cmp::Ordering;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ComplexFunction {
    Build,
    Real,
    Imag,
    Conjugate,
    Project,
    Norm,
    Multiply,
    MultiplyReal,
    Abs,
    Argument,
    Sqrt,
    Exp,
    Log,
    Log10,
    Sin,
    Cos,
    Tan,
    Sinh,
    Cosh,
    Tanh,
    Asin,
    Acos,
    Atan,
    Asinh,
    Acosh,
    Atanh,
    Pow,
}

fn product(f: Format, x: u64, y: u64, mode: Rounding) -> Outcome {
    let bad = (f.magnitude(x) == 0 && f.magnitude(y) == f.infinity())
        || (f.magnitude(y) == 0 && f.magnitude(x) == f.infinity());
    if let Some(mut out) = nan(f, &[x, y]) {
        if bad {
            out.flags |= INVALID;
            out.error = Error::Domain;
        }
        return out;
    }
    if bad {
        return invalid(f);
    }
    let negative = f.negative(x ^ y);
    if f.magnitude(x) == f.infinity() || f.magnitude(y) == f.infinity() {
        return Outcome::exact(f.signed(f.infinity(), negative));
    }
    let (mx, ex) = f.decode(x);
    let (my, ey) = f.decode(y);
    small(f, u128::from(mx) * u128::from(my), ex + ey, negative, mode)
}

fn sum_products(f: Format, a: u64, b: u64, c: u64, d: u64, subtract: bool, mode: Rounding) -> Outcome {
    let invalid_product = |x, y| {
        (f.magnitude(x) == 0 && f.magnitude(y) == f.infinity())
            || (f.magnitude(y) == 0 && f.magnitude(x) == f.infinity())
    };
    let bad = invalid_product(a, b) || invalid_product(c, d);
    if let Some(mut out) = nan(f, &[a, b, c, d]) {
        if bad {
            out.flags |= INVALID;
            out.error = Error::Domain;
        }
        return out;
    }
    if bad {
        return invalid(f);
    }
    let first_sign = f.negative(a ^ b);
    let second_sign = f.negative(c ^ d) ^ subtract;
    let first_inf = f.magnitude(a) == f.infinity() || f.magnitude(b) == f.infinity();
    let second_inf = f.magnitude(c) == f.infinity() || f.magnitude(d) == f.infinity();
    if first_inf || second_inf {
        if first_inf && second_inf && first_sign != second_sign {
            return invalid(f);
        }
        return Outcome::exact(f.signed(f.infinity(), if first_inf { first_sign } else { second_sign }));
    }
    let (ma, ea) = f.decode(a);
    let (mb, eb) = f.decode(b);
    let (mc, ec) = f.decode(c);
    let (md, ed) = f.decode(d);
    let exponent = (ea + eb).min(ec + ed);
    let mut first = Big::new(u128::from(ma) * u128::from(mb), (ea + eb - exponent) as usize);
    let mut second = Big::new(u128::from(mc) * u128::from(md), (ec + ed - exponent) as usize);
    let negative = if first_sign == second_sign {
        first.add(&second);
        first_sign
    } else {
        match first.cmp(&second) {
            Ordering::Greater => {
                first.sub(&second);
                first_sign
            }
            Ordering::Less => {
                second.sub(&first);
                first = second;
                second_sign
            }
            Ordering::Equal => {
                first.sub(&second);
                mode == Rounding::Down
            }
        }
    };
    pack(f, &first, exponent, negative, mode)
}

fn flush(f: Format, mut out: Outcome, environment: Environment) -> Outcome {
    if environment.ftz && f.is_subnormal(out.bits) {
        out.bits &= f.sign();
        out.flags |= UNDERFLOW | INEXACT;
        out.error = Error::Underflow;
    }
    out
}

pub fn complex_evaluate(
    f: Format,
    fun: ComplexFunction,
    mut a: [u64; 2],
    mut b: [u64; 2],
    environment: Environment,
) -> Outcome {
    if f == Format::Binary32 {
        a = a.map(|v| v & 0xffff_ffff);
        b = b.map(|v| v & 0xffff_ffff);
    }
    match fun {
        ComplexFunction::Build => return Outcome { extra: a[1], ..Outcome::exact(a[0]) },
        ComplexFunction::Real => return Outcome::exact(a[0]),
        ComplexFunction::Imag => return Outcome::exact(a[1]),
        ComplexFunction::Conjugate => return Outcome { extra: a[1] ^ f.sign(), ..Outcome::exact(a[0]) },
        ComplexFunction::Project => {
            return if a.iter().any(|&x| f.magnitude(x) == f.infinity()) {
                Outcome { extra: a[1] & f.sign(), ..Outcome::exact(f.infinity()) }
            } else {
                Outcome { extra: a[1], ..Outcome::exact(a[0]) }
            };
        }
        _ => {}
    }
    a = a.map(|v| environment.input(f, v));
    b = b.map(|v| environment.input(f, v));
    let rounding = environment.rounding;
    let (real, imag) = match fun {
        ComplexFunction::Abs
        | ComplexFunction::Argument
        | ComplexFunction::Sqrt
        | ComplexFunction::Exp
        | ComplexFunction::Log
        | ComplexFunction::Log10
        | ComplexFunction::Sin
        | ComplexFunction::Cos
        | ComplexFunction::Tan
        | ComplexFunction::Sinh
        | ComplexFunction::Cosh
        | ComplexFunction::Tanh
        | ComplexFunction::Asin
        | ComplexFunction::Acos
        | ComplexFunction::Atan
        | ComplexFunction::Asinh
        | ComplexFunction::Acosh
        | ComplexFunction::Atanh
        | ComplexFunction::Pow => super::complex_analytic::evaluate(f, fun, a, b, rounding),
        ComplexFunction::Norm => (sum_products(f, a[0], a[0], a[1], a[1], false, rounding), Outcome::exact(0)),
        ComplexFunction::Multiply => (
            sum_products(f, a[0], b[0], a[1], b[1], true, rounding),
            sum_products(f, a[0], b[1], a[1], b[0], false, rounding),
        ),
        ComplexFunction::MultiplyReal => (product(f, a[0], b[0], rounding), product(f, a[1], b[0], rounding)),
        _ => unreachable!(),
    };
    let real = flush(f, real, environment);
    let imag = flush(f, imag, environment);
    Outcome {
        extra: imag.bits,
        flags: real.flags | imag.flags,
        error: if real.error != Error::None { real.error } else { imag.error },
        ..Outcome::exact(real.bits)
    }
}
