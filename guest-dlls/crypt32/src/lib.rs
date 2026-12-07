//! Our crypt32.dll (M9 Task 46 step 3, D739 §3): the ten functions
//! SumatraPDF 3.6.1 and Notepad++ 8.9.9 import, over `crates/certs`.
//!
//! - `CryptQueryObject` reads a file, finds its embedded PKCS #7
//!   SignedData and makes a message ([`Msg`]) and a certificate store
//!   ([`Store`]) holding a copy of it.
//! - A store makes each certificate's `CERT_CONTEXT` block
//!   (`certs::layout`) at its first find and shares it after, counting
//!   references; the store and its blocks are freed when it is closed and
//!   every reference is freed.
//! - The name strings and properties are computed from the context's
//!   encoded certificate, so they work on any context.
//! - Hashes go through bcrypt.dll's exports ([`Bcrypt`]).
//!
//! minwine's own state is owned by `Box`/`Vec` over the process heap and
//! the handle tables; a context block is a `HeapBlock` its store owns.

#![no_std]
#![allow(non_snake_case)]

extern crate alloc;

mod imports;

use alloc::boxed::Box;
use alloc::vec::Vec;

use certs::cert::Cert;
use certs::name::{self, Para};
use certs::pe::Image;
use certs::pkcs7::{SignedData, SignerId};
use certs::{Property, layout, status};
use guest_common::handles::Table;
use guest_common::ptr::{self, GuestPtr, GuestSlice, addr_of, set_last_error};
use nt_types::abi::{CertContext, CertInfo, CryptBlob};

use imports::{self as k, HeapBlock, ProcessHeap};

#[cfg(windows)]
core::arch::global_asm!(include_str!(concat!(env!("OUT_DIR"), "/forwarders.s")));

guest_common::dll_entry!();

guest_common::explicit_allocators_only!();

const CERT_QUERY_OBJECT_FILE: u32 = 1;
const CERT_QUERY_OBJECT_BLOB: u32 = 2;
const CERT_QUERY_CONTENT_FLAG_PKCS7_SIGNED_EMBED: u32 = 1 << 10;
const CERT_QUERY_CONTENT_PKCS7_SIGNED_EMBED: u32 = 10;
const CERT_QUERY_FORMAT_FLAG_BINARY: u32 = 1 << 1;
const CERT_QUERY_FORMAT_BINARY: u32 = 1;
const CMSG_TYPE_PARAM: u32 = 1;
const CMSG_SIGNER_COUNT_PARAM: u32 = 5;
const CMSG_SIGNER_INFO_PARAM: u32 = 6;
const CMSG_CERT_COUNT_PARAM: u32 = 11;
const CMSG_CERT_PARAM: u32 = 12;
const CMSG_SIGNED: u32 = 2;
const CERT_FIND_ANY: u32 = 0;
const CERT_FIND_SUBJECT_CERT: u32 = 11 << 16;
const CERT_CLOSE_STORE_FORCE_FLAG: u32 = 1;
const CERT_CLOSE_STORE_CHECK_FLAG: u32 = 2;
const NTE_FAIL: u32 = 0x8009_0020;
const GENERIC_READ: u32 = 0x8000_0000;
const FILE_SHARE_READ: u32 = 1;
const OPEN_EXISTING: u32 = 3;
const INVALID_HANDLE_VALUE: u64 = u64::MAX;
/// The largest file read (D739 §2, `limit wintrust-file-size`).
const MAX_FILE: u64 = 1 << 30;
/// Certificates a store gives contexts for.
const MAX_CERTS: usize = 32;
/// The largest name or certificate copied in from a caller's blob.
const MAX_BLOB: usize = 1 << 20;

type Bytes = Vec<u8, ProcessHeap>;
type Units = Vec<u16, ProcessHeap>;

fn bytes(n: usize) -> Option<Bytes> {
    let mut v = Vec::new_in(ProcessHeap::new());
    v.try_reserve_exact(n).ok()?;
    v.resize(n, 0);
    Some(v)
}

fn copy_in(addr: u64, len: usize) -> Option<Bytes> {
    let mut v = bytes(len)?;
    GuestSlice::new(GuestPtr::<u8>::new(addr), len).read_into(&mut v);
    Some(v)
}

/// bcrypt.dll's hash exports for `certs::bcrypt` (crypt32 verifies no
/// signature, so it imports no key functions).
struct Bcrypt;

impl certs::bcrypt::Calls for Bcrypt {
    fn create_hash(alg: u64) -> Option<u64> {
        let mut h = 0u64;
        (k::BCryptCreateHash(alg, addr_of(&mut h), 0, 0, 0, 0, 0) == 0).then_some(h)
    }
    fn hash_data(hash: u64, data: &[u8]) -> bool {
        k::BCryptHashData(hash, data.as_ptr() as u64, data.len() as u32, 0) == 0
    }
    fn finish_hash(hash: u64, out: &mut [u8]) -> bool {
        k::BCryptFinishHash(hash, out.as_mut_ptr() as u64, out.len() as u32, 0) == 0
    }
    fn destroy_hash(hash: u64) {
        k::BCryptDestroyHash(hash);
    }
    fn import_key(_alg: u64, _blob_type: &[u16], _blob: &[u8]) -> Option<u64> {
        None
    }
    fn verify(_key: u64, _pkcs1: Option<&[u16]>, _digest: &[u8], _signature: &[u8]) -> bool {
        false
    }
    fn destroy_key(_key: u64) {}
}

/// The whole file at the NUL-terminated path `path`, or the error.
fn read_file(path: u64) -> Result<Bytes, u32> {
    let h = k::CreateFileW(path, GENERIC_READ, FILE_SHARE_READ, 0, OPEN_EXISTING, 0, 0);
    if h == INVALID_HANDLE_VALUE {
        return Err(ptr::last_error());
    }
    let r = (|| {
        let mut size = 0u64;
        if k::GetFileSizeEx(h, addr_of(&mut size)) == 0 {
            return Err(ptr::last_error());
        }
        if size > MAX_FILE {
            return Err(status::ERROR_NOT_ENOUGH_MEMORY);
        }
        let mut v = bytes(size as usize).ok_or(status::ERROR_NOT_ENOUGH_MEMORY)?;
        let mut at = 0usize;
        while at < v.len() {
            let want = (v.len() - at).min(1 << 26) as u32;
            let mut got = 0u32;
            if k::ReadFile(h, v[at..].as_mut_ptr() as u64, want, addr_of(&mut got), 0) == 0 {
                return Err(ptr::last_error());
            }
            if got == 0 {
                v.truncate(at);
                break;
            }
            at += got as usize;
        }
        Ok(v)
    })();
    k::CloseHandle(h);
    r
}

// ------------------------------------------------------------ messages

/// A decoded message: its PKCS #7 `ContentInfo`.
struct Msg {
    data: Bytes,
}

static MSGS: Table<Box<Msg, ProcessHeap>, 64> = Table::new();

/// A copy of message `h`'s bytes; `None` if `h` is not live.
fn msg_bytes(h: u64) -> Option<Bytes> {
    MSGS.with(h, |m| {
        let mut v = Vec::new_in(ProcessHeap::new());
        v.try_reserve_exact(m.data.len()).ok()?;
        v.extend_from_slice(&m.data);
        Some(v)
    })?
}

// -------------------------------------------------------------- stores

/// A store of a message's certificates.
struct Store {
    data: Bytes,
    open: bool,
    ctx: [Option<HeapBlock>; MAX_CERTS],
    refs: [u32; MAX_CERTS],
}

impl Store {
    fn in_use(&self) -> bool {
        self.refs.iter().any(|&r| r != 0)
    }

    fn index_of(&self, ctx: u64) -> Option<usize> {
        self.ctx.iter().position(|b| b.as_ref().is_some_and(|b| b.addr() == ctx))
    }

    /// Certificate `i`'s context, made at the first use: its address.
    fn context(&mut self, i: usize, handle: u64) -> Option<u64> {
        if i >= MAX_CERTS {
            return None;
        }
        if self.ctx[i].is_none() {
            let sd = SignedData::parse(&self.data).ok()?;
            let cert = sd.certificates().nth(i)?;
            let size = layout::context_size(&cert);
            let block = HeapBlock::new(size as u64)?;
            let mut buf = bytes(size)?;
            layout::write_context(&cert, block.addr(), handle, &mut buf);
            ptr::write_bytes(GuestPtr::new(block.addr()), &buf);
            self.ctx[i] = Some(block);
        }
        self.ctx[i].as_ref().map(HeapBlock::addr)
    }
}

static STORES: Table<Box<Store, ProcessHeap>, 64> = Table::new();

/// Drop a reference to context `ctx` (of the store its `hCertStore`
/// names); free the store if it is closed and no reference is left.
fn release(ctx: u64) {
    let store = guest_common::field!(GuestPtr::<CertContext>::new(ctx), CertContext.h_cert_store).read();
    let gone = STORES.with(store, |s| {
        if let Some(i) = s.index_of(ctx) {
            s.refs[i] = s.refs[i].saturating_sub(1);
        }
        !s.open && !s.in_use()
    });
    if gone == Some(true) {
        drop(STORES.remove(store));
    }
}

fn fail<T>(e: u32, v: T) -> T {
    set_last_error(e);
    v
}

/// `BOOL CryptQueryObject(DWORD dwObjectType, const void *pvObject, DWORD
/// dwExpectedContentTypeFlags, DWORD dwExpectedFormatTypeFlags, DWORD dwFlags,
/// DWORD *pdwMsgAndCertEncodingType, DWORD *pdwContentType, DWORD
/// *pdwFormatType, HCERTSTORE *phCertStore, HCRYPTMSG *phMsg, const void
/// **ppvContext)` (D739 §3): embedded PKCS #7 in a file only.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn CryptQueryObject(
    object_type: u32,
    object: u64,
    content_flags: u32,
    format_flags: u32,
    flags: u32,
    encoding: u64,
    content_type: u64,
    format_type: u64,
    store: u64,
    msg: u64,
    _context: u64,
) -> i32 {
    if flags != 0 || object == 0 {
        return fail(status::E_INVALIDARG, 0);
    }
    match object_type {
        CERT_QUERY_OBJECT_FILE => {}
        CERT_QUERY_OBJECT_BLOB => return fail(status::ERROR_NOT_SUPPORTED, 0),
        _ => return fail(status::E_INVALIDARG, 0),
    }
    // Other content or format types: minwine recognises only the embedded
    // signature, so a miss is "not supported", never "no match".
    let others = content_flags & !CERT_QUERY_CONTENT_FLAG_PKCS7_SIGNED_EMBED != 0
        || format_flags & !CERT_QUERY_FORMAT_FLAG_BINARY != 0;
    let miss = if others { status::ERROR_NOT_SUPPORTED } else { status::CRYPT_E_NO_MATCH };
    if content_flags & CERT_QUERY_CONTENT_FLAG_PKCS7_SIGNED_EMBED == 0
        || format_flags & CERT_QUERY_FORMAT_FLAG_BINARY == 0
    {
        return fail(miss, 0);
    }
    let file = match read_file(object) {
        Ok(f) => f,
        Err(e) => return fail(e, 0),
    };
    let Ok(image) = Image::parse(&file) else { return fail(miss, 0) };
    let Ok(sd) = SignedData::parse(image.signature) else { return fail(status::CRYPT_E_ASN1_BADTAG, 0) };
    let copy = || {
        let mut v = Vec::new_in(ProcessHeap::new());
        v.try_reserve_exact(sd.raw.len()).ok()?;
        v.extend_from_slice(sd.raw);
        Some(v)
    };
    let mut made_store = 0u64;
    if store != 0 {
        let Some(data) = copy() else { return fail(status::ERROR_NOT_ENOUGH_MEMORY, 0) };
        let s = Store { data, open: true, ctx: [const { None }; MAX_CERTS], refs: [0; MAX_CERTS] };
        let Ok(b) = guest_common::try_box!(s, ProcessHeap::new()) else {
            return fail(status::ERROR_NOT_ENOUGH_MEMORY, 0);
        };
        match STORES.insert(b) {
            Ok(h) => made_store = h,
            Err(_) => return fail(status::ERROR_NOT_ENOUGH_MEMORY, 0),
        }
    }
    let mut made_msg = 0u64;
    if msg != 0 {
        let made = copy()
            .and_then(|data| guest_common::try_box!(Msg { data }, ProcessHeap::new()).ok())
            .and_then(|b| MSGS.insert(b).ok());
        match made {
            Some(h) => made_msg = h,
            None => {
                drop(STORES.remove(made_store));
                return fail(status::ERROR_NOT_ENOUGH_MEMORY, 0);
            }
        }
    }
    for (p, v) in [
        (encoding, layout::ENCODING),
        (content_type, CERT_QUERY_CONTENT_PKCS7_SIGNED_EMBED),
        (format_type, CERT_QUERY_FORMAT_BINARY),
    ] {
        if p != 0 {
            ptr::write_u32(p, v);
        }
    }
    if store != 0 {
        ptr::write_u64(store, made_store);
    }
    if msg != 0 {
        ptr::write_u64(msg, made_msg);
    }
    1
}

/// The size protocol of the get-parameter functions (doc): with `out`
/// NULL the size; with a short buffer `ERROR_MORE_DATA`; else `write`
/// fills `out`.
fn give(out: u64, pcb: u64, size: usize, write: impl FnOnce(u64)) -> i32 {
    if pcb == 0 {
        return fail(status::E_INVALIDARG, 0);
    }
    let have = ptr::read_u32(pcb) as usize;
    ptr::write_u32(pcb, size as u32);
    if out == 0 {
        return 1;
    }
    if have < size {
        return fail(status::ERROR_MORE_DATA, 0);
    }
    write(out);
    1
}

/// `BOOL CryptMsgGetParam(HCRYPTMSG hCryptMsg, DWORD dwParamType, DWORD
/// dwIndex, void *pvData, DWORD *pcbData)` (D739 §3).
#[unsafe(no_mangle)]
pub extern "system" fn CryptMsgGetParam(msg: u64, param: u32, index: u32, out: u64, pcb: u64) -> i32 {
    let Some(data) = msg_bytes(msg) else { return fail(status::E_INVALIDARG, 0) };
    let Ok(sd) = SignedData::parse(&data) else { return fail(status::CRYPT_E_ASN1_BADTAG, 0) };
    let dword = |v: u32| give(out, pcb, 4, |o| ptr::write_u32(o, v));
    match param {
        CMSG_TYPE_PARAM => dword(CMSG_SIGNED),
        CMSG_SIGNER_COUNT_PARAM => dword(sd.signer_count() as u32),
        CMSG_CERT_COUNT_PARAM => dword(sd.certificate_encodings().count() as u32),
        CMSG_CERT_PARAM => match sd.certificate_encodings().nth(index as usize) {
            Some(c) => give(out, pcb, c.len(), |o| ptr::write_bytes(GuestPtr::new(o), c)),
            None => fail(status::CRYPT_E_INVALID_INDEX, 0),
        },
        CMSG_SIGNER_INFO_PARAM => match sd.signer(index as usize) {
            Some(s) => {
                let size = layout::signer_info_size(&s);
                let Some(mut buf) = bytes(size) else { return fail(status::ERROR_NOT_ENOUGH_MEMORY, 0) };
                give(out, pcb, size, |o| {
                    layout::write_signer_info(&s, o, &mut buf);
                    ptr::write_bytes(GuestPtr::new(o), &buf);
                })
            }
            None => fail(status::CRYPT_E_INVALID_INDEX, 0),
        },
        _ => fail(status::ERROR_NOT_SUPPORTED, 0),
    }
}

/// `BOOL CryptMsgClose(HCRYPTMSG hCryptMsg)`.
#[unsafe(no_mangle)]
pub extern "system" fn CryptMsgClose(msg: u64) -> i32 {
    if msg == 0 {
        return 1;
    }
    match MSGS.remove(msg) {
        Some(m) => {
            drop(m);
            1
        }
        None => fail(status::E_INVALIDARG, 0),
    }
}

/// The issuer and serial (big-endian) a `CERT_INFO` at `p` names.
fn subject_of(p: u64) -> Option<(Bytes, Bytes)> {
    let info = GuestPtr::<CertInfo>::new(p).read();
    let take = |b: CryptBlob| {
        let n = b.cb_data as usize;
        if n > MAX_BLOB || (n != 0 && b.pb_data == 0) { None } else { copy_in(b.pb_data, n) }
    };
    let issuer = take(info.issuer)?;
    let mut serial = take(info.serial_number)?;
    serial.reverse();
    Some((issuer, serial))
}

/// `PCCERT_CONTEXT CertFindCertificateInStore(HCERTSTORE hCertStore, DWORD
/// dwCertEncodingType, DWORD dwFindFlags, DWORD dwFindType, const void
/// *pvFindPara, PCCERT_CONTEXT pPrevCertContext)` (D739 §3).
#[unsafe(no_mangle)]
pub extern "system" fn CertFindCertificateInStore(
    store: u64,
    _encoding: u32,
    _find_flags: u32,
    find_type: u32,
    para: u64,
    prev: u64,
) -> u64 {
    let start = if prev == 0 {
        0
    } else {
        let owner = guest_common::field!(GuestPtr::<CertContext>::new(prev), CertContext.h_cert_store).read();
        let at = STORES.with(store, |s| s.index_of(prev)).flatten();
        release(prev);
        if owner != store {
            return fail(status::E_INVALIDARG, 0);
        }
        match at {
            Some(i) => i + 1,
            None => return fail(status::E_INVALIDARG, 0),
        }
    };
    let want = match find_type {
        CERT_FIND_ANY => None,
        CERT_FIND_SUBJECT_CERT if para != 0 => match subject_of(para) {
            Some(w) => Some(w),
            None => return fail(status::E_INVALIDARG, 0),
        },
        CERT_FIND_SUBJECT_CERT => return fail(status::E_INVALIDARG, 0),
        _ => return fail(status::ERROR_NOT_SUPPORTED, 0),
    };
    let found = STORES.with(store, |s| {
        let sd = SignedData::parse(&s.data).ok()?;
        let i = sd.certificates().enumerate().skip(start).find_map(|(i, c)| {
            let hit = match &want {
                None => true,
                Some((issuer, serial)) => {
                    let id = SignerId::IssuerSerial { issuer, serial };
                    certs::pkcs7::find_in(core::iter::once(c), id).is_some()
                }
            };
            hit.then_some(i)
        })?;
        let ctx = s.context(i, store)?;
        s.refs[i] += 1;
        Some(ctx)
    });
    match found {
        None => fail(status::E_INVALIDARG, 0),
        Some(None) => fail(status::CRYPT_E_NOT_FOUND, 0),
        Some(Some(ctx)) => ctx,
    }
}

/// `BOOL CertFreeCertificateContext(PCCERT_CONTEXT pCertContext)`.
#[unsafe(no_mangle)]
pub extern "system" fn CertFreeCertificateContext(ctx: u64) -> i32 {
    if ctx != 0 {
        release(ctx);
    }
    1
}

/// `BOOL CertCloseStore(HCERTSTORE hCertStore, DWORD dwFlags)`.
#[unsafe(no_mangle)]
pub extern "system" fn CertCloseStore(store: u64, flags: u32) -> i32 {
    if store == 0 {
        return 1;
    }
    let force = flags & CERT_CLOSE_STORE_FORCE_FLAG != 0;
    let Some(busy) = STORES.with(store, |s| {
        s.open = false;
        s.in_use()
    }) else {
        return fail(status::E_INVALIDARG, 0);
    };
    if force || !busy {
        drop(STORES.remove(store));
    }
    if busy && flags & CERT_CLOSE_STORE_CHECK_FLAG != 0 {
        return fail(status::CRYPT_E_PENDING_CLOSE, 0);
    }
    1
}

/// The encoded certificate of context `ctx`.
fn context_cert(ctx: u64) -> Option<Bytes> {
    if ctx == 0 {
        return None;
    }
    let c = GuestPtr::<CertContext>::new(ctx).read();
    let n = c.cb_cert_encoded as usize;
    if n > MAX_BLOB || c.pb_cert_encoded == 0 {
        return None;
    }
    copy_in(c.pb_cert_encoded, n)
}

/// Units pushed by `f`, collected; `None` without memory.
fn units(f: impl FnOnce(&mut dyn FnMut(u16))) -> Option<Units> {
    let mut v: Units = Vec::new_in(ProcessHeap::new());
    let mut ok = true;
    f(&mut |u| {
        if ok && v.try_reserve(1).is_ok() {
            v.push(u);
        } else {
            ok = false;
        }
    });
    ok.then_some(v)
}

/// Write `u` and a NUL as the string functions do (doc): with `out` NULL
/// or `cch` 0 the count with the NUL; else at most `cch - 1` units and a
/// NUL, and the count written.
fn give_w(u: &[u16], out: u64, cch: u32) -> u32 {
    let need = u.len() + 1;
    if out == 0 || cch == 0 {
        return need as u32;
    }
    let n = u.len().min(cch as usize - 1);
    let p = GuestPtr::<u16>::new(out);
    GuestSlice::new(p, n).copy_from(&u[..n]);
    p.add(n).write(0);
    (n + 1) as u32
}

/// `DWORD CertNameToStrW(DWORD dwCertEncodingType, PCERT_NAME_BLOB pName,
/// DWORD dwStrType, LPWSTR psz, DWORD csz)` (D739 §3).
#[unsafe(no_mangle)]
pub extern "system" fn CertNameToStrW(_encoding: u32, name: u64, str_type: u32, out: u64, cch: u32) -> u32 {
    let b = if name == 0 { CryptBlob::default() } else { GuestPtr::<CryptBlob>::new(name).read() };
    let n = b.cb_data as usize;
    let data = if n == 0 || n > MAX_BLOB || b.pb_data == 0 { None } else { copy_in(b.pb_data, n) };
    let u = data.as_deref().and_then(|d| units(|mut o| name::name_to_str(d, str_type, &mut o)));
    give_w(u.as_deref().unwrap_or(&[]), out, cch)
}

/// The name string of `CertGetNameString` as units, the multi-string's
/// inner NULs included.
fn name_units(ctx: u64, ty: u32, flags: u32, para: u64) -> Option<Units> {
    let der = context_cert(ctx)?;
    let cert = Cert::parse(&der).ok()?;
    let mut oid_buf = [0u8; 64];
    let p = match ty {
        name::CERT_NAME_RDN_TYPE if para != 0 => Para::StrType(ptr::read_u32(para)),
        name::CERT_NAME_ATTR_TYPE if para != 0 => {
            let n = ptr::strlen(para).min(255);
            let s = copy_in(para, n)?;
            match name::encode_dotted(&s, &mut oid_buf) {
                Some(o) => Para::Oid(o),
                None => Para::None,
            }
        }
        _ => Para::None,
    };
    units(|mut o| name::get_name_string(&cert, ty, flags, p, &mut o))
}

/// `DWORD CertGetNameStringW(PCCERT_CONTEXT pCertContext, DWORD dwType, DWORD
/// dwFlags, void *pvTypePara, LPWSTR pszNameString, DWORD cchNameString)`
/// (D739 §3).
#[unsafe(no_mangle)]
pub extern "system" fn CertGetNameStringW(ctx: u64, ty: u32, flags: u32, para: u64, out: u64, cch: u32) -> u32 {
    let u = name_units(ctx, ty, flags, para);
    give_w(u.as_deref().unwrap_or(&[]), out, cch)
}

/// `DWORD CertGetNameStringA(...)`: the W string in the ANSI code page
/// (inferred), counted in bytes.
#[unsafe(no_mangle)]
pub extern "system" fn CertGetNameStringA(ctx: u64, ty: u32, flags: u32, para: u64, out: u64, cch: u32) -> u32 {
    let u = name_units(ctx, ty, flags, para).unwrap_or_else(|| Vec::new_in(ProcessHeap::new()));
    let need = if u.is_empty() {
        0
    } else {
        k::WideCharToMultiByte(0, 0, u.as_ptr() as u64, u.len() as i32, 0, 0, 0, 0).max(0) as usize
    };
    let Some(mut a) = bytes(need) else { return 1 };
    if need != 0 {
        k::WideCharToMultiByte(0, 0, u.as_ptr() as u64, u.len() as i32, a.as_mut_ptr() as u64, need as i32, 0, 0);
    }
    if out == 0 || cch == 0 {
        return (need + 1) as u32;
    }
    let n = need.min(cch as usize - 1);
    ptr::write_bytes(GuestPtr::new(out), &a[..n]);
    GuestPtr::<u8>::new(out).add(n).write(0);
    (n + 1) as u32
}

/// `BOOL CertGetCertificateContextProperty(PCCERT_CONTEXT pCertContext, DWORD
/// dwPropId, void *pvData, DWORD *pcbData)` (D739 §3).
#[unsafe(no_mangle)]
pub extern "system" fn CertGetCertificateContextProperty(ctx: u64, id: u32, out: u64, pcb: u64) -> i32 {
    let Some(der) = context_cert(ctx) else { return fail(status::E_INVALIDARG, 0) };
    let Ok(cert) = Cert::parse(&der) else { return fail(status::CRYPT_E_ASN1_BADTAG, 0) };
    let mut cng = certs::bcrypt::Cng::<Bcrypt>::new();
    let put = |b: &[u8]| give(out, pcb, b.len(), |o| ptr::write_bytes(GuestPtr::new(o), b));
    match certs::property(&mut cng, &cert, id) {
        Property::Bytes(b) => put(b),
        Property::Digest(d) if !d.as_bytes().is_empty() => put(d.as_bytes()),
        Property::Digest(_) | Property::Failed => fail(NTE_FAIL, 0),
        Property::NotFound => fail(status::CRYPT_E_NOT_FOUND, 0),
        Property::Unsupported => fail(status::ERROR_NOT_SUPPORTED, 0),
    }
}
