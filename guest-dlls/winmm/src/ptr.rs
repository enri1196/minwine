//! winmm's guest-pointer boundary: guest_common's helpers, a function's
//! address, and the typed views of the DLL's own tables (D505 item 2).

pub use guest_common::ptr::*;

/// The guest address of a function of the DLL.
pub fn fn_addr(f: *const ()) -> u64 {
    f as u64
}

/// Write `v` into the DLL's own zeroed heap block at `addr` (a table, made
/// once at attach).
pub fn init<T>(addr: u64, v: T) {
    // SAFETY: `addr` is a block of the process heap the DLL allocated with
    // at least `size_of::<T>()` bytes, 16-aligned (enough for `T`'s plain
    // integer fields), and nothing else refers to it yet.
    unsafe { core::ptr::write(addr as *mut T, v) }
}

/// The value [`init`] wrote at `addr`. The caller holds the SRW lock that
/// guards it, so this is the only reference while it lives.
pub fn obj<'a, T>(addr: u64) -> &'a mut T {
    // SAFETY: `addr` was written by `init::<T>` and is never freed; the
    // DLL's lock around every use makes the reference exclusive.
    unsafe { &mut *(addr as *mut T) }
}

/// Call `f(this, level, ctx)`: `ISimpleAudioVolume::SetMasterVolume`, whose
/// `float` goes in XMM1, which the integer call helpers do not set.
pub fn call_level(f: u64, this: u64, level: f32, ctx: u64) -> u32 {
    // SAFETY: `f` is SetMasterVolume of an object our mmdevapi.dll made,
    // with this signature in the Win64 convention.
    let g = unsafe { core::mem::transmute::<u64, extern "system" fn(u64, f32, u64) -> u32>(f) };
    g(this, level, ctx)
}
