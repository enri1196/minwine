//! Raw guest-state access: the gate call, TEB fields, and guest memory.
//!
//! Guest-pointer contract (D14): guest DLLs run inside the guest process
//! and are not part of the security boundary. Functions here behave like
//! the Windows code they replace: a bad pointer from the guest faults in the
//! guest (an access violation), exactly as it would on Windows. They are
//! therefore exposed as safe functions with that documented contract.
//! Unaligned addresses are allowed: every access is
//! `read_unaligned`/`write_unaligned`. The memory helpers were ntdll's in
//! M3; every guest DLL shares them from M4.

use core::fmt;
use core::marker::PhantomData;
use core::sync::atomic::{AtomicI32, AtomicU64, Ordering};

use nt_types::layout::{GATE_PAGE, teb};
use nt_types::{NtStatus, RawCall};

/// The runtime's gate entry (`extern "win64"`, which `"system"` is on the
/// guest target).
type GateFn = extern "system" fn(*const RawCall) -> u32;

/// Call through the gate page (plan §4.2). The first 8 bytes of
/// [`GATE_PAGE`] hold the address of the runtime's gate entry.
pub fn gate_call(call: &RawCall) -> NtStatus {
    // SAFETY: the guest runtime maps the gate page (read-only) before any
    // guest code runs and stores a valid `extern "win64"` entry address in
    // its first word. If it is absent, the read faults in the guest, which
    // is the documented contract of this module.
    let entry = unsafe { core::ptr::read_volatile(GATE_PAGE as *const u64) };
    // The word is the address of a function with the `GateFn` signature,
    // installed by the runtime.
    NtStatus(GuestFn::<GateFn>::new(entry).call((call as *const RawCall,)))
}

/// Read a 32-bit TEB field at `offset` (`gs:[offset]`).
pub fn teb_read_u32(offset: usize) -> u32 {
    let v: u32;
    // SAFETY: GS points at this thread's TEB (set by the runtime before
    // entry); `offset` is a field offset inside the TEB.
    unsafe {
        core::arch::asm!("mov {v:e}, dword ptr gs:[{o}]", v = out(reg) v, o = in(reg) offset, options(nostack, readonly, preserves_flags))
    };
    v
}

/// Write a 32-bit TEB field at `offset`.
pub fn teb_write_u32(offset: usize, value: u32) {
    // SAFETY: as for `teb_read_u32`; the TEB is writable by its own thread.
    unsafe {
        core::arch::asm!("mov dword ptr gs:[{o}], {v:e}", v = in(reg) value, o = in(reg) offset, options(nostack, preserves_flags))
    };
}

/// `TEB.LastErrorValue`.
pub fn last_error() -> u32 {
    teb_read_u32(teb::LAST_ERROR_VALUE)
}

pub fn set_last_error(e: u32) {
    teb_write_u32(teb::LAST_ERROR_VALUE, e)
}

// ------------------------------------------------------------ memory

pub fn read_u8(addr: u64) -> u8 {
    // SAFETY: guest-pointer contract above.
    unsafe { core::ptr::read_volatile(addr as *const u8) }
}

pub fn read_u16(addr: u64) -> u16 {
    // SAFETY: guest-pointer contract above.
    unsafe { core::ptr::read_unaligned(addr as *const u16) }
}

pub fn read_u32(addr: u64) -> u32 {
    // SAFETY: guest-pointer contract above.
    unsafe { core::ptr::read_unaligned(addr as *const u32) }
}

pub fn read_u64(addr: u64) -> u64 {
    // SAFETY: guest-pointer contract above.
    unsafe { core::ptr::read_unaligned(addr as *const u64) }
}

pub fn write_u8(addr: u64, v: u8) {
    // SAFETY: guest-pointer contract above.
    unsafe { core::ptr::write_volatile(addr as *mut u8, v) }
}

pub fn write_u16(addr: u64, v: u16) {
    // SAFETY: guest-pointer contract above.
    unsafe { core::ptr::write_unaligned(addr as *mut u16, v) }
}

pub fn write_u32(addr: u64, v: u32) {
    // SAFETY: guest-pointer contract above.
    unsafe { core::ptr::write_unaligned(addr as *mut u32, v) }
}

pub fn write_u64(addr: u64, v: u64) {
    // SAFETY: guest-pointer contract above.
    unsafe { core::ptr::write_unaligned(addr as *mut u64, v) }
}

/// `memmove`: the ranges may overlap.
pub fn copy(dst: u64, src: u64, len: u64) {
    if len == 0 {
        return;
    }
    // SAFETY: guest-pointer contract above; `copy` allows overlap.
    unsafe { core::ptr::copy(src as *const u8, dst as *mut u8, len as usize) }
}

pub fn fill(dst: u64, len: u64, byte: u8) {
    if len == 0 {
        return;
    }
    // SAFETY: guest-pointer contract above.
    unsafe { core::ptr::write_bytes(dst as *mut u8, byte, len as usize) }
}

/// The bytes at `addr`. The caller must not write them while the slice is
/// alive (ntdll runs on one thread until M6, and no function here keeps a
/// slice across a write to the same buffer).
pub fn bytes<'a>(addr: u64, len: usize) -> &'a [u8] {
    if len == 0 {
        return &[];
    }
    // SAFETY: guest-pointer contract above; bytes have no alignment
    // requirement.
    unsafe { core::slice::from_raw_parts(addr as *const u8, len) }
}

/// Length of the NUL-terminated byte string at `addr`.
pub fn strlen(addr: u64) -> usize {
    let mut n = 0;
    while read_u8(addr + n as u64) != 0 {
        n += 1;
    }
    n
}

/// Length in units of the NUL-terminated UTF-16 string at `addr`.
pub fn wcslen(addr: u64) -> usize {
    let mut n = 0;
    while read_u16(addr + 2 * n as u64) != 0 {
        n += 1;
    }
    n
}

/// `InterlockedExchangeAdd` on an `i32`; returns the new value.
pub fn atomic_add_i32(addr: u64, delta: i32) -> i32 {
    // SAFETY: guest-pointer contract above; the field is a naturally
    // aligned LONG of a structure the caller owns.
    let a = unsafe { AtomicI32::from_ptr(addr as *mut i32) };
    a.fetch_add(delta, Ordering::AcqRel).wrapping_add(delta)
}

/// `InterlockedCompareExchange` on an `i32`; true if it was `old`.
#[inline]
pub fn compare_exchange_i32(addr: u64, old: i32, new: i32) -> bool {
    // SAFETY: as for `atomic_add_i32`.
    let a = unsafe { AtomicI32::from_ptr(addr as *mut i32) };
    a.compare_exchange(old, new, Ordering::AcqRel, Ordering::Acquire).is_ok()
}

/// The TEB (`gs:[0x30]`).
pub fn teb() -> u64 {
    let v: u64;
    // SAFETY: GS points at this thread's TEB (set by the runtime before
    // entry), and `NtTib.Self` is at 0x30.
    unsafe {
        core::arch::asm!("mov {v}, qword ptr gs:[0x30]", v = out(reg) v, options(nostack, readonly, preserves_flags))
    };
    v
}

/// The guest address of a function of the DLL (see [`fn_addr!`](crate::fn_addr!)).
pub fn fn_addr(f: *const ()) -> u64 {
    f as u64
}

/// The address of a local, as the guest pointer a syscall stub passes.
pub fn addr_of<T>(v: &mut T) -> u64 {
    v as *mut T as u64
}

/// `InterlockedCompareExchange64` on a naturally aligned `u64`; returns the
/// previous value.
pub fn compare_exchange_u64(addr: u64, old: u64, new: u64) -> u64 {
    // SAFETY: as for `atomic_add_i32`.
    let a = unsafe { AtomicU64::from_ptr(addr as *mut u64) };
    match a.compare_exchange(old, new, Ordering::AcqRel, Ordering::Acquire) {
        Ok(v) | Err(v) => v,
    }
}

/// Read a `u64` of `KUSER_SHARED_DATA` or another page another agent
/// writes: one atomic load.
#[inline]
pub fn read_u64_atomic(addr: u64) -> u64 {
    // SAFETY: as for `atomic_add_i32`; `addr` is 8-byte aligned.
    let a = unsafe { AtomicU64::from_ptr(addr as *mut u64) };
    a.load(Ordering::Acquire)
}

/// Read a `u32` another agent writes: one atomic load.
#[inline]
pub fn read_u32_volatile(addr: u64) -> u32 {
    // SAFETY: guest-pointer contract above; the field is a naturally
    // aligned ULONG.
    unsafe { core::ptr::read_volatile(addr as *const u32) }
}

/// The time-stamp counter, read after every earlier instruction has
/// completed (`lfence; rdtsc`), for the performance counter (D109).
#[inline]
pub fn rdtsc_ordered() -> u64 {
    let (lo, hi): (u32, u32);
    // SAFETY: `lfence` and `rdtsc` write only EAX and EDX, the declared
    // outputs, and touch no memory or stack. Without `nomem` the compiler
    // keeps memory accesses on either side of it, which the KUSER_SHARED_DATA
    // sequence check relies on.
    unsafe { core::arch::asm!("lfence", "rdtsc", out("eax") lo, out("edx") hi, options(nostack, preserves_flags)) };
    (hi as u64) << 32 | lo as u64
}

/// `n` UTF-16 units at `addr` as a slice, for scratch buffers the caller
/// allocated (a heap block): `addr` must be 2-byte aligned and nothing else
/// may touch the units while the slice lives.
pub fn u16_slice_mut<'a>(addr: u64, n: usize) -> &'a mut [u16] {
    if n == 0 {
        return &mut [];
    }
    debug_assert!(addr.is_multiple_of(2));
    // SAFETY: guest-pointer contract above, plus the documented alignment
    // and exclusivity requirements of this function.
    unsafe { core::slice::from_raw_parts_mut(addr as *mut u16, n) }
}

/// `n` bytes at `addr` as a mutable slice, for scratch buffers the caller
/// owns exclusively while the slice lives.
pub fn bytes_mut<'a>(addr: u64, n: usize) -> &'a mut [u8] {
    if n == 0 {
        return &mut [];
    }
    // SAFETY: guest-pointer contract above; the caller owns the bytes.
    unsafe { core::slice::from_raw_parts_mut(addr as *mut u8, n) }
}

// ------------------------------------------------------------ typed pointers (D682 item 5)

/// A type any bit pattern of its size is a value of: what [`GuestPtr`]
/// reads out of guest memory, which holds whatever the guest wrote.
///
/// # Safety
///
/// Every bit pattern of `size_of::<Self>()` bytes must be a valid `Self`:
/// no `bool`, `char`, enum, reference or `NonNull` inside. Padding between
/// fields is allowed: an unaligned read fills it with the guest's bytes,
/// which no field reads, and a write stores unspecified bytes there (a
/// whole-struct write, such as ntdll's `UNICODE_STRING` results, covers
/// the 4-byte hole after `MaximumLength` too; nothing reads it).
pub unsafe trait Pod: Copy {}

macro_rules! pod {
    ($($t:ty),* $(,)?) => { $(
        // SAFETY: a primitive integer or float, or an `nt_types::abi`
        // `#[repr(C)]` struct of integer and `BuffPtr` (a `u64`) fields
        // only: every bit pattern of each field is valid, and its padding
        // is part of no field.
        unsafe impl Pod for $t {}
    )* };
}

pod!(u8, u16, u32, u64, u128, i8, i16, i32, i64, i128, f32, f64);
pod!(
    nt_types::abi::UnicodeString,
    nt_types::abi::AnsiString,
    nt_types::abi::ObjectAttributes,
    nt_types::abi::IoStatusBlock,
);

// SAFETY: an array of `Pod` values is `Pod`.
unsafe impl<T: Pod, const N: usize> Pod for [T; N] {}

// SAFETY: a `#[repr(transparent)]` `u64` (and a zero-sized marker): any
// address is a value, NULL and bad ones included, as nothing dereferences
// it.
unsafe impl<T> Pod for nt_types::abi::BuffPtr<T> {}

/// The address of a `T` in guest memory: a `u64`, as the ABI passes it,
/// with the type it points to. It neither owns nor borrows the memory, and
/// no Rust reference is ever formed over it: [`read`](Self::read) and
/// [`write`](Self::write) copy the value out and in, unaligned, under the
/// guest-pointer contract above (a bad address faults in the guest, as on
/// Windows).
///
/// A field is reached with [`field!`](crate::field), whose offset
/// `offset_of!` computes from `T`'s `#[repr(C)]` definition.
#[repr(transparent)]
pub struct GuestPtr<T> {
    addr: u64,
    // `fn() -> T`: neither owns a `T` nor borrows one, and is `Send`/`Sync`
    // as the `u64` it is.
    _t: PhantomData<fn() -> T>,
}

impl<T> Clone for GuestPtr<T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T> Copy for GuestPtr<T> {}

impl<T> PartialEq for GuestPtr<T> {
    fn eq(&self, other: &Self) -> bool {
        self.addr == other.addr
    }
}

impl<T> Eq for GuestPtr<T> {}

impl<T> fmt::Debug for GuestPtr<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "GuestPtr({:#x})", self.addr)
    }
}

impl<T> GuestPtr<T> {
    /// The `T` at `addr`.
    pub const fn new(addr: u64) -> GuestPtr<T> {
        GuestPtr { addr, _t: PhantomData }
    }

    /// The address of a local, to pass to a function that fills it in
    /// (as [`addr_of`] does for a bare `u64`).
    pub fn of(v: &mut T) -> GuestPtr<T> {
        GuestPtr::new(v as *mut T as u64)
    }

    /// NULL.
    pub const fn null() -> GuestPtr<T> {
        GuestPtr::new(0)
    }

    pub const fn addr(self) -> u64 {
        self.addr
    }

    pub const fn is_null(self) -> bool {
        self.addr == 0
    }

    /// The `n`th `T` after this one (`p + n` in C).
    pub const fn add(self, n: usize) -> GuestPtr<T> {
        GuestPtr::new(self.addr.wrapping_add((n * size_of::<T>()) as u64))
    }

    /// The same address, as a pointer to a `U`.
    pub const fn cast<U>(self) -> GuestPtr<U> {
        GuestPtr::new(self.addr)
    }

    /// The field `offset` bytes in; `_field` only names its type. Use
    /// [`field!`](crate::field), which computes both from the definition.
    #[doc(hidden)]
    pub const fn project<F>(self, offset: usize, _field: fn(&T) -> &F) -> GuestPtr<F> {
        GuestPtr::new(self.addr.wrapping_add(offset as u64))
    }
}

impl<T: Pod> GuestPtr<T> {
    /// Copy the `T` out of guest memory.
    pub fn read(self) -> T {
        // SAFETY: guest-pointer contract above; any bit pattern is a `T`
        // (`Pod`), and the read is unaligned.
        unsafe { core::ptr::read_unaligned(self.addr as *const T) }
    }

    /// Copy `v` into guest memory.
    pub fn write(self, v: T) {
        // SAFETY: guest-pointer contract above; the write is unaligned.
        unsafe { core::ptr::write_unaligned(self.addr as *mut T, v) }
    }
}

/// A buffer's first element.
impl<T> From<nt_types::abi::BuffPtr<T>> for GuestPtr<T> {
    fn from(b: nt_types::abi::BuffPtr<T>) -> GuestPtr<T> {
        GuestPtr::new(b.addr())
    }
}

impl<T> From<GuestPtr<T>> for u64 {
    fn from(p: GuestPtr<T>) -> u64 {
        p.addr
    }
}

/// `field!(p, Struct.member)`: the [`GuestPtr`] to `member` of the `Struct`
/// that `p` (a `GuestPtr<Struct>`) points to, its offset taken from the
/// `#[repr(C)]` definition with `offset_of!` (`&p->member` in C).
#[macro_export]
macro_rules! field {
    ($p:expr, $s:ident . $f:ident) => {{
        let p: $crate::ptr::GuestPtr<$s> = $p;
        p.project(core::mem::offset_of!($s, $f), |s: &$s| &s.$f)
    }};
}

// ------------------------------------------------------------ atomics (M6)
//
// The synchronization objects of the guest DLLs (critical sections, SRW
// locks, condition variables, the address waits) are words in guest
// memory. These are the interlocked operations on them, sequentially
// consistent as the `Interlocked*` functions are. Each address must be
// naturally aligned (a misaligned one faults, as `lock` prefixes do not on
// x86 but Windows documents the requirement).

fn atomic_u64<'a>(addr: u64) -> &'a AtomicU64 {
    // SAFETY: guest-pointer contract above; the word is naturally aligned
    // and only accessed atomically while it is used for synchronization.
    unsafe { AtomicU64::from_ptr(addr as *mut u64) }
}

fn atomic_u32<'a>(addr: u64) -> &'a core::sync::atomic::AtomicU32 {
    // SAFETY: as for `atomic_u64`, for a naturally aligned 32-bit word.
    unsafe { core::sync::atomic::AtomicU32::from_ptr(addr as *mut u32) }
}

pub fn load_u64(addr: u64) -> u64 {
    atomic_u64(addr).load(Ordering::SeqCst)
}

pub fn store_u64(addr: u64, v: u64) {
    atomic_u64(addr).store(v, Ordering::SeqCst)
}

/// A release store, for a word only its lock's owner touches: a plain
/// `mov` on x86, where a sequentially consistent store is an `xchg`.
pub fn store_u64_release(addr: u64, v: u64) {
    atomic_u64(addr).store(v, Ordering::Release)
}

/// Returns the previous value.
pub fn swap_u64(addr: u64, v: u64) -> u64 {
    atomic_u64(addr).swap(v, Ordering::SeqCst)
}

/// Returns the previous value.
pub fn fetch_add_u64(addr: u64, v: u64) -> u64 {
    atomic_u64(addr).fetch_add(v, Ordering::SeqCst)
}

/// Returns the previous value.
pub fn fetch_or_u64(addr: u64, v: u64) -> u64 {
    atomic_u64(addr).fetch_or(v, Ordering::SeqCst)
}

/// Returns the previous value.
pub fn fetch_and_u64(addr: u64, v: u64) -> u64 {
    atomic_u64(addr).fetch_and(v, Ordering::SeqCst)
}

/// True if the word held `old` and now holds `new`.
pub fn cas_u64(addr: u64, old: u64, new: u64) -> bool {
    atomic_u64(addr).compare_exchange(old, new, Ordering::SeqCst, Ordering::SeqCst).is_ok()
}

/// Compare-and-swap, sequentially consistent: `Err` with what the word held
/// when it did not hold `old`.
#[inline]
pub fn cas_u64_seen(addr: u64, old: u64, new: u64) -> Result<(), u64> {
    atomic_u64(addr).compare_exchange(old, new, Ordering::SeqCst, Ordering::SeqCst).map(drop)
}

#[inline]
pub fn load_u32(addr: u64) -> u32 {
    atomic_u32(addr).load(Ordering::SeqCst)
}

pub fn store_u32(addr: u64, v: u32) {
    atomic_u32(addr).store(v, Ordering::SeqCst)
}

/// Returns the previous value.
pub fn swap_u32(addr: u64, v: u32) -> u32 {
    atomic_u32(addr).swap(v, Ordering::SeqCst)
}

/// Returns the previous value.
pub fn fetch_add_u32(addr: u64, v: u32) -> u32 {
    atomic_u32(addr).fetch_add(v, Ordering::SeqCst)
}

/// True if the word held `old` and now holds `new`.
pub fn cas_u32(addr: u64, old: u32, new: u32) -> bool {
    atomic_u32(addr).compare_exchange(old, new, Ordering::SeqCst, Ordering::SeqCst).is_ok()
}

/// `cmpxchg16b` on the 16-byte aligned pair at `addr` (low word first):
/// if it holds `old`, store `new`. Returns whether it did and the value it
/// held.
pub fn cas_u128(addr: u64, old: (u64, u64), new: (u64, u64)) -> (bool, (u64, u64)) {
    let (mut lo, mut hi) = old;
    let ok: u64;
    // SAFETY: guest-pointer contract above; `cmpxchg16b` needs a 16-byte
    // aligned operand, which callers (SList headers) guarantee as Windows
    // requires. RBX cannot be an operand, so the new low word goes through
    // R8 and RBX is restored after. Every operand is a fixed register:
    // with `in(reg)` the compiler may pick RBX itself for one of them.
    unsafe {
        core::arch::asm!(
            "xor r9d, r9d",
            "xchg rbx, r8",
            "lock cmpxchg16b xmmword ptr [rdi]",
            "setz r9b",
            "mov rbx, r8",
            in("rdi") addr,
            inout("r8") new.0 => _,
            out("r9") ok,
            inout("rax") lo,
            inout("rdx") hi,
            in("rcx") new.1,
            options(nostack),
        )
    };
    (ok != 0, (lo, hi))
}

/// A full memory barrier (`MemoryBarrier`).
pub fn fence() {
    core::sync::atomic::fence(Ordering::SeqCst);
}

// ------------------------------------------------------------ guest calls

/// An `extern "system" fn` pointer type, of up to ten arguments, that code
/// at a guest address can have (D682 item 9).
pub trait Signature: Copy {
    /// The arguments, as a tuple.
    type Args;
    /// The result.
    type Output;
    /// Call the code at `addr` with `args`; see [`GuestFn::call`].
    fn call_at(addr: u64, args: Self::Args) -> Self::Output;
}

/// Implements [`Signature`] for `extern "system" fn` of each argument
/// count. The one place a guest address becomes a function pointer.
macro_rules! signature {
    ($($t:ident $v:ident),*) => {
        impl<R, $($t),*> Signature for extern "system" fn($($t),*) -> R {
            type Args = ($($t,)*);
            type Output = R;
            fn call_at(addr: u64, ($($v,)*): ($($t,)*)) -> R {
                // SAFETY: `addr` is code the program (or the runtime, or an
                // image the DLL loaded) gave for this signature, and calling
                // it with the Win64 convention is what Windows does, under
                // the guest-pointer contract: a bad address faults in the
                // guest, as it would on Windows. A function pointer is an
                // address whatever its signature, so the sizes match.
                let f = unsafe { core::mem::transmute::<u64, Self>(addr) };
                f($($v),*)
            }
        }
    };
}

signature!();
signature!(A a);
signature!(A a, B b);
signature!(A a, B b, C c);
signature!(A a, B b, C c, D d);
signature!(A a, B b, C c, D d, E e);
signature!(A a, B b, C c, D d, E e, F f);
signature!(A a, B b, C c, D d, E e, F f, G g);
signature!(A a, B b, C c, D d, E e, F f, G g, H h);
signature!(A a, B b, C c, D d, E e, F f, G g, H h, I i);
signature!(A a, B b, C c, D d, E e, F f, G g, H h, I i, J j);

/// Guest code at an address, of signature `F` (an `extern "system" fn`
/// type): a callback the program registered, a provider's table entry, a
/// virtual function of an object the program gave (D682 item 9).
#[repr(transparent)]
pub struct GuestFn<F> {
    addr: u64,
    _sig: PhantomData<F>,
}

impl<F> Clone for GuestFn<F> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<F> Copy for GuestFn<F> {}

impl<F> fmt::Debug for GuestFn<F> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "GuestFn({:#x})", self.addr)
    }
}

impl<F: Signature> GuestFn<F> {
    /// The code at `addr`, which the API contract says has signature `F`.
    pub const fn new(addr: u64) -> Self {
        GuestFn { addr, _sig: PhantomData }
    }

    /// The code's address.
    pub const fn addr(self) -> u64 {
        self.addr
    }

    /// Call it. The guest-pointer contract: a bad address faults in the
    /// guest, as it would on Windows.
    pub fn call(self, args: F::Args) -> F::Output {
        F::call_at(self.addr, args)
    }
}

/// Call guest code at `f` as `ULONG_PTR (WINAPI *)(ULONG_PTR)`: thread
/// start routines, callbacks.
pub fn call1(f: u64, a: u64) -> u64 {
    GuestFn::<extern "system" fn(u64) -> u64>::new(f).call((a,))
}

/// As [`call1`], with no argument: `_initterm`'s `void (*)(void)` and
/// `int (*)(void)` entries (the result is RAX).
pub fn call0(f: u64) -> u64 {
    GuestFn::<extern "system" fn() -> u64>::new(f).call(())
}

/// As [`call1`], with five arguments: the CRT's invalid-parameter handler.
pub fn call5(f: u64, a: u64, b: u64, c: u64, d: u64, e: u64) -> u64 {
    GuestFn::<extern "system" fn(u64, u64, u64, u64, u64) -> u64>::new(f).call((a, b, c, d, e))
}

/// As [`call1`], with six arguments: a Win32 thread-pool I/O callback
/// (D268).
pub fn call6(f: u64, a: u64, b: u64, c: u64, d: u64, e: u64, g6: u64) -> u64 {
    GuestFn::<extern "system" fn(u64, u64, u64, u64, u64, u64) -> u64>::new(f).call((a, b, c, d, e, g6))
}

/// As [`call1`], with nine arguments: `CopyFileEx`'s `LPPROGRESS_ROUTINE`
/// (D302).
pub fn call9(f: u64, a: [u64; 9]) -> u64 {
    type Nine = extern "system" fn(u64, u64, u64, u64, u64, u64, u64, u64, u64) -> u64;
    GuestFn::<Nine>::new(f).call((a[0], a[1], a[2], a[3], a[4], a[5], a[6], a[7], a[8]))
}

/// As [`call1`], with two arguments.
pub fn call2(f: u64, a: u64, b: u64) -> u64 {
    GuestFn::<extern "system" fn(u64, u64) -> u64>::new(f).call((a, b))
}

/// As [`call1`], with three arguments.
pub fn call3(f: u64, a: u64, b: u64, c: u64) -> u64 {
    GuestFn::<extern "system" fn(u64, u64, u64) -> u64>::new(f).call((a, b, c))
}

/// As [`call1`], with four arguments.
pub fn call4(f: u64, a: u64, b: u64, c: u64, d: u64) -> u64 {
    GuestFn::<extern "system" fn(u64, u64, u64, u64) -> u64>::new(f).call((a, b, c, d))
}
