//! Critical sections (`RTL_CRITICAL_SECTION`, plan M3).
//!
//! `LockCount` is -1 when free and counts acquisitions above that, as the
//! classic NT layout does; `OwningThread` holds the owner's thread id and
//! `RecursionCount` its recursion depth. A thread that finds the section
//! held by another (M6) spins up to `SpinCount` times on a multiprocessor,
//! then waits for a token: the low half of `LockSemaphore` counts the
//! wake-ups `Leave` hands out, one per waiter, and waiters sleep on it
//! with `RtlWaitOnAddress` ([`crate::sync`]), as NT's waiters sleep on the
//! semaphore.

use nt_types::NtStatus;
use nt_types::layout::{critical_section as cs, peb};

use crate::ptr::{self, read_u32, read_u64, write_u32, write_u64};
use crate::sync;

/// `DebugInfo` of a section without debug information.
const NO_DEBUG_INFO: u64 = u64::MAX;
/// The flag bits of `SpinCount` (`RTL_CRITICAL_SECTION_ALL_FLAG_BITS`).
const SPIN_COUNT_MASK: u64 = 0x00FF_FFFF;

fn thread_id() -> u64 {
    sync::thread_id()
}

/// Does spinning make sense (more than one processor)?
fn multiprocessor() -> bool {
    ptr::read_u32(crate::peb() + peb::NUMBER_OF_PROCESSORS as u64) > 1
}

/// Take ownership of a section whose `LockCount` the caller moved.
fn own(c: u64, me: u64) {
    write_u64(field(c, cs::OWNING_THREAD), me);
    write_u32(field(c, cs::RECURSION_COUNT), 1);
}

fn field(c: u64, off: usize) -> u64 {
    c + off as u64
}

fn init(c: u64, spin: u64) -> u32 {
    write_u64(field(c, cs::DEBUG_INFO), NO_DEBUG_INFO);
    write_u32(field(c, cs::LOCK_COUNT), -1i32 as u32);
    write_u32(field(c, cs::RECURSION_COUNT), 0);
    write_u64(field(c, cs::OWNING_THREAD), 0);
    write_u64(field(c, cs::LOCK_SEMAPHORE), 0);
    write_u64(field(c, cs::SPIN_COUNT), spin & SPIN_COUNT_MASK);
    NtStatus::SUCCESS.to_raw()
}

/// `NTSTATUS RtlInitializeCriticalSection(PRTL_CRITICAL_SECTION CriticalSection)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlInitializeCriticalSection(c: u64) -> u32 {
    init(c, 0)
}

/// `NTSTATUS RtlInitializeCriticalSectionAndSpinCount(PRTL_CRITICAL_SECTION CriticalSection,
/// ULONG SpinCount)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlInitializeCriticalSectionAndSpinCount(c: u64, spin: u32) -> u32 {
    init(c, spin as u64)
}

/// `NTSTATUS RtlInitializeCriticalSectionEx(PRTL_CRITICAL_SECTION CriticalSection,
/// ULONG SpinCount, ULONG Flags)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlInitializeCriticalSectionEx(c: u64, spin: u32, _flags: u32) -> u32 {
    init(c, spin as u64)
}

/// `NTSTATUS RtlDeleteCriticalSection(PRTL_CRITICAL_SECTION CriticalSection)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlDeleteCriticalSection(c: u64) -> u32 {
    write_u64(field(c, cs::DEBUG_INFO), 0);
    write_u32(field(c, cs::LOCK_COUNT), -1i32 as u32);
    write_u32(field(c, cs::RECURSION_COUNT), 0);
    write_u64(field(c, cs::OWNING_THREAD), 0);
    write_u64(field(c, cs::LOCK_SEMAPHORE), 0);
    NtStatus::SUCCESS.to_raw()
}

/// `NTSTATUS RtlEnterCriticalSection(PRTL_CRITICAL_SECTION CriticalSection)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlEnterCriticalSection(c: u64) -> u32 {
    let me = thread_id();
    let spin = read_u64(field(c, cs::SPIN_COUNT)) & SPIN_COUNT_MASK;
    if spin != 0 && read_u64(field(c, cs::OWNING_THREAD)) != me && multiprocessor() {
        for _ in 0..spin {
            if ptr::compare_exchange_i32(field(c, cs::LOCK_COUNT), -1, 0) {
                own(c, me);
                return NtStatus::SUCCESS.to_raw();
            }
            core::hint::spin_loop();
        }
    }
    if ptr::atomic_add_i32(field(c, cs::LOCK_COUNT), 1) != 0 {
        if read_u64(field(c, cs::OWNING_THREAD)) == me {
            write_u32(field(c, cs::RECURSION_COUNT), read_u32(field(c, cs::RECURSION_COUNT)) + 1);
            return NtStatus::SUCCESS.to_raw();
        }
        RtlpWaitForCriticalSection(c);
    }
    own(c, me);
    NtStatus::SUCCESS.to_raw()
}

/// `NTSTATUS RtlpWaitForCriticalSection(PRTL_CRITICAL_SECTION CriticalSection)`: the slow
/// path of `Enter`, for a caller that counted itself in `LockCount`: wait for the token the
/// owner's `Leave` hands over.
#[unsafe(no_mangle)]
pub extern "system" fn RtlpWaitForCriticalSection(c: u64) -> u32 {
    let tokens = field(c, cs::LOCK_SEMAPHORE);
    loop {
        let t = ptr::load_u32(tokens);
        if t != 0 {
            if ptr::cas_u32(tokens, t, t - 1) {
                return NtStatus::SUCCESS.to_raw();
            }
            continue;
        }
        sync::wait_word(tokens, 0);
    }
}

/// `VOID RtlpUnWaitCriticalSection(PRTL_CRITICAL_SECTION CriticalSection)`: hand one waiter
/// its token.
#[unsafe(no_mangle)]
pub extern "system" fn RtlpUnWaitCriticalSection(c: u64) {
    let tokens = field(c, cs::LOCK_SEMAPHORE);
    ptr::fetch_add_u32(tokens, 1);
    sync::RtlWakeAddressSingle(tokens);
}

/// `VOID RtlpNotOwnerCriticalSection(PRTL_CRITICAL_SECTION CriticalSection)`: a thread left a
/// section it does not own. Windows raises `STATUS_RESOURCE_NOT_OWNED`; without exceptions
/// (M7) the process ends with it.
#[unsafe(no_mangle)]
pub extern "system" fn RtlpNotOwnerCriticalSection(_c: u64) {
    guest_common::rt::fail_fast(NtStatus::RESOURCE_NOT_OWNED);
}

/// `LOGICAL RtlTryEnterCriticalSection(PRTL_CRITICAL_SECTION CriticalSection)`: a full
/// `ULONG`, since kernel32's `TryEnterCriticalSection` (a `BOOL`) forwards here.
#[unsafe(no_mangle)]
pub extern "system" fn RtlTryEnterCriticalSection(c: u64) -> u32 {
    let me = thread_id();
    if ptr::compare_exchange_i32(field(c, cs::LOCK_COUNT), -1, 0) {
        write_u64(field(c, cs::OWNING_THREAD), me);
        write_u32(field(c, cs::RECURSION_COUNT), 1);
        return 1;
    }
    if read_u64(field(c, cs::OWNING_THREAD)) == me {
        ptr::atomic_add_i32(field(c, cs::LOCK_COUNT), 1);
        write_u32(field(c, cs::RECURSION_COUNT), read_u32(field(c, cs::RECURSION_COUNT)) + 1);
        return 1;
    }
    0
}

/// `NTSTATUS RtlLeaveCriticalSection(PRTL_CRITICAL_SECTION CriticalSection)`.
/// Leaving a section that is not held does nothing, as on Windows' free
/// builds.
#[unsafe(no_mangle)]
pub extern "system" fn RtlLeaveCriticalSection(c: u64) -> u32 {
    let depth = read_u32(field(c, cs::RECURSION_COUNT)) as i32;
    if depth <= 0 {
        return NtStatus::SUCCESS.to_raw();
    }
    write_u32(field(c, cs::RECURSION_COUNT), (depth - 1) as u32);
    if depth > 1 {
        ptr::atomic_add_i32(field(c, cs::LOCK_COUNT), -1);
        return NtStatus::SUCCESS.to_raw();
    }
    write_u64(field(c, cs::OWNING_THREAD), 0);
    if ptr::atomic_add_i32(field(c, cs::LOCK_COUNT), -1) >= 0 {
        // Others counted themselves in: one of them goes next.
        RtlpUnWaitCriticalSection(c);
    }
    NtStatus::SUCCESS.to_raw()
}

/// `LOGICAL RtlIsCriticalSectionLocked(PRTL_CRITICAL_SECTION CriticalSection)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlIsCriticalSectionLocked(c: u64) -> u32 {
    (read_u32(field(c, cs::RECURSION_COUNT)) != 0) as u32
}

/// `LOGICAL RtlIsCriticalSectionLockedByThread(PRTL_CRITICAL_SECTION CriticalSection)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlIsCriticalSectionLockedByThread(c: u64) -> u32 {
    (read_u64(field(c, cs::OWNING_THREAD)) == thread_id()) as u32
}

/// `ULONG RtlGetCriticalSectionRecursionCount(PRTL_CRITICAL_SECTION CriticalSection)`:
/// the depth if the caller holds it, else 0.
#[unsafe(no_mangle)]
pub extern "system" fn RtlGetCriticalSectionRecursionCount(c: u64) -> u32 {
    if read_u64(field(c, cs::OWNING_THREAD)) == thread_id() { read_u32(field(c, cs::RECURSION_COUNT)) } else { 0 }
}

/// `ULONG RtlSetCriticalSectionSpinCount(PRTL_CRITICAL_SECTION CriticalSection, ULONG SpinCount)`:
/// returns the previous spin count.
#[unsafe(no_mangle)]
pub extern "system" fn RtlSetCriticalSectionSpinCount(c: u64, spin: u32) -> u32 {
    let old = read_u64(field(c, cs::SPIN_COUNT));
    write_u64(field(c, cs::SPIN_COUNT), spin as u64 & SPIN_COUNT_MASK);
    old as u32
}
