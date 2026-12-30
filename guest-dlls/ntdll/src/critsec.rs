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
//! The section is `nt_types::abi::RtlCriticalSection`, in the program's memory
//! and shared by its threads: never a Rust reference (D688 rule 1). Its words
//! are only ever read and written one by one, in the order and with the atomic
//! calls they had before (D688 rule 10).

use guest_common::field;
use guest_common::handle::Handle;
use nt_types::abi::{Peb, RtlCriticalSection};
use nt_types::{NtStatus, Ptr};

use crate::except::RtlRaiseStatus;
use crate::ptr::{self, GuestPtr};
use crate::sync;

/// A pointer-sized field of a section that is a count, flags or a thread's id.
type Word = Ptr; // raw-address: no field that a pointer is in

/// `DebugInfo` of a section without debug information.
const NO_DEBUG_INFO: Word = Word::MAX;
/// The count in `SpinCount`; the bits above are flags.
const SPIN_COUNT: Word = SPINS as Word;
const SPINS: u32 = 0x00FF_FFFF;
/// `RTL_CRITICAL_SECTION_FLAG_NO_DEBUG_INFO`, `_DYNAMIC_SPIN`, `_STATIC_INIT`,
/// `_RESOURCE_TYPE`, `_FORCE_DEBUG_INFO`: what
/// `RtlInitializeCriticalSectionEx` takes.
const FLAG_NO_DEBUG_INFO: u32 = 0x0100_0000;
const FLAG_DYNAMIC_SPIN: u32 = 0x0200_0000;
const FLAG_STATIC_INIT: u32 = 0x0400_0000;
const FLAG_RESOURCE_TYPE: u32 = 0x0800_0000;
const FLAG_FORCE_DEBUG_INFO: u32 = 0x1000_0000;
const FLAGS: u32 =
    FLAG_NO_DEBUG_INFO | FLAG_DYNAMIC_SPIN | FLAG_STATIC_INIT | FLAG_RESOURCE_TYPE | FLAG_FORCE_DEBUG_INFO;
/// `SpinCount` of a section made without one: 2000, left to the system (native
/// run A13).
const SYSTEM_SPINS: Word = 2000 | FLAG_DYNAMIC_SPIN as Word;
/// How long `Enter` spins on a section with [`SYSTEM_SPINS`] or none (D108).
const DEFAULT_SPINS: Word = 256;
/// `LockSemaphore`: the low half counts the tokens `Leave` hands out, the
/// high half the waiters asleep on them (halves of 32 bits on x64, of 16 on
/// x86, where the word is 4 bytes: D1131).
const TOKEN: Word = 1;
const SLEEPER_SHIFT: u32 = nt_types::pick(32, 16) as u32;
const SLEEPER: Word = 1 << SLEEPER_SHIFT;
const TOKENS: Word = SLEEPER - 1;

/// Does spinning make sense (more than one processor)?
fn multiprocessor() -> bool {
    field!(ptr::peb(), Peb.number_of_processors).read() > 1
}

/// A program's section, by its words.
type SectionPtr = GuestPtr<RtlCriticalSection>;

fn lock_count(c: SectionPtr) -> GuestPtr<i32> {
    field!(c, RtlCriticalSection.lock_count)
}

fn recursion_count(c: SectionPtr) -> GuestPtr<i32> {
    field!(c, RtlCriticalSection.recursion_count)
}

/// The owner's thread id, 0 for none.
fn owning_thread(c: SectionPtr) -> GuestPtr<Word> {
    field!(c, RtlCriticalSection.owning_thread).cast()
}

fn lock_semaphore(c: SectionPtr) -> GuestPtr<Word> {
    field!(c, RtlCriticalSection.lock_semaphore).cast()
}

fn spin_count(c: SectionPtr) -> GuestPtr<Word> {
    field!(c, RtlCriticalSection.spin_count)
}

/// The thread that holds `c`, 0 for none.
pub(crate) fn owner(c: SectionPtr) -> u64 {
    nt_types::wide(owning_thread(c).load_relaxed()) // raw-address: a thread id
}

fn is_mine(c: SectionPtr) -> bool {
    owner(c) == sync::thread_id()
}

/// Take ownership of a section whose `LockCount` the caller moved.
fn own(c: SectionPtr) {
    owning_thread(c).store_relaxed(nt_types::narrow(sync::thread_id()));
    recursion_count(c).write(1);
}

/// The owner takes the section once more, `LockCount` moved already.
fn own_again(c: SectionPtr) {
    recursion_count(c).write(recursion_count(c).read() + 1);
}

fn reset(c: SectionPtr, debug_info: Word, spin: Word) -> NtStatus {
    field!(c, RtlCriticalSection.debug_info).write(debug_info);
    lock_count(c).write(-1);
    recursion_count(c).write(0);
    owning_thread(c).write(0);
    lock_semaphore(c).write(0);
    spin_count(c).write(spin);
    NtStatus::SUCCESS
}

fn spins(count: u32) -> Word {
    match count as Word & SPIN_COUNT {
        0 => SYSTEM_SPINS,
        n => n,
    }
}

/// `NTSTATUS RtlInitializeCriticalSection(PRTL_CRITICAL_SECTION CriticalSection)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlInitializeCriticalSection(c: SectionPtr) -> NtStatus {
    reset(c, NO_DEBUG_INFO, SYSTEM_SPINS)
}

/// `NTSTATUS RtlInitializeCriticalSectionAndSpinCount(PRTL_CRITICAL_SECTION CriticalSection,
/// ULONG SpinCount)`: what is above 24 bits, once flags, does nothing (native
/// run A14).
#[unsafe(no_mangle)]
pub extern "system" fn RtlInitializeCriticalSectionAndSpinCount(c: SectionPtr, spin: u32) -> NtStatus {
    reset(c, NO_DEBUG_INFO, spins(spin))
}

/// `NTSTATUS RtlInitializeCriticalSectionEx(PRTL_CRITICAL_SECTION CriticalSection,
/// ULONG SpinCount, ULONG Flags)`, whose answers are those of native run A13. A
/// section has no debug information here, not even with
/// `RTL_CRITICAL_SECTION_FLAG_FORCE_DEBUG_INFO`.
#[unsafe(no_mangle)]
pub extern "system" fn RtlInitializeCriticalSectionEx(c: SectionPtr, spin: u32, flags: u32) -> NtStatus {
    if flags & !(FLAGS | SPINS) != 0 {
        return NtStatus::INVALID_PARAMETER_3;
    }
    if spin as Word & !SPIN_COUNT != 0 {
        return NtStatus::INVALID_PARAMETER_2;
    }
    if flags & FLAG_STATIC_INIT != 0 {
        // The program has filled it in.
        return NtStatus::SUCCESS;
    }
    let kept = flags & (FLAG_NO_DEBUG_INFO | FLAG_DYNAMIC_SPIN | FLAG_RESOURCE_TYPE);
    reset(c, NO_DEBUG_INFO, spins(spin) | kept as Word)
}

/// `NTSTATUS RtlDeleteCriticalSection(PRTL_CRITICAL_SECTION CriticalSection)`.
/// `LockCount` says that the section is free, where Windows leaves 0 (native
/// run A14), at which a thread that enters it later would wait for ever.
#[unsafe(no_mangle)]
pub extern "system" fn RtlDeleteCriticalSection(c: SectionPtr) -> NtStatus {
    reset(c, 0, 0)
}

/// `NTSTATUS RtlEnterCriticalSection(PRTL_CRITICAL_SECTION CriticalSection)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlEnterCriticalSection(c: SectionPtr) -> NtStatus {
    let lock = lock_count(c);
    if lock.load() != -1 || !lock.compare_exchange(-1, 0) {
        return enter_held(c);
    }
    own(c);
    NtStatus::SUCCESS
}

/// `Enter` on a section that was held: recursion, the spin, then the wait.
/// Out of line, so the free case stays short.
#[inline(never)]
fn enter_held(c: SectionPtr) -> NtStatus {
    let lock = lock_count(c);
    if !is_mine(c) && multiprocessor() {
        // Spin while not counted in, so a section freed meanwhile is taken
        // without a token (D108). Read before the exchange: polling with it
        // would steal the line from the owner.
        let spin = match spin_count(c).read() {
            SYSTEM_SPINS => DEFAULT_SPINS,
            n if n & SPIN_COUNT == 0 => DEFAULT_SPINS,
            n => n & SPIN_COUNT,
        };
        for _ in 0..spin {
            if lock.load() == -1 && lock.compare_exchange(-1, 0) {
                own(c);
                return NtStatus::SUCCESS;
            }
            core::hint::spin_loop();
        }
    }
    if lock.add_fetch(1) != 0 {
        if is_mine(c) {
            own_again(c);
            return NtStatus::SUCCESS;
        }
        RtlpWaitForCriticalSection(c);
    }
    own(c);
    NtStatus::SUCCESS
}

/// `NTSTATUS RtlpWaitForCriticalSection(PRTL_CRITICAL_SECTION CriticalSection)`: the slow
/// path of `Enter`, for a caller that counted itself in `LockCount`: wait for the token the
/// owner's `Leave` hands over.
#[unsafe(no_mangle)]
pub extern "system" fn RtlpWaitForCriticalSection(c: SectionPtr) -> NtStatus {
    let sem = lock_semaphore(c);
    loop {
        if take_token(c) {
            return NtStatus::SUCCESS;
        }
        // At the process's exit its owner is gone (D1106).
        crate::exit::about_to_wait();
        // Count ourselves asleep in the same word the token arrives in, so
        // a `Leave` either sees us or we see its token (D108).
        // The wait is on the word's low 32 bits: the tokens alone on x64,
        // the whole word (with the sleepers as just counted) on x86.
        let seen = sem.fetch_add(SLEEPER).wrapping_add(SLEEPER);
        if seen & TOKENS == 0 {
            sync::wait_changed(sem.cast::<u32>(), nt_types::wide(seen) as u32); // raw-address: the word counts, it is no handle
        }
        sem.fetch_sub(SLEEPER);
    }
}

/// Take a token that `Leave` has handed out, if there is one.
fn take_token(c: SectionPtr) -> bool {
    let sem = lock_semaphore(c);
    loop {
        let v = sem.load();
        if v & TOKENS == 0 {
            return false;
        }
        if sem.compare_exchange(v, v - TOKEN) {
            return true;
        }
    }
}

/// `VOID RtlpUnWaitCriticalSection(PRTL_CRITICAL_SECTION CriticalSection)`: hand one waiter
/// its token, and wake one if any is asleep.
#[unsafe(no_mangle)]
pub extern "system" fn RtlpUnWaitCriticalSection(c: SectionPtr) {
    let sem = lock_semaphore(c);
    if sem.fetch_add(TOKEN) >> SLEEPER_SHIFT != 0 {
        sync::wake_word(sem);
    }
}

/// `VOID RtlpNotOwnerCriticalSection(PRTL_CRITICAL_SECTION CriticalSection)`: a thread left a
/// section it does not own.
#[unsafe(no_mangle)]
pub extern "system" fn RtlpNotOwnerCriticalSection(_c: SectionPtr) {
    RtlRaiseStatus(NtStatus::RESOURCE_NOT_OWNED);
}

/// `LOGICAL RtlTryEnterCriticalSection(PRTL_CRITICAL_SECTION CriticalSection)`: a full
/// `ULONG`, since kernel32's `TryEnterCriticalSection` (a `BOOL`) forwards here.
#[unsafe(no_mangle)]
pub extern "system" fn RtlTryEnterCriticalSection(c: SectionPtr) -> u32 {
    let lock = lock_count(c);
    if lock.compare_exchange(-1, 0) {
        own(c);
        return 1;
    }
    if is_mine(c) {
        lock.add_fetch(1);
        own_again(c);
        return 1;
    }
    // Free, but kept for a waiter: a token nobody has taken yet. The caller
    // takes it, and its own `Leave` hands out the next one. A waiter that
    // was ended while it slept (D1106) never takes its token, and without
    // this no try would ever succeed again.
    if take_token(c) {
        lock.add_fetch(1);
        own(c);
        return 1;
    }
    0
}

/// `NTSTATUS RtlLeaveCriticalSection(PRTL_CRITICAL_SECTION CriticalSection)`.
/// Leaving a section that is not held does nothing. Windows raises nothing
/// either, but counts the recursion down to -1 (native run A13).
#[unsafe(no_mangle)]
pub extern "system" fn RtlLeaveCriticalSection(c: SectionPtr) -> NtStatus {
    let depth = recursion_count(c).read();
    if depth <= 0 {
        return NtStatus::SUCCESS;
    }
    recursion_count(c).write(depth - 1);
    if depth > 1 {
        lock_count(c).add_fetch(-1);
        return NtStatus::SUCCESS;
    }
    owning_thread(c).store_relaxed(0);
    if lock_count(c).add_fetch(-1) >= 0 {
        // Others counted themselves in: one of them goes next.
        RtlpUnWaitCriticalSection(c);
    }
    NtStatus::SUCCESS
}

/// A critical section that this thread holds until the value drops.
#[must_use = "the section is left when the guard drops"]
pub(crate) struct Entered(SectionPtr);

impl Entered {
    pub(crate) fn new(c: SectionPtr) -> Entered {
        RtlEnterCriticalSection(c);
        Entered(c)
    }
}

impl Drop for Entered {
    fn drop(&mut self) {
        RtlLeaveCriticalSection(self.0);
    }
}

/// `LOGICAL RtlIsCriticalSectionLocked(PRTL_CRITICAL_SECTION CriticalSection)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlIsCriticalSectionLocked(c: SectionPtr) -> u32 {
    (recursion_count(c).read() != 0).into()
}

/// `LOGICAL RtlIsCriticalSectionLockedByThread(PRTL_CRITICAL_SECTION CriticalSection)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlIsCriticalSectionLockedByThread(c: SectionPtr) -> u32 {
    is_mine(c).into()
}

/// `ULONG RtlGetCriticalSectionRecursionCount(PRTL_CRITICAL_SECTION CriticalSection)`:
/// the depth if the caller holds it, else 0.
#[unsafe(no_mangle)]
pub extern "system" fn RtlGetCriticalSectionRecursionCount(c: SectionPtr) -> u32 {
    if is_mine(c) { recursion_count(c).read() as u32 } else { 0 }
}

/// `ULONG RtlSetCriticalSectionSpinCount(PRTL_CRITICAL_SECTION CriticalSection, ULONG SpinCount)`:
/// returns the previous spin count. The section's flags stay (native run A13).
#[unsafe(no_mangle)]
pub extern "system" fn RtlSetCriticalSectionSpinCount(c: SectionPtr, spin: u32) -> u32 {
    let old = spin_count(c).read();
    spin_count(c).write(old & !SPIN_COUNT | spin as Word & SPIN_COUNT);
    nt_types::wide(old & SPIN_COUNT) as u32 // raw-address: a spin count and flags
}

/// `HANDLE RtlQueryCriticalSectionOwner(HANDLE EventHandle, BOOLEAN
/// AcquireLock)`: the owner of the section whose event is `EventHandle`. NULL:
/// waiters sleep on an address here, so no event is a section's, and no list
/// of sections is kept to look in. Two arguments on Windows (run r1, D1400).
#[unsafe(no_mangle)]
pub extern "system" fn RtlQueryCriticalSectionOwner(_event: Handle, _lock: u8) -> Handle {
    Handle::NULL
}

/// `FLG_CRITSEC_EVENT_CREATION`.
const FLG_CRITSEC_EVENT_CREATION: u32 = 0x1000_0000;

/// `PPEB RtlEnableEarlyCriticalSectionEventCreation(VOID)`: sets the flag in
/// `PEB.NtGlobalFlag` (phnt). It says when a section's event is made, and a
/// section has none here.
#[unsafe(no_mangle)]
pub extern "system" fn RtlEnableEarlyCriticalSectionEventCreation() -> GuestPtr<Peb> {
    let flags = field!(ptr::peb(), Peb.nt_global_flag);
    flags.write(flags.read() | FLG_CRITSEC_EVENT_CREATION);
    ptr::peb()
}
