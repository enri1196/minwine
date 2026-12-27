//! Functions imported from our ntdll.dll: the heap of the enumerations. On a host
//! `cargo check` there is nothing to link, so the wrappers are compiled to a
//! fail-fast there.

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn RtlAllocateHeap(heap: Ptr, flags: u32, size: Ptr) -> u64;
    fn RtlFreeHeap(heap: Ptr, flags: u32, block: Ptr) -> u32;
}

guest_common::process_heap!(RtlAllocateHeap, RtlFreeHeap);
