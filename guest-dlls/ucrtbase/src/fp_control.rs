//! Documented x64 control/status exports (D135).
use crt::abi::FEnv;
use guest_common::ptr::{self, GuestPtr};
use guest_common::{field, intrinsics};

use crate::errno::Ptd;

fn change(value: u32, mask: u32, preserve_denormal_exception: bool) -> Option<u32> {
    let result = intrinsics::control_fp(value, mask, preserve_denormal_exception);
    if result.is_none() {
        crate::invalid::fail(());
    }
    result
}

#[unsafe(no_mangle)]
pub extern "C" fn _control87(value: u32, mask: u32) -> u32 {
    change(value, mask, false).unwrap_or_else(|| crt::math::control::word(intrinsics::mxcsr()))
}

#[unsafe(no_mangle)]
pub extern "C" fn _controlfp(value: u32, mask: u32) -> u32 {
    change(value, mask, true).unwrap_or_else(|| crt::math::control::word(intrinsics::mxcsr()))
}

#[unsafe(no_mangle)]
pub extern "C" fn _controlfp_s(current: u64, value: u32, mask: u32) -> i32 {
    let Some(word) = change(value, mask, true) else { return crate::errno::EINVAL };
    if current != 0 {
        ptr::write_u32(current, word);
    }
    0
}

#[unsafe(no_mangle)]
pub extern "C" fn _statusfp() -> u32 {
    crt::math::control::status(intrinsics::mxcsr())
}

#[unsafe(no_mangle)]
pub extern "C" fn _clearfp() -> u32 {
    intrinsics::clear_fp()
}

#[unsafe(no_mangle)]
pub extern "C" fn fegetround() -> i32 {
    (crt::math::control::word(intrinsics::mxcsr()) & crt::math::control::ROUNDING) as i32
}

#[unsafe(no_mangle)]
pub extern "C" fn fesetround(rounding: i32) -> i32 {
    let value = rounding as u32;
    if value & !crt::math::control::ROUNDING != 0 {
        return 1;
    }
    i32::from(intrinsics::control_fp(value, crt::math::control::ROUNDING, true).is_none())
}

#[unsafe(no_mangle)]
pub extern "C" fn feclearexcept(flags: i32) -> i32 {
    intrinsics::clear_exceptions(flags as u32);
    0
}

#[unsafe(no_mangle)]
pub extern "C" fn fetestexcept(flags: i32) -> i32 {
    (crt::math::control::status(intrinsics::mxcsr()) & flags as u32 & 0x1f) as i32
}

/// C FLT_ROUNDS numbering differs from the Windows _RC_* control fields.
#[unsafe(no_mangle)]
pub extern "C" fn __fpe_flt_rounds() -> i32 {
    match (intrinsics::mxcsr() >> 13) & 3 {
        0 => 1,
        1 => 3,
        2 => 2,
        _ => 0,
    }
}

/// The writable last floating-point signal code belongs to the current CRT/thread.
#[unsafe(no_mangle)]
pub extern "C" fn __fpecode() -> u64 {
    field!(crate::errno::ptd(), Ptd.fpecode).addr()
}

/// D154 OS-state twin: controls remain hardware/thread state, while invalid
/// parameter reporting belongs to the OS-mode CRT state explicitly.
#[unsafe(no_mangle)]
pub extern "C" fn _o__controlfp_s(current: u64, value: u32, mask: u32) -> i32 {
    let Some(word) = intrinsics::control_fp(value, mask, true) else {
        crate::invalid::parameter_for(crate::errno::State::Os);
        crate::errno::set_in(crate::errno::State::Os, crate::errno::EINVAL);
        return crate::errno::EINVAL;
    };
    if current != 0 {
        ptr::write_u32(current, word);
    }
    0
}

fn store_environment(pointer: u64, raw: u32) {
    let [fe_ctl, fe_stat] = crt::math::private_environment::encode(raw);
    let environment = GuestPtr::<FEnv>::new(pointer);
    field!(environment, FEnv.fe_ctl).write(fe_ctl);
    field!(environment, FEnv.fe_stat).write(fe_stat);
}

#[unsafe(no_mangle)]
pub extern "C" fn fegetenv(environment: u64) -> i32 {
    store_environment(environment, intrinsics::mxcsr());
    0
}

#[unsafe(no_mangle)]
pub extern "C" fn fesetenv(environment: u64) -> i32 {
    let environment = GuestPtr::<FEnv>::new(environment);
    let encoded = [field!(environment, FEnv.fe_ctl).read(), field!(environment, FEnv.fe_stat).read()];
    let Some((control, status)) = crt::math::private_environment::decode(encoded) else { return 1 };
    i32::from(!intrinsics::restore_fp_environment(control, status))
}

#[unsafe(no_mangle)]
pub extern "C" fn feholdexcept(environment: u64) -> i32 {
    let raw = intrinsics::mxcsr();
    store_environment(environment, raw);
    let control = crt::math::control::word(raw) | crt::math::control::EXCEPTIONS;
    i32::from(!intrinsics::restore_fp_environment(control, 0))
}

#[unsafe(no_mangle)]
pub extern "C" fn fegetexceptflag(flags: u64, selected: i32) -> i32 {
    ptr::write_u32(flags, crt::math::control::status(intrinsics::mxcsr()) & selected as u32 & 31);
    0
}

#[unsafe(no_mangle)]
pub extern "C" fn fesetexceptflag(flags: u64, selected: i32) -> i32 {
    intrinsics::set_exception_flags(ptr::read_u32(flags), selected as u32);
    0
}

/// Candidate: Microsoft documents only "reinitializes the floating-point
/// package"; x87 and SSE are both returned to defaults (partial, no Windows data).
#[unsafe(no_mangle)]
pub extern "C" fn _fpreset() {
    intrinsics::reset_fp();
}

/// No FMA3 kernels exist, so the implementation in use is never FMA3.
#[unsafe(no_mangle)]
pub extern "C" fn _get_FMA3_enable() -> i32 {
    0
}

#[unsafe(no_mangle)]
pub extern "C" fn _set_FMA3_enable(_enable: i32) -> i32 {
    0
}

/// Candidate: documented as `_control87`-like and x86-only; x64 behaviour is unverified.
#[unsafe(no_mangle)]
pub extern "C" fn _set_controlfp(value: u32, mask: u32) {
    let _ = _control87(value, mask);
}
