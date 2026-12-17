//! Functions imported from our ntdll.dll, through the import library
//! guest-build generates from its `exports.def`. tbs.dll imports nothing
//! else.

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn NtOpenFile(handle: u64, access: u32, oa: u64, iosb: u64, share: u32, options: u32) -> u32;
    fn NtClose(handle: u64) -> u32;
    fn NtDeviceIoControlFile(
        file: u64,
        event: u64,
        apc_routine: u64,
        apc_context: u64,
        iosb: u64,
        code: u32,
        input: u64,
        input_length: u32,
        output: u64,
        output_length: u32,
    ) -> u32;
    fn RtlAllocateHeap(heap: u64, flags: u32, size: u64) -> u64;
    fn RtlFreeHeap(heap: u64, flags: u32, ptr: u64) -> u8;
}

guest_common::process_heap!(RtlAllocateHeap, RtlFreeHeap);
