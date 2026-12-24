//! Functions imported from our ntdll.dll (D907): the object behind an ICMP
//! handle; the process heap a MIB table lives in (D958). On a host `cargo check` there is nothing to link, so the
//! wrappers are compiled to a fail-fast there.

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn NtCreateEvent(handle: Ptr, access: u32, oa: Ptr, kind: u32, initial: u8) -> u32;
    fn NtClose(handle: SPtr) -> u32;
    fn RtlNtStatusToDosError(status: u32) -> u32;
    fn RtlAllocateHeap(heap: Ptr, flags: u32, size: Ptr) -> u64;
    fn RtlFreeHeap(heap: Ptr, flags: u32, block: Ptr) -> u32;
}

// The process heap's blocks: a MIB table this DLL hands out (D958).
guest_common::process_heap!(RtlAllocateHeap, RtlFreeHeap);
