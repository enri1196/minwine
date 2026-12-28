//! shcore's guest-pointer boundary: guest_common's helpers, texts and blocks that
//! are measured before they are copied, and the box that a new thread is given.

use alloc::boxed::Box;

pub use guest_common::ptr::*;

use crate::imports::ProcessHeap;

/// The bytes of the ANSI text at `p`, without its NUL.
pub fn ansi_str(p: GuestPtr<u8>) -> GuestSlice<u8> {
    GuestSlice::new(p, strlen(p.addr())) // raw-address: guest_common measures by number
}

/// `from` over what is at `to`, which has room for it.
pub fn put<T>(to: GuestPtr<T>, from: GuestSlice<T>) {
    copy(to.addr(), from.ptr().addr(), from.byte_len() as u64); // raw-address: guest_common copies by number
}

/// Read a byte of every page of `s`: a bad address faults here, and not where
/// something is half done.
pub fn touch(s: GuestSlice<u8>) {
    const PAGE: usize = 4096;
    for page in s.chunks(PAGE) {
        page.ptr().read_once();
        page.ptr().add(page.len() - 1).read_once();
    }
}

/// What `b` owns is the new thread's, which takes it back with [`unleak`].
pub fn leak<T>(b: Box<T, ProcessHeap>) -> GuestPtr<T> {
    let (raw, _heap) = Box::into_raw_with_allocator(b);
    GuestPtr::new(raw as u64) // raw-address: the box itself
}

/// The box that [`leak`] gave, back: once.
pub fn unleak<T>(p: GuestPtr<T>) -> Box<T, ProcessHeap> {
    let raw = p.addr() as *mut T; // raw-address: the box itself
    // SAFETY: `p` is what `leak` made of a box of `T` on the process heap, whose
    // allocator has no state. Either the new thread takes it back, at its start, or
    // the function that could not start one does.
    unsafe { Box::from_raw_in(raw, ProcessHeap::new()) }
}

// SAFETY: `#[repr(C)]` with addresses, a handle and integers: any bit pattern is one.
unsafe impl Pod for crate::thread::ThreadRef {}
