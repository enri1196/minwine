//! Functions imported from our ntdll.dll, through the import library
//! guest-build generates from its `exports.def`.

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn RtlAllocateHeap(heap: Ptr, flags: u32, size: Ptr) -> Ptr as wide;
    fn RtlFreeHeap(heap: Ptr, flags: u32, block: Ptr) -> u32;
}

guest_common::process_heap!(RtlAllocateHeap, RtlFreeHeap);
