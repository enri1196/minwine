//! Functions imported from our ntdll.dll and kernelbase.dll, through the
//! import libraries guest-build generates from their `exports.def`.
//!
//! Each import gets a safe wrapper of the same name: the arguments are
//! integers and guest pointers (numbers). On a host `cargo check` there is
//! nothing to link, so the wrappers are compiled to a fail-fast there.

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn RtlAllocateHeap(heap: u64, flags: u32, size: u64) -> u64;
    fn RtlFreeHeap(heap: u64, flags: u32, ptr: u64) -> u8;
    fn NtCreateEvent(handle: u64, access: u32, oa: u64, event_type: u32, initial: u8) -> u32;
    fn NtSetEvent(handle: u64, previous: u64) -> u32;
    fn NtResetEvent(handle: u64, previous: u64) -> u32;
    fn NtWaitForSingleObject(handle: u64, alertable: u8, timeout: u64) -> u32;
    fn NtClose(handle: u64) -> u32;
    fn NtOpenKey(key: u64, access: u32, oa: u64) -> u32;
    fn NtEnumerateKey(key: u64, index: u32, class: u32, info: u64, length: u32, result: u64) -> u32;
    fn NtQueryValueKey(key: u64, name: u64, class: u32, info: u64, length: u32, result: u64) -> u32;
}

guest_common::imports! { "minwine_kernelbase", raw_kernelbase;
    fn CreateThread(sa: u64, stack: u64, start: u64, param: u64, flags: u32, tid: u64) -> u64;
    fn GetCurrentThreadId() -> u32;
}

// winhttp.dll's ProcessHeap over the two heap imports above (D682 item 2):
// its handle objects, scratch buffers and copies of request bodies.
guest_common::process_heap!(RtlAllocateHeap, RtlFreeHeap);
