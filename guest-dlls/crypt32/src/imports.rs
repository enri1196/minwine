//! Functions imported from our ntdll.dll, kernelbase.dll and bcrypt.dll,
//! through the import libraries guest-build generates from their
//! `exports.def`.
//!
//! Each import gets a safe wrapper of the same name: the arguments are
//! integers, handles and guest pointers. On a host `cargo check` there is
//! nothing to link, so the wrappers are compiled to a fail-fast there.

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn RtlAllocateHeap(heap: SPtr, flags: u32, size: Ptr) -> Ptr as wide;
    fn RtlFreeHeap(heap: SPtr, flags: u32, ptr: Ptr) -> u8;
}

guest_common::imports! { "minwine_kernelbase", raw_kernelbase;
    fn CreateFileW(
        name: (crate::ptr::GuestPtr<u16>), access: u32, share: u32, sa: Ptr, disposition: u32, flags: u32,
        template: (crate::handle::Handle),
    ) -> SPtr as wide_s;
    fn GetFileSizeEx(file: (crate::handle::Handle), size: (crate::ptr::GuestPtr<u64>)) -> u32;
    fn ReadFile(
        file: (crate::handle::Handle), buffer: (crate::ptr::GuestPtr<u8>), len: u32,
        read: (crate::ptr::GuestPtr<u32>), overlapped: Ptr,
    ) -> u32;
    fn CloseHandle(handle: (crate::handle::Handle)) -> u32;
    fn WideCharToMultiByte(
        cp: u32, flags: u32, wide: (crate::ptr::GuestPtr<u16>), n: i32, out: (crate::ptr::GuestPtr<u8>), cb: i32,
        default: (crate::ptr::GuestPtr<u8>), used: (crate::ptr::GuestPtr<u32>),
    ) -> i32;
    fn MultiByteToWideChar(
        cp: u32, flags: u32, s: (crate::ptr::GuestPtr<u8>), n: i32, wide: (crate::ptr::GuestPtr<u16>), cch: i32,
    ) -> i32;
    fn RegOpenKeyExW(
        key: (crate::handle::Handle), sub: (crate::ptr::GuestPtr<u16>), options: u32, access: u32,
        out: (crate::ptr::GuestPtr<crate::handle::Handle>),
    ) -> u32;
    fn RegEnumKeyExW(
        key: (crate::handle::Handle), index: u32, name: (crate::ptr::GuestPtr<u16>),
        cch: (crate::ptr::GuestPtr<u32>), reserved: Ptr, class: (crate::ptr::GuestPtr<u16>),
        cch_class: (crate::ptr::GuestPtr<u32>), time: (crate::ptr::GuestPtr<nt_types::abi::FileTime>),
    ) -> u32;
    fn RegQueryValueExW(
        key: (crate::handle::Handle), name: (crate::ptr::GuestPtr<u16>), reserved: Ptr,
        ty: (crate::ptr::GuestPtr<u32>), data: (crate::ptr::GuestPtr<u8>), cb: (crate::ptr::GuestPtr<u32>),
    ) -> u32;
    fn RegCloseKey(key: (crate::handle::Handle)) -> u32;
    fn GetSystemTimeAsFileTime(out: (crate::ptr::GuestPtr<nt_types::abi::FileTime>)) -> ();
    // D959 to D961: DPAPI's key files, secrets and output blocks.
    fn RegGetValueW(
        key: (crate::handle::Handle), sub: (crate::ptr::GuestPtr<u16>), value: (crate::ptr::GuestPtr<u16>), flags: u32,
        ty: (crate::ptr::GuestPtr<u32>), data: (crate::ptr::GuestPtr<u16>), cb: (crate::ptr::GuestPtr<u32>),
    ) -> u32;
    fn RegCreateKeyExW(
        key: (crate::handle::Handle), sub: (crate::ptr::GuestPtr<u16>), reserved: u32,
        class: (crate::ptr::GuestPtr<u16>), options: u32, access: u32, sa: Ptr,
        out: (crate::ptr::GuestPtr<crate::handle::Handle>), disposition: (crate::ptr::GuestPtr<u32>),
    ) -> u32;
    fn RegSetValueExW(
        key: (crate::handle::Handle), name: (crate::ptr::GuestPtr<u16>), reserved: u32, ty: u32,
        data: (crate::ptr::GuestPtr<u8>), cb: u32,
    ) -> u32;
    fn Sleep(ms: u32) -> ();
    fn CreateDirectoryW(path: (crate::ptr::GuestPtr<u16>), sa: Ptr) -> u32;
    fn WriteFile(
        file: (crate::handle::Handle), buffer: (crate::ptr::GuestPtr<u8>), len: u32,
        written: (crate::ptr::GuestPtr<u32>), overlapped: Ptr,
    ) -> u32;
    fn FlushFileBuffers(file: (crate::handle::Handle)) -> u32;
    fn DeleteFileW(path: (crate::ptr::GuestPtr<u16>)) -> u32;
    fn MoveFileExW(from: (crate::ptr::GuestPtr<u16>), to: (crate::ptr::GuestPtr<u16>), flags: u32) -> u32;
    fn LocalAlloc(flags: u32, bytes: Ptr) -> Ptr as wide;
    fn LocalFree(mem: Ptr) -> Ptr as wide;
    fn OpenProcessToken(
        process: (crate::handle::Handle), access: u32, token: (crate::ptr::GuestPtr<crate::handle::Handle>),
    ) -> u32;
    fn GetTokenInformation(
        token: (crate::handle::Handle), class: u32, info: (crate::ptr::GuestPtr<u8>), len: u32,
        ret: (crate::ptr::GuestPtr<u32>),
    ) -> u32;
    fn GetSystemDirectoryW(buffer: (crate::ptr::GuestPtr<u16>), size: u32) -> u32;
}

guest_common::imports! { "minwine_bcrypt", raw_bcrypt;
    fn BCryptCreateHash(
        alg: (crate::handle::HBcryptAlg), out: (crate::ptr::GuestPtr<crate::handle::HBcryptHash>),
        object: (crate::ptr::GuestPtr<u8>), cb_object: u32, secret: (crate::ptr::GuestPtr<u8>), cb_secret: u32,
        flags: u32,
    ) -> u32;
    fn BCryptHashData(
        hash: (crate::handle::HBcryptHash), data: (crate::ptr::GuestPtr<u8>), len: u32, flags: u32,
    ) -> u32;
    fn BCryptFinishHash(
        hash: (crate::handle::HBcryptHash), out: (crate::ptr::GuestPtr<u8>), len: u32, flags: u32,
    ) -> u32;
    fn BCryptDestroyHash(hash: (crate::handle::HBcryptHash)) -> u32;
    fn BCryptImportKeyPair(
        alg: (crate::handle::HBcryptAlg), import: (crate::handle::HBcryptKey), blob_type: (crate::ptr::GuestPtr<u16>),
        key: (crate::ptr::GuestPtr<crate::handle::HBcryptKey>), input: (crate::ptr::GuestPtr<u8>), len: u32,
        flags: u32,
    ) -> u32;
    fn BCryptVerifySignature(
        key: (crate::handle::HBcryptKey), padding: Ptr, hash: (crate::ptr::GuestPtr<u8>), cb_hash: u32,
        sig: (crate::ptr::GuestPtr<u8>), cb_sig: u32, flags: u32,
    ) -> u32;
    fn BCryptDestroyKey(key: (crate::handle::HBcryptKey)) -> u32;
    fn BCryptGenRandom(
        alg: (crate::handle::HBcryptAlg), buffer: (crate::ptr::GuestPtr<u8>), len: u32, flags: u32,
    ) -> u32;
    // D1027: CryptHashCertificate2's algorithm by name.
    fn BCryptOpenAlgorithmProvider(
        out: (crate::ptr::GuestPtr<crate::handle::HBcryptAlg>), alg_id: (crate::ptr::GuestPtr<u16>),
        implementation: (crate::ptr::GuestPtr<u16>), flags: u32,
    ) -> u32;
    fn BCryptGetProperty(
        object: (crate::handle::HBcryptAlg), property: (crate::ptr::GuestPtr<u16>), out: (crate::ptr::GuestPtr<u32>),
        cb: u32, result: (crate::ptr::GuestPtr<u32>), flags: u32,
    ) -> u32;
    fn BCryptCloseAlgorithmProvider(alg: (crate::handle::HBcryptAlg), flags: u32) -> u32;
    fn BCryptHash(
        alg: (crate::handle::HBcryptAlg), secret: (crate::ptr::GuestPtr<u8>), cb_secret: u32,
        input: (crate::ptr::GuestPtr<u8>), cb_input: u32, out: (crate::ptr::GuestPtr<u8>), cb_out: u32,
    ) -> u32;
}

guest_common::process_heap!(RtlAllocateHeap, RtlFreeHeap);

// The blocks CryptProtectData and CryptUnprotectData hand out (D959).
guest_common::local_mem!(LocalAlloc, LocalFree);
