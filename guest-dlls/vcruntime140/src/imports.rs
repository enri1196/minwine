//! Functions imported from our ntdll.dll and ucrtbase.dll (D103, D166),
//! through the import libraries guest-build generates from their
//! `exports.def`. Each import gets a safe wrapper of the same name: the
//! arguments are integers and guest pointers. On a host `cargo check`
//! there is nothing to link, so the wrappers fail fast there.

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn RtlRaiseException(record: Ptr) -> ();
    fn RtlFlsAlloc(callback: Ptr, index: Ptr) -> u32;
    fn RtlFlsGetValue(index: u32, value: Ptr) -> u32;
    fn RtlFlsSetValue(index: u32, value: Ptr) -> u32;
    fn RtlAllocateHeap(heap: Ptr, flags: u32, size: Ptr) -> u64;
    fn RtlFreeHeap(heap: Ptr, flags: u32, ptr: Ptr) -> u8;
    fn RtlInterlockedFlushSList(head: Ptr) -> u64;
    fn RtlInterlockedPushEntrySList(head: Ptr, entry: Ptr) -> u64;
}

#[cfg(not(target_arch = "x86"))]
guest_common::imports! { "minwine_ntdll", raw_ntdll64;
    fn RtlUnwindEx(frame: u64, target_ip: u64, record: u64, retval: u64, context: u64, history: u64) -> ();
    fn RtlPcToFileHeader(pc: u64, base: u64) -> u64;
}

#[cfg(target_arch = "x86")]
guest_common::imports! { "minwine_ntdll", raw_ntdll32;
    fn RtlUnwind(frame: Ptr, target: Ptr, record: Ptr, retval: Ptr) -> ();
}

guest_common::imports! { cdecl "minwine_ucrtbase", raw_ucrtbase;
    fn terminate() -> ();
    fn abort() -> ();
    fn malloc(size: Ptr) -> u64;
    fn free(ptr: Ptr) -> ();
}

// vcruntime140.dll's ProcessHeap, SecretHeap and HeapBlock over ntdll's
// heap (D682 item 2).
guest_common::process_heap!(RtlAllocateHeap, RtlFreeHeap);
