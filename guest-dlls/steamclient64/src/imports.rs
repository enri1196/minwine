//! Functions imported from our ntdll.dll, through the import library
//! guest-build generates from its `exports.def`: the app ID's sources, the
//! environment and `steam_appid.txt` (D787 §4), and what makes a file name
//! absolute (D1043). steamclient64.dll imports nothing else.

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn RtlQueryEnvironmentVariable_U(environment: u64, name: u64, value: u64) -> u32;
    fn RtlGetCurrentDirectory_U(length: u32, buffer: u64) -> u32;
    fn NtOpenFile(handle: u64, access: u32, oa: u64, iosb: u64, share: u32, options: u32) -> u32;
    fn NtReadFile(
        file: u64,
        event: u64,
        apc_routine: u64,
        apc_context: u64,
        iosb: u64,
        buffer: u64,
        length: u32,
        offset: u64,
        key: u64,
    ) -> u32;
    fn NtClose(handle: u64) -> u32;
    fn RtlGetFullPathName_U(name: u64, size: u32, buffer: u64, file_part: u64) -> u32;
    fn RtlUTF8ToUnicodeN(dst: u64, dst_bytes: u32, actual: u64, src: u64, src_bytes: u32) -> u32;
    fn RtlAllocateHeap(heap: u64, flags: u32, size: u64) -> u64;
    fn RtlFreeHeap(heap: u64, flags: u32, ptr: u64) -> u8;
}

guest_common::process_heap!(RtlAllocateHeap, RtlFreeHeap);
