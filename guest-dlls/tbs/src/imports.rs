//! Functions imported from our ntdll.dll, through the import library
//! guest-build generates from its `exports.def`. tbs.dll imports nothing
//! else.

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn NtOpenFile(
        handle: (guest_common::ptr::GuestPtr<guest_common::handle::Handle>),
        access: u32,
        oa: (guest_common::ptr::GuestPtr<nt_types::abi::ObjectAttributes>),
        iosb: (guest_common::ptr::GuestPtr<nt_types::abi::IoStatusBlock>),
        share: u32,
        options: u32,
    ) -> nt_types::NtStatus;
    fn NtClose(handle: (guest_common::handle::Handle)) -> nt_types::NtStatus;
    fn NtDeviceIoControlFile(
        file: (guest_common::handle::Handle),
        event: (guest_common::handle::Handle),
        apc_routine: Ptr,
        apc_context: Ptr,
        iosb: (guest_common::ptr::GuestPtr<nt_types::abi::IoStatusBlock>),
        code: u32,
        input: (guest_common::ptr::GuestPtr<u8>),
        input_length: u32,
        output: (guest_common::ptr::GuestPtr<u8>),
        output_length: u32,
    ) -> nt_types::NtStatus;
    fn RtlAllocateHeap(heap: Ptr, flags: u32, size: Ptr) -> Ptr as wide;
    fn RtlFreeHeap(heap: Ptr, flags: u32, ptr: Ptr) -> u8;
}

guest_common::process_heap!(RtlAllocateHeap, RtlFreeHeap);
