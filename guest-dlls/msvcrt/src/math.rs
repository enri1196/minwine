//! msvcrt's mathematics and floating-point control (D123, D1329). The
//! algorithms are `crt::math`'s and the error reports `crt_text::math`'s, the
//! same as ucrtbase's, so the two DLLs give the same results; `errno` and the
//! `_matherr` function are msvcrt's.
//!
//! What has neither (`_chgsign`, `_copysign`, `_finite`, `_fpclass`,
//! `abs`, `div`, the rotations) is forwarded to ucrtbase (D1150).

use core::sync::atomic::{AtomicU64, Ordering};

use crt::math::{Format, Function};
use crt_text::math;
use guest_common::{field, intrinsics};
use nt_types::Ptr;

use crate::errno::{self, EINVAL, Ptd};
use crate::text::Vc;

static USER_MATHERR: AtomicU64 = AtomicU64::new(0);

/// `__setusermatherr`'s function, 0 for none.
pub fn user_matherr() -> u64 {
    USER_MATHERR.load(Ordering::Relaxed)
}

/// `void __setusermatherr(int (*handler)(struct _exception *))`
#[unsafe(no_mangle)]
pub extern "C" fn __setusermatherr(handler: Ptr) {
    USER_MATHERR.store(nt_types::wide(handler), Ordering::Relaxed);
}

/// `double _HUGE`: what `HUGE_VAL` names, positive infinity (Learn, "Math
/// constants").
#[unsafe(no_mangle)]
pub static _HUGE: AtomicU64 = AtomicU64::new(0x7FF0_0000_0000_0000);

fn double(function: Function, args: [f64; 2], exponent: i32, name: &[u8]) -> f64 {
    let bits = [args[0].to_bits(), args[1].to_bits(), 0];
    f64::from_bits(math::run(Vc, Format::Binary64, function, bits, exponent, name))
}

fn single(function: Function, args: [f32; 2], exponent: i32, name: &[u8]) -> f32 {
    let bits = [u64::from(args[0].to_bits()), u64::from(args[1].to_bits()), 0];
    f32::from_bits(math::run(Vc, Format::Binary32, function, bits, exponent, name) as u32)
}

/// Functions of one number, of two, and of one with an integer.
macro_rules! math {
    ($($name:ident => $f:ident $kind:ident;)*) => {$(math!(@$kind $name $f);)*};
    (@d1 $name:ident $f:ident) => {
        #[doc = concat!("`double ", stringify!($name), "(double x)`")]
        #[unsafe(no_mangle)]
        pub extern "C" fn $name(x: f64) -> f64 {
            double(Function::$f, [x, 0.0], 0, concat!(stringify!($name), "\0").as_bytes())
        }
    };
    (@d2 $name:ident $f:ident) => {
        #[doc = concat!("`double ", stringify!($name), "(double x, double y)`")]
        #[unsafe(no_mangle)]
        pub extern "C" fn $name(x: f64, y: f64) -> f64 {
            double(Function::$f, [x, y], 0, concat!(stringify!($name), "\0").as_bytes())
        }
    };
    (@di $name:ident $f:ident) => {
        #[doc = concat!("`double ", stringify!($name), "(double x, int n)`")]
        #[unsafe(no_mangle)]
        pub extern "C" fn $name(x: f64, n: i32) -> f64 {
            double(Function::$f, [x, 0.0], n, concat!(stringify!($name), "\0").as_bytes())
        }
    };
    (@id $name:ident $f:ident) => {
        #[doc = concat!("`double ", stringify!($name), "(int n, double x)`")]
        #[unsafe(no_mangle)]
        pub extern "C" fn $name(n: i32, x: f64) -> f64 {
            double(Function::$f, [x, 0.0], n, concat!(stringify!($name), "\0").as_bytes())
        }
    };
    (@s1 $name:ident $f:ident) => {
        #[doc = concat!("`float ", stringify!($name), "(float x)`")]
        #[unsafe(no_mangle)]
        pub extern "C" fn $name(x: f32) -> f32 {
            single(Function::$f, [x, 0.0], 0, concat!(stringify!($name), "\0").as_bytes())
        }
    };
    (@s2 $name:ident $f:ident) => {
        #[doc = concat!("`float ", stringify!($name), "(float x, float y)`")]
        #[unsafe(no_mangle)]
        pub extern "C" fn $name(x: f32, y: f32) -> f32 {
            single(Function::$f, [x, y], 0, concat!(stringify!($name), "\0").as_bytes())
        }
    };
    (@si $name:ident $f:ident) => {
        #[doc = concat!("`float ", stringify!($name), "(float x, long n)`")]
        #[unsafe(no_mangle)]
        pub extern "C" fn $name(x: f32, n: i32) -> f32 {
            single(Function::$f, [x, 0.0], n, concat!(stringify!($name), "\0").as_bytes())
        }
    };
}

math! {
    acos => Acos d1;
    asin => Asin d1;
    atan => Atan d1;
    ceil => Ceil d1;
    cos => Cos d1;
    cosh => Cosh d1;
    exp => Exp d1;
    fabs => Fabs d1;
    floor => Floor d1;
    log => Log d1;
    log10 => Log10 d1;
    sin => Sin d1;
    sinh => Sinh d1;
    sqrt => Sqrt d1;
    tan => Tan d1;
    tanh => Tanh d1;
    _j0 => J0 d1;
    _j1 => J1 d1;
    _y0 => Y0 d1;
    _y1 => Y1 d1;
    _logb => Logb d1;
    atan2 => Atan2 d2;
    fmod => Fmod d2;
    pow => Pow d2;
    _hypot => Hypot d2;
    _nextafter => Nextafter d2;
    ldexp => Ldexp di;
    _scalb => Ldexp di;
    _jn => Jn id;
    _yn => Yn id;
    acosf => Acos s1;
    asinf => Asin s1;
    atanf => Atan s1;
    ceilf => Ceil s1;
    cosf => Cos s1;
    coshf => Cosh s1;
    expf => Exp s1;
    floorf => Floor s1;
    logf => Log s1;
    log10f => Log10 s1;
    sinf => Sin s1;
    sinhf => Sinh s1;
    sqrtf => Sqrt s1;
    tanf => Tan s1;
    _logbf => Logb s1;
    atan2f => Atan2 s2;
    fmodf => Fmod s2;
    powf => Pow s2;
    _hypotf => Hypot s2;
    _nextafterf => Nextafter s2;
    _scalbf => Ldexp si;
}

/// `struct _complex`, which `_cabs` takes by value.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Complex {
    x: f64,
    y: f64,
}

/// `double _cabs(struct _complex z)`
#[unsafe(no_mangle)]
pub extern "C" fn _cabs(z: Complex) -> f64 {
    double(Function::Hypot, [z.x, z.y], 0, b"_cabs\0")
}

/// `double frexp(double x, int *expptr)`
#[unsafe(no_mangle)]
pub extern "C" fn frexp(x: f64, output: Ptr) -> f64 {
    f64::from_bits(math::frexp(Vc, x.to_bits(), nt_types::wide(output)))
}

/// `double modf(double x, double *intptr)`
#[unsafe(no_mangle)]
pub extern "C" fn modf(x: f64, output: Ptr) -> f64 {
    f64::from_bits(math::modf(Vc, Format::Binary64, x.to_bits(), nt_types::wide(output)))
}

/// `float modff(float x, float *intptr)`
#[unsafe(no_mangle)]
pub extern "C" fn modff(x: f32, output: Ptr) -> f32 {
    f32::from_bits(math::modf(Vc, Format::Binary32, u64::from(x.to_bits()), nt_types::wide(output)) as u32)
}

// ------------------------------------------------- floating-point control

/// Change the control word; a value the processor does not have sets `EINVAL`
/// and changes nothing.
fn control(value: u32, mask: u32, keep_denormal_exception: bool) -> u32 {
    intrinsics::control_fp(value, mask, keep_denormal_exception).unwrap_or_else(|| {
        errno::set(EINVAL);
        intrinsics::control_word()
    })
}

/// `unsigned int _control87(unsigned int new, unsigned int mask)`
#[unsafe(no_mangle)]
pub extern "C" fn _control87(value: u32, mask: u32) -> u32 {
    control(value, mask, false)
}

/// `unsigned int _controlfp(unsigned int new, unsigned int mask)`:
/// `_control87` that leaves the denormal exception's mask alone (Learn).
#[unsafe(no_mangle)]
pub extern "C" fn _controlfp(value: u32, mask: u32) -> u32 {
    control(value, mask, true)
}

/// `void _set_controlfp(unsigned int new, unsigned int mask)`: `float.h`
/// declares it and Learn does not describe it. `_control87` without its
/// result is inferred, as in ucrtbase.
#[unsafe(no_mangle)]
pub extern "C" fn _set_controlfp(value: u32, mask: u32) {
    control(value, mask, false);
}

/// `unsigned int _statusfp(void)`
#[unsafe(no_mangle)]
pub extern "C" fn _statusfp() -> u32 {
    intrinsics::status_word()
}

/// `unsigned int _clearfp(void)`: the status before it is cleared.
#[unsafe(no_mangle)]
pub extern "C" fn _clearfp() -> u32 {
    intrinsics::clear_fp()
}

/// `void _fpreset(void)`
#[unsafe(no_mangle)]
pub extern "C" fn _fpreset() {
    intrinsics::reset_fp();
}

/// `int *__fpecode(void)`: this thread's `_fpecode`, what a `SIGFPE` handler
/// is told.
#[unsafe(no_mangle)]
pub extern "C" fn __fpecode() -> u64 {
    field!(errno::ptd(), Ptd.fpecode).addr()
}
