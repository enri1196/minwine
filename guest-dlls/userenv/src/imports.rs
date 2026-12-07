//! Functions imported from our ntdll.dll and kernelbase.dll, through the
//! import libraries guest-build generates from their `exports.def`.
//!
//! Each import gets a safe wrapper of the same name: the arguments are
//! integers and guest pointers (numbers). On a host `cargo check` there is
//! nothing to link, so the wrappers are compiled to a fail-fast there.

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn NtQueryKey(key: u64, class: u32, buf: u64, len: u32, result: u64) -> u32;
    fn NtQueryInformationToken(token: u64, class: u32, info: u64, length: u32, ret: u64) -> u32;
    fn RtlNtStatusToDosError(status: u32) -> u32;
}

guest_common::imports! { "minwine_kernelbase", raw_kernelbase;
    fn RegOpenCurrentUser(sam: u32, out: u64) -> u32;
    fn RegCloseKey(key: u64) -> u32;
    fn RegGetValueW(key: u64, sub: u64, name: u64, flags: u32, ty: u64, data: u64, size: u64) -> u32;
}
