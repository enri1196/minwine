//! minwine's allocators and allocation owners in the guest DLLs (D673
//! items 1 to 3).
//!
//! - [`ProcessHeap`]: blocks of the process heap, for minwine's own state:
//!   `Box<T, ProcessHeap>`, `Vec<T, ProcessHeap>`.
//! - [`SecretHeap`]: the same blocks, wiped before they are freed, for key
//!   material (D623).
//! - [`HeapBlock`]: one raw process-heap block that the guest will receive
//!   and free with `HeapFree` (or `CoTaskMemFree`: minwine's CoTaskMem is
//!   the process heap with flags 0, D318). It frees itself on drop until
//!   [`HeapBlock::into_raw`] hands it over.
//!
//! guest-common is linked into ntdll.dll too, so it cannot import ntdll's
//! heap functions itself: each DLL names its own two imports once with
//! [`process_heap!`](crate::process_heap), which defines the DLL's
//! `ProcessHeap`, `SecretHeap` and `HeapBlock` over them. The layout logic
//! (over-alignment, zeroing, reallocation, the wipe) is `heap_core`'s,
//! tested on the host.
//!
//! rustc requires a `#[global_allocator]` in any DLL that links `alloc`,
//! even when every allocation names its allocator, so such a DLL installs
//! [`explicit_allocators_only!`](crate::explicit_allocators_only): a global
//! allocator that never allocates (D673 item 3).

use core::alloc::{AllocError, Allocator, GlobalAlloc, Layout};
use core::fmt;
use core::marker::PhantomData;
use core::num::NonZeroU64;
use core::ptr::NonNull;

use heap_core::{Free, RawHeap};
use nt_types::NtStatus;
use nt_types::layout::{peb, teb};

use crate::ptr;

/// `HEAP_ZERO_MEMORY`.
const HEAP_ZERO_MEMORY: u32 = 0x8;

/// A DLL's heap imports: ntdll's `RtlAllocateHeap` and `RtlFreeHeap`.
/// Implemented by [`process_heap!`](crate::process_heap).
pub trait Imports: 'static {
    fn rtl_allocate_heap(heap: u64, flags: u32, size: u64) -> u64;
    fn rtl_free_heap(heap: u64, flags: u32, block: u64);
}

/// The process heap's handle (`PEB.ProcessHeap`).
pub fn process_heap() -> u64 {
    ptr::read_u64(ptr::read_u64(ptr::teb() + teb::PEB as u64) + peb::PROCESS_HEAP as u64)
}

/// [`RawHeap`] over a DLL's imports and guest memory.
struct Raw<I>(PhantomData<fn() -> I>);

impl<I: Imports> RawHeap for Raw<I> {
    fn alloc(&self, size: u64, zeroed: bool) -> u64 {
        I::rtl_allocate_heap(process_heap(), if zeroed { HEAP_ZERO_MEMORY } else { 0 }, size)
    }
    fn free(&self, block: u64) {
        I::rtl_free_heap(process_heap(), 0, block);
    }
    fn wipe(&self, addr: u64, len: u64) {
        let mut a = addr;
        while a < addr + len {
            // Volatile: the bytes are about to be freed, and the compiler
            // must not drop the writes as dead (D586's rule for secrets).
            ptr::write_u8(a, 0);
            a += 1;
        }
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

/// Blocks of the process heap for minwine's own state (D673 item 2).
pub struct ProcessHeap<I>(PhantomData<fn() -> I>);

allocator!(ProcessHeap, Free::Plain);

/// Blocks of the process heap wiped before they are freed, for secrets
/// (D623, D673 item 2).
pub struct SecretHeap<I>(PhantomData<fn() -> I>);

allocator!(SecretHeap, Free::Wiped);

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

/// The global allocator of a DLL that uses `alloc` with explicit
/// allocators only (D673 item 3): it never allocates. Anything that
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

/// Install [`Refuse`] as the DLL's global allocator (D673 item 3). Once,
/// in the crate root of a DLL that uses `alloc`.
#[macro_export]
macro_rules! explicit_allocators_only {
    () => {
        #[global_allocator]
        static EXPLICIT_ALLOCATORS_ONLY: $crate::heap::Refuse = $crate::heap::Refuse;
    };
}

/// Define the DLL's heap types over its two heap imports (D673 item 2):
/// `HeapImports`, and the aliases `ProcessHeap`, `SecretHeap` and
/// `HeapBlock`. Invoked once, in the DLL's `imports.rs`, with the paths of
/// its `RtlAllocateHeap` and `RtlFreeHeap`.
#[macro_export]
macro_rules! process_heap {
    ($alloc:path, $free:path) => {
        /// This DLL's heap imports (D673 item 2).
        #[derive(Clone, Copy, Debug, Default)]
        pub struct HeapImports;

        impl $crate::heap::Imports for HeapImports {
            fn rtl_allocate_heap(heap: u64, flags: u32, size: u64) -> u64 {
                $alloc(heap, flags, size)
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
    };
}

/// One raw block of the process heap that the guest will own (D673 item
/// 1): freed on drop, until [`into_raw`](Self::into_raw) hands it over.
pub struct HeapBlock<I: Imports> {
    addr: NonZeroU64,
    len: u64,
    _imports: PhantomData<fn() -> I>,
}

impl<I: Imports> fmt::Debug for HeapBlock<I> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HeapBlock").field("addr", &self.addr).field("len", &self.len).finish()
    }
}

impl<I: Imports> HeapBlock<I> {
    fn with_flags(len: u64, flags: u32) -> Option<Self> {
        let addr = NonZeroU64::new(I::rtl_allocate_heap(process_heap(), flags, len))?;
        Some(HeapBlock { addr, len, _imports: PhantomData })
    }

    /// `RtlAllocateHeap(ProcessHeap, 0, len)`; `None` if it fails.
    pub fn new(len: u64) -> Option<Self> {
        Self::with_flags(len, 0)
    }

    /// As [`new`](Self::new), with `HEAP_ZERO_MEMORY`.
    pub fn new_zeroed(len: u64) -> Option<Self> {
        Self::with_flags(len, HEAP_ZERO_MEMORY)
    }

    /// The block's guest address.
    pub fn addr(&self) -> u64 {
        self.addr.get()
    }

    /// The size it was allocated with.
    pub fn len(&self) -> u64 {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// The block's bytes. Nobody else has its address until
    /// [`into_raw`](Self::into_raw), so the view is exclusive.
    pub fn bytes_mut(&mut self) -> &mut [u8] {
        // SAFETY: the block is a live heap block of `len` bytes that this
        // value owns; its address has not been handed out (`into_raw`
        // consumes the value), and the borrow of `self` keeps the view from
        // outliving the block or aliasing another view of it.
        unsafe { core::slice::from_raw_parts_mut(self.addr.get() as *mut u8, self.len as usize) }
    }

    /// Hand the block to the guest, which frees it.
    pub fn into_raw(self) -> u64 {
        let addr = self.addr.get();
        core::mem::forget(self);
        addr
    }
}

impl<I: Imports> Drop for HeapBlock<I> {
    fn drop(&mut self) {
        I::rtl_free_heap(process_heap(), 0, self.addr.get());
    }
}
