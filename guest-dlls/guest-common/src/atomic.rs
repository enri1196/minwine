//! Words of guest memory that several threads use at once (D1337): `load`,
//! `store` and `fetch_add` on the [`GuestPtr`] to one, as std's atomics have
//! them, sequentially consistent. The word keeps its type, so the client in
//! an object is loaded as a `GuestPtr<IAudioClient>`.
//!
//! They are for an object that the program holds, whose fields a DLL's
//! threads share: no Rust reference to it may exist (D688 rule 1), so its
//! fields cannot be std's atomics. A field that is written once, before
//! another thread has the object, needs no more than `read` and `write`.

use core::fmt;
use core::marker::PhantomData;
use core::sync::atomic::AtomicI32;

use crate::handle::Handle;
use crate::ptr::{self, FnPtr, GuestPtr, Pod};
use crate::sync::AtomicPointer;

/// A type that one instruction loads or stores. Its address must be a
/// multiple of its size, as every field's of a `#[repr(C)]` struct is.
pub trait Word: Pod {
    #[doc(hidden)]
    fn load_at(addr: u64) -> Self;
    #[doc(hidden)]
    fn store_at(addr: u64, v: Self);
}

impl Word for u32 {
    fn load_at(addr: u64) -> u32 {
        ptr::load_u32(addr)
    }
    fn store_at(addr: u64, v: u32) {
        ptr::store_u32(addr, v);
    }
}

/// 64 bits on both targets, whatever they name.
impl Word for u64 {
    fn load_at(addr: u64) -> u64 {
        ptr::load_u64(addr)
    }
    fn store_at(addr: u64, v: u64) {
        ptr::store_u64(addr, v);
    }
}

impl Word for i32 {
    fn load_at(addr: u64) -> i32 {
        ptr::load_u32(addr) as i32
    }
    fn store_at(addr: u64, v: i32) {
        ptr::store_u32(addr, v as u32);
    }
}

impl Word for f32 {
    fn load_at(addr: u64) -> f32 {
        f32::from_bits(ptr::load_u32(addr))
    }
    fn store_at(addr: u64, v: f32) {
        ptr::store_u32(addr, v.to_bits());
    }
}

impl<T> Word for GuestPtr<T> {
    fn load_at(addr: u64) -> GuestPtr<T> {
        GuestPtr::new(ptr::load_ptr(addr))
    }
    fn store_at(addr: u64, v: GuestPtr<T>) {
        ptr::store_ptr(addr, v.addr());
    }
}

impl<F> Word for FnPtr<F> {
    fn load_at(addr: u64) -> FnPtr<F> {
        FnPtr::new(ptr::load_ptr(addr))
    }
    fn store_at(addr: u64, v: FnPtr<F>) {
        ptr::store_ptr(addr, v.addr());
    }
}

impl Word for Handle {
    fn load_at(addr: u64) -> Handle {
        Handle::from_wide(ptr::load_ptr(addr))
    }
    fn store_at(addr: u64, v: Handle) {
        ptr::store_ptr(addr, v.wide());
    }
}

impl<T: Word> GuestPtr<T> {
    /// The word, by one atomic load.
    pub fn load(self) -> T {
        T::load_at(self.addr())
    }

    /// `v` into the word, by one atomic store.
    pub fn store(self, v: T) {
        T::store_at(self.addr(), v);
    }
}

impl<T> GuestPtr<GuestPtr<T>> {
    /// `new` in place of `old` in an object of the program's, and `Ok`; or the
    /// pointer that is there instead, left alone (D1463): a text that the first
    /// of several threads makes.
    pub fn compare_exchange_seen(self, old: GuestPtr<T>, new: GuestPtr<T>) -> Result<(), GuestPtr<T>> {
        ptr::cas_ptr_seen(self.addr(), old.addr(), new.addr()).map_err(GuestPtr::new)
    }
}

/// Where an `int` of the DLL's own is, for a program that reads and writes it:
/// `_fmode`, `_timezone` (D1463).
pub fn variable(v: &'static AtomicI32) -> GuestPtr<i32> {
    GuestPtr::new(v.as_ptr() as u64)
}

/// A [`Word`] in a DLL's own `static` that several threads use at once
/// (D1338), zero until one is stored: `static WAKE: Atomic<Handle> =
/// Atomic::zero();`. It is the word and nothing else, so it can be a variable
/// that a DLL exports (D1461).
#[repr(transparent)]
pub struct Atomic<T> {
    word: AtomicPointer,
    // `fn() -> T`: `Sync`, as the integer it is.
    kind: PhantomData<fn() -> T>,
}

impl<T> Atomic<T> {
    /// NULL, for a pointer or a handle.
    pub const fn zero() -> Atomic<T> {
        Atomic { word: AtomicPointer::new(0), kind: PhantomData }
    }

    /// The word itself, for a program that reads and writes it (`_environ`).
    pub fn ptr(&self) -> GuestPtr<T> {
        GuestPtr::new(self.word.addr())
    }
}

impl<T: Word> Atomic<T> {
    pub fn load(&self) -> T {
        GuestPtr::new(self.word.addr()).load()
    }

    pub fn store(&self, v: T) {
        GuestPtr::new(self.word.addr()).store(v);
    }
}

impl Atomic<Handle> {
    /// `new` in place of `old`, and `Ok`; or the handle that is there
    /// instead, left alone (D1341): `DEVICE.compare_exchange(Handle::NULL,
    /// opened)` for a handle that the first of several threads opens.
    pub fn compare_exchange(&self, old: Handle, new: Handle) -> Result<(), Handle> {
        ptr::cas_ptr_seen(self.word.addr(), old.wide(), new.wide()).map_err(Handle::from_wide)
    }
}

impl<T> Atomic<GuestPtr<T>> {
    /// [`compare_exchange`](Atomic::<Handle>::compare_exchange) for a pointer
    /// (D1343), as to a table that the first of several threads makes.
    pub fn compare_exchange(&self, old: GuestPtr<T>, new: GuestPtr<T>) -> Result<(), GuestPtr<T>> {
        ptr::cas_ptr_seen(self.word.addr(), old.addr(), new.addr()).map_err(GuestPtr::new)
    }

    /// `new` into the word, and the pointer that was there.
    pub fn swap(&self, new: GuestPtr<T>) -> GuestPtr<T> {
        GuestPtr::new(ptr::swap_ptr(self.word.addr(), new.addr()))
    }
}

impl<F> Atomic<FnPtr<F>> {
    /// `new` into the word, and the function that was there: what the C
    /// runtime's `_set_*_handler` functions do (D1460).
    pub fn swap(&self, new: FnPtr<F>) -> FnPtr<F> {
        FnPtr::new(ptr::swap_ptr(self.word.addr(), new.addr()))
    }

    /// [`compare_exchange`](Atomic::<Handle>::compare_exchange) for a function:
    /// a signal handler that is reset before it runs (D1461).
    pub fn compare_exchange(&self, old: FnPtr<F>, new: FnPtr<F>) -> Result<(), FnPtr<F>> {
        ptr::cas_ptr_seen(self.word.addr(), old.addr(), new.addr()).map_err(FnPtr::new)
    }
}

impl<T> fmt::Debug for Atomic<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Atomic({:#x})", self.word.load(core::sync::atomic::Ordering::Relaxed))
    }
}

impl GuestPtr<u32> {
    /// Load the word where nothing depends on the order of other accesses:
    /// a lock's owner, which a thread compares only with itself (D1349).
    pub fn load_relaxed(self) -> u32 {
        ptr::load_u32_relaxed(self.addr())
    }

    /// Store as [`load_relaxed`](Self::load_relaxed) loads.
    pub fn store_relaxed(self, v: u32) {
        ptr::store_u32_relaxed(self.addr(), v);
    }

    /// Add `n` to the word, wrapping, and give what it held before.
    pub fn fetch_add(self, n: u32) -> u32 {
        ptr::fetch_add_u32(self.addr(), n)
    }

    /// Take `n` from the word, wrapping, and give what it held before.
    pub fn fetch_sub(self, n: u32) -> u32 {
        ptr::fetch_add_u32(self.addr(), n.wrapping_neg())
    }

    /// `new` in place of `old`: false, and nothing stored, if the word does
    /// not hold `old` (D1341).
    pub fn compare_exchange(self, old: u32, new: u32) -> bool {
        ptr::cas_u32(self.addr(), old, new)
    }

    /// `new` into the word, and what it held before.
    pub fn swap(self, new: u32) -> u32 {
        ptr::swap_u32(self.addr(), new)
    }
}

/// 64 bits on both targets. With the methods of `GuestPtr<u32>` it makes those
/// of a pointer-sized word, a `GuestPtr<nt_types::Ptr>` (D1425).
impl GuestPtr<u64> {
    /// Load the word where nothing depends on the order of other accesses, as
    /// a critical section's owner.
    pub fn load_relaxed(self) -> u64 {
        ptr::load_u64_relaxed(self.addr())
    }

    /// Store as [`load_relaxed`](Self::load_relaxed) loads.
    pub fn store_relaxed(self, v: u64) {
        ptr::store_u64_relaxed(self.addr(), v);
    }

    /// Add `n` to the word, wrapping, and give what it held before.
    pub fn fetch_add(self, n: u64) -> u64 {
        ptr::fetch_add_u64(self.addr(), n)
    }

    /// Take `n` from the word, wrapping, and give what it held before.
    pub fn fetch_sub(self, n: u64) -> u64 {
        ptr::fetch_add_u64(self.addr(), n.wrapping_neg())
    }

    /// `new` in place of `old`: false, and nothing stored, if the word does
    /// not hold `old`.
    pub fn compare_exchange(self, old: u64, new: u64) -> bool {
        ptr::cas_u64(self.addr(), old, new)
    }

    /// `new` into the word, and what it held before.
    pub fn swap(self, new: u64) -> u64 {
        ptr::swap_u64(self.addr(), new)
    }

    /// Store where only what came before must be seen: no locked instruction
    /// on x64.
    pub fn store_release(self, v: u64) {
        ptr::store_u64_release(self.addr(), v);
    }
}

/// An interlocked `LONG`, as a critical section's `LockCount` (D1425).
impl GuestPtr<i32> {
    /// Add `n` to the word, wrapping, and give what it holds then.
    pub fn add_fetch(self, n: i32) -> i32 {
        ptr::atomic_add_i32(self.addr(), n)
    }

    /// `new` in place of `old`: false, and nothing stored, if the word does
    /// not hold `old`.
    pub fn compare_exchange(self, old: i32, new: i32) -> bool {
        ptr::compare_exchange_i32(self.addr(), old, new)
    }
}

/// A pointer that several threads change (D1425).
impl<T> GuestPtr<GuestPtr<T>> {
    /// `new` into the word, and the pointer that was there.
    pub fn swap(self, new: GuestPtr<T>) -> GuestPtr<T> {
        GuestPtr::new(ptr::swap_ptr(self.addr(), new.addr()))
    }

    /// `new` in place of `old`: false, and nothing stored, if the word does
    /// not hold `old`.
    pub fn compare_exchange(self, old: GuestPtr<T>, new: GuestPtr<T>) -> bool {
        ptr::cas_ptr(self.addr(), old.addr(), new.addr())
    }
}
