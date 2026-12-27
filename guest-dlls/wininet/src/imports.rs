//! Functions imported from our ntdll.dll, through the import library
//! guest-build generates from its `exports.def` (D835).
//!
//! Each import gets a safe wrapper of the same name: the arguments are
//! integers and guest pointers. On a host `cargo check` there is nothing to
//! link, so the wrappers are compiled to a fail-fast there.

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn RtlMultiByteToUnicodeN(
        to: (crate::ptr::GuestPtr<u16>), max_bytes: u32, bytes: (crate::ptr::GuestPtr<u32>),
        from: (crate::ptr::GuestPtr<u8>), from_bytes: u32,
    ) -> u32;
    fn RtlUnicodeToMultiByteN(
        to: (crate::ptr::GuestPtr<u8>), max_bytes: u32, bytes: (crate::ptr::GuestPtr<u32>),
        from: (crate::ptr::GuestPtr<u16>), from_bytes: u32,
    ) -> u32;
    fn RtlAcquireSRWLockShared(lock: Ptr) -> ();
    fn RtlReleaseSRWLockShared(lock: Ptr) -> ();
    fn RtlAcquireSRWLockExclusive(lock: Ptr) -> ();
    fn RtlReleaseSRWLockExclusive(lock: Ptr) -> ();
}

/// Its handle objects and scratch buffers.
pub(crate) use http_host::ProcessHeap;

// Its RwLock, for what stays locked across a call of the host (D1335).
guest_common::srw_locks!(
    RtlAcquireSRWLockExclusive,
    RtlReleaseSRWLockExclusive,
    RtlAcquireSRWLockShared,
    RtlReleaseSRWLockShared
);
