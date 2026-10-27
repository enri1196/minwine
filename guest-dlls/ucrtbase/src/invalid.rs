//! Invalid-parameter handling (D104). A CRT function that detects a bad
//! argument calls [`parameter`]: the thread's handler if it has one, else
//! the process handler (`_set_invalid_parameter_handler`). Without either,
//! the process ends with `__fastfail(FAST_FAIL_INVALID_ARG)`, as UCRT's
//! default does. If a handler returns, the function fails with `EINVAL`.

use core::sync::atomic::{AtomicU64, Ordering};

use guest_common::ptr;

use crate::errno::{self, field};

/// `FAST_FAIL_INVALID_ARG`.
pub const FAST_FAIL_INVALID_ARG: u32 = 5;

static GLOBAL: AtomicU64 = AtomicU64::new(0);

fn report(expression: u64, function: u64, file: u64, line: u64) {
    let mut h = ptr::read_u64(errno::ptd() + field::INVALID_HANDLER);
    if h == 0 {
        h = GLOBAL.load(Ordering::Acquire);
    }
    if h == 0 {
        crate::ptr::fastfail(FAST_FAIL_INVALID_ARG);
    }
    ptr::call5(h, expression, function, file, line, 0);
}

/// Report an invalid parameter without details. Returns if a handler
/// returned.
pub fn parameter() {
    report(0, 0, 0, 0);
}

/// `_invalid_parameter_handler _set_invalid_parameter_handler(h)`
#[unsafe(no_mangle)]
pub extern "C" fn _set_invalid_parameter_handler(h: u64) -> u64 {
    GLOBAL.swap(h, Ordering::AcqRel)
}

/// `_invalid_parameter_handler _get_invalid_parameter_handler(void)`
#[unsafe(no_mangle)]
pub extern "C" fn _get_invalid_parameter_handler() -> u64 {
    GLOBAL.load(Ordering::Acquire)
}

/// `_invalid_parameter_handler _set_thread_local_invalid_parameter_handler(h)`
#[unsafe(no_mangle)]
pub extern "C" fn _set_thread_local_invalid_parameter_handler(h: u64) -> u64 {
    let slot = errno::ptd() + field::INVALID_HANDLER;
    let old = ptr::read_u64(slot);
    ptr::write_u64(slot, h);
    old
}

/// `_invalid_parameter_handler _get_thread_local_invalid_parameter_handler(void)`
#[unsafe(no_mangle)]
pub extern "C" fn _get_thread_local_invalid_parameter_handler() -> u64 {
    ptr::read_u64(errno::ptd() + field::INVALID_HANDLER)
}

/// `void _invalid_parameter_noinfo(void)`
#[unsafe(no_mangle)]
pub extern "C" fn _invalid_parameter_noinfo() {
    parameter();
}

/// `void _invalid_parameter_noinfo_noreturn(void)`: the handler runs, then
/// the process ends anyway.
#[unsafe(no_mangle)]
pub extern "C" fn _invalid_parameter_noinfo_noreturn() -> ! {
    parameter();
    crate::ptr::fastfail(FAST_FAIL_INVALID_ARG)
}

/// `void _invoke_watson(expression, function, file, line, reserved)`
#[unsafe(no_mangle)]
pub extern "C" fn _invoke_watson(_e: u64, _f: u64, _file: u64, _line: u32, _r: u64) -> ! {
    crate::ptr::fastfail(FAST_FAIL_INVALID_ARG)
}

/// Fail an argument check: report, set `EINVAL`, and give `ret`.
pub fn fail<T>(ret: T) -> T {
    parameter();
    errno::set(errno::EINVAL);
    ret
}
