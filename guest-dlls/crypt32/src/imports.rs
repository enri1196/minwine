//! Functions imported from our ntdll.dll, kernelbase.dll and bcrypt.dll,
//! through the import libraries guest-build generates from their
//! `exports.def`.
//!
//! Each import gets a safe wrapper of the same name: the arguments are
//! integers and guest pointers (numbers). On a host `cargo check` there is
//! nothing to link, so the wrappers are compiled to a fail-fast there.

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn RtlAllocateHeap(heap: SPtr, flags: u32, size: Ptr) -> u64;
    fn RtlFreeHeap(heap: SPtr, flags: u32, ptr: Ptr) -> u8;
}

guest_common::imports! { "minwine_kernelbase", raw_kernelbase;
    fn CreateFileW(name: Ptr, access: u32, share: u32, sa: Ptr, disposition: u32, flags: u32, template: SPtr) -> u64;
    fn GetFileSizeEx(file: SPtr, size: Ptr) -> u32;
    fn ReadFile(file: SPtr, buffer: Ptr, len: u32, read: Ptr, overlapped: Ptr) -> u32;
    fn CloseHandle(handle: SPtr) -> u32;
    fn WideCharToMultiByte(cp: u32, flags: u32, wide: Ptr, n: i32, out: Ptr, cb: i32, default: Ptr, used: Ptr) -> i32;
    fn MultiByteToWideChar(cp: u32, flags: u32, s: Ptr, n: i32, wide: Ptr, cch: i32) -> i32;
    fn RegOpenKeyExW(key: SPtr, sub: Ptr, options: u32, access: u32, out: Ptr) -> u32;
    fn RegEnumKeyExW(key: SPtr, index: u32, name: Ptr, cch: Ptr, reserved: Ptr, class: Ptr, cch_class: Ptr, time: Ptr) -> u32;
    fn RegQueryValueExW(key: SPtr, name: Ptr, reserved: Ptr, ty: Ptr, data: Ptr, cb: Ptr) -> u32;
    fn RegCloseKey(key: SPtr) -> u32;
    fn GetSystemTimeAsFileTime(out: Ptr) -> ();
    // D959 to D961: DPAPI's key files, secrets and output blocks.
    fn RegGetValueW(key: SPtr, sub: Ptr, value: Ptr, flags: u32, ty: Ptr, data: Ptr, cb: Ptr) -> u32;
    fn RegCreateKeyExW(key: SPtr, sub: Ptr, reserved: u32, class: Ptr, options: u32, access: u32, sa: Ptr, out: Ptr, disposition: Ptr) -> u32;
    fn RegSetValueExW(key: SPtr, name: Ptr, reserved: u32, ty: u32, data: Ptr, cb: u32) -> u32;
    fn Sleep(ms: u32) -> ();
    fn CreateDirectoryW(path: Ptr, sa: Ptr) -> u32;
    fn WriteFile(file: SPtr, buffer: Ptr, len: u32, written: Ptr, overlapped: Ptr) -> u32;
    fn FlushFileBuffers(file: SPtr) -> u32;
    fn DeleteFileW(path: Ptr) -> u32;
    fn MoveFileExW(from: Ptr, to: Ptr, flags: u32) -> u32;
    fn LocalAlloc(flags: u32, bytes: Ptr) -> u64;
    fn LocalFree(mem: Ptr) -> u64;
    fn OpenProcessToken(process: SPtr, access: u32, token: Ptr) -> u32;
    fn GetTokenInformation(token: SPtr, class: u32, info: Ptr, len: u32, ret: Ptr) -> u32;
    fn GetSystemDirectoryW(buffer: Ptr, size: u32) -> u32;
}

guest_common::imports! { "minwine_bcrypt", raw_bcrypt;
    fn BCryptCreateHash(alg: Ptr, out: Ptr, object: Ptr, cb_object: u32, secret: Ptr, cb_secret: u32, flags: u32) -> u32;
    fn BCryptHashData(hash: Ptr, data: Ptr, len: u32, flags: u32) -> u32;
    fn BCryptFinishHash(hash: Ptr, out: Ptr, len: u32, flags: u32) -> u32;
    fn BCryptDestroyHash(hash: Ptr) -> u32;
    fn BCryptImportKeyPair(alg: Ptr, import: Ptr, blob_type: Ptr, key: Ptr, input: Ptr, len: u32, flags: u32) -> u32;
    fn BCryptVerifySignature(key: Ptr, padding: Ptr, hash: Ptr, cb_hash: u32, sig: Ptr, cb_sig: u32, flags: u32) -> u32;
    fn BCryptDestroyKey(key: Ptr) -> u32;
    fn BCryptGenRandom(alg: Ptr, buffer: Ptr, len: u32, flags: u32) -> u32;
    // D1027: CryptHashCertificate2's algorithm by name.
    fn BCryptOpenAlgorithmProvider(out: Ptr, alg_id: Ptr, implementation: Ptr, flags: u32) -> u32;
    fn BCryptGetProperty(object: Ptr, property: Ptr, out: Ptr, cb: u32, result: Ptr, flags: u32) -> u32;
    fn BCryptCloseAlgorithmProvider(alg: Ptr, flags: u32) -> u32;
    fn BCryptHash(alg: Ptr, secret: Ptr, cb_secret: u32, input: Ptr, cb_input: u32, out: Ptr, cb_out: u32) -> u32;
}

guest_common::process_heap!(RtlAllocateHeap, RtlFreeHeap);

// The blocks CryptProtectData and CryptUnprotectData hand out (D959).
guest_common::local_mem!(LocalAlloc, LocalFree);
