//! The `ymath.h` helpers that `<complex>` and `<valarray>` call (D911):
//! `_Exp`, `_Cosh`, `_Sinh` and `_Dtest`, and their `float` forms. What
//! each computes and reports (the codes, the `errno`, the special values)
//! was read from the STL's `xexp.cpp`, `xcosh.cpp`, `xsinh.cpp` and
//! `xdtest.cpp` for behaviour; the arithmetic here is minwine's own:
//! ucrtbase's `exp` of a reduced argument, then an exact scaling by a
//! power of two.

use crt::math::{Format, Function};
use guest_common::ptr::GuestPtr;
use nt_types::wide;

use crate::imports;

/// `fpclassify`'s codes in Microsoft's `<math.h>`.
const FP_NAN: i16 = 2;
const FP_INFINITE: i16 = 1;
const FP_ZERO: i16 = 0;
const FP_NORMAL: i16 = -1;
const FP_SUBNORMAL: i16 = -2;
/// `ERANGE`.
const ERANGE: i32 = 34;

/// Beyond this `|x|`, `exp(x)` is certain to overflow, or `exp(-|x|)` to
/// underflow, whatever the factor (`_DMAX * 0.9` of the STL, `_FMAX * 0.9`
/// for `float`).
const HUGE_EXP: f64 = 1842.0;
const FHUGE_EXP: f32 = 229.0;
/// From this `|x|` up, `exp(-|x|)` is lost against `exp(|x|)` in a
/// `double` (`float`), so `cosh` and `sinh` are `exp(|x|) / 2`: the
/// STL's `((48 + _DOFF) + 2) * 0.347` and `((16 + _FOFF) + 2) * 0.347`.
const XBIG: f64 = 54.0 * 0.347;
const FXBIG: f32 = 25.0 * 0.347;
/// `ln 2` in two parts, the first exact in a few bits, for the reduction.
const LN2_HI: f64 = f64::from_bits(0x3FE6_2E42_FEE0_0000);
const LN2_LO: f64 = f64::from_bits(0x3DEA_39EF_3579_3C76);

fn classify64(x: f64) -> i16 {
    match x.classify() {
        core::num::FpCategory::Nan => FP_NAN,
        core::num::FpCategory::Infinite => FP_INFINITE,
        core::num::FpCategory::Zero => FP_ZERO,
        core::num::FpCategory::Subnormal => FP_SUBNORMAL,
        core::num::FpCategory::Normal => FP_NORMAL,
    }
}

fn classify32(x: f32) -> i16 {
    // Not through `f64`: a subnormal `float` is a normal `double`.
    match x.classify() {
        core::num::FpCategory::Nan => FP_NAN,
        core::num::FpCategory::Infinite => FP_INFINITE,
        core::num::FpCategory::Zero => FP_ZERO,
        core::num::FpCategory::Subnormal => FP_SUBNORMAL,
        core::num::FpCategory::Normal => FP_NORMAL,
    }
}

/// `x * 2^n`, rounded once (`ldexp` without `errno`).
fn scale(x: f64, n: i64) -> f64 {
    let n = n.clamp(-4000, 4000) as i32;
    f64::from_bits(guest_common::math::evaluate(Format::Binary64, Function::Ldexp, [x.to_bits(), 0, 0], n).bits)
}

/// The signed result of an overflow, raising the overflow flag as the
/// STL's `_Xfe_overflow` does.
fn overflow(sign: f64) -> f64 {
    let huge = core::hint::black_box(f64::MAX);
    huge.copysign(sign) * huge
}

/// The signed result of an underflow, raising the underflow flag.
fn underflow(sign: f64) -> f64 {
    let tiny = core::hint::black_box(f64::MIN_POSITIVE);
    tiny.copysign(sign) * tiny
}

/// `y * e^x * 2^eoff` and its code: `FP_ZERO` for an underflow,
/// `FP_INFINITE` for an overflow, `FP_NORMAL` for any other result (a
/// subnormal one included), `FP_NAN` for a NaN `x`.
fn exp_scaled(x: f64, y: f64, eoff: i16) -> (f64, i16) {
    if y == 0.0 {
        return (y, FP_ZERO);
    }
    if x.is_nan() {
        return (x, FP_NAN);
    }
    if x < -HUGE_EXP {
        return (underflow(y), FP_ZERO);
    }
    if x > HUGE_EXP {
        return (overflow(y), FP_INFINITE);
    }
    // x = k ln 2 + r, |r| <= ln 2 / 2: e^x = 2^k e^r.
    let g = x / core::f64::consts::LN_2;
    let k = (g + if g < 0.0 { -0.5 } else { 0.5 }) as i64 as f64;
    let r = (x - k * LN2_HI) - k * LN2_LO;
    let v = scale(y * imports::exp(r), k as i64 + i64::from(eoff));
    if v == 0.0 {
        (underflow(y), FP_ZERO)
    } else if v.is_infinite() {
        (overflow(y), FP_INFINITE)
    } else {
        (v, FP_NORMAL)
    }
}

fn set_erange() {
    GuestPtr::<i32>::new(wide(imports::_errno())).write(ERANGE);
}

/// `short _Exp(double *px, double y, short eoff)`: `*px = y * e^*px *
/// 2^eoff`, and its code.
#[cfg_attr(not(target_arch = "x86"), unsafe(no_mangle))]
pub extern "C" fn _Exp(px: u64, y: f64, eoff: u64) -> i16 {
    let p = GuestPtr::<f64>::new(px);
    let (v, code) = exp_scaled(p.read(), y, eoff as i16);
    p.write(v);
    code
}

/// `short _FExp(float *px, float y, short eoff)`: as [`_Exp`] in `float`,
/// computed in `double` and rounded once.
#[cfg_attr(not(target_arch = "x86"), unsafe(no_mangle))]
pub extern "C" fn _FExp(px: u64, y: f32, eoff: u64) -> i16 {
    let p = GuestPtr::<f32>::new(px);
    let x = p.read();
    let (v, code) = if y == 0.0 {
        (y, FP_ZERO)
    } else if x.is_nan() {
        (x, FP_NAN)
    } else if x < -FHUGE_EXP {
        (underflow(f64::from(y)) as f32, FP_ZERO)
    } else if x > FHUGE_EXP {
        (overflow(f64::from(y)) as f32, FP_INFINITE)
    } else {
        let (w, _) = exp_scaled(f64::from(x), f64::from(y), eoff as i16);
        let v = w as f32;
        let code = if v == 0.0 {
            FP_ZERO
        } else if v.is_infinite() {
            FP_INFINITE
        } else {
            FP_NORMAL
        };
        (v, code)
    };
    p.write(v);
    code
}

/// `y * cosh(x)` in `double`, with `big` the threshold past which the
/// result is `y e^|x| / 2` alone; the flag says whether that path ran
/// and hit an overflow or underflow (`errno` is then `ERANGE`).
fn cosh_of(x: f64, y: f64, big: f64) -> (f64, bool) {
    match classify64(x) {
        FP_NAN | FP_INFINITE => return (x, false),
        FP_ZERO => return (y, false),
        _ => {}
    }
    if y == 0.0 {
        return (y, false);
    }
    let x = x.abs();
    if x < big {
        let (e, _) = exp_scaled(x, 1.0, -1);
        return (y * (e + 0.25 / e), false);
    }
    let (v, code) = exp_scaled(x, y, -1);
    (v, matches!(code, FP_ZERO | FP_INFINITE))
}

/// `double _Cosh(double x, double y)`: `y * cosh(x)` for `|y| <= 1`; a NaN
/// or infinite `x` comes back as it is, a zero `x` gives `y`; `ERANGE`
/// when the result overflows or underflows.
#[cfg_attr(not(target_arch = "x86"), unsafe(no_mangle))]
pub extern "C" fn _Cosh(x: f64, y: f64) -> f64 {
    let (v, range) = cosh_of(x, y, XBIG);
    if range {
        set_erange();
    }
    v
}

/// `float _FCosh(float x, float y)`: as [`_Cosh`], computed in `double` and
/// rounded once.
#[cfg_attr(not(target_arch = "x86"), unsafe(no_mangle))]
pub extern "C" fn _FCosh(x: f32, y: f32) -> f32 {
    let (v, _) = cosh_of(f64::from(x), f64::from(y), f64::from(FXBIG));
    let v = v as f32;
    if x.is_finite() && x.abs() >= FXBIG && y != 0.0 && (v == 0.0 || v.is_infinite()) {
        set_erange();
    }
    v
}

/// `y * sinh(x)` in `double`, as [`cosh_of`]; `tiny` is the `|x|` below
/// which `sinh(x)` is `x`.
fn sinh_of(x: f64, y: f64, big: f64, tiny: f64) -> (f64, bool) {
    match classify64(x) {
        FP_NAN => return (x, false),
        FP_INFINITE => {
            let v = if y != 0.0 {
                x
            } else if x.is_sign_negative() {
                -y
            } else {
                y
            };
            return (v, false);
        }
        FP_ZERO => return (x * y, false),
        _ => {}
    }
    if y == 0.0 {
        return (if x < 0.0 { -y } else { y }, false);
    }
    let (neg, a) = (x < 0.0, x.abs());
    let (v, range) = if a < tiny {
        (a * y, false)
    } else if a < 1.0 {
        (imports::sinh(a) * y, false)
    } else if a < big {
        let (e, _) = exp_scaled(a, 1.0, -1);
        (y * (e - 0.25 / e), false)
    } else {
        let (v, code) = exp_scaled(a, y, -1);
        (v, matches!(code, FP_ZERO | FP_INFINITE))
    };
    (if neg { -v } else { v }, range)
}

/// `double _Sinh(double x, double y)`: `y * sinh(x)` for `|y| <= 1`; a NaN
/// `x` comes back, an infinite one too unless `y` is 0 (then `y` with
/// `x`'s sign), a zero `x` gives `x * y`; `ERANGE` as [`_Cosh`].
#[cfg_attr(not(target_arch = "x86"), unsafe(no_mangle))]
pub extern "C" fn _Sinh(x: f64, y: f64) -> f64 {
    let (v, range) = sinh_of(x, y, XBIG, f64::from_bits(0x3E40_0000_0000_0000));
    if range {
        set_erange();
    }
    v
}

/// `float _FSinh(float x, float y)`: as [`_Sinh`], computed in `double`
/// and rounded once.
#[cfg_attr(not(target_arch = "x86"), unsafe(no_mangle))]
pub extern "C" fn _FSinh(x: f32, y: f32) -> f32 {
    let (v, _) = sinh_of(f64::from(x), f64::from(y), f64::from(FXBIG), 1.0 / 4096.0);
    let v = v as f32;
    if x.is_finite() && x.abs() >= FXBIG && y != 0.0 && (v == 0.0 || v.is_infinite()) {
        set_erange();
    }
    v
}

/// `short _Dtest(double *px)`: `fpclassify(*px)`.
#[cfg_attr(not(target_arch = "x86"), unsafe(no_mangle))]
pub extern "C" fn _Dtest(px: u64) -> i16 {
    classify64(GuestPtr::<f64>::new(px).read())
}

/// `short _FDtest(float *px)`: `fpclassify(*px)`.
#[cfg_attr(not(target_arch = "x86"), unsafe(no_mangle))]
pub extern "C" fn _FDtest(px: u64) -> i16 {
    classify32(GuestPtr::<f32>::new(px).read())
}
