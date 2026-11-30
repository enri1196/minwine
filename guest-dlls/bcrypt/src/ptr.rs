//! bcrypt.dll's guest-memory boundary (D581 item 1, D586 item 6):
//! guest_common's helpers, and typed views of a hash state inside an
//! object buffer, the only `unsafe` Task 36 adds.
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
