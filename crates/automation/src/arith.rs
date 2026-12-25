//! The arithmetic, logical and comparison functions of VARIANTs (`VarAdd`
//! and its kin).
//!
//! Learn's pages name the results for strings, NULL and EMPTY; which type a
//! result has, and to which it grows when it does not fit, is that of the
//! operators of Visual Basic, whose run-time library these functions are:
//! [MS-VBAL] 5.6.9.3 to 5.6.9.8. The language has no VT_I1, VT_UI2, VT_UI4,
//! VT_UI8, VT_INT and VT_UINT, and what is done with them is inferred: `+`,
//! `-`, `*`, `Fix`, `Int` and the comparison refuse them with DISP_E_BADVARTYPE (as Wine
//! does), and the others take each as VT_I4, or as a wider type where the
//! value does not fit and for VT_UI8.
//!
//! A string is not here: the caller passes the number it holds, a double.

use com::decimal::Dec;
use com::hr;
use com::variant::{Val, convert, in_range, int_range, round_even, vt};
use core::cmp::Ordering;

/// An operator of two values.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    Add,
    Sub,
    Mul,
    Div,
    Idiv,
    Mod,
    Pow,
    And,
    Or,
    Xor,
    Eqv,
    Imp,
}

/// An operator of one value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unary {
    Neg,
    Not,
    Abs,
    /// Toward zero.
    Fix,
    /// Toward minus infinity.
    Int,
}

/// A value as one of the types of the language. `None` for an error value.
fn language(v: Val) -> Option<Val> {
    Some(match v {
        Val::Int(x, t) => {
            let to = match t {
                vt::I1 | vt::UI2 | vt::INT => vt::I4,
                vt::UI4 | vt::UINT if x <= i128::from(i32::MAX) => vt::I4,
                vt::UI4 | vt::UINT => vt::I8,
                vt::UI8 if x <= i128::from(i64::MAX) => vt::I8,
                vt::UI8 => return Dec::from_int(x).map(Val::Dec),
                t => t,
            };
            Val::Int(x, to)
        }
        Val::Error(_) => return None,
        v => v,
    })
}

/// The value, which must be of one of the types of the language.
fn native(v: Val) -> Result<Val, u32> {
    match v {
        Val::Int(_, vt::UI1 | vt::I2 | vt::I4 | vt::I8) => Ok(v),
        Val::Int(..) => Err(hr::DISP_E_BADVARTYPE),
        v => Ok(v),
    }
}

/// The integer type of a value that has one: EMPTY's and a Boolean's is
/// VT_I2.
fn integer_type(v: Val) -> Option<u16> {
    match v {
        Val::Int(_, t) => Some(t),
        Val::Empty | Val::Bool(_) => Some(vt::I2),
        _ => None,
    }
}

fn has(l: Val, r: Val, t: u16) -> bool {
    l.vartype() == t || r.vartype() == t
}

fn wider(a: u16, b: u16) -> u16 {
    let rank = |t| match t {
        vt::UI1 => 0,
        vt::I2 => 1,
        vt::I4 => 2,
        _ => 3,
    };
    if rank(a) >= rank(b) { a } else { b }
}

/// The integer type two integers share: VT_UI1 only of one and another or
/// EMPTY.
fn integers(l: Val, r: Val) -> Option<u16> {
    match (l, r) {
        (Val::Int(_, vt::UI1), Val::Empty) | (Val::Empty, Val::Int(_, vt::UI1)) => Some(vt::UI1),
        _ => Some(wider(integer_type(l)?, integer_type(r)?)),
    }
}

/// The same for `\`, `Mod` and the logical operators: a byte and EMPTY share
/// VT_I2.
fn bitwise(l: Val, r: Val) -> Option<u16> {
    Some(wider(integer_type(l)?, integer_type(r)?))
}

/// The type an arithmetic operator computes with, but for its exceptions.
fn arithmetic(l: Val, r: Val) -> u16 {
    let first = [vt::DECIMAL, vt::DATE, vt::CY, vt::R8].into_iter().find(|&t| has(l, r, t));
    match (first, integers(l, r)) {
        (Some(t), _) => t,
        (None, Some(t)) => t,
        // A float and an integer of more than 16 bits.
        (None, None) => {
            let long = |v| matches!(integer_type(v), Some(vt::I4 | vt::I8));
            if long(l) || long(r) { vt::R8 } else { vt::R4 }
        }
    }
}

fn double(v: Val) -> Result<f64, u32> {
    match convert(v, vt::R8)? {
        Val::R8(x) => Ok(x),
        _ => Err(hr::DISP_E_TYPEMISMATCH),
    }
}

fn whole(v: Val, t: u16) -> Result<i128, u32> {
    match convert(v, t)? {
        // TRUE is -1 for every operator.
        _ if matches!(v, Val::Bool(_)) => {
            let Val::Bool(b) = v else { return Ok(0) };
            Ok(b.into())
        }
        Val::Int(x, _) => Ok(x),
        _ => Err(hr::DISP_E_TYPEMISMATCH),
    }
}

fn decimal(v: Val) -> Result<Dec, u32> {
    match convert(v, vt::DECIMAL)? {
        Val::Dec(d) => Ok(d),
        _ => Err(hr::DISP_E_TYPEMISMATCH),
    }
}

fn currency(v: Val) -> Result<i64, u32> {
    match convert(v, vt::CY)? {
        Val::Cy(c) => Ok(c),
        _ => Err(hr::DISP_E_TYPEMISMATCH),
    }
}

/// An integer result in type `t`, or in the narrowest wider one that holds
/// it. VT_I8 has none.
fn grown(x: i128, t: u16) -> Result<Val, u32> {
    for wide in [t, vt::I2, vt::I4] {
        if wider(wide, t) == wide
            && let Some((lo, hi)) = int_range(wide)
            && (lo..=hi).contains(&x)
        {
            return Ok(Val::Int(x, wide));
        }
    }
    if t == vt::I8 { Err(hr::DISP_E_OVERFLOW) } else { Ok(Val::R8(x as f64)) }
}

/// A floating-point result in type `t`: a float grows to a double.
fn real(x: f64, t: u16) -> Result<Val, u32> {
    if !x.is_finite() {
        Err(hr::DISP_E_OVERFLOW)
    } else if t == vt::R4 && x.abs() <= f32::MAX.into() {
        Ok(Val::R4(x as f32))
    } else if t == vt::DATE && in_range(x) {
        Ok(Val::Date(x))
    } else {
        Ok(Val::R8(x))
    }
}

fn cy(x: i128) -> Result<Val, u32> {
    i64::try_from(x).map(Val::Cy).map_err(|_| hr::DISP_E_OVERFLOW)
}

/// The product of two currency values, half to even.
pub fn cy_times(a: i64, b: i64) -> Result<i64, u32> {
    let p = i128::from(a) * i128::from(b);
    let (q, rest) = (p / 10_000, p % 10_000);
    let up = rest.abs() > 5_000 || rest.abs() == 5_000 && q % 2 != 0;
    i64::try_from(q + if up { rest.signum() } else { 0 }).map_err(|_| hr::DISP_E_OVERFLOW)
}

/// `l op r`. `pow` is the C library's.
pub fn binary(op: Op, l: Val, r: Val, pow: fn(f64, f64) -> f64) -> Result<Val, u32> {
    let (mut l, mut r) = (l, r);
    if matches!(op, Op::Add | Op::Sub | Op::Mul) {
        (l, r) = (native(l)?, native(r)?);
    }
    l = language(l).ok_or(hr::DISP_E_TYPEMISMATCH)?;
    r = language(r).ok_or(hr::DISP_E_TYPEMISMATCH)?;
    match op {
        Op::And | Op::Or | Op::Xor | Op::Eqv | Op::Imp => return logical(op, l, r),
        _ => {}
    }
    if has(l, r, vt::NULL) {
        return Ok(Val::Null);
    }
    match op {
        Op::Add | Op::Sub | Op::Mul => sum_or_product(op, l, r),
        Op::Div => quotient(l, r),
        Op::Idiv | Op::Mod => integral(op, l, r),
        _ => power(double(l)?, double(r)?, pow).map(Val::R8),
    }
}

fn sum_or_product(op: Op, l: Val, r: Val) -> Result<Val, u32> {
    // "If only one expression is Empty, the other expression is returned
    // unchanged as result" (the language reference's `+`); a Boolean becomes
    // the Integer that [MS-VBAL] 5.6.9.3 has for it.
    match (op, l, r) {
        (Op::Add, Val::Empty, v) | (Op::Add, v, Val::Empty) if !matches!(v, Val::Empty | Val::Bool(_)) => {
            return Ok(v);
        }
        _ => {}
    }
    let mut t = arithmetic(l, r);
    if op == Op::Sub && l.vartype() == vt::DATE && r.vartype() == vt::DATE
        || op == Op::Mul && (t == vt::DATE || t == vt::CY && (has(l, r, vt::R4) || has(l, r, vt::R8)))
    {
        t = vt::R8;
    }
    match t {
        vt::DECIMAL => {
            let (a, b) = (decimal(l)?, decimal(r)?);
            match op {
                Op::Add => a.plus(b),
                Op::Sub => a.minus(b),
                _ => a.times(b),
            }
            .map(Val::Dec)
        }
        vt::CY => {
            let (a, b) = (currency(l)?, currency(r)?);
            match op {
                Op::Add => cy(i128::from(a) + i128::from(b)),
                Op::Sub => cy(i128::from(a) - i128::from(b)),
                _ => cy_times(a, b).map(Val::Cy),
            }
        }
        vt::R4 | vt::R8 | vt::DATE => {
            let (a, b) = (double(l)?, double(r)?);
            real(
                match op {
                    Op::Add => a + b,
                    Op::Sub => a - b,
                    _ => a * b,
                },
                t,
            )
        }
        t => {
            let (a, b) = (whole(l, t)?, whole(r, t)?);
            grown(
                match op {
                    Op::Add => a + b,
                    Op::Sub => a - b,
                    _ => a * b,
                },
                t,
            )
        }
    }
}

fn quotient(l: Val, r: Val) -> Result<Val, u32> {
    if has(l, r, vt::DECIMAL) {
        return decimal(l)?.over(decimal(r)?).map(Val::Dec);
    }
    let t = if arithmetic(l, r) == vt::R4 { vt::R4 } else { vt::R8 };
    let (a, b) = (double(l)?, double(r)?);
    if b == 0.0 {
        // 0 / 0 is an overflow, except of a real number by EMPTY.
        let known = matches!(l, Val::R4(_) | Val::R8(_) | Val::Date(_)) && r == Val::Empty;
        return Err(if a == 0.0 && !known { hr::DISP_E_OVERFLOW } else { hr::DISP_E_DIVBYZERO });
    }
    real(a / b, t)
}

/// `\` and `Mod`: of the operands rounded to integers.
fn integral(op: Op, l: Val, r: Val) -> Result<Val, u32> {
    let t = match bitwise(l, r) {
        Some(t) => t,
        None if has(l, r, vt::I8) => vt::I8,
        None => vt::I4,
    };
    let (a, b) = (whole(l, t)?, whole(r, t)?);
    if b == 0 {
        return Err(hr::DISP_E_DIVBYZERO);
    }
    grown(if op == Op::Idiv { a / b } else { a % b }, t)
}

/// `a` to the power of `b`. 0 to a negative power is "Invalid procedure call
/// or argument" ([MS-VBAL] 5.6.9.3.7); that a root of a negative number is so
/// too, and that E_INVALIDARG says it, is inferred.
pub fn power(a: f64, b: f64, pow: fn(f64, f64) -> f64) -> Result<f64, u32> {
    if a == 0.0 && b < 0.0 {
        return Err(hr::E_INVALIDARG);
    }
    let x = pow(a, b);
    if x.is_nan() {
        return Err(hr::E_INVALIDARG);
    }
    if x.is_finite() { Ok(x) } else { Err(hr::DISP_E_OVERFLOW) }
}

fn logical(op: Op, l: Val, r: Val) -> Result<Val, u32> {
    let null = |v: Val| v == Val::Null;
    let t = match (l, r) {
        (Val::Null, Val::Null) => return Ok(Val::Null),
        (Val::Null, v) | (v, Val::Null) => integer_type(v).unwrap_or(vt::I4),
        _ => bitwise(l, r).unwrap_or(if has(l, r, vt::I8) { vt::I8 } else { vt::I4 }),
    };
    let one = |v: Val| if null(v) { Ok(None) } else { whole(v, t).map(Some) };
    let x = match (op, one(l)?, one(r)?) {
        (Op::And, Some(a), Some(b)) => a & b,
        (Op::And, Some(0), None) | (Op::And, None, Some(0)) => 0,
        (Op::Or, Some(a), Some(b)) => a | b,
        (Op::Or, Some(a), None) | (Op::Or, None, Some(a)) if a != 0 => a,
        (Op::Xor, Some(a), Some(b)) => a ^ b,
        (Op::Eqv, Some(a), Some(b)) => !(a ^ b),
        (Op::Imp, Some(a), Some(b)) => !a | b,
        (Op::Imp, Some(a), None) if a != -1 => !a,
        (Op::Imp, None, Some(b)) if b != 0 => b,
        _ => return Ok(Val::Null),
    };
    let booleans = |v: Val| matches!(v, Val::Bool(_) | Val::Null);
    if booleans(l) && booleans(r) { Ok(Val::Bool(x as i16)) } else { Ok(bits(x, t)) }
}

/// The low bits of `x` as a value of type `t`.
fn bits(x: i128, t: u16) -> Val {
    Val::Int(if t == vt::UI1 { x & 0xFF } else { x }, t)
}

/// `op v`.
pub fn unary(op: Unary, v: Val) -> Result<Val, u32> {
    let v = match (op, v) {
        // The type stays the operand's.
        (Unary::Abs, Val::Int(x, t)) if native(v).is_err() => {
            let x = x.abs();
            let fits = int_range(t).is_some_and(|(lo, hi)| (lo..=hi).contains(&x));
            return if fits { Ok(Val::Int(x, t)) } else { grown(x, if t == vt::I1 { vt::I2 } else { vt::I4 }) };
        }
        (Unary::Not | Unary::Abs, v) => v,
        (_, v) => native(v)?,
    };
    let v = language(v).ok_or(hr::DISP_E_TYPEMISMATCH)?;
    if v == Val::Null {
        return Ok(v);
    }
    if op == Unary::Not {
        return match v {
            Val::Bool(b) => Ok(Val::Bool(!b)),
            v => {
                let t = integer_type(v).unwrap_or(vt::I4);
                Ok(bits(!whole(v, t)?, t))
            }
        };
    }
    match v {
        Val::R4(x) => Ok(Val::R4(match op {
            Unary::Neg => -x,
            Unary::Abs => x.abs(),
            Unary::Fix => toward(x.into(), false) as f32,
            _ => toward(x.into(), true) as f32,
        })),
        Val::R8(x) => real_unary(op, x).map(Val::R8),
        Val::Date(x) => real(real_unary(op, x)?, vt::DATE),
        Val::Cy(c) => cy(match (op, i128::from(c)) {
            (Unary::Neg, c) => -c,
            (Unary::Abs, c) => c.abs(),
            (Unary::Fix, c) => c / 10_000 * 10_000,
            (_, c) => c.div_euclid(10_000) * 10_000,
        })
        .or_else(|e| if matches!(op, Unary::Neg | Unary::Abs) { Ok(Val::R8(-(c as f64) / 10_000.0)) } else { Err(e) }),
        Val::Dec(d) => Ok(Val::Dec(match op {
            Unary::Neg => d.negated(),
            Unary::Abs => d.abs(),
            Unary::Fix => d.fix(),
            _ => d.floor(),
        })),
        v => {
            let t = integer_type(v).unwrap_or(vt::I2);
            let x = whole(v, t)?;
            let t = if op == Unary::Neg && t == vt::UI1 { vt::I2 } else { t };
            let x = match op {
                Unary::Neg => -x,
                Unary::Abs => x.abs(),
                _ => x,
            };
            // The one value whose opposite its type has not; VT_I8's becomes
            // a double too, as the language's `-` "subtracts from 0".
            grown(x, t).or(Ok(Val::R8(x as f64)))
        }
    }
}

fn real_unary(op: Unary, x: f64) -> Result<f64, u32> {
    Ok(match op {
        Unary::Neg => -x,
        Unary::Abs => x.abs(),
        Unary::Fix => toward(x, false),
        _ => toward(x, true),
    })
}

/// The integer part of `x`; `down` takes the next lower one of a negative
/// number with a fraction.
pub fn toward(x: f64, down: bool) -> f64 {
    // From 2^52 on a double has no fraction.
    if x.is_nan() || x.abs() >= 4_503_599_627_370_496.0 {
        return x;
    }
    let t = x as i64 as f64;
    if down && t > x { t - 1.0 } else { t }
}

/// `x` to `places` digits after the point, half to even ([MS-VBAL]
/// 5.5.1.2.1.1).
pub fn round_real(x: f64, places: u32) -> f64 {
    let unit = (0..places.min(309)).fold(1.0, |u, _| u * 10.0);
    let scaled = x * unit;
    match round_even(scaled) {
        // Past the digits a double has there is nothing to round.
        Some(n) if scaled.abs() < 9_007_199_254_740_992.0 => n as f64 / unit,
        _ => x,
    }
}

/// `VarRound`: the operand in its own type.
pub fn round(v: Val, places: i32) -> Result<Val, u32> {
    let places = u32::try_from(places).map_err(|_| hr::E_INVALIDARG)?;
    Ok(match language(v).ok_or(hr::DISP_E_TYPEMISMATCH)? {
        Val::R4(x) => Val::R4(round_real(x.into(), places) as f32),
        Val::R8(x) => Val::R8(round_real(x, places)),
        Val::Date(x) => Val::Date(round_real(x, places)),
        Val::Cy(c) => Val::Cy(round_cy(c, places)?),
        Val::Dec(d) => Val::Dec(d.round(places.min(28) as u8)),
        Val::Null => Val::Null,
        v => Val::Int(whole(v, integer_type(v).unwrap_or(vt::I2))?, integer_type(v).unwrap_or(vt::I2)),
    })
}

/// A currency value to `places` digits after the point, half to even.
pub fn round_cy(c: i64, places: u32) -> Result<i64, u32> {
    if places >= 4 {
        return Ok(c);
    }
    let unit = 10i64.pow(4 - places);
    let (q, rest) = (c / unit, c % unit);
    let up = 2 * rest.abs() > unit || 2 * rest.abs() == unit && q % 2 != 0;
    (q + if up { rest.signum() } else { 0 }).checked_mul(unit).ok_or(hr::DISP_E_OVERFLOW)
}

/// The order of two values, `None` with a NULL. No string is among them.
pub fn compare(l: Val, r: Val) -> Result<Option<Ordering>, u32> {
    match (native(l)?, native(r)?) {
        (Val::Error(a), Val::Error(b)) => return Ok(Some(a.cmp(&b))),
        _ => {}
    }
    let l = language(l).ok_or(hr::DISP_E_TYPEMISMATCH)?;
    let r = language(r).ok_or(hr::DISP_E_TYPEMISMATCH)?;
    if has(l, r, vt::NULL) {
        return Ok(None);
    }
    let t = if has(l, r, vt::R4) && has(l, r, vt::R8) { vt::R4 } else { arithmetic(l, r) };
    let real = |a: f64, b: f64| a.partial_cmp(&b).ok_or(hr::DISP_E_OVERFLOW);
    Ok(Some(match t {
        vt::DECIMAL => decimal(l)?.compare(decimal(r)?),
        vt::CY => currency(l)?.cmp(&currency(r)?),
        vt::R4 => real(f64::from(double(l)? as f32), f64::from(double(r)? as f32))?,
        vt::R8 | vt::DATE => real(double(l)?, double(r)?)?,
        t => whole(l, t)?.cmp(&whole(r, t)?),
    }))
}
