//! Functions imported from our ntdll.dll, kernelbase.dll and bcrypt.dll,
//! through the import libraries guest-build generates from their
//! `exports.def`.
//!
//! Each import gets a safe wrapper of the same name: the arguments are
//! integers and guest pointers (numbers). On a host `cargo check` there is
//! nothing to link, so the wrappers are compiled to a fail-fast there.

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn RtlAllocateHeap(heap: u64, flags: u32, size: u64) -> u64;
    fn RtlFreeHeap(heap: u64, flags: u32, ptr: u64) -> u8;
}

guest_common::imports! { "minwine_kernelbase", raw_kernelbase;
    fn CreateFileW(name: u64, access: u32, share: u32, sa: u64, disposition: u32, flags: u32, template: u64) -> u64;
    fn GetFileSizeEx(file: u64, size: u64) -> u32;
    fn ReadFile(file: u64, buffer: u64, len: u32, read: u64, overlapped: u64) -> u32;
    fn CloseHandle(handle: u64) -> u32;
    fn WideCharToMultiByte(cp: u32, flags: u32, wide: u64, n: i32, out: u64, cb: i32, default: u64, used: u64) -> i32;
    fn MultiByteToWideChar(cp: u32, flags: u32, s: u64, n: i32, wide: u64, cch: i32) -> i32;
    fn RegOpenKeyExW(key: u64, sub: u64, options: u32, access: u32, out: u64) -> u32;
    fn RegEnumKeyExW(key: u64, index: u32, name: u64, cch: u64, reserved: u64, class: u64, cch_class: u64, time: u64) -> u32;
    fn RegQueryValueExW(key: u64, name: u64, reserved: u64, ty: u64, data: u64, cb: u64) -> u32;
    fn RegCloseKey(key: u64) -> u32;
    fn GetSystemTimeAsFileTime(out: u64) -> ();
    // D959 to D961: DPAPI's key files, secrets and output blocks.
    fn RegGetValueW(key: u64, sub: u64, value: u64, flags: u32, ty: u64, data: u64, cb: u64) -> u32;
    fn RegCreateKeyExW(key: u64, sub: u64, reserved: u32, class: u64, options: u32, access: u32, sa: u64, out: u64, disposition: u64) -> u32;
    fn RegSetValueExW(key: u64, name: u64, reserved: u32, ty: u32, data: u64, cb: u32) -> u32;
    fn Sleep(ms: u32) -> ();
    fn CreateDirectoryW(path: u64, sa: u64) -> u32;
    fn WriteFile(file: u64, buffer: u64, len: u32, written: u64, overlapped: u64) -> u32;
    fn FlushFileBuffers(file: u64) -> u32;
    fn DeleteFileW(path: u64) -> u32;
    fn MoveFileExW(from: u64, to: u64, flags: u32) -> u32;
    fn LocalAlloc(flags: u32, bytes: u64) -> u64;
    fn LocalFree(mem: u64) -> u64;
    fn OpenProcessToken(process: u64, access: u32, token: u64) -> u32;
    fn GetTokenInformation(token: u64, class: u32, info: u64, len: u32, ret: u64) -> u32;
    fn GetSystemDirectoryW(buffer: u64, size: u32) -> u32;
}

guest_common::imports! { "minwine_bcrypt", raw_bcrypt;
    fn BCryptCreateHash(alg: u64, out: u64, object: u64, cb_object: u32, secret: u64, cb_secret: u32, flags: u32) -> u32;
    fn BCryptHashData(hash: u64, data: u64, len: u32, flags: u32) -> u32;
    fn BCryptFinishHash(hash: u64, out: u64, len: u32, flags: u32) -> u32;
    fn BCryptDestroyHash(hash: u64) -> u32;
    fn BCryptImportKeyPair(alg: u64, import: u64, blob_type: u64, key: u64, input: u64, len: u32, flags: u32) -> u32;
    fn BCryptVerifySignature(key: u64, padding: u64, hash: u64, cb_hash: u32, sig: u64, cb_sig: u32, flags: u32) -> u32;
    fn BCryptDestroyKey(key: u64) -> u32;
    fn BCryptGenRandom(alg: u64, buffer: u64, len: u32, flags: u32) -> u32;
    // D1027: CryptHashCertificate2's algorithm by name.
    fn BCryptOpenAlgorithmProvider(out: u64, alg_id: u64, implementation: u64, flags: u32) -> u32;
    fn BCryptGetProperty(object: u64, property: u64, out: u64, cb: u32, result: u64, flags: u32) -> u32;
    fn BCryptCloseAlgorithmProvider(alg: u64, flags: u32) -> u32;
    fn BCryptHash(alg: u64, secret: u64, cb_secret: u32, input: u64, cb_input: u32, out: u64, cb_out: u32) -> u32;
}

guest_common::process_heap!(RtlAllocateHeap, RtlFreeHeap);

// The blocks CryptProtectData and CryptUnprotectData hand out (D959).
guest_common::local_mem!(LocalAlloc, LocalFree);
