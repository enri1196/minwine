//! Functions imported from our ntdll.dll, kernelbase.dll and mfplat.dll,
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
    fn CreateEventW(attributes: u64, manual: u32, initial: u32, name: u64) -> u64;
    fn SetEvent(handle: u64) -> u32;
    fn WaitForSingleObject(handle: u64, ms: u32) -> u32;
    fn CloseHandle(handle: u64) -> u32;
}

guest_common::imports! { "minwine_mfplat", raw_mfplat;
    fn MFCreateMediaType(out: u64) -> u32;
    fn MFCreateSample(out: u64) -> u32;
    fn MFCreateMemoryBuffer(max: u32, out: u64) -> u32;
    fn MFCreateDXGISurfaceBuffer(riid: u64, surface: u64, sub: u32, bottom_up: u32, out: u64) -> u32;
}

guest_common::process_heap!(RtlAllocateHeap, RtlFreeHeap);

// SAFETY: `Stream` is `#[repr(C)]` with only `u32`, `u64` and `i64`
// fields: every bit pattern of each is valid.
unsafe impl guest_common::ptr::Pod for crate::Stream {}
