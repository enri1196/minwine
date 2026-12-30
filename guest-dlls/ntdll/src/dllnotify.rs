//! `LdrRegisterDllNotification` (D1277): the program's functions called when
//! a DLL comes and goes.
//!
//! The runtime's loader calls `minwine_dll_notification`: for the DLLs a load
//! brings, once all are mapped and bound, before the first `DllMain`; for
//! those an unload frees, after the last. Learn has the first notice "before
//! dynamic linking takes place".

use core::ffi::c_void;

use guest_common::field;
use guest_common::handle::HModule;
use nt_types::abi::{LdrDataTableEntry, UnicodeString};
use nt_types::{NtStatus, Ptr};

use crate::image::entry_for;
use crate::ptr::{FnPtr, GuestFn, GuestPtr};
use crate::resource::module_goes;
use crate::shared_list::SharedList;
use crate::{stubs, unloadtrace};

/// `LDR_DLL_LOADED_NOTIFICATION_DATA`, `LDR_DLL_UNLOADED_NOTIFICATION_DATA`.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct NotificationData {
    /// Reserved: 0.
    flags: u32,
    full_dll_name: GuestPtr<UnicodeString>,
    base_dll_name: GuestPtr<UnicodeString>,
    dll_base: HModule,
    size_of_image: u32,
}

/// `PLDR_DLL_NOTIFICATION_FUNCTION`
type Notify = extern "system" fn(reason: u32, data: GuestPtr<NotificationData>, context: GuestPtr<c_void>);

/// What `LdrRegisterDllNotification` gives, for `LdrUnregisterDllNotification`.
#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(transparent)]
pub struct NotifyCookie(Ptr); // raw-address: a cookie is a number

#[derive(Clone, Copy)]
struct Notified {
    function: GuestFn<Notify>,
    context: GuestPtr<c_void>,
}

/// `LDR_DLL_NOTIFICATION_REASON_UNLOADED`.
const UNLOADED: u32 = 2;

/// The loader lock, taken by this thread.
pub(crate) struct LoaderLock(usize);

impl LoaderLock {
    pub(crate) fn take() -> LoaderLock {
        let mut cookie = 0;
        stubs::LdrLockLoaderLock(0, GuestPtr::null(), GuestPtr::of(&mut cookie));
        LoaderLock(cookie)
    }
}

impl Drop for LoaderLock {
    fn drop(&mut self) {
        stubs::LdrUnlockLoaderLock(0, self.0);
    }
}

static NOTIFIED: SharedList<Notified> = SharedList::new();

/// `NTSTATUS LdrRegisterDllNotification(ULONG Flags,
/// PLDR_DLL_NOTIFICATION_FUNCTION NotificationFunction, PVOID Context, PVOID
/// *Cookie)`: `Flags` "must be zero" (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn LdrRegisterDllNotification(
    flags: u32,
    function: FnPtr<Notify>,
    context: GuestPtr<c_void>,
    cookie: GuestPtr<NotifyCookie>,
) -> NtStatus {
    let Some(function) = function.get().filter(|_| flags == 0 && !cookie.is_null()) else {
        return NtStatus::INVALID_PARAMETER;
    };
    let Some(added) = NOTIFIED.add(Notified { function, context }) else { return NtStatus::NO_MEMORY };
    // At a bad place the function stays registered (run A35).
    cookie.write(NotifyCookie(added as Ptr)); // raw-address: a cookie is a number
    NtStatus::SUCCESS
}

/// `NTSTATUS LdrUnregisterDllNotification(PVOID Cookie)`: a cookie not in use
/// is `STATUS_DLL_NOT_FOUND`. Under the loader lock, which the notices are
/// given under: no notice reaches the function once this has returned. A
/// function may end its own, for its thread has the lock.
#[unsafe(no_mangle)]
pub extern "system" fn LdrUnregisterDllNotification(cookie: NotifyCookie) -> NtStatus {
    let lock = LoaderLock::take();
    let taken = NOTIFIED.take(|c, _| c as Ptr == cookie.0); // raw-address: a cookie is a number
    drop(lock);
    if taken.is_some() { NtStatus::SUCCESS } else { NtStatus::DLL_NOT_FOUND }
}

/// `VOID minwine_dll_notification(PVOID DllBase, ULONG_PTR Reason, PVOID)`,
/// minwine's private export: tell every function that the DLL at `base` was
/// loaded (`reason` 1) or unloaded (2). It has `DllMain`'s three arguments,
/// so the runtime calls it as one, with the loader lock held. An unloaded one goes into
/// the unload trace, and its satellites go.
#[unsafe(no_mangle)]
pub extern "system" fn minwine_dll_notification(base: HModule, reason: u32, _reserved: GuestPtr<c_void>) {
    let start = crate::image::at::<u8>(base, 0);
    if reason == UNLOADED {
        unloadtrace::record(base);
        module_goes(base);
    }
    let mut at = 0;
    while let Some((cookie, n)) = NOTIFIED.after(at, |n| *n) {
        at = cookie;
        let Some(e) = entry_for(start) else { return };
        let mut data = NotificationData {
            flags: 0,
            full_dll_name: field!(e, LdrDataTableEntry.full_dll_name),
            base_dll_name: field!(e, LdrDataTableEntry.base_dll_name),
            dll_base: base,
            size_of_image: field!(e, LdrDataTableEntry.size_of_image).read(),
        };
        n.function.call((reason, GuestPtr::of(&mut data), n.context));
    }
}
