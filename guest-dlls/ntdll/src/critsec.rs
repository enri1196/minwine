//! Critical sections (`RTL_CRITICAL_SECTION`, plan M3).
//!
//! `LockCount` is -1 when free and counts acquisitions above that, as the
//! classic NT layout does; `OwningThread` holds the owner's thread id and
//! `RecursionCount` its recursion depth. A thread that finds the section
//! held by another (M6) spins up to `SpinCount` times on a multiprocessor
//! (a short default when it is 0, D108) before counting itself in `LockCount`,
//! then waits for a token: the low half of `LockSemaphore` counts the
//! wake-ups `Leave` hands out, one per waiter, and waiters sleep on it
//! with `RtlWaitOnAddress` ([`crate::sync`]), as NT's waiters sleep on the
//! semaphore. The high half counts the sleepers, so `Leave` skips the wake
//! when nobody sleeps (D108).
//!
//! The section is `nt_types::abi::RtlCriticalSection`; its words are only
//! ever read and written one by one, at the addresses its fields name, in
//! the order and with the atomic calls they had before (D688 rule 10).

use guest_common::field;
use nt_types::NtStatus;
use nt_types::abi::{Peb, RtlCriticalSection};

use crate::ptr::{self, GuestPtr, read_ptr, read_u32, write_ptr, write_u32};
use crate::sync;
use nt_types::{Ptr, SPtr};

/// `DebugInfo` of a section without debug information.
const NO_DEBUG_INFO: u64 = u64::MAX;
/// The flag bits of `SpinCount` (`RTL_CRITICAL_SECTION_ALL_FLAG_BITS`).
const SPIN_COUNT_MASK: u64 = 0x00FF_FFFF;
/// `LockSemaphore`: the low half counts the tokens `Leave` hands out, the
/// high half the waiters asleep on them (halves of 32 bits on x64, of 16 on
/// x86, where the word is 4 bytes: D1131).
const TOKEN: u64 = 1;
const SLEEPER_SHIFT: u32 = nt_types::pick(32, 16) as u32;
const SLEEPER: u64 = 1 << SLEEPER_SHIFT;
const TOKENS: u64 = SLEEPER - 1;
/// How long `Enter` spins on a held section whose `SpinCount` is 0 (D108).
const DEFAULT_SPINS: u64 = 256;

fn thread_id() -> u64 {
    sync::thread_id()
}

/// Does spinning make sense (more than one processor)?
fn multiprocessor() -> bool {
    field!(ptr::peb(), Peb.number_of_processors).read() > 1
}

/// Take ownership of a section whose `LockCount` the caller moved.
fn own(c: u64, me: u64) {
    write_ptr(owning_thread(c), me);
    write_u32(recursion_count(c), 1);
}

/// The section at `c`, in the program's memory and shared by its threads:
/// never a Rust reference (D688 rule 1). Each word is read and written by
/// the address its field names, with the same call as before.
fn section(c: u64) -> GuestPtr<RtlCriticalSection> {
    GuestPtr::new(c)
}

fn debug_info(c: u64) -> u64 {
    field!(section(c), RtlCriticalSection.debug_info).addr()
}

fn lock_count(c: u64) -> u64 {
    field!(section(c), RtlCriticalSection.lock_count).addr()
}

fn recursion_count(c: u64) -> u64 {
    field!(section(c), RtlCriticalSection.recursion_count).addr()
}

fn owning_thread(c: u64) -> u64 {
    field!(section(c), RtlCriticalSection.owning_thread).addr()
}

fn lock_semaphore(c: u64) -> u64 {
    field!(section(c), RtlCriticalSection.lock_semaphore).addr()
}

fn spin_count(c: u64) -> u64 {
    field!(section(c), RtlCriticalSection.spin_count).addr()
}

fn init(c: u64, spin: u64) -> u32 {
    write_ptr(debug_info(c), NO_DEBUG_INFO);
    write_u32(lock_count(c), -1i32 as u32);
    write_u32(recursion_count(c), 0);
    write_ptr(owning_thread(c), 0);
    write_ptr(lock_semaphore(c), 0);
    write_ptr(spin_count(c), spin & SPIN_COUNT_MASK);
    NtStatus::SUCCESS.to_raw()
}

/// `NTSTATUS RtlInitializeCriticalSection(PRTL_CRITICAL_SECTION CriticalSection)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlInitializeCriticalSection(c: Ptr) -> u32 {
    let c = nt_types::wide(c);
    init(c, 0)
}

/// `NTSTATUS RtlInitializeCriticalSectionAndSpinCount(PRTL_CRITICAL_SECTION CriticalSection,
/// ULONG SpinCount)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlInitializeCriticalSectionAndSpinCount(c: Ptr, spin: u32) -> u32 {
    let c = nt_types::wide(c);
    init(c, spin as u64)
}

/// `NTSTATUS RtlInitializeCriticalSectionEx(PRTL_CRITICAL_SECTION CriticalSection,
/// ULONG SpinCount, ULONG Flags)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlInitializeCriticalSectionEx(c: Ptr, spin: u32, _flags: u32) -> u32 {
    let c = nt_types::wide(c);
    init(c, spin as u64)
}

/// `NTSTATUS RtlDeleteCriticalSection(PRTL_CRITICAL_SECTION CriticalSection)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlDeleteCriticalSection(c: Ptr) -> u32 {
    let c = nt_types::wide(c);
    write_ptr(debug_info(c), 0);
    write_u32(lock_count(c), -1i32 as u32);
    write_u32(recursion_count(c), 0);
    write_ptr(owning_thread(c), 0);
    write_ptr(lock_semaphore(c), 0);
    NtStatus::SUCCESS.to_raw()
}

/// `NTSTATUS RtlEnterCriticalSection(PRTL_CRITICAL_SECTION CriticalSection)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlEnterCriticalSection(c: Ptr) -> u32 {
    let c = nt_types::wide(c);
    let me = thread_id();
    let lock = lock_count(c);
    if ptr::load_u32(lock) as i32 != -1 || !ptr::compare_exchange_i32(lock, -1, 0) {
        return enter_held(c, me);
    }
    own(c, me);
    NtStatus::SUCCESS.to_raw()
}

/// `Enter` on a section that was held: recursion, the spin, then the wait.
/// Out of line, so the free case stays short.
#[inline(never)]
fn enter_held(c: u64, me: u64) -> u32 {
    let lock = lock_count(c);
    if read_ptr(owning_thread(c)) != me && multiprocessor() {
        // Spin while not counted in, so a section freed meanwhile is taken
        // without a token (D108). Read before the exchange: polling with it
        // would steal the line from the owner.
        let spin = match read_ptr(spin_count(c)) & SPIN_COUNT_MASK {
            0 => DEFAULT_SPINS,
            n => n,
        };
        for _ in 0..spin {
            if ptr::load_u32(lock) as i32 == -1 && ptr::compare_exchange_i32(lock, -1, 0) {
                own(c, me);
                return NtStatus::SUCCESS.to_raw();
            }
            core::hint::spin_loop();
        }
    }
    if ptr::atomic_add_i32(lock, 1) != 0 {
        if read_ptr(owning_thread(c)) == me {
            write_u32(recursion_count(c), read_u32(recursion_count(c)) + 1);
            return NtStatus::SUCCESS.to_raw();
        }
        RtlpWaitForCriticalSection(nt_types::narrow(c));
    }
    own(c, me);
    NtStatus::SUCCESS.to_raw()
}

/// `NTSTATUS RtlpWaitForCriticalSection(PRTL_CRITICAL_SECTION CriticalSection)`: the slow
/// path of `Enter`, for a caller that counted itself in `LockCount`: wait for the token the
/// owner's `Leave` hands over.
#[unsafe(no_mangle)]
pub extern "system" fn RtlpWaitForCriticalSection(c: Ptr) -> u32 {
    let c = nt_types::wide(c);
    let sem = lock_semaphore(c);
    loop {
        let v = ptr::load_ptr(sem);
        if v & TOKENS != 0 {
            if ptr::cas_ptr(sem, v, v - TOKEN) {
                return NtStatus::SUCCESS.to_raw();
            }
            continue;
        }
        // At the process's exit its owner is gone (D1106).
        crate::exit::about_to_wait();
        // Count ourselves asleep in the same word the token arrives in, so
        // a `Leave` either sees us or we see its token (D108).
        // The wait is on the word's low 32 bits: the tokens alone on x64,
        // the whole word (with the sleepers as just counted) on x86.
        let seen = ptr::fetch_add_ptr(sem, SLEEPER).wrapping_add(SLEEPER);
        if seen & TOKENS == 0 {
            sync::wait_word(sem, seen as u32);
        }
        ptr::fetch_add_ptr(sem, SLEEPER.wrapping_neg());
    }
}

/// `VOID RtlpUnWaitCriticalSection(PRTL_CRITICAL_SECTION CriticalSection)`: hand one waiter
/// its token, and wake one if any is asleep.
#[unsafe(no_mangle)]
pub extern "system" fn RtlpUnWaitCriticalSection(c: Ptr) {
    let c = nt_types::wide(c);
    let sem = lock_semaphore(c);
    if ptr::fetch_add_ptr(sem, TOKEN) >> SLEEPER_SHIFT != 0 {
        sync::RtlWakeAddressSingle(nt_types::narrow(sem));
    }
}

/// `VOID RtlpNotOwnerCriticalSection(PRTL_CRITICAL_SECTION CriticalSection)`: a thread left a
/// section it does not own. Windows raises `STATUS_RESOURCE_NOT_OWNED`; without exceptions
/// (M7) the process ends with it.
#[unsafe(no_mangle)]
pub extern "system" fn RtlpNotOwnerCriticalSection(_c: Ptr) {
    let _c = nt_types::wide(_c);
    guest_common::rt::fail_fast(NtStatus::RESOURCE_NOT_OWNED);
}

/// `LOGICAL RtlTryEnterCriticalSection(PRTL_CRITICAL_SECTION CriticalSection)`: a full
/// `ULONG`, since kernel32's `TryEnterCriticalSection` (a `BOOL`) forwards here.
#[unsafe(no_mangle)]
pub extern "system" fn RtlTryEnterCriticalSection(c: Ptr) -> u32 {
    let c = nt_types::wide(c);
    let me = thread_id();
    if ptr::compare_exchange_i32(lock_count(c), -1, 0) {
        write_ptr(owning_thread(c), me);
        write_u32(recursion_count(c), 1);
        return 1;
    }
    if read_ptr(owning_thread(c)) == me {
        ptr::atomic_add_i32(lock_count(c), 1);
        write_u32(recursion_count(c), read_u32(recursion_count(c)) + 1);
        return 1;
    }
    // Free, but kept for a waiter: a token nobody has taken yet. The caller
    // takes it, and its own `Leave` hands out the next one. A waiter that
    // was ended while it slept (D1106) never takes its token, and without
    // this no try would ever succeed again.
    let v = ptr::load_u64(lock_semaphore(c));
    if v as u32 != 0 && ptr::cas_u64(lock_semaphore(c), v, v - TOKEN) {
        ptr::atomic_add_i32(lock_count(c), 1);
        own(c, me);
        return 1;
    }
    0
}

/// `NTSTATUS RtlLeaveCriticalSection(PRTL_CRITICAL_SECTION CriticalSection)`.
/// Leaving a section that is not held does nothing, as on Windows' free
/// builds.
#[unsafe(no_mangle)]
pub extern "system" fn RtlLeaveCriticalSection(c: Ptr) -> u32 {
    let c = nt_types::wide(c);
    let depth = read_u32(recursion_count(c)) as i32;
    if depth <= 0 {
        return NtStatus::SUCCESS.to_raw();
    }
    write_u32(recursion_count(c), (depth - 1) as u32);
    if depth > 1 {
        ptr::atomic_add_i32(lock_count(c), -1);
        return NtStatus::SUCCESS.to_raw();
    }
    write_ptr(owning_thread(c), 0);
    if ptr::atomic_add_i32(lock_count(c), -1) >= 0 {
        // Others counted themselves in: one of them goes next.
        RtlpUnWaitCriticalSection(nt_types::narrow(c));
    }
    NtStatus::SUCCESS.to_raw()
}

/// `LOGICAL RtlIsCriticalSectionLocked(PRTL_CRITICAL_SECTION CriticalSection)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlIsCriticalSectionLocked(c: Ptr) -> u32 {
    let c = nt_types::wide(c);
    (read_u32(recursion_count(c)) != 0) as u32
}

/// `LOGICAL RtlIsCriticalSectionLockedByThread(PRTL_CRITICAL_SECTION CriticalSection)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlIsCriticalSectionLockedByThread(c: Ptr) -> u32 {
    let c = nt_types::wide(c);
    (read_ptr(owning_thread(c)) == thread_id()) as u32
}

/// `ULONG RtlGetCriticalSectionRecursionCount(PRTL_CRITICAL_SECTION CriticalSection)`:
/// the depth if the caller holds it, else 0.
#[unsafe(no_mangle)]
pub extern "system" fn RtlGetCriticalSectionRecursionCount(c: Ptr) -> u32 {
    let c = nt_types::wide(c);
    if read_ptr(owning_thread(c)) == thread_id() { read_u32(recursion_count(c)) } else { 0 }
}

/// `ULONG RtlSetCriticalSectionSpinCount(PRTL_CRITICAL_SECTION CriticalSection, ULONG SpinCount)`:
/// returns the previous spin count.
#[unsafe(no_mangle)]
pub extern "system" fn RtlSetCriticalSectionSpinCount(c: Ptr, spin: u32) -> u32 {
    let c = nt_types::wide(c);
    let old = read_ptr(spin_count(c));
    write_ptr(spin_count(c), spin as u64 & SPIN_COUNT_MASK);
    old as u32
}

/// `HANDLE RtlQueryCriticalSectionOwner(HANDLE EventHandle, BOOLEAN
/// AcquireLock)`: the owner of the section whose event is `EventHandle`. NULL:
/// waiters sleep on an address here, so no event is a section's, and no list
/// of sections is kept to look in. Two arguments on Windows (run r1, D1330).
#[unsafe(no_mangle)]
pub extern "system" fn RtlQueryCriticalSectionOwner(_event: SPtr, _lock: u8) -> u64 {
    0
}

/// `FLG_CRITSEC_EVENT_CREATION`.
const FLG_CRITSEC_EVENT_CREATION: u32 = 0x1000_0000;

/// `PPEB RtlEnableEarlyCriticalSectionEventCreation(VOID)`: sets the flag in
/// `PEB.NtGlobalFlag` (phnt). It says when a section's event is made, and a
/// section has none here.
#[unsafe(no_mangle)]
pub extern "system" fn RtlEnableEarlyCriticalSectionEventCreation() -> u64 {
    let flags = field!(ptr::peb(), Peb.nt_global_flag);
    flags.write(flags.read() | FLG_CRITSEC_EVENT_CREATION);
    ptr::peb().addr()
}
