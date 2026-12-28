//! Functions imported from our ntdll.dll: the process heap that a MIB table lives
//! in (D958), and what an ICMP handle points to (D1442). On a host
//! `cargo check` there is nothing to link, so the wrappers are compiled to a
//! fail-fast there.

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn RtlAllocateHeap(heap: Ptr, flags: u32, size: Ptr) -> Ptr as wide;
    fn RtlFreeHeap(heap: Ptr, flags: u32, block: Ptr) -> u32;
}

// The process heap's blocks: a MIB table and an ICMP handle that this DLL hands
// out.
guest_common::process_heap!(RtlAllocateHeap, RtlFreeHeap);
