//! mmdevapi's guest-pointer boundary: guest_common's helpers, a function's
//! address for a vtable, the one guest call with a float argument, the
//! owner of the DLL's own session table (D489), and the capture packet's
//! view (D688 rule 7).

use core::sync::atomic::{AtomicPtr, AtomicU64, Ordering};

use alloc::boxed::Box;

use nt_types::abi::PropertyKey;
#[cfg(target_pointer_width = "32")]
use nt_types::{Ptr, narrow};

pub use guest_common::ptr::*;

use crate::imports::{self as k, ProcessHeap};

/// `HRESULT (WINAPI *)(void *, float, BOOL, LPCGUID)`:
/// `IAudioSessionEvents::OnSimpleVolumeChanged`, whose float goes in XMM1
/// under the Win64 convention, which [`call4`]'s integer arguments would
/// not do.
pub type OnSimpleVolumeChanged = extern "system" fn(nt_types::Ptr, f32, u32, nt_types::Ptr) -> u32;

/// `IMMNotificationClient::OnPropertyValueChanged(this, id, key)`. The
/// `PROPERTYKEY` is passed by value: a pointer to a copy under the Win64
/// convention (D490 item 2), its 20 bytes on the stack under stdcall
/// (D1129).
#[cfg(target_pointer_width = "64")]
pub fn property_changed(method: u64, client: u64, id: u64, key: &PropertyKey) {
    let mut key = *key;
    call3(method, client, id, addr_of(&mut key));
    core::hint::black_box(&key);
}

/// As the Win64 one, with the key as five stack arguments.
#[cfg(target_pointer_width = "32")]
pub fn property_changed(method: u64, client: u64, id: u64, key: &PropertyKey) {
    type Seven = extern "system" fn(Ptr, Ptr, u32, u32, u32, u32, u32) -> u32;
    let g = key.fmtid;
    let [a, b, c, d, e, f, g8, h] = g.data4;
    GuestFn::<Seven>::new(method).call((
        narrow(client),
        narrow(id),
        g.data1,
        u32::from(g.data2) | u32::from(g.data3) << 16,
        u32::from_le_bytes([a, b, c, d]),
        u32::from_le_bytes([e, f, g8, h]),
        key.pid,
    ));
}

/// A `T` of the DLL's own on the process heap for the rest of the process,
/// once [`init`](Self::init) boxed it, reached only under its SRW lock:
/// the session table (winmm's `ptr::Locked` is the same owner). A
/// reference to it lives only as long as [`with`](Self::with)'s closure.
pub struct Locked<T> {
    lock: AtomicU64,
    value: AtomicPtr<T>,
}

impl<T: Send> Default for Locked<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T: Send> Locked<T> {
    pub const fn new() -> Locked<T> {
        Locked { lock: AtomicU64::new(0), value: AtomicPtr::new(core::ptr::null_mut()) }
    }

    /// Box `v` on the process heap and keep it (at attach, once); false
    /// without memory.
    pub fn init(&self, v: T) -> bool {
        match guest_common::try_box!(v, ProcessHeap::new()) {
            Ok(b) => {
                self.value.store(core::ptr::from_mut(Box::leak(b)), Ordering::Release);
                true
            }
            Err(_) => false,
        }
    }

    /// Run `f` on the `T` under the SRW lock.
    pub fn with<R>(&self, f: impl FnOnce(&mut T) -> R) -> R {
        let lock = core::ptr::from_ref(&self.lock) as u64;
        k::RtlAcquireSRWLockExclusive(lock);
        let p = self.value.load(Ordering::Acquire);
        assert!(!p.is_null(), "mmdevapi: the session table used before the attach made it");
        // SAFETY: `p` is the leaked box `init` stored, never freed, and the
        // SRW lock held from here to the release makes this the only
        // reference to it; it does not outlive `f`.
        let r = f(unsafe { &mut *p });
        k::RtlReleaseSRWLockExclusive(lock);
        r
    }
}

/// Run `f` on the capture packet READ has just written into a client's
/// buffer: the `len` bytes at `addr`, as the mutable slice
/// `wasapi::client::scale` applies the volumes to in place. D688 rule 7's
/// named hot path "mmdevapi `read_packet`": every capture packet, up to the
/// buffer's capacity times the block size, which a copy in and out would
/// double. Only for that call; the slice does not outlive `f`.
pub fn capture_packet<R>(addr: u64, len: usize, f: impl FnOnce(&mut [u8]) -> R) -> R {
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
    f(unsafe { GuestSlice::new(GuestPtr::<u8>::new(addr), len).as_mut_unchecked() })
}
