//! Functions imported from our ntdll.dll and kernelbase.dll, through the
//! import libraries guest-build generates from their `exports.def`.

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn NtQuerySystemInformation(
        class: u32,
        info: (guest_common::ptr::GuestPtr<u8>),
        length: u32,
        needed: (guest_common::ptr::GuestPtr<u32>),
    ) -> nt_types::NtStatus;
    fn RtlMultiByteToUnicodeN(
        to: (guest_common::ptr::GuestPtr<u16>),
        to_bytes: u32,
        written: (guest_common::ptr::GuestPtr<u32>),
        from: (guest_common::ptr::GuestPtr<u8>),
        from_bytes: u32,
    ) -> nt_types::NtStatus;
    fn RtlQueryUnbiasedInterruptTime(time: (guest_common::ptr::GuestPtr<u64>)) -> u8;
    fn RtlAllocateHeap(heap: Ptr, flags: u32, size: Ptr) -> Ptr as wide;
    fn RtlFreeHeap(heap: Ptr, flags: u32, ptr: Ptr) -> u8;
}

guest_common::imports! { "minwine_kernelbase", raw_kernelbase;
    fn GetComputerNameW(
        name: (guest_common::ptr::GuestPtr<u16>),
        size: (guest_common::ptr::GuestPtr<u32>),
    ) -> u32;
    fn GetCurrentProcessId() -> u32;
}

guest_common::process_heap!(RtlAllocateHeap, RtlFreeHeap);
