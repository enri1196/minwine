//! Functions imported from our ntdll.dll, through the import library
//! guest-build generates from its `exports.def` (each DLL that links this
//! crate lists ntdll in its `build.rs`).
//!
//! Each import gets a safe wrapper of the same name: the arguments are
//! integers and guest pointers (numbers). On a host `cargo check` there is
//! nothing to link, so the wrappers are compiled to a fail-fast there.

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn RtlAllocateHeap(heap: SPtr, flags: u32, size: Ptr) -> u64;
    fn RtlFreeHeap(heap: SPtr, flags: u32, ptr: Ptr) -> u8;
    fn NtClose(handle: SPtr) -> u32;
    fn NtOpenKey(key: Ptr, access: u32, oa: Ptr) -> u32;
    fn NtEnumerateKey(key: SPtr, index: u32, class: u32, info: Ptr, length: u32, result: Ptr) -> u32;
    fn NtQueryValueKey(key: SPtr, name: Ptr, class: u32, info: Ptr, length: u32, result: Ptr) -> u32;
}

// The ProcessHeap of this crate's scratch buffers (D682 item 2).
guest_common::process_heap!(RtlAllocateHeap, RtlFreeHeap);
