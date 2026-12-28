//! Functions imported from our ntdll.dll and kernelbase.dll, through the
//! import libraries guest-build generates from their `exports.def`: what
//! the shader cache folder per GPU needs (D948, [`crate::cache`]).
//!
//! Each import gets a safe wrapper of the same name: the arguments are
//! integers and guest pointers (numbers). On a host `cargo check` there is
//! nothing to link, so the wrappers are compiled to a fail-fast there.

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn RtlAcquireSRWLockExclusive(lock: u64) -> ();
    fn RtlReleaseSRWLockExclusive(lock: u64) -> ();
}

guest_common::imports! { "minwine_kernelbase", raw_kernelbase;
    fn GetEnvironmentVariableW(name: u64, buffer: u64, size: u32) -> u32;
    fn SetEnvironmentVariableW(name: u64, value: u64) -> u32;
    fn CreateDirectoryW(path: u64, security: u64) -> u32;
    fn GetLastError() -> u32;
    fn LoadLibraryExW(name: u64, file: u64, flags: u32) -> Ptr as wide;
}
