//! bcrypt.dll's guest-memory boundary (D581 item 1, D586 item 6):
//! guest_common's helpers, typed views of a hash state inside an object
//! buffer, and the only `unsafe` Task 36 adds. The Rust allocator (D623)
//! is guest-common's `SecretHeap` (D673 item 2).
//!
//! A hash object's state is a value of one of `crates/cng`'s state types
//! (`cng::with_engine!` names it from the object's kind), written in place
//! by [`init`] at creation or duplication and reached by [`state`] while the
//! object's busy word is held. Both check that the value is aligned for its
//! type and lies before `end`, the end of the bytes the object uses from
//! its buffer; a violation is minwine's own bug and fails fast.

pub use guest_common::ptr::*;

fn check<T>(addr: u64, end: u64) {
    let fits = addr.checked_add(core::mem::size_of::<T>() as u64).is_some_and(|e| e <= end);
    if !addr.is_multiple_of(core::mem::align_of::<T>() as u64) || !fits {
        guest_common::rt::fail_fast(nt_types::NtStatus::INTERNAL_ERROR);
    }
}

/// Write `v` at `addr` (aligned for `T`, ending before `end`) without
/// reading or dropping what was there.
pub fn init<T>(addr: u64, end: u64, v: T) {
    check::<T>(addr, end);
    // SAFETY: guest-pointer contract; `addr` is aligned and in the object's
    // buffer (checked above), which this call owns while it builds the
    // object (its tag is written only afterwards).
    unsafe { core::ptr::write(addr as *mut T, v) }
}

/// The `T` that [`init`] wrote at `addr`. The caller holds the object's
/// busy word (D581 item 8), so no other view of it is alive.
pub fn state<'a, T>(addr: u64, end: u64) -> &'a mut T {
    check::<T>(addr, end);
    // SAFETY: guest-pointer contract; `addr` is aligned, in the object's
    // buffer, and holds a `T` written by `init` (the object's tag and kind
    // were checked by the caller); the busy word makes this view exclusive.
    unsafe { &mut *(addr as *mut T) }
}

/// The page size the probes step by.
const PAGE: u64 = 0x1000;

/// Touch one byte of every page of `len` bytes at `addr` (`f` reads or
/// rewrites it), the last byte included, so a range that faults does so
/// before bcrypt.dll allocates anything (D593: a fault then unwinds past
/// nothing to free). A NULL range with a length raises the access
/// violation without dereferencing NULL.
fn probe(addr: u64, len: u64, f: impl Fn(u64)) {
    if len == 0 {
        return;
    }
    if addr == 0 {
        crate::imports::RtlRaiseStatus(cng::status::ACCESS_VIOLATION);
        return;
    }
    let last = addr.saturating_add(len - 1);
    let mut a = addr;
    loop {
        f(a);
        let next = (a | (PAGE - 1)).wrapping_add(1);
        if next == 0 || next > last {
            break;
        }
        a = next;
    }
    f(last);
}

/// [`probe`] for reading.
pub fn probe_read(addr: u64, len: u64) {
    probe(addr, len, |a| {
        read_u8(a);
    });
}

/// [`probe`] for writing: each touched byte is read and written back.
pub fn probe_write(addr: u64, len: u64) {
    probe(addr, len, |a| write_u8(a, read_u8(a)));
}

// ------------------------------------------------------------ the router

/// Call a provider's table entry or `Get*Interface` export at `f` (Task 39
/// slice 3, D641) with the Win64 convention: every argument an integer or
/// a guest pointer in a 64-bit slot (a `ULONG` is passed zero-extended, as
/// the callee reads its low half), the NTSTATUS in EAX. Ten arguments at
/// most (`Encrypt`/`Decrypt`).
pub fn call(f: u64, a: &[u64]) -> u32 {
    type Ten = extern "system" fn(u64, u64, u64, u64, u64, u64, u64, u64, u64, u64) -> u32;
    let mut x = [0u64; 10];
    let n = a.len().min(10);
    x[..n].copy_from_slice(&a[..n]);
    // SAFETY: `f` is an entry of a provider image the configuration
    // registered and bcrypt.dll loaded, called with its header's prototype
    // as Windows' router does, under the guest-pointer contract (a bad
    // entry faults in the guest). Passing unused trailing arguments as
    // zeros is harmless under the Win64 convention: the caller owns the
    // argument slots and the callee reads only its own.
    let g = unsafe { core::mem::transmute::<u64, Ten>(f) };
    g(x[0], x[1], x[2], x[3], x[4], x[5], x[6], x[7], x[8], x[9])
}

/// A value behind a spin lock (compare-and-swap with `NtYieldExecution`,
/// as the objects' busy words): the router's module table (D641 items 6
/// and 8). Never held across a provider or loader call.
pub struct Locked<T> {
    busy: core::sync::atomic::AtomicU32,
    value: core::cell::UnsafeCell<T>,
}

// SAFETY: the value is reached only through `with`, which holds the busy
// word exclusively, so no two threads see it at once.
unsafe impl<T: Send> Sync for Locked<T> {}

impl<T> Locked<T> {
    pub const fn new(v: T) -> Locked<T> {
        Locked { busy: core::sync::atomic::AtomicU32::new(0), value: core::cell::UnsafeCell::new(v) }
    }

    /// Run `f` with the value, the lock held.
    pub fn with<R>(&self, f: impl FnOnce(&mut T) -> R) -> R {
        use core::sync::atomic::Ordering;
        while self.busy.compare_exchange(0, 1, Ordering::Acquire, Ordering::Relaxed).is_err() {
            crate::imports::NtYieldExecution();
        }
        // SAFETY: the busy word is held, so this is the only view.
        let r = f(unsafe { &mut *self.value.get() });
        self.busy.store(0, Ordering::Release);
        r
    }
}
