//! Functions imported from our ntdll.dll and kernelbase.dll, through the
//! import libraries guest-build generates from their `exports.def`.
//! advapi32's registry functions of `api-ms-win-core-registry-l2` are built
//! on kernelbase's l1 ones, as Windows' are (D307).
//!
//! Each import gets a safe wrapper of the same name: the arguments are
//! integers and guest pointers (numbers). On a host `cargo check` there is
//! nothing to link, so the wrappers are compiled to a fail-fast there.

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn RtlAllocateHeap(heap: u64, flags: u32, size: u64) -> u64;
    fn RtlFreeHeap(heap: u64, flags: u32, ptr: u64) -> u8;
    fn RtlNtStatusToDosError(status: u32) -> u32;
    fn RtlDosPathNameToNtPathName_U_WithStatus(name: u64, nt: u64, file_part: u64, rel: u64) -> u32;
    fn RtlFreeUnicodeString(s: u64) -> ();
    fn NtReplaceKey(new_file: u64, key: u64, old_file: u64) -> u32;
    fn NtOpenProcessToken(process: u64, access: u32, token: u64) -> u32;
    fn NtQueryInformationToken(token: u64, class: u32, info: u64, length: u32, ret: u64) -> u32;
    fn NtClose(handle: u64) -> u32;
    fn NtQuerySecurityObject(handle: u64, info: u32, sd: u64, length: u32, needed: u64) -> u32;
    fn NtSetSecurityObject(handle: u64, info: u32, sd: u64) -> u32;
}

guest_common::imports! { "minwine_kernelbase", raw_kernelbase;
    fn GetComputerNameW(out: u64, size: u64) -> u32;
    fn RegOpenKeyExW(key: u64, sub: u64, options: u32, sam: u32, out: u64) -> u32;
    fn RegCreateKeyExW(key: u64, sub: u64, reserved: u32, class: u64, options: u32, sam: u32, sa: u64, out: u64, disposition: u64) -> u32;
    fn RegCloseKey(key: u64) -> u32;
    fn RegDeleteKeyExW(key: u64, sub: u64, sam: u32, reserved: u32) -> u32;
    fn RegDeleteKeyExA(key: u64, sub: u64, sam: u32, reserved: u32) -> u32;
    fn RegEnumKeyExW(key: u64, index: u32, name: u64, cch: u64, reserved: u64, class: u64, cch_class: u64, time: u64) -> u32;
    fn RegEnumKeyExA(key: u64, index: u32, name: u64, cch: u64, reserved: u64, class: u64, cch_class: u64, time: u64) -> u32;
    fn RegQueryValueExW(key: u64, name: u64, reserved: u64, ty: u64, data: u64, size: u64) -> u32;
    fn RegQueryValueExA(key: u64, name: u64, reserved: u64, ty: u64, data: u64, size: u64) -> u32;
    fn RegSetValueExW(key: u64, name: u64, reserved: u32, ty: u32, data: u64, size: u32) -> u32;
    fn RegSetValueExA(key: u64, name: u64, reserved: u32, ty: u32, data: u64, size: u32) -> u32;
    fn RegQueryInfoKeyW(key: u64, class: u64, cch_class: u64, reserved: u64, subkeys: u64, max_sub: u64, max_class: u64, values: u64, max_name: u64, max_data: u64, sd: u64, time: u64) -> u32;
    fn RegCopyTreeW(src: u64, sub: u64, dst: u64) -> u32;
    fn RegSaveKeyExW(key: u64, file: u64, sa: u64, flags: u32) -> u32;
    fn RegSaveKeyExA(key: u64, file: u64, sa: u64, flags: u32) -> u32;
    fn SetLastError(e: u32) -> ();
    fn LocalAlloc(flags: u32, size: u64) -> u64;
    fn LocalFree(mem: u64) -> u64;
    fn GetEnvironmentVariableW(name: u64, out: u64, size: u32) -> u32;
    fn WideCharToMultiByte(cp: u32, flags: u32, w: u64, wn: i32, out: u64, n: i32, default: u64, used: u64) -> i32;
    fn RegGetKeySecurity(key: u64, info: u32, sd: u64, size: u64) -> u32;
    fn RegSetKeySecurity(key: u64, info: u32, sd: u64) -> u32;
    fn CreateFileW(name: u64, access: u32, share: u32, sa: u64, disposition: u32, flags: u32, template: u64) -> u64;
    fn GetFileAttributesW(name: u64) -> u32;
    fn GetFullPathNameW(name: u64, size: u32, out: u64, file_part: u64) -> u32;
    fn GetLastError() -> u32;
}

// D738 item 6: the random-number part of the CryptoAPI and RtlGenRandom
// take their bytes from bcryptprimitives (D737's `\Device\CNG` path).
guest_common::imports! { "minwine_bcryptprimitives", raw_bcryptprimitives;
    fn ProcessPrng(data: u64, len: u64) -> u32;
}

// advapi32.dll's ProcessHeap, SecretHeap and HeapBlock over ntdll's heap
// (D682 item 2).
guest_common::process_heap!(RtlAllocateHeap, RtlFreeHeap);

// The descriptors of `ConvertStringSecurityDescriptorToSecurityDescriptorW`,
// which the caller frees with `LocalFree` (D793).
guest_common::local_mem!(LocalAlloc, LocalFree);
