//! comdlg32's guest-pointer boundary: guest_common's helpers, and the one
//! place comdlg32's own values are reached from the addresses it handed
//! out: a dialog's state, from what user32 keeps for the dialog (D753 §2),
//! and a COM object, from the `this` the program passes back.

use alloc::boxed::Box;

pub use guest_common::ptr::*;

use crate::imports::ProcessHeap;

/// The `T` at `addr`, a value of comdlg32's own that its owner keeps alive
/// while the reference is used:
/// - a dialog's state that the function running the dialog keeps until
///   the dialog has ended (a leaked box the dialog's window refers to, or
///   a value on that function's stack that the dialog's host refers to),
///   or a value on a function's stack that a callback it runs is given;
/// - a COM object (`com.rs`) that a `handles::Table` owns, found live in
///   it just before (D682 item 6). The table gives it up only at its last
///   `Release`, so a stale or forged `this` finds nothing instead.
///
/// Only shared references are made; what changes in the value changes
/// only through a `Cell`, an atomic or a `RefCell` inside it, a `RefCell`
/// borrowed for no longer than a step that calls neither the program nor
/// user32.
pub fn leaked<'a, T>(addr: u64) -> &'a T {
    // SAFETY: `addr` is the address of a live `T` that its owner keeps
    // (and does not move or mutate except through cells) while the
    // reference is used: a dialog's state until `DialogBoxIndirectParamW`
    // has returned, so no message reaches the dialog procedure any more (a
    // callback's value until the call that runs the callback returns); a
    // COM object until its table removes it at the last `Release`, which
    // the program makes after its last call (a program that calls an
    // object on one thread while releasing it for the last time on another
    // breaks COM's own rules). Every reference made here is shared.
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
