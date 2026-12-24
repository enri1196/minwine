//! Functions imported from our ntdll.dll and kernelbase.dll, through the
//! import libraries guest-build generates from their `exports.def`.
//!
//! Each import gets a safe wrapper of the same name: the arguments are
//! integers and guest pointers (numbers). On a host `cargo check` there is
//! nothing to link, so the wrappers are compiled to a fail-fast there.

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn NtQueryKey(key: SPtr, class: u32, buf: Ptr, len: u32, result: Ptr) -> u32;
    fn NtQueryInformationToken(token: SPtr, class: u32, info: Ptr, length: u32, ret: Ptr) -> u32;
    fn RtlNtStatusToDosError(status: u32) -> u32;
}

guest_common::imports! { "minwine_kernelbase", raw_kernelbase;
    fn RegOpenCurrentUser(sam: u32, out: Ptr) -> u32;
    fn RegCloseKey(key: SPtr) -> u32;
    fn RegGetValueW(key: SPtr, sub: Ptr, name: Ptr, flags: u32, ty: Ptr, data: Ptr, size: Ptr) -> u32;
}
