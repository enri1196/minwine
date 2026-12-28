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
//!
//! A thread that ends the process waits for one whose exit functions run (native
//! run C11).

use core::sync::atomic::{AtomicBool, Ordering};

use crt_text::initterm::Initializer;
use crt_text::stdio;
use guest_common::atomic::Atomic;
use guest_common::handle::FileHandle;
use guest_common::ptr::{FnPtr, GuestPtr, start_of};

use crate::heap;
use crate::imports::{ExitProcess, GetStdHandle, WriteFile};
use crate::lock::{self, EXIT_LOCK1};
use crate::text::Vc;

/// `STD_ERROR_HANDLE`.
const STD_ERROR_HANDLE: i32 = -12;
/// The exit code of a runtime error.
const RUNTIME_ERROR_EXIT: i32 = 255;
/// The entries msvcrt's own table has room for at first.
const INITIAL: usize = 32;
/// Entries a table grows by at least, and at most per step (doubling in
/// between), so the many registrations of a big DLL stay amortized.
const GROW_MIN: usize = 32;
const GROW_MAX: usize = 512;

/// Set by the exits that must not flush the streams.
static NO_FLUSH: AtomicBool = AtomicBool::new(false);

/// `_onexit_t` and `_PVFV`: a function to run at exit, whose answer nobody reads.
type ExitFunction = FnPtr<Initializer>;

/// msvcrt's own `atexit`/`_onexit` table, `BEGIN..END`.
static BEGIN: Atomic<GuestPtr<ExitFunction>> = Atomic::zero();
static END: Atomic<GuestPtr<ExitFunction>> = Atomic::zero();

/// Called from `DLL_PROCESS_ATTACH`: the empty table, or false.
pub fn init() -> bool {
    let table = heap::alloc(INITIAL * size_of::<ExitFunction>(), false).cast();
    BEGIN.store(table);
    END.store(table);
    !table.is_null()
}

/// Undo [`init`] when a later part of the attach fails.
pub fn rollback() {
    END.store(GuestPtr::null());
    heap::release(BEGIN.swap(GuestPtr::null()).cast());
}

/// Append `function` to the table at `*begin..*end`: whether there is one that
/// has room or grows. The caller holds [`EXIT_LOCK1`].
fn append(
    function: ExitFunction,
    begin: GuestPtr<GuestPtr<ExitFunction>>,
    end: GuestPtr<GuestPtr<ExitFunction>>,
) -> bool {
    let (mut first, mut last) = (begin.read(), end.read());
    if first.is_null() || last.addr() < first.addr() {
        return false;
    }
    let count = last.count_from(first);
    // `usize::MAX` for what is no block of the heap's.
    let size = crt_text::memory::msize_in(Vc, first.cast());
    if size == usize::MAX {
        return false;
    }
    if size / size_of::<ExitFunction>() <= count {
        let room = count + count.clamp(GROW_MIN, GROW_MAX);
        first = heap::resize(first.cast(), room * size_of::<ExitFunction>()).cast();
        if first.is_null() {
            return false;
        }
        last = first.add(count);
    }
    last.write(function);
    begin.write(first);
    end.write(last.add(1));
    true
}

/// `_onexit_t __dllonexit(_onexit_t func, _PVFV **begin, _PVFV **end)`
#[unsafe(no_mangle)]
pub extern "C" fn __dllonexit(
    func: ExitFunction,
    begin: GuestPtr<GuestPtr<ExitFunction>>,
    end: GuestPtr<GuestPtr<ExitFunction>>,
) -> ExitFunction {
    if begin.is_null() || end.is_null() {
        return FnPtr::null();
    }
    // Bad addresses fault here, where nobody waits for this thread.
    core::hint::black_box((begin.read(), end.read()));
    let _held = lock::hold(EXIT_LOCK1);
    if append(func, begin, end) { func } else { FnPtr::null() }
}

/// `_onexit_t _onexit(_onexit_t func)`: `func`, or NULL when the table
/// cannot grow.
#[unsafe(no_mangle)]
pub extern "C" fn _onexit(func: ExitFunction) -> ExitFunction {
    __dllonexit(func, BEGIN.ptr(), END.ptr())
}

/// `int atexit(void (*func)(void))`: 0, or -1 when the table cannot grow.
#[unsafe(no_mangle)]
pub extern "C" fn atexit(func: ExitFunction) -> i32 {
    if _onexit(func).is_null() { -1 } else { 0 }
}

/// Run and empty msvcrt's table, last registered first. The caller holds
/// [`EXIT_LOCK1`].
fn run_onexit_table() {
    while END.load().addr() > BEGIN.load().addr() {
        let last = END.load().sub(1);
        END.store(last);
        if let Some(function) = last.read().get() {
            function.call(());
        }
    }
}

/// Whether the process detach still flushes the streams.
pub fn flush_at_detach() -> bool {
    !NO_FLUSH.load(Ordering::Acquire)
}

/// `void _cexit(void)`: the C termination of `exit` too: the exit functions, then
/// every stream flushed.
#[unsafe(no_mangle)]
pub extern "C" fn _cexit() {
    let _held = lock::hold(EXIT_LOCK1);
    run_onexit_table();
    stdio::flush_all(Vc);
}

/// `void exit(int status)`
#[unsafe(no_mangle)]
pub extern "C" fn exit(status: i32) -> ! {
    _cexit();
    // Not with the lock: this takes the loader's.
    ExitProcess(status as u32)
}

/// `void _exit(int status)`
#[unsafe(no_mangle)]
pub extern "C" fn _exit(status: i32) -> ! {
    drop(lock::hold(EXIT_LOCK1));
    NO_FLUSH.store(true, Ordering::Release);
    ExitProcess(status as u32)
}

/// `void _c_exit(void)`
#[unsafe(no_mangle)]
pub extern "C" fn _c_exit() {}

/// `void _amsg_exit(int rterrnum)`. The report goes to stderr whatever the
/// app type: a GUI program's message box needs user32, which is M9.
#[unsafe(no_mangle)]
pub extern "C" fn _amsg_exit(rterrnum: i32) -> ! {
    NO_FLUSH.store(true, Ordering::Release);
    let stderr = FileHandle::of(GetStdHandle(STD_ERROR_HANDLE));
    if !stderr.is_null() && !stderr.is_invalid() {
        crt::rterr::report(rterrnum, |text| {
            let mut written = 0;
            WriteFile(stderr, start_of(text), text.len() as u32, GuestPtr::of(&mut written), GuestPtr::null());
        });
    }
    ExitProcess(RUNTIME_ERROR_EXIT as u32)
}
