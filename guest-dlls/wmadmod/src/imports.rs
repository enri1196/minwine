//! Functions imported from our ntdll.dll and mfplat.dll, through the import
//! libraries guest-build generates from their `exports.def`.

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn RtlAcquireSRWLockExclusive(lock: Ptr) -> ();
    fn RtlAcquireSRWLockShared(lock: Ptr) -> ();
    fn RtlAllocateHeap(heap: Ptr, flags: u32, size: Ptr) -> Ptr as wide;
    fn RtlFreeHeap(heap: Ptr, flags: u32, ptr: Ptr) -> u8;
    fn RtlReleaseSRWLockExclusive(lock: Ptr) -> ();
    fn RtlReleaseSRWLockShared(lock: Ptr) -> ();
}

guest_common::imports! { "minwine_mfplat", raw_mfplat;
    fn MFCreateMediaType(out: (crate::GuestPtr<crate::GuestPtr<guest_common::com::IMFMediaType>>)) -> u32;
}

guest_common::process_heap!(RtlAllocateHeap, RtlFreeHeap);
guest_common::srw_locks!(
    RtlAcquireSRWLockExclusive,
    RtlReleaseSRWLockExclusive,
    RtlAcquireSRWLockShared,
    RtlReleaseSRWLockShared
);
