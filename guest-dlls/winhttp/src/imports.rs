//! Functions imported from our ntdll.dll and kernelbase.dll, through the
//! import libraries guest-build generates from their `exports.def`.
//!
//! Each import gets a safe wrapper of the same name: the arguments are
//! integers, handles and guest pointers. On a host `cargo check` there is
//! nothing to link, so the wrappers are compiled to a fail-fast there.

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn RtlAllocateHeap(heap: Ptr, flags: u32, size: Ptr) -> u64;
    fn RtlFreeHeap(heap: Ptr, flags: u32, ptr: Ptr) -> u8;
    fn RtlAcquireSRWLockShared(lock: Ptr) -> ();
    fn RtlReleaseSRWLockShared(lock: Ptr) -> ();
    fn RtlAcquireSRWLockExclusive(lock: Ptr) -> ();
    fn RtlReleaseSRWLockExclusive(lock: Ptr) -> ();
    fn NtCreateEvent(
        event: (crate::ptr::GuestPtr<crate::handle::Handle>), access: u32,
        attributes: (crate::ptr::GuestPtr<nt_types::abi::ObjectAttributes>), event_type: u32, initial: u8,
    ) -> u32;
    fn NtSetEvent(event: (crate::handle::Handle), previous: (crate::ptr::GuestPtr<i32>)) -> u32;
    fn NtWaitForSingleObject(
        handle: (crate::handle::Handle), alertable: u8, timeout: (crate::ptr::GuestPtr<i64>),
    ) -> u32;
    fn NtClose(handle: (crate::handle::Handle)) -> u32;
}

guest_common::imports! { "minwine_kernelbase", raw_kernelbase;
    fn CreateThread(
        sa: (crate::ptr::GuestPtr<nt_types::abi::SecurityAttributes>), stack: Ptr, start: Ptr,
        event: (crate::handle::Handle), flags: u32, tid: (crate::ptr::GuestPtr<u32>),
    ) -> crate::handle::Handle;
    fn GetCurrentThreadId() -> u32;
}

// winhttp.dll's ProcessHeap over the two heap imports above (D682 item 2):
// its handle objects, scratch buffers and copies of request bodies.
guest_common::process_heap!(RtlAllocateHeap, RtlFreeHeap);

// Its RwLock, for what stays locked across a call of the host (D1335).
guest_common::srw_locks!(
    RtlAcquireSRWLockExclusive,
    RtlReleaseSRWLockExclusive,
    RtlAcquireSRWLockShared,
    RtlReleaseSRWLockShared
);
