//! The arithmetic, logical and comparison functions (D1320), over the
//! `automation` crate's `arith` and `com::decimal`.

use core::cmp::Ordering;

use automation::arith::{self, Op, Unary};
use com::decimal::Dec;
use com::hr;
use com::variant::{Val, convert as change, vt};
use guest_common::com::BStr;
use guest_common::object::{Answer, OK, code};
use guest_common::ptr::{GuestPtr, Pod};
use nt_types::abi::{Decimal, Variant};

use crate::base::touch;
use crate::bstr::{self, Bstr};
use crate::convert::{self, How, read_dec, write_dec};
use crate::locale::LOCALE_USER_DEFAULT;
use crate::variant::{Held, Operand, Side};

fn pow(x: f64, y: f64) -> f64 {
    use crt::math::{Format, Function};
    f64::from_bits(guest_common::math::evaluate(Format::Binary64, Function::Pow, [x.to_bits(), y.to_bits(), 0], 0).bits)
}

/// The user's locale, which every function here without an LCID uses.
const USER: How = How { lcid: LOCALE_USER_DEFAULT, flags: 0, words: true };

/// Write `f`'s result into the program's VARIANT at `out`, which is not
/// cleared before.
fn result(out: GuestPtr<Variant>, f: impl FnOnce() -> Result<Held, u32>) -> u32 {
    if out.is_null() {
        return hr::E_INVALIDARG;
    }
    // Before there is a text that nobody would free.
    touch(out);
    let (v, answer) = f().map_or_else(|e| (Held::new(), e), |v| (v, hr::S_OK));
    v.give(out);
    answer
}

/// Give the program a number.
fn give<T: Pod>(out: GuestPtr<T>, x: Result<T, u32>) -> u32 {
    code(x.and_then(|x| {
        if out.is_null() {
            return Err(hr::E_INVALIDARG);
        }
        out.write(x);
        OK
    }))
}

/// The number an operand is: a string becomes a double, or a DECIMAL beside
/// one.
fn number(v: &Operand, beside: &Operand) -> Result<Val, u32> {
    match v {
        Operand::Text(s) => {
            let t = if matches!(beside, Operand::Val(Val::Dec(_))) { vt::DECIMAL } else { vt::R8 };
            convert::from_text(convert::units_of(s.ptr()), &USER, t)
        }
        Operand::Val(v) => Ok(*v),
    }
}

/// `v`, unless it is an error, which is no operand.
fn passes(v: &Operand) -> Result<&Operand, u32> {
    if matches!(v, Operand::Val(Val::Error(_))) { Err(hr::DISP_E_TYPEMISMATCH) } else { Ok(v) }
}

/// The values of the operands of `op`, or none when the result is Null whatever
/// they are. Which one is asked, and in what order, is by native runs D19, D20 and
/// D22.
fn operands(op: Op, l: &Side, r: &Side) -> Result<Option<(Operand, Operand)>, u32> {
    let sum = matches!(op, Op::Add | Op::Sub | Op::Mul | Op::Div);
    if sum {
        l.addable(r, op != Op::Add)?;
        // Null beside an object, which is not asked, or in a sum beside a string.
        let hidden = |t: u16| t == vt::DISPATCH || op == Op::Add && t == vt::BSTR;
        if l.vt() == vt::NULL && hidden(r.vt()) || r.vt() == vt::NULL && hidden(l.vt()) {
            return Ok(None);
        }
    }
    let unknown = if sum { hr::DISP_E_BADVARTYPE } else { hr::DISP_E_TYPEMISMATCH };
    let left = l.value(unknown)?;
    if !sum {
        passes(&left)?;
    }
    // The left one is a number before the right object is asked.
    if op != Op::Add && r.vt() == vt::DISPATCH {
        number(&left, &left)?;
    }
    Ok(Some((left, r.value(unknown)?)))
}

fn operate(op: Op, l: GuestPtr<Variant>, r: GuestPtr<Variant>) -> Result<Held, u32> {
    let Some((l, r)) = operands(op, &Side::read(l)?, &Side::read(r)?)? else {
        return Ok(Held::of(Val::Null));
    };
    if let (Op::Add, Operand::Text(a), Operand::Text(b)) = (op, &l, &r) {
        return Ok(Held::of_text(Bstr::joined(a.ptr(), b.ptr())?));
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
}

/// `HRESULT Var<Op>(LPVARIANT pvarLeft, LPVARIANT pvarRight, LPVARIANT
/// pvarResult)`
pub extern "system" fn binary<const OP: u8>(l: GuestPtr<Variant>, r: GuestPtr<Variant>, out: GuestPtr<Variant>) -> u32 {
    const OPS: [Op; 12] =
        [Op::Add, Op::Sub, Op::Mul, Op::Div, Op::Idiv, Op::Mod, Op::Pow, Op::And, Op::Or, Op::Xor, Op::Eqv, Op::Imp];
    result(out, || operate(OPS[usize::from(OP)], l, r))
}

/// `HRESULT Var<Op>(LPVARIANT pvarIn, LPVARIANT pvarResult)`
pub extern "system" fn unary<const OP: u8>(v: GuestPtr<Variant>, out: GuestPtr<Variant>) -> u32 {
    const OPS: [Unary; 5] = [Unary::Neg, Unary::Not, Unary::Abs, Unary::Fix, Unary::Int];
    result(out, || {
        let v = Operand::read(v)?;
        arith::unary(OPS[usize::from(OP)], number(&v, &v)?).map(Held::of)
    })
}

/// `HRESULT VarRound(LPVARIANT pvarIn, int cDecimals, LPVARIANT pvarResult)`
pub extern "system" fn VarRound(v: GuestPtr<Variant>, places: i32, out: GuestPtr<Variant>) -> u32 {
    result(out, || {
        let v = Operand::read(v)?;
        arith::round(number(&v, &v)?, places).map(Held::of)
    })
}

/// `HRESULT VarCat(LPVARIANT pvarLeft, LPVARIANT pvarRight, LPVARIANT
/// pvarResult)`: the texts of both; NULL is the empty text beside anything
/// else.
pub extern "system" fn VarCat(l: GuestPtr<Variant>, r: GuestPtr<Variant>, out: GuestPtr<Variant>) -> u32 {
    let text = |v: Operand| match v {
        Operand::Text(s) => Ok(s),
        Operand::Val(Val::Null) => Bstr::new(&[]),
        Operand::Val(v) => convert::to_text(v, &USER),
    };
    result(out, || {
        let l = Operand::read(l)?;
        passes(&l)?;
        let r = Operand::read(r)?;
        if let (Operand::Val(Val::Null), Operand::Val(Val::Null)) = (&l, &r) {
            return Ok(Held::of(Val::Null));
        }
        let (l, r) = (text(l)?, text(r)?);
        Ok(Held::of_text(Bstr::joined(l.ptr(), r.ptr())?))
    })
}

const VARCMP_NULL: u32 = 3;

/// `VARCMP_LT`, `VARCMP_EQ` or `VARCMP_GT`.
fn order(o: Ordering) -> u32 {
    (o as i32 + 1) as u32
}

/// `HRESULT VarCmp(LPVARIANT pvarLeft, LPVARIANT pvarRight, LCID lcid, ULONG
/// dwFlags)`: whatever has no text is less than any string, a date and a
/// Boolean included, whatever the string says (native run r2; [MS-VBAL]
/// 5.6.9.5 has those two apart).
pub extern "system" fn VarCmp(l: GuestPtr<Variant>, r: GuestPtr<Variant>, lcid: u32, flags: u32) -> u32 {
    let f = || -> Answer {
        let (l, r) = (Side::read(l)?, Side::read(r)?);
        l.comparable(&r)?;
        let (l, r) = (l.value(hr::DISP_E_BADVARTYPE)?, r.value(hr::DISP_E_BADVARTYPE)?);
        // Refuses what cannot be compared.
        let above = |v: Val| arith::compare(v, Val::Empty).map(|_| Ordering::Greater);
        let strings = |l: GuestPtr<BStr>, r: GuestPtr<BStr>| match bstr::VarBstrCmp(l, r, lcid, flags) {
            o if o & 0x8000_0000 != 0 => Err(o),
            o => Ok(o),
        };
        match (&l, &r) {
            (Operand::Val(Val::Null), Operand::Text(_)) | (Operand::Text(_), Operand::Val(Val::Null)) => {
                Ok(VARCMP_NULL)
            }
            (Operand::Text(l), Operand::Text(r)) => strings(l.ptr(), r.ptr()),
            (Operand::Text(l), Operand::Val(Val::Empty)) => strings(l.ptr(), GuestPtr::null()),
            (Operand::Val(Val::Empty), Operand::Text(r)) => strings(GuestPtr::null(), r.ptr()),
            (Operand::Text(_), Operand::Val(r)) => above(*r).map(order),
            (Operand::Val(l), Operand::Text(_)) => above(*l).map(Ordering::reverse).map(order),
            (Operand::Val(l), Operand::Val(r)) => Ok(arith::compare(*l, *r)?.map_or(VARCMP_NULL, order)),
        }
    };
    code(f())
}

// ------------------------------------------------------------ DECIMAL

fn give_dec(out: GuestPtr<Decimal>, d: Result<Dec, u32>) -> u32 {
    code(d.and_then(|d| {
        if out.is_null() {
            return Err(hr::E_INVALIDARG);
        }
        write_dec(out, d);
        OK
    }))
}

fn decs(l: GuestPtr<Decimal>, r: GuestPtr<Decimal>) -> Result<(Dec, Dec), u32> {
    Ok((read_dec(l)?, read_dec(r)?))
}

/// `HRESULT VarDec<Op>(LPDECIMAL pdecLeft, LPDECIMAL pdecRight, LPDECIMAL
/// pdecResult)`
pub extern "system" fn dec_binary<const OP: u8>(
    l: GuestPtr<Decimal>,
    r: GuestPtr<Decimal>,
    out: GuestPtr<Decimal>,
) -> u32 {
    type Operator = fn(Dec, Dec) -> Result<Dec, u32>;
    const OPS: [Operator; 4] = [Dec::plus, Dec::minus, Dec::times, Dec::over];
    give_dec(out, decs(l, r).and_then(|(l, r)| OPS[usize::from(OP)](l, r)))
}

/// `HRESULT VarDec<Op>(LPDECIMAL pdecIn, LPDECIMAL pdecResult)`
pub extern "system" fn dec_unary<const OP: u8>(v: GuestPtr<Decimal>, out: GuestPtr<Decimal>) -> u32 {
    const OPS: [fn(Dec) -> Dec; 4] = [Dec::negated, Dec::abs, Dec::fix, Dec::floor];
    give_dec(out, read_dec(v).map(OPS[usize::from(OP)]))
}

/// `HRESULT VarDecRound(LPDECIMAL pdecIn, int cDecimals, LPDECIMAL
/// pdecResult)`
pub extern "system" fn VarDecRound(v: GuestPtr<Decimal>, places: i32, out: GuestPtr<Decimal>) -> u32 {
    let d = read_dec(v).and_then(|d| {
        let places = u32::try_from(places).map_err(|_| hr::E_INVALIDARG)?;
        Ok(d.round(places.min(u8::MAX.into()) as u8))
    });
    give_dec(out, d)
}

/// `HRESULT VarDecCmp(LPDECIMAL pdecLeft, LPDECIMAL pdecRight)`
pub extern "system" fn VarDecCmp(l: GuestPtr<Decimal>, r: GuestPtr<Decimal>) -> u32 {
    code(decs(l, r).map(|(l, r)| order(l.compare(r))))
}

/// `HRESULT VarDecCmpR8(LPDECIMAL pdecLeft, double dblRight)`: compared as
/// DECIMALs; a double beyond them is beyond any.
pub extern "system" fn VarDecCmpR8(l: GuestPtr<Decimal>, r: f64) -> u32 {
    code(read_dec(l).and_then(|l| match arith::compare(Val::Dec(l), Val::R8(r)) {
        Err(hr::DISP_E_OVERFLOW) if !r.is_nan() => Ok(order(if r > 0.0 { Ordering::Less } else { Ordering::Greater })),
        o => o.map(|o| o.map_or(VARCMP_NULL, order)),
    }))
}

// ------------------------------------------------------------ currency

fn within(c: i128) -> Result<i64, u32> {
    i64::try_from(c).map_err(|_| hr::DISP_E_OVERFLOW)
}

/// `HRESULT VarCyAdd(CY cyLeft, CY cyRight, LPCY pcyResult)`
pub extern "system" fn VarCyAdd(l: i64, r: i64, out: GuestPtr<i64>) -> u32 {
    give(out, within(i128::from(l) + i128::from(r)))
}

/// `HRESULT VarCySub(CY cyLeft, CY cyRight, LPCY pcyResult)`
pub extern "system" fn VarCySub(l: i64, r: i64, out: GuestPtr<i64>) -> u32 {
    give(out, within(i128::from(l) - i128::from(r)))
}

/// `HRESULT VarCyMul(CY cyLeft, CY cyRight, LPCY pcyResult)`
pub extern "system" fn VarCyMul(l: i64, r: i64, out: GuestPtr<i64>) -> u32 {
    give(out, arith::cy_times(l, r))
}

/// `HRESULT VarCyMulI4(CY cyLeft, LONG lRight, LPCY pcyResult)`
pub extern "system" fn VarCyMulI4(l: i64, r: i32, out: GuestPtr<i64>) -> u32 {
    give(out, within(i128::from(l) * i128::from(r)))
}

/// `HRESULT VarCyMulI8(CY cyLeft, LONG64 lRight, LPCY pcyResult)`
pub extern "system" fn VarCyMulI8(l: i64, r: i64, out: GuestPtr<i64>) -> u32 {
    give(out, within(i128::from(l) * i128::from(r)))
}

/// `HRESULT VarCy<Op>(CY cyIn, LPCY pcyResult)`
pub extern "system" fn cy_unary<const OP: u8>(c: i64, out: GuestPtr<i64>) -> u32 {
    const OPS: [Unary; 4] = [Unary::Neg, Unary::Abs, Unary::Fix, Unary::Int];
    give(
        out,
        match arith::unary(OPS[usize::from(OP)], Val::Cy(c)) {
            Ok(Val::Cy(c)) => Ok(c),
            _ => Err(hr::DISP_E_OVERFLOW),
        },
    )
}

/// `HRESULT VarCyRound(CY cyIn, int cDecimals, LPCY pcyResult)`
pub extern "system" fn VarCyRound(c: i64, places: i32, out: GuestPtr<i64>) -> u32 {
    give(out, u32::try_from(places).map_err(|_| hr::E_INVALIDARG).and_then(|p| arith::round_cy(c, p)))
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

/// `HRESULT VarR4CmpR8(float fltLeft, double dblRight)`: compared as floats
/// ([MS-VBAL] 5.6.9.5).
pub extern "system" fn VarR4CmpR8(l: f32, r: f64) -> u32 {
    code(arith::compare(Val::R4(l), Val::R8(r)).map(|o| o.map_or(3, order)))
}

/// `HRESULT VarR8Pow(double dblLeft, double dblRight, double *pdblResult)`
pub extern "system" fn VarR8Pow(l: f64, r: f64, out: GuestPtr<f64>) -> u32 {
    give(out, arith::power(l, r, pow))
}

/// `HRESULT VarR8Round(double dblIn, int cDecimals, double *pdblResult)`
pub extern "system" fn VarR8Round(x: f64, places: i32, out: GuestPtr<f64>) -> u32 {
    give(out, u32::try_from(places).map_err(|_| hr::E_INVALIDARG).map(|p| arith::round_real(x, p)))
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
