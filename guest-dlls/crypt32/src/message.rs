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
use guest_common::ptr::{self, GuestPtr, addr_of};
use nt_types::abi::{CertContext, CertInfo, CertPublicKeyInfo, CryptBlob, CryptDecodePara, Plain};

use crate::chain::read_struct;
use crate::imports::{self as k, HeapBlock, LocalBlock, ProcessHeap};
use crate::{
    Bcrypt, Bytes, CertCloseStore, CertFreeCertificateContext, Entry, Kind, MSGS, Msg, STORES, bytes, context_cert,
    copy_in, copy_slice, fail, install,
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
fn message_store(m: &Message<'_>) -> Result<u64, u32> {
    install(entries(&m.sd)?, Kind::Memory).ok_or(status::ERROR_NOT_ENOUGH_MEMORY)
}

/// The entries of `CertOpenStore(CERT_STORE_PROV_PKCS7, encoding, ...,
/// pvPara)` (Learn, D1015): `pvPara` a `CRYPT_DATA_BLOB` of an encoded
/// PKCS #7 signed message, whose certificates the store holds (its CRLs
/// and CTLs are not kept, `limit crypt32-crl-ctl`). Learn says the encoding
/// names both the message's and the certificates'; one without both, or a
/// NULL `pvPara`, is `E_INVALIDARG` (inferred). A blob that is not a signed
/// message fails as `CryptMsgUpdate` does ([`decode_signed`]).
pub(crate) fn pkcs7_store_entries(encoding: u32, para: u64) -> Result<Vec<Entry, ProcessHeap>, u32> {
    if encoding & (X509_ASN_ENCODING | PKCS_7_ASN_ENCODING) != X509_ASN_ENCODING | PKCS_7_ASN_ENCODING || para == 0 {
        return Err(status::E_INVALIDARG);
    }
    let b = GuestPtr::<CryptBlob>::new(para).read();
    let n = b.cb_data as usize;
    if n > MAX_MESSAGE {
        return Err(status::ERROR_NOT_ENOUGH_MEMORY);
    }
    if n != 0 && b.pb_data == 0 {
        return Err(status::E_INVALIDARG);
    }
    let blob = copy_in(nt_types::wide(b.pb_data), n).ok_or(status::ERROR_NOT_ENOUGH_MEMORY)?;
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
    _prov: Ptr,
    recipient: Ptr,
    stream: Ptr,
) -> u64 {
    let recipient = nt_types::wide(recipient);
    let stream = nt_types::wide(stream);
    if encoding & PKCS_7_ASN_ENCODING == 0 || recipient != 0 {
        return fail(status::E_INVALIDARG, 0);
    }
    match msg_type {
        0 => {}
        1..=5 => return fail(status::ERROR_NOT_SUPPORTED, 0),
        _ => return fail(status::CRYPT_E_INVALID_MSG_TYPE, 0),
    }
    if stream != 0 || flags & CMSG_DETACHED_FLAG != 0 {
        return fail(status::ERROR_NOT_SUPPORTED, 0);
    }
    let m = Msg { data: Vec::new_in(ProcessHeap::new()), ready: false, finished: false };
    match guest_common::try_box!(m, ProcessHeap::new()).ok().and_then(|b| MSGS.insert(b).ok()) {
        Some(h) => h,
        None => fail(status::ERROR_NOT_ENOUGH_MEMORY, 0),
    }
}

/// The work of `CryptMsgUpdate` on a live message.
fn update(m: &mut Msg, pb: u64, cb: u32, last: bool) -> Result<(), u32> {
    if m.finished {
        // After the final update, more data is an error (inferred status).
        return Err(status::CRYPT_E_MSG_ERROR);
    }
    let n = cb as usize;
    if n != 0 && pb == 0 {
        return Err(status::E_INVALIDARG);
    }
    if m.data.len() + n > MAX_MESSAGE {
        return Err(status::ERROR_NOT_ENOUGH_MEMORY);
    }
    if n != 0 {
        let part = copy_in(pb, n).ok_or(status::ERROR_NOT_ENOUGH_MEMORY)?;
        m.data.try_reserve(n).map_err(|_| status::ERROR_NOT_ENOUGH_MEMORY)?;
        m.data.extend_from_slice(&part);
    }
    if !last {
        return Ok(());
    }
    m.finished = true;
    let decoded = decode_signed(&m.data).and_then(|sd| copy_slice(sd.raw).ok_or(status::ERROR_NOT_ENOUGH_MEMORY));
    match decoded {
        Ok(ci) => {
            m.data = ci;
            m.ready = true;
            Ok(())
        }
        Err(e) => {
            m.data = Vec::new_in(ProcessHeap::new());
            Err(e)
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
pub extern "system" fn CryptMsgUpdate(msg: Ptr, pb: Ptr, cb: u32, last: i32) -> i32 {
    let msg = nt_types::wide(msg);
    let pb = nt_types::wide(pb);
    match MSGS.with(msg, |m| update(m, pb, cb, last != 0)) {
        None => fail(status::E_INVALIDARG, 0),
        Some(Err(e)) => fail(e, 0),
        Some(Ok(())) => 1,
    }
}

/// The signer's certificate context: the default lookup in the message's
/// store, or the caller's `pfnGetSignerCertificate(pvGetArg,
/// dwCertEncodingType, pSignerId, hMsgCertStore)` with a `CERT_INFO` that
/// holds the signer's issuer and serial number (Learn).
fn signer_context(m: &Message<'_>, para: &CryptVerifyMessagePara, store: u64) -> Result<u64, u32> {
    if para.pfn_get_signer_certificate == 0 {
        // Learn: without a callback the certificate comes from the
        // message's store; none there is `CRYPT_E_NOT_FOUND`, the error of
        // `CertGetSubjectCertificateFromStore` (inferred, D954 rule 5).
        let i = m.signer_cert_index().ok_or(status::CRYPT_E_NOT_FOUND)?;
        let ctx = STORES.with(store, |s| {
            let c = s.context(i, store)?;
            s.refs[i] += 1;
            Some(c)
        });
        return ctx.flatten().ok_or(status::ERROR_NOT_ENOUGH_MEMORY);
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
    let ctx = ptr::call4(
        nt_types::wide(para.pfn_get_signer_certificate),
        nt_types::wide(para.pv_get_arg),
        u64::from(para.dw_msg_and_cert_encoding_type),
        addr_of(&mut info),
        store,
    );
    // The callback's own last error stands when it finds nothing
    // (inferred).
    if ctx == 0 { Err(ptr::last_error()) } else { Ok(ctx) }
}

/// The check of `CryptVerifyMessageSignature`, up to the signer's verified
/// context.
fn verify(para: u64, index: u32, pb: u64, cb: u32) -> Result<(Bytes, u64), u32> {
    // Learn: a wrong `cbSize` or a message encoding other than PKCS #7 is
    // `E_INVALIDARG` (a NULL `pVerifyPara` too, inferred).
    if para == 0 {
        return Err(status::E_INVALIDARG);
    }
    let mut raw = [0u8; CryptVerifyMessagePara::SIZE];
    ptr::read_bytes_into(GuestPtr::new(para), &mut raw);
    let p = CryptVerifyMessagePara::read_from(&raw).ok_or(status::E_INVALIDARG)?;
    if p.cb_size as usize != CryptVerifyMessagePara::SIZE
        || p.dw_msg_and_cert_encoding_type & CMSG_ENCODING_MASK != PKCS_7_ASN_ENCODING
    {
        return Err(status::E_INVALIDARG);
    }
    let n = cb as usize;
    if n > MAX_MESSAGE {
        return Err(status::ERROR_NOT_ENOUGH_MEMORY);
    }
    let blob = if n == 0 || pb == 0 { Some(Vec::new_in(ProcessHeap::new())) } else { copy_in(pb, n) };
    let blob = blob.ok_or(status::ERROR_NOT_ENOUGH_MEMORY)?;
    let m = message::decode(&blob, index)?;
    let store = message_store(&m)?;
    let ctx = signer_context(&m, &p, store);
    // The store lives on while the signer's context does.
    CertCloseStore(nt_types::narrow(store), 0);
    let ctx = ctx?;
    let checked = (|| {
        let der = context_cert(ctx).ok_or(status::E_INVALIDARG)?;
        let cert = Cert::parse(&der).map_err(|_| status::CRYPT_E_ASN1_BADTAG)?;
        let mut cng = certs::bcrypt::Cng::<Bcrypt>::new();
        m.verify(&mut cng, &cert)?;
        copy_slice(m.content()).ok_or(status::ERROR_NOT_ENOUGH_MEMORY)
    })();
    match checked {
        Ok(content) => Ok((content, ctx)),
        Err(e) => {
            CertFreeCertificateContext(nt_types::narrow(ctx));
            Err(e)
        }
    }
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
    para: Ptr,
    index: u32,
    pb: Ptr,
    cb: u32,
    out: Ptr,
    pcb: Ptr,
    signer: Ptr,
) -> i32 {
    let para = nt_types::wide(para);
    let pb = nt_types::wide(pb);
    let out = nt_types::wide(out);
    let pcb = nt_types::wide(pcb);
    let signer = nt_types::wide(signer);
    if signer != 0 {
        ptr::write_ptr(signer, 0);
    }
    let r = verify(para, index, pb, cb);
    let (content, ctx) = match r {
        Ok(v) => v,
        Err(e) => {
            if pcb != 0 {
                ptr::write_u32(pcb, 0);
            }
            return fail(e, 0);
        }
    };
    if pcb != 0 {
        let g = give(ptr::read_u32(pcb), out != 0, content.len());
        ptr::write_u32(pcb, content.len() as u32);
        match g {
            Give::SizeOnly => {}
            Give::Write => ptr::write_bytes(GuestPtr::new(out), &content),
            Give::MoreData => {
                CertFreeCertificateContext(nt_types::narrow(ctx));
                return fail(status::ERROR_MORE_DATA, 0);
            }
        }
    }
    if signer != 0 {
        ptr::write_ptr(signer, ctx);
    } else {
        CertFreeCertificateContext(nt_types::narrow(ctx));
    }
    1
}

/// `LPVOID CryptMemAlloc(ULONG cbSize)` (Learn): a process-heap block,
/// zeroed (inferred), that `CryptMemFree` frees.
#[unsafe(no_mangle)]
pub extern "system" fn CryptMemAlloc(cb: u32) -> u64 {
    HeapBlock::new_zeroed(u64::from(cb)).map_or(0, HeapBlock::into_raw)
}

/// `void CryptMemFree(LPVOID pv)` (Learn): NULL is ignored.
#[unsafe(no_mangle)]
pub extern "system" fn CryptMemFree(pv: Ptr) {
    let pv = nt_types::wide(pv);
    drop(HeapBlock::from_raw(pv));
}

/// `LONG CertVerifyTimeValidity(LPFILETIME pTimeToVerify, PCERT_INFO
/// pCertInfo)` (Learn): -1 before `NotBefore`, 1 after `NotAfter`, else 0;
/// a NULL time is now. Both ends are within (inferred from Learn's
/// "before" and "after").
#[unsafe(no_mangle)]
pub extern "system" fn CertVerifyTimeValidity(time: Ptr, info: Ptr) -> i32 {
    let time = nt_types::wide(time);
    let info = nt_types::wide(info);
    let now = if time == 0 {
        let mut ft = 0u64;
        k::GetSystemTimeAsFileTime(addr_of(&mut ft));
        ft
    } else {
        ptr::read_u64(time)
    };
    let i = GuestPtr::<CertInfo>::new(info).read();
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

/// The value `CryptDecodeObject(Ex)` decodes: `encoding`, the struct type
/// at `struct_type` and the `cb` bytes at `pb`.
fn decode_object(encoding: u32, struct_type: u64, pb: u64, cb: u32) -> Result<Value, u32> {
    if encoding & (X509_ASN_ENCODING | PKCS_7_ASN_ENCODING) == 0 {
        return Err(status::ERROR_FILE_NOT_FOUND);
    }
    let mut oid = [0u8; 64];
    let ty = if struct_type >> 16 == 0 {
        StructType::Number(struct_type)
    } else {
        let n = ptr::strlen(struct_type).min(oid.len());
        ptr::read_bytes_into(GuestPtr::new(struct_type), &mut oid[..n]);
        StructType::Oid(&oid[..n])
    };
    let n = cb as usize;
    if n > crate::MAX_BLOB || (n != 0 && pb == 0) {
        return Err(status::E_INVALIDARG);
    }
    let der = copy_in(pb, n).ok_or(status::ERROR_NOT_ENOUGH_MEMORY)?;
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
    struct_type: Ptr,
    pb: Ptr,
    cb: u32,
    _flags: u32,
    out: Ptr,
    pcb: Ptr,
) -> i32 {
    let struct_type = nt_types::wide(struct_type);
    let pb = nt_types::wide(pb);
    let out = nt_types::wide(out);
    let pcb = nt_types::wide(pcb);
    if pcb == 0 {
        return fail(status::E_INVALIDARG, 0);
    }
    let value = match decode_object(encoding, struct_type, pb, cb) {
        Ok(v) => v,
        Err(e) => return fail(e, 0),
    };
    let size = value.size();
    let g = give(ptr::read_u32(pcb), out != 0, size);
    ptr::write_u32(pcb, size as u32);
    match g {
        Give::SizeOnly => 1,
        Give::Write => match value.at(out) {
            Some(b) => {
                ptr::write_bytes(GuestPtr::new(out), &b);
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
    struct_type: Ptr,
    pb: Ptr,
    cb: u32,
    flags: u32,
    para: Ptr,
    out: Ptr,
    pcb: Ptr,
) -> i32 {
    let struct_type = nt_types::wide(struct_type);
    let pb = nt_types::wide(pb);
    let para = nt_types::wide(para);
    let out = nt_types::wide(out);
    let pcb = nt_types::wide(pcb);
    if flags & CRYPT_DECODE_ALLOC_FLAG == 0 {
        return CryptDecodeObject(
            encoding,
            nt_types::narrow(struct_type),
            nt_types::narrow(pb),
            cb,
            flags,
            nt_types::narrow(out),
            nt_types::narrow(pcb),
        );
    }
    if pcb == 0 || out == 0 {
        return fail(status::E_INVALIDARG, 0);
    }
    let value = match decode_object(encoding, struct_type, pb, cb) {
        Ok(v) => v,
        Err(e) => return fail(e, 0),
    };
    // `pfnAlloc` counts when `cbSize` reaches past it (it ends at 16).
    let para = GuestPtr::<CryptDecodePara>::new(para);
    let alloc = if para.is_null()
        || guest_common::field!(para, CryptDecodePara.cb_size).read()
            < core::mem::offset_of!(CryptDecodePara, pfn_free) as u32
    {
        0
    } else {
        guest_common::field!(para, CryptDecodePara.pfn_alloc).read()
    };
    let size = value.size();
    let block = if alloc != 0 {
        ptr::call1(nt_types::wide(alloc), size as u64)
    } else {
        LocalBlock::new(size as u64).map_or(0, LocalBlock::into_raw)
    };
    if block == 0 {
        return fail(status::ERROR_NOT_ENOUGH_MEMORY, 0);
    }
    // The value as it reads at the block's address (D1027: a
    // `SIP_INDIRECT_DATA` points into its own block).
    let Some(bytes) = value.at(block) else {
        if alloc == 0 {
            drop(LocalBlock::from_raw(block));
        }
        return fail(status::ERROR_NOT_ENOUGH_MEMORY, 0);
    };
    ptr::write_bytes(GuestPtr::new(block), &bytes);
    ptr::write_ptr(out, block);
    ptr::write_u32(pcb, size as u32);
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
/// `CERT_INFO.SubjectPublicKeyInfo`'s offset.
const CERT_INFO_SPKI: u64 = core::mem::offset_of!(nt_types::abi::CertInfo, subject_public_key_info) as u64;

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

/// The `CERT_PUBLIC_KEY_INFO` at `p`, copied in: its algorithm's dotted
/// OID, the parameters' and the key's octets and the key's unused bits. A
/// NULL pointer is `E_INVALIDARG`, a missing or overlong OID
/// `CRYPT_E_UNKNOWN_ALGO`, a blob past `MAX_BLOB` or NULL with a size
/// `E_INVALIDARG` (all inferred).
fn key_info(p: u64) -> Result<([u8; 64], usize, Bytes, u32, Bytes), u32> {
    if p == 0 {
        return Err(status::E_INVALIDARG);
    }
    let info = read_struct::<CertPublicKeyInfo>(p).ok_or(status::E_INVALIDARG)?;
    let a = info.algorithm.psz_obj_id;
    let mut dotted = [0u8; 64];
    if a == 0 {
        return Err(status::CRYPT_E_UNKNOWN_ALGO);
    }
    let n = ptr::strlen(nt_types::wide(a));
    if n >= dotted.len() {
        return Err(status::CRYPT_E_UNKNOWN_ALGO);
    }
    ptr::read_bytes_into(GuestPtr::new(nt_types::wide(a)), &mut dotted[..n]);
    let blob = |b: CryptBlob| {
        let len = b.cb_data as usize;
        if len > crate::MAX_BLOB || (len != 0 && b.pb_data == 0) {
            return Err(status::E_INVALIDARG);
        }
        copy_in(nt_types::wide(b.pb_data), len).ok_or(status::ERROR_NOT_ENOUGH_MEMORY)
    };
    let params = blob(info.algorithm.parameters)?;
    let key = blob(CryptBlob { cb_data: info.public_key.cb_data, pb_data: info.public_key.pb_data })?;
    Ok((dotted, n, params, info.public_key.c_unused_bits, key))
}

/// Check signer `index` of `sd` with the `CERT_PUBLIC_KEY_INFO` at `spki`.
fn verify_with_info(sd: SignedData<'_>, index: usize, spki: u64) -> Result<(), u32> {
    let signer = sd.signer(index).ok_or(status::CRYPT_E_INVALID_INDEX)?;
    let (dotted, n, params, unused, key_bytes) = key_info(spki)?;
    let mut buf = [0u8; 64];
    let key = message::key_of_info(&dotted[..n], &mut buf, &params, unused, &key_bytes);
    let mut cng = certs::bcrypt::Cng::<Bcrypt>::new();
    Message { sd, signer }.verify_key(&mut cng, key)
}

/// The `CERT_PUBLIC_KEY_INFO` address `CMSG_CTRL_VERIFY_SIGNATURE_EX`'s
/// signer names: the key itself, a certificate context's `CERT_INFO`, or
/// a chain context's first element's. A NULL or empty one is
/// `E_INVALIDARG` (inferred).
fn signer_key(ty: u32, signer: u64) -> Result<u64, u32> {
    let nonzero = |v: u64| if v == 0 { Err(status::E_INVALIDARG) } else { Ok(v) };
    let cert_spki = |ctx: u64| -> Result<u64, u32> {
        let ctx = GuestPtr::<CertContext>::new(nonzero(ctx)?).read();
        Ok(nonzero(nt_types::wide(ctx.p_cert_info))? + CERT_INFO_SPKI)
    };
    match ty {
        CMSG_VERIFY_SIGNER_PUBKEY => nonzero(signer),
        CMSG_VERIFY_SIGNER_CERT => cert_spki(signer),
        CMSG_VERIFY_SIGNER_CHAIN => {
            let chain = read_struct::<layout::CertChainContext>(nonzero(signer)?).ok_or(status::E_INVALIDARG)?;
            if chain.c_chain == 0 {
                return Err(status::E_INVALIDARG);
            }
            let simple = ptr::read_ptr(nonzero(wide(chain.rgp_chain))?);
            let simple = read_struct::<layout::CertSimpleChain>(nonzero(simple)?).ok_or(status::E_INVALIDARG)?;
            if simple.c_element == 0 {
                return Err(status::E_INVALIDARG);
            }
            let element = ptr::read_ptr(nonzero(wide(simple.rgp_element))?);
            let element = read_struct::<layout::CertChainElement>(nonzero(element)?).ok_or(status::E_INVALIDARG)?;
            cert_spki(nt_types::wide(element.p_cert_context))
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
pub extern "system" fn CryptMsgControl(msg: Ptr, _flags: u32, ctrl: u32, para: Ptr) -> i32 {
    let msg = nt_types::wide(msg);
    let para = nt_types::wide(para);
    let data = match crate::msg_bytes(msg) {
        None => return fail(status::E_INVALIDARG, 0),
        Some(Err(e)) => return fail(e, 0),
        Some(Ok(d)) => d,
    };
    let Ok(sd) = SignedData::parse(&data) else { return fail(status::CRYPT_E_ASN1_BADTAG, 0) };
    let r = match ctrl {
        CMSG_CTRL_VERIFY_SIGNATURE => {
            if para == 0 {
                return fail(status::E_INVALIDARG, 0);
            }
            let info = GuestPtr::<CertInfo>::new(para).read();
            let blob = |b: CryptBlob| {
                let len = b.cb_data as usize;
                if len > crate::MAX_BLOB || (len != 0 && b.pb_data == 0) {
                    return None;
                }
                copy_in(nt_types::wide(b.pb_data), len)
            };
            let (Some(issuer), Some(mut serial)) = (blob(info.issuer), blob(info.serial_number)) else {
                return fail(status::E_INVALIDARG, 0);
            };
            // `CERT_INFO`'s serial is little-endian.
            serial.reverse();
            match message::signer_index(&sd, &issuer, &serial) {
                Some(i) => verify_with_info(sd, i, para + CERT_INFO_SPKI),
                None => Err(status::CRYPT_E_SIGNER_NOT_FOUND),
            }
        }
        CMSG_CTRL_VERIFY_SIGNATURE_EX => {
            if para == 0 || ptr::read_u32(para) < layout::CmsgCtrlVerifySignatureExPara::SIZE as u32 {
                return fail(status::E_INVALIDARG, 0);
            }
            let Some(p) = read_struct::<layout::CmsgCtrlVerifySignatureExPara>(para) else {
                return fail(status::E_INVALIDARG, 0);
            };
            if p.dw_signer_type == CMSG_VERIFY_SIGNER_NULL {
                guest_common::log::log(&[
                    b"crypt32.dll!CryptMsgControl: CMSG_VERIFY_SIGNER_NULL is not checked (limit crypt32-msg-control)",
                ]);
                return fail(status::ERROR_NOT_SUPPORTED, 0);
            }
            signer_key(p.dw_signer_type, nt_types::wide(p.pv_signer))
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
    match r {
        Ok(()) => 1,
        Err(e) => fail(e, 0),
    }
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
    alg_id: Ptr,
    _flags: u32,
    _reserved: Ptr,
    pb: Ptr,
    cb: u32,
    out: Ptr,
    pcb: Ptr,
) -> i32 {
    let alg_id = nt_types::wide(alg_id);
    let pb = nt_types::wide(pb);
    let out = nt_types::wide(out);
    let pcb = nt_types::wide(pcb);
    if pcb == 0 || (cb != 0 && pb == 0) {
        return fail(status::E_INVALIDARG, 0);
    }
    let mut alg = 0u64;
    let st = k::BCryptOpenAlgorithmProvider(addr_of(&mut alg), alg_id, 0, 0);
    if st != 0 {
        return fail(st, 0);
    }
    let r = (|| {
        let mut len = 0u32;
        let mut got = 0u32;
        let name: &[u16] = &BCRYPT_HASH_LENGTH;
        let st = k::BCryptGetProperty(alg, name.as_ptr() as u64, addr_of(&mut len), 4, addr_of(&mut got), 0);
        if st != 0 {
            return Err(st);
        }
        let have = ptr::read_u32(pcb);
        ptr::write_u32(pcb, len);
        if out == 0 {
            return Ok(());
        }
        if have < len {
            return Err(status::ERROR_MORE_DATA);
        }
        let mut digest = [0u8; 64];
        let d = digest.get_mut(..len as usize).ok_or(status::NTE_BAD_ALGID)?;
        let st = k::BCryptHash(alg, 0, 0, pb, cb, d.as_mut_ptr() as u64, len);
        if st != 0 {
            return Err(st);
        }
        ptr::write_bytes(GuestPtr::new(out), d);
        Ok(())
    })();
    k::BCryptCloseAlgorithmProvider(alg, 0);
    match r {
        Ok(()) => 1,
        Err(e) => fail(e, 0),
    }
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
