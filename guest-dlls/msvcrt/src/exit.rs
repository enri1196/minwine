//! The exit-side startup functions (D118).
//!
//! - `__dllonexit`: a DLL's CRT code registers its exit functions in its
//!   own table, a process-heap block delimited by `*begin` and `*end`;
//!   msvcrt appends, growing the block, and returns the function, or NULL
//!   when the table is not usable or cannot grow (it is then unchanged).
//! - `_amsg_exit`: writes the runtime error's report to stderr and ends
//!   the process with exit code 255, without the C termination, as
//!   `_exit` does.

use guest_common::ptr;

use crate::heap;
use crate::imports::{ExitProcess, GetStdHandle, WriteFile};
use crate::lock::{self, EXIT_LOCK1};

/// `STD_ERROR_HANDLE`.
const STD_ERROR_HANDLE: u32 = -12i32 as u32;
/// The exit code of a runtime error.
const RUNTIME_ERROR_EXIT: u32 = 255;
/// Entries a table grows by at least, and at most per step (doubling in
/// between), so the many registrations of a big DLL stay amortized.
const GROW_MIN: u64 = 32;
const GROW_MAX: u64 = 512;

/// Append `func` to the table at `*begin..*end`.
fn append(func: u64, pbegin: u64, pend: u64) -> u64 {
    let begin = ptr::read_u64(pbegin);
    let end = ptr::read_u64(pend);
    if begin == 0 || end < begin {
        return 0;
    }
    let used = end - begin;
    let capacity = heap::size(begin);
    if capacity == u64::MAX {
        return 0;
    }
    let (begin, end) = if capacity < used + 8 {
        let more = (used / 8).clamp(GROW_MIN, GROW_MAX);
        let grown = heap::realloc(begin, used + 8 * more);
        if grown == 0 {
            return 0;
        }
        (grown, grown + used)
    } else {
        (begin, end)
    };
    ptr::write_u64(end, func);
    ptr::write_u64(pbegin, begin);
    ptr::write_u64(pend, end + 8);
    func
}

/// `_onexit_t __dllonexit(_onexit_t func, _PVFV **begin, _PVFV **end)`
#[unsafe(no_mangle)]
pub extern "C" fn __dllonexit(func: u64, pbegin: u64, pend: u64) -> u64 {
    if pbegin == 0 || pend == 0 {
        return 0;
    }
    lock::_lock(EXIT_LOCK1);
    let r = append(func, pbegin, pend);
    lock::_unlock(EXIT_LOCK1);
    r
}

/// `void _amsg_exit(int rterrnum)`. The report goes to stderr whatever the
/// app type: a GUI program's message box needs user32, which is M9.
#[unsafe(no_mangle)]
pub extern "C" fn _amsg_exit(rterrnum: i32) -> ! {
    let h = GetStdHandle(STD_ERROR_HANDLE);
    if h != 0 && h != u64::MAX {
        crt::rterr::report(rterrnum, |b| {
            let mut written = 0u32;
            WriteFile(h, b.as_ptr() as u64, b.len() as u32, ptr::addr_of(&mut written), 0);
        });
    }
    ExitProcess(RUNTIME_ERROR_EXIT);
    guest_common::rt::fail_fast(nt_types::NtStatus::INTERNAL_ERROR)
}
