//! minwine's allocators and allocation owners in the guest DLLs (D682
//! items 1 to 3).
//!
//! - [`ProcessHeap`]: blocks of the process heap, for minwine's own state:
//!   `Box<T, ProcessHeap>`, `Vec<T, ProcessHeap>`.
//! - [`SecretHeap`]: the same blocks, wiped before they are freed, for key
//!   material (D623).
//! - [`Block`]: one raw block the guest will receive and free with a
//!   Windows function, of a [`Family`]: [`HeapBlock`] (`HeapFree`),
//!   `CoTaskBlock` (`CoTaskMemFree`), `LocalBlock` (`LocalFree`),
//!   `GlobalBlock` (`GlobalFree`). It frees itself on drop until
//!   [`Block::into_raw`] hands it over.
//! - [`SecretBlock`]: a process-heap block of secrets, wiped before it is
//!   freed.
//! - [`VirtualRegion`]: committed pages, released on drop until
//!   [`VirtualRegion::into_raw`] hands them over.
//!
//! guest-common is linked into ntdll.dll too, so it cannot import ntdll's
//! heap functions itself: each DLL names its own imports once with
//! [`process_heap!`](crate::process_heap), which defines the DLL's
//! `ProcessHeap`, `SecretHeap`, `HeapBlock` and `SecretBlock` over them,
//! and likewise for the other families it uses. The layout logic
//! (over-alignment, zeroing, reallocation, the wipe) is `heap_core`'s,
//! tested on the host.
//!
//! rustc requires a `#[global_allocator]` in any DLL that links `alloc`,
//! even when every allocation names its allocator, so such a DLL installs
//! [`explicit_allocators_only!`](crate::explicit_allocators_only): a global
//! allocator that never allocates (D682 item 3).

use core::alloc::{AllocError, Allocator, GlobalAlloc, Layout};
use core::fmt;
use core::marker::PhantomData;
use core::num::NonZeroU64;
use core::ptr::NonNull;

use heap_core::{Free, RawHeap};
use nt_types::NtStatus;
use nt_types::abi::Peb;

use crate::ptr;

/// `HEAP_ZERO_MEMORY`.
const HEAP_ZERO_MEMORY: u32 = 0x8;

/// A DLL's heap imports: ntdll's `RtlAllocateHeap` and `RtlFreeHeap`.
/// Implemented by [`process_heap!`](crate::process_heap).
pub trait Imports: 'static {
    fn rtl_allocate_heap(heap: u64, flags: u32, size: u64) -> u64;
    fn rtl_reallocate_heap(heap: u64, flags: u32, block: u64, size: u64) -> u64;
    fn rtl_free_heap(heap: u64, flags: u32, block: u64);
}

/// Does a `SIZE_T` hold `len`? The imports take 32 bits of a size on x86,
/// where a computed length may need more; it is refused before the call.
const fn fits(len: u64) -> bool {
    len <= usize::MAX as u64
}

/// The process heap's handle (`PEB.ProcessHeap`).
pub fn process_heap() -> u64 {
    nt_types::wide(crate::field!(ptr::peb(), Peb.process_heap).read())
}

/// [`RawHeap`] over a DLL's imports and guest memory.
struct Raw<I>(PhantomData<fn() -> I>);

impl<I: Imports> RawHeap for Raw<I> {
    fn alloc(&self, size: u64, zeroed: bool) -> u64 {
        if !fits(size) {
            return 0;
        }
        I::rtl_allocate_heap(process_heap(), if zeroed { HEAP_ZERO_MEMORY } else { 0 }, size)
    }
    fn free(&self, block: u64) {
        I::rtl_free_heap(process_heap(), 0, block);
    }
    fn wipe(&self, addr: u64, len: u64) {
        wipe(addr, len);
    }
    fn copy(&self, dst: u64, src: u64, len: u64) {
        ptr::copy(dst, src, len);
    }
    fn read_u64(&self, addr: u64) -> u64 {
        ptr::read_u64(addr)
    }
    fn write_u64(&self, addr: u64, v: u64) {
        ptr::write_u64(addr, v);
    }
}

/// Zero `len` bytes at `addr` that are about to be freed.
fn wipe(addr: u64, len: u64) {
    let mut a = addr;
    while a < addr + len {
        // Volatile: the bytes are about to be freed, and the compiler must
        // not drop the writes as dead (D586's rule for secrets).
        ptr::write_u8(a, 0);
        a += 1;
    }
}

fn raw<I: Imports>() -> Raw<I> {
    Raw(PhantomData)
}

fn slice(addr: u64, len: usize) -> Result<NonNull<[u8]>, AllocError> {
    let p = NonNull::new(addr as *mut u8).ok_or(AllocError)?;
    Ok(NonNull::slice_from_raw_parts(p, len))
}

fn sizes(layout: Layout) -> (u64, u64) {
    (layout.size() as u64, layout.align() as u64)
}

/// Implements `Allocator` for an allocator type over `heap_core`, freeing
/// in `$free`'s mode.
macro_rules! allocator {
    ($ty:ident, $free:expr) => {
        impl<I> Clone for $ty<I> {
            fn clone(&self) -> Self {
                *self
            }
        }

        impl<I> Copy for $ty<I> {}

        impl<I> Default for $ty<I> {
            fn default() -> Self {
                Self::new()
            }
        }

        impl<I> $ty<I> {
            /// The allocator (a zero-sized value; every one is the same).
            pub const fn new() -> Self {
                $ty(PhantomData)
            }
        }

        impl<I> fmt::Debug for $ty<I> {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(stringify!($ty))
            }
        }

        // SAFETY: every allocation, a zero-sized one included, is a
        // distinct live block of the process heap, at least
        // `layout.size()` bytes and aligned to `layout.align()`
        // (`heap_core`'s host tests check the placement), and owned by
        // nobody else until `deallocate` frees it. The allocator is a
        // zero-sized `Copy` value with no state: every copy is the same
        // allocator, so a block stays valid while any copy lives and any
        // copy may free it. `grow` and `shrink` copy the common bytes into
        // a new block and free the old one only on success, as the trait
        // requires.
        unsafe impl<I: Imports> Allocator for $ty<I> {
            fn allocate(&self, layout: Layout) -> Result<NonNull<[u8]>, AllocError> {
                let (size, align) = sizes(layout);
                slice(heap_core::allocate(&raw::<I>(), size, align, false), layout.size())
            }

            fn allocate_zeroed(&self, layout: Layout) -> Result<NonNull<[u8]>, AllocError> {
                let (size, align) = sizes(layout);
                slice(heap_core::allocate(&raw::<I>(), size, align, true), layout.size())
            }

            unsafe fn deallocate(&self, p: NonNull<u8>, layout: Layout) {
                let (size, align) = sizes(layout);
                heap_core::deallocate(&raw::<I>(), p.as_ptr() as u64, size, align, $free)
            }

            unsafe fn grow(&self, p: NonNull<u8>, old: Layout, new: Layout) -> Result<NonNull<[u8]>, AllocError> {
                let q = heap_core::reallocate(&raw::<I>(), p.as_ptr() as u64, sizes(old), sizes(new), false, $free);
                slice(q, new.size())
            }

            unsafe fn grow_zeroed(
                &self,
                p: NonNull<u8>,
                old: Layout,
                new: Layout,
            ) -> Result<NonNull<[u8]>, AllocError> {
                let q = heap_core::reallocate(&raw::<I>(), p.as_ptr() as u64, sizes(old), sizes(new), true, $free);
                slice(q, new.size())
            }

            unsafe fn shrink(&self, p: NonNull<u8>, old: Layout, new: Layout) -> Result<NonNull<[u8]>, AllocError> {
                let q = heap_core::reallocate(&raw::<I>(), p.as_ptr() as u64, sizes(old), sizes(new), false, $free);
                slice(q, new.size())
            }
        }
    };
}

/// Blocks of the process heap for minwine's own state (D682 item 2).
pub struct ProcessHeap<I>(PhantomData<fn() -> I>);

allocator!(ProcessHeap, Free::Plain);

/// Blocks of the process heap wiped before they are freed, for secrets
/// (D623, D682 item 2).
pub struct SecretHeap<I>(PhantomData<fn() -> I>);

allocator!(SecretHeap, Free::Wiped);

// SAFETY: as for `Allocator` above; `GlobalAlloc` callers pass `dealloc`
// the pointer and layout of an earlier `alloc`. oleaut32.dll's global
// allocator, for zune-jpeg (D1490).
unsafe impl<I: Imports> GlobalAlloc for ProcessHeap<I> {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let (size, align) = sizes(layout);
        heap_core::allocate(&raw::<I>(), size, align, false) as *mut u8
    }

    unsafe fn dealloc(&self, p: *mut u8, layout: Layout) {
        let (size, align) = sizes(layout);
        heap_core::deallocate(&raw::<I>(), p as u64, size, align, Free::Plain)
    }
}

// SAFETY: as for `Allocator` above; `GlobalAlloc` callers pass `dealloc`
// the pointer and layout of an earlier `alloc`. bcrypt.dll's global
// allocator (D623 item 3).
unsafe impl<I: Imports> GlobalAlloc for SecretHeap<I> {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let (size, align) = sizes(layout);
        heap_core::allocate(&raw::<I>(), size, align, false) as *mut u8
    }

    unsafe fn dealloc(&self, p: *mut u8, layout: Layout) {
        let (size, align) = sizes(layout);
        heap_core::deallocate(&raw::<I>(), p as u64, size, align, Free::Wiped)
    }
}

/// A block of `alloc` with `T`'s layout, for [`try_box!`](crate::try_box);
/// `None` without memory.
pub fn allocate_for<T, A: Allocator>(_value: &T, alloc: &A) -> Option<NonNull<T>> {
    alloc.allocate(Layout::new::<T>()).ok().map(NonNull::cast)
}

/// `Box::try_new_in(value, alloc)`, which is not stable: `Ok` with the
/// box, or `Err` with the value when the allocator has no memory, so an
/// allocation failure stays an error the caller reports (D682 item 8)
/// instead of ending the process. For a DLL that links `alloc` (guest-common
/// itself cannot, D682 item 3).
#[macro_export]
macro_rules! try_box {
    ($value:expr, $alloc:expr) => {{
        let value = $value;
        let alloc = $alloc;
        match $crate::heap::allocate_for(&value, &alloc) {
            Some(p) => {
                let p = p.as_ptr();
                // SAFETY: `p` is a fresh block of `alloc`, unaliased, with
                // the value's layout; the write initialises it, and
                // `from_raw_in` gives the block to a box of that allocator,
                // which frees it with the same layout.
                Ok(unsafe {
                    p.write(value);
                    ::alloc::boxed::Box::from_raw_in(p, alloc)
                })
            }
            None => Err(value),
        }
    }};
}

/// The global allocator of a DLL that uses `alloc` with explicit
/// allocators only (D682 item 3): it never allocates. Anything that
/// reaches it allocated through `Global` without naming an allocator,
/// which is minwine's bug, and the process ends as on a panic.
#[derive(Clone, Copy, Debug, Default)]
pub struct Refuse;

// SAFETY: `alloc` never returns: there is no block whose contract could be
// broken, and `dealloc` is never reached since no block exists.
unsafe impl GlobalAlloc for Refuse {
    unsafe fn alloc(&self, _layout: Layout) -> *mut u8 {
        crate::rt::fail_fast(NtStatus::INTERNAL_ERROR)
    }

    unsafe fn dealloc(&self, _p: *mut u8, _layout: Layout) {
        crate::rt::fail_fast(NtStatus::INTERNAL_ERROR)
    }
}

/// Install [`Refuse`] as the DLL's global allocator (D682 item 3). Once,
/// in the crate root of a DLL that uses `alloc`.
#[macro_export]
macro_rules! explicit_allocators_only {
    () => {
        #[global_allocator]
        static EXPLICIT_ALLOCATORS_ONLY: $crate::heap::Refuse = $crate::heap::Refuse;
    };
}

/// Define the DLL's heap types over its heap imports (D682 item 2):
/// `HeapImports`, and the aliases `ProcessHeap`, `SecretHeap`, `HeapBlock`,
/// `SecretBlock` and `HeapCopy`. Invoked once, in the DLL's `imports.rs`, with the paths of
/// its `RtlAllocateHeap` and `RtlFreeHeap`, and of its `RtlReAllocateHeap`
/// when it resizes a `HeapBlock`.
#[macro_export]
macro_rules! process_heap {
    ($alloc:path, $free:path) => {
        $crate::process_heap!($alloc, |_h: u64, _f: u32, _b: u64, _n: u64| 0, $free);
    };
    ($alloc:path, $realloc:expr, $free:path) => {
        /// This DLL's heap imports (D682 item 2).
        #[derive(Clone, Copy, Debug, Default)]
        pub struct HeapImports;

        impl $crate::heap::Imports for HeapImports {
            fn rtl_allocate_heap(heap: u64, flags: u32, size: u64) -> u64 {
                $alloc(heap, flags, size)
            }
            fn rtl_reallocate_heap(heap: u64, flags: u32, block: u64, size: u64) -> u64 {
                ($realloc)(heap, flags, block, size)
            }
            fn rtl_free_heap(heap: u64, flags: u32, block: u64) {
                let _ = $free(heap, flags, block);
            }
        }

        #[allow(dead_code)]
        pub type ProcessHeap = $crate::heap::ProcessHeap<HeapImports>;
        #[allow(dead_code)]
        pub type SecretHeap = $crate::heap::SecretHeap<HeapImports>;
        #[allow(dead_code)]
        pub type HeapBlock = $crate::heap::HeapBlock<HeapImports>;
        #[allow(dead_code)]
        pub type SecretBlock = $crate::heap::SecretBlock<HeapImports>;
        #[allow(dead_code)]
        pub type HeapCopy = $crate::heap::HeapCopy<HeapImports>;
    };
}

/// A kind of block the guest owns and frees with a specific Windows
/// function (D682 item 1): the process heap (`HeapFree`), CoTaskMem
/// (`CoTaskMemFree`), `LocalAlloc` (`LocalFree`) or `GlobalAlloc`
/// (`GlobalFree`). A DLL names its imports for each family it uses with
/// [`process_heap!`](crate::process_heap), [`co_task_mem!`](crate::co_task_mem),
/// [`local_mem!`](crate::local_mem) or [`global_mem!`](crate::global_mem).
pub trait Family: 'static {
    /// The family's name, for `Debug`.
    const NAME: &'static str;
    /// The flags that make a block of the family zeroed.
    const ZEROED: u32;
    /// A new block of `len` bytes with `flags` (the family's own: `HEAP_*`,
    /// `LMEM_*`, `GMEM_*`); 0 without memory.
    fn allocate(flags: u32, len: u64) -> u64;
    /// `block` resized to `len` bytes with `flags`; 0, and `block`
    /// unchanged, when it cannot be.
    fn reallocate(block: u64, flags: u32, len: u64) -> u64;
    /// Free `block`.
    fn free(block: u64);
}

/// The process heap's family over a DLL's [`Imports`].
pub struct Process<I>(PhantomData<fn() -> I>);

impl<I: Imports> Family for Process<I> {
    const NAME: &'static str = "HeapBlock";
    const ZEROED: u32 = HEAP_ZERO_MEMORY;
    fn allocate(flags: u32, len: u64) -> u64 {
        I::rtl_allocate_heap(process_heap(), flags, len)
    }
    fn reallocate(block: u64, flags: u32, len: u64) -> u64 {
        I::rtl_reallocate_heap(process_heap(), flags, block, len)
    }
    fn free(block: u64) {
        I::rtl_free_heap(process_heap(), 0, block);
    }
}

/// One block (or, for a moveable family, one handle) that the guest will
/// own (D682 item 1): freed on drop, until [`into_raw`](Self::into_raw)
/// hands it over. [`from_raw`](Self::from_raw) takes one back where the API
/// contract says minwine frees it.
pub struct Block<F: Family> {
    raw: NonZeroU64,
    _family: PhantomData<fn() -> F>,
}

/// A block of the process heap.
pub type HeapBlock<I> = Block<Process<I>>;

impl<F: Family> fmt::Debug for Block<F> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple(F::NAME).field(&self.raw).finish()
    }
}

impl<F: Family> Block<F> {
    /// A block of `len` bytes allocated with `flags`; `None` without
    /// memory.
    pub fn with_flags(flags: u32, len: u64) -> Option<Self> {
        if fits(len) { Self::from_raw(F::allocate(flags, len)) } else { None }
    }

    /// A block of `len` bytes, its contents undefined; `None` without
    /// memory.
    pub fn new(len: u64) -> Option<Self> {
        Self::with_flags(0, len)
    }

    /// A block of `len` zero bytes; `None` without memory.
    pub fn new_zeroed(len: u64) -> Option<Self> {
        Self::with_flags(F::ZEROED, len)
    }

    /// A block holding a copy of `bytes`; `None` without memory.
    pub fn from_bytes(bytes: &[u8]) -> Option<Self> {
        let b = Self::new(bytes.len() as u64)?;
        let at = ptr::GuestPtr::<u8>::new(b.addr());
        for (i, &v) in bytes.iter().enumerate() {
            at.add(i).write(v);
        }
        Some(b)
    }

    /// A block holding `units` and a NUL; `None` without memory.
    pub fn from_units(units: impl Iterator<Item = u16> + Clone) -> Option<Self> {
        let n = units.clone().count() as u64;
        let b = Self::new(2 * (n + 1))?;
        let mut a = b.addr();
        for u in units {
            ptr::write_u16(a, u);
            a += 2;
        }
        ptr::write_u16(a, 0);
        Some(b)
    }

    /// Take ownership of `raw`, a block of this family that the API
    /// contract has minwine free (or that [`into_raw`](Self::into_raw)
    /// handed out); `None` for 0. A value that is not such a block is the
    /// guest's error, and freeing it fails in the family's free function as
    /// it does on Windows.
    pub fn from_raw(raw: u64) -> Option<Self> {
        Some(Block { raw: NonZeroU64::new(raw)?, _family: PhantomData })
    }

    /// Run `f` on `raw`, a block of this family that someone else owns (the
    /// program's, say), without taking it: `f` may resize it in place. The
    /// block's raw value afterwards (a moved fixed block's new address) and
    /// `f`'s result; `None` for 0.
    pub fn borrowed<R>(raw: u64, f: impl FnOnce(&mut Self) -> R) -> Option<(u64, R)> {
        let mut b = core::mem::ManuallyDrop::new(Self::from_raw(raw)?);
        let r = f(&mut b);
        Some((b.raw.get(), r))
    }

    /// The block's guest address (a fixed block), or its handle (a moveable
    /// one).
    pub fn addr(&self) -> u64 {
        self.raw.get()
    }

    /// The start of a fixed block, which a `T` is at.
    pub fn start<T>(&self) -> ptr::GuestPtr<T> {
        ptr::GuestPtr::new(self.addr())
    }

    /// Resize the block to `len` bytes with `flags`; false, and the block
    /// unchanged, when it cannot be.
    pub fn reallocate(&mut self, flags: u32, len: u64) -> bool {
        if !fits(len) {
            return false;
        }
        match NonZeroU64::new(F::reallocate(self.raw.get(), flags, len)) {
            Some(raw) => {
                self.raw = raw;
                true
            }
            None => false,
        }
    }

    /// Hand the block to the guest, which frees it.
    pub fn into_raw(self) -> u64 {
        let raw = self.raw.get();
        core::mem::forget(self);
        raw
    }

    /// The first `T` of a fixed block (D1463).
    pub fn ptr<T>(&self) -> ptr::GuestPtr<T> {
        ptr::GuestPtr::new(self.addr())
    }

    /// [`into_raw`](Self::into_raw) of a fixed block, as the `T`s it holds (D1463).
    pub fn into_ptr<T>(self) -> ptr::GuestPtr<T> {
        ptr::GuestPtr::new(self.into_raw())
    }

    /// [`from_raw`](Self::from_raw) of a fixed block; `None` for NULL (D1463).
    pub fn from_ptr<T>(block: ptr::GuestPtr<T>) -> Option<Self> {
        Self::from_raw(block.addr())
    }
}

impl<F: Family> Drop for Block<F> {
    fn drop(&mut self) {
        F::free(self.raw.get());
    }
}

/// A process-heap block of secrets (key material, a key object, D623):
/// wiped, then freed, on drop, until [`into_raw`](Self::into_raw) stores it
/// in the object that owns it, which takes it back with
/// [`from_raw`](Self::from_raw) and the length it recorded.
pub struct SecretBlock<I: Imports> {
    block: HeapBlock<I>,
    len: u64,
}

impl<I: Imports> fmt::Debug for SecretBlock<I> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SecretBlock").field("addr", &self.block.addr()).field("len", &self.len).finish()
    }
}

impl<I: Imports> SecretBlock<I> {
    /// A block of `len` bytes, its contents undefined; `None` without
    /// memory.
    pub fn new(len: u64) -> Option<Self> {
        Some(SecretBlock { block: HeapBlock::new(len)?, len })
    }

    /// A block of `len` zero bytes; `None` without memory.
    pub fn new_zeroed(len: u64) -> Option<Self> {
        Some(SecretBlock { block: HeapBlock::new_zeroed(len)?, len })
    }

    /// Take back `raw`, a block [`into_raw`](Self::into_raw) stored, whose
    /// first `len` bytes are wiped when it is dropped; `None` for 0.
    pub fn from_raw(raw: u64, len: u64) -> Option<Self> {
        Some(SecretBlock { block: HeapBlock::from_raw(raw)?, len })
    }

    /// The block's guest address.
    pub fn addr(&self) -> u64 {
        self.block.addr()
    }

    /// The start of the block, which a `T` is at.
    pub fn start<T>(&self) -> ptr::GuestPtr<T> {
        self.block.start()
    }

    /// Hand the block to the object that owns it.
    pub fn into_raw(self) -> u64 {
        let raw = self.block.addr();
        // The block too: its owner frees it.
        core::mem::forget(self);
        raw
    }
}

impl<I: Imports> Drop for SecretBlock<I> {
    fn drop(&mut self) {
        wipe(self.block.addr(), self.len);
    }
}

/// A process-heap block holding a copy of `len` bytes of guest memory,
/// for checking a program's data after copying it, so the program cannot
/// change it between the check and the use (D683 item 5). The block is a
/// plain [`HeapBlock`] of exactly `len` bytes (`RtlAllocateHeap` on the
/// process heap, no flags); it is this value's alone, so its bytes can be
/// read as a Rust slice, until [`into_raw`](Self::into_raw) hands it to
/// the object that owns it, which frees it as the [`HeapBlock`] it is
/// (`HeapBlock::from_raw`, `RtlFreeHeap`).
pub struct HeapCopy<I: Imports> {
    block: HeapBlock<I>,
    len: usize,
}

impl<I: Imports> fmt::Debug for HeapCopy<I> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HeapCopy").field("addr", &self.block.addr()).field("len", &self.len).finish()
    }
}

impl<I: Imports> HeapCopy<I> {
    /// A new block of `len` bytes holding the `len` bytes at `src` (a
    /// `memmove`; a bad source faults in the guest, D14); `None` without
    /// memory.
    pub fn copy_in(src: ptr::GuestPtr<u8>, len: u64) -> Option<Self> {
        let block = HeapBlock::new(len)?;
        ptr::copy(block.addr(), src.addr(), len);
        Some(HeapCopy { block, len: len as usize })
    }

    /// The copied bytes.
    pub fn as_slice(&self) -> &[u8] {
        if self.len == 0 {
            return &[];
        }
        // SAFETY: the block holds `len` bytes, all written by `copy_in`,
        // and only this value has its address until `into_raw`: nothing
        // writes them while `self` is borrowed. Bytes need no alignment.
        unsafe { core::slice::from_raw_parts(self.block.addr() as *const u8, self.len) }
    }

    /// The block's guest address.
    pub fn addr(&self) -> u64 {
        self.block.addr()
    }

    /// Hand the block to the object that owns it, which frees it with
    /// `HeapBlock::from_raw`.
    pub fn into_raw(self) -> u64 {
        self.block.into_raw()
    }
}

/// Define a DLL's `CoTaskBlock` over its `CoTaskMemAlloc`,
/// `CoTaskMemRealloc` and `CoTaskMemFree` imports (D682 item 1), in its
/// `imports.rs`; `free: CoTaskMemFree` alone for a DLL that only frees.
/// CoTaskMem has no flags: a zeroed block is cleared after it is
/// allocated.
#[macro_export]
macro_rules! co_task_mem {
    (free: $free:path) => {
        $crate::co_task_mem!(|_n: u64| 0, |_b: u64, _n: u64| 0, $free);
    };
    ($alloc:path, $free:path) => {
        $crate::co_task_mem!($alloc, |_b: u64, _n: u64| 0, $free);
    };
    ($alloc:expr, $realloc:expr, $free:path) => {
        /// This DLL's CoTaskMem imports (D682 item 1).
        #[derive(Clone, Copy, Debug, Default)]
        pub struct CoTaskMem;

        impl $crate::heap::Family for CoTaskMem {
            const NAME: &'static str = "CoTaskBlock";
            const ZEROED: u32 = 1;
            fn allocate(flags: u32, len: u64) -> u64 {
                let b = ($alloc)(len as _);
                if b != 0 && flags & Self::ZEROED != 0 {
                    $crate::ptr::fill(b, len, 0);
                }
                b
            }
            fn reallocate(block: u64, _flags: u32, len: u64) -> u64 {
                ($realloc)(block as _, len as _)
            }
            fn free(block: u64) {
                let _ = $free(block as _);
            }
        }

        #[allow(dead_code)]
        pub type CoTaskBlock = $crate::heap::Block<CoTaskMem>;
    };
}

/// Define a DLL's `LocalBlock` over its `LocalAlloc`, `LocalReAlloc` and
/// `LocalFree` imports (D682 item 1), in its `imports.rs`; `LocalAlloc,
/// LocalFree` for a DLL that does not resize, `free: LocalFree` alone for
/// one that only frees.
#[macro_export]
macro_rules! local_mem {
    (free: $free:path) => {
        $crate::moveable_mem!(LocalMem, LocalBlock, 0x40, |_f: u32, _n: u64| 0, |_b: u64, _n: u64, _f: u32| 0, $free);
    };
    ($alloc:path, $free:path) => {
        $crate::moveable_mem!(LocalMem, LocalBlock, 0x40, $alloc, |_b: u64, _n: u64, _f: u32| 0, $free);
    };
    ($alloc:path, $realloc:path, $free:path) => {
        $crate::moveable_mem!(LocalMem, LocalBlock, 0x40, $alloc, $realloc, $free);
    };
}

/// Define a DLL's `GlobalBlock` over its `GlobalAlloc`, `GlobalReAlloc`
/// and `GlobalFree` imports (D682 item 1), in its `imports.rs`;
/// `GlobalAlloc, GlobalFree` for a DLL that does not resize, `free:
/// GlobalFree` alone for one that only frees.
#[macro_export]
macro_rules! global_mem {
    (free: $free:path) => {
        $crate::moveable_mem!(GlobalMem, GlobalBlock, 0x40, |_f: u32, _n: u64| 0, |_b: u64, _n: u64, _f: u32| 0, $free);
    };
    ($alloc:path, $free:path) => {
        $crate::moveable_mem!(GlobalMem, GlobalBlock, 0x40, $alloc, |_b: u64, _n: u64, _f: u32| 0, $free);
    };
    ($alloc:path, $realloc:path, $free:path) => {
        $crate::moveable_mem!(GlobalMem, GlobalBlock, 0x40, $alloc, $realloc, $free);
    };
}

/// `local_mem!` and `global_mem!`: the two families share their shapes.
#[doc(hidden)]
#[macro_export]
macro_rules! moveable_mem {
    ($family:ident, $block:ident, $zeroed:expr, $alloc:expr, $realloc:expr, $free:path) => {
        /// This DLL's imports of the family (D682 item 1).
        #[derive(Clone, Copy, Debug, Default)]
        pub struct $family;

        impl $crate::heap::Family for $family {
            const NAME: &'static str = stringify!($block);
            const ZEROED: u32 = $zeroed;
            fn allocate(flags: u32, len: u64) -> u64 {
                ($alloc)(flags, len)
            }
            fn reallocate(block: u64, flags: u32, len: u64) -> u64 {
                ($realloc)(block, len, flags)
            }
            fn free(block: u64) {
                let _ = $free(block);
            }
        }

        #[allow(dead_code)]
        pub type $block = $crate::heap::Block<$family>;
    };
}

/// A DLL's virtual memory imports: ntdll's `NtAllocateVirtualMemory` and
/// `NtFreeVirtualMemory`. Implemented by
/// [`virtual_memory!`](crate::virtual_memory).
pub trait PageImports: 'static {
    fn allocate(process: u64, base: u64, size: u64, kind: u32, protect: u32) -> u32;
    fn free(process: u64, base: u64, size: u64, kind: u32) -> u32;
}

const MEM_COMMIT: u32 = 0x1000;
const MEM_RESERVE: u32 = 0x2000;
const MEM_DECOMMIT: u32 = 0x4000;
const MEM_RELEASE: u32 = 0x8000;
const PAGE_READWRITE: u32 = 0x04;

/// Committed read-write pages of the current process (D682 item 1),
/// released (`MEM_RELEASE`) on drop until [`into_raw`](Self::into_raw)
/// hands them over: DIB bits, font files read whole, environment blocks.
pub struct VirtualRegion<I: PageImports> {
    base: NonZeroU64,
    /// The bytes [`commit`](Self::commit) asked for; 0 for a region taken
    /// back with [`from_raw`](Self::from_raw), whose size this value does
    /// not know.
    len: usize,
    _imports: PhantomData<fn() -> I>,
}

impl<I: PageImports> VirtualRegion<I> {
    /// `len` bytes, rounded up to whole pages, zeroed by the kernel; the
    /// status when they cannot be had.
    pub fn commit(len: u64) -> Result<Self, NtStatus> {
        Ok(VirtualRegion {
            base: Self::allocate(0, len, MEM_COMMIT | MEM_RESERVE)?,
            len: len as usize,
            _imports: PhantomData,
        })
    }

    /// Addresses for `len` bytes, of which [`commit_at`](Self::commit_at) makes
    /// parts memory (D1326).
    pub fn reserve(len: u64) -> Result<Self, NtStatus> {
        Ok(VirtualRegion { base: Self::allocate(0, len, MEM_RESERVE)?, len: 0, _imports: PhantomData })
    }

    fn allocate(mut base: u64, len: u64, kind: u32) -> Result<NonZeroU64, NtStatus> {
        if !fits(len) {
            return Err(NtStatus::NO_MEMORY);
        }
        let mut size = len;
        let s = I::allocate(
            nt_types::Handle::CURRENT_PROCESS.0,
            ptr::addr_of(&mut base),
            ptr::addr_of(&mut size),
            kind,
            PAGE_READWRITE,
        );
        if s != 0 {
            return Err(NtStatus(s));
        }
        // A success with no base is the kernel's error: nothing to free.
        NonZeroU64::new(base).ok_or(NtStatus::NO_MEMORY)
    }

    /// Commit the pages of `len` bytes from `offset` on; those that were
    /// decommitted or never committed are zero.
    pub fn commit_at(&self, offset: u64, len: u64) -> Result<(), NtStatus> {
        Self::allocate(self.base.get() + offset, len, MEM_COMMIT).map(|_| ())
    }

    /// Give back the pages of `len` bytes from `offset` on, but not their
    /// addresses.
    pub fn decommit_at(&self, offset: u64, len: u64) -> Result<(), NtStatus> {
        Self::free(self.base.get() + offset, len, MEM_DECOMMIT)
    }

    fn free(mut base: u64, mut size: u64, kind: u32) -> Result<(), NtStatus> {
        let process = nt_types::Handle::CURRENT_PROCESS.0;
        match I::free(process, ptr::addr_of(&mut base), ptr::addr_of(&mut size), kind) {
            0 => Ok(()),
            s => Err(NtStatus(s)),
        }
    }

    /// Release the region, as a drop does, and say whether that worked.
    pub fn release(self) -> Result<(), NtStatus> {
        Self::free(self.into_raw(), 0, MEM_RELEASE)
    }

    /// Take ownership of the region at `base`, one that
    /// [`into_raw`](Self::into_raw) handed out (or that the API contract
    /// has minwine release); `None` for 0.
    pub fn from_raw(base: u64) -> Option<Self> {
        Some(VirtualRegion { base: NonZeroU64::new(base)?, len: 0, _imports: PhantomData })
    }

    /// The region's first byte.
    pub fn addr(&self) -> u64 {
        self.base.get()
    }

    /// The `len` bytes [`commit`](Self::commit) asked for, to fill before
    /// [`into_raw`](Self::into_raw) publishes the region (empty for one
    /// taken back with [`from_raw`](Self::from_raw)).
    pub fn as_mut_bytes(&mut self) -> &mut [u8] {
        if self.len == 0 {
            return &mut [];
        }
        // SAFETY: `commit` committed at least `len` read-write bytes at
        // `base`, zeroed by the kernel, and they stay committed until this
        // value drops. The region is minwine's and unpublished: until
        // `into_raw` only this value owns it, and its address leaves it
        // only through `addr` for a call that has returned (no program or
        // other thread keeps it), so nothing else reads or writes it while
        // `self` is mutably borrowed. Bytes need no alignment.
        unsafe { core::slice::from_raw_parts_mut(self.base.get() as *mut u8, self.len) }
    }

    /// Hand the region over; [`from_raw`](Self::from_raw) takes it back.
    pub fn into_raw(self) -> u64 {
        let base = self.base.get();
        core::mem::forget(self);
        base
    }
}

impl<I: PageImports> Drop for VirtualRegion<I> {
    fn drop(&mut self) {
        let _ = Self::free(self.base.get(), 0, MEM_RELEASE);
    }
}

impl<I: PageImports> fmt::Debug for VirtualRegion<I> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "VirtualRegion({:#x})", self.base)
    }
}

/// Define a DLL's `VirtualRegion` over its `NtAllocateVirtualMemory` and
/// `NtFreeVirtualMemory` (D682 item 1), in its `imports.rs`.
#[macro_export]
macro_rules! virtual_memory {
    ($alloc:path, $free:path) => {
        /// This DLL's virtual memory imports (D682 item 1).
        #[derive(Clone, Copy, Debug, Default)]
        pub struct PageImports;

        impl $crate::heap::PageImports for PageImports {
            fn allocate(process: u64, base: u64, size: u64, kind: u32, protect: u32) -> u32 {
                // On i686 the pointer-sized arguments are 32-bit (D1127); `base`
                // and `size` name `u64` slots, whose low halves 32-bit code's
                // `PVOID` and `SIZE_T` are. `as _` fits both an import's
                // wrapper (`u64` slots) and ntdll's own stubs (`Ptr`, D1133).
                $alloc(process as _, base as _, 0, size as _, kind, protect)
            }
            fn free(process: u64, base: u64, size: u64, kind: u32) -> u32 {
                $free(process as _, base as _, size as _, kind)
            }
        }

        #[allow(dead_code)]
        pub type VirtualRegion = $crate::heap::VirtualRegion<PageImports>;
    };
}
