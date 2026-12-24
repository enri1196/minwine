//! Functions imported from our ntdll.dll and kernelbase.dll, through the
//! import libraries guest-build generates from their `exports.def`.
//!
//! Each import gets a safe wrapper of the same name: the arguments are
//! integers and guest pointers (numbers). On a host `cargo check` there is
//! nothing to link, so the wrappers are compiled to a fail-fast there.

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn RtlAllocateHeap(heap: Ptr, flags: u32, size: Ptr) -> u64;
    fn RtlFreeHeap(heap: Ptr, flags: u32, ptr: Ptr) -> u8;
    fn NtCreateEvent(handle: SPtr, access: u32, oa: Ptr, event_type: u32, initial: u8) -> u32;
    fn NtSetEvent(handle: SPtr, previous: Ptr) -> u32;
    fn NtResetEvent(handle: SPtr, previous: Ptr) -> u32;
    fn NtWaitForSingleObject(handle: SPtr, alertable: u8, timeout: Ptr) -> u32;
    fn NtClose(handle: SPtr) -> u32;
    fn NtOpenKey(key: SPtr, access: u32, oa: Ptr) -> u32;
    fn NtEnumerateKey(key: SPtr, index: u32, class: u32, info: Ptr, length: u32, result: Ptr) -> u32;
    fn NtQueryValueKey(key: SPtr, name: Ptr, class: u32, info: Ptr, length: u32, result: Ptr) -> u32;
}

guest_common::imports! { "minwine_kernelbase", raw_kernelbase;
    fn CreateThread(sa: Ptr, stack: Ptr, start: Ptr, param: Ptr, flags: u32, tid: Ptr) -> u64;
    fn GetCurrentThreadId() -> u32;
}

// winhttp.dll's ProcessHeap over the two heap imports above (D682 item 2):
// its handle objects, scratch buffers and copies of request bodies.
guest_common::process_heap!(RtlAllocateHeap, RtlFreeHeap);
