//! The small C++ runtime helpers of vcruntime140 (D165, D166):
//! `__std_terminate`, `_purecall`, and the `std::exception` message
//! helpers `__std_exception_copy` and `__std_exception_destroy`.

use core::sync::atomic::{AtomicU64, Ordering};
use nt_types::Ptr;

use guest_common::ptr::cdecl::call0;

use crate::imports;
use crate::state::terminate;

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
pub extern "C" fn _set_purecall_handler(function: Ptr) -> u64 {
    let function = nt_types::wide(function);
    PURECALL_HANDLER.swap(function, Ordering::AcqRel)
}

/// `_purecall_handler _get_purecall_handler(void)` (D790).
#[unsafe(no_mangle)]
pub extern "C" fn _get_purecall_handler() -> u64 {
    PURECALL_HANDLER.load(Ordering::Acquire)
}

/// `void __std_exception_copy(const __std_exception_data *from, __std_exception_data *to)`:
/// an owned message is copied with `malloc`; a borrowed one is shared. If
/// the copy cannot be allocated, `to` gets no message (D168, open). The
/// core is guest-common's, which ucrtbase's export shares (D894).
#[unsafe(no_mangle)]
pub extern "C" fn __std_exception_copy(from: Ptr, to: Ptr) {
    let from = nt_types::wide(from);
    let to = nt_types::wide(to);
    guest_common::stdexcept::copy(from, to, imports::malloc);
}

/// `void __std_exception_destroy(__std_exception_data *data)`: free an owned
/// message, then `{NULL, false}`.
#[unsafe(no_mangle)]
pub extern "C" fn __std_exception_destroy(data: Ptr) {
    let data = nt_types::wide(data);
    guest_common::stdexcept::destroy(data, imports::free);
}

/// `void __telemetry_main_invoke_trigger(HINSTANCE)` (D913): a no-op. The
/// static CRT calls it before `main`/`DllMain`; Microsoft's vcruntime140
/// does nothing in it since the 2015 runtime's telemetry was taken out
/// (inferred, not observed). Nothing is recorded or sent here.
#[unsafe(no_mangle)]
pub extern "C" fn __telemetry_main_invoke_trigger(_instance: Ptr) {}

/// `void __telemetry_main_return_trigger(HINSTANCE)` (D913): the matching
/// no-op after `main`/`DllMain` returns.
#[unsafe(no_mangle)]
pub extern "C" fn __telemetry_main_return_trigger(_instance: Ptr) {}
