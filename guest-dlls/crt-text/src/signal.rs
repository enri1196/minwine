//! `signal`, `raise` and the exception-to-signal filter of the startup code
//! for the calling runtime (D104, D187, D1271, D1329). Each state has handlers
//! of its own: those of `SIGILL`, `SIGFPE` and `SIGSEGV`, which an exception of
//! the thread raises, are each thread's own, the others the process's (native run
//! C2, D1461). A handler is reset to `SIG_DFL` before it runs, but for a raised
//! `SIGSEGV` or `SIGILL`.

use crt::signals::{SIGFPE, SIGILL, SIGSEGV, fpe_code, signal_of};
use guest_common::atomic::Atomic;
use guest_common::ptr::{FnPtr, GuestPtr};
use nt_types::abi::ExceptionPointers;

use crate::runtime::Runtime;
use crate::{errno, invalid};

/// A handler: `void (__cdecl *)(int)`. That of `SIGFPE` gets the
/// floating-point error too ("signal", Microsoft Learn); the C calling
/// convention lets a function take less than it is given.
pub type SignalFn = extern "C" fn(i32, i32);

/// What `signal` takes and gives: a function, or `SIG_DFL` 0, `SIG_IGN` 1,
/// `SIG_GET` 2, `SIG_SGE` 3, `SIG_ACK` 4 or `SIG_ERR` -1.
pub type Handler = FnPtr<SignalFn>;

pub const SIGINT: i32 = 2;
pub const SIGABRT_COMPAT: i32 = 6;
pub const SIGTERM: i32 = 15;
pub const SIGBREAK: i32 = 21;
pub const SIGABRT: i32 = 22;

/// `_FPE_EXPLICITGEN`: the second argument of a raised `SIGFPE`.
const FPE_EXPLICITGEN: i32 = 0x8c;
/// The signals of the process, and their handlers in each CRT state
/// ([`Crt::index`](crate::Crt::index)).
const SIGNALS: [i32; 4] = [SIGINT, SIGTERM, SIGBREAK, SIGABRT];
static HANDLERS: [[Atomic<Handler>; 4]; 2] = [const { [const { Atomic::zero() }; 4] }; 2];
/// The signals of a thread, in the order of [`ThreadHandlers`].
const THREAD_SIGNALS: [i32; 3] = [SIGILL, SIGFPE, SIGSEGV];
/// A thread's own handlers.
pub type ThreadHandlers = [Handler; 3];

/// Where a signal's handler is.
#[derive(Clone, Copy)]
enum Slot {
    Process(&'static Atomic<Handler>),
    /// The calling thread's.
    Thread(GuestPtr<Handler>),
}

impl Slot {
    fn get(self) -> Handler {
        match self {
            Slot::Process(slot) => slot.load(),
            Slot::Thread(slot) => slot.read(),
        }
    }

    /// Put `handler` there, and give the one before it.
    fn swap(self, handler: Handler) -> Handler {
        match self {
            Slot::Process(slot) => slot.swap(handler),
            Slot::Thread(slot) => {
                let old = slot.read();
                slot.write(handler);
                old
            }
        }
    }

    /// Put `SIG_DFL` in the place of `handler`; false when it is no longer there.
    fn reset(self, handler: Handler) -> bool {
        match self {
            Slot::Process(slot) => slot.compare_exchange(handler, Handler::null()).is_ok(),
            Slot::Thread(slot) => {
                slot.write(Handler::null());
                true
            }
        }
    }
}

/// What to do about a signal.
enum Action {
    Default,
    Ignore,
    Call(Handler),
}

impl Action {
    fn of(handler: Handler) -> Action {
        match handler.addr() {
            0 => Action::Default,
            1 => Action::Ignore,
            _ => Action::Call(handler),
        }
    }
}

/// `sig`'s handler in `st`.
fn slot(st: impl Runtime, sig: i32) -> Option<Slot> {
    let sig = if sig == SIGABRT_COMPAT { SIGABRT } else { sig };
    if let Some(i) = THREAD_SIGNALS.iter().position(|&s| s == sig) {
        return Some(Slot::Thread(st.thread_signals().cast::<Handler>().add(i)));
    }
    SIGNALS.iter().position(|&s| s == sig).map(|i| Slot::Process(&HANDLERS[st.index()][i]))
}

/// `signal` in `st`: the handler until now. `SIG_GET` only asks for it. An unknown
/// signal, `SIG_SGE` and `SIG_ACK` are `SIG_ERR` with `EINVAL`, but no invalid
/// parameter, and in msvcrt without `errno`; any other number is taken for a
/// function (native runs 52106714478, D1418, C2 and C4, D1461).
pub fn signal_in<R: Runtime>(st: R, sig: i32, handler: Handler) -> Handler {
    match (slot(st, sig), handler.addr()) {
        (None, _) | (_, 3 | 4) => {
            if !R::LEGACY {
                errno::set_in(st, errno::EINVAL);
            }
            Handler::new(nt_types::wide(nt_types::Ptr::MAX))
        }
        (Some(s), 2) => s.get(),
        (Some(s), _) => s.swap(handler),
    }
}

/// What `s` says of its signal now. A function to call is `SIG_DFL` from here,
/// if `reset` asks for it: another thread may set another handler at any time,
/// and what is called is what was there when it was reset (D1461).
fn take(s: Slot, reset: bool) -> Action {
    loop {
        let handler = s.get();
        let action = Action::of(handler);
        if !reset || !matches!(action, Action::Call(_)) || s.reset(handler) {
            return action;
        }
    }
}

/// Run `handler`, with the code of a floating-point error as `_fpecode` and its
/// second argument when `fpe` has one.
fn deliver(st: impl Runtime, sig: i32, handler: Handler, fpe: Option<i32>) {
    let Some(code) = fpe else {
        if let Some(f) = FnPtr::<extern "C" fn(i32)>::new(handler.addr()).get() {
            f.call((sig,));
        }
        return;
    };
    let slot = st.fpecode();
    let saved = slot.read();
    slot.write(code);
    if let Some(f) = handler.get() {
        f.call((sig, code));
    }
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
    match take(s, !matches!(sig, SIGSEGV | SIGILL)) {
        Action::Ignore => 0,
        Action::Default => {
            if sig == SIGABRT || sig == SIGABRT_COMPAT {
                st.abort()
            }
            st.exit_now(3)
        }
        Action::Call(handler) => {
            let pointers = st.exception_pointers();
            let saved = pointers.read();
            if matches!(sig, SIGFPE | SIGILL | SIGSEGV) {
                pointers.write(GuestPtr::null());
            }
            deliver(st, sig, handler, (sig == SIGFPE).then_some(FPE_EXPLICITGEN));
            pointers.write(saved);
            0
        }
    }
}

/// `abort`'s `raise(SIGABRT)` in `st`'s table: runs a handler if one is
/// set, and returns otherwise so `abort` can finish.
pub fn raise_abort_in(st: impl Runtime) {
    if let Some(s) = slot(st, SIGABRT)
        && let Action::Call(handler) = take(s, true)
    {
        deliver(st, SIGABRT, handler, None);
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
pub fn seh_filter_exe_in(st: impl Runtime, code: u32, info: GuestPtr<ExceptionPointers>) -> i32 {
    let Some(sig) = signal_of(code) else { return EXCEPTION_CONTINUE_SEARCH };
    let s = slot(st, sig).expect("mapped signal");
    // Native direct-call control keeps SIGILL installed for a privileged
    // instruction: probe_seh_filter-stdout.txt:115 (D188). Other dispatch
    // mechanisms are a separate, still unverified probe item.
    match take(s, code != 0xc000_0096) {
        Action::Default => EXCEPTION_CONTINUE_SEARCH,
        Action::Ignore => EXCEPTION_CONTINUE_EXECUTION,
        Action::Call(handler) => {
            // `_pxcptinfoptrs` for the handler (Learn "signal", D1271).
            let pointers = st.exception_pointers();
            let saved = pointers.read();
            pointers.write(info);
            deliver(st, sig, handler, fpe_code(code));
            pointers.write(saved);
            EXCEPTION_CONTINUE_EXECUTION
        }
    }
}
