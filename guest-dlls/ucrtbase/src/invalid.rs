//! Invalid-parameter handling (D104). A CRT function that detects a bad
//! argument calls [`parameter`]: the thread's handler if it has one, else
//! the process handler (`_set_invalid_parameter_handler`). Without either,
//! the process ends with `__fastfail(FAST_FAIL_INVALID_ARG)`, as UCRT's
//! default does. If a handler returns, the function fails with `EINVAL`.

use core::sync::atomic::{AtomicU64, Ordering};
use nt_types::Ptr;

use guest_common::ptr;

use crate::errno::{self, State};

/// `FAST_FAIL_INVALID_ARG`.
pub const FAST_FAIL_INVALID_ARG: u32 = 5;

static GLOBAL: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

extern "C" fn os_default(_expression: Ptr, _function: Ptr, _file: Ptr, _line: u32, _reserved: Ptr) {}

/// Microsoft's OS CRT installs a returning default handler for compatibility.
pub fn init() {
    GLOBAL[1].store(os_default as *const () as u64, Ordering::Relaxed);
}

fn report(state: State, expression: u64, function: u64, file: u64, line: u64) {
    let mut h = state.invalid_handler().read();
    if h == 0 {
        h = GLOBAL[usize::from(state == State::Os)].load(Ordering::Acquire);
    }
    if h == 0 {
        crate::ptr::fastfail(FAST_FAIL_INVALID_ARG);
    }
    ptr::cdecl::call5(h, expression, function, file, line, 0);
}

/// Report an invalid parameter without details. Returns if a handler
/// returned.
pub fn parameter() {
    parameter_for(State::App);
}

/// `_invalid_parameter_handler _set_invalid_parameter_handler(h)`
#[unsafe(no_mangle)]
pub extern "C" fn _set_invalid_parameter_handler(h: Ptr) -> u64 {
    let h = nt_types::wide(h);
    GLOBAL[0].swap(h, Ordering::AcqRel)
}

/// `_invalid_parameter_handler _get_invalid_parameter_handler(void)`
#[unsafe(no_mangle)]
pub extern "C" fn _get_invalid_parameter_handler() -> u64 {
    GLOBAL[0].load(Ordering::Acquire)
}

/// `_invalid_parameter_handler _set_thread_local_invalid_parameter_handler(h)`
#[unsafe(no_mangle)]
pub extern "C" fn _set_thread_local_invalid_parameter_handler(h: Ptr) -> u64 {
    let h = nt_types::wide(h);
    let slot = State::App.invalid_handler();
    let old = slot.read();
    slot.write(h);
    old
}

/// `_invalid_parameter_handler _get_thread_local_invalid_parameter_handler(void)`
#[unsafe(no_mangle)]
pub extern "C" fn _get_thread_local_invalid_parameter_handler() -> u64 {
    State::App.invalid_handler().read()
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

/// `_invalid_parameter_noinfo`'s OS-mode twin (D154, D887): the OS state's
/// handler.
#[unsafe(no_mangle)]
pub extern "C" fn _o__invalid_parameter_noinfo() {
    parameter_for(State::Os);
}

/// `_invalid_parameter_noinfo_noreturn`'s OS-mode twin (D154, D887): the
/// OS state's handler, then the process ends anyway.
#[unsafe(no_mangle)]
pub extern "C" fn _o__invalid_parameter_noinfo_noreturn() -> ! {
    parameter_for(State::Os);
    crate::ptr::fastfail(FAST_FAIL_INVALID_ARG)
}

/// `void _invoke_watson(expression, function, file, line, reserved)`
#[unsafe(no_mangle)]
pub extern "C" fn _invoke_watson(_e: Ptr, _f: Ptr, _file: Ptr, _line: u32, _r: Ptr) -> ! {
    crate::ptr::fastfail(FAST_FAIL_INVALID_ARG)
}

/// Fail an argument check: report, set `EINVAL`, and give `ret`.
pub fn fail<T>(ret: T) -> T {
    fail_in(State::App, ret)
}

/// [`fail`] in `state`: its handler and its `errno` (D154).
pub fn fail_in<T>(state: State, ret: T) -> T {
    parameter_for(state);
    errno::set_in(state, errno::EINVAL);
    ret
}

/// D154 explicit state selection cannot leak through callbacks or SEH unwind.
pub fn parameter_for(state: State) {
    report(state, 0, 0, 0, 0);
}

#[unsafe(no_mangle)]
pub extern "C" fn _o__set_invalid_parameter_handler(handler: Ptr) -> u64 {
    let handler = nt_types::wide(handler);
    GLOBAL[1].swap(handler, Ordering::AcqRel)
}

#[unsafe(no_mangle)]
pub extern "C" fn _o__get_invalid_parameter_handler() -> u64 {
    GLOBAL[1].load(Ordering::Acquire)
}

#[unsafe(no_mangle)]
pub extern "C" fn _o__set_thread_local_invalid_parameter_handler(handler: Ptr) -> u64 {
    let handler = nt_types::wide(handler);
    let slot = State::Os.invalid_handler();
    let old = slot.read();
    slot.write(handler);
    old
}

#[unsafe(no_mangle)]
pub extern "C" fn _o__get_thread_local_invalid_parameter_handler() -> u64 {
    State::Os.invalid_handler().read()
}
