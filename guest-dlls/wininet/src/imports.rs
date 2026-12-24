//! Functions imported from our ntdll.dll, through the import library
//! guest-build generates from its `exports.def` (D835).
//!
//! Each import gets a safe wrapper of the same name: the arguments are
//! integers and guest pointers (numbers). On a host `cargo check` there is
//! nothing to link, so the wrappers are compiled to a fail-fast there.

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn RtlAllocateHeap(heap: SPtr, flags: u32, size: Ptr) -> u64;
    fn RtlFreeHeap(heap: SPtr, flags: u32, ptr: Ptr) -> u8;
    fn RtlMultiByteToUnicodeN(dst: Ptr, max_bytes: u32, result: Ptr, src: Ptr, src_bytes: u32) -> u32;
    fn RtlUnicodeToMultiByteN(dst: Ptr, max_bytes: u32, result: Ptr, src: Ptr, src_bytes: u32) -> u32;
}

// wininet.dll's ProcessHeap over the two heap imports above (D682 item 2):
// its handle objects and scratch buffers.
guest_common::process_heap!(RtlAllocateHeap, RtlFreeHeap);
