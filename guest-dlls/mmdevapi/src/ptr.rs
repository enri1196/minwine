//! mmdevapi's guest-pointer boundary: guest_common's helpers, a function's
//! address for a vtable, the one guest call with a float argument, and the
//! typed view of the DLL's own session table (D489).

pub use guest_common::ptr::*;

/// The guest address of a function of the DLL.
pub fn fn_addr(f: *const ()) -> u64 {
    f as u64
}

/// Call guest code at `f` as `HRESULT (WINAPI *)(void *, float, BOOL,
/// LPCGUID)`: `IAudioSessionEvents::OnSimpleVolumeChanged`, whose float
/// goes in XMM1 under the Win64 convention, which [`call4`]'s integer
/// arguments would not do.
pub fn call_simple_volume(f: u64, this: u64, level: f32, mute: u32, ctx: u64) -> u64 {
    // SAFETY: `f` is the method of an object the program registered; the
    // program's contract is the method's documented signature, which this
    // type is, as on Windows.
    let g = unsafe { core::mem::transmute::<u64, extern "system" fn(u64, f32, u32, u64) -> u64>(f) };
    g(this, level, mute, ctx)
}

/// Write `v` into the DLL's own zeroed heap block at `addr` (the session
/// table, made once at attach).
pub fn init<T>(addr: u64, v: T) {
    // SAFETY: `addr` is a block of the process heap the DLL allocated with
    // at least `size_of::<T>()` bytes, 16-aligned (the heap's alignment is
    // enough for `T`'s plain integer and float fields), and nothing else
    // refers to it yet.
    unsafe { core::ptr::write(addr as *mut T, v) }
}

/// The value [`init`] wrote at `addr`. The caller holds the lock that
/// guards it, so this is the only reference while it lives.
pub fn obj<'a, T>(addr: u64) -> &'a mut T {
    // SAFETY: `addr` was written by `init::<T>` and is never freed; the
    // DLL's SRW lock around every use makes the reference exclusive.
    unsafe { &mut *(addr as *mut T) }
}
