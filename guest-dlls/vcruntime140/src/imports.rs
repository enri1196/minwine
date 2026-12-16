//! Functions imported from our ntdll.dll and ucrtbase.dll (D103, D166),
//! through the import libraries guest-build generates from their
//! `exports.def`. Each import gets a safe wrapper of the same name: the
//! arguments are integers and guest pointers. On a host `cargo check`
//! there is nothing to link, so the wrappers fail fast there.

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn RtlRaiseException(record: u64) -> ();
    fn RtlUnwindEx(frame: u64, target_ip: u64, record: u64, retval: u64, context: u64, history: u64) -> ();
    fn RtlPcToFileHeader(pc: u64, base: u64) -> u64;
    fn RtlFlsAlloc(callback: u64, index: u64) -> u32;
    fn RtlFlsGetValue(index: u32, value: u64) -> u32;
    fn RtlFlsSetValue(index: u32, value: u64) -> u32;
    fn RtlAllocateHeap(heap: u64, flags: u32, size: u64) -> u64;
    fn RtlFreeHeap(heap: u64, flags: u32, ptr: u64) -> u8;
    fn RtlInterlockedFlushSList(head: u64) -> u64;
    fn RtlInterlockedPushEntrySList(head: u64, entry: u64) -> u64;
}

// ucrtbase's are `extern "C"`, which is the same convention on x64.
guest_common::imports! { "minwine_ucrtbase", raw_ucrtbase;
    fn terminate() -> ();
    fn abort() -> ();
    fn malloc(size: u64) -> u64;
    fn free(ptr: u64) -> ();
}

// vcruntime140.dll's ProcessHeap, SecretHeap and HeapBlock over ntdll's
// heap (D682 item 2).
guest_common::process_heap!(RtlAllocateHeap, RtlFreeHeap);
