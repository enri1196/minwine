//! Critical sections (`RTL_CRITICAL_SECTION`, plan M3).
//!
//! `LockCount` is -1 when free and counts acquisitions above that, as the
//! classic NT layout does; `OwningThread` holds the owner's thread id and
//! `RecursionCount` its recursion depth. With one thread (until M6) the
//! section can only be held by the caller, so a contended `Enter` means the
//! section was corrupted or copied: it terminates the process instead of
//! waiting forever. M6 adds waiting on `NtWaitForAlertByThreadId`.

use nt_types::NtStatus;
use nt_types::layout::{critical_section as cs, teb};

use crate::ptr::{self, read_u32, read_u64, write_u32, write_u64};

/// `DebugInfo` of a section without debug information.
const NO_DEBUG_INFO: u64 = u64::MAX;
/// The flag bits of `SpinCount` (`RTL_CRITICAL_SECTION_ALL_FLAG_BITS`).
const SPIN_COUNT_MASK: u64 = 0x00FF_FFFF;

fn thread_id() -> u64 {
    ptr::read_u64(ptr::teb() + teb::CLIENT_ID_THREAD as u64)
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
    if ptr::atomic_add_i32(field(c, cs::LOCK_COUNT), 1) != 0 {
        if read_u64(field(c, cs::OWNING_THREAD)) == me {
            write_u32(field(c, cs::RECURSION_COUNT), read_u32(field(c, cs::RECURSION_COUNT)) + 1);
            return NtStatus::SUCCESS.to_raw();
        }
        // Held by another thread, which cannot exist before M6.
        guest_common::rt::fail_fast(NtStatus::NOT_IMPLEMENTED);
    }
    write_u64(field(c, cs::OWNING_THREAD), me);
    write_u32(field(c, cs::RECURSION_COUNT), 1);
    NtStatus::SUCCESS.to_raw()
}

/// `BOOLEAN RtlTryEnterCriticalSection(PRTL_CRITICAL_SECTION CriticalSection)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlTryEnterCriticalSection(c: u64) -> u8 {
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
/// Leaving a section that is not held does nothing.
#[unsafe(no_mangle)]
pub extern "system" fn RtlLeaveCriticalSection(c: u64) -> u32 {
    let depth = read_u32(field(c, cs::RECURSION_COUNT)) as i32;
    if depth <= 0 {
        return NtStatus::SUCCESS.to_raw();
    }
    write_u32(field(c, cs::RECURSION_COUNT), (depth - 1) as u32);
    if depth == 1 {
        write_u64(field(c, cs::OWNING_THREAD), 0);
    }
    ptr::atomic_add_i32(field(c, cs::LOCK_COUNT), -1);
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
