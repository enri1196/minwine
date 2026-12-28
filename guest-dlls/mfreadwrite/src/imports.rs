//! Functions imported from our ntdll.dll, kernelbase.dll and mfplat.dll,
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
    fn CreateEventW(attributes: Ptr, manual: u32, initial: u32, name: Ptr) -> SPtr as wide_s;
    fn SetEvent(handle: SPtr) -> u32;
    fn WaitForSingleObject(handle: SPtr, ms: u32) -> u32;
    fn CloseHandle(handle: SPtr) -> u32;
}

guest_common::imports! { "minwine_mfplat", raw_mfplat;
    fn MFCreateMediaType(out: (crate::Out<crate::IMFMediaType>)) -> u32;
    fn MFCreateSample(out: (crate::Out<crate::IMFSample>)) -> u32;
    fn MFCreateMemoryBuffer(max: u32, out: (crate::Out<crate::IMFMediaBuffer>)) -> u32;
    fn MFCreateDXGISurfaceBuffer(
        riid: (crate::GuestPtr<crate::Guid>),
        surface: (crate::GuestPtr<crate::IUnknown>),
        sub: u32,
        bottom_up: u32,
        out: (crate::Out<crate::IMFMediaBuffer>),
    ) -> u32;
}

guest_common::process_heap!(RtlAllocateHeap, RtlFreeHeap);
guest_common::guest_mutex!(
    RtlInitializeCriticalSection,
    RtlEnterCriticalSection,
    RtlLeaveCriticalSection,
    RtlDeleteCriticalSection
);

// SAFETY: `Stream` is `#[repr(C)]` with only `u32`, `u64` and `i64`
// fields: every bit pattern of each is valid.
unsafe impl guest_common::ptr::Pod for crate::Stream {}
