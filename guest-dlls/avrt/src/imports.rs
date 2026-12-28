//! Functions imported from our ntdll.dll: the heap and the lock of the list of
//! associations. On a host `cargo check` there is nothing to link, so the
//! wrappers are compiled to a fail-fast there.

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn RtlAllocateHeap(heap: Ptr, flags: u32, size: Ptr) -> Ptr as wide; // raw-address: guest-common's process_heap! passes numbers
    fn RtlFreeHeap(heap: Ptr, flags: u32, block: Ptr) -> u32; // raw-address: guest-common's process_heap! passes numbers
    fn RtlAcquireSRWLockExclusive(lock: Ptr) -> (); // raw-address: guest-common's srw_locks! passes the lock's address
    fn RtlReleaseSRWLockExclusive(lock: Ptr) -> (); // raw-address: guest-common's srw_locks! passes the lock's address
    fn RtlAcquireSRWLockShared(lock: Ptr) -> (); // raw-address: guest-common's srw_locks! passes the lock's address
    fn RtlReleaseSRWLockShared(lock: Ptr) -> (); // raw-address: guest-common's srw_locks! passes the lock's address
}

guest_common::process_heap!(RtlAllocateHeap, RtlFreeHeap);

guest_common::srw_locks!(
    RtlAcquireSRWLockExclusive,
    RtlReleaseSRWLockExclusive,
    RtlAcquireSRWLockShared,
    RtlReleaseSRWLockShared
);
