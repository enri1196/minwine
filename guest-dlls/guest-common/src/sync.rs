//! A spin lock for minwine's own state in the guest DLLs (D682 item 6, the
//! plan's §2.4): compare-and-swap on a busy word, yielding the processor
//! through the gate (`NtYieldExecution`) while another thread holds it.
//! It replaces the DLLs' hand-rolled busy words. Locks that are Windows
//! objects in guest memory (critical sections, SRW locks) keep their ABI
//! layout and are not this.
//!
//! Hold it only for short work on minwine's memory: never across a call
//! into the program, a wait, or a call that may take this lock again.

use core::cell::UnsafeCell;
use core::fmt;
use core::mem::size_of;
use core::ops::{Deref, DerefMut};
use core::sync::atomic::{AtomicU32, Ordering};

use nt_types::abi::RtlCriticalSection;
use nt_types::{RawCall, Sysno};

/// Give the processor away while another thread holds a lock.
fn yield_now() {
    let _ = crate::ptr::gate_call(&RawCall::new(Sysno::NtYieldExecution, &[]));
}

/// A `T` behind a spin lock.
pub struct SpinLock<T> {
    busy: AtomicU32,
    value: UnsafeCell<T>,
}

// SAFETY: the value is reached only through a `SpinGuard`, and at most one
// guard exists at a time (the busy word is taken with an acquiring
// compare-and-swap and released by the guard's drop), so moving `&T` and
// `&mut T` between threads needs only `T: Send`.
unsafe impl<T: Send> Sync for SpinLock<T> {}

impl<T> SpinLock<T> {
    pub const fn new(value: T) -> SpinLock<T> {
        SpinLock { busy: AtomicU32::new(0), value: UnsafeCell::new(value) }
    }

    /// Take the lock, yielding while another thread holds it.
    pub fn lock(&self) -> SpinGuard<'_, T> {
        while self.busy.compare_exchange_weak(0, 1, Ordering::Acquire, Ordering::Relaxed).is_err() {
            yield_now();
        }
        SpinGuard { lock: self }
    }

    /// Run `f` with the value, the lock held.
    pub fn with<R>(&self, f: impl FnOnce(&mut T) -> R) -> R {
        f(&mut self.lock())
    }
}

impl<T> fmt::Debug for SpinLock<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SpinLock")
    }
}

/// The held lock; dropping it releases the lock.
pub struct SpinGuard<'a, T> {
    lock: &'a SpinLock<T>,
}

impl<T> Deref for SpinGuard<'_, T> {
    type Target = T;
    fn deref(&self) -> &T {
        // SAFETY: this guard holds the busy word, so no other guard (and no
        // other view of the value) exists while the borrow lives.
        unsafe { &*self.lock.value.get() }
    }
}

impl<T> DerefMut for SpinGuard<'_, T> {
    fn deref_mut(&mut self) -> &mut T {
        // SAFETY: as for `deref`; `&mut self` makes this view the only one
        // from this guard.
        unsafe { &mut *self.lock.value.get() }
    }
}

impl<T> Drop for SpinGuard<'_, T> {
    fn drop(&mut self) {
        self.lock.busy.store(0, Ordering::Release);
    }
}

/// The busy word at `addr` in guest memory, held: the lock of an object
/// that lives where the guest reaches it (a key or hash object in the
/// caller's buffer, bcrypt's D593), so it cannot be a [`SpinLock`] that
/// owns its value. Taken as a `SpinLock` is (1 is held, 0 free); dropping
/// the guard releases it, on every path.
#[must_use = "the word is released when the guard drops"]
pub struct BusyWord {
    addr: u64,
}

impl BusyWord {
    /// Take the word at `addr`, yielding while another thread holds it.
    pub fn lock(addr: u64) -> BusyWord {
        while !crate::ptr::cas_u32(addr, 0, 1) {
            yield_now();
        }
        BusyWord { addr }
    }
}

impl fmt::Debug for BusyWord {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "BusyWord({:#x})", self.addr)
    }
}

impl Drop for BusyWord {
    fn drop(&mut self) {
        crate::ptr::store_u32(self.addr, 0);
    }
}

/// Room for an `RTL_CRITICAL_SECTION` ([`RtlCriticalSection`]) in a DLL's
/// static data: the CRTs' own locks (msvcrt's lock table, stream, list and
/// descriptor-table locks; msvcp140's `_Lockit`s; ucrtbase's stream, table,
/// exit and conio locks). It is zero until `RtlInitializeCriticalSection`,
/// and ntdll's `Rtl*CriticalSection` reach it only by its address; nothing
/// in Rust reads it. Its words are atomics because they change, under other
/// threads, behind the static's shared references.
#[repr(transparent)]
pub struct CriticalSectionStorage([CsWord; CS_WORDS]);

/// One pointer-sized word of the section: the x64 layout is 0x28 bytes at
/// 8-byte alignment, the i686 one 0x18 bytes at 4 (D1109).
type CsWord = AtomicWord;

const CS_WORDS: usize = size_of::<RtlCriticalSection>() / size_of::<CsWord>();
const _: () = assert!(size_of::<CriticalSectionStorage>() == size_of::<RtlCriticalSection>());
const _: () = assert!(align_of::<CriticalSectionStorage>() == align_of::<RtlCriticalSection>());

impl CriticalSectionStorage {
    pub const fn new() -> CriticalSectionStorage {
        CriticalSectionStorage([const { CsWord::new(0) }; CS_WORDS])
    }

    /// The section's address, to pass to `Rtl*CriticalSection`.
    pub fn addr(&self) -> u64 {
        self.0.as_ptr() as u64
    }
}

impl Default for CriticalSectionStorage {
    fn default() -> CriticalSectionStorage {
        CriticalSectionStorage::new()
    }
}

impl fmt::Debug for CriticalSectionStorage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "CriticalSectionStorage({:#x})", self.addr())
    }
}

#[cfg(target_pointer_width = "64")]
type AtomicWord = core::sync::atomic::AtomicU64;
#[cfg(target_pointer_width = "32")]
type AtomicWord = AtomicU32;

/// A pointer variable a program can reach by its address (`_environ`,
/// `_acmdln`): 8 bytes on x64, 4 on x86, read and written as a `u64` guest
/// address (D1132).
#[repr(transparent)]
#[derive(Debug, Default)]
pub struct AtomicPointer(AtomicWord);

impl AtomicPointer {
    pub const fn new(v: u64) -> AtomicPointer {
        AtomicPointer(AtomicWord::new(v as usize as nt_types::Ptr))
    }

    pub fn load(&self, order: Ordering) -> u64 {
        nt_types::wide(self.0.load(order))
    }

    pub fn store(&self, v: u64, order: Ordering) {
        self.0.store(nt_types::narrow(v), order);
    }

    pub fn swap(&self, v: u64, order: Ordering) -> u64 {
        nt_types::wide(self.0.swap(nt_types::narrow(v), order))
    }

    pub fn compare_exchange(&self, current: u64, new: u64, success: Ordering, failure: Ordering) -> Result<u64, u64> {
        self.0
            .compare_exchange(nt_types::narrow(current), nt_types::narrow(new), success, failure)
            .map(nt_types::wide)
            .map_err(nt_types::wide)
    }

    /// The variable's address.
    pub fn addr(&self) -> u64 {
        self.0.as_ptr() as u64
    }
}
