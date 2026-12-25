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
//! - `CertOpenStore` and `CertOpenSystemStore` (D904) make a store of a
//!   system store's certificates, read from the prefix's registry, or an
//!   empty memory or collection store; `CertEnumCertificatesInStore`,
//!   `CertDuplicateCertificateContext` and the key usages work on any
//!   store's contexts.
//! - Signed messages (D954, `message.rs`): `CryptVerifyMessageSignature`
//!   over `certs::message`, `CryptDecodeObject`'s time types,
//!   `CertVerifyTimeValidity`, `CryptMemAlloc`/`CryptMemFree`; collections'
//!   siblings (`collection.rs`, `CertAddStoreToCollection`).
//! - DPAPI (D959 to D961, `protect.rs`): `CryptProtectData`,
//!   `CryptUnprotectData`, `CryptProtectMemory`, `CryptUnprotectMemory`
//!   over `crates/dpapi`, master keys in the user's AppData.
//!
//! minwine's own state is owned by `Box`/`Vec` over the process heap and
//! the handle tables; a context block is a `HeapBlock` its store owns.

#![no_std]
#![allow(non_snake_case)]

use nt_types::Ptr;
use nt_types::SPtr;
extern crate alloc;

mod chain;
mod collection;
mod imports;
mod message;
mod protect;
mod write;

use alloc::boxed::Box;
use alloc::vec::Vec;

use certs::cert::Cert;
use certs::message::Decoded;
use certs::name::{self, Para};
use certs::pe::Image;
use certs::pkcs7::{SignedData, SignerId};
use certs::{Property, layout, status};
use guest_common::handles::Table;
use guest_common::ptr::{self, GuestPtr, GuestSlice, addr_of, set_last_error};
use nt_types::abi::{CertContext, CertExtension, CertInfo, CryptBlob, Plain};

use imports::{self as k, HeapBlock, ProcessHeap};

#[cfg(windows)]
core::arch::global_asm!(include_str!(concat!(env!("OUT_DIR"), "/forwarders.s")));

guest_common::dll_entry!();

guest_common::explicit_allocators_only!();

const CERT_QUERY_OBJECT_FILE: u32 = 1;
const CERT_QUERY_OBJECT_BLOB: u32 = 2;
const CERT_QUERY_CONTENT_FLAG_PKCS7_SIGNED_EMBED: u32 = 1 << 10;
const CERT_QUERY_CONTENT_PKCS7_SIGNED_EMBED: u32 = 10;
const CERT_QUERY_CONTENT_FLAG_PKCS7_SIGNED: u32 = 1 << 8;
const CERT_QUERY_CONTENT_PKCS7_SIGNED: u32 = 8;
const CERT_QUERY_FORMAT_FLAG_BINARY: u32 = 1 << 1;
const CERT_QUERY_FORMAT_BINARY: u32 = 1;
const CMSG_TYPE_PARAM: u32 = 1;
const CMSG_CONTENT_PARAM: u32 = 2;
const CMSG_INNER_CONTENT_TYPE_PARAM: u32 = 4;
const CMSG_SIGNER_COUNT_PARAM: u32 = 5;
const CMSG_SIGNER_INFO_PARAM: u32 = 6;
const CMSG_CERT_COUNT_PARAM: u32 = 11;
const CMSG_CERT_PARAM: u32 = 12;
const CMSG_SIGNED: u32 = 2;
const CERT_FIND_ANY: u32 = 0;
const CERT_FIND_SUBJECT_CERT: u32 = 11 << 16;
const CERT_STORE_SIGNATURE_FLAG: u32 = 0x1;
const CERT_STORE_TIME_VALIDITY_FLAG: u32 = 0x2;
const CERT_STORE_REVOCATION_FLAG: u32 = 0x4;
const CERT_STORE_NO_CRL_FLAG: u32 = 0x1_0000;
const CERT_STORE_NO_ISSUER_FLAG: u32 = 0x2_0000;
const ISSUER_CHECK_FLAGS: u32 = CERT_STORE_SIGNATURE_FLAG | CERT_STORE_TIME_VALIDITY_FLAG | CERT_STORE_REVOCATION_FLAG;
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
pub(crate) const MAX_BLOB: usize = 1 << 20;

pub(crate) type Bytes = Vec<u8, ProcessHeap>;
pub(crate) type Units = Vec<u16, ProcessHeap>;

pub(crate) fn bytes(n: usize) -> Option<Bytes> {
    let mut v = Vec::new_in(ProcessHeap::new());
    v.try_reserve_exact(n).ok()?;
    v.resize(n, 0);
    Some(v)
}

pub(crate) fn copy_slice(b: &[u8]) -> Option<Bytes> {
    let mut v = Vec::new_in(ProcessHeap::new());
    v.try_reserve_exact(b.len()).ok()?;
    v.extend_from_slice(b);
    Some(v)
}

pub(crate) fn copy_in(addr: u64, len: usize) -> Option<Bytes> {
    let mut v = bytes(len)?;
    GuestSlice::new(GuestPtr::<u8>::new(addr), len).read_into(&mut v);
    Some(v)
}

/// bcrypt.dll's exports for `certs::bcrypt`: hashes, and since D910 the
/// public keys a chain's signatures are checked with.
pub(crate) struct Bcrypt;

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
    fn import_key(alg: u64, blob_type: &[u16], blob: &[u8]) -> Option<u64> {
        let mut key = 0u64;
        let st = k::BCryptImportKeyPair(
            alg,
            0,
            blob_type.as_ptr() as u64,
            addr_of(&mut key),
            blob.as_ptr() as u64,
            blob.len() as u32,
            0,
        );
        (st == 0).then_some(key)
    }
    fn verify(key: u64, pkcs1: Option<&[u16]>, flags: u32, digest: &[u8], signature: &[u8]) -> bool {
        // `BCRYPT_PKCS1_PADDING_INFO { LPCWSTR pszAlgId }`.
        let mut info = pkcs1.map_or(0, |n| n.as_ptr() as u64);
        let padding = if pkcs1.is_some() { addr_of(&mut info) } else { 0 };
        k::BCryptVerifySignature(
            key,
            padding,
            digest.as_ptr() as u64,
            digest.len() as u32,
            signature.as_ptr() as u64,
            signature.len() as u32,
            flags,
        ) == 0
    }
    fn destroy_key(key: u64) {
        k::BCryptDestroyKey(key);
    }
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

/// The bytes of the `CRYPT_DATA_BLOB` at `blob` (`CERT_QUERY_OBJECT_BLOB`,
/// D1027): at most [`MAX_FILE`] (larger: `ERROR_NOT_ENOUGH_MEMORY`); a
/// NULL `pbData` with a nonzero size is `E_INVALIDARG` (inferred).
fn read_blob(blob: u64) -> Result<Bytes, u32> {
    let b = GuestPtr::<CryptBlob>::new(blob).read();
    let n = u64::from(b.cb_data);
    if n > MAX_FILE {
        return Err(status::ERROR_NOT_ENOUGH_MEMORY);
    }
    if n != 0 && b.pb_data == 0 {
        return Err(status::E_INVALIDARG);
    }
    copy_in(nt_types::wide(b.pb_data), n as usize).ok_or(status::ERROR_NOT_ENOUGH_MEMORY)
}

// ------------------------------------------------------------ messages

/// A message: once `ready`, its PKCS #7 `ContentInfo` of a SignedData;
/// before that (`CryptMsgOpenToDecode` until the final `CryptMsgUpdate`,
/// D1015), the bytes given so far. `finished` once the final update came,
/// whether it decoded or not.
pub(crate) struct Msg {
    pub(crate) data: Bytes,
    pub(crate) ready: bool,
    pub(crate) finished: bool,
}

pub(crate) static MSGS: Table<Box<Msg, ProcessHeap>, 64> = Table::new();

/// A copy of message `h`'s bytes: `None` if `h` is not live, else the
/// copy or the error (not decoded yet, or no memory).
pub(crate) fn msg_bytes(h: u64) -> Option<Result<Bytes, u32>> {
    MSGS.with(h, |m| {
        if !m.ready {
            return Err(status::CRYPT_E_STREAM_MSG_NOT_READY);
        }
        copy_slice(&m.data).ok_or(status::ERROR_NOT_ENOUGH_MEMORY)
    })
}

// -------------------------------------------------------------- stores

/// A property value set on a store entry (D904's usage property, D910's
/// `CertSetCertificateContextProperty`).
pub(crate) type Props = Vec<(u32, Bytes), ProcessHeap>;

/// One certificate of a store: its encoding, its properties (a system
/// store's entry has its `CERT_ENHKEY_USAGE_PROP_ID` value, D904) and,
/// once replaced in the store, `gone` (D910: its contexts stay valid,
/// enumeration skips it).
pub(crate) struct Entry {
    pub(crate) cert: Bytes,
    pub(crate) props: Props,
    pub(crate) gone: bool,
}

impl Entry {
    pub(crate) fn new(cert: Bytes) -> Entry {
        Entry { cert, props: Vec::new_in(ProcessHeap::new()), gone: false }
    }

    pub(crate) fn prop(&self, id: u32) -> Option<&[u8]> {
        self.props.iter().find(|(i, _)| *i == id).map(|(_, v)| v.as_slice())
    }
}

/// What kind of store it is, for what it may be given (D910).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    /// A memory store, a message's store (D739 §3) or the store of a
    /// created context: certificates can be added.
    Memory,
    /// A collection store: it has no siblings (none can be added), so an
    /// add has nowhere to go.
    Collection,
    /// A system store read from the registry (D904): never written.
    System,
}

/// A store: a message's certificates (D739 §3), a system store's read
/// from the registry, or a memory or collection store (D904, D910).
pub(crate) struct Store {
    pub(crate) certs: Vec<Entry, ProcessHeap>,
    pub(crate) open: bool,
    pub(crate) ctx: Vec<Option<HeapBlock>, ProcessHeap>,
    pub(crate) refs: Vec<u32, ProcessHeap>,
    pub(crate) kind: Kind,
    /// Opened with `CERT_STORE_READONLY_FLAG`.
    pub(crate) readonly: bool,
    /// `CertCreateContext`'s `pfnFree(pvFree)` with
    /// `CERT_CREATE_CONTEXT_NOCOPY_FLAG`, called when the store goes.
    pub(crate) on_free: Option<(u64, u64)>,
    /// A collection's sibling stores and their priorities (D954).
    pub(crate) siblings: Vec<(u64, u32), ProcessHeap>,
    /// For each of a collection's entries, the sibling entry it mirrors:
    /// the sibling's handle and the entry's index there (D954).
    pub(crate) mirrors: Vec<(u64, usize), ProcessHeap>,
}

impl Store {
    /// A store of `certs`, `None` without memory.
    fn new(certs: Vec<Entry, ProcessHeap>, kind: Kind) -> Option<Store> {
        let n = certs.len();
        let mut ctx = Vec::new_in(ProcessHeap::new());
        ctx.try_reserve_exact(n).ok()?;
        ctx.resize_with(n, || None);
        let mut refs = Vec::new_in(ProcessHeap::new());
        refs.try_reserve_exact(n).ok()?;
        refs.resize(n, 0);
        Some(Store {
            certs,
            open: true,
            ctx,
            refs,
            kind,
            readonly: false,
            on_free: None,
            siblings: Vec::new_in(ProcessHeap::new()),
            mirrors: Vec::new_in(ProcessHeap::new()),
        })
    }

    /// Append `e`: its index, `None` without memory.
    pub(crate) fn push(&mut self, e: Entry) -> Option<usize> {
        self.certs.try_reserve(1).ok()?;
        self.ctx.try_reserve(1).ok()?;
        self.refs.try_reserve(1).ok()?;
        self.certs.push(e);
        self.ctx.push(None);
        self.refs.push(0);
        Some(self.certs.len() - 1)
    }

    pub(crate) fn in_use(&self) -> bool {
        self.refs.iter().any(|&r| r != 0)
    }

    pub(crate) fn index_of(&self, ctx: u64) -> Option<usize> {
        self.ctx.iter().position(|b| b.as_ref().is_some_and(|b| b.addr() == ctx))
    }

    /// Certificate `i`'s context, made at the first use: its address.
    pub(crate) fn context(&mut self, i: usize, handle: u64) -> Option<u64> {
        if i >= self.certs.len() {
            return None;
        }
        if self.ctx[i].is_none() {
            let cert = Cert::parse(&self.certs[i].cert).ok()?;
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

/// Stores, the created contexts' and a chain's elements' included (D910).
pub(crate) static STORES: Table<Box<Store, ProcessHeap>, 256> = Table::new();

/// A new open store of `certs`: its handle, `None` without memory or a
/// free handle.
pub(crate) fn install(certs: Vec<Entry, ProcessHeap>, kind: Kind) -> Option<u64> {
    let s = Store::new(certs, kind)?;
    let b = guest_common::try_box!(s, ProcessHeap::new()).ok()?;
    STORES.insert(b).ok()
}

/// Free a removed store, calling its `pfnFree` (D910) after.
pub(crate) fn dispose(s: Box<Store, ProcessHeap>) {
    let on_free = s.on_free;
    drop(s);
    if let Some((f, arg)) = on_free {
        ptr::call1(f, arg);
    }
}

/// The store (its handle) context `ctx` names.
pub(crate) fn store_of(ctx: u64) -> u64 {
    nt_types::wide(guest_common::field!(GuestPtr::<CertContext>::new(ctx), CertContext.h_cert_store).read())
}

/// Drop a reference to context `ctx` (of the store its `hCertStore`
/// names); free the store if it is closed and no reference is left.
pub(crate) fn release(ctx: u64) {
    let store = store_of(ctx);
    let gone = STORES.with(store, |s| {
        if let Some(i) = s.index_of(ctx) {
            s.refs[i] = s.refs[i].saturating_sub(1);
        }
        !s.open && !s.in_use()
    });
    if gone == Some(true)
        && let Some(s) = STORES.remove(store)
    {
        dispose(s);
    }
}

pub(crate) fn fail<T>(e: u32, v: T) -> T {
    set_last_error(e);
    v
}

/// `BOOL CryptQueryObject(DWORD dwObjectType, const void *pvObject, DWORD
/// dwExpectedContentTypeFlags, DWORD dwExpectedFormatTypeFlags, DWORD dwFlags,
/// DWORD *pdwMsgAndCertEncodingType, DWORD *pdwContentType, DWORD
/// *pdwFormatType, HCERTSTORE *phCertStore, HCRYPTMSG *phMsg, const void
/// **ppvContext)` (D739 §3, D1027): a PE's embedded PKCS #7
/// (`CERT_QUERY_CONTENT_PKCS7_SIGNED_EMBED`) or a PKCS #7 SignedData
/// (`CERT_QUERY_CONTENT_PKCS7_SIGNED`, a `.p7s` or a `WIN_CERTIFICATE`'s
/// `bCertificate`, trailing padding ignored), binary only, from a file or a
/// `CRYPT_DATA_BLOB` (`CERT_QUERY_OBJECT_BLOB`).
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn CryptQueryObject(
    object_type: u32,
    object: Ptr,
    content_flags: u32,
    format_flags: u32,
    flags: u32,
    encoding: Ptr,
    content_type: Ptr,
    format_type: Ptr,
    store: Ptr,
    msg: Ptr,
    _context: Ptr,
) -> i32 {
    let object = nt_types::wide(object);
    let encoding = nt_types::wide(encoding);
    let content_type = nt_types::wide(content_type);
    let format_type = nt_types::wide(format_type);
    let store = nt_types::wide(store);
    let msg = nt_types::wide(msg);
    if flags != 0 || object == 0 {
        return fail(status::E_INVALIDARG, 0);
    }
    if object_type != CERT_QUERY_OBJECT_FILE && object_type != CERT_QUERY_OBJECT_BLOB {
        return fail(status::E_INVALIDARG, 0);
    }
    // Other content or format types: minwine recognises only a signed
    // message and the embedded signature (D1027), so a miss is "not
    // supported", never "no match".
    let known = CERT_QUERY_CONTENT_FLAG_PKCS7_SIGNED_EMBED | CERT_QUERY_CONTENT_FLAG_PKCS7_SIGNED;
    let others = content_flags & !known != 0 || format_flags & !CERT_QUERY_FORMAT_FLAG_BINARY != 0;
    let miss = if others { status::ERROR_NOT_SUPPORTED } else { status::CRYPT_E_NO_MATCH };
    if content_flags & known == 0 || format_flags & CERT_QUERY_FORMAT_FLAG_BINARY == 0 {
        return fail(miss, 0);
    }
    let read = if object_type == CERT_QUERY_OBJECT_FILE { read_file(object) } else { read_blob(object) };
    let data = match read {
        Ok(f) => f,
        Err(e) => return fail(e, 0),
    };
    // A PE's embedded signature, else (D1027) a PKCS #7 SignedData itself.
    let embedded =
        (content_flags & CERT_QUERY_CONTENT_FLAG_PKCS7_SIGNED_EMBED != 0).then(|| Image::parse(&data).ok()).flatten();
    let (sd, found) = if let Some(image) = embedded {
        let Ok(sd) = SignedData::parse(image.signature) else { return fail(status::CRYPT_E_ASN1_BADTAG, 0) };
        (sd, CERT_QUERY_CONTENT_PKCS7_SIGNED_EMBED)
    } else if content_flags & CERT_QUERY_CONTENT_FLAG_PKCS7_SIGNED != 0
        && let Ok(Decoded::Signed(sd)) = certs::message::decode_content_info(&data)
    {
        (sd, CERT_QUERY_CONTENT_PKCS7_SIGNED)
    } else {
        return fail(miss, 0);
    };
    let copy = || {
        let mut v = Vec::new_in(ProcessHeap::new());
        v.try_reserve_exact(sd.raw.len()).ok()?;
        v.extend_from_slice(sd.raw);
        Some(v)
    };
    let mut made_store = 0u64;
    if store != 0 {
        let mut certs = Vec::new_in(ProcessHeap::new());
        for c in sd.certificates().take(MAX_CERTS) {
            let Some(cert) = copy_slice(c.raw) else { return fail(status::ERROR_NOT_ENOUGH_MEMORY, 0) };
            if certs.try_reserve(1).is_err() {
                return fail(status::ERROR_NOT_ENOUGH_MEMORY, 0);
            }
            certs.push(Entry::new(cert));
        }
        match install(certs, Kind::Memory) {
            Some(h) => made_store = h,
            None => return fail(status::ERROR_NOT_ENOUGH_MEMORY, 0),
        }
    }
    let mut made_msg = 0u64;
    if msg != 0 {
        let made = copy()
            .and_then(|data| guest_common::try_box!(Msg { data, ready: true, finished: true }, ProcessHeap::new()).ok())
            .and_then(|b| MSGS.insert(b).ok());
        match made {
            Some(h) => made_msg = h,
            None => {
                drop(STORES.remove(made_store));
                return fail(status::ERROR_NOT_ENOUGH_MEMORY, 0);
            }
        }
    }
    for (p, v) in [(encoding, layout::ENCODING), (content_type, found), (format_type, CERT_QUERY_FORMAT_BINARY)] {
        if p != 0 {
            ptr::write_u32(p, v);
        }
    }
    if store != 0 {
        ptr::write_ptr(store, made_store);
    }
    if msg != 0 {
        ptr::write_ptr(msg, made_msg);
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
/// dwIndex, void *pvData, DWORD *pcbData)` (D739 §3). A message from
/// `CryptMsgOpenToDecode` before its final `CryptMsgUpdate` is
/// `CRYPT_E_STREAM_MSG_NOT_READY` (inferred, D1015: Learn says the function
/// is called after the final update).
#[unsafe(no_mangle)]
pub extern "system" fn CryptMsgGetParam(msg: Ptr, param: u32, index: u32, out: Ptr, pcb: Ptr) -> i32 {
    let msg = nt_types::wide(msg);
    let out = nt_types::wide(out);
    let pcb = nt_types::wide(pcb);
    let data = match msg_bytes(msg) {
        None => return fail(status::E_INVALIDARG, 0),
        Some(Err(e)) => return fail(e, 0),
        Some(Ok(d)) => d,
    };
    let Ok(sd) = SignedData::parse(&data) else { return fail(status::CRYPT_E_ASN1_BADTAG, 0) };
    let dword = |v: u32| give(out, pcb, 4, |o| ptr::write_u32(o, v));
    match param {
        CMSG_TYPE_PARAM => dword(CMSG_SIGNED),
        // D1027: the inner content (Learn: its encoding for a type other
        // than data) and its type as a dotted OID with its NUL (Learn).
        CMSG_CONTENT_PARAM => {
            let c = certs::message::content_of(&sd);
            give(out, pcb, c.len(), |o| ptr::write_bytes(GuestPtr::new(o), c))
        }
        CMSG_INNER_CONTENT_TYPE_PARAM => {
            let mut s = DottedBuf { buf: [0; 128], len: 0 };
            if certs::asn1::write_dotted(sd.content_type, &mut s).is_err() || s.len == s.buf.len() {
                return fail(status::CRYPT_E_ASN1_BADTAG, 0);
            }
            let v = &s.buf[..s.len + 1];
            give(out, pcb, v.len(), |o| ptr::write_bytes(GuestPtr::new(o), v))
        }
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

/// A dotted OID written into a fixed buffer; the byte after it stays 0.
struct DottedBuf {
    buf: [u8; 128],
    len: usize,
}

impl core::fmt::Write for DottedBuf {
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        let end = self.len + s.len();
        if end >= self.buf.len() {
            return Err(core::fmt::Error);
        }
        self.buf[self.len..end].copy_from_slice(s.as_bytes());
        self.len = end;
        Ok(())
    }
}

/// `BOOL CryptMsgClose(HCRYPTMSG hCryptMsg)`.
#[unsafe(no_mangle)]
pub extern "system" fn CryptMsgClose(msg: Ptr) -> i32 {
    let msg = nt_types::wide(msg);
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
        if n > MAX_BLOB || (n != 0 && b.pb_data == 0) { None } else { copy_in(nt_types::wide(b.pb_data), n) }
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
    store: Ptr,
    _encoding: u32,
    _find_flags: u32,
    find_type: u32,
    para: Ptr,
    prev: Ptr,
) -> u64 {
    let store = nt_types::wide(store);
    let para = nt_types::wide(para);
    let prev = nt_types::wide(prev);
    // A collection takes its siblings' new certificates first (D954).
    collection::sync(store);
    let start = if prev == 0 {
        0
    } else {
        let owner = guest_common::field!(GuestPtr::<CertContext>::new(prev), CertContext.h_cert_store).read();
        let at = STORES.with(store, |s| s.index_of(prev)).flatten();
        release(prev);
        if owner != nt_types::narrow(store) {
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
        let i = s.certs.iter().enumerate().skip(start).find_map(|(i, e)| {
            if e.gone {
                return None;
            }
            let c = Cert::parse(&e.cert).ok()?;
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

/// The current system time in seconds since 1970.
fn now_unix() -> i64 {
    let mut ft = 0u64;
    k::GetSystemTimeAsFileTime(addr_of(&mut ft));
    certs::asn1::unix_of_filetime(ft)
}

/// `PCCERT_CONTEXT CertGetIssuerCertificateFromStore(HCERTSTORE hCertStore,
/// PCCERT_CONTEXT pSubjectContext, PCCERT_CONTEXT pPrevIssuerContext,
/// DWORD *pdwFlags)` (Learn): the first or next certificate in `hCertStore`
/// whose subject matches `pSubjectContext`'s issuer, with optional
/// signature and time-validity checks. `pPrevIssuerContext`, when non-NULL,
/// is always freed even on error. A subject that signed itself, or that is
/// itself the first match, is `CRYPT_E_SELF_SIGNED` (D1268). Revocation is
/// offline (`limit crypt32-revocation`): `CERT_STORE_REVOCATION_FLAG` keeps
/// its bit and sets `CERT_STORE_NO_CRL_FLAG`.
#[unsafe(no_mangle)]
pub extern "system" fn CertGetIssuerCertificateFromStore(store: Ptr, subject: Ptr, prev: Ptr, flags_ptr: Ptr) -> u64 {
    let store = nt_types::wide(store);
    let subject = nt_types::wide(subject);
    let prev = nt_types::wide(prev);
    let flags_ptr = nt_types::wide(flags_ptr);
    collection::sync(store);
    let prev_pos = if prev == 0 {
        Ok(0usize)
    } else {
        let owner = store_of(prev);
        let at = STORES.with(store, |s| s.index_of(prev)).flatten();
        release(prev);
        if owner != store { Err(status::E_INVALIDARG) } else { at.map(|i| i + 1).ok_or(status::E_INVALIDARG) }
    };
    let start = match prev_pos {
        Ok(i) => i,
        Err(e) => return fail(e, 0),
    };
    if subject == 0 || flags_ptr == 0 || STORES.with(store, |_| ()).is_none() {
        return fail(status::E_INVALIDARG, 0);
    }
    let requested = ptr::read_u32(flags_ptr);
    if requested & !ISSUER_CHECK_FLAGS != 0 {
        return fail(status::E_INVALIDARG, 0);
    }
    let Some(sub_der) = context_cert(subject) else { return fail(status::E_INVALIDARG, 0) };
    let Ok(sub) = Cert::parse(&sub_der) else { return fail(status::CRYPT_E_ASN1_BADTAG, 0) };
    if sub.is_self_issued() {
        let mut cng = certs::bcrypt::Cng::<Bcrypt>::new();
        if certs::crypto::signed_by(&mut cng, &sub, &sub) {
            let mut out = requested & !CERT_STORE_SIGNATURE_FLAG;
            if out & CERT_STORE_TIME_VALIDITY_FLAG != 0 && sub.valid_at(now_unix()) {
                out &= !CERT_STORE_TIME_VALIDITY_FLAG;
            }
            if out & CERT_STORE_REVOCATION_FLAG != 0 {
                out |= CERT_STORE_NO_CRL_FLAG;
            }
            ptr::write_u32(flags_ptr, out);
            return fail(status::CRYPT_E_SELF_SIGNED, 0);
        }
    }
    let found = STORES.with(store, |s| {
        let Some(i) = s.certs.iter().enumerate().skip(start).find_map(|(i, e)| {
            if e.gone {
                return None;
            }
            let c = Cert::parse(&e.cert).ok()?;
            (c.subject == sub.issuer).then_some(i)
        }) else {
            return Ok(None);
        };
        // The subject itself, its own signature wrong or of an algorithm
        // minwine does not verify: a caller walking up would never end (D1268).
        if s.certs[i].cert[..] == sub_der[..] {
            return Err(status::CRYPT_E_SELF_SIGNED);
        }
        let der = if requested & CERT_STORE_SIGNATURE_FLAG != 0 {
            Some(copy_slice(&s.certs[i].cert).ok_or(status::ERROR_NOT_ENOUGH_MEMORY)?)
        } else {
            None
        };
        let ctx = s.context(i, store).ok_or(status::ERROR_NOT_ENOUGH_MEMORY)?;
        s.refs[i] += 1;
        Ok(Some((ctx, der)))
    });
    match found {
        None => fail(status::E_INVALIDARG, 0),
        Some(Err(status::CRYPT_E_SELF_SIGNED)) => {
            // The signature check failed, so its flag stays.
            let mut out = requested;
            if out & CERT_STORE_TIME_VALIDITY_FLAG != 0 && sub.valid_at(now_unix()) {
                out &= !CERT_STORE_TIME_VALIDITY_FLAG;
            }
            if out & CERT_STORE_REVOCATION_FLAG != 0 {
                out |= CERT_STORE_NO_CRL_FLAG;
            }
            ptr::write_u32(flags_ptr, out);
            fail(status::CRYPT_E_SELF_SIGNED, 0)
        }
        Some(Err(e)) => fail(e, 0),
        Some(Ok(None)) => {
            let mut out = requested;
            if out & (CERT_STORE_SIGNATURE_FLAG | CERT_STORE_REVOCATION_FLAG) != 0 {
                out |= CERT_STORE_NO_ISSUER_FLAG;
            }
            if out & CERT_STORE_TIME_VALIDITY_FLAG != 0 && sub.valid_at(now_unix()) {
                out &= !CERT_STORE_TIME_VALIDITY_FLAG;
            }
            ptr::write_u32(flags_ptr, out);
            fail(status::CRYPT_E_NOT_FOUND, 0)
        }
        Some(Ok(Some((ctx, issuer_der)))) => {
            let mut out = requested;
            if let Some(der) = issuer_der
                && let Ok(issuer) = Cert::parse(&der)
            {
                let mut cng = certs::bcrypt::Cng::<Bcrypt>::new();
                if certs::crypto::signed_by(&mut cng, &sub, &issuer) {
                    out &= !CERT_STORE_SIGNATURE_FLAG;
                }
            }
            if out & CERT_STORE_TIME_VALIDITY_FLAG != 0 && sub.valid_at(now_unix()) {
                out &= !CERT_STORE_TIME_VALIDITY_FLAG;
            }
            if out & CERT_STORE_REVOCATION_FLAG != 0 {
                out |= CERT_STORE_NO_CRL_FLAG;
            }
            ptr::write_u32(flags_ptr, out);
            ctx
        }
    }
}

/// `BOOL CertFreeCertificateContext(PCCERT_CONTEXT pCertContext)`.
#[unsafe(no_mangle)]
pub extern "system" fn CertFreeCertificateContext(ctx: Ptr) -> i32 {
    let ctx = nt_types::wide(ctx);
    if ctx != 0 {
        release(ctx);
    }
    1
}

/// `BOOL CertCloseStore(HCERTSTORE hCertStore, DWORD dwFlags)`.
#[unsafe(no_mangle)]
pub extern "system" fn CertCloseStore(store: Ptr, flags: u32) -> i32 {
    let store = nt_types::wide(store);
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
    if (force || !busy)
        && let Some(s) = STORES.remove(store)
    {
        dispose(s);
    }
    if busy && flags & CERT_CLOSE_STORE_CHECK_FLAG != 0 {
        return fail(status::CRYPT_E_PENDING_CLOSE, 0);
    }
    1
}

/// The encoded certificate of context `ctx`.
pub(crate) fn context_cert(ctx: u64) -> Option<Bytes> {
    if ctx == 0 {
        return None;
    }
    let c = GuestPtr::<CertContext>::new(ctx).read();
    let n = c.cb_cert_encoded as usize;
    if n > MAX_BLOB || c.pb_cert_encoded == 0 {
        return None;
    }
    copy_in(nt_types::wide(c.pb_cert_encoded), n)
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
pub extern "system" fn CertNameToStrW(_encoding: u32, name: Ptr, str_type: u32, out: Ptr, cch: u32) -> u32 {
    let name = nt_types::wide(name);
    let out = nt_types::wide(out);
    let b = if name == 0 { CryptBlob::default() } else { GuestPtr::<CryptBlob>::new(name).read() };
    let n = b.cb_data as usize;
    let data = if n == 0 || n > MAX_BLOB || b.pb_data == 0 { None } else { copy_in(nt_types::wide(b.pb_data), n) };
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
pub extern "system" fn CertGetNameStringW(ctx: Ptr, ty: u32, flags: u32, para: Ptr, out: Ptr, cch: u32) -> u32 {
    let ctx = nt_types::wide(ctx);
    let para = nt_types::wide(para);
    let out = nt_types::wide(out);
    let u = name_units(ctx, ty, flags, para);
    give_w(u.as_deref().unwrap_or(&[]), out, cch)
}

/// `DWORD CertGetNameStringA(...)`: the W string in the ANSI code page
/// (inferred), counted in bytes.
#[unsafe(no_mangle)]
pub extern "system" fn CertGetNameStringA(ctx: Ptr, ty: u32, flags: u32, para: Ptr, out: Ptr, cch: u32) -> u32 {
    let ctx = nt_types::wide(ctx);
    let para = nt_types::wide(para);
    let out = nt_types::wide(out);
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
pub extern "system" fn CertGetCertificateContextProperty(ctx: Ptr, id: u32, out: Ptr, pcb: Ptr) -> i32 {
    let ctx = nt_types::wide(ctx);
    let out = nt_types::wide(out);
    let pcb = nt_types::wide(pcb);
    let Some(der) = context_cert(ctx) else { return fail(status::E_INVALIDARG, 0) };
    // A value set on the store's entry (D910) comes first.
    if let Some(v) = entry_prop(ctx, id) {
        return give(out, pcb, v.len(), |o| ptr::write_bytes(GuestPtr::new(o), &v));
    }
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

// ------------------------------------------------------- system stores (D904)

const CERT_STORE_PROV_MEMORY: u64 = 2;
/// D1015: a PKCS #7 signed message's certificates.
const CERT_STORE_PROV_PKCS7: u64 = 5;
const CERT_STORE_PROV_SYSTEM_A: u64 = 9;
const CERT_STORE_PROV_SYSTEM_W: u64 = 10;
const CERT_STORE_PROV_COLLECTION: u64 = 11;
const CERT_STORE_DELETE_FLAG: u32 = 0x10;
const CERT_STORE_CREATE_NEW_FLAG: u32 = 0x2000;
const CERT_STORE_OPEN_EXISTING_FLAG: u32 = 0x4000;
const CERT_STORE_NO_CRYPT_RELEASE_FLAG: u32 = 0x1;
const CERT_STORE_READONLY_FLAG: u32 = 0x8000;
const LOCATION_SHIFT: u32 = 16;
const LOCATION_MASK: u32 = 0x00FF_0000;
pub(crate) const CURRENT_USER: u32 = 1;
pub(crate) const LOCAL_MACHINE: u32 = 2;
const CURRENT_USER_GROUP_POLICY: u32 = 7;
const LOCAL_MACHINE_GROUP_POLICY: u32 = 8;
const LOCAL_MACHINE_ENTERPRISE: u32 = 9;
const HKEY_CURRENT_USER: u64 = 0xFFFF_FFFF_8000_0001;
const HKEY_LOCAL_MACHINE: u64 = 0xFFFF_FFFF_8000_0002;
const KEY_READ: u32 = 0x2_0019;
const CP_ACP: u32 = 0;
/// Certificates one store holds at most (a root store with the host's
/// bundle has a few hundred).
const MAX_STORE_CERTS: usize = 4096;
/// The longest store name taken, in units.
const MAX_NAME: usize = 255;

/// The registry places of the physical stores (Learn, "System Store
/// Locations"): the root key and the path the store's name follows.
const CU_DEFAULT: (u64, &str) = (HKEY_CURRENT_USER, "Software\\Microsoft\\SystemCertificates\\");
const CU_POLICY: (u64, &str) = (HKEY_CURRENT_USER, "Software\\Policies\\Microsoft\\SystemCertificates\\");
const LM_DEFAULT: (u64, &str) = (HKEY_LOCAL_MACHINE, "SOFTWARE\\Microsoft\\SystemCertificates\\");
const LM_POLICY: (u64, &str) = (HKEY_LOCAL_MACHINE, "SOFTWARE\\Policies\\Microsoft\\SystemCertificates\\");
const LM_ENTERPRISE: (u64, &str) = (HKEY_LOCAL_MACHINE, "SOFTWARE\\Microsoft\\EnterpriseCertificates\\");

/// An open registry key, closed when dropped.
struct RegKey(u64);

impl Drop for RegKey {
    fn drop(&mut self) {
        k::RegCloseKey(self.0);
    }
}

fn reg_open(root: u64, path: &[u16]) -> Option<RegKey> {
    let mut h = 0u64;
    (k::RegOpenKeyExW(root, path.as_ptr() as u64, 0, KEY_READ, addr_of(&mut h)) == 0).then_some(RegKey(h))
}

/// The `Blob` value of key `h`.
fn reg_blob(h: u64) -> Option<Bytes> {
    let name: [u16; 5] = [b'B' as u16, b'l' as u16, b'o' as u16, b'b' as u16, 0];
    let mut size = 0u32;
    if k::RegQueryValueExW(h, name.as_ptr() as u64, 0, 0, 0, addr_of(&mut size)) != 0 || size as usize > MAX_BLOB {
        return None;
    }
    let mut v = bytes(size as usize)?;
    (k::RegQueryValueExW(h, name.as_ptr() as u64, 0, 0, v.as_mut_ptr() as u64, addr_of(&mut size)) == 0).then(|| {
        v.truncate(size as usize);
        v
    })
}

/// Does `name` equal the ASCII `s`, case ignored?
fn named(name: &[u16], s: &str) -> bool {
    name.len() == s.len() && name.iter().zip(s.bytes()).all(|(&u, b)| u < 0x80 && (u as u8).eq_ignore_ascii_case(&b))
}

/// Append the certificates of the physical store `name` at `place`: true
/// if its key exists. An entry whose `Blob` is not a serialized element
/// with a certificate that parses is skipped.
fn read_physical(place: (u64, &str), name: &[u16], out: &mut Vec<Entry, ProcessHeap>) -> bool {
    let tail = "\\Certificates";
    let mut path: Units = Vec::new_in(ProcessHeap::new());
    if path.try_reserve_exact(place.1.len() + name.len() + tail.len() + 1).is_err() {
        return false;
    }
    path.extend(place.1.bytes().map(u16::from));
    path.extend_from_slice(name);
    path.extend(tail.bytes().map(u16::from));
    path.push(0);
    let Some(store) = reg_open(place.0, &path) else { return false };
    let mut i = 0u32;
    while out.len() < MAX_STORE_CERTS {
        let mut sub = [0u16; 256];
        let mut cch = sub.len() as u32;
        if k::RegEnumKeyExW(store.0, i, sub.as_mut_ptr() as u64, addr_of(&mut cch), 0, 0, 0, 0) != 0 {
            break;
        }
        i += 1;
        let Some(entry) = reg_open(store.0, &sub[..=(cch as usize).min(255)]) else { continue };
        let Some(blob) = reg_blob(entry.0) else { continue };
        let Some((cert, usage)) = certs::roots::store_element(&blob) else { continue };
        if Cert::parse(cert).is_err() {
            continue;
        }
        let made = copy_slice(cert).and_then(|cert| {
            let mut e = Entry::new(cert);
            if let Some(u) = usage {
                let u = copy_slice(u)?;
                e.props.try_reserve(1).ok()?;
                e.props.push((certs::roots::CERT_ENHKEY_USAGE_PROP_ID, u));
            }
            Some(e)
        });
        let Some(e) = made else { break };
        if out.try_reserve(1).is_err() {
            break;
        }
        out.push(e);
    }
    true
}

/// The certificates of system store `name` at `location` (D904, Learn's
/// "System Store Locations" tables): a current user's `Root` is its own
/// and the local machine's; its `Trust` and `CA` add the user's group
/// policy too; the local machine's `Root` adds `AuthRoot`, and its `Root`,
/// `Trust` and `CA` the machine's group policy and enterprise stores.
/// Every other store is its location's own (inferred: Learn lists only
/// these four). `Some(exists)`, `None` for an unsupported location.
pub(crate) fn system_store(location: u32, name: &[u16], out: &mut Vec<Entry, ProcessHeap>) -> Option<bool> {
    let shared = named(name, "Root") || named(name, "Trust") || named(name, "CA");
    let any = match location {
        CURRENT_USER => {
            let mut any = read_physical(CU_DEFAULT, name, out);
            if named(name, "Trust") || named(name, "CA") {
                any |= read_physical(CU_POLICY, name, out);
            }
            if shared {
                any |= system_store(LOCAL_MACHINE, name, out).unwrap_or(false);
            }
            any
        }
        LOCAL_MACHINE => {
            let mut any = read_physical(LM_DEFAULT, name, out);
            if named(name, "Root") {
                let auth: [u16; 8] = b"AuthRoot".map(u16::from);
                any |= read_physical(LM_DEFAULT, &auth, out);
            }
            if shared {
                any |= read_physical(LM_POLICY, name, out);
                any |= read_physical(LM_ENTERPRISE, name, out);
            }
            any
        }
        CURRENT_USER_GROUP_POLICY => read_physical(CU_POLICY, name, out),
        LOCAL_MACHINE_GROUP_POLICY => read_physical(LM_POLICY, name, out),
        LOCAL_MACHINE_ENTERPRISE => read_physical(LM_ENTERPRISE, name, out),
        // The services' and users' locations (`limit crypt32-stores`).
        _ => return None,
    };
    Some(any)
}

/// A NUL-terminated wide string at `p`, at most [`MAX_NAME`] units.
pub(crate) fn wide_name(p: u64) -> Option<Units> {
    let mut v: Units = Vec::new_in(ProcessHeap::new());
    v.try_reserve_exact(MAX_NAME).ok()?;
    for i in 0..=MAX_NAME {
        let u = GuestPtr::<u16>::new(p).add(i).read();
        if u == 0 {
            return Some(v);
        }
        if i == MAX_NAME {
            return None;
        }
        v.push(u);
    }
    None
}

/// An ANSI name at `p` in the ANSI code page, as units.
fn ansi_name(p: u64) -> Option<Units> {
    let n = ptr::strlen(p).min(MAX_NAME + 1);
    if n > MAX_NAME {
        return None;
    }
    let mut v: Units = Vec::new_in(ProcessHeap::new());
    v.try_reserve_exact(n).ok()?;
    v.resize(n, 0);
    if n != 0 {
        let got = k::MultiByteToWideChar(CP_ACP, 0, p, n as i32, v.as_mut_ptr() as u64, n as i32);
        v.truncate(got.max(0) as usize);
    }
    Some(v)
}

/// The ASCII provider name at `p` (case ignored) as a provider number:
/// `CERT_STORE_PROV_MEMORY`'s "Memory", `sz_CERT_STORE_PROV_SYSTEM`'s
/// "System" (the W form), "Collection" and (D1015) "PKCS7"; 0 for any
/// other.
fn provider_of_name(p: u64) -> u64 {
    let n = ptr::strlen(p).min(32);
    let mut b = [0u8; 32];
    ptr::read_bytes_into(GuestPtr::new(p), &mut b[..n]);
    let s = &b[..n];
    if s.eq_ignore_ascii_case(b"Memory") {
        CERT_STORE_PROV_MEMORY
    } else if s.eq_ignore_ascii_case(b"PKCS7") {
        CERT_STORE_PROV_PKCS7
    } else if s.eq_ignore_ascii_case(b"System") {
        CERT_STORE_PROV_SYSTEM_W
    } else if s.eq_ignore_ascii_case(b"Collection") {
        CERT_STORE_PROV_COLLECTION
    } else {
        0
    }
}

/// `HCERTSTORE CertOpenStore(LPCSTR lpszStoreProvider, DWORD
/// dwEncodingType, HCRYPTPROV_LEGACY hCryptProv, DWORD dwFlags, const void
/// *pvPara)` (D904): an empty memory or collection store (D910 adds to a
/// memory store, D954 siblings to a collection), or a system store read from the
/// prefix's registry, read only, or (D1015) a memory store of a PKCS #7
/// signed message's certificates. Another provider is
/// `ERROR_FILE_NOT_FOUND` (Learn: the provider is not found); deleting or
/// creating a store, and the services' and users' locations, are
/// `ERROR_NOT_SUPPORTED` (`limit crypt32-stores`).
#[unsafe(no_mangle)]
pub extern "system" fn CertOpenStore(provider: SPtr, encoding: u32, _prov: Ptr, flags: u32, para: Ptr) -> u64 {
    let provider = nt_types::wide_s(provider);
    let para = nt_types::wide(para);
    let id = if provider >> 16 == 0 { provider } else { provider_of_name(provider) };
    if flags & CERT_STORE_DELETE_FLAG != 0 {
        return fail(status::ERROR_NOT_SUPPORTED, 0);
    }
    let mut certs = Vec::new_in(ProcessHeap::new());
    let kind = match id {
        CERT_STORE_PROV_MEMORY | CERT_STORE_PROV_PKCS7 => Kind::Memory,
        CERT_STORE_PROV_COLLECTION => Kind::Collection,
        _ => Kind::System,
    };
    match id {
        CERT_STORE_PROV_MEMORY | CERT_STORE_PROV_COLLECTION => {}
        CERT_STORE_PROV_PKCS7 => match message::pkcs7_store_entries(encoding, para) {
            Ok(e) => certs = e,
            Err(e) => return fail(e, 0),
        },
        CERT_STORE_PROV_SYSTEM_A | CERT_STORE_PROV_SYSTEM_W => {
            if para == 0 {
                return fail(status::E_INVALIDARG, 0);
            }
            let name = if id == CERT_STORE_PROV_SYSTEM_W { wide_name(para) } else { ansi_name(para) };
            let Some(name) = name else { return fail(status::E_INVALIDARG, 0) };
            if name.is_empty() || name.contains(&u16::from(b'\\')) {
                // A service, user or computer prefix (`limit crypt32-stores`).
                return fail(status::E_INVALIDARG, 0);
            }
            if flags & CERT_STORE_CREATE_NEW_FLAG != 0 {
                return fail(status::ERROR_NOT_SUPPORTED, 0);
            }
            let location = (flags & LOCATION_MASK) >> LOCATION_SHIFT;
            match system_store(location, &name, &mut certs) {
                None if location == 0 => return fail(status::E_INVALIDARG, 0),
                None => return fail(status::ERROR_NOT_SUPPORTED, 0),
                Some(false) if flags & CERT_STORE_OPEN_EXISTING_FLAG != 0 => {
                    return fail(status::ERROR_FILE_NOT_FOUND, 0);
                }
                Some(_) => {}
            }
        }
        _ => return fail(status::ERROR_FILE_NOT_FOUND, 0),
    }
    let Some(h) = install(certs, kind) else { return fail(status::ERROR_NOT_ENOUGH_MEMORY, 0) };
    STORES.with(h, |s| s.readonly = flags & CERT_STORE_READONLY_FLAG != 0);
    h
}

/// `HCERTSTORE CertOpenSystemStoreW(HCRYPTPROV_LEGACY hProv, LPCWSTR
/// szSubsystemProtocol)`: the current user's system store of that name
/// (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn CertOpenSystemStoreW(prov: Ptr, name: Ptr) -> u64 {
    let prov = nt_types::wide(prov);
    let name = nt_types::wide(name);
    let flags = CERT_STORE_NO_CRYPT_RELEASE_FLAG | (CURRENT_USER << LOCATION_SHIFT);
    CertOpenStore(nt_types::narrow(CERT_STORE_PROV_SYSTEM_W), 0, nt_types::narrow(prov), flags, nt_types::narrow(name))
}

/// `HCERTSTORE CertOpenSystemStoreA(HCRYPTPROV_LEGACY hProv, LPCSTR
/// szSubsystemProtocol)`: the name in the ANSI code page.
#[unsafe(no_mangle)]
pub extern "system" fn CertOpenSystemStoreA(prov: Ptr, name: Ptr) -> u64 {
    let prov = nt_types::wide(prov);
    let name = nt_types::wide(name);
    let flags = CERT_STORE_NO_CRYPT_RELEASE_FLAG | (CURRENT_USER << LOCATION_SHIFT);
    CertOpenStore(nt_types::narrow(CERT_STORE_PROV_SYSTEM_A), 0, nt_types::narrow(prov), flags, nt_types::narrow(name))
}

/// `PCCERT_CONTEXT CertEnumCertificatesInStore(HCERTSTORE hCertStore,
/// PCCERT_CONTEXT pPrevCertContext)` (Learn): the next certificate's
/// context, `pPrevCertContext` freed; past the last NULL with
/// `CRYPT_E_NOT_FOUND`. A context of another store, or a store that is not
/// one, is `E_INVALIDARG` (inferred, as `CertFindCertificateInStore`).
#[unsafe(no_mangle)]
pub extern "system" fn CertEnumCertificatesInStore(store: Ptr, prev: Ptr) -> u64 {
    let store = nt_types::wide(store);
    let prev = nt_types::wide(prev);
    CertFindCertificateInStore(nt_types::narrow(store), 0, 0, CERT_FIND_ANY, 0, nt_types::narrow(prev))
}

/// `PCCERT_CONTEXT CertDuplicateCertificateContext(PCCERT_CONTEXT
/// pCertContext)` (Learn): the same context, one more reference to free.
#[unsafe(no_mangle)]
pub extern "system" fn CertDuplicateCertificateContext(ctx: Ptr) -> u64 {
    let ctx = nt_types::wide(ctx);
    if ctx == 0 {
        return 0;
    }
    let store = guest_common::field!(GuestPtr::<CertContext>::new(ctx), CertContext.h_cert_store).read();
    STORES.with(nt_types::wide(store), |s| {
        if let Some(i) = s.index_of(ctx) {
            s.refs[i] += 1;
        }
    });
    ctx
}

/// Property `id` of context `ctx`'s store entry, copied.
pub(crate) fn entry_prop(ctx: u64, id: u32) -> Option<Bytes> {
    let store = store_of(ctx);
    STORES.with(store, |s| s.index_of(ctx).and_then(|i| s.certs[i].prop(id).and_then(copy_slice))).flatten()
}

/// `BOOL CertGetEnhancedKeyUsage(PCCERT_CONTEXT pCertContext, DWORD
/// dwFlags, PCERT_ENHKEY_USAGE pUsage, DWORD *pcbUsage)` (D904, Learn): the
/// extension's purposes, the property's, or the ones on both; none with
/// `CRYPT_E_NOT_FOUND` as the last error when the certificate has neither
/// (good for all uses), with 0 when no use is left.
#[unsafe(no_mangle)]
pub extern "system" fn CertGetEnhancedKeyUsage(ctx: Ptr, flags: u32, out: Ptr, pcb: Ptr) -> i32 {
    let ctx = nt_types::wide(ctx);
    let out = nt_types::wide(out);
    let pcb = nt_types::wide(pcb);
    let Some(der) = context_cert(ctx) else { return fail(status::E_INVALIDARG, 0) };
    let Ok(cert) = Cert::parse(&der) else { return fail(status::CRYPT_E_ASN1_BADTAG, 0) };
    let prop = entry_prop(ctx, certs::roots::CERT_ENHKEY_USAGE_PROP_ID);
    let e = match certs::usage::enhanced(&cert, prop.as_deref(), flags) {
        Ok(e) => e,
        Err(err) => return fail(err, 0),
    };
    let size = layout::enhkey_usage_size(e.purposes());
    let Some(mut buf) = bytes(size) else { return fail(status::ERROR_NOT_ENOUGH_MEMORY, 0) };
    let r = give(out, pcb, size, |o| {
        layout::write_enhkey_usage(e.purposes(), o, &mut buf);
        ptr::write_bytes(GuestPtr::new(o), &buf);
    });
    if r != 0 {
        set_last_error(if e.all_uses() { status::CRYPT_E_NOT_FOUND } else { status::ERROR_SUCCESS });
    }
    r
}

/// `BOOL CertGetIntendedKeyUsage(DWORD dwCertEncodingType, PCERT_INFO
/// pCertInfo, BYTE *pbKeyUsage, DWORD cbKeyUsage)` (D904, Learn): the key
/// usage extension's bits, up to `cbKeyUsage` bytes and the rest zeroed;
/// without the extension the buffer zeroed, FALSE and last error 0.
/// `szOID_KEY_ATTRIBUTES` is not read (`limit crypt32-key-usage`).
#[unsafe(no_mangle)]
pub extern "system" fn CertGetIntendedKeyUsage(_encoding: u32, info: Ptr, out: Ptr, cb: u32) -> i32 {
    let info = nt_types::wide(info);
    let out = nt_types::wide(out);
    if info == 0 {
        return fail(status::E_INVALIDARG, 0);
    }
    let info = GuestPtr::<CertInfo>::new(info).read();
    let mut value = None;
    for i in 0..info.c_extension as u64 {
        let mut raw = [0u8; CertExtension::SIZE];
        ptr::read_bytes_into(
            GuestPtr::new(nt_types::wide(info.rg_extension + nt_types::narrow(i * CertExtension::SIZE as u64))),
            &mut raw,
        );
        let Some(x) = CertExtension::read_from(&raw) else { continue };
        if x.psz_obj_id == 0 {
            continue;
        }
        let n = ptr::strlen(nt_types::wide(x.psz_obj_id)).min(16);
        let mut oid = [0u8; 16];
        ptr::read_bytes_into(GuestPtr::new(nt_types::wide(x.psz_obj_id)), &mut oid[..n]);
        if &oid[..n] == certs::usage::KEY_USAGE_DOTTED {
            let len = x.value.cb_data as usize;
            if len > MAX_BLOB || (len != 0 && x.value.pb_data == 0) {
                return fail(status::E_INVALIDARG, 0);
            }
            value = copy_in(nt_types::wide(x.value.pb_data), len);
            break;
        }
    }
    let Some(mut buf) = bytes(cb as usize) else { return fail(status::ERROR_NOT_ENOUGH_MEMORY, 0) };
    let (bits, r) = match value.as_deref().map(certs::usage::key_usage_bits) {
        Some(Ok(b)) => (Some(b), 1),
        Some(Err(e)) => return fail(e, 0),
        None => (None, 0),
    };
    certs::usage::fill_intended(bits, &mut buf);
    if out != 0 && cb != 0 {
        ptr::write_bytes(GuestPtr::new(out), &buf);
    }
    if r == 0 {
        set_last_error(status::ERROR_SUCCESS);
    }
    r
}

/// `PCERT_EXTENSION CertFindExtension(LPCSTR pszObjId, DWORD cExtensions,
/// CERT_EXTENSION rgExtensions[])` (Learn, D1027): the first extension of
/// the array whose OID string is `pszObjId`, else NULL. The last error is
/// left as it was (inferred: Learn names no error), and a NULL `pszObjId`
/// or entry OID matches nothing (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn CertFindExtension(oid: Ptr, count: u32, rg: Ptr) -> u64 {
    let oid = nt_types::wide(oid);
    let rg = nt_types::wide(rg);
    const MAX_OID: usize = 128;
    if oid == 0 || rg == 0 {
        return 0;
    }
    let n = ptr::strlen(oid);
    if n > MAX_OID {
        return 0;
    }
    let mut want = [0u8; MAX_OID];
    ptr::read_bytes_into(GuestPtr::new(oid), &mut want[..n]);
    for i in 0..u64::from(count) {
        let at = rg + i * CertExtension::SIZE as u64;
        let Some(x) = chain::read_struct::<CertExtension>(at) else { continue };
        if x.psz_obj_id == 0 || ptr::strlen(nt_types::wide(x.psz_obj_id)) != n {
            continue;
        }
        let mut got = [0u8; MAX_OID];
        ptr::read_bytes_into(GuestPtr::new(nt_types::wide(x.psz_obj_id)), &mut got[..n]);
        if got[..n] == want[..n] {
            return at;
        }
    }
    0
}
