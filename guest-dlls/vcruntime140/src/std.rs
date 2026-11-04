//! The small C++ runtime helpers of vcruntime140 (D165, D166):
//! `__std_terminate`, `_purecall`, and the `std::exception` message
//! helpers `__std_exception_copy` and `__std_exception_destroy`.

use guest_common::ptr::{copy, read_u8, read_u64, strlen, write_u8, write_u64};

use crate::imports;
use crate::state::terminate;

/// `__std_exception_data` (`vcruntime_exception.h`): `const char *_What;
/// bool _DoFree;`.
const WHAT: u64 = 0;
const DO_FREE: u64 = 8;

/// `void __std_terminate(void)`: what the compiler calls where an exception
/// must not leave (D165): `terminate()`.
#[unsafe(no_mangle)]
pub extern "C" fn __std_terminate() -> ! {
    terminate()
}

/// `int _purecall(void)`: a pure virtual function was called. The default
/// handler ends the process ("_purecall", Microsoft Learn); here through
/// ucrtbase's `abort` (D168: the exact status is open until Windows is
/// observed).
#[unsafe(no_mangle)]
pub extern "C" fn _purecall() -> i32 {
    imports::abort();
    terminate()
}

/// `void __std_exception_copy(const __std_exception_data *from, __std_exception_data *to)`:
/// an owned message is copied with `malloc`; a borrowed one is shared. If
/// the copy cannot be allocated, `to` gets no message (D168, open).
#[unsafe(no_mangle)]
pub extern "C" fn __std_exception_copy(from: u64, to: u64) {
    let what = read_u64(from + WHAT);
    if read_u8(from + DO_FREE) == 0 || what == 0 {
        write_u64(to + WHAT, what);
        write_u8(to + DO_FREE, 0);
        return;
    }
    let n = strlen(what) as u64 + 1;
    let p = imports::malloc(n);
    if p == 0 {
        write_u64(to + WHAT, 0);
        write_u8(to + DO_FREE, 0);
        return;
    }
    copy(p, what, n);
    write_u64(to + WHAT, p);
    write_u8(to + DO_FREE, 1);
}

/// `void __std_exception_destroy(__std_exception_data *data)`: free an owned
/// message, then `{NULL, false}`.
#[unsafe(no_mangle)]
pub extern "C" fn __std_exception_destroy(data: u64) {
    if read_u8(data + DO_FREE) != 0 {
        imports::free(read_u64(data + WHAT));
    }
    write_u64(data + WHAT, 0);
    write_u8(data + DO_FREE, 0);
}
