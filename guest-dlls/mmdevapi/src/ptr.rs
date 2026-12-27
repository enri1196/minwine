//! mmdevapi's guest-pointer boundary: guest_common's helpers, and the capture
//! packet's view (D688 rule 7).

pub use guest_common::ptr::*;

/// Run `f` on the capture packet READ has just written into a client's
/// buffer: the `len` bytes at `packet`, as the mutable slice
/// `wasapi::client::scale` applies the volumes to in place. D688 rule 7's
/// named hot path "mmdevapi `read_packet`": every capture packet, up to the
/// buffer's capacity times the block size, which a copy in and out would
/// double. Only for that call; the slice does not outlive `f`.
pub fn capture_packet<R>(packet: GuestPtr<u8>, len: usize, f: impl FnOnce(&mut [u8]) -> R) -> R {
    // SAFETY: `packet` is a client's buffer, a block of the process heap the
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
    f(unsafe { GuestSlice::new(packet, len).as_mut_unchecked() })
}
