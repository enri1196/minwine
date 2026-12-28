//! Functions imported from our ntdll.dll, through the import library
//! guest-build generates from its `exports.def`. hid.dll imports nothing
//! else.

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn NtDeviceIoControlFile(
        file: (crate::Handle),
        event: (crate::Handle),
        apc_routine: Ptr,
        apc_context: Ptr,
        iosb: (crate::GuestPtr<nt_types::abi::IoStatusBlock>),
        code: u32,
        input: (crate::GuestPtr<u8>),
        input_length: u32,
        output: (crate::GuestPtr<u8>),
        output_length: u32,
    ) -> nt_types::NtStatus;
    fn RtlNtStatusToDosError(status: (nt_types::NtStatus)) -> crate::device::Win32;
    fn RtlAllocateHeap(heap: Ptr, flags: u32, size: Ptr) -> Ptr as wide;
    fn RtlFreeHeap(heap: Ptr, flags: u32, ptr: Ptr) -> u8;
}

guest_common::process_heap!(RtlAllocateHeap, RtlFreeHeap);
