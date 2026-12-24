//! ntdll's reader/writer resources (D1165): the structure's critical
//! section and semaphores around the counting of [`rtl::rw_resource`].

use nt_types::status::NtStatus;
use nt_types::{Ptr, narrow, wide};
use rtl::field;
use rtl::mem::Memory;
use rtl::rw_resource::{self as resource, Acquired, Resource, Wake};

use crate::critsec::{
    RtlDeleteCriticalSection, RtlEnterCriticalSection, RtlInitializeCriticalSection, RtlLeaveCriticalSection,
};
use crate::except::RtlRaiseStatus;
use crate::mem::Guest;
use crate::stubs;
use crate::sync::thread_id;

/// `SEMAPHORE_ALL_ACCESS`.
const SEMAPHORE_ALL_ACCESS: u32 = 0x1F_0003;

type Res = Resource<Ptr>;

/// The two semaphores of the resource at `r`: shared, exclusive.
fn semaphores(r: u64) -> [rtl::mem::At<Ptr>; 2] {
    [field!(r, Res, shared_semaphore), field!(r, Res, exclusive_semaphore)]
}

/// Run `f` in the resource's critical section, which is its first field.
fn locked<R>(r: u64, f: impl FnOnce(&mut Guest) -> R) -> R {
    RtlEnterCriticalSection(narrow(r));
    let result = f(&mut Guest);
    RtlLeaveCriticalSection(narrow(r));
    result
}

fn wake(r: u64, wake: Wake) {
    for (at, count) in semaphores(r).into_iter().zip([wake.shared, wake.exclusive]) {
        if count != 0 {
            stubs::NtReleaseSemaphore(narrow(Guest.ptr(at)), count as i32, 0);
        }
    }
}

/// Wait for what `acquired` says; whether this thread has the resource.
/// Raises when the wait fails, as with a semaphore somebody closed.
fn finish(r: u64, acquired: Acquired) -> bool {
    let [shared, exclusive] = semaphores(r);
    let semaphore = match acquired {
        Acquired::Yes => return true,
        Acquired::No => return false,
        Acquired::WaitShared => shared,
        Acquired::WaitExclusive => exclusive,
    };
    // The wake counted this thread, so nothing but the semaphore ends it.
    loop {
        match NtStatus(stubs::NtWaitForSingleObject(narrow(Guest.ptr(semaphore)), 0, 0)) {
            NtStatus::SUCCESS => break,
            status if status.is_success() => {}
            status => RtlRaiseStatus(status.0),
        }
    }
    if acquired == Acquired::WaitExclusive {
        locked(r, |m| resource::own(m, r, thread_id()));
    }
    true
}

/// `VOID RtlInitializeResource(PRTL_RESOURCE Resource)`: raises without
/// the semaphores.
#[unsafe(no_mangle)]
pub extern "system" fn RtlInitializeResource(r: Ptr) {
    let at = wide(r);
    Guest.fill(at, size_of::<Res>() as u64, 0);
    RtlInitializeCriticalSection(r);
    for semaphore in semaphores(at) {
        let status = stubs::NtCreateSemaphore(narrow(semaphore.addr()), SEMAPHORE_ALL_ACCESS, 0, 0, i32::MAX);
        if !NtStatus(status).is_success() {
            RtlDeleteResource(r);
            RtlRaiseStatus(status);
        }
    }
}

/// `VOID RtlDeleteResource(PRTL_RESOURCE Resource)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlDeleteResource(r: Ptr) {
    let at = wide(r);
    RtlDeleteCriticalSection(r);
    for semaphore in semaphores(at) {
        let handle = Guest.ptr(semaphore);
        if handle != 0 {
            stubs::NtClose(narrow(handle));
        }
    }
    Guest.fill(at, size_of::<Res>() as u64, 0);
}

/// `BOOLEAN RtlAcquireResourceShared(PRTL_RESOURCE Resource, BOOLEAN Wait)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlAcquireResourceShared(r: Ptr, wait: u8) -> u8 {
    let r = wide(r);
    finish(r, locked(r, |m| resource::acquire_shared(m, r, thread_id(), wait != 0))).into()
}

/// `BOOLEAN RtlAcquireResourceExclusive(PRTL_RESOURCE Resource, BOOLEAN Wait)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlAcquireResourceExclusive(r: Ptr, wait: u8) -> u8 {
    let r = wide(r);
    finish(r, locked(r, |m| resource::acquire_exclusive(m, r, thread_id(), wait != 0))).into()
}

/// `VOID RtlReleaseResource(PRTL_RESOURCE Resource)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlReleaseResource(r: Ptr) {
    let r = wide(r);
    wake(r, locked(r, |m| resource::release(m, r)));
}

/// `VOID RtlConvertSharedToExclusive(PRTL_RESOURCE Resource)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlConvertSharedToExclusive(r: Ptr) {
    let r = wide(r);
    finish(r, locked(r, |m| resource::to_exclusive(m, r, thread_id())));
}

/// `VOID RtlConvertExclusiveToShared(PRTL_RESOURCE Resource)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlConvertExclusiveToShared(r: Ptr) {
    let r = wide(r);
    wake(r, locked(r, |m| resource::to_shared(m, r)));
}

/// `ULONG RtlDumpResource(PRTL_RESOURCE Resource)`: the threads that wait.
#[unsafe(no_mangle)]
pub extern "system" fn RtlDumpResource(r: Ptr) -> u32 {
    let r = wide(r);
    locked(r, |m| resource::waiting(m, r))
}
