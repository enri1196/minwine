//! mmdevapi's guest-pointer boundary: guest_common's helpers, a function's
//! address for a vtable, the one guest call with a float argument, the
//! typed view of the DLL's own session table (D489), and the capture
//! packet's view (D688 rule 7).

pub use guest_common::ptr::*;

/// `HRESULT (WINAPI *)(void *, float, BOOL, LPCGUID)`:
/// `IAudioSessionEvents::OnSimpleVolumeChanged`, whose float goes in XMM1
/// under the Win64 convention, which [`call4`]'s integer arguments would
/// not do.
pub type OnSimpleVolumeChanged = extern "system" fn(u64, f32, u32, u64) -> u64;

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

/// The capture packet READ has just written into a client's buffer: the
/// `len` bytes at `addr`, as the mutable slice `wasapi::client::scale`
/// applies the volumes to in place. D688 rule 7's named hot path "mmdevapi
/// `read_packet`": every capture packet, up to the buffer's capacity times
/// the block size, which a copy in and out would double. Only for that
/// call.
pub fn capture_packet<'a>(addr: u64, len: usize) -> &'a mut [u8] {
    // SAFETY: `addr` is a client's buffer, a block of the process heap the
    // client owns until its last Release, and `len` is at most what READ
    // wrote into it (frames read times the block size, within the capacity
    // it was sized for). The caller holds the client's SRW lock, under
    // which alone minwine reads and writes the buffer, and calls this only
    // when no packet is checked out (`CaptureGet::Read`): the program has
    // the buffer's address from an earlier GetBuffer but may touch the
    // bytes only between that GetBuffer and its ReleaseBuffer (the
    // IAudioCaptureClient contract), so nothing else reads or writes them
    // while the slice lives, which ends before the lock is released. Bytes
    // need no alignment.
    unsafe { GuestSlice::new(GuestPtr::<u8>::new(addr), len).as_mut_unchecked() }
}
