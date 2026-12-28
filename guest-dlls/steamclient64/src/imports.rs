//! Functions imported from our ntdll.dll, through the import library
//! guest-build generates from its `exports.def`: the app ID's sources, the
//! environment and `steam_appid.txt` (D787 §4), and what makes a file name
//! absolute (D1043). steamclient64.dll imports nothing else.

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn RtlQueryEnvironmentVariable_U(environment: Ptr, name: Ptr, value: Ptr) -> u32;
    fn RtlGetCurrentDirectory_U(length: u32, buffer: Ptr) -> u32;
    fn NtOpenFile(handle: Ptr, access: u32, oa: Ptr, iosb: Ptr, share: u32, options: u32) -> u32;
    fn NtReadFile(
        file: SPtr,
        event: SPtr,
        apc_routine: Ptr,
        apc_context: Ptr,
        iosb: Ptr,
        buffer: Ptr,
        length: u32,
        offset: Ptr,
        key: Ptr,
    ) -> u32;
    fn NtClose(handle: SPtr) -> u32;
    fn RtlGetFullPathName_U(name: Ptr, size: u32, buffer: Ptr, file_part: Ptr) -> u32;
    fn RtlUTF8ToUnicodeN(dst: Ptr, dst_bytes: u32, actual: Ptr, src: Ptr, src_bytes: u32) -> u32;
    fn RtlAllocateHeap(heap: Ptr, flags: u32, size: Ptr) -> Ptr as wide;
    fn RtlFreeHeap(heap: Ptr, flags: u32, ptr: Ptr) -> u8;
}

guest_common::process_heap!(RtlAllocateHeap, RtlFreeHeap);
