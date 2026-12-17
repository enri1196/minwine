//! Signed messages and the helpers God of War Ragnarök's signature checks
//! import (M11, D954): `CryptVerifyMessageSignature` over
//! `certs::message`, `CryptDecodeObject`, `CertVerifyTimeValidity`,
//! `CryptMemAlloc` and `CryptMemFree`.

use alloc::vec::Vec;

use certs::cert::Cert;
use certs::message::{self, Give, Message, give};
use certs::{asn1, status};
use guest_common::ptr::{self, GuestPtr, addr_of};
use nt_types::abi::{CertInfo, CryptBlob, Plain};

use crate::imports::{self as k, HeapBlock, ProcessHeap};
use crate::{
    Bcrypt, Bytes, CertCloseStore, CertFreeCertificateContext, Entry, Kind, STORES, context_cert, copy_in, copy_slice,
    fail, install,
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

/// The message's certificates as a memory store (the message's own store,
/// `hMsgCertStore` of the callback): its handle.
fn message_store(m: &Message<'_>) -> Result<u64, u32> {
    let mut certs = Vec::new_in(ProcessHeap::new());
    for c in m.sd.certificate_encodings().take(MAX_MESSAGE_CERTS) {
        let der = copy_slice(c).ok_or(status::ERROR_NOT_ENOUGH_MEMORY)?;
        certs.try_reserve(1).map_err(|_| status::ERROR_NOT_ENOUGH_MEMORY)?;
        certs.push(Entry::new(der));
    }
    install(certs, Kind::Memory).ok_or(status::ERROR_NOT_ENOUGH_MEMORY)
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

/// `BOOL CryptDecodeObject(DWORD dwCertEncodingType, LPCSTR lpszStructType,
/// const BYTE *pbEncoded, DWORD cbEncoded, DWORD dwFlags, void
/// *pvStructInfo, DWORD *pcbStructInfo)` (Learn): the value in the size
/// protocol. minwine decodes `PKCS_UTC_TIME` and `szOID_RSA_signingTime`
/// (D954); another type is `ERROR_NOT_SUPPORTED` with a log line (`limit
/// crypt32-decode`), an encoding with neither ASN.1 encoding
/// `ERROR_FILE_NOT_FOUND` (no decoder, inferred).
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
    if encoding & (X509_ASN_ENCODING | PKCS_7_ASN_ENCODING) == 0 {
        return fail(status::ERROR_FILE_NOT_FOUND, 0);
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
        return fail(status::E_INVALIDARG, 0);
    }
    let Some(der) = copy_in(pb, n) else { return fail(status::ERROR_NOT_ENOUGH_MEMORY, 0) };
    let value = match decode_value(ty, &der) {
        Some(Ok(v)) => v,
        Some(Err(e)) => return fail(e, 0),
        None => {
            log_unsupported(ty);
            return fail(status::ERROR_NOT_SUPPORTED, 0);
        }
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
