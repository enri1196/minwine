//! The exit paths (D104).
//!
//! - `exit`: the exe's TLS destructor callback, the `atexit` table (last
//!   in, first out), every stream flushed, then `ExitProcess`;
//! - `_cexit`: the same cleanup without exiting; `_c_exit`: neither;
//! - `_exit`/`_Exit`: no cleanup and no flush, not even at the DLL detach
//!   `ExitProcess` causes;
//! - `quick_exit`: the `at_quick_exit` table, then as `_exit`;
//! - `abort`: `SIGABRT`'s handler, then, by `_set_abort_behavior`'s
//!   default, the report-fault path, which is a fast fail since Windows 8.
//!
//! The C termination runs once; a second `exit` (from an `atexit`
//! function, or another thread) goes straight to `ExitProcess`.

use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use guest_common::field;
use guest_common::ptr;
use guest_common::sync::CriticalSectionStorage;

use crate::errno::{Ptd, State, ptd};
use crate::imports::{ExitProcess, RtlEnterCriticalSection, RtlInitializeCriticalSection, RtlLeaveCriticalSection};
use crate::startup::{EXE_ATEXIT, EXE_QUICK_EXIT, TLS_EXIT_CALLBACK, table_addr};
use crate::{signal, stdio};

/// `CRITICAL_SECTION` guarding the onexit tables and the termination.
static LOCK: CriticalSectionStorage = CriticalSectionStorage::new();
static TERMINATED: AtomicBool = AtomicBool::new(false);
/// Set by the paths that must not flush at DLL detach.
static NO_FLUSH: AtomicBool = AtomicBool::new(false);

/// `_WRITE_ABORT_MSG`, `_CALL_REPORTFAULT`.
const CALL_REPORTFAULT: u32 = 2;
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

/// Whether the DLL detach should still flush the streams.
pub fn flush_at_detach() -> bool {
    !NO_FLUSH.load(Ordering::Acquire)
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
            crate::startup::_execute_onexit_table(table_addr(&EXE_ATEXIT));
            stdio::flush_all_in(st);
        }
        Cleanup::Quick => {
            crate::startup::_execute_onexit_table(table_addr(&EXE_QUICK_EXIT));
        }
        Cleanup::None => {}
    }
}

fn end(code: i32, cleanup: Cleanup) -> ! {
    end_in(State::App, code, cleanup)
}

fn end_in(st: State, code: i32, cleanup: Cleanup) -> ! {
    if cleanup != Cleanup::Full {
        NO_FLUSH.store(true, Ordering::Release);
    }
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
    NO_FLUSH.store(true, Ordering::Release);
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

/// `void abort(void)`
#[unsafe(no_mangle)]
pub extern "C" fn abort() -> ! {
    signal::raise_abort();
    if ABORT_BEHAVIOR.load(Ordering::Relaxed) & CALL_REPORTFAULT != 0 {
        crate::ptr::fastfail(FAST_FAIL_FATAL_APP_EXIT);
    }
    end(3, Cleanup::None)
}

/// `void terminate(void)`: the calling thread's terminate handler, then
/// `abort` if it returns; with none, `abort`, C++'s default (Learn
/// `terminate`, `set_terminate`).
#[unsafe(no_mangle)]
pub extern "C" fn terminate() -> ! {
    let handler = field!(ptd(), Ptd.terminate).read();
    if handler != 0 {
        ptr::call0(handler);
    }
    abort()
}

/// `terminate_handler set_terminate(terminate_handler func)` (D790): the
/// calling thread's handler (Learn: each thread keeps its own), the
/// previous one returned; NULL restores the default.
#[unsafe(no_mangle)]
pub extern "C" fn set_terminate(func: u64) -> u64 {
    let slot = field!(ptd(), Ptd.terminate);
    let old = slot.read();
    slot.write(func);
    old
}

/// `terminate_handler _get_terminate(void)` (D790): the calling thread's
/// handler, NULL for the default.
#[unsafe(no_mangle)]
pub extern "C" fn _get_terminate() -> u64 {
    field!(ptd(), Ptd.terminate).read()
}
