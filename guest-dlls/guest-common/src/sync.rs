//! A spin lock for minwine's own state in the guest DLLs (D682 item 6, the
//! plan's §2.4): compare-and-swap on a busy word, yielding the processor
//! through the gate (`NtYieldExecution`) while another thread holds it.
//! It replaces the DLLs' hand-rolled busy words. Locks that are Windows
//! objects in guest memory (critical sections, SRW locks) keep their ABI
//! layout and are not this: the lock of an object the program holds, with
//! the fields it protects, is a [`GuestMutex`] (D1331).
//!
//! Hold a spin lock only for short work on minwine's memory: never across a call
//! into the program, a wait, or a call that may take this lock again. The
//! thread that holds it is not suspended or ended by another one before it
//! lets go (D1106).

use core::cell::UnsafeCell;
use core::fmt;
use core::marker::PhantomData;
use core::mem::{offset_of, size_of};
use core::ops::{Deref, DerefMut};
use core::sync::atomic::{AtomicU32, Ordering};

use nt_types::abi::{RtlCriticalSection, TebBlock};
use nt_types::{RawCall, Sysno};

use crate::ptr::{GuestPtr, GuestSlice, Pod, teb_read_u32, teb_write_u32};

// ------------------------------------------------------------ stops (D1106)

const NO_STOP: usize = offset_of!(TebBlock, no_stop);
const NO_KILL: usize = offset_of!(TebBlock, no_kill);
const STOP_PENDING: usize = offset_of!(TebBlock, stop_pending);

/// Until [`no_stop_leave`], another thread neither suspends nor ends the
/// calling one (D1106): for code that holds one of minwine's own spin locks,
/// which other threads would wait for in vain. It nests. The host's signal
/// handler reads the count on this very thread.
#[inline]
pub fn no_stop_enter() {
    teb_write_u32(NO_STOP, teb_read_u32(NO_STOP) + 1);
}

/// The end of [`no_stop_enter`]: a stop that came meanwhile happens here.
#[inline]
pub fn no_stop_leave() {
    let n = teb_read_u32(NO_STOP) - 1;
    teb_write_u32(NO_STOP, n);
    if n == 0 && stop_pending() {
        stop_now();
    }
}

/// Until [`no_kill_leave`], another thread does not end the calling one,
/// which still has something to hand over. It must get there soon once
/// [`stop_pending`] says so; alert waits return at once then. A mark, not a
/// count: the host takes it off a thread it sends somewhere else, which may
/// come back into the marked code later (D1218). Nothing may break if the
/// thread ends there after all.
#[inline]
pub fn no_kill_enter() {
    teb_write_u32(NO_KILL, 1);
}

/// The end of [`no_kill_enter`]. A thread that is to end ends here.
#[inline]
pub fn no_kill_leave() {
    teb_write_u32(NO_KILL, 0);
    if stop_pending() {
        stop_now();
    }
}

/// A stop of the calling thread was put off. Outside [`no_stop_enter`] it is
/// one that ends the thread.
#[inline]
pub fn stop_pending() -> bool {
    teb_read_u32(STOP_PENDING) != 0
}

/// Enter the gate, where the thread stops.
#[cold]
fn stop_now() {
    teb_write_u32(STOP_PENDING, 0);
    yield_now();
}

/// [`no_stop_enter`] and [`no_stop_leave`] as a guard.
#[derive(Debug)]
#[must_use = "stops are allowed again when the guard drops"]
pub struct NoStop(());

impl NoStop {
    #[allow(clippy::new_without_default)] // taking it is an act
    pub fn new() -> NoStop {
        no_stop_enter();
        NoStop(())
    }
}

impl Drop for NoStop {
    fn drop(&mut self) {
        no_stop_leave();
    }
}

// ------------------------------------------------------------ spin locks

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
        no_stop_enter();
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
        no_stop_leave();
    }
}

/// The busy word at `addr` in guest memory, held: the lock of an object
/// that lives where the guest reaches it (a key or hash object in the
/// caller's buffer, bcrypt's D593), so it cannot be a [`SpinLock`] that
/// owns its value. Taken as a `SpinLock` is (1 is held, 0 free); dropping
/// the guard releases it, on every path.
#[must_use = "the word is released when the guard drops"]
pub struct BusyWord {
    word: GuestPtr<u32>,
}

impl BusyWord {
    /// Take `word`, yielding while another thread holds it.
    pub fn lock(word: GuestPtr<u32>) -> BusyWord {
        no_stop_enter();
        while !word.compare_exchange(0, 1) {
            yield_now();
        }
        BusyWord { word }
    }

    /// Take `word`, yielding while another thread holds it; `None` once
    /// `there` says that its object is gone, whose memory may hold anything
    /// by then. `there` is asked again when the word is held.
    pub fn lock_while(word: GuestPtr<u32>, there: impl Fn() -> bool) -> Option<BusyWord> {
        while there() {
            no_stop_enter();
            if word.compare_exchange(0, 1) {
                let held = BusyWord { word };
                return there().then_some(held);
            }
            no_stop_leave();
            yield_now();
        }
        None
    }
}

impl fmt::Debug for BusyWord {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "BusyWord({:#x})", self.word.addr())
    }
}

impl Drop for BusyWord {
    fn drop(&mut self) {
        self.word.store(0);
        no_stop_leave();
    }
}

// ------------------------------------------------------------ mutexes in guest objects (D1331)

/// One kind of Windows lock, through the functions that one DLL imports for
/// it: a critical section ([`SectionImports`]) or an SRW lock
/// ([`SrwImports`]). The functions take the lock's address.
pub trait Lock: 'static {
    /// Its room in an object, the same in both widths.
    type Room: Copy;
    /// Take the lock for this thread alone.
    fn enter(lock: u64);
    fn leave(lock: u64);
}

/// ntdll's critical section functions, as one DLL imports them:
/// [`guest_mutex!`](crate::guest_mutex) names them. The thread that holds a
/// section may take it again.
pub trait SectionImports: Lock<Room = SectionRoom> {
    fn initialize(section: u64);
    fn delete(section: u64);
}

/// ntdll's SRW lock functions, as one DLL imports them:
/// [`srw_locks!`](crate::srw_locks) names them. Zero is an SRW lock that
/// nobody holds, so it is neither made nor ended. A thread that takes one it
/// already holds waits for ever (D1335).
pub trait SrwImports: Lock<Room = u64> {
    fn enter_shared(lock: u64);
    fn leave_shared(lock: u64);
}

/// Room for a critical section: 40 bytes in both widths (a 32-bit one uses
/// the first 24), so an object's size does not depend on it.
pub type SectionRoom = [u64; 5];
const _: () = assert!(size_of::<RtlCriticalSection>() <= size_of::<SectionRoom>());

/// The fields `T` of an object the program holds that change under a lock,
/// with that lock: a critical section (D1331) or an SRW lock (D1335), as `I`
/// says. It is a field of the object's struct. `T` is private here, so [`field!`](crate::field) cannot name it:
/// the way to it is `lock`, whose [`GuestMutexGuard`]
/// [`locked_field!`](crate::locked_field) takes.
///
/// The object's other fields need no lock, and their comments say why: set
/// before the program has the object, or changed by one atomic operation.
#[repr(C)]
pub struct GuestMutex<T, I: Lock> {
    room: I::Room,
    value: T,
    imports: PhantomData<I>,
}

impl<T, I: Lock> GuestPtr<GuestMutex<T, I>> {
    fn room(self) -> u64 {
        self.project(offset_of!(GuestMutex<T, I>, room), |m| m.room).addr()
    }

    /// Take the lock, waiting while another thread holds it. The thread that
    /// holds a critical section may take it again; the guards are then of the
    /// same fields.
    pub fn lock(self) -> GuestMutexGuard<T, I> {
        I::enter(self.room());
        GuestMutexGuard { mutex: self, thread: PhantomData }
    }
}

impl<T, I: SectionImports> GuestPtr<GuestMutex<T, I>> {
    /// Make the lock, once, before anything locks it. The fields keep the
    /// bytes they have.
    pub fn init(self) {
        I::initialize(self.room());
    }

    /// Take the lock for the program, which holds it after this call returns
    /// (`IMFAttributes::LockStore`).
    pub fn lock_for_program(self) {
        core::mem::forget(self.lock());
    }

    /// Let go of the lock once, where the program asks to: the end of
    /// [`lock_for_program`](Self::lock_for_program), which only the program
    /// can match with its start.
    pub fn unlock_for_program(self) {
        I::leave(self.room());
    }

    /// End the lock, once nothing can take it any more.
    pub fn delete(self) {
        I::delete(self.room());
    }
}

/// A held [`GuestMutex`]. Dropping it lets go of the lock, on every path;
/// `let _ = m.lock()` does so at once. It stays on its thread, which owns
/// the lock.
#[must_use = "the lock is released when the guard drops"]
pub struct GuestMutexGuard<T, I: Lock> {
    mutex: GuestPtr<GuestMutex<T, I>>,
    /// Not `Send`.
    thread: PhantomData<*const ()>,
}

impl<T, I: Lock> GuestMutexGuard<T, I> {
    /// The locked fields.
    pub fn fields(&self) -> LockedPtr<'_, T> {
        let value = self.mutex.project(offset_of!(GuestMutex<T, I>, value), |m| m.value);
        LockedPtr { ptr: value, guard: PhantomData }
    }

    /// The field at `offset`: [`locked_field!`](crate::locked_field)'s.
    pub fn project<F>(&self, offset: usize, field: fn(T) -> F) -> LockedPtr<'_, F> {
        self.fields().project(offset, field)
    }
}

/// A [`GuestPtr`] to locked fields, which borrows the guard: using it after
/// the lock is released does not compile. It is no reference to `T`, which
/// the program can write at any time (D688 rule 1), so it reads and writes
/// copies as `GuestPtr` does.
pub struct LockedPtr<'a, T> {
    ptr: GuestPtr<T>,
    guard: PhantomData<&'a ()>,
}

impl<T> Clone for LockedPtr<'_, T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T> Copy for LockedPtr<'_, T> {}

impl<T> fmt::Debug for LockedPtr<'_, T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "LockedPtr({:#x})", self.ptr.addr())
    }
}

impl<'a, T> LockedPtr<'a, T> {
    /// `ptr`, whose fields `guard` locks: for a guard of a DLL's own, over a
    /// [`BusyWord`] (D1341).
    pub fn new<G>(ptr: GuestPtr<T>, guard: &'a G) -> LockedPtr<'a, T> {
        let _ = guard;
        LockedPtr { ptr, guard: PhantomData }
    }

    /// The field at `offset`: [`locked_field!`](crate::locked_field)'s.
    pub fn project<F>(self, offset: usize, field: fn(T) -> F) -> LockedPtr<'a, F> {
        LockedPtr { ptr: self.ptr.project(offset, field), guard: PhantomData }
    }
}

impl<'a, T, const N: usize> LockedPtr<'a, [T; N]> {
    /// Element `i`; one past the array panics.
    pub fn element(self, i: usize) -> LockedPtr<'a, T> {
        assert!(i < N, "guest mutex: element out of range");
        LockedPtr { ptr: self.ptr.cast::<T>().add(i), guard: PhantomData }
    }
}

impl<T: Pod, const N: usize> LockedPtr<'_, [T; N]> {
    /// The array's first `dst.len()` elements; more than it has panics.
    pub fn read_first(self, dst: &mut [T]) {
        assert!(dst.len() <= N, "guest mutex: more than the array");
        GuestSlice::new(self.ptr.cast(), dst.len()).read_into(dst);
    }

    /// `src` over the array's first elements; more than it has panics.
    pub fn write_first(self, src: &[T]) {
        assert!(src.len() <= N, "guest mutex: more than the array");
        GuestSlice::new(self.ptr.cast(), src.len()).copy_from(src);
    }
}

impl<T: Pod> LockedPtr<'_, T> {
    pub fn read(self) -> T {
        self.ptr.read()
    }

    pub fn write(self, v: T) {
        self.ptr.write(v);
    }
}

/// [`field!`](crate::field) for the fields of a
/// [`GuestMutex`](crate::sync::GuestMutex): `locked_field!(state, State.len)`,
/// `state` the guard, or a [`LockedPtr`](crate::sync::LockedPtr) to a struct
/// inside.
#[macro_export]
macro_rules! locked_field {
    // One expression, no block: a guard made inside it lives to the end of
    // the caller's statement.
    ($p:expr, $s:ident . $f:ident) => {
        $p.project(core::mem::offset_of!($s, $f), |s: $s| s.$f)
    };
}

impl<T, I: Lock> fmt::Debug for GuestMutexGuard<T, I> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "GuestMutexGuard({:#x})", self.mutex.addr())
    }
}

impl<T, I: Lock> Drop for GuestMutexGuard<T, I> {
    fn drop(&mut self) {
        I::leave(self.mutex.room());
    }
}

/// This DLL's [`GuestMutex`](crate::sync::GuestMutex) and its guard, over the
/// critical section functions its `imports.rs` declares:
/// `guest_mutex!(RtlInitializeCriticalSection, RtlEnterCriticalSection,
/// RtlLeaveCriticalSection, RtlDeleteCriticalSection);`
#[macro_export]
macro_rules! guest_mutex {
    ($initialize:path, $enter:path, $leave:path, $delete:path) => {
        /// This DLL's critical section imports (D1331).
        #[derive(Clone, Copy, Debug)]
        pub struct Sections;

        impl $crate::sync::Lock for Sections {
            type Room = $crate::sync::SectionRoom;
            fn enter(section: u64) {
                let _ = $enter(section);
            }
            fn leave(section: u64) {
                let _ = $leave(section);
            }
        }

        impl $crate::sync::SectionImports for Sections {
            fn initialize(section: u64) {
                let _ = $initialize(section);
            }
            fn delete(section: u64) {
                let _ = $delete(section);
            }
        }

        pub type GuestMutex<T> = $crate::sync::GuestMutex<T, Sections>;
        pub type GuestMutexGuard<T> = $crate::sync::GuestMutexGuard<T, Sections>;
    };
}

// ------------------------------------------------------------ the DLL's own data (D1335)

/// A `T` of the DLL's own behind an SRW lock, as std's `RwLock`: any number of
/// threads read it at once, or one changes it. The program never has its
/// address, so the guards give references. It is for a `static` whose lock is
/// held across a wait or a call into the program, which a [`SpinLock`] must
/// not be.
///
/// A thread that holds it either way and asks to change it waits for ever.
pub struct RwLock<T, I> {
    /// The SRW lock: a pointer-sized word, 0 when free.
    lock: AtomicPointer,
    value: UnsafeCell<T>,
    imports: PhantomData<fn() -> I>,
}

// SAFETY: the value is reached only through the guards. A `WriteGuard` holds
// the lock alone, and `ReadGuard`s only exist together with other
// `ReadGuard`s, so `&mut T` moves between threads one at a time (`T: Send`)
// and `&T` is shared (`T: Sync`).
unsafe impl<T: Send + Sync, I> Sync for RwLock<T, I> {}

impl<T, I> RwLock<T, I> {
    pub const fn new(value: T) -> RwLock<T, I> {
        RwLock { lock: AtomicPointer::new(0), value: UnsafeCell::new(value), imports: PhantomData }
    }
}

impl<T, I: SrwImports> RwLock<T, I> {
    /// Take the lock to read, waiting while a thread changes the value.
    pub fn read(&self) -> ReadGuard<'_, T, I> {
        I::enter_shared(self.lock.addr());
        ReadGuard { lock: self, thread: PhantomData }
    }

    /// Take the lock to change the value, waiting while any other thread has
    /// it.
    pub fn write(&self) -> WriteGuard<'_, T, I> {
        I::enter(self.lock.addr());
        WriteGuard { lock: self, thread: PhantomData }
    }
}

impl<T, I> fmt::Debug for RwLock<T, I> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("RwLock")
    }
}

/// An [`RwLock`] held to read; dropping it lets go.
#[must_use = "the lock is released when the guard drops"]
pub struct ReadGuard<'a, T, I: SrwImports> {
    lock: &'a RwLock<T, I>,
    /// Not `Send`.
    thread: PhantomData<*const ()>,
}

impl<T, I: SrwImports> Deref for ReadGuard<'_, T, I> {
    type Target = T;
    fn deref(&self) -> &T {
        // SAFETY: this guard holds the lock shared, so no `WriteGuard`, the
        // only way to a `&mut T`, exists while the borrow lives.
        unsafe { &*self.lock.value.get() }
    }
}

impl<T, I: SrwImports> Drop for ReadGuard<'_, T, I> {
    fn drop(&mut self) {
        I::leave_shared(self.lock.lock.addr());
    }
}

impl<T, I: SrwImports> fmt::Debug for ReadGuard<'_, T, I> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ReadGuard")
    }
}

/// An [`RwLock`] held to change its value; dropping it lets go.
#[must_use = "the lock is released when the guard drops"]
pub struct WriteGuard<'a, T, I: SrwImports> {
    lock: &'a RwLock<T, I>,
    /// Not `Send`.
    thread: PhantomData<*const ()>,
}

impl<T, I: SrwImports> Deref for WriteGuard<'_, T, I> {
    type Target = T;
    fn deref(&self) -> &T {
        // SAFETY: this guard holds the lock alone, so no other guard exists
        // while the borrow lives.
        unsafe { &*self.lock.value.get() }
    }
}

impl<T, I: SrwImports> DerefMut for WriteGuard<'_, T, I> {
    fn deref_mut(&mut self) -> &mut T {
        // SAFETY: as for `deref`; `&mut self` makes this view the only one
        // from this guard.
        unsafe { &mut *self.lock.value.get() }
    }
}

impl<T, I: SrwImports> Drop for WriteGuard<'_, T, I> {
    fn drop(&mut self) {
        I::leave(self.lock.lock.addr());
    }
}

impl<T, I: SrwImports> fmt::Debug for WriteGuard<'_, T, I> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("WriteGuard")
    }
}

/// This DLL's SRW locks, over the functions its `imports.rs` declares:
/// [`GuestMutex`](crate::sync::GuestMutex) for the fields of an object the
/// program holds, and [`RwLock`](crate::sync::RwLock) for the DLL's own data.
/// `srw_locks!(RtlAcquireSRWLockExclusive, RtlReleaseSRWLockExclusive,
/// RtlAcquireSRWLockShared, RtlReleaseSRWLockShared);`
#[macro_export]
macro_rules! srw_locks {
    ($enter:path, $leave:path, $enter_shared:path, $leave_shared:path) => {
        /// This DLL's SRW lock imports (D1335).
        #[derive(Clone, Copy, Debug)]
        pub struct SrwLocks;

        impl $crate::sync::Lock for SrwLocks {
            type Room = u64;
            fn enter(lock: u64) {
                let _ = $enter(lock);
            }
            fn leave(lock: u64) {
                let _ = $leave(lock);
            }
        }

        impl $crate::sync::SrwImports for SrwLocks {
            fn enter_shared(lock: u64) {
                let _ = $enter_shared(lock);
            }
            fn leave_shared(lock: u64) {
                let _ = $leave_shared(lock);
            }
        }

        pub type GuestMutex<T> = $crate::sync::GuestMutex<T, SrwLocks>;
        pub type GuestMutexGuard<T> = $crate::sync::GuestMutexGuard<T, SrwLocks>;
        pub type RwLock<T> = $crate::sync::RwLock<T, SrwLocks>;
    };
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
/// 8-byte alignment, the i686 one 0x18 bytes at 4 (D1127).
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
/// address (D1150).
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
