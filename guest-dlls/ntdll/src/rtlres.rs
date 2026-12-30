//! ntdll's reader/writer resources (D1275): the structure's critical
//! section and semaphores around the counting of [`rtl::rw_resource`].

use guest_common::field;
use guest_common::handle::Handle;
use nt_types::abi::RtlCriticalSection;
use nt_types::{NtStatus, Ptr};
use rtl::rw_resource::{self as resource, Acquired, Resource, Wake};

use crate::critsec::{Entered, RtlDeleteCriticalSection, RtlInitializeCriticalSection};
use crate::except::RtlRaiseStatus;
use crate::mem::Guest;
use crate::ptr::{GuestPtr, GuestSlice};
use crate::stubs;
use crate::sync::thread_id;

/// `SEMAPHORE_ALL_ACCESS`.
const SEMAPHORE_ALL_ACCESS: u32 = 0x1F_0003;

/// The program's `RTL_RESOURCE`.
type RtlResource = Resource<Ptr>; // raw-address: this width's layout
type ResourcePtr = GuestPtr<RtlResource>;

const _: () = assert!(size_of::<rtl::rw_resource::CriticalSection<Ptr>>() == size_of::<RtlCriticalSection>()); // raw-address: this width's layout

fn section(r: ResourcePtr) -> GuestPtr<RtlCriticalSection> {
    field!(r, RtlResource.critical_section).cast()
}

/// The two semaphores of `r`: shared, exclusive.
fn semaphores(r: ResourcePtr) -> [GuestPtr<Handle>; 2] {
    [field!(r, RtlResource.shared_semaphore).cast(), field!(r, RtlResource.exclusive_semaphore).cast()]
}

/// Run `f` in `r`'s critical section.
fn locked<R>(r: ResourcePtr, f: impl FnOnce(&mut Guest, u64) -> R) -> R {
    let _entered = Entered::new(section(r));
    f(&mut Guest, r.addr()) // raw-address: `rtl` has numbers
}

fn wake(r: ResourcePtr, wake: Wake) {
    for (semaphore, count) in semaphores(r).into_iter().zip([wake.shared, wake.exclusive]) {
        if count != 0 {
            stubs::NtReleaseSemaphore(semaphore.read(), count as i32, GuestPtr::null());
        }
    }
}

/// Wait for what `acquired` says; whether this thread has the resource.
/// Raises when the wait fails, as with a semaphore somebody closed.
fn finish(r: ResourcePtr, acquired: Acquired) -> bool {
    let [shared, exclusive] = semaphores(r);
    let semaphore = match acquired {
        Acquired::Yes => return true,
        Acquired::No => return false,
        Acquired::WaitShared => shared,
        Acquired::WaitExclusive => exclusive,
    };
    // The wake counted this thread, so nothing but the semaphore ends it.
    loop {
        match stubs::NtWaitForSingleObject(semaphore.read(), 0, GuestPtr::null()) {
            NtStatus::SUCCESS => break,
            status if status.is_success() => {}
            status => RtlRaiseStatus(status),
        }
    }
    if acquired == Acquired::WaitExclusive {
        locked(r, |m, at| resource::own(m, at, thread_id()));
    }
    true
}

fn clear(r: ResourcePtr) {
    GuestSlice::new(r.cast::<u8>(), size_of::<Resource<Ptr>>()).fill(0); // raw-address: this width's layout
}

/// `VOID RtlInitializeResource(PRTL_RESOURCE Resource)`: raises without
/// the semaphores.
#[unsafe(no_mangle)]
pub extern "system" fn RtlInitializeResource(r: ResourcePtr) {
    clear(r);
    RtlInitializeCriticalSection(section(r));
    for semaphore in semaphores(r) {
        let status = stubs::NtCreateSemaphore(semaphore, SEMAPHORE_ALL_ACCESS, GuestPtr::null(), 0, i32::MAX);
        if !status.is_success() {
            RtlDeleteResource(r);
            RtlRaiseStatus(status);
        }
    }
}

/// `VOID RtlDeleteResource(PRTL_RESOURCE Resource)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlDeleteResource(r: ResourcePtr) {
    RtlDeleteCriticalSection(section(r));
    for semaphore in semaphores(r) {
        let handle = semaphore.read();
        if !handle.is_null() {
            stubs::NtClose(handle);
        }
    }
    clear(r);
}

/// `BOOLEAN RtlAcquireResourceShared(PRTL_RESOURCE Resource, BOOLEAN Wait)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlAcquireResourceShared(r: ResourcePtr, wait: u8) -> u8 {
    finish(r, locked(r, |m, at| resource::acquire_shared(m, at, thread_id(), wait != 0))).into()
}

/// `BOOLEAN RtlAcquireResourceExclusive(PRTL_RESOURCE Resource, BOOLEAN Wait)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlAcquireResourceExclusive(r: ResourcePtr, wait: u8) -> u8 {
    finish(r, locked(r, |m, at| resource::acquire_exclusive(m, at, thread_id(), wait != 0))).into()
}

/// `VOID RtlReleaseResource(PRTL_RESOURCE Resource)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlReleaseResource(r: ResourcePtr) {
    wake(r, locked(r, resource::release));
}

/// `VOID RtlConvertSharedToExclusive(PRTL_RESOURCE Resource)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlConvertSharedToExclusive(r: ResourcePtr) {
    finish(r, locked(r, |m, at| resource::to_exclusive(m, at, thread_id())));
}

/// `VOID RtlConvertExclusiveToShared(PRTL_RESOURCE Resource)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlConvertExclusiveToShared(r: ResourcePtr) {
    wake(r, locked(r, resource::to_shared));
}

/// `ULONG RtlDumpResource(PRTL_RESOURCE Resource)`: the threads that wait.
#[unsafe(no_mangle)]
pub extern "system" fn RtlDumpResource(r: ResourcePtr) -> u32 {
    locked(r, |m, at| resource::waiting(m, at))
}
