//! Signed messages and the helpers God of War Ragnarök's signature checks
//! import (M11, D954): `CryptVerifyMessageSignature` over
//! `certs::message`, `CryptDecodeObject`, `CertVerifyTimeValidity`,
//! `CryptMemAlloc` and `CryptMemFree`.

use alloc::vec::Vec;
use nt_types::Ptr;
use nt_types::wide;

use certs::cert::Cert;
use certs::message::{self, Decoded, Give, Message, give};
use certs::pkcs7::{IndirectData, SignedData};
use certs::{asn1, layout, status};
use guest_common::field;
use nt_types::abi::{CertContext, CertInfo, CertPublicKeyInfo, CryptBlob, CryptDecodePara, FileTime, Plain};

use crate::context::{CertRef, Context};
use crate::handle::{HBcryptAlg, HCertStore, HCryptMsg, HCryptProv};
use crate::imports::{self as k, HeapBlock, LocalBlock, ProcessHeap};
use crate::ptr::{self, GuestFn, GuestPtr, GuestSlice, read_struct, read_text, start_of, start_of_mut};
use crate::{
    Bcrypt, Bytes, CertCloseStore, Entry, Kind, MAX_BLOB, MSGS, Msg, STORES, answer, bytes, copy_blob, copy_in,
    copy_slice, fail, install, now, subject_of,
};

/// `PKCS_7_ASN_ENCODING`.
const PKCS_7_ASN_ENCODING: u32 = 0x0001_0000;
/// `X509_ASN_ENCODING`.
const X509_ASN_ENCODING: u32 = 0x0000_0001;
/// The message encoding's half of an encoding type (`GET_CMSG_ENCODING_TYPE`).
const CMSG_ENCODING_MASK: u32 = 0xFFFF_0000;
/// The largest message taken (a PE's signature is tens of KiB).
const MAX_MESSAGE: usize = 1 << 26;
/// Certificates a message's store holds at most.
const MAX_MESSAGE_CERTS: usize = 256;
/// `PKCS_UTC_TIME`.
const PKCS_UTC_TIME: u64 = 17;
/// `szOID_RSA_signingTime`, whose decoder is `PKCS_UTC_TIME`'s.
const SZ_OID_RSA_SIGNING_TIME: &[u8] = b"1.2.840.113549.1.9.5";
/// `CNG_RSA_PUBLIC_KEY_BLOB` (D1015).
const CNG_RSA_PUBLIC_KEY_BLOB: u64 = 72;
/// `SPC_INDIRECT_DATA_CONTENT_STRUCT` (`wintrust.h`, D1027).
const SPC_INDIRECT_DATA_CONTENT_STRUCT: u64 = 2003;
/// `SPC_INDIRECT_DATA_OBJID` (D1027).
const SPC_INDIRECT_DATA_OBJID: &[u8] = b"1.3.6.1.4.1.311.2.1.4";

nt_types::abi_struct! {
    #[layout(size = 32, x86 = 0x14, plain)]
    /// `CRYPT_VERIFY_MESSAGE_PARA`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct CryptVerifyMessagePara {
        pub cb_size: u32 = 0 | 0x0,
        pub dw_msg_and_cert_encoding_type: u32 = 4 | 0x4,
        pub h_crypt_prov: Ptr = 8 | 0x8,
        pub pfn_get_signer_certificate: Ptr = 16 | 0xc,
        pub pv_get_arg: Ptr = 24 | 0x10,
    }
}

/// `PFN_CRYPT_GET_SIGNER_CERTIFICATE`: a function of the program's that finds
/// the signer's certificate, whose context is the caller's to free.
type PfnGetSignerCertificate =
    extern "system" fn(arg: Ptr, encoding: u32, signer: GuestPtr<CertInfo>, store: HCertStore) -> GuestPtr<CertContext>;

/// `PFN_CRYPT_ALLOC`: a function of the program's that allocates `cb` bytes.
type PfnCryptAlloc = extern "system" fn(cb: Ptr) -> GuestPtr<u8>;

/// A copy of each of `sd`'s certificates, as a store's entries.
fn entries(sd: &SignedData<'_>) -> Result<Vec<Entry, ProcessHeap>, u32> {
    let mut certs = Vec::new_in(ProcessHeap::new());
    for c in sd.certificate_encodings().take(MAX_MESSAGE_CERTS) {
        let der = copy_slice(c).ok_or(status::ERROR_NOT_ENOUGH_MEMORY)?;
        certs.try_reserve(1).map_err(|_| status::ERROR_NOT_ENOUGH_MEMORY)?;
        certs.push(Entry::new(der));
    }
    Ok(certs)
}

/// The message's certificates as a memory store (the message's own store,
/// `hMsgCertStore` of the callback): its handle.
fn message_store(m: &Message<'_>) -> Result<HCertStore, u32> {
    install(entries(&m.sd)?, Kind::Memory).ok_or(status::ERROR_NOT_ENOUGH_MEMORY)
}

/// The entries of `CertOpenStore(CERT_STORE_PROV_PKCS7, encoding, ...,
/// pvPara)` (Learn, D1015): `pvPara` a `CRYPT_DATA_BLOB` of an encoded
/// PKCS #7 signed message, whose certificates the store holds (its CRLs
/// and CTLs are not kept, `limit crypt32-crl-ctl`). Learn says the encoding
/// names both the message's and the certificates'; one without both, or a
/// NULL `pvPara`, is `E_INVALIDARG` (inferred). A blob that is not a signed
/// message fails as `CryptMsgUpdate` does ([`decode_signed`]).
pub(crate) fn pkcs7_store_entries(encoding: u32, para: GuestPtr<CryptBlob>) -> Result<Vec<Entry, ProcessHeap>, u32> {
    if encoding & (X509_ASN_ENCODING | PKCS_7_ASN_ENCODING) != X509_ASN_ENCODING | PKCS_7_ASN_ENCODING || para.is_null()
    {
        return Err(status::E_INVALIDARG);
    }
    let blob = copy_blob(para.read(), MAX_MESSAGE, status::ERROR_NOT_ENOUGH_MEMORY)?;
    entries(&decode_signed(&blob)?)
}

/// `blob` as a signed message (D1015): `certs::message`'s decoding, a
/// PKCS #7 content type minwine does not decode `ERROR_NOT_SUPPORTED` with
/// a log line (`limit crypt32-msg-decode`), any other type
/// `CRYPT_E_INVALID_MSG_TYPE` (inferred, from `CryptMsgUpdate`'s errors).
fn decode_signed(blob: &[u8]) -> Result<SignedData<'_>, u32> {
    match message::decode_content_info(blob)? {
        Decoded::Signed(sd) => Ok(sd),
        Decoded::Other(o) if Decoded::is_pkcs7_type(o) => {
            guest_common::log::log(&[
                b"crypt32.dll: a PKCS #7 message that is not signed is not decoded (limit crypt32-msg-decode)",
            ]);
            Err(status::ERROR_NOT_SUPPORTED)
        }
        Decoded::Other(_) => Err(status::CRYPT_E_INVALID_MSG_TYPE),
    }
}

/// `CMSG_DETACHED_FLAG`.
const CMSG_DETACHED_FLAG: u32 = 0x4;

/// `HCRYPTMSG CryptMsgOpenToDecode(DWORD dwMsgEncodingType, DWORD dwFlags,
/// DWORD dwMsgType, HCRYPTPROV_LEGACY hCryptProv, PCERT_INFO
/// pRecipientInfo, PCMSG_STREAM_INFO pStreamInfo)` (Learn, D1015): a
/// message that `CryptMsgUpdate` fills and decodes at its final call.
/// `hCryptProv` is not used (Learn), so `CMSG_CRYPT_RELEASE_CONTEXT_FLAG`
/// has nothing to release. An encoding without `PKCS_7_ASN_ENCODING`, or a
/// non-NULL `pRecipientInfo` (Learn: reserved, must be NULL), is
/// `E_INVALIDARG` (inferred status). Streaming, detached messages and a
/// message type given for a headerless message are `ERROR_NOT_SUPPORTED`
/// (`limit crypt32-msg-decode`); a type above `CMSG_HASHED` is
/// `CRYPT_E_INVALID_MSG_TYPE` (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn CryptMsgOpenToDecode(
    encoding: u32,
    flags: u32,
    msg_type: u32,
    _prov: HCryptProv,
    recipient: GuestPtr<CertInfo>,
    stream: Ptr,
) -> HCryptMsg {
    let none = HCryptMsg::NULL;
    if encoding & PKCS_7_ASN_ENCODING == 0 || !recipient.is_null() {
        return fail(status::E_INVALIDARG, none);
    }
    match msg_type {
        0 => {}
        1..=5 => return fail(status::ERROR_NOT_SUPPORTED, none),
        _ => return fail(status::CRYPT_E_INVALID_MSG_TYPE, none),
    }
    if stream != 0 || flags & CMSG_DETACHED_FLAG != 0 {
        return fail(status::ERROR_NOT_SUPPORTED, none);
    }
    let m = Msg { data: Vec::new_in(ProcessHeap::new()), ready: false, finished: false };
    match guest_common::try_box!(m, ProcessHeap::new()).ok().and_then(|b| MSGS.insert(b).ok()) {
        Some(h) => h,
        None => fail(status::ERROR_NOT_ENOUGH_MEMORY, none),
    }
}

impl Msg {
    /// The work of `CryptMsgUpdate`.
    fn update(&mut self, part: GuestSlice<u8>, last: bool) -> Result<(), u32> {
        if self.finished {
            // After the final update, more data is an error (inferred status).
            return Err(status::CRYPT_E_MSG_ERROR);
        }
        let n = part.len();
        if n != 0 && part.ptr().is_null() {
            return Err(status::E_INVALIDARG);
        }
        if self.data.len() + n > MAX_MESSAGE {
            return Err(status::ERROR_NOT_ENOUGH_MEMORY);
        }
        if n != 0 {
            let part = copy_in(part).ok_or(status::ERROR_NOT_ENOUGH_MEMORY)?;
            self.data.try_reserve(n).map_err(|_| status::ERROR_NOT_ENOUGH_MEMORY)?;
            self.data.extend_from_slice(&part);
        }
        if !last {
            return Ok(());
        }
        self.finished = true;
        let decoded =
            decode_signed(&self.data).and_then(|sd| copy_slice(sd.raw).ok_or(status::ERROR_NOT_ENOUGH_MEMORY));
        match decoded {
            Ok(ci) => {
                self.data = ci;
                self.ready = true;
                Ok(())
            }
            Err(e) => {
                self.data = Vec::new_in(ProcessHeap::new());
                Err(e)
            }
        }
    }
}

/// `BOOL CryptMsgUpdate(HCRYPTMSG hCryptMsg, const BYTE *pbData, DWORD
/// cbData, BOOL fFinal)` (Learn, D1015), for a message from
/// `CryptMsgOpenToDecode`: the data is collected, and the final call
/// decodes it, as one non-detached message. Learn's errors where they
/// apply: `CRYPT_E_INVALID_MSG_TYPE` for a message that is not signed (a
/// PKCS #7 type minwine does not decode is `ERROR_NOT_SUPPORTED`, `limit
/// crypt32-msg-decode`), the ASN.1 errors for one that does not decode
/// (D954 rule 2). A handle that is not a live message, or one from
/// `CryptQueryObject`, is `E_INVALIDARG` / `CRYPT_E_MSG_ERROR` (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn CryptMsgUpdate(msg: HCryptMsg, pb: GuestPtr<u8>, cb: u32, last: i32) -> i32 {
    let updated = {
        let mut msgs = MSGS.lock();
        match msgs.get(msg) {
            Some(m) => m.update(GuestSlice::new(pb, cb as usize), last != 0),
            None => Err(status::E_INVALIDARG),
        }
    };
    answer(updated)
}

/// The signer's certificate context: the default lookup in the message's
/// store, or the caller's `pfnGetSignerCertificate(pvGetArg,
/// dwCertEncodingType, pSignerId, hMsgCertStore)` with a `CERT_INFO` that
/// holds the signer's issuer and serial number (Learn).
fn signer_context(m: &Message<'_>, para: &CryptVerifyMessagePara, store: HCertStore) -> Result<CertRef, u32> {
    if para.pfn_get_signer_certificate == 0 {
        // Learn: without a callback the certificate comes from the
        // message's store; none there is `CRYPT_E_NOT_FOUND`, the error of
        // `CertGetSubjectCertificateFromStore` (inferred, D954 rule 5).
        let i = m.signer_cert_index().ok_or(status::CRYPT_E_NOT_FOUND)?;
        let mut stores = STORES.lock();
        return stores.get(store).and_then(|s| s.reference(i, store)).ok_or(status::ERROR_NOT_ENOUGH_MEMORY);
    }
    let (issuer, serial) = m.issuer_serial().unwrap_or((&[], &[]));
    let issuer = copy_slice(issuer).ok_or(status::ERROR_NOT_ENOUGH_MEMORY)?;
    let mut serial = copy_slice(serial).ok_or(status::ERROR_NOT_ENOUGH_MEMORY)?;
    serial.reverse();
    let blob = |b: &Bytes| CryptBlob {
        cb_data: b.len() as u32,
        pb_data: if b.is_empty() { 0 } else { nt_types::narrow(b.as_ptr() as u64) },
    };
    let mut info = CertInfo { issuer: blob(&issuer), serial_number: blob(&serial), ..CertInfo::default() };
    let find = GuestFn::<PfnGetSignerCertificate>::new(wide(para.pfn_get_signer_certificate));
    let ctx = find.call((para.pv_get_arg, para.dw_msg_and_cert_encoding_type, GuestPtr::of(&mut info), store));
    // The callback's own last error stands when it finds nothing
    // (inferred).
    if ctx.is_null() { Err(ptr::last_error()) } else { Ok(CertRef::from_raw(ctx)) }
}

/// The check of `CryptVerifyMessageSignature`, up to the signer's verified
/// context.
fn verify(para: GuestPtr<CryptVerifyMessagePara>, index: u32, signed: GuestSlice<u8>) -> Result<(Bytes, CertRef), u32> {
    // Learn: a wrong `cbSize` or a message encoding other than PKCS #7 is
    // `E_INVALIDARG` (a NULL `pVerifyPara` too, inferred).
    if para.is_null() {
        return Err(status::E_INVALIDARG);
    }
    let p = read_struct(para).ok_or(status::E_INVALIDARG)?;
    if p.cb_size as usize != CryptVerifyMessagePara::SIZE
        || p.dw_msg_and_cert_encoding_type & CMSG_ENCODING_MASK != PKCS_7_ASN_ENCODING
    {
        return Err(status::E_INVALIDARG);
    }
    if signed.len() > MAX_MESSAGE {
        return Err(status::ERROR_NOT_ENOUGH_MEMORY);
    }
    let blob = if signed.ptr().is_null() { Some(Vec::new_in(ProcessHeap::new())) } else { copy_in(signed) };
    let blob = blob.ok_or(status::ERROR_NOT_ENOUGH_MEMORY)?;
    let m = message::decode(&blob, index)?;
    let store = message_store(&m)?;
    let ctx = signer_context(&m, &p, store);
    // The store lives on while the signer's context does.
    CertCloseStore(store, 0);
    let ctx = ctx?;
    let der = ctx.context().certificate().ok_or(status::E_INVALIDARG)?;
    let cert = Cert::parse(&der).map_err(|_| status::CRYPT_E_ASN1_BADTAG)?;
    let mut cng = certs::bcrypt::Cng::<Bcrypt>::new();
    m.verify(&mut cng, &cert)?;
    let content = copy_slice(m.content()).ok_or(status::ERROR_NOT_ENOUGH_MEMORY)?;
    Ok((content, ctx))
}

/// `BOOL CryptVerifyMessageSignature(PCRYPT_VERIFY_MESSAGE_PARA pVerifyPara,
/// DWORD dwSignerIndex, const BYTE *pbSignedBlob, DWORD cbSignedBlob, BYTE
/// *pbDecoded, DWORD *pcbDecoded, PCCERT_CONTEXT *ppSignerCert)` (Learn,
/// D954): the signer's signature checked with its certificate's key, the
/// content in the size protocol (NULL `pbDecoded` gives the size, a short
/// buffer `ERROR_MORE_DATA` with the size), and the signer's certificate
/// as a context the caller frees. The chain and the validity time are not
/// checked (Learn). On any other failure `*pcbDecoded` is 0 and
/// `*ppSignerCert` NULL (inferred, D954 rule 6).
#[unsafe(no_mangle)]
pub extern "system" fn CryptVerifyMessageSignature(
    para: GuestPtr<CryptVerifyMessagePara>,
    index: u32,
    pb: GuestPtr<u8>,
    cb: u32,
    out: GuestPtr<u8>,
    pcb: GuestPtr<u32>,
    signer: GuestPtr<GuestPtr<CertContext>>,
) -> i32 {
    if !signer.is_null() {
        signer.write(GuestPtr::null());
    }
    let (content, ctx) = match verify(para, index, GuestSlice::new(pb, cb as usize)) {
        Ok(v) => v,
        Err(e) => {
            if !pcb.is_null() {
                pcb.write(0);
            }
            return fail(e, 0);
        }
    };
    if !pcb.is_null() {
        let g = give(pcb.read(), !out.is_null(), content.len());
        pcb.write(content.len() as u32);
        match g {
            Give::SizeOnly => {}
            Give::Write => ptr::write_bytes(out, &content),
            Give::MoreData => {
                drop(ctx);
                return fail(status::ERROR_MORE_DATA, 0);
            }
        }
    }
    if !signer.is_null() {
        signer.write(ctx.into_raw());
    }
    1
}

/// `LPVOID CryptMemAlloc(ULONG cbSize)` (Learn): a process-heap block,
/// zeroed (inferred), that `CryptMemFree` frees.
#[unsafe(no_mangle)]
pub extern "system" fn CryptMemAlloc(cb: u32) -> GuestPtr<u8> {
    HeapBlock::new_zeroed(u64::from(cb)).map_or(GuestPtr::null(), |b| GuestPtr::new(b.into_raw()))
}

/// `void CryptMemFree(LPVOID pv)` (Learn): NULL is ignored.
#[unsafe(no_mangle)]
pub extern "system" fn CryptMemFree(pv: GuestPtr<u8>) {
    drop(HeapBlock::from_raw(pv.addr()));
}

/// `LONG CertVerifyTimeValidity(LPFILETIME pTimeToVerify, PCERT_INFO
/// pCertInfo)` (Learn): -1 before `NotBefore`, 1 after `NotAfter`, else 0;
/// a NULL time is now. Both ends are within (inferred from Learn's
/// "before" and "after").
#[unsafe(no_mangle)]
pub extern "system" fn CertVerifyTimeValidity(time: GuestPtr<FileTime>, info: GuestPtr<CertInfo>) -> i32 {
    let now = if time.is_null() { now() } else { time.read() }.ticks();
    let i = info.read();
    if now < i.not_before.ticks() {
        -1
    } else if now > i.not_after.ticks() {
        1
    } else {
        0
    }
}

/// `CryptDecodeObject`'s struct type: a small number or an OID string.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum StructType<'a> {
    Number(u64),
    Oid(&'a [u8]),
}

/// A decoded value: plain bytes, or a structure whose pointers depend on
/// the address it is written at.
enum Value {
    Flat(Bytes),
    /// A `SIP_INDIRECT_DATA` (D1027): the `SpcIndirectDataContent`'s
    /// encoding, checked to parse.
    Indirect(Bytes),
}

/// The `SpcIndirectDataContent` encoded exactly in `der`.
fn indirect(der: &[u8]) -> Option<IndirectData<'_>> {
    IndirectData::parse(asn1::Tlv::whole(der).ok()?).ok()
}

impl Value {
    /// The bytes the caller gets.
    fn size(&self) -> usize {
        match self {
            Value::Flat(b) => b.len(),
            Value::Indirect(der) => indirect(der).map_or(0, |d| layout::sip_indirect_data_size(&d)),
        }
    }

    /// The value as written at `base`; `None` without memory.
    fn at(&self, base: u64) -> Option<Bytes> {
        match self {
            Value::Flat(b) => copy_slice(b),
            Value::Indirect(der) => {
                let d = indirect(der)?;
                let mut buf = bytes(layout::sip_indirect_data_size(&d))?;
                layout::write_sip_indirect_data(&d, base, &mut buf);
                Some(buf)
            }
        }
    }
}

/// The decoded value of the types minwine decodes, `None` for another type
/// (`limit crypt32-decode`).
fn decode_value(ty: StructType<'_>, der: &[u8]) -> Option<Result<Value, u32>> {
    let flat = |r: Result<Bytes, u32>| Some(r.map(Value::Flat));
    if ty == StructType::Number(CNG_RSA_PUBLIC_KEY_BLOB) {
        // D1015: a PKCS #1 `RSAPublicKey` as a `BCRYPT_RSAKEY_BLOB` (Learn).
        let mut buf = [0u8; certs::bcrypt::BLOB_MAX];
        return flat(
            certs::bcrypt::rsa_public_blob(der, &mut buf)
                .and_then(|b| copy_slice(b).ok_or(status::ERROR_NOT_ENOUGH_MEMORY)),
        );
    }
    if ty == StructType::Number(SPC_INDIRECT_DATA_CONTENT_STRUCT) || ty == StructType::Oid(SPC_INDIRECT_DATA_OBJID) {
        // D1027: Authenticode's `SpcIndirectDataContent` as a
        // `SIP_INDIRECT_DATA`. Windows' crypt32 reaches wintrust's decoder
        // through the OID function registry; minwine's decodes it itself.
        // A malformed one is `CRYPT_E_ASN1_BADTAG` (inferred).
        if indirect(der).is_none() {
            return Some(Err(status::CRYPT_E_ASN1_BADTAG));
        }
        return Some(copy_slice(der).map(Value::Indirect).ok_or(status::ERROR_NOT_ENOUGH_MEMORY));
    }
    let utc_time = matches!(ty, StructType::Number(PKCS_UTC_TIME))
        || matches!(ty, StructType::Oid(o) if o == SZ_OID_RSA_SIGNING_TIME);
    if utc_time {
        // A `FILETIME` of a UTCTime or GeneralizedTime (inferred: Learn
        // names the type `FILETIME` only).
        let v = asn1::Tlv::first(der).and_then(asn1::time).map(asn1::filetime);
        return flat(match v {
            Ok(ft) => copy_slice(&ft.to_le_bytes()).ok_or(status::ERROR_NOT_ENOUGH_MEMORY),
            Err(_) => Err(status::CRYPT_E_ASN1_BADTAG),
        });
    }
    None
}

/// One `minwine[guest]:` line per struct type minwine does not decode.
fn log_unsupported(ty: StructType<'_>) {
    let mut num = [0u8; 20];
    let name: &[u8] = match ty {
        StructType::Oid(o) => o,
        StructType::Number(mut n) => {
            let mut at = num.len();
            loop {
                at -= 1;
                num[at] = b'0' + (n % 10) as u8;
                n /= 10;
                if n == 0 {
                    break;
                }
            }
            &num[at..]
        }
    };
    guest_common::log::log(&[
        b"crypt32.dll!CryptDecodeObject: struct type ",
        name,
        b" is not decoded (limit crypt32-decode)",
    ]);
}

/// The value `CryptDecodeObject(Ex)` decodes: `encoded`, by `encoding` and
/// the struct type, a small number or an OID's text.
fn decode_object(encoding: u32, struct_type: GuestPtr<u8>, encoded: GuestSlice<u8>) -> Result<Value, u32> {
    if encoding & (X509_ASN_ENCODING | PKCS_7_ASN_ENCODING) == 0 {
        return Err(status::ERROR_FILE_NOT_FOUND);
    }
    let mut oid = [0u8; 64];
    let ty = if struct_type.addr() >> 16 == 0 {
        StructType::Number(struct_type.addr())
    } else {
        StructType::Oid(read_text(struct_type, &mut oid))
    };
    if encoded.len() > MAX_BLOB || (!encoded.is_empty() && encoded.ptr().is_null()) {
        return Err(status::E_INVALIDARG);
    }
    let der = copy_in(encoded).ok_or(status::ERROR_NOT_ENOUGH_MEMORY)?;
    match decode_value(ty, &der) {
        Some(r) => r,
        None => {
            log_unsupported(ty);
            Err(status::ERROR_NOT_SUPPORTED)
        }
    }
}

/// `BOOL CryptDecodeObject(DWORD dwCertEncodingType, LPCSTR lpszStructType,
/// const BYTE *pbEncoded, DWORD cbEncoded, DWORD dwFlags, void
/// *pvStructInfo, DWORD *pcbStructInfo)` (Learn): the value in the size
/// protocol. minwine decodes `PKCS_UTC_TIME` and `szOID_RSA_signingTime`
/// (D954) and `CNG_RSA_PUBLIC_KEY_BLOB` (D1015); another type is
/// `ERROR_NOT_SUPPORTED` with a log line (`limit crypt32-decode`), an
/// encoding with neither ASN.1 encoding `ERROR_FILE_NOT_FOUND` (Learn: no
/// decoding function).
#[unsafe(no_mangle)]
pub extern "system" fn CryptDecodeObject(
    encoding: u32,
    struct_type: GuestPtr<u8>,
    pb: GuestPtr<u8>,
    cb: u32,
    _flags: u32,
    out: GuestPtr<u8>,
    pcb: GuestPtr<u32>,
) -> i32 {
    if pcb.is_null() {
        return fail(status::E_INVALIDARG, 0);
    }
    let value = match decode_object(encoding, struct_type, GuestSlice::new(pb, cb as usize)) {
        Ok(v) => v,
        Err(e) => return fail(e, 0),
    };
    let size = value.size();
    let g = give(pcb.read(), !out.is_null(), size);
    pcb.write(size as u32);
    match g {
        Give::SizeOnly => 1,
        Give::Write => match value.at(out.addr()) {
            Some(b) => {
                ptr::write_bytes(out, &b);
                1
            }
            None => fail(status::ERROR_NOT_ENOUGH_MEMORY, 0),
        },
        Give::MoreData => fail(status::ERROR_MORE_DATA, 0),
    }
}

/// `CRYPT_DECODE_ALLOC_FLAG`.
const CRYPT_DECODE_ALLOC_FLAG: u32 = 0x8000;

/// `BOOL CryptDecodeObjectEx(DWORD dwCertEncodingType, LPCSTR
/// lpszStructType, const BYTE *pbEncoded, DWORD cbEncoded, DWORD dwFlags,
/// PCRYPT_DECODE_PARA pDecodePara, void *pvStructInfo, DWORD
/// *pcbStructInfo)` (Learn, D1015): `CryptDecodeObject`'s types and
/// statuses. With `CRYPT_DECODE_ALLOC_FLAG`, `pvStructInfo` receives a new
/// block holding the value and `*pcbStructInfo` its size (Learn): from
/// `pDecodePara->pfnAlloc` when both are given, else `LocalAlloc` (Learn),
/// with `LMEM_FIXED` (inferred). A `pfnAlloc` is read only when `cbSize`
/// covers it (inferred). A NULL `pcbStructInfo`, or a NULL `pvStructInfo`
/// with the flag, is `E_INVALIDARG` (inferred); a failed allocation
/// `ERROR_NOT_ENOUGH_MEMORY` (inferred). The other flags change nothing
/// for these types (the value is always copied).
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn CryptDecodeObjectEx(
    encoding: u32,
    struct_type: GuestPtr<u8>,
    pb: GuestPtr<u8>,
    cb: u32,
    flags: u32,
    para: GuestPtr<CryptDecodePara>,
    out: GuestPtr<u8>,
    pcb: GuestPtr<u32>,
) -> i32 {
    if flags & CRYPT_DECODE_ALLOC_FLAG == 0 {
        return CryptDecodeObject(encoding, struct_type, pb, cb, flags, out, pcb);
    }
    // With the flag, `pvStructInfo` is where the new block's address goes.
    let out: GuestPtr<GuestPtr<u8>> = out.cast();
    if pcb.is_null() || out.is_null() {
        return fail(status::E_INVALIDARG, 0);
    }
    let value = match decode_object(encoding, struct_type, GuestSlice::new(pb, cb as usize)) {
        Ok(v) => v,
        Err(e) => return fail(e, 0),
    };
    // `pfnAlloc` counts when `cbSize` reaches past it (it ends at 16).
    let alloc = if para.is_null()
        || field!(para, CryptDecodePara.cb_size).read() < core::mem::offset_of!(CryptDecodePara, pfn_free) as u32
    {
        0
    } else {
        field!(para, CryptDecodePara.pfn_alloc).read()
    };
    let size = value.size();
    let block = if alloc != 0 {
        GuestFn::<PfnCryptAlloc>::new(wide(alloc)).call((size as Ptr,))
    } else {
        GuestPtr::new(LocalBlock::new(size as u64).map_or(0, LocalBlock::into_raw))
    };
    if block.is_null() {
        return fail(status::ERROR_NOT_ENOUGH_MEMORY, 0);
    }
    // The value as it reads at the block's address (D1027: a
    // `SIP_INDIRECT_DATA` points into its own block).
    let Some(bytes) = value.at(block.addr()) else {
        if alloc == 0 {
            drop(LocalBlock::from_raw(block.addr()));
        }
        return fail(status::ERROR_NOT_ENOUGH_MEMORY, 0);
    };
    ptr::write_bytes(block, &bytes);
    out.write(block);
    pcb.write(size as u32);
    1
}

// ------------------------------------------- Authenticode's checks (D1027)

/// `CMSG_CTRL_VERIFY_SIGNATURE`.
const CMSG_CTRL_VERIFY_SIGNATURE: u32 = 1;
/// `CMSG_CTRL_VERIFY_SIGNATURE_EX`.
const CMSG_CTRL_VERIFY_SIGNATURE_EX: u32 = 19;
/// `CMSG_CTRL_ENABLE_STRONG_SIGNATURE`, the last control type `wincrypt.h`
/// names.
const CMSG_CTRL_LAST: u32 = 21;
/// `CMSG_CTRL_VERIFY_SIGNATURE_EX_PARA.dwSignerType`'s values.
const CMSG_VERIFY_SIGNER_PUBKEY: u32 = 1;
const CMSG_VERIFY_SIGNER_CERT: u32 = 2;
const CMSG_VERIFY_SIGNER_CHAIN: u32 = 3;
const CMSG_VERIFY_SIGNER_NULL: u32 = 4;

/// `n` in decimal, for a log line.
fn decimal(mut n: u64, buf: &mut [u8; 20]) -> &[u8] {
    let mut at = buf.len();
    loop {
        at -= 1;
        buf[at] = b'0' + (n % 10) as u8;
        n /= 10;
        if n == 0 {
            break;
        }
    }
    &buf[at..]
}

/// `p`, or `E_INVALIDARG` for NULL.
fn given<T>(p: GuestPtr<T>) -> Result<GuestPtr<T>, u32> {
    if p.is_null() { Err(status::E_INVALIDARG) } else { Ok(p) }
}

/// The `CERT_PUBLIC_KEY_INFO` at `p`, copied in: its algorithm's dotted
/// OID, the parameters' and the key's octets and the key's unused bits. A
/// NULL pointer is `E_INVALIDARG`, a missing or overlong OID
/// `CRYPT_E_UNKNOWN_ALGO`, a blob past `MAX_BLOB` or NULL with a size
/// `E_INVALIDARG` (all inferred).
fn key_info(p: GuestPtr<CertPublicKeyInfo>) -> Result<([u8; 64], usize, Bytes, u32, Bytes), u32> {
    let info = read_struct(given(p)?).ok_or(status::E_INVALIDARG)?;
    let oid = GuestPtr::<u8>::new(wide(info.algorithm.psz_obj_id));
    let mut dotted = [0u8; 64];
    if oid.is_null() {
        return Err(status::CRYPT_E_UNKNOWN_ALGO);
    }
    let n = ptr::strlen(oid.addr());
    if n >= dotted.len() {
        return Err(status::CRYPT_E_UNKNOWN_ALGO);
    }
    ptr::read_bytes_into(oid, &mut dotted[..n]);
    let blob = |b| copy_blob(b, MAX_BLOB, status::E_INVALIDARG);
    let params = blob(info.algorithm.parameters)?;
    let key = blob(CryptBlob { cb_data: info.public_key.cb_data, pb_data: info.public_key.pb_data })?;
    Ok((dotted, n, params, info.public_key.c_unused_bits, key))
}

/// Check signer `index` of `sd` with the `CERT_PUBLIC_KEY_INFO` at `spki`.
fn verify_with_info(sd: SignedData<'_>, index: usize, spki: GuestPtr<CertPublicKeyInfo>) -> Result<(), u32> {
    let signer = sd.signer(index).ok_or(status::CRYPT_E_INVALID_INDEX)?;
    let (dotted, n, params, unused, key_bytes) = key_info(spki)?;
    let mut buf = [0u8; 64];
    let key = message::key_of_info(&dotted[..n], &mut buf, &params, unused, &key_bytes);
    let mut cng = certs::bcrypt::Cng::<Bcrypt>::new();
    Message { sd, signer }.verify_key(&mut cng, key)
}

/// The `CERT_PUBLIC_KEY_INFO` that `CMSG_CTRL_VERIFY_SIGNATURE_EX`'s
/// signer names: the key itself, a certificate context's `CERT_INFO`, or
/// a chain context's first element's. A NULL or empty one is
/// `E_INVALIDARG` (inferred).
fn signer_key(ty: u32, signer: GuestPtr<u8>) -> Result<GuestPtr<CertPublicKeyInfo>, u32> {
    let key_of = |ctx: GuestPtr<CertContext>| {
        let info = given(GuestPtr::<CertInfo>::new(wide(given(ctx)?.read().p_cert_info)))?;
        Ok(field!(info, CertInfo.subject_public_key_info))
    };
    match ty {
        CMSG_VERIFY_SIGNER_PUBKEY => given(signer.cast()),
        CMSG_VERIFY_SIGNER_CERT => key_of(signer.cast()),
        CMSG_VERIFY_SIGNER_CHAIN => {
            let chain = given(signer.cast::<layout::CertChainContext>())?;
            let chain = read_struct(chain).ok_or(status::E_INVALIDARG)?;
            if chain.c_chain == 0 {
                return Err(status::E_INVALIDARG);
            }
            let simple = given(GuestPtr::<GuestPtr<layout::CertSimpleChain>>::new(wide(chain.rgp_chain)))?.read();
            let simple = read_struct(given(simple)?).ok_or(status::E_INVALIDARG)?;
            if simple.c_element == 0 {
                return Err(status::E_INVALIDARG);
            }
            let element = given(GuestPtr::<GuestPtr<layout::CertChainElement>>::new(wide(simple.rgp_element)))?.read();
            let element = read_struct(given(element)?).ok_or(status::E_INVALIDARG)?;
            key_of(GuestPtr::new(wide(element.p_cert_context)))
        }
        _ => Err(status::E_INVALIDARG),
    }
}

/// `BOOL CryptMsgControl(HCRYPTMSG hCryptMsg, DWORD dwFlags, DWORD
/// dwCtrlType, const void *pvCtrlPara)` (Learn, D1027): the signature
/// checks of a decoded signed message, over `certs::message` and
/// bcrypt.dll.
///
/// - `CMSG_CTRL_VERIFY_SIGNATURE`: `pvCtrlPara` is the signer's
///   `CERT_INFO`; the signer its issuer and serial name
///   (`CRYPT_E_SIGNER_NOT_FOUND` when none does, Learn) is checked with its
///   `SubjectPublicKeyInfo`.
/// - `CMSG_CTRL_VERIFY_SIGNATURE_EX`: signer `dwSignerIndex`
///   (`CRYPT_E_INVALID_INDEX` past the last, inferred) checked with the key
///   `dwSignerType` names: `CMSG_VERIFY_SIGNER_PUBKEY`, `_CERT` or
///   `_CHAIN` (its first element's certificate, Learn); `hCryptProv` is
///   not used (Learn). `_NULL` (a signature with no key) is
///   `ERROR_NOT_SUPPORTED` with a log line (`limit crypt32-msg-control`).
///   A NULL para or a `cbSize` short of the structure is `E_INVALIDARG`
///   (inferred).
///
/// A failed check is the signature's status (`NTE_BAD_SIGNATURE`,
/// `CRYPT_E_HASH_VALUE`, D954). The other control types `wincrypt.h` names
/// are `ERROR_NOT_SUPPORTED` with a log line (`limit crypt32-msg-control`),
/// an unknown one `CRYPT_E_CONTROL_TYPE` (Learn's error, its use here
/// inferred). A dead handle is `E_INVALIDARG`, a message before its final
/// update `CRYPT_E_STREAM_MSG_NOT_READY` (inferred, as
/// `CryptMsgGetParam`'s). `dwFlags` is ignored (Learn: it matters only for
/// decryption).
#[unsafe(no_mangle)]
pub extern "system" fn CryptMsgControl(msg: HCryptMsg, _flags: u32, ctrl: u32, para: GuestPtr<u8>) -> i32 {
    let data = match msg.bytes() {
        Ok(d) => d,
        Err(e) => return fail(e, 0),
    };
    let Ok(sd) = SignedData::parse(&data) else { return fail(status::CRYPT_E_ASN1_BADTAG, 0) };
    let r = match ctrl {
        CMSG_CTRL_VERIFY_SIGNATURE => {
            let info: GuestPtr<CertInfo> = para.cast();
            if info.is_null() {
                return fail(status::E_INVALIDARG, 0);
            }
            let Some((issuer, serial)) = subject_of(&info.read()) else { return fail(status::E_INVALIDARG, 0) };
            match message::signer_index(&sd, &issuer, &serial) {
                Some(i) => verify_with_info(sd, i, field!(info, CertInfo.subject_public_key_info)),
                None => Err(status::CRYPT_E_SIGNER_NOT_FOUND),
            }
        }
        CMSG_CTRL_VERIFY_SIGNATURE_EX => {
            let para: GuestPtr<layout::CmsgCtrlVerifySignatureExPara> = para.cast();
            if para.is_null() || para.cast::<u32>().read() < layout::CmsgCtrlVerifySignatureExPara::SIZE as u32 {
                return fail(status::E_INVALIDARG, 0);
            }
            let Some(p) = read_struct(para) else {
                return fail(status::E_INVALIDARG, 0);
            };
            if p.dw_signer_type == CMSG_VERIFY_SIGNER_NULL {
                guest_common::log::log(&[
                    b"crypt32.dll!CryptMsgControl: CMSG_VERIFY_SIGNER_NULL is not checked (limit crypt32-msg-control)",
                ]);
                return fail(status::ERROR_NOT_SUPPORTED, 0);
            }
            signer_key(p.dw_signer_type, GuestPtr::new(wide(p.pv_signer)))
                .and_then(|spki| verify_with_info(sd, p.dw_signer_index as usize, spki))
        }
        2 | 5..=18 | 20..=CMSG_CTRL_LAST => {
            let mut num = [0u8; 20];
            guest_common::log::log(&[
                b"crypt32.dll!CryptMsgControl: control type ",
                decimal(u64::from(ctrl), &mut num),
                b" is not supported (limit crypt32-msg-control)",
            ]);
            Err(status::ERROR_NOT_SUPPORTED)
        }
        _ => Err(status::CRYPT_E_CONTROL_TYPE),
    };
    answer(r)
}

/// `BOOL CryptHashCertificate2(LPCWSTR pwszCNGHashAlgid, DWORD dwFlags,
/// void *pvReserved, const BYTE *pbEncoded, DWORD cbEncoded, BYTE
/// *pbComputedHash, DWORD *pcbComputedHash)` (Learn, D1027): the hash of
/// the bytes with the CNG algorithm named, through bcrypt.dll. A bcrypt
/// failure is its `NTSTATUS` as the last error (Learn: the errors are
/// bcrypt's; passing the status through is inferred). The size protocol
/// is inferred (Learn says only that `*pcbComputedHash` is in and out): a
/// NULL `pcbComputedHash` is `E_INVALIDARG`, a NULL `pbComputedHash` gives
/// the size, a short buffer `ERROR_MORE_DATA` with the size. `dwFlags`
/// and `pvReserved` are ignored.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn CryptHashCertificate2(
    alg_id: GuestPtr<u16>,
    _flags: u32,
    _reserved: Ptr,
    pb: GuestPtr<u8>,
    cb: u32,
    out: GuestPtr<u8>,
    pcb: GuestPtr<u32>,
) -> i32 {
    if pcb.is_null() || (cb != 0 && pb.is_null()) {
        return fail(status::E_INVALIDARG, 0);
    }
    let mut alg = HBcryptAlg::NULL;
    let st = k::BCryptOpenAlgorithmProvider(GuestPtr::of(&mut alg), alg_id, GuestPtr::null(), 0);
    if st != 0 {
        return fail(st, 0);
    }
    let r = (|| {
        let mut len = 0u32;
        let mut got = 0u32;
        let name = start_of(&BCRYPT_HASH_LENGTH);
        let st = k::BCryptGetProperty(alg, name, GuestPtr::of(&mut len), 4, GuestPtr::of(&mut got), 0);
        if st != 0 {
            return Err(st);
        }
        let have = pcb.read();
        pcb.write(len);
        if out.is_null() {
            return Ok(());
        }
        if have < len {
            return Err(status::ERROR_MORE_DATA);
        }
        let mut digest = [0u8; 64];
        let d = digest.get_mut(..len as usize).ok_or(status::NTE_BAD_ALGID)?;
        let st = k::BCryptHash(alg, GuestPtr::null(), 0, pb, cb, start_of_mut(d), len);
        if st != 0 {
            return Err(st);
        }
        ptr::write_bytes(out, d);
        Ok(())
    })();
    k::BCryptCloseAlgorithmProvider(alg, 0);
    answer(r)
}

/// `BCRYPT_HASH_LENGTH`, `L"HashDigestLength"` with its NUL.
const BCRYPT_HASH_LENGTH: [u16; 17] = {
    let s = b"HashDigestLength";
    let mut w = [0u16; 17];
    let mut i = 0;
    while i < s.len() {
        w[i] = s[i] as u16;
        i += 1;
    }
    w
};
