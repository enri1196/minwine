//! `signal`, `raise` and the exception-to-signal filter of the startup code.
//!
//! The handler table is process-wide. A handler is reset to `SIG_DFL`
//! before it runs, as in UCRT. `SIGINT` and `SIGBREAK` handlers are kept
//! but not yet wired to console control events.
//!
//! The OS CRT state has a table of its own (D888, r1 `child-abort`,
//! `child-raise`: `_o_abort` and `_o_raise` run no handler the application
//! set). There is no `_o_signal`, so nothing sets it: it holds the
//! defaults.

use crt_text::signal::{EXCEPTION_CONTINUE_SEARCH, Handler, raise_in, seh_filter_exe_in, signal_in};
use guest_common::ptr::GuestPtr;
use nt_types::abi::ExceptionPointers;

use crate::errno::State;

/// `void (*signal(int sig, void (*handler)(int)))(int)`: the application's
/// table.
#[unsafe(no_mangle)]
pub extern "C" fn signal(sig: i32, handler: Handler) -> Handler {
    signal_in(State::App, sig, handler)
}

twin! {
    /// `int raise(int sig)`: the twin reads the OS state's table, which
    /// holds the defaults (D888, r1 `child-raise`: no application handler
    /// runs, exit code 3).
    raise, _o_raise => raise_in(sig: i32) -> i32
}

/// `int _seh_filter_dll(unsigned long code, struct _EXCEPTION_POINTERS *info)`:
/// the filter a DLL's startup code puts around its entry point.
/// Undocumented; the oracle continues the search for every code, with or
/// without a signal handler, and calls no handler. D187 confirms this for
/// the 66 native DLL calls, including NULL/mismatched records, on 26100.33674.
#[unsafe(no_mangle)]
pub extern "C" fn _seh_filter_dll(_code: u32, _info: GuestPtr<ExceptionPointers>) -> i32 {
    EXCEPTION_CONTINUE_SEARCH
}

twin! {
    /// `int _seh_filter_exe(unsigned long code, struct _EXCEPTION_POINTERS
    /// *info)`: see [`seh_filter_exe_in`].
    _seh_filter_exe, _o__seh_filter_exe => seh_filter_exe_in(code: u32, info: GuestPtr<ExceptionPointers>) -> i32
}
