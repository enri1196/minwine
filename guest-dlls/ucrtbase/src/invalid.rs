//! Invalid-parameter handling (D104). A CRT function that detects a bad
//! argument calls [`parameter`]: the thread's handler if it has one, else
//! the process handler (`_set_invalid_parameter_handler`). Without either,
//! the process ends with `__fastfail(FAST_FAIL_INVALID_ARG)`, as UCRT's
//! default does. If a handler returns, the function fails with `EINVAL`.

use guest_common::atomic::Atomic;
use guest_common::ptr::{FnPtr, GuestPtr};

use crate::errno::{self, State};
use crate::ptr::fastfail;

/// `FAST_FAIL_INVALID_ARG`.
pub const FAST_FAIL_INVALID_ARG: u32 = 5;

/// `_invalid_parameter_handler`: the expression that failed, its function and
/// file, all NULL here as in the release CRT, the line and 0.
pub type InvalidParameterHandler = extern "C" fn(GuestPtr<u16>, GuestPtr<u16>, GuestPtr<u16>, u32, usize);

/// The process's handler of each CRT state.
static GLOBAL: [Atomic<FnPtr<InvalidParameterHandler>>; 2] = [const { Atomic::zero() }; 2];

extern "C" fn os_default(_: GuestPtr<u16>, _: GuestPtr<u16>, _: GuestPtr<u16>, _: u32, _: usize) {}

/// Microsoft's OS CRT installs a returning default handler for compatibility.
pub fn init() {
    GLOBAL[State::Os.index()].store(FnPtr::of(os_default as InvalidParameterHandler));
}

/// Report an invalid parameter in `state` (D154). Returns if a handler
/// returned.
pub fn parameter_for(state: State) {
    let own = state.invalid_handler().read().get();
    let Some(handler) = own.or_else(|| GLOBAL[state.index()].load().get()) else { fastfail(FAST_FAIL_INVALID_ARG) };
    handler.call((GuestPtr::null(), GuestPtr::null(), GuestPtr::null(), 0, 0));
}

fn set_handler_in(st: State, handler: FnPtr<InvalidParameterHandler>) -> FnPtr<InvalidParameterHandler> {
    GLOBAL[st.index()].swap(handler)
}

twin! {
    /// `_invalid_parameter_handler _set_invalid_parameter_handler(_invalid_parameter_handler handler)`
    _set_invalid_parameter_handler, _o__set_invalid_parameter_handler => set_handler_in(handler: FnPtr<InvalidParameterHandler>) -> FnPtr<InvalidParameterHandler>
}

fn get_handler_in(st: State) -> FnPtr<InvalidParameterHandler> {
    GLOBAL[st.index()].load()
}

twin! {
    /// `_invalid_parameter_handler _get_invalid_parameter_handler(void)`
    _get_invalid_parameter_handler, _o__get_invalid_parameter_handler => get_handler_in() -> FnPtr<InvalidParameterHandler>
}

fn set_thread_handler_in(st: State, handler: FnPtr<InvalidParameterHandler>) -> FnPtr<InvalidParameterHandler> {
    let slot = st.invalid_handler();
    let old = slot.read();
    slot.write(handler);
    old
}

twin! {
    /// `_invalid_parameter_handler _set_thread_local_invalid_parameter_handler(_invalid_parameter_handler handler)`
    _set_thread_local_invalid_parameter_handler, _o__set_thread_local_invalid_parameter_handler => set_thread_handler_in(handler: FnPtr<InvalidParameterHandler>) -> FnPtr<InvalidParameterHandler>
}

fn get_thread_handler_in(st: State) -> FnPtr<InvalidParameterHandler> {
    st.invalid_handler().read()
}

twin! {
    /// `_invalid_parameter_handler _get_thread_local_invalid_parameter_handler(void)`
    _get_thread_local_invalid_parameter_handler, _o__get_thread_local_invalid_parameter_handler => get_thread_handler_in() -> FnPtr<InvalidParameterHandler>
}

twin! {
    /// `void _invalid_parameter_noinfo(void)`
    _invalid_parameter_noinfo, _o__invalid_parameter_noinfo => parameter_for()
}

/// The handler runs, then the process ends anyway.
fn parameter_noreturn_in(st: State) -> ! {
    parameter_for(st);
    fastfail(FAST_FAIL_INVALID_ARG)
}

twin! {
    /// `void _invalid_parameter_noinfo_noreturn(void)`: see
    /// [`parameter_noreturn_in`].
    _invalid_parameter_noinfo_noreturn, _o__invalid_parameter_noinfo_noreturn => parameter_noreturn_in() -> !
}

/// `void _invoke_watson(const wchar_t *expression, const wchar_t *function,
/// const wchar_t *file, unsigned int line, uintptr_t reserved)`
#[unsafe(no_mangle)]
pub extern "C" fn _invoke_watson(
    _expression: GuestPtr<u16>,
    _function: GuestPtr<u16>,
    _file: GuestPtr<u16>,
    _line: u32,
    _reserved: usize,
) -> ! {
    fastfail(FAST_FAIL_INVALID_ARG)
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
