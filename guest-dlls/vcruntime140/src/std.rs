//! The small C++ runtime helpers of vcruntime140 (D165, D166):
//! `__std_terminate`, `_purecall`, and the `std::exception` message
//! helpers `__std_exception_copy` and `__std_exception_destroy`.

use core::sync::atomic::{AtomicU64, Ordering};

use crt::abi::StdExceptionData;
use guest_common::field;
use guest_common::ptr::{GuestPtr, call0, copy, strlen};

use crate::imports;
use crate::state::terminate;

/// `__std_exception_data *` (`vcruntime_exception.h`). Its two fields are
/// separate stores; the hole after `_DoFree` is never written (D688 rule
/// 10).
fn data_at(addr: u64) -> GuestPtr<StdExceptionData> {
    GuestPtr::new(addr)
}

/// Store `{what, do_free}` at `to`, `_What` first.
fn store(to: u64, what: u64, do_free: u8) {
    field!(data_at(to), StdExceptionData.what).write(what);
    field!(data_at(to), StdExceptionData.do_free).write(do_free);
}

/// `void __std_terminate(void)`: what the compiler calls where an exception
/// must not leave (D165): `terminate()`.
#[unsafe(no_mangle)]
pub extern "C" fn __std_terminate() -> ! {
    terminate()
}

/// The process's `_purecall` handler (`_set_purecall_handler`, D790); 0
/// for the default. One per process (Learn: the handler is global).
static PURECALL_HANDLER: AtomicU64 = AtomicU64::new(0);

/// `int _purecall(void)`: a pure virtual function was called. The
/// handler `_set_purecall_handler` set runs first (Learn), then the
/// default ends the process ("_purecall", Microsoft Learn); here through
/// ucrtbase's `abort` (D168: the exact status is open until Windows is
/// observed).
#[unsafe(no_mangle)]
pub extern "C" fn _purecall() -> i32 {
    let handler = PURECALL_HANDLER.load(Ordering::Acquire);
    if handler != 0 {
        call0(handler);
    }
    imports::abort();
    terminate()
}

/// `_purecall_handler _set_purecall_handler(_purecall_handler function)`
/// (D790): the process's handler, the previous one returned; NULL
/// restores the default.
#[unsafe(no_mangle)]
pub extern "C" fn _set_purecall_handler(function: u64) -> u64 {
    PURECALL_HANDLER.swap(function, Ordering::AcqRel)
}

/// `_purecall_handler _get_purecall_handler(void)` (D790).
#[unsafe(no_mangle)]
pub extern "C" fn _get_purecall_handler() -> u64 {
    PURECALL_HANDLER.load(Ordering::Acquire)
}

/// `void __std_exception_copy(const __std_exception_data *from, __std_exception_data *to)`:
/// an owned message is copied with `malloc`; a borrowed one is shared. If
/// the copy cannot be allocated, `to` gets no message (D168, open).
#[unsafe(no_mangle)]
pub extern "C" fn __std_exception_copy(from: u64, to: u64) {
    let what = field!(data_at(from), StdExceptionData.what).read();
    if field!(data_at(from), StdExceptionData.do_free).read() == 0 || what == 0 {
        store(to, what, 0);
        return;
    }
    let n = strlen(what) as u64 + 1;
    let p = imports::malloc(n);
    if p == 0 {
        store(to, 0, 0);
        return;
    }
    copy(p, what, n);
    store(to, p, 1);
}

/// `void __std_exception_destroy(__std_exception_data *data)`: free an owned
/// message, then `{NULL, false}`.
#[unsafe(no_mangle)]
pub extern "C" fn __std_exception_destroy(data: u64) {
    if field!(data_at(data), StdExceptionData.do_free).read() != 0 {
        imports::free(field!(data_at(data), StdExceptionData.what).read());
    }
    store(data, 0, 0);
}
