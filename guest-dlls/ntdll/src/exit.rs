//! An exit always ends (D1106): `RtlExitUserProcess` against locks whose
//! owner another thread ended or suspended.
//!
//! The locks an exit takes, the loader lock, the PEB lock and the process
//! heap's, are tried again and again rather than waited for; a free one is
//! taken at the first try, as before. Between two tries the owner is looked
//! at. One that has ended, or stays suspended for [`PATIENCE`] tries, will
//! not release the lock: the exit then ends the other threads and the
//! process without the DLLs' detach calls, which could need what the lock
//! protects. Skipping them for a suspended owner is minwine's choice.
//!
//! Once the other threads have ended, a critical section or heap lock that
//! is held by none of the caller's is held for good: waiting for it ends the
//! process with the exit's code, as Windows does since Vista (Raymond Chen,
//! The Old New Thing, 2010-01-22; not a documented contract).

use core::sync::atomic::{AtomicU64, Ordering};

use guest_common::field;
use nt_types::abi::{ClientId, ObjectAttributes, Peb, RtlCriticalSection};
use nt_types::sync::thread as th;
use nt_types::{Handle, NtStatus};

use crate::ptr::{GuestPtr, addr_of, peb};
use crate::{critsec, heap, stubs};

/// Tries, about a millisecond apart, before an owner that is suspended, or
/// that no one can name, counts as gone.
const PATIENCE: u32 = 100;
/// Tries that only yield, before those a millisecond apart.
const YIELDS: u32 = 32;
/// `LDR_LOCK_LOADER_LOCK_FLAG_TRY_ONLY`, and the disposition of a lock that
/// was taken.
const TRY_ONLY: u32 = 2;
const ACQUIRED: u32 = 1;

/// The exit's code with bit 32 set, once every other thread has ended.
static ALONE: AtomicU64 = AtomicU64::new(0);

/// The other threads have ended; the exit goes on with `status`.
pub(crate) fn others_ended(status: u32) {
    ALONE.store(u64::from(status) | 1 << 32, Ordering::Relaxed);
}

/// Is an exit going on whose thread is the only one left?
pub(crate) fn alone() -> bool {
    ALONE.load(Ordering::Relaxed) != 0
}

/// The caller is about to wait for a lock another thread holds. During an
/// exit no other thread is left to release it: the process ends. The call
/// that ends it stays out of line: inside the wait loop of a critical
/// section it cost contended sections a third more time (D1106).
#[inline]
pub(crate) fn about_to_wait() {
    if ALONE.load(Ordering::Relaxed) != 0 {
        end_process();
    }
}

#[cold]
#[inline(never)]
fn end_process() {
    stubs::NtTerminateProcess(nt_types::narrow(Handle::CURRENT_PROCESS.0), ALONE.load(Ordering::Relaxed) as u32);
}

/// What became of a lock's owner.
enum Owner {
    Ended,
    Suspended,
    Runs,
}

fn owner_state(tid: u64) -> Owner {
    let mut h = 0u64;
    let mut oa = ObjectAttributes::new(0, 0);
    let mut cid = ClientId { unique_process: 0, unique_thread: nt_types::narrow(tid) };
    let s = stubs::NtOpenThread(
        nt_types::narrow(addr_of(&mut h)),
        th::QUERY_LIMITED_INFORMATION,
        nt_types::narrow(addr_of(&mut oa)),
        nt_types::narrow(addr_of(&mut cid)),
    );
    if s == NtStatus::INVALID_CID.to_raw() {
        return Owner::Ended;
    }
    let ask = |class: u32| {
        let mut v = 0u32;
        stubs::NtQueryInformationThread(nt_types::narrow(h), class, nt_types::narrow(addr_of(&mut v)), 4, 0);
        v != 0
    };
    let state = if ask(th::IS_TERMINATED) {
        Owner::Ended
    } else if ask(th::SUSPEND_COUNT) {
        Owner::Suspended
    } else {
        Owner::Runs
    };
    stubs::NtClose(nt_types::narrow(h));
    state
}

/// Take a lock with `attempt`; `owner` is the thread that holds it, 0 for none.
/// False if it will never be free.
fn take(attempt: impl Fn() -> bool, owner: impl Fn() -> u64) -> bool {
    let (mut tries, mut stuck) = (0u32, 0u32);
    while !attempt() {
        let holder = owner();
        // A lock taken or handed over at this moment has no owner yet; one
        // whose new owner was ended just then never gets one.
        let state = if holder == 0 { Owner::Suspended } else { owner_state(holder) };
        match state {
            // It may have released the lock before it ended.
            Owner::Ended if owner() == holder => return false,
            Owner::Suspended if stuck >= PATIENCE => return false,
            Owner::Suspended => stuck += u32::from(tries >= YIELDS),
            _ => stuck = 0,
        }
        if tries < YIELDS {
            tries += 1;
            stubs::NtYieldExecution();
        } else {
            let mut ms = -10_000i64;
            stubs::NtDelayExecution(0, nt_types::narrow(addr_of(&mut ms)));
        }
    }
    true
}

fn section_owner(section: u64) -> u64 {
    nt_types::wide(field!(GuestPtr::<RtlCriticalSection>::new(section), RtlCriticalSection.owning_thread).read())
}

/// Take the loader lock, the PEB lock and the process heap's lock, in this
/// order. False if one of them will never be free.
pub(crate) fn take_locks() -> bool {
    let loader = || {
        let (mut cookie, mut disposition) = (0u64, 0u32);
        let s = stubs::LdrLockLoaderLock(
            TRY_ONLY,
            nt_types::narrow(addr_of(&mut disposition)),
            nt_types::narrow(addr_of(&mut cookie)),
        );
        s != 0 || disposition == ACQUIRED
    };
    // The section the guest sees names the owner (D791).
    let loader_owner = || match field!(peb(), Peb.loader_lock).read() {
        0 => 0,
        section => section_owner(nt_types::wide(section)),
    };
    let peb_lock = field!(peb(), Peb.fast_peb_lock).read();
    take(loader, loader_owner)
        && (peb_lock == 0
            || take(|| critsec::RtlTryEnterCriticalSection(peb_lock) != 0, || section_owner(nt_types::wide(peb_lock))))
        && take(heap::try_lock_process_heap, heap::process_heap_owner)
}
