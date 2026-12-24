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
//! `ExitProcess` flush, `TerminateProcess` does not). The C termination runs
//! once; a second `exit` (from an `atexit` function, or another thread) goes
//! straight to `ExitProcess`.

use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use nt_types::Ptr;

use guest_common::ptr;
use guest_common::sync::CriticalSectionStorage;

use crate::errno::State;
use crate::imports::{ExitProcess, RtlEnterCriticalSection, RtlInitializeCriticalSection, RtlLeaveCriticalSection};
use crate::startup::{EXE_ATEXIT, EXE_QUICK_EXIT, TLS_EXIT_CALLBACK, table_addr};
use crate::{signal, stdio};

/// `CRITICAL_SECTION` guarding the onexit tables and the termination.
static LOCK: CriticalSectionStorage = CriticalSectionStorage::new();
static TERMINATED: AtomicBool = AtomicBool::new(false);

/// `_WRITE_ABORT_MSG`, `_CALL_REPORTFAULT`.
const CALL_REPORTFAULT: u32 = 2;
/// The one abort behaviour of both CRT states (D891, r2 `abort-*`:
/// `_set_abort_behavior` and `_o__set_abort_behavior` read and change one
/// value; the twin is an alias).
static ABORT_BEHAVIOR: AtomicU32 = AtomicU32::new(CALL_REPORTFAULT);
/// `FAST_FAIL_FATAL_APP_EXIT`.
const FAST_FAIL_FATAL_APP_EXIT: u32 = 7;

fn lock_addr() -> u64 {
    LOCK.addr()
}

pub fn init() {
    RtlInitializeCriticalSection(lock_addr());
}

pub fn lock() {
    RtlEnterCriticalSection(lock_addr());
}

pub fn unlock() {
    RtlLeaveCriticalSection(lock_addr());
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Cleanup {
    Full,
    Quick,
    None,
}

fn terminate_c(cleanup: Cleanup) {
    terminate_c_in(State::App, cleanup);
}

/// The C termination over the one set of on-exit tables and the one stream
/// table of both CRT states (D888); a flush's write errors go to `st`.
fn terminate_c_in(st: State, cleanup: Cleanup) {
    lock();
    let first = !TERMINATED.swap(true, Ordering::AcqRel);
    unlock();
    if !first {
        return;
    }
    match cleanup {
        Cleanup::Full => {
            let cb = TLS_EXIT_CALLBACK.load(Ordering::Acquire);
            if cb != 0 {
                ptr::call3(cb, 0, 0, 0);
            }
            crate::startup::_execute_onexit_table(nt_types::narrow(table_addr(&EXE_ATEXIT)));
            stdio::flush_all_in(st);
        }
        Cleanup::Quick => {
            crate::startup::_execute_onexit_table(nt_types::narrow(table_addr(&EXE_QUICK_EXIT)));
        }
        Cleanup::None => {}
    }
}

fn end(code: i32, cleanup: Cleanup) -> ! {
    end_in(State::App, code, cleanup)
}

fn end_in(st: State, code: i32, cleanup: Cleanup) -> ! {
    terminate_c_in(st, cleanup);
    ExitProcess(code as u32);
    crate::ptr::fastfail(FAST_FAIL_FATAL_APP_EXIT)
}

/// `void exit(int status)`
#[unsafe(no_mangle)]
pub extern "C" fn exit(status: i32) -> ! {
    end(status, Cleanup::Full)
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
    end(status, Cleanup::None)
}

/// `void _Exit(int status)`
#[unsafe(no_mangle)]
pub extern "C" fn _Exit(status: i32) -> ! {
    end(status, Cleanup::None)
}

/// `void quick_exit(int status)`
#[unsafe(no_mangle)]
pub extern "C" fn quick_exit(status: i32) -> ! {
    end(status, Cleanup::Quick)
}

/// `void _cexit(void)`
#[unsafe(no_mangle)]
pub extern "C" fn _cexit() {
    terminate_c(Cleanup::Full);
}

/// `_cexit`'s OS-mode twin (D154, D888): as [`_o_exit`], then returns.
#[unsafe(no_mangle)]
pub extern "C" fn _o__cexit() {
    terminate_c_in(State::Os, Cleanup::Full);
}

/// `void _c_exit(void)`
#[unsafe(no_mangle)]
pub extern "C" fn _c_exit() {
    terminate_c(Cleanup::None);
}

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
    signal::raise_abort_in(st);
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
/// handler (D1161; the OS state has none), then `st`'s `abort`.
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
    let handler = st.terminate().read();
    if handler != 0 {
        ptr::cdecl::call0(handler);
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
/// restores the default.
fn set_terminate_in(st: State, func: u64) -> u64 {
    let slot = st.terminate();
    let old = slot.read();
    slot.write(func);
    old
}

twin! {
    /// `terminate_handler set_terminate(terminate_handler func)`: see
    /// [`set_terminate_in`]. The two states' handlers are separate (D888,
    /// r1 `terminate-*`).
    set_terminate, _o_set_terminate => set_terminate_in(func: Ptr) -> u64
}

fn get_terminate_in(st: State) -> u64 {
    st.terminate().read()
}

twin! {
    /// `terminate_handler _get_terminate(void)` (D790): the calling
    /// thread's handler of the state, NULL for the default. Both start
    /// NULL here; Windows starts both set (D888: the plain function's open
    /// defect).
    _get_terminate, _o__get_terminate => get_terminate_in() -> u64
}
