//! Functions imported from our ntdll.dll (D907): the object behind an ICMP
//! handle; the process heap a MIB table lives in (D958). On a host `cargo check` there is nothing to link, so the
//! wrappers are compiled to a fail-fast there.

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn NtCreateEvent(handle: u64, access: u32, oa: u64, kind: u32, initial: u8) -> u32;
    fn NtClose(handle: u64) -> u32;
    fn RtlNtStatusToDosError(status: u32) -> u32;
    fn RtlAllocateHeap(heap: u64, flags: u32, size: u64) -> u64;
    fn RtlFreeHeap(heap: u64, flags: u32, block: u64) -> u32;
}

// The process heap's blocks: a MIB table this DLL hands out (D958).
guest_common::process_heap!(RtlAllocateHeap, RtlFreeHeap);
