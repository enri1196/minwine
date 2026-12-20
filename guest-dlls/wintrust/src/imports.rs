//! Functions imported from our ntdll.dll, kernelbase.dll, bcrypt.dll and
//! (since D954, for `WTD_STATEACTION_VERIFY`'s state) crypt32.dll,
//! through the import libraries guest-build generates from their
//! `exports.def`.
//!
//! Each import gets a safe wrapper of the same name: the arguments are
//! integers and guest pointers (numbers). On a host `cargo check` there is
//! nothing to link, so the wrappers are compiled to a fail-fast there.

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn RtlAllocateHeap(heap: u64, flags: u32, size: u64) -> u64;
    fn RtlFreeHeap(heap: u64, flags: u32, ptr: u64) -> u8;
    fn NtOpenKey(key: u64, access: u32, oa: u64) -> u32;
    fn NtEnumerateKey(key: u64, index: u32, class: u32, info: u64, length: u32, result: u64) -> u32;
    fn NtQueryValueKey(key: u64, name: u64, class: u32, info: u64, length: u32, result: u64) -> u32;
    fn NtClose(handle: u64) -> u32;
}

guest_common::imports! { "minwine_kernelbase", raw_kernelbase;
    fn CreateFileW(name: u64, access: u32, share: u32, sa: u64, disposition: u32, flags: u32, template: u64) -> u64;
    fn GetFileSizeEx(file: u64, size: u64) -> u32;
    fn ReadFile(file: u64, buffer: u64, len: u32, read: u64, overlapped: u64) -> u32;
    fn CloseHandle(handle: u64) -> u32;
    fn GetSystemTimeAsFileTime(ft: u64) -> ();
}

guest_common::imports! { "minwine_bcrypt", raw_bcrypt;
    fn BCryptCreateHash(alg: u64, out: u64, object: u64, cb_object: u32, secret: u64, cb_secret: u32, flags: u32) -> u32;
    fn BCryptHashData(hash: u64, data: u64, len: u32, flags: u32) -> u32;
    fn BCryptFinishHash(hash: u64, out: u64, len: u32, flags: u32) -> u32;
    fn BCryptDestroyHash(hash: u64) -> u32;
    fn BCryptImportKeyPair(alg: u64, import: u64, blob_type: u64, key: u64, blob: u64, len: u32, flags: u32) -> u32;
    fn BCryptVerifySignature(key: u64, padding: u64, hash: u64, cb_hash: u32, sig: u64, cb_sig: u32, flags: u32) -> u32;
    fn BCryptDestroyKey(key: u64) -> u32;
}

guest_common::imports! { "minwine_crypt32", raw_crypt32;
    fn CryptQueryObject(object_type: u32, object: u64, content: u32, format: u32, flags: u32, encoding: u64, content_type: u64, format_type: u64, store: u64, msg: u64, context: u64) -> i32;
    fn CertCreateContext(ty: u32, encoding: u32, pb: u64, cb: u32, flags: u32, para: u64) -> u64;
    fn CertFreeCertificateContext(ctx: u64) -> i32;
    fn CertCloseStore(store: u64, flags: u32) -> i32;
    fn CryptMsgClose(msg: u64) -> i32;
    fn CertGetCertificateChain(engine: u64, ctx: u64, time: u64, additional: u64, para: u64, flags: u32, reserved: u64, out: u64) -> i32;
    fn CertFreeCertificateChain(chain: u64) -> ();
    // D1015: a secondary signature's store and message for the state.
    fn CertOpenStore(provider: u64, encoding: u32, prov: u64, flags: u32, para: u64) -> u64;
    fn CryptMsgOpenToDecode(encoding: u32, flags: u32, msg_type: u32, prov: u64, recipient: u64, stream: u64) -> u64;
    fn CryptMsgUpdate(msg: u64, data: u64, len: u32, last: i32) -> i32;
}

guest_common::process_heap!(RtlAllocateHeap, RtlFreeHeap);
