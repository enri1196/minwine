//! `signal`, `raise` and the exception-to-signal filter of the startup code
//! for the calling runtime (D104, D187, D1271, D1329). The table of handlers
//! is process-wide and each state's own. A handler is reset to `SIG_DFL`
//! before it runs, but for a raised `SIGSEGV` or `SIGILL`.

use core::sync::atomic::{AtomicU64, Ordering};

use crt::signals::{SIGFPE, SIGILL, SIGSEGV, fpe_code, signal_of};
use guest_common::ptr;

use crate::invalid;
use crate::runtime::Runtime;

pub const SIGINT: i32 = 2;
pub const SIGABRT_COMPAT: i32 = 6;
pub const SIGTERM: i32 = 15;
pub const SIGBREAK: i32 = 21;
pub const SIGABRT: i32 = 22;

const SIG_DFL: u64 = 0;
const SIG_IGN: u64 = 1;
const SIG_ERR: u64 = u64::MAX;

/// `_FPE_EXPLICITGEN`: the second argument of a raised `SIGFPE`.
const FPE_EXPLICITGEN: i32 = 0x8c;
const SIGNALS: [i32; 7] = [SIGINT, SIGILL, SIGFPE, SIGSEGV, SIGTERM, SIGBREAK, SIGABRT];
/// The handlers of each CRT state ([`State::index`]).
static HANDLERS: [[AtomicU64; 7]; 2] = [const { [const { AtomicU64::new(SIG_DFL) }; 7] }; 2];

/// `sig`'s handler in `st`'s table.
fn slot(st: impl Runtime, sig: i32) -> Option<&'static AtomicU64> {
    let sig = if sig == SIGABRT_COMPAT { SIGABRT } else { sig };
    SIGNALS.iter().position(|&s| s == sig).map(|i| &HANDLERS[st.index()][i])
}

/// `signal` in `st`: the previous handler; an unknown signal, or a handler
/// that can be no function, is an invalid parameter and `SIG_ERR`.
/// msvcrt leaves `errno` as it was for the unknown one (native run 52106714478,
/// D1418).
pub fn signal_in<R: Runtime>(st: R, sig: i32, handler: u64) -> u64 {
    let Some(s) = slot(st, sig) else {
        return if R::LEGACY { SIG_ERR } else { invalid::fail_in(st, SIG_ERR) };
    };
    if handler == SIG_ERR || (handler > SIG_IGN && handler < 0x10000) {
        return invalid::fail_in(st, SIG_ERR);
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

/// `_fpecode` is `code` while `run` runs.
fn with_fpecode(st: impl Runtime, code: i32, run: impl FnOnce()) {
    let slot = st.fpecode();
    let saved = slot.read();
    slot.write(code);
    run();
    slot.write(saved);
}

/// `raise` in `st` (D154): `st`'s table, its errors, and its `abort`. No
/// exception is behind it, so a handler of a signal that has them finds
/// `_pxcptinfoptrs` NULL (native run 51923981536, `[signals]`; inside another
/// handler too is known only from Wine). The handlers of `SIGSEGV` and `SIGILL`
/// stay installed while they run and afterwards, those of the others are reset
/// first (the same run, both runtimes).
pub fn raise_in(st: impl Runtime, sig: i32) -> i32 {
    let Some(s) = slot(st, sig) else { return invalid::fail_in(st, -1) };
    match s.load(Ordering::Acquire) {
        SIG_IGN => 0,
        SIG_DFL => {
            if sig == SIGABRT || sig == SIGABRT_COMPAT {
                st.abort()
            }
            st.exit_now(3)
        }
        handler => {
            let pointers = st.exception_pointers();
            let saved = pointers.read();
            if matches!(sig, SIGFPE | SIGILL | SIGSEGV) {
                pointers.write(0);
            }
            match sig {
                SIGFPE => with_fpecode(st, FPE_EXPLICITGEN, || deliver(sig, s, Some(FPE_EXPLICITGEN as u64))),
                SIGSEGV | SIGILL => _ = ptr::cdecl::call1(handler, sig as u64),
                _ => deliver(sig, s, None),
            }
            pointers.write(saved);
            0
        }
    }
}

/// `abort`'s `raise(SIGABRT)` in `st`'s table: runs a handler if one is
/// set, and returns otherwise so `abort` can finish.
pub fn raise_abort_in(st: impl Runtime) {
    let s = &HANDLERS[st.index()][6];
    match s.load(Ordering::Acquire) {
        SIG_DFL | SIG_IGN => {}
        _ => deliver(SIGABRT, s, None),
    }
}

pub const EXCEPTION_CONTINUE_SEARCH: i32 = 0;
const EXCEPTION_CONTINUE_EXECUTION: i32 = -1;

/// `int _seh_filter_exe(unsigned long code, struct _EXCEPTION_POINTERS *info)`:
/// the startup code's filter around `main`. An exception with a signal
/// (access violation: `SIGSEGV`; illegal or privileged instruction:
/// `SIGILL`; floating point: `SIGFPE`) whose handler is set runs it and
/// continues; otherwise the search goes on. The twin reads the OS state's
/// table (D888), whose handlers stay `SIG_DFL`.
pub fn seh_filter_exe_in(st: impl Runtime, code: u32, info: u64) -> i32 {
    let Some(sig) = signal_of(code) else { return EXCEPTION_CONTINUE_SEARCH };
    let s = slot(st, sig).expect("mapped signal");
    match s.load(Ordering::Acquire) {
        SIG_DFL => EXCEPTION_CONTINUE_SEARCH,
        SIG_IGN => EXCEPTION_CONTINUE_EXECUTION,
        _ => {
            // `_pxcptinfoptrs` for the handler (Learn "signal", D1271).
            let pointers = st.exception_pointers();
            let saved = pointers.read();
            pointers.write(info);
            if code == 0xc000_0096 {
                // Native direct-call control keeps SIGILL installed for this
                // code: probe_seh_filter-stdout.txt:115 (D188). Other dispatch
                // mechanisms are a separate, still unverified probe item.
                ptr::cdecl::call1(s.load(Ordering::Acquire), sig as u64);
            } else {
                match fpe_code(code) {
                    Some(fpe) => with_fpecode(st, fpe, || deliver(sig, s, Some(fpe as u64))),
                    None => deliver(sig, s, None),
                }
            }
            pointers.write(saved);
            EXCEPTION_CONTINUE_EXECUTION
        }
    }
}
