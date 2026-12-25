//! Functions imported from our ntdll.dll.

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn RtlAllocateHeap(heap: Ptr, flags: u32, size: Ptr) -> u64;
    fn RtlFreeHeap(heap: Ptr, flags: u32, block: Ptr) -> u32;
}

guest_common::process_heap!(RtlAllocateHeap, RtlFreeHeap);
