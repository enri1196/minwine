//! Functions imported from our ntdll.dll, kernelbase.dll and combase.dll,
//! through the import libraries guest-build generates from their
//! `exports.def`.

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn RtlAllocateHeap(heap: Ptr, flags: u32, size: Ptr) -> Ptr as wide;
    fn RtlFreeHeap(heap: Ptr, flags: u32, ptr: Ptr) -> u8;
    fn RtlInitializeCriticalSection(cs: Ptr) -> u32;
    fn RtlEnterCriticalSection(cs: Ptr) -> u32;
    fn RtlLeaveCriticalSection(cs: Ptr) -> u32;
    fn RtlDeleteCriticalSection(cs: Ptr) -> u32;
}

guest_common::imports! { "minwine_kernelbase", raw_kernelbase;
    fn CreateThread(attributes: Ptr, stack: Ptr, start: Ptr, param: Ptr, flags: u32, tid: Ptr) -> SPtr as wide_s;
    fn CloseHandle(handle: SPtr) -> u32;
    fn SetEvent(handle: SPtr) -> u32;
    fn Sleep(ms: u32) -> ();
}

guest_common::imports! { "minwine_combase", raw_combase;
    fn CoTaskMemAlloc(size: Ptr) -> Ptr as wide;
    fn CoTaskMemFree(ptr: Ptr) -> ();
}

guest_common::process_heap!(RtlAllocateHeap, RtlFreeHeap);
guest_common::co_task_mem!(CoTaskMemAlloc, CoTaskMemFree);
guest_common::guest_mutex!(
    RtlInitializeCriticalSection,
    RtlEnterCriticalSection,
    RtlLeaveCriticalSection,
    RtlDeleteCriticalSection
);
