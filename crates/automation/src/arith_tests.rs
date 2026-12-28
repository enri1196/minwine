extern crate std;

use super::arith::{Op, Unary, binary, compare, cy_times, power, round, round_cy, round_real, toward, unary};
use com::decimal::Dec;
use com::hr;
use com::variant::{Val, vt};
use core::cmp::Ordering;
use std::vec;
use std::vec::Vec;

fn i(x: i128, t: u16) -> Val {
    Val::Int(x, t)
}

fn go(op: Op, l: Val, r: Val) -> Result<Val, u32> {
    binary(op, l, r, f64::powf)
}

fn all() -> Vec<Val> {
    let mut v = vec![
        Val::Empty,
        Val::Null,
        Val::Error(5),
        Val::Dec(Dec::from_int(3).unwrap()),
        Val::Dec(Dec::from_int(0).unwrap()),
    ];
    v.extend([Val::Bool(-1), Val::Bool(0)]);
    v.extend([0.0, 1.0, -2.5, 65535.4, f64::MAX, f64::MIN_POSITIVE, f64::INFINITY, f64::NAN].map(Val::R8));
    v.extend([1.5, f32::MAX, f32::NAN].map(Val::R4));
    v.extend([36526.5, 2_958_465.0, -657_434.0].map(Val::Date));
    v.extend([1, -1, i64::MAX, i64::MIN].map(Val::Cy));
    for (t, lo, hi) in [
        (vt::I1, -128, 127),
        (vt::UI1, 0, 255),
        (vt::I2, -32768, 32767),
        (vt::UI2, 0, 65535),
        (vt::I4, i32::MIN.into(), i32::MAX.into()),
        (vt::INT, i32::MIN.into(), i32::MAX.into()),
        (vt::UI4, 0, u32::MAX.into()),
        (vt::UINT, 0, u32::MAX.into()),
        (vt::I8, i64::MIN.into(), i64::MAX.into()),
        (vt::UI8, 0, u64::MAX.into()),
    ] {
        v.extend([lo, 0, 1, hi].map(|x| i(x, t)));
    }
    v
}

const OPS: [Op; 12] =
    [Op::Add, Op::Sub, Op::Mul, Op::Div, Op::Idiv, Op::Mod, Op::Pow, Op::And, Op::Or, Op::Xor, Op::Eqv, Op::Imp];

/// Every pair of the limits of every type has a result that fits its type, or
/// one of the documented errors.
#[test]
fn every_pair_answers() {
    let good = |r: Result<Val, u32>| match r {
        Ok(Val::Int(x, t)) => {
            let (lo, hi) = com::variant::int_range(t).unwrap();
            assert!((lo..=hi).contains(&x), "{x} as {t}");
        }
        Ok(Val::R8(x)) => assert!(x.is_finite()),
        Ok(_) => {}
        Err(e) => assert!(
            [
                hr::DISP_E_OVERFLOW,
                hr::DISP_E_TYPEMISMATCH,
                hr::DISP_E_BADVARTYPE,
                hr::DISP_E_DIVBYZERO,
                hr::E_INVALIDARG
            ]
            .contains(&e),
            "{e:#x}"
        ),
    };
    for l in all() {
        for r in all() {
            for op in OPS {
                // `+` gives the operand beside EMPTY as it is.
                if op != Op::Add || l != Val::Empty && r != Val::Empty {
                    good(go(op, l, r));
                }
            }
            if let (Ok(Some(a)), Ok(Some(b))) = (compare(l, r), compare(r, l)) {
                assert_eq!(a, b.reverse(), "{l:?} {r:?}");
            }
        }
        for op in [Unary::Not, Unary::Neg, Unary::Abs, Unary::Fix, Unary::Int] {
            if !matches!(l, Val::R4(_) | Val::R8(_)) {
                good(unary(op, l));
            }
        }
        for places in [-1, 0, 2, 400, i32::MAX] {
            let one = !matches!(l, Val::Error(_) | Val::Cy(_)) && unary(Unary::Abs, l) != Err(hr::DISP_E_BADVARTYPE);
            assert!(round(l, places).is_ok() || places < 0 || !one);
        }
    }
}

#[test]
fn a_result_has_the_type_of_the_language() {
    let two = |t| i(2, t);
    for (l, r, t) in
        [(vt::UI1, vt::UI1, vt::UI1), (vt::UI1, vt::I2, vt::I2), (vt::I2, vt::I4, vt::I4), (vt::I8, vt::UI1, vt::I8)]
    {
        assert_eq!(go(Op::Add, two(l), two(r)), Ok(i(4, t)));
        assert_eq!(go(Op::Add, two(r), two(l)), Ok(i(4, t)));
    }
    assert_eq!(go(Op::Add, two(vt::I2), Val::R4(1.5)), Ok(Val::R4(3.5)));
    assert_eq!(go(Op::Add, two(vt::I4), Val::R4(1.5)), Ok(Val::R8(3.5)));
    assert_eq!(go(Op::Add, Val::Cy(5), Val::R8(1.0)), Ok(Val::Cy(10_005)));
    assert_eq!(go(Op::Mul, Val::Cy(5_000), Val::R8(3.0)), Ok(Val::R8(1.5)));
    assert_eq!(go(Op::Add, Val::Empty, Val::Empty), Ok(i(0, vt::I2)));
    assert_eq!(go(Op::Add, Val::Empty, Val::Null), Ok(Val::Null));
    assert_eq!(go(Op::Add, Val::Empty, Val::Bool(-1)), Ok(i(-1, vt::I2)));
    assert_eq!(go(Op::Sub, Val::Date(3.0), Val::Date(1.0)), Ok(Val::R8(2.0)));
    assert_eq!(go(Op::Sub, i(0, vt::UI1), i(1, vt::UI1)), Ok(i(-1, vt::I2)));
    assert_eq!(go(Op::Mul, i(i32::MIN.into(), vt::I4), i(-1, vt::I4)), Ok(Val::R8(2_147_483_648.0)));
    assert_eq!(go(Op::Idiv, i(i64::MIN.into(), vt::I8), i(-1, vt::I8)), Ok(Val::R8(9_223_372_036_854_775_808.0)));
    // Windows' answers for the types that the language does not have.
    assert_eq!(go(Op::Div, i(7, vt::UI2), two(vt::I2)), Err(hr::DISP_E_BADVARTYPE));
    assert_eq!(go(Op::Idiv, i(7, vt::UI8), two(vt::I2)), Ok(i(3, vt::I4)));
    assert_eq!(go(Op::Or, i(u32::MAX.into(), vt::UI4), i(0, vt::I2)), Ok(i(-1, vt::I4)));
    assert_eq!(go(Op::Pow, i(u32::MAX.into(), vt::UI4), i(1, vt::I2)), Ok(Val::R8(u32::MAX.into())));
}

/// The tables of Learn's VarAnd, VarOr, VarXor, VarEqv and VarImp.
#[test]
fn null_in_the_logical_operators() {
    let (t, f, n) = (Val::Bool(-1), Val::Bool(0), Val::Null);
    for (op, rows) in [
        (Op::And, [(t, n, n), (f, n, f), (n, t, n), (n, f, f), (n, n, n)]),
        (Op::Or, [(t, n, t), (f, n, n), (n, t, t), (n, f, n), (n, n, n)]),
        (Op::Xor, [(t, n, n), (f, n, n), (n, t, n), (n, f, n), (n, n, n)]),
        (Op::Eqv, [(t, n, n), (f, n, n), (n, t, n), (n, f, n), (n, n, n)]),
        (Op::Imp, [(t, n, n), (f, n, t), (n, t, t), (n, f, n), (n, n, n)]),
    ] {
        for (l, r, want) in rows {
            assert_eq!(go(op, l, r), Ok(want), "{op:?} {l:?} {r:?}");
        }
    }
}

#[test]
fn a_byte_has_eight_bits() {
    assert_eq!(unary(Unary::Not, i(1, vt::UI1)), Ok(i(254, vt::UI1)));
    assert_eq!(go(Op::Eqv, i(1, vt::UI1), i(3, vt::UI1)), Ok(i(253, vt::UI1)));
    assert_eq!(go(Op::Or, i(1, vt::UI1), Val::Empty), Ok(i(1, vt::I2)));
}

#[test]
fn one_operand() {
    assert_eq!(unary(Unary::Neg, i(-32768, vt::I2)), Ok(i(32768, vt::I4)));
    assert_eq!(unary(Unary::Neg, i(i64::MIN.into(), vt::I8)), Ok(Val::R8(9_223_372_036_854_775_808.0)));
    assert_eq!(unary(Unary::Neg, i(1, vt::UI2)), Err(hr::DISP_E_BADVARTYPE));
    assert_eq!(unary(Unary::Abs, i(1, vt::INT)), Err(hr::DISP_E_BADVARTYPE));
    assert_eq!(unary(Unary::Fix, Val::R8(-2.5)), Ok(Val::R8(-2.0)));
    assert_eq!(unary(Unary::Int, Val::R8(-2.5)), Ok(Val::R8(-3.0)));
    assert_eq!(unary(Unary::Int, Val::Cy(-1)), Ok(Val::Cy(-10_000)));
    assert_eq!(toward(-1e300, true), -1e300);
    assert!(toward(f64::NAN, true).is_nan());
}

#[test]
fn rounding_is_to_even() {
    for (x, places, want) in
        [(0.5, 0, 0.0), (1.5, 0, 2.0), (2.5, 0, 2.0), (-2.5, 0, -2.0), (0.125, 2, 0.12), (1e300, 5, 1e300)]
    {
        assert_eq!(round_real(x, places), want);
    }
    for (c, places, want) in
        [(12_250, 2, 12_200), (12_350, 2, 12_400), (-15_000, 0, -20_000), (-25_000, 0, -20_000), (7, 9, 7)]
    {
        assert_eq!(round_cy(c, places), Ok(want));
    }
    assert_eq!(round_cy(i64::MAX, 0), Err(hr::DISP_E_OVERFLOW));
    for (a, b, want) in [(1, 5_000, 0), (3, 5_000, 2), (-1, 5_001, -1), (i64::MAX, 10_000, i64::MAX)] {
        assert_eq!(cy_times(a, b), Ok(want));
    }
    assert_eq!(cy_times(i64::MAX, 10_001), Err(hr::DISP_E_OVERFLOW));
}

#[test]
fn powers_and_order() {
    assert_eq!(power(0.0, 0.0, f64::powf), Ok(1.0));
    assert_eq!(power(0.0, -1.0, f64::powf), Err(hr::E_INVALIDARG));
    assert_eq!(power(-1.0, 0.5, f64::powf), Err(hr::E_INVALIDARG));
    assert_eq!(power(10.0, 400.0, f64::powf), Err(hr::DISP_E_OVERFLOW));
    assert_eq!(compare(Val::Null, Val::Error(1)), Err(hr::DISP_E_TYPEMISMATCH));
    assert_eq!(compare(Val::Null, Val::Empty), Ok(None));
    assert_eq!(compare(Val::Bool(-1), Val::Bool(0)), Ok(Some(Ordering::Less)));
    assert_eq!(compare(Val::Bool(-1), i(200, vt::UI1)), Ok(Some(Ordering::Greater)));
    assert_eq!(compare(i(7, vt::INT), i(7, vt::I4)), Ok(Some(Ordering::Equal)));
    assert_eq!(compare(i(7, vt::I4), i(7, vt::INT)), Err(hr::DISP_E_BADVARTYPE));
    assert_eq!(compare(i(7, vt::UINT), i(7, vt::I4)), Err(hr::DISP_E_BADVARTYPE));
    assert_eq!(compare(Val::R4(0.1), Val::R8(0.1)), Ok(Some(Ordering::Equal)));
    assert_eq!(compare(Val::R8(f64::NAN), Val::R8(0.1)), Err(hr::DISP_E_OVERFLOW));
}
