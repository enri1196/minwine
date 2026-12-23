//! Functions imported from our ntdll.dll, kernelbase.dll, bcrypt.dll and
//! (since D954, for `WTD_STATEACTION_VERIFY`'s state) crypt32.dll,
//! through the import libraries guest-build generates from their
//! `exports.def`.
//!
//! Each import gets a safe wrapper of the same name: the arguments are
//! integers and guest pointers (numbers). On a host `cargo check` there is
//! nothing to link, so the wrappers are compiled to a fail-fast there.

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn RtlAllocateHeap(heap: SPtr, flags: u32, size: Ptr) -> u64;
    fn RtlFreeHeap(heap: SPtr, flags: u32, ptr: Ptr) -> u8;
    fn NtOpenKey(key: Ptr, access: u32, oa: Ptr) -> u32;
    fn NtEnumerateKey(key: SPtr, index: u32, class: u32, info: Ptr, length: u32, result: Ptr) -> u32;
    fn NtQueryValueKey(key: SPtr, name: Ptr, class: u32, info: Ptr, length: u32, result: Ptr) -> u32;
    fn NtClose(handle: SPtr) -> u32;
}

guest_common::imports! { "minwine_kernelbase", raw_kernelbase;
    fn CreateFileW(name: Ptr, access: u32, share: u32, sa: Ptr, disposition: u32, flags: u32, template: SPtr) -> u64;
    fn GetFileSizeEx(file: SPtr, size: Ptr) -> u32;
    fn ReadFile(file: SPtr, buffer: Ptr, len: u32, read: Ptr, overlapped: Ptr) -> u32;
    fn CloseHandle(handle: SPtr) -> u32;
    fn GetSystemTimeAsFileTime(ft: Ptr) -> ();
}

guest_common::imports! { "minwine_bcrypt", raw_bcrypt;
    fn BCryptCreateHash(alg: Ptr, out: Ptr, object: Ptr, cb_object: u32, secret: Ptr, cb_secret: u32, flags: u32) -> u32;
    fn BCryptHashData(hash: Ptr, data: Ptr, len: u32, flags: u32) -> u32;
    fn BCryptFinishHash(hash: Ptr, out: Ptr, len: u32, flags: u32) -> u32;
    fn BCryptDestroyHash(hash: Ptr) -> u32;
    fn BCryptImportKeyPair(alg: Ptr, import: Ptr, blob_type: Ptr, key: Ptr, blob: Ptr, len: u32, flags: u32) -> u32;
    fn BCryptVerifySignature(key: Ptr, padding: Ptr, hash: Ptr, cb_hash: u32, sig: Ptr, cb_sig: u32, flags: u32) -> u32;
    fn BCryptDestroyKey(key: Ptr) -> u32;
}

guest_common::imports! { "minwine_crypt32", raw_crypt32;
    fn CryptQueryObject(object_type: u32, object: Ptr, content: u32, format: u32, flags: u32, encoding: Ptr, content_type: Ptr, format_type: Ptr, store: Ptr, msg: Ptr, context: Ptr) -> i32;
    fn CertCreateContext(ty: u32, encoding: u32, pb: Ptr, cb: u32, flags: u32, para: Ptr) -> u64;
    fn CertFreeCertificateContext(ctx: Ptr) -> i32;
    fn CertCloseStore(store: Ptr, flags: u32) -> i32;
    fn CryptMsgClose(msg: Ptr) -> i32;
    fn CertGetCertificateChain(engine: SPtr, ctx: Ptr, time: Ptr, additional: Ptr, para: Ptr, flags: u32, reserved: Ptr, out: Ptr) -> i32;
    fn CertFreeCertificateChain(chain: Ptr) -> ();
    // D1015: a secondary signature's store and message for the state.
    fn CertOpenStore(provider: SPtr, encoding: u32, prov: Ptr, flags: u32, para: Ptr) -> u64;
    fn CryptMsgOpenToDecode(encoding: u32, flags: u32, msg_type: u32, prov: Ptr, recipient: Ptr, stream: Ptr) -> u64;
    fn CryptMsgUpdate(msg: Ptr, data: Ptr, len: u32, last: i32) -> i32;
}

guest_common::process_heap!(RtlAllocateHeap, RtlFreeHeap);
