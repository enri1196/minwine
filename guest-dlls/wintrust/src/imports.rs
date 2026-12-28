//! Functions imported from our ntdll.dll, kernelbase.dll, bcrypt.dll and
//! (since D954, for `WTD_STATEACTION_VERIFY`'s state) crypt32.dll,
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
    fn CreateFileMappingW(
        file: (crate::handle::Handle), sa: Ptr, protect: u32, size_high: u32, size_low: u32,
        name: (crate::ptr::GuestPtr<u16>),
    ) -> SPtr as wide_s;
    fn MapViewOfFile(
        section: (crate::handle::Handle), access: u32, offset_high: u32, offset_low: u32, size: Ptr,
    ) -> Ptr as wide;
    fn UnmapViewOfFile(view: (crate::ptr::GuestPtr<u8>)) -> u32;
    fn CloseHandle(handle: (crate::handle::Handle)) -> u32;
    fn GetSystemTimeAsFileTime(out: (crate::ptr::GuestPtr<u64>)) -> ();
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
    // `padding` is the structure that `flags` names.
    fn BCryptVerifySignature(
        key: (crate::handle::HBcryptKey), padding: Ptr, hash: (crate::ptr::GuestPtr<u8>), cb_hash: u32,
        sig: (crate::ptr::GuestPtr<u8>), cb_sig: u32, flags: u32,
    ) -> u32;
    fn BCryptDestroyKey(key: (crate::handle::HBcryptKey)) -> u32;
}

guest_common::imports! { "minwine_crypt32", raw_crypt32;
    fn CertCreateContext(
        ty: u32, encoding: u32, pb: (crate::ptr::GuestPtr<u8>), cb: u32, flags: u32, para: Ptr,
    ) -> Ptr as wide;
    fn CertFreeCertificateContext(ctx: (crate::ptr::GuestPtr<nt_types::abi::CertContext>)) -> i32;
    fn CertCloseStore(store: (crate::handle::HCertStore), flags: u32) -> i32;
    fn CryptMsgClose(msg: (crate::handle::HCryptMsg)) -> i32;
    fn CertGetCertificateChain(
        engine: (crate::handle::HCertChainEngine), ctx: (crate::ptr::GuestPtr<nt_types::abi::CertContext>),
        time: (crate::ptr::GuestPtr<u64>), additional: (crate::handle::HCertStore),
        para: (crate::ptr::GuestPtr<certs::layout::CertChainParaHead>), flags: u32, reserved: Ptr,
        out: (crate::ptr::GuestPtr<crate::ptr::GuestPtr<certs::layout::CertChainContext>>),
    ) -> i32;
    fn CertFreeCertificateChain(chain: (crate::ptr::GuestPtr<certs::layout::CertChainContext>)) -> ();
    // The verified signature's store and message for the state (D1015, D1362).
    fn CertOpenStore(
        provider: Ptr, encoding: u32, prov: (crate::handle::HCryptProv), flags: u32,
        para: (crate::ptr::GuestPtr<nt_types::abi::CryptBlob>),
    ) -> Ptr as wide;
    fn CryptMsgOpenToDecode(
        encoding: u32, flags: u32, msg_type: u32, prov: (crate::handle::HCryptProv), recipient: Ptr, stream: Ptr,
    ) -> Ptr as wide;
    fn CryptMsgUpdate(msg: (crate::handle::HCryptMsg), data: (crate::ptr::GuestPtr<u8>), len: u32, last: i32) -> i32;
}

guest_common::process_heap!(RtlAllocateHeap, RtlFreeHeap);
