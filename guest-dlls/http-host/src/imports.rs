//! Functions imported from our ntdll.dll, through the import library
//! guest-build generates from its `exports.def` (each DLL that links this
//! crate lists ntdll in its `build.rs`).

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn RtlAllocateHeap(heap: Ptr, flags: u32, size: Ptr) -> Ptr as wide;
    fn RtlFreeHeap(heap: Ptr, flags: u32, ptr: Ptr) -> u8;
}

// The ProcessHeap of the two DLLs (D682 item 2): this crate's types hold
// memory of it, and so do theirs.
guest_common::process_heap!(RtlAllocateHeap, RtlFreeHeap);
