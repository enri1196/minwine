//! Functions imported from our ntdll.dll, through the import library
//! guest-build generates from its `exports.def`: the app ID's sources, the
//! environment and `steam_appid.txt` (D787 §4). steamclient64.dll imports
//! nothing else.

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
}
