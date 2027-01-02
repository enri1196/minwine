//! Functions imported from our ntdll.dll, kernelbase.dll, mfplat.dll and
//! mfreadwrite.dll, through the import libraries guest-build generates from
//! their `exports.def`.

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn RtlAcquireSRWLockExclusive(lock: Ptr) -> ();
    fn RtlAcquireSRWLockShared(lock: Ptr) -> ();
    fn RtlAllocateHeap(heap: Ptr, flags: u32, size: Ptr) -> Ptr as wide;
    fn RtlFreeHeap(heap: Ptr, flags: u32, ptr: Ptr) -> u8;
    fn RtlGetInterruptTimePrecise(counter: (crate::GuestPtr<i64>)) -> u64;
    fn RtlReleaseSRWLockExclusive(lock: Ptr) -> ();
    fn RtlReleaseSRWLockShared(lock: Ptr) -> ();
}

guest_common::imports! { "minwine_kernelbase", raw_kernelbase;
    fn CloseHandle(object: (crate::Handle)) -> u32;
    fn CreateEventW(security: (crate::GuestPtr<u8>), manual: u32, set: u32, name: (crate::GuestPtr<u16>)) -> crate::Handle;
    fn CreateThread(
        security: (crate::GuestPtr<u8>), stack: Ptr, start: Ptr,
        parameter: (crate::GuestPtr<guest_common::com::IUnknown>), flags: u32, id: (crate::GuestPtr<u32>),
    ) -> crate::Handle;
    fn GetCurrentThreadId() -> u32;
    fn GetModuleHandleExW(flags: u32, name: Ptr, out: (crate::GuestPtr<crate::HModule>)) -> u32;
    fn GetProcAddress(module: (crate::HModule), name: (crate::GuestPtr<u8>)) -> Ptr as wide;
    fn LoadLibraryW(name: (crate::GuestPtr<u16>)) -> crate::HModule;
    fn SetEvent(event: (crate::Handle)) -> u32;
    fn WaitForSingleObject(object: (crate::Handle), ms: u32) -> u32;
}

guest_common::imports! { "minwine_mfplat", raw_mfplat;
    fn MFCreateMFByteStreamOnStream(
        stream: (crate::GuestPtr<guest_common::com::IStream>),
        out: (crate::GuestPtr<crate::GuestPtr<guest_common::com::IMFByteStream>>),
    ) -> u32;
    fn MFCreateMediaType(out: (crate::GuestPtr<crate::GuestPtr<guest_common::com::IMFMediaType>>)) -> u32;
}

guest_common::imports! { "minwine_mfreadwrite", raw_mfreadwrite;
    fn MFCreateSourceReaderFromByteStream(
        stream: (crate::GuestPtr<guest_common::com::IMFByteStream>),
        attributes: (crate::GuestPtr<guest_common::com::IMFAttributes>),
        out: (crate::GuestPtr<crate::GuestPtr<guest_common::com::IMFSourceReader>>),
    ) -> u32;
}

guest_common::process_heap!(RtlAllocateHeap, RtlFreeHeap);
guest_common::srw_locks!(
    RtlAcquireSRWLockExclusive,
    RtlReleaseSRWLockExclusive,
    RtlAcquireSRWLockShared,
    RtlReleaseSRWLockShared
);
