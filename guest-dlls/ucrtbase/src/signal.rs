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

use core::sync::atomic::{AtomicU64, Ordering};
use nt_types::Ptr;

use guest_common::ptr::{self, GuestPtr};

use crate::errno::State;
use crate::invalid;

pub const SIGINT: i32 = 2;
pub const SIGILL: i32 = 4;
pub const SIGABRT_COMPAT: i32 = 6;
pub const SIGFPE: i32 = 8;
pub const SIGSEGV: i32 = 11;
pub const SIGTERM: i32 = 15;
pub const SIGBREAK: i32 = 21;
pub const SIGABRT: i32 = 22;

const SIG_DFL: u64 = 0;
const SIG_IGN: u64 = 1;
const SIG_ERR: u64 = u64::MAX;

/// `_FPE_EXPLICITGEN`: the second argument of a raised `SIGFPE`.
const FPE_EXPLICITGEN: u64 = 0x8c;

const SIGNALS: [i32; 7] = [SIGINT, SIGILL, SIGFPE, SIGSEGV, SIGTERM, SIGBREAK, SIGABRT];
/// The handlers of each CRT state ([`State::index`]).
static HANDLERS: [[AtomicU64; 7]; 2] = [const { [const { AtomicU64::new(SIG_DFL) }; 7] }; 2];

/// `sig`'s handler in `st`'s table.
fn slot(st: State, sig: i32) -> Option<&'static AtomicU64> {
    let sig = if sig == SIGABRT_COMPAT { SIGABRT } else { sig };
    SIGNALS.iter().position(|&s| s == sig).map(|i| &HANDLERS[st.index()][i])
}

/// `void (*signal(int sig, void (*handler)(int)))(int)`: the application's
/// table.
#[unsafe(no_mangle)]
pub extern "C" fn signal(sig: i32, handler: Ptr) -> u64 {
    let handler = nt_types::wide(handler);
    let Some(s) = slot(State::App, sig) else { return invalid::fail(SIG_ERR) };
    if handler == SIG_ERR || (handler > SIG_IGN && handler < 0x10000) {
        return invalid::fail(SIG_ERR);
    }
    s.swap(handler, Ordering::AcqRel)
}

fn deliver(sig: i32, s: &AtomicU64, extra: Option<u64>) {
    let h = s.swap(SIG_DFL, Ordering::AcqRel);
    match extra {
        Some(code) => ptr::cdecl::call2(h, sig as u64, code),
        None => ptr::cdecl::call1(h, sig as u64),
    };
}

/// `raise` in `st` (D154): `st`'s table, its errors, and its `abort`.
fn raise_in(st: State, sig: i32) -> i32 {
    let Some(s) = slot(st, sig) else { return invalid::fail_in(st, -1) };
    match s.load(Ordering::Acquire) {
        SIG_IGN => 0,
        SIG_DFL => {
            if sig == SIGABRT || sig == SIGABRT_COMPAT {
                crate::exit::abort_in(st)
            }
            crate::exit::_exit(3)
        }
        _ => {
            if sig == SIGFPE {
                let code = crate::fp_control::__fpecode();
                let saved = ptr::read_u32(code);
                ptr::write_u32(code, FPE_EXPLICITGEN as u32);
                deliver(sig, s, Some(FPE_EXPLICITGEN));
                ptr::write_u32(code, saved);
            } else {
                deliver(sig, s, None);
            }
            0
        }
    }
}

twin! {
    /// `int raise(int sig)`: the twin reads the OS state's table, which
    /// holds the defaults (D888, r1 `child-raise`: no application handler
    /// runs, exit code 3).
    raise, _o_raise => raise_in(sig: i32) -> i32
}

/// `abort`'s `raise(SIGABRT)` in `st`'s table: runs a handler if one is
/// set, and returns otherwise so `abort` can finish.
pub fn raise_abort_in(st: State) {
    let s = &HANDLERS[st.index()][6];
    match s.load(Ordering::Acquire) {
        SIG_DFL | SIG_IGN => {}
        _ => deliver(SIGABRT, s, None),
    }
}

const EXCEPTION_CONTINUE_SEARCH: i32 = 0;
const EXCEPTION_CONTINUE_EXECUTION: i32 = -1;

/// `int _seh_filter_dll(unsigned long code, struct _EXCEPTION_POINTERS *info)`:
/// the filter a DLL's startup code puts around its entry point.
/// Undocumented; the oracle continues the search for every code, with or
/// without a signal handler, and calls no handler. D187 confirms this for
/// the 66 native DLL calls, including NULL/mismatched records, on 26100.33674.
#[unsafe(no_mangle)]
pub extern "C" fn _seh_filter_dll(_code: u32, _info: Ptr) -> i32 {
    EXCEPTION_CONTINUE_SEARCH
}

/// `int _seh_filter_exe(unsigned long code, struct _EXCEPTION_POINTERS *info)`:
/// the startup code's filter around `main`. An exception with a signal
/// (access violation: `SIGSEGV`; illegal or privileged instruction:
/// `SIGILL`; floating point: `SIGFPE`) whose handler is set runs it and
/// continues; otherwise the search goes on. The twin reads the OS state's
/// table (D888), whose handlers stay `SIG_DFL`.
fn seh_filter_exe_in(st: State, code: u32, info: u64) -> i32 {
    let sig = match code {
        0xc000_0005 => SIGSEGV,
        0xc000_001d | 0xc000_0096 => SIGILL,
        0xc000_008d..=0xc000_0093 | 0xc000_02b4 | 0xc000_02b5 => SIGFPE,
        _ => return EXCEPTION_CONTINUE_SEARCH,
    };
    let s = slot(st, sig).expect("mapped signal");
    match s.load(Ordering::Acquire) {
        SIG_DFL => EXCEPTION_CONTINUE_SEARCH,
        SIG_IGN => EXCEPTION_CONTINUE_EXECUTION,
        _ => {
            // `_pxcptinfoptrs` for the handler (Learn "signal", D1271).
            let pointers = GuestPtr::<u64>::new(crate::cxxstate::__pxcptinfoptrs());
            let saved = pointers.read();
            pointers.write(info);
            if code == 0xc000_0096 {
                // Native direct-call control keeps SIGILL installed for this
                // code: probe_seh_filter-stdout.txt:115 (D188). Other dispatch
                // mechanisms are a separate, still unverified probe item.
                ptr::cdecl::call1(s.load(Ordering::Acquire), sig as u64);
            } else {
                deliver(sig, s, (sig == SIGFPE).then_some(u64::from(code)));
            }
            pointers.write(saved);
            EXCEPTION_CONTINUE_EXECUTION
        }
    }
}

twin! {
    /// `int _seh_filter_exe(unsigned long code, struct _EXCEPTION_POINTERS
    /// *info)`: see [`seh_filter_exe_in`].
    _seh_filter_exe, _o__seh_filter_exe => seh_filter_exe_in(code: u32, info: Ptr) -> i32
}
