//! comdlg32's guest-pointer boundary: guest_common's helpers, and the one
//! place a dialog's own state is reached from the address user32 keeps for
//! it (D753 §2).

use alloc::boxed::Box;

pub use guest_common::ptr::*;

use crate::imports::ProcessHeap;

/// The `T` at `addr`: a value of comdlg32's own that the function running a
/// dialog keeps alive until the dialog has ended (a leaked box in the
/// dialog's `DWLP_USER`, or a value on that function's stack that the
/// dialog's host refers to). Only the dialog's thread reaches it, through
/// this shared reference; what changes in it changes only through a
/// `Cell` or `RefCell` inside it, a `RefCell` borrowed for no longer than a
/// step that calls neither the program nor user32.
pub fn leaked<'a, T>(addr: u64) -> &'a T {
    // SAFETY: `addr` is the address of a live `T` that its owner keeps
    // (and does not move or mutate except through cells) until the dialog
    // ended: `DialogBoxIndirectParamW` has returned, so no message reaches
    // the dialog procedure any more. Every reference made here is shared.
    unsafe { &*(addr as *const T) }
}

/// The box [`leaked`]'s owner leaked with `Box::into_raw_with_allocator`,
/// back, once the dialog has ended.
pub fn unleak<T>(raw: *mut T, heap: ProcessHeap) -> Box<T, ProcessHeap> {
    // SAFETY: `raw` and `heap` are what `into_raw_with_allocator` gave for
    // a box of `T` on the process heap; the dialog that reached it has
    // ended, so no reference made by `leaked` outlives this.
    unsafe { Box::from_raw_in(raw, heap) }
}
