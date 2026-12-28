//! The exit side (D118, D119).
//!
//! - `__dllonexit`: a DLL's CRT code registers its exit functions in its
//!   own table, a process-heap block delimited by `*begin` and `*end`;
//!   msvcrt appends, growing the block, and returns the function, or NULL
//!   when the table is not usable or cannot grow (it is then unchanged).
//! - `atexit`, `_onexit`: the same append, to msvcrt's own table, which
//!   process attach allocates with room for 32 entries, as Windows' CRT
//!   does.
//! - `exit`: runs that table last in, first out, then `ExitProcess`;
//!   `_cexit` runs it and returns; `_c_exit` returns without running it;
//!   `_exit` ends the process without running it. Each entry runs once: a
//!   function registered after `_cexit` runs at the next `exit`. The table
//!   runs under `EXIT_LOCK1`, which is recursive, so an exit function may
//!   register another, which then runs next. `exit` and `_cexit` then
//!   flush every stream; after `_exit` and `_amsg_exit` not even the
//!   process detach does.
//! - `_amsg_exit`: writes the runtime error's report to stderr and ends
//!   the process with exit code 255, without the C termination, as
//!   `_exit` does.

use core::sync::atomic::{AtomicBool, Ordering};
use nt_types::Ptr;

use guest_common::ptr::{self, PTR_BYTES};
use guest_common::sync::AtomicPointer;

use crate::heap;
use crate::imports::{ExitProcess, GetStdHandle, WriteFile};
use crate::lock::{self, EXIT_LOCK1};

/// `STD_ERROR_HANDLE`.
const STD_ERROR_HANDLE: u32 = -12i32 as u32;
/// The exit code of a runtime error.
const RUNTIME_ERROR_EXIT: i32 = 255;
/// The entries msvcrt's own table has room for at first.
const INITIAL: u64 = 32;
/// Entries a table grows by at least, and at most per step (doubling in
/// between), so the many registrations of a big DLL stay amortized.
const GROW_MIN: u64 = 32;
const GROW_MAX: u64 = 512;

/// Set by the exits that must not flush the streams.
static NO_FLUSH: AtomicBool = AtomicBool::new(false);

/// msvcrt's own `atexit`/`_onexit` table, `begin..end`.
static ONEXIT_BEGIN: AtomicPointer = AtomicPointer::new(0);
static ONEXIT_END: AtomicPointer = AtomicPointer::new(0);

/// Called from `DLL_PROCESS_ATTACH`: the empty table, or false.
pub fn init() -> bool {
    let table = heap::alloc(PTR_BYTES * INITIAL, false);
    ONEXIT_BEGIN.store(table, Ordering::Relaxed);
    ONEXIT_END.store(table, Ordering::Relaxed);
    table != 0
}

/// Undo [`init`] when a later part of the attach fails.
pub fn rollback() {
    heap::release(ONEXIT_BEGIN.swap(0, Ordering::Relaxed));
    ONEXIT_END.store(0, Ordering::Relaxed);
}

/// Append `func` to the table at `*begin..*end`.
fn append(func: u64, pbegin: u64, pend: u64) -> u64 {
    let begin = ptr::read_ptr(pbegin);
    let end = ptr::read_ptr(pend);
    if begin == 0 || end < begin {
        return 0;
    }
    let used = end - begin;
    let capacity = heap::size(begin);
    if capacity == usize::MAX as u64 {
        return 0;
    }
    let (begin, end) = if capacity < used + PTR_BYTES {
        let more = (used / PTR_BYTES).clamp(GROW_MIN, GROW_MAX);
        let grown = heap::resize(begin, used + PTR_BYTES * more);
        if grown == 0 {
            return 0;
        }
        (grown, grown + used)
    } else {
        (begin, end)
    };
    ptr::write_ptr(end, func);
    ptr::write_ptr(pbegin, begin);
    ptr::write_ptr(pend, end + PTR_BYTES);
    func
}

/// `_onexit_t __dllonexit(_onexit_t func, _PVFV **begin, _PVFV **end)`
#[unsafe(no_mangle)]
pub extern "C" fn __dllonexit(func: Ptr, pbegin: Ptr, pend: Ptr) -> u64 {
    let func = nt_types::wide(func);
    let pbegin = nt_types::wide(pbegin);
    let pend = nt_types::wide(pend);
    if pbegin == 0 || pend == 0 {
        return 0;
    }
    lock::_lock(EXIT_LOCK1);
    let r = append(func, pbegin, pend);
    lock::_unlock(EXIT_LOCK1);
    r
}

/// `_onexit_t _onexit(_onexit_t func)`: `func`, or NULL when the table
/// cannot grow.
#[unsafe(no_mangle)]
pub extern "C" fn _onexit(func: Ptr) -> u64 {
    let func = nt_types::wide(func);
    __dllonexit(nt_types::narrow(func), nt_types::narrow(ONEXIT_BEGIN.addr()), nt_types::narrow(ONEXIT_END.addr()))
}

/// `int atexit(void (*func)(void))`: 0, or -1 when the table cannot grow.
#[unsafe(no_mangle)]
pub extern "C" fn atexit(func: Ptr) -> i32 {
    let func = nt_types::wide(func);
    if _onexit(nt_types::narrow(func)) != 0 { 0 } else { -1 }
}

/// Run and empty msvcrt's table, last registered first.
fn run_onexit_table() {
    lock::_lock(EXIT_LOCK1);
    loop {
        let begin = ONEXIT_BEGIN.load(Ordering::Relaxed);
        let end = ONEXIT_END.load(Ordering::Relaxed);
        if end <= begin {
            break;
        }
        // `end[-1]`, the last entry.
        let f = ptr::read_ptr(end - PTR_BYTES);
        ONEXIT_END.store(end - PTR_BYTES, Ordering::Relaxed);
        if f != 0 {
            ptr::cdecl::call0(f);
        }
    }
    lock::_unlock(EXIT_LOCK1);
}

/// Whether the process detach still flushes the streams.
pub fn flush_at_detach() -> bool {
    !NO_FLUSH.load(Ordering::Acquire)
}

/// The C termination of `exit` and `_cexit`: the exit functions, then
/// every stream flushed.
fn terminate() {
    run_onexit_table();
    crate::stdio::flush_all();
}

fn end(code: i32) -> ! {
    ExitProcess(code as u32);
    guest_common::rt::fail_fast(nt_types::NtStatus::INTERNAL_ERROR)
}

/// `void exit(int status)`
#[unsafe(no_mangle)]
pub extern "C" fn exit(status: i32) -> ! {
    terminate();
    end(status)
}

/// `void _exit(int status)`
#[unsafe(no_mangle)]
pub extern "C" fn _exit(status: i32) -> ! {
    NO_FLUSH.store(true, Ordering::Release);
    end(status)
}

/// `void _cexit(void)`
#[unsafe(no_mangle)]
pub extern "C" fn _cexit() {
    terminate();
}

/// `void _c_exit(void)`
#[unsafe(no_mangle)]
pub extern "C" fn _c_exit() {}

/// `void _amsg_exit(int rterrnum)`. The report goes to stderr whatever the
/// app type: a GUI program's message box needs user32, which is M9.
#[unsafe(no_mangle)]
pub extern "C" fn _amsg_exit(rterrnum: i32) -> ! {
    NO_FLUSH.store(true, Ordering::Release);
    let h = GetStdHandle(STD_ERROR_HANDLE);
    if h != 0 && h != u64::MAX {
        crt::rterr::report(rterrnum, |b| {
            let mut written = 0u32;
            WriteFile(h, b.as_ptr() as u64, b.len() as u32, ptr::addr_of(&mut written), 0);
        });
    }
    end(RUNTIME_ERROR_EXIT)
}
