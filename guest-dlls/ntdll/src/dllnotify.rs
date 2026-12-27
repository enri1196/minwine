//! `LdrRegisterDllNotification` (D1277): the program's functions called when
//! a DLL comes and goes.
//!
//! The runtime's loader calls `minwine_dll_notification`: for the DLLs a load
//! brings, once all are mapped and bound, before the first `DllMain`; for
//! those an unload frees, after the last. Learn has the first notice "before
//! dynamic linking takes place".

use guest_common::field;
use nt_types::abi::LdrDataTableEntry;
use nt_types::{NtStatus, Ptr, narrow, wide};

use crate::image::entry_for;
use crate::ptr::{addr_of, call3, write_ptr};
use crate::shared_list::SharedList;
use crate::{stubs, unloadtrace};

/// `LDR_DLL_LOADED_NOTIFICATION_DATA`, `LDR_DLL_UNLOADED_NOTIFICATION_DATA`.
#[repr(C)]
#[derive(Clone, Copy)]
struct NotificationData {
    /// Reserved: 0.
    flags: u32,
    full_dll_name: Ptr,
    base_dll_name: Ptr,
    dll_base: Ptr,
    size_of_image: u32,
}

#[derive(Clone, Copy)]
struct Notified {
    function: u64,
    context: u64,
}

/// `LDR_DLL_NOTIFICATION_REASON_UNLOADED`.
const UNLOADED: Ptr = 2;

/// The loader lock, taken by this thread.
pub(crate) struct LoaderLock(u64);

impl LoaderLock {
    pub(crate) fn take() -> LoaderLock {
        let mut cookie = 0u64;
        stubs::LdrLockLoaderLock(0, 0, narrow(addr_of(&mut cookie)));
        LoaderLock(cookie)
    }
}

impl Drop for LoaderLock {
    fn drop(&mut self) {
        stubs::LdrUnlockLoaderLock(0, narrow(self.0));
    }
}

static NOTIFIED: SharedList<Notified> = SharedList::new();

/// `NTSTATUS LdrRegisterDllNotification(ULONG Flags,
/// PLDR_DLL_NOTIFICATION_FUNCTION NotificationFunction, PVOID Context, PVOID
/// *Cookie)`: `Flags` "must be zero" (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn LdrRegisterDllNotification(flags: u32, function: Ptr, context: Ptr, cookie: Ptr) -> u32 {
    if flags != 0 || function == 0 || cookie == 0 {
        return NtStatus::INVALID_PARAMETER.to_raw();
    }
    match NOTIFIED.add(Notified { function: wide(function), context: wide(context) }) {
        Some(c) => {
            write_ptr(wide(cookie), c);
            NtStatus::SUCCESS.to_raw()
        }
        None => NtStatus::NO_MEMORY.to_raw(),
    }
}

/// `NTSTATUS LdrUnregisterDllNotification(PVOID Cookie)`: a cookie not in use
/// is `STATUS_DLL_NOT_FOUND`. Under the loader lock, which the notices are
/// given under: no notice reaches the function once this has returned. A
/// function may end its own, for its thread has the lock.
#[unsafe(no_mangle)]
pub extern "system" fn LdrUnregisterDllNotification(cookie: Ptr) -> u32 {
    let taken = {
        let _lock = LoaderLock::take();
        NOTIFIED.take(|c, _| c == wide(cookie))
    };
    match taken {
        Some(_) => NtStatus::SUCCESS.to_raw(),
        None => NtStatus::DLL_NOT_FOUND.to_raw(),
    }
}

/// `VOID minwine_dll_notification(PVOID DllBase, ULONG_PTR Reason, PVOID)`,
/// minwine's private export: tell every function that the DLL at `base` was
/// loaded (`reason` 1) or unloaded (2). It has `DllMain`'s three arguments,
/// so the runtime calls it as one. An unloaded one goes into the unload trace.
#[unsafe(no_mangle)]
pub extern "system" fn minwine_dll_notification(base: Ptr, reason: Ptr, _reserved: Ptr) {
    if reason == UNLOADED {
        unloadtrace::record(wide(base));
    }
    let mut at = 0;
    while let Some((cookie, n)) = NOTIFIED.after(at, |n| *n) {
        at = cookie;
        let Some(e) = entry_for(wide(base)) else { return };
        let mut data = NotificationData {
            flags: 0,
            full_dll_name: narrow(field!(e, LdrDataTableEntry.full_dll_name).addr()),
            base_dll_name: narrow(field!(e, LdrDataTableEntry.base_dll_name).addr()),
            dll_base: base,
            size_of_image: field!(e, LdrDataTableEntry.size_of_image).read(),
        };
        call3(n.function, wide(reason), addr_of(&mut data), n.context);
    }
}
