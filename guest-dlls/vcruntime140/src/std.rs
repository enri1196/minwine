//! The small C++ runtime helpers of vcruntime140 (D165, D166):
//! `__std_terminate`, `_purecall`, and the `std::exception` message
//! helpers `__std_exception_copy` and `__std_exception_destroy`.

use core::ffi::c_void;

use crt::abi::StdExceptionData;
use guest_common::atomic::Atomic;
use guest_common::handle::{HModule, Handle};
use guest_common::ptr::{FnPtr, GuestPtr};

use crate::imports;
use crate::state::terminate;

/// `void __std_terminate(void)`: what the compiler calls where an exception
/// must not leave (D165): `terminate()`.
#[unsafe(no_mangle)]
pub extern "C" fn __std_terminate() -> ! {
    terminate()
}

/// `_purecall_handler` (`stdlib.h`).
pub type PurecallHandler = extern "C" fn();

/// The process's `_purecall` handler (`_set_purecall_handler`, D790); NULL
/// for the default. One per process (Learn: the handler is global).
static PURECALL_HANDLER: Atomic<FnPtr<PurecallHandler>> = Atomic::zero();

/// `int _purecall(void)`: a pure virtual function was called. The
/// handler `_set_purecall_handler` set runs first (Learn), then the
/// default ends the process ("_purecall", Microsoft Learn); here through
/// ucrtbase's `abort` (D168: the exact status is open until Windows is
/// observed).
#[unsafe(no_mangle)]
pub extern "C" fn _purecall() -> i32 {
    if let Some(handler) = PURECALL_HANDLER.load().get() {
        handler.call(());
    }
    imports::abort();
    terminate()
}

/// `_purecall_handler _set_purecall_handler(_purecall_handler function)`
/// (D790): the process's handler, the previous one returned; NULL
/// restores the default.
#[unsafe(no_mangle)]
pub extern "C" fn _set_purecall_handler(handler: FnPtr<PurecallHandler>) -> FnPtr<PurecallHandler> {
    PURECALL_HANDLER.swap(handler)
}

/// `_purecall_handler _get_purecall_handler(void)` (D790).
#[unsafe(no_mangle)]
pub extern "C" fn _get_purecall_handler() -> FnPtr<PurecallHandler> {
    PURECALL_HANDLER.load()
}

/// `void __std_exception_copy(const __std_exception_data *from, __std_exception_data *to)`:
/// an owned message is copied with `malloc`; a borrowed one is shared. If
/// the copy cannot be allocated, `to` gets no message (D168, open). The
/// core is guest-common's, which ucrtbase's export shares (D894).
#[unsafe(no_mangle)]
pub extern "C" fn __std_exception_copy(from: GuestPtr<StdExceptionData>, to: GuestPtr<StdExceptionData>) {
    guest_common::stdexcept::copy(from, to, |size| imports::malloc(size).cast());
}

/// `void __std_exception_destroy(__std_exception_data *data)`: free an owned
/// message, then `{NULL, false}`.
#[unsafe(no_mangle)]
pub extern "C" fn __std_exception_destroy(data: GuestPtr<StdExceptionData>) {
    guest_common::stdexcept::destroy(data, |what| imports::free(what.cast()));
}

/// `void __telemetry_main_invoke_trigger(HINSTANCE)` (D913): a no-op. The
/// static CRT calls it before `main`/`DllMain`; Microsoft's vcruntime140
/// does nothing in it since the 2015 runtime's telemetry was taken out
/// (inferred, not observed). Nothing is recorded or sent here.
#[unsafe(no_mangle)]
pub extern "C" fn __telemetry_main_invoke_trigger(_instance: HModule) {}

/// `void __telemetry_main_return_trigger(HINSTANCE)` (D913): the matching
/// no-op after `main`/`DllMain` returns.
#[unsafe(no_mangle)]
pub extern "C" fn __telemetry_main_return_trigger(_instance: HModule) {}

/// `DWORD __vcrt_GetModuleFileNameW(HMODULE, LPWSTR, DWORD)` (D1640):
/// `GetModuleFileNameW`.
#[unsafe(no_mangle)]
pub extern "C" fn __vcrt_GetModuleFileNameW(module: HModule, name: GuestPtr<u16>, size: u32) -> u32 {
    imports::GetModuleFileNameW(module, name, size)
}

/// `HMODULE __vcrt_LoadLibraryExW(LPCWSTR, HANDLE, DWORD)` (D1640):
/// `LoadLibraryExW`.
#[unsafe(no_mangle)]
pub extern "C" fn __vcrt_LoadLibraryExW(name: GuestPtr<u16>, file: Handle, flags: u32) -> HModule {
    imports::LoadLibraryExW(name, file, flags)
}

/// `BOOL __vcrt_InitializeCriticalSectionEx(LPCRITICAL_SECTION, DWORD
/// dwSpinCount, DWORD Flags)` (D1640): `InitializeCriticalSectionEx`.
#[unsafe(no_mangle)]
pub extern "C" fn __vcrt_InitializeCriticalSectionEx(section: GuestPtr<c_void>, spins: u32, flags: u32) -> u32 {
    imports::InitializeCriticalSectionEx(section, spins, flags)
}
