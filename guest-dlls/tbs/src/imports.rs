//! Functions imported from our ntdll.dll, through the import library
//! guest-build generates from its `exports.def`. tbs.dll imports nothing
//! else.

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn NtOpenFile(handle: Ptr, access: u32, oa: Ptr, iosb: Ptr, share: u32, options: u32) -> u32;
    fn NtClose(handle: SPtr) -> u32;
    fn NtDeviceIoControlFile(
        file: SPtr,
        event: SPtr,
        apc_routine: Ptr,
        apc_context: Ptr,
        iosb: Ptr,
        code: u32,
        input: Ptr,
        input_length: u32,
        output: Ptr,
        output_length: u32,
    ) -> u32;
    fn RtlAllocateHeap(heap: Ptr, flags: u32, size: Ptr) -> u64;
    fn RtlFreeHeap(heap: Ptr, flags: u32, ptr: Ptr) -> u8;
}

guest_common::process_heap!(RtlAllocateHeap, RtlFreeHeap);
