//! The exit paths (D104).
//!
//! - `exit`: the exe's TLS destructor callback, the `atexit` table (last
//!   in, first out), every stream flushed, then `ExitProcess`;
//! - `_cexit`: the same cleanup without exiting; `_c_exit`: neither;
//! - `_exit`/`_Exit`: no cleanup;
//! - `quick_exit`: the `at_quick_exit` table, then as `_exit`;
//! - `abort`: `SIGABRT`'s handler, then, by `_set_abort_behavior`'s
//!   default, the report-fault path, which is a fast fail since Windows 8.
//!
//! Every path that reaches `ExitProcess` has its streams flushed at
//! ucrtbase's process detach, cleanup or not (D891, native run r2
//! `child-fl-*`: `_exit`, `_o__exit`, `_Exit`, `quick_exit` and a bare
//! `ExitProcess` flush, `TerminateProcess` does not).
//!
//! A thread that ends the process waits for one that does so already, and for
//! the exit functions of `_cexit` (native run C8, D1463). An exit function may
//! call `exit` itself: that one runs the functions left and ends the process
//! with its code. `_cexit` may be called again, for what was registered since.

use core::sync::atomic::{AtomicU32, Ordering};

use crt_text::stdio;
use guest_common::ptr::FnPtr;

use crate::errno::State;
use crate::imports::ExitProcess;
use crate::startup::{self, AT_QUICK_EXIT, ATEXIT};

/// `terminate_handler` (`eh.h`).
pub type TerminateHandler = extern "C" fn();

/// `_WRITE_ABORT_MSG`, `_CALL_REPORTFAULT`.
const CALL_REPORTFAULT: u32 = 2;
/// The one abort behaviour of both CRT states (D891, r2 `abort-*`:
/// `_set_abort_behavior` and `_o__set_abort_behavior` read and change one
/// value; the twin is an alias).
static ABORT_BEHAVIOR: AtomicU32 = AtomicU32::new(CALL_REPORTFAULT);
/// `FAST_FAIL_FATAL_APP_EXIT`.
const FAST_FAIL_FATAL_APP_EXIT: u32 = 7;

/// What a way out does before the process ends.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Cleanup {
    Full,
    Quick,
    None,
}

/// The C termination over the one set of on-exit tables and the one stream
/// table of both CRT states (D888); a flush's write errors go to `st`. The
/// caller holds the tables.
fn clean_up(st: State, cleanup: Cleanup) {
    match cleanup {
        Cleanup::Full => {
            startup::run_tls_callback();
            ATEXIT.run();
            stdio::flush_all(st);
        }
        Cleanup::Quick => AT_QUICK_EXIT.run(),
        Cleanup::None => {}
    }
}

/// Clean up and end the process. Another thread's `atexit` or `exit` waits for the
/// tables until the cleaning up is done, and may get them before the process ends.
fn end_in(st: State, code: i32, cleanup: Cleanup) -> ! {
    startup::holding_tables(|| clean_up(st, cleanup));
    // Not with the lock: this takes the loader's, and a thread that unloads a DLL has
    // that one when it runs the DLL's table.
    ExitProcess(code as u32)
}

/// `void exit(int status)`
#[unsafe(no_mangle)]
pub extern "C" fn exit(status: i32) -> ! {
    end_in(State::App, status, Cleanup::Full)
}

/// `exit`'s OS-mode twin (D154, D888): the application's `atexit`
/// functions and streams, which both CRT states share.
#[unsafe(no_mangle)]
pub extern "C" fn _o_exit(status: i32) -> ! {
    end_in(State::Os, status, Cleanup::Full)
}

/// `void _exit(int status)`
#[unsafe(no_mangle)]
pub extern "C" fn _exit(status: i32) -> ! {
    end_in(State::App, status, Cleanup::None)
}

/// `void _Exit(int status)`
#[unsafe(no_mangle)]
pub extern "C" fn _Exit(status: i32) -> ! {
    end_in(State::App, status, Cleanup::None)
}

/// `void quick_exit(int status)`
#[unsafe(no_mangle)]
pub extern "C" fn quick_exit(status: i32) -> ! {
    end_in(State::App, status, Cleanup::Quick)
}

fn cexit_in(st: State) {
    startup::holding_tables(|| clean_up(st, Cleanup::Full));
}

twin! {
    /// `void _cexit(void)`: `exit`'s cleanup, then returns; the twin as
    /// [`_o_exit`] (D154, D888).
    _cexit, _o__cexit => cexit_in()
}

/// `void _c_exit(void)`: no cleanup; the exit functions stay for `exit`
/// (native run C8, D1463).
#[unsafe(no_mangle)]
pub extern "C" fn _c_exit() {}

/// `unsigned int _set_abort_behavior(unsigned int flags, unsigned int mask)`
#[unsafe(no_mangle)]
pub extern "C" fn _set_abort_behavior(flags: u32, mask: u32) -> u32 {
    let mut old = ABORT_BEHAVIOR.load(Ordering::Relaxed);
    loop {
        let new = (old & !mask) | (flags & mask);
        match ABORT_BEHAVIOR.compare_exchange(old, new, Ordering::AcqRel, Ordering::Relaxed) {
            Ok(_) => return old,
            Err(v) => old = v,
        }
    }
}

/// `abort` in `st`: `st`'s `SIGABRT` handler, then the one abort
/// behaviour both states set (D891, r2 `child-oabort-*`, `child-abort-*`:
/// the last setter's value decides between the fast fail and code 3).
pub fn abort_in(st: State) -> ! {
    crt_text::signal::raise_abort_in(st);
    if ABORT_BEHAVIOR.load(Ordering::Relaxed) & CALL_REPORTFAULT != 0 {
        crate::ptr::fastfail(FAST_FAIL_FATAL_APP_EXIT);
    }
    end_in(st, 3, Cleanup::None)
}

/// `void abort(void)`
#[unsafe(no_mangle)]
pub extern "C" fn abort() -> ! {
    abort_in(State::App)
}

/// `abort`'s OS-mode twin (D154, D888): the OS state's signal table, so no
/// `SIGABRT` handler the application set runs (r1 `child-abort`, code 3).
#[unsafe(no_mangle)]
pub extern "C" fn _o_abort() -> ! {
    abort_in(State::Os)
}

/// `_purecall` in `st` (D892): the application's `_set_purecall_handler`
/// handler (D1271; the OS state has none), then `st`'s `abort`.
fn purecall_in(st: State) -> i32 {
    if st == State::App {
        crate::cxxstate::run_purecall_handler();
    }
    abort_in(st)
}

twin! {
    /// `int _purecall(void)` (D892): a pure virtual function was called;
    /// Learn "_purecall": the default ends the program, here through the
    /// calling state's `abort` (its `SIGABRT` handler, then the one abort
    /// behaviour, D891), as vcruntime140's (D168).
    _purecall, _o__purecall => purecall_in() -> i32
}

/// `terminate` in `st`: `st`'s handler of the calling thread, then `st`'s
/// `abort` if it returns; with none, `abort`, C++'s default (Learn
/// `terminate`, `set_terminate`).
fn terminate_in(st: State) -> ! {
    if let Some(handler) = st.terminate().read().get() {
        handler.call(());
    }
    abort_in(st)
}

/// `void terminate(void)`: see [`terminate_in`].
#[unsafe(no_mangle)]
pub extern "C" fn terminate() -> ! {
    terminate_in(State::App)
}

/// `terminate`'s OS-mode twin (D154, D888): the OS state's handler only
/// (r1 `child-terminate`: the application's does not run, code 3).
#[unsafe(no_mangle)]
pub extern "C" fn _o_terminate() -> ! {
    terminate_in(State::Os)
}

/// `set_terminate` in `st` (D790): the calling thread's handler of `st`
/// (Learn: each thread keeps its own), the previous one returned; NULL
/// restores the default, [`abort`].
fn set_terminate_in(st: State, handler: FnPtr<TerminateHandler>) -> FnPtr<TerminateHandler> {
    let old = get_terminate_in(st);
    st.terminate().write(handler);
    old
}

twin! {
    /// `terminate_handler set_terminate(terminate_handler func)`: see
    /// [`set_terminate_in`]. The two states' handlers are separate (D888,
    /// r1 `terminate-*`).
    set_terminate, _o_set_terminate => set_terminate_in(handler: FnPtr<TerminateHandler>) -> FnPtr<TerminateHandler>
}

fn get_terminate_in(st: State) -> FnPtr<TerminateHandler> {
    let own = st.terminate().read();
    if !own.is_null() {
        return own;
    }
    FnPtr::new(abort as *const () as u64) // raw-address: `abort` returns nothing at all, a handler `()`
}

twin! {
    /// `terminate_handler _get_terminate(void)` (D790): the calling
    /// thread's handler of the state, [`abort`] for the default (native run C34; for
    /// the twin D888 has only that there is one).
    _get_terminate, _o__get_terminate => get_terminate_in() -> FnPtr<TerminateHandler>
}
