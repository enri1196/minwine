//! Functions imported from our ntdll.dll, kernelbase.dll and combase.dll,
//! through the import libraries guest-build generates from their
//! `exports.def`.

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn RtlAllocateHeap(heap: u64, flags: u32, size: u64) -> u64;
    fn RtlFreeHeap(heap: u64, flags: u32, ptr: u64) -> u8;
    fn RtlInitializeCriticalSection(cs: u64) -> u32;
    fn RtlEnterCriticalSection(cs: u64) -> u32;
    fn RtlLeaveCriticalSection(cs: u64) -> u32;
    fn RtlDeleteCriticalSection(cs: u64) -> u32;
}

guest_common::imports! { "minwine_kernelbase", raw_kernelbase;
    fn CreateThread(attributes: u64, stack: u64, start: u64, param: u64, flags: u32, tid: u64) -> u64;
    fn CloseHandle(handle: u64) -> u32;
    fn SetEvent(handle: u64) -> u32;
    fn Sleep(ms: u32) -> ();
}

guest_common::imports! { "minwine_combase", raw_combase;
    fn CoTaskMemAlloc(size: u64) -> u64;
    fn CoTaskMemFree(ptr: u64) -> ();
}

guest_common::process_heap!(RtlAllocateHeap, RtlFreeHeap);
guest_common::co_task_mem!(CoTaskMemAlloc, CoTaskMemFree);
