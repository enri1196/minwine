//! Documented control/status exports (D135): the SSE unit's, on x86 the x87
//! unit's as well (D1132).
use crt::abi::FEnv;
use guest_common::ptr::{self, GuestPtr};
use guest_common::{field, intrinsics};
use nt_types::Ptr;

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
    change(value, mask, false).unwrap_or_else(intrinsics::control_word)
}

#[unsafe(no_mangle)]
pub extern "C" fn _controlfp(value: u32, mask: u32) -> u32 {
    change(value, mask, true).unwrap_or_else(intrinsics::control_word)
}

/// Are `bits` ones `_controlfp_s` may change? On x64 [`change`] refuses the
/// rest itself; the x86 `_controlfp` ignores them, but not this one.
fn allowed(bits: u32) -> bool {
    !cfg!(target_arch = "x86") || bits & !crt::math::control::x87::ALL == 0
}

#[unsafe(no_mangle)]
pub extern "C" fn _controlfp_s(current: Ptr, value: u32, mask: u32) -> i32 {
    let current = nt_types::wide(current);
    if !allowed(value & mask) {
        return crate::invalid::fail(crate::errno::EINVAL);
    }
    let Some(word) = change(value, mask, true) else { return crate::errno::EINVAL };
    if current != 0 {
        ptr::write_u32(current, word);
    }
    0
}

#[unsafe(no_mangle)]
pub extern "C" fn _statusfp() -> u32 {
    intrinsics::status_word()
}

#[unsafe(no_mangle)]
pub extern "C" fn _clearfp() -> u32 {
    intrinsics::clear_fp()
}

#[unsafe(no_mangle)]
pub extern "C" fn fegetround() -> i32 {
    (intrinsics::control_word() & crt::math::control::ROUNDING) as i32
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
    (intrinsics::status_word() & flags as u32 & 0x1f) as i32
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
pub extern "C" fn _o__controlfp_s(current: Ptr, value: u32, mask: u32) -> i32 {
    let current = nt_types::wide(current);
    let word = if allowed(value & mask) { intrinsics::control_fp(value, mask, true) } else { None };
    let Some(word) = word else {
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
pub extern "C" fn fegetenv(environment: Ptr) -> i32 {
    let environment = nt_types::wide(environment);
    store_environment(environment, intrinsics::mxcsr());
    0
}

#[unsafe(no_mangle)]
pub extern "C" fn fesetenv(environment: Ptr) -> i32 {
    let environment = nt_types::wide(environment);
    let environment = GuestPtr::<FEnv>::new(environment);
    let encoded = [field!(environment, FEnv.fe_ctl).read(), field!(environment, FEnv.fe_stat).read()];
    let Some((control, status)) = crt::math::private_environment::decode(encoded) else { return 1 };
    i32::from(!intrinsics::restore_fp_environment(control, status))
}

#[unsafe(no_mangle)]
pub extern "C" fn feholdexcept(environment: Ptr) -> i32 {
    let environment = nt_types::wide(environment);
    let raw = intrinsics::mxcsr();
    store_environment(environment, raw);
    let control = crt::math::control::word(raw) | crt::math::control::EXCEPTIONS;
    i32::from(!intrinsics::restore_fp_environment(control, 0))
}

#[unsafe(no_mangle)]
pub extern "C" fn fegetexceptflag(flags: Ptr, selected: i32) -> i32 {
    let flags = nt_types::wide(flags);
    ptr::write_u32(flags, intrinsics::status_word() & selected as u32 & 31);
    0
}

#[unsafe(no_mangle)]
pub extern "C" fn fesetexceptflag(flags: Ptr, selected: i32) -> i32 {
    let flags = nt_types::wide(flags);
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

/// `int __control87_2(unsigned int new, unsigned int mask, unsigned int
/// *x86_cw, unsigned int *sse2_cw)` (Learn "_control87, _controlfp,
/// __control87_2", x86 only, D1132): changes the unit whose word is asked for
/// and reports it; a NULL leaves its unit alone. 1 for success.
#[cfg(target_arch = "x86")]
#[unsafe(no_mangle)]
pub extern "C" fn __control87_2(value: u32, mask: u32, x86: Ptr, sse: Ptr) -> i32 {
    use crt::math::control::x87;
    let (x86, sse) = (nt_types::wide(x86), nt_types::wide(sse));
    let (old_x87, old_sse) = (intrinsics::x87::control(), intrinsics::mxcsr());
    let _ = intrinsics::control_fp(value, mask, false);
    if x86 == 0 {
        intrinsics::x87::load_control(old_x87);
    } else {
        ptr::write_u32(x86, x87::word(intrinsics::x87::control()));
    }
    if sse == 0 {
        load_sse(old_sse);
    } else {
        ptr::write_u32(sse, crt::math::control::word(intrinsics::mxcsr()));
    }
    1
}

/// The SSE unit's controls back to those of `mxcsr`.
#[cfg(target_arch = "x86")]
fn load_sse(mxcsr: u32) {
    let x87 = intrinsics::x87::control();
    let _ = intrinsics::control_fp(crt::math::control::word(mxcsr), u32::MAX, false);
    intrinsics::x87::load_control(x87);
}

/// `void _statusfp2(unsigned int *px86, unsigned int *pSSE2)` (Learn
/// "_status87, _statusfp, _statusfp2", x86 only, D1132): each unit's status,
/// a NULL not asked for.
#[cfg(target_arch = "x86")]
#[unsafe(no_mangle)]
pub extern "C" fn _statusfp2(x86: Ptr, sse: Ptr) {
    let (x86, sse) = (nt_types::wide(x86), nt_types::wide(sse));
    if x86 != 0 {
        ptr::write_u32(x86, crt::math::control::status(intrinsics::x87::status().into()));
    }
    if sse != 0 {
        ptr::write_u32(sse, crt::math::control::status(intrinsics::mxcsr()));
    }
}

/// `int _set_SSE2_enable(int flag)` (Learn "_set_SSE2_enable", x86 only,
/// D1132): whether the CRT's functions may use SSE2, which they do either
/// way; the answer is the new setting.
#[cfg(target_arch = "x86")]
#[unsafe(no_mangle)]
pub extern "C" fn _set_SSE2_enable(flag: i32) -> i32 {
    i32::from(flag != 0)
}

/// Candidate: documented as `_control87`-like and x86-only; x64 behaviour is unverified.
#[unsafe(no_mangle)]
pub extern "C" fn _set_controlfp(value: u32, mask: u32) {
    let _ = _control87(value, mask);
}
