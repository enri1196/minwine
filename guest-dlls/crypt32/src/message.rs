//! Signed messages and the helpers God of War Ragnarök's signature checks
//! import (M11, D954): `CryptVerifyMessageSignature` over
//! `certs::message`, `CryptDecodeObject`, `CertVerifyTimeValidity`,
//! `CryptMemAlloc` and `CryptMemFree`.

use alloc::vec::Vec;

use certs::cert::Cert;
use certs::message::{self, Decoded, Give, Message, give};
use certs::pkcs7::SignedData;
use certs::{asn1, status};
use guest_common::ptr::{self, GuestPtr, addr_of};
use nt_types::abi::{CertInfo, CryptBlob, CryptDecodePara, Plain};

use crate::imports::{self as k, HeapBlock, LocalBlock, ProcessHeap};
use crate::{
    Bcrypt, Bytes, CertCloseStore, CertFreeCertificateContext, Entry, Kind, MSGS, Msg, STORES, context_cert, copy_in,
    copy_slice, fail, install,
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

nt_types::abi_struct! {
    #[layout(size = 32, plain)]
    /// `CRYPT_VERIFY_MESSAGE_PARA`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct CryptVerifyMessagePara {
        pub cb_size: u32 = 0,
        pub dw_msg_and_cert_encoding_type: u32 = 4,
        pub h_crypt_prov: u64 = 8,
        pub pfn_get_signer_certificate: u64 = 16,
        pub pv_get_arg: u64 = 24,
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
    let blob = copy_in(b.pb_data, n).ok_or(status::ERROR_NOT_ENOUGH_MEMORY)?;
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
    _prov: u64,
    recipient: u64,
    stream: u64,
) -> u64 {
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
pub extern "system" fn CryptMsgUpdate(msg: u64, pb: u64, cb: u32, last: i32) -> i32 {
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
    let blob =
        |b: &Bytes| CryptBlob { cb_data: b.len() as u32, pb_data: if b.is_empty() { 0 } else { b.as_ptr() as u64 } };
    let mut info = CertInfo { issuer: blob(&issuer), serial_number: blob(&serial), ..CertInfo::default() };
    let ctx = ptr::call4(
        para.pfn_get_signer_certificate,
        para.pv_get_arg,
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
    CertCloseStore(store, 0);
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
            CertFreeCertificateContext(ctx);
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
    para: u64,
    index: u32,
    pb: u64,
    cb: u32,
    out: u64,
    pcb: u64,
    signer: u64,
) -> i32 {
    if signer != 0 {
        ptr::write_u64(signer, 0);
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
                CertFreeCertificateContext(ctx);
                return fail(status::ERROR_MORE_DATA, 0);
            }
        }
    }
    if signer != 0 {
        ptr::write_u64(signer, ctx);
    } else {
        CertFreeCertificateContext(ctx);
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
pub extern "system" fn CryptMemFree(pv: u64) {
    drop(HeapBlock::from_raw(pv));
}

/// `LONG CertVerifyTimeValidity(LPFILETIME pTimeToVerify, PCERT_INFO
/// pCertInfo)` (Learn): -1 before `NotBefore`, 1 after `NotAfter`, else 0;
/// a NULL time is now. Both ends are within (inferred from Learn's
/// "before" and "after").
#[unsafe(no_mangle)]
pub extern "system" fn CertVerifyTimeValidity(time: u64, info: u64) -> i32 {
    let now = if time == 0 {
        let mut ft = 0u64;
        k::GetSystemTimeAsFileTime(addr_of(&mut ft));
        ft
    } else {
        ptr::read_u64(time)
    };
    let i = GuestPtr::<CertInfo>::new(info).read();
    if now < i.not_before {
        -1
    } else if now > i.not_after {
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

/// The decoded value of the types minwine decodes, `None` for another type
/// (`limit crypt32-decode`).
fn decode_value(ty: StructType<'_>, der: &[u8]) -> Option<Result<Bytes, u32>> {
    if ty == StructType::Number(CNG_RSA_PUBLIC_KEY_BLOB) {
        // D1015: a PKCS #1 `RSAPublicKey` as a `BCRYPT_RSAKEY_BLOB` (Learn).
        let mut buf = [0u8; certs::bcrypt::BLOB_MAX];
        return Some(
            certs::bcrypt::rsa_public_blob(der, &mut buf)
                .and_then(|b| copy_slice(b).ok_or(status::ERROR_NOT_ENOUGH_MEMORY)),
        );
    }
    let utc_time = matches!(ty, StructType::Number(PKCS_UTC_TIME))
        || matches!(ty, StructType::Oid(o) if o == SZ_OID_RSA_SIGNING_TIME);
    if utc_time {
        // A `FILETIME` of a UTCTime or GeneralizedTime (inferred: Learn
        // names the type `FILETIME` only).
        let v = asn1::Tlv::first(der).and_then(asn1::time).map(asn1::filetime);
        return Some(match v {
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
fn decode_object(encoding: u32, struct_type: u64, pb: u64, cb: u32) -> Result<Bytes, u32> {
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
    struct_type: u64,
    pb: u64,
    cb: u32,
    _flags: u32,
    out: u64,
    pcb: u64,
) -> i32 {
    if pcb == 0 {
        return fail(status::E_INVALIDARG, 0);
    }
    let value = match decode_object(encoding, struct_type, pb, cb) {
        Ok(v) => v,
        Err(e) => return fail(e, 0),
    };
    let g = give(ptr::read_u32(pcb), out != 0, value.len());
    ptr::write_u32(pcb, value.len() as u32);
    match g {
        Give::SizeOnly => 1,
        Give::Write => {
            ptr::write_bytes(GuestPtr::new(out), &value);
            1
        }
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
    struct_type: u64,
    pb: u64,
    cb: u32,
    flags: u32,
    para: u64,
    out: u64,
    pcb: u64,
) -> i32 {
    if flags & CRYPT_DECODE_ALLOC_FLAG == 0 {
        return CryptDecodeObject(encoding, struct_type, pb, cb, flags, out, pcb);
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
    let alloc = if para.is_null() || guest_common::field!(para, CryptDecodePara.cb_size).read() < 16 {
        0
    } else {
        guest_common::field!(para, CryptDecodePara.pfn_alloc).read()
    };
    let block = if alloc != 0 {
        let b = ptr::call1(alloc, value.len() as u64);
        if b != 0 {
            ptr::write_bytes(GuestPtr::new(b), &value);
        }
        b
    } else {
        LocalBlock::from_bytes(&value).map_or(0, LocalBlock::into_raw)
    };
    if block == 0 {
        return fail(status::ERROR_NOT_ENOUGH_MEMORY, 0);
    }
    ptr::write_u64(out, block);
    ptr::write_u32(pcb, value.len() as u32);
    1
}
