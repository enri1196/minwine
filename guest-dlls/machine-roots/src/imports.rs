//! Functions imported from our ntdll.dll, through the import library
//! guest-build generates from its `exports.def` (each DLL that links this
//! crate lists ntdll in its `build.rs`).
//!
//! Each import gets a safe wrapper of the same name: the arguments are
//! integers and guest pointers (numbers). On a host `cargo check` there is
//! nothing to link, so the wrappers are compiled to a fail-fast there.

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn RtlAllocateHeap(heap: u64, flags: u32, size: u64) -> u64;
    fn RtlFreeHeap(heap: u64, flags: u32, ptr: u64) -> u8;
    fn NtClose(handle: u64) -> u32;
    fn NtOpenKey(key: u64, access: u32, oa: u64) -> u32;
    fn NtEnumerateKey(key: u64, index: u32, class: u32, info: u64, length: u32, result: u64) -> u32;
    fn NtQueryValueKey(key: u64, name: u64, class: u32, info: u64, length: u32, result: u64) -> u32;
}

// The ProcessHeap of this crate's scratch buffers (D682 item 2).
guest_common::process_heap!(RtlAllocateHeap, RtlFreeHeap);
