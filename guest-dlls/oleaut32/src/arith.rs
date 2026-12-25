//! The arithmetic, logical and comparison functions (D1320), over the
//! `automation` crate's `arith` and `com::decimal`.

use core::cmp::Ordering;

use automation::arith::{self, Op, Unary};
use com::decimal::Dec;
use com::hr;
use com::variant::{Val, convert as change, vt};
use guest_common::object::{Answer, OK, code};
use guest_common::ptr::GuestPtr;
use nt_types::Ptr;

use crate::bstr::{self, Bstr};
use crate::convert::{self, How, read_dec, write_dec};
use crate::variant::{Held, Operand};

fn pow(x: f64, y: f64) -> f64 {
    use crt::math::{Format, Function};
    f64::from_bits(guest_common::math::evaluate(Format::Binary64, Function::Pow, [x.to_bits(), y.to_bits(), 0], 0).bits)
}

/// The user's locale, which every function here without an LCID uses.
const USER: How = How { lcid: 0x400, flags: 0, words: true };

/// Write `f`'s result into the program's VARIANT at `out`, which is not
/// cleared before.
fn result(out: Ptr, f: impl FnOnce() -> Result<Held, u32>) -> u32 {
    let out = nt_types::wide(out);
    if out == 0 {
        return hr::E_INVALIDARG;
    }
    match f() {
        Ok(v) => {
            v.give(out);
            hr::S_OK
        }
        Err(e) => {
            Held::new().give(out);
            e
        }
    }
}

/// The number an operand is: a string becomes a double, or a DECIMAL beside
/// one.
fn number(v: &Operand, beside: &Operand) -> Result<Val, u32> {
    match v {
        Operand::Text(s) => {
            let t = if matches!(beside, Operand::Val(Val::Dec(_))) { vt::DECIMAL } else { vt::R8 };
            convert::from_text(convert::units_of(s.addr()), &USER, t)
        }
        Operand::Val(v) => Ok(*v),
    }
}

/// `HRESULT Var<Op>(LPVARIANT pvarLeft, LPVARIANT pvarRight, LPVARIANT
/// pvarResult)`
pub extern "system" fn binary<const OP: u8>(l: Ptr, r: Ptr, out: Ptr) -> u32 {
    const OPS: [Op; 12] =
        [Op::Add, Op::Sub, Op::Mul, Op::Div, Op::Idiv, Op::Mod, Op::Pow, Op::And, Op::Or, Op::Xor, Op::Eqv, Op::Imp];
    let op = OPS[usize::from(OP)];
    result(out, || {
        let (l, r) = (Operand::read(l)?, Operand::read(r)?);
        if let (Op::Add, Operand::Text(a), Operand::Text(b)) = (op, &l, &r) {
            return Ok(Held::of_text(bstr::joined(a.addr(), b.addr())?));
        }
        // EMPTY and a string: the string, unchanged.
        let (l, r) = match (op, l, r) {
            (Op::Add, Operand::Val(Val::Empty), Operand::Text(s))
            | (Op::Add, Operand::Text(s), Operand::Val(Val::Empty)) => {
                return Ok(Held::of_text(s));
            }
            (_, l, r) => (l, r),
        };
        arith::binary(op, number(&l, &r)?, number(&r, &l)?, pow).map(Held::of)
    })
}

/// `HRESULT Var<Op>(LPVARIANT pvarIn, LPVARIANT pvarResult)`
pub extern "system" fn unary<const OP: u8>(v: Ptr, out: Ptr) -> u32 {
    const OPS: [Unary; 5] = [Unary::Neg, Unary::Not, Unary::Abs, Unary::Fix, Unary::Int];
    result(out, || {
        let v = Operand::read(v)?;
        arith::unary(OPS[usize::from(OP)], number(&v, &v)?).map(Held::of)
    })
}

/// `HRESULT VarRound(LPVARIANT pvarIn, int cDecimals, LPVARIANT pvarResult)`
pub extern "system" fn VarRound(v: Ptr, places: i32, out: Ptr) -> u32 {
    result(out, || {
        let v = Operand::read(v)?;
        arith::round(number(&v, &v)?, places).map(Held::of)
    })
}

/// `HRESULT VarCat(LPVARIANT pvarLeft, LPVARIANT pvarRight, LPVARIANT
/// pvarResult)`: the texts of both; NULL is the empty text beside anything
/// else.
pub extern "system" fn VarCat(l: Ptr, r: Ptr, out: Ptr) -> u32 {
    let text = |v: Operand| match v {
        Operand::Text(s) => Ok(s),
        Operand::Val(Val::Null) => Bstr::new(&[]),
        Operand::Val(v) => convert::to_text(v, &USER),
    };
    result(out, || {
        let (l, r) = (Operand::read(l)?, Operand::read(r)?);
        if let (Operand::Val(Val::Null), Operand::Val(Val::Null)) = (&l, &r) {
            return Ok(Held::of(Val::Null));
        }
        let (l, r) = (text(l)?, text(r)?);
        Ok(Held::of_text(bstr::joined(l.addr(), r.addr())?))
    })
}

const VARCMP_NULL: u32 = 3;

/// `VARCMP_LT`, `VARCMP_EQ` or `VARCMP_GT`.
fn order(o: Ordering) -> u32 {
    (o as i32 + 1) as u32
}

/// `HRESULT VarCmp(LPVARIANT pvarLeft, LPVARIANT pvarRight, LCID lcid, ULONG
/// dwFlags)`: a number is less than any string; a date and a Boolean are
/// compared with what the string says ([MS-VBAL] 5.6.9.5).
pub extern "system" fn VarCmp(l: Ptr, r: Ptr, lcid: u32, flags: u32) -> u32 {
    let how = How { lcid, flags: 0, words: true };
    let f = || -> Answer {
        let (l, r) = (Operand::read(l)?, Operand::read(r)?);
        let against = |s: &Bstr, v: Val| -> Result<Ordering, u32> {
            match v {
                Val::Date(_) | Val::Bool(_) => {
                    let text = || convert::units_of(s.addr());
                    // A text that is no date is the number of one
                    // ([MS-VBAL] 5.5.1.2.4).
                    let s = match convert::from_text(text(), &how, v.vartype()) {
                        Err(_) if matches!(v, Val::Date(_)) => convert::from_text(text(), &how, vt::R8)?,
                        s => s?,
                    };
                    arith::compare(s, v)?.ok_or(hr::DISP_E_TYPEMISMATCH)
                }
                // Refuses what cannot be compared.
                Val::Error(_) | Val::Int(..) => arith::compare(v, Val::Empty).map(|_| Ordering::Greater),
                _ => Ok(Ordering::Greater),
            }
        };
        let strings = |l: u64, r: u64| match bstr::VarBstrCmp(nt_types::narrow(l), nt_types::narrow(r), lcid, flags) {
            o if o & 0x8000_0000 != 0 => Err(o),
            o => Ok(o),
        };
        match (&l, &r) {
            (Operand::Val(Val::Null), Operand::Text(_)) | (Operand::Text(_), Operand::Val(Val::Null)) => {
                Ok(VARCMP_NULL)
            }
            (Operand::Text(l), Operand::Text(r)) => strings(l.addr(), r.addr()),
            (Operand::Text(l), Operand::Val(Val::Empty)) => strings(l.addr(), 0),
            (Operand::Val(Val::Empty), Operand::Text(r)) => strings(0, r.addr()),
            (Operand::Text(l), Operand::Val(r)) => against(l, *r).map(order),
            (Operand::Val(l), Operand::Text(r)) => against(r, *l).map(Ordering::reverse).map(order),
            (Operand::Val(l), Operand::Val(r)) => Ok(arith::compare(*l, *r)?.map_or(VARCMP_NULL, order)),
        }
    };
    code(f())
}

// ------------------------------------------------------------ DECIMAL

fn give_dec(out: Ptr, d: Result<Dec, u32>) -> u32 {
    let out = nt_types::wide(out);
    code(d.and_then(|d| {
        if out == 0 {
            return Err(hr::E_INVALIDARG);
        }
        write_dec(out, d);
        OK
    }))
}

fn decs(l: Ptr, r: Ptr) -> Result<(Dec, Dec), u32> {
    Ok((read_dec(nt_types::wide(l))?, read_dec(nt_types::wide(r))?))
}

/// `HRESULT VarDec<Op>(LPDECIMAL pdecLeft, LPDECIMAL pdecRight, LPDECIMAL
/// pdecResult)`
pub extern "system" fn dec_binary<const OP: u8>(l: Ptr, r: Ptr, out: Ptr) -> u32 {
    type Operator = fn(Dec, Dec) -> Result<Dec, u32>;
    const OPS: [Operator; 4] = [Dec::plus, Dec::minus, Dec::times, Dec::over];
    give_dec(out, decs(l, r).and_then(|(l, r)| OPS[usize::from(OP)](l, r)))
}

/// `HRESULT VarDec<Op>(LPDECIMAL pdecIn, LPDECIMAL pdecResult)`
pub extern "system" fn dec_unary<const OP: u8>(v: Ptr, out: Ptr) -> u32 {
    const OPS: [fn(Dec) -> Dec; 4] = [Dec::negated, Dec::abs, Dec::fix, Dec::floor];
    give_dec(out, read_dec(nt_types::wide(v)).map(OPS[usize::from(OP)]))
}

/// `HRESULT VarDecRound(LPDECIMAL pdecIn, int cDecimals, LPDECIMAL
/// pdecResult)`
pub extern "system" fn VarDecRound(v: Ptr, places: i32, out: Ptr) -> u32 {
    let d = read_dec(nt_types::wide(v)).and_then(|d| {
        let places = u32::try_from(places).map_err(|_| hr::E_INVALIDARG)?;
        Ok(d.round(places.min(u8::MAX.into()) as u8))
    });
    give_dec(out, d)
}

/// `HRESULT VarDecCmp(LPDECIMAL pdecLeft, LPDECIMAL pdecRight)`
pub extern "system" fn VarDecCmp(l: Ptr, r: Ptr) -> u32 {
    code(decs(l, r).map(|(l, r)| order(l.compare(r))))
}

/// `HRESULT VarDecCmpR8(LPDECIMAL pdecLeft, double dblRight)`: compared as
/// DECIMALs.
pub extern "system" fn VarDecCmpR8(l: Ptr, r: f64) -> u32 {
    code(read_dec(nt_types::wide(l)).and_then(|l| arith::compare(Val::Dec(l), Val::R8(r))).map(|o| o.map_or(3, order)))
}

// ------------------------------------------------------------ currency

/// Write a currency value.
fn give_cy(out: Ptr, c: Result<i64, u32>) -> u32 {
    let out = nt_types::wide(out);
    code(c.and_then(|c| {
        if out == 0 {
            return Err(hr::E_INVALIDARG);
        }
        GuestPtr::<i64>::new(out).write(c);
        OK
    }))
}

fn within(c: i128) -> Result<i64, u32> {
    i64::try_from(c).map_err(|_| hr::DISP_E_OVERFLOW)
}

/// `HRESULT VarCyAdd(CY cyLeft, CY cyRight, LPCY pcyResult)`
pub extern "system" fn VarCyAdd(l: i64, r: i64, out: Ptr) -> u32 {
    give_cy(out, within(i128::from(l) + i128::from(r)))
}

/// `HRESULT VarCySub(CY cyLeft, CY cyRight, LPCY pcyResult)`
pub extern "system" fn VarCySub(l: i64, r: i64, out: Ptr) -> u32 {
    give_cy(out, within(i128::from(l) - i128::from(r)))
}

/// `HRESULT VarCyMul(CY cyLeft, CY cyRight, LPCY pcyResult)`
pub extern "system" fn VarCyMul(l: i64, r: i64, out: Ptr) -> u32 {
    give_cy(out, arith::cy_times(l, r))
}

/// `HRESULT VarCyMulI4(CY cyLeft, LONG lRight, LPCY pcyResult)`
pub extern "system" fn VarCyMulI4(l: i64, r: i32, out: Ptr) -> u32 {
    give_cy(out, within(i128::from(l) * i128::from(r)))
}

/// `HRESULT VarCyMulI8(CY cyLeft, LONG64 lRight, LPCY pcyResult)`
pub extern "system" fn VarCyMulI8(l: i64, r: i64, out: Ptr) -> u32 {
    give_cy(out, within(i128::from(l) * i128::from(r)))
}

/// `HRESULT VarCy<Op>(CY cyIn, LPCY pcyResult)`
pub extern "system" fn cy_unary<const OP: u8>(c: i64, out: Ptr) -> u32 {
    const OPS: [Unary; 4] = [Unary::Neg, Unary::Abs, Unary::Fix, Unary::Int];
    give_cy(
        out,
        match arith::unary(OPS[usize::from(OP)], Val::Cy(c)) {
            Ok(Val::Cy(c)) => Ok(c),
            _ => Err(hr::DISP_E_OVERFLOW),
        },
    )
}

/// `HRESULT VarCyRound(CY cyIn, int cDecimals, LPCY pcyResult)`
pub extern "system" fn VarCyRound(c: i64, places: i32, out: Ptr) -> u32 {
    give_cy(out, u32::try_from(places).map_err(|_| hr::E_INVALIDARG).and_then(|p| arith::round_cy(c, p)))
}

/// `HRESULT VarCyCmp(CY cyLeft, CY cyRight)`
pub extern "system" fn VarCyCmp(l: i64, r: i64) -> u32 {
    order(l.cmp(&r))
}

/// `HRESULT VarCyCmpR8(CY cyLeft, double dblRight)`: compared as currency.
pub extern "system" fn VarCyCmpR8(l: i64, r: f64) -> u32 {
    code(change(Val::R8(r), vt::CY).and_then(|r| arith::compare(Val::Cy(l), r)).map(|o| o.map_or(3, order)))
}

// ------------------------------------------------------------ real

fn give_real(out: Ptr, x: Result<f64, u32>) -> u32 {
    let out = nt_types::wide(out);
    code(x.and_then(|x| {
        if out == 0 {
            return Err(hr::E_INVALIDARG);
        }
        GuestPtr::<f64>::new(out).write(x);
        OK
    }))
}

/// `HRESULT VarR4CmpR8(float fltLeft, double dblRight)`: compared as floats
/// ([MS-VBAL] 5.6.9.5).
pub extern "system" fn VarR4CmpR8(l: f32, r: f64) -> u32 {
    code(arith::compare(Val::R4(l), Val::R8(r)).map(|o| o.map_or(3, order)))
}

/// `HRESULT VarR8Pow(double dblLeft, double dblRight, double *pdblResult)`
pub extern "system" fn VarR8Pow(l: f64, r: f64, out: Ptr) -> u32 {
    give_real(out, arith::power(l, r, pow))
}

/// `HRESULT VarR8Round(double dblIn, int cDecimals, double *pdblResult)`
pub extern "system" fn VarR8Round(x: f64, places: i32, out: Ptr) -> u32 {
    give_real(out, u32::try_from(places).map_err(|_| hr::E_INVALIDARG).map(|p| arith::round_real(x, p)))
}

guest_common::own_entry! {
    VarAdd => binary::<0>,
    VarSub => binary::<1>,
    VarMul => binary::<2>,
    VarDiv => binary::<3>,
    VarIdiv => binary::<4>,
    VarMod => binary::<5>,
    VarPow => binary::<6>,
    VarAnd => binary::<7>,
    VarOr => binary::<8>,
    VarXor => binary::<9>,
    VarEqv => binary::<10>,
    VarImp => binary::<11>,
    VarNeg => unary::<0>,
    VarNot => unary::<1>,
    VarAbs => unary::<2>,
    VarFix => unary::<3>,
    VarInt => unary::<4>,
    VarRound => VarRound,
    VarCat => VarCat,
    VarCmp => VarCmp,
    VarDecAdd => dec_binary::<0>,
    VarDecSub => dec_binary::<1>,
    VarDecMul => dec_binary::<2>,
    VarDecDiv => dec_binary::<3>,
    VarDecNeg => dec_unary::<0>,
    VarDecAbs => dec_unary::<1>,
    VarDecFix => dec_unary::<2>,
    VarDecInt => dec_unary::<3>,
    VarDecRound => VarDecRound,
    VarDecCmp => VarDecCmp,
    VarDecCmpR8 => VarDecCmpR8,
    VarCyAdd => VarCyAdd,
    VarCySub => VarCySub,
    VarCyMul => VarCyMul,
    VarCyMulI4 => VarCyMulI4,
    VarCyMulI8 => VarCyMulI8,
    VarCyNeg => cy_unary::<0>,
    VarCyAbs => cy_unary::<1>,
    VarCyFix => cy_unary::<2>,
    VarCyInt => cy_unary::<3>,
    VarCyRound => VarCyRound,
    VarCyCmp => VarCyCmp,
    VarCyCmpR8 => VarCyCmpR8,
    VarR4CmpR8 => VarR4CmpR8,
    VarR8Pow => VarR8Pow,
    VarR8Round => VarR8Round,
}
