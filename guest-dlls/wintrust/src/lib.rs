//! Our wintrust.dll (M9 Task 46 step 3, D739 §4): `WinVerifyTrust` with
//! `WINTRUST_ACTION_GENERIC_VERIFY_V2` on a file. The verdict is
//! `crates/certs`' (`certs::trust`): the PE digest, the signer, the
//! timestamp and the chain, offline. The trusted roots are the pinned ones,
//! the machine's root store (D739 §5) and its `AuthRoot` store, the host's
//! CA bundle that `minwine run` puts there (D863), read from the registry at
//! each call. Hashes and signatures go through bcrypt.dll ([`Bcrypt`]).

#![no_std]
#![allow(non_snake_case)]

use nt_types::Ptr;
use nt_types::SPtr;
extern crate alloc;

mod imports;

use alloc::vec::Vec;

use certs::layout::{
    CertChainParaHead, CryptProviderCert, CryptProviderData, CryptProviderSgnr, ProviderCert, ProviderView,
};
use certs::pe::Image;
use certs::roots::{Anchor, pinned};
use certs::status;
use certs::trust::{Policy, Strong, Verdict, secondary_count, store_anchor, verify_file};
use guest_common::field;
use guest_common::handles::Table;
use guest_common::ptr::{self, GuestPtr, addr_of, set_last_error};
use nt_types::abi::{
    BuffPtr, CertStrongSignPara, CryptBlob, KeyBasicInformation, KeyValuePartialInformation, ObjectAttributes, Plain,
    UnicodeString, WintrustData, WintrustFileInfo, WintrustSignatureSettings,
};

use imports::{self as k, HeapBlock, ProcessHeap};

#[cfg(windows)]
core::arch::global_asm!(include_str!(concat!(env!("OUT_DIR"), "/forwarders.s")));

guest_common::dll_entry!();

guest_common::explicit_allocators_only!();

/// `WINTRUST_ACTION_GENERIC_VERIFY_V2`, `{00AAC56B-CD44-11d0-8CC2-00C04FC295EE}`.
const GENERIC_VERIFY_V2: [u8; 16] =
    [0x6B, 0xC5, 0xAA, 0x00, 0x44, 0xCD, 0xD0, 0x11, 0x8C, 0xC2, 0x00, 0xC0, 0x4F, 0xC2, 0x95, 0xEE];
const WTD_CHOICE_FILE: u32 = 1;
const WTD_STATEACTION_IGNORE: u32 = 0;
const WTD_STATEACTION_VERIFY: u32 = 1;
const WTD_STATEACTION_CLOSE: u32 = 2;
const WTD_STATEACTION_AUTO_CACHE_FLUSH: u32 = 4;
/// `WINTRUST_DATA` up to `dwUIContext` (before `pSignatureSettings`).
const WINTRUST_DATA_MIN: u32 = core::mem::offset_of!(WintrustData, p_signature_settings) as u32;
const GENERIC_READ: u32 = 0x8000_0000;
const FILE_SHARE_READ: u32 = 1;
const OPEN_EXISTING: u32 = 3;
const INVALID_HANDLE_VALUE: u64 = u64::MAX;
/// The largest file read (`limit wintrust-file-size`).
const MAX_FILE: u64 = 1 << 30;
const OBJ_CASE_INSENSITIVE: u32 = 0x40;
const KEY_READ: u32 = 0x2_0019;
const KEY_BASIC_INFORMATION: u32 = 0;
const KEY_VALUE_PARTIAL_INFORMATION: u32 = 2;
const STATUS_BUFFER_OVERFLOW: u32 = 0x8000_0005;
const STATUS_BUFFER_TOO_SMALL: u32 = 0xC000_0023;
/// Entries read from each store, and the largest `Blob` taken.
const MAX_ROOTS: u32 = 1024;
const MAX_BLOB: usize = 1 << 16;

type Bytes = Vec<u8, ProcessHeap>;

fn bytes(n: usize) -> Option<Bytes> {
    let mut v = Vec::new_in(ProcessHeap::new());
    v.try_reserve_exact(n).ok()?;
    v.resize(n, 0);
    Some(v)
}

const fn wide<const N: usize>(s: &str) -> [u16; N] {
    let b = s.as_bytes();
    assert!(b.len() == N);
    let mut out = [0u16; N];
    let mut i = 0;
    while i < N {
        out[i] = b[i] as u16;
        i += 1;
    }
    out
}

static ROOT_STORE: [u16; 73] = wide(r"\Registry\Machine\SOFTWARE\Microsoft\SystemCertificates\ROOT\Certificates");
static AUTH_ROOT_STORE: [u16; 77] =
    wide(r"\Registry\Machine\SOFTWARE\Microsoft\SystemCertificates\AuthRoot\Certificates");
static BLOB: [u16; 4] = wide("Blob");

/// bcrypt.dll's exports for `certs::bcrypt`.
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
    fn verify(key: u64, pkcs1: Option<&[u16]>, digest: &[u8], signature: &[u8]) -> bool {
        // `BCRYPT_PKCS1_PADDING_INFO { LPCWSTR pszAlgId }` and
        // `BCRYPT_PAD_PKCS1`.
        let mut info = pkcs1.map_or(0, |n| n.as_ptr() as u64);
        let (padding, flags) = if pkcs1.is_some() { (addr_of(&mut info), 2) } else { (0, 0) };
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

/// An open key, closed when dropped.
struct Key(u64);

impl Drop for Key {
    fn drop(&mut self) {
        k::NtClose(self.0);
    }
}

fn open_key(root: u64, name: &[u16]) -> Option<Key> {
    let mut us = UnicodeString::counted(BuffPtr::of(name), name.len());
    let mut oa = ObjectAttributes::new(addr_of(&mut us), OBJ_CASE_INSENSITIVE);
    oa.root_directory = nt_types::narrow(root);
    let mut h = 0u64;
    (k::NtOpenKey(addr_of(&mut h), KEY_READ, addr_of(&mut oa)) == 0).then_some(Key(h))
}

/// A registry query into a buffer that grows to the size asked for.
fn query(mut call: impl FnMut(&mut Bytes, &mut u32) -> u32) -> Option<Bytes> {
    let mut buf = bytes(512)?;
    loop {
        let mut got = 0u32;
        match call(&mut buf, &mut got) {
            0 => return Some(buf),
            STATUS_BUFFER_OVERFLOW | STATUS_BUFFER_TOO_SMALL
                if (got as usize) > buf.len() && (got as usize) <= MAX_BLOB + 64 =>
            {
                buf = bytes(got as usize)?;
            }
            _ => return None,
        }
    }
}

/// The `Blob` values of the machine's root stores: `ROOT` (D739 §5) and
/// `AuthRoot` (D863).
fn machine_roots() -> Vec<Bytes, ProcessHeap> {
    let mut out = Vec::new_in(ProcessHeap::new());
    store_blobs(&ROOT_STORE, &mut out);
    store_blobs(&AUTH_ROOT_STORE, &mut out);
    out
}

/// Append the `Blob` values of the store at `path`.
fn store_blobs(path: &[u16], out: &mut Vec<Bytes, ProcessHeap>) {
    let Some(store) = open_key(0, path) else { return };
    for i in 0..MAX_ROOTS {
        let Some(info) = query(|b, got| {
            k::NtEnumerateKey(store.0, i, KEY_BASIC_INFORMATION, b.as_mut_ptr() as u64, b.len() as u32, addr_of(got))
        }) else {
            break;
        };
        let Some(head) = KeyBasicInformation::read_from(&info) else { break };
        let at = KeyBasicInformation::SIZE;
        let Some(raw) = info.get(at..at + head.name_length as usize) else { break };
        let mut name: Vec<u16, ProcessHeap> = Vec::new_in(ProcessHeap::new());
        if name.try_reserve_exact(raw.len() / 2).is_err() {
            break;
        }
        name.extend(raw.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)));
        let Some(entry) = open_key(store.0, &name) else { continue };
        let mut us = UnicodeString::counted(BuffPtr::of(&BLOB), BLOB.len());
        let Some(v) = query(|b, got| {
            k::NtQueryValueKey(
                entry.0,
                addr_of(&mut us),
                KEY_VALUE_PARTIAL_INFORMATION,
                b.as_mut_ptr() as u64,
                b.len() as u32,
                addr_of(got),
            )
        }) else {
            continue;
        };
        let Some(p) = KeyValuePartialInformation::read_from(&v) else { continue };
        let at = KeyValuePartialInformation::SIZE;
        let Some(data) = v.get(at..at + p.data_length as usize) else { continue };
        let Some(mut blob) = bytes(data.len()) else { break };
        blob.copy_from_slice(data);
        if out.try_reserve(1).is_err() {
            break;
        }
        out.push(blob);
    }
}

/// What `WTD_STATEACTION_VERIFY` hands back (D954): the
/// `CRYPT_PROVIDER_DATA` block, whose address is the state handle (as
/// Windows' `hWVTStateData` is, inferred), and what it holds a reference
/// to: the signer's certificate contexts, the message's store and the
/// message, and the signer's chain context (D1000). `WTD_STATEACTION_CLOSE`
/// frees them.
struct WvtState {
    block: HeapBlock,
    contexts: Vec<u64, ProcessHeap>,
    store: u64,
    msg: u64,
    chain: u64,
}

impl guest_common::handles::Owner for WvtState {
    fn handle(&self) -> u64 {
        self.block.addr()
    }
}

impl Drop for WvtState {
    fn drop(&mut self) {
        if self.chain != 0 {
            k::CertFreeCertificateChain(self.chain);
        }
        for &c in &self.contexts {
            k::CertFreeCertificateContext(c);
        }
        if self.store != 0 {
            k::CertCloseStore(self.store, 0);
        }
        if self.msg != 0 {
            k::CryptMsgClose(self.msg);
        }
    }
}

static STATES: Table<WvtState, 64> = Table::new();

const CERT_QUERY_OBJECT_FILE: u32 = 1;
const CERT_QUERY_CONTENT_FLAG_PKCS7_SIGNED_EMBED: u32 = 1 << 10;
const CERT_QUERY_FORMAT_FLAG_BINARY: u32 = 1 << 1;
const CERT_STORE_CERTIFICATE_CONTEXT: u32 = 1;
const CERT_STORE_PROV_PKCS7: u64 = 5;

/// The `CRYPT_PROVIDER_CERT` members of each chain element (D954, all
/// inferred: Learn names the members, not when each is set). A context is
/// a copy of the certificate (`CertCreateContext`); its confidence bits
/// are what the chain shows: a good signature, a valid time, a validity
/// within the issuer's, an authority key identifier that matches.
fn provider_certs(
    chain: &certs::chain::Built<'_>,
    contexts: &mut Vec<u64, ProcessHeap>,
) -> Option<Vec<ProviderCert, ProcessHeap>> {
    use certs::chain::{error, info};
    use certs::layout::confidence;
    let els = chain.elements();
    let mut out = Vec::new_in(ProcessHeap::new());
    out.try_reserve_exact(els.len()).ok()?;
    contexts.try_reserve(els.len()).ok()?;
    for (i, e) in els.iter().enumerate() {
        let raw = e.cert.raw;
        let ctx = k::CertCreateContext(
            CERT_STORE_CERTIFICATE_CONTEXT,
            certs::layout::ENCODING,
            raw.as_ptr() as u64,
            raw.len() as u32,
            0,
            0,
        );
        if ctx == 0 {
            return None;
        }
        contexts.push(ctx);
        let nests = match els.get(i + 1) {
            Some(up) => up.cert.not_before <= e.cert.not_before && e.cert.not_after <= up.cert.not_after,
            None => true,
        };
        let mut c = 0;
        if e.error & error::NOT_SIGNATURE_VALID == 0 {
            c |= confidence::SIG;
        }
        if e.error & error::NOT_TIME_VALID == 0 {
            c |= confidence::TIME;
        }
        if nests {
            c |= confidence::TIMENEST;
        }
        if e.info & info::HAS_KEY_MATCH_ISSUER != 0 {
            c |= confidence::AUTHIDEXT;
        }
        let err = if e.error & error::NOT_SIGNATURE_VALID != 0 {
            status::TRUST_E_CERT_SIGNATURE
        } else if e.error & error::UNTRUSTED_ROOT != 0 {
            status::CERT_E_UNTRUSTEDROOT
        } else if e.error & error::NOT_TIME_VALID != 0 {
            status::CERT_E_EXPIRED
        } else {
            0
        };
        let last = i + 1 == els.len();
        out.push(ProviderCert {
            ctx,
            trusted_root: last && chain.anchor.is_some(),
            self_signed: e.info & info::IS_SELF_SIGNED != 0,
            confidence: c,
            error: err,
        });
    }
    Some(out)
}

/// The state of a `WTD_STATEACTION_VERIFY` call on the file at `path`
/// (its bytes `file`, `None` if it could not be read), `data` the
/// caller's `WINTRUST_DATA`: its handle, 0 without memory.
#[allow(clippy::too_many_arguments)]
fn make_state<'a>(
    cng: &mut certs::bcrypt::Cng<Bcrypt>,
    path: u64,
    file: Option<&'a [u8]>,
    anchors: &[Anchor<'a>],
    policy: &Policy,
    data: u64,
    prov_flags: u32,
    verdict: Verdict,
) -> u64 {
    let provider =
        file.and_then(|f| Image::parse(f).ok()).and_then(|image| certs::trust::provider(cng, &image, anchors, policy));
    let mut contexts: Vec<u64, ProcessHeap> = Vec::new_in(ProcessHeap::new());
    let (mut store, mut msg) = (0u64, 0u64);
    if let Some(p) = provider.as_ref().filter(|_| policy.index != 0) {
        (store, msg) = nested_handles(p.sd.raw);
    } else if provider.is_some() {
        k::CryptQueryObject(
            CERT_QUERY_OBJECT_FILE,
            path,
            CERT_QUERY_CONTENT_FLAG_PKCS7_SIGNED_EMBED,
            CERT_QUERY_FORMAT_FLAG_BINARY,
            0,
            0,
            0,
            0,
            addr_of(&mut store),
            addr_of(&mut msg),
            0,
        );
    }
    let certs_of = provider.as_ref().map(|p| provider_certs(&p.chain, &mut contexts));
    let stamp = provider.as_ref().and_then(|p| p.stamp.as_ref());
    let stamp_certs = stamp.and_then(|t| provider_certs(&t.chain, &mut contexts));
    let mut ft = 0u64;
    k::GetSystemTimeAsFileTime(addr_of(&mut ft));
    let empty: [ProviderCert; 0] = [];
    let list = match &certs_of {
        Some(Some(l)) => l.as_slice(),
        _ => &empty,
    };
    let chain = signer_chain(list, store, provider.as_ref().map(|p| certs::asn1::filetime(p.time)), policy);
    let signer_error = if verdict.result == status::ERROR_SUCCESS { 0 } else { verdict.result };
    let view = ProviderView {
        wintrust_data: data,
        action: GENERIC_VERIFY_V2,
        prov_flags,
        final_error: verdict.result,
        system_time: ft,
        store,
        msg,
        signer: provider.as_ref().map(|p| (&p.signer, signer_error, certs::asn1::filetime(p.time))),
        certs: list,
        chain_context: chain,
        stamp: stamp.map(|t| {
            let l = stamp_certs.as_ref().map_or(&empty[..], |l| l.as_slice());
            (&t.signer, certs::asn1::filetime(t.time), l)
        }),
    };
    let size = certs::layout::provider_data_size(&view);
    let made = bytes(size).and_then(|mut buf| {
        let block = HeapBlock::new(size as u64)?;
        certs::layout::write_provider_data(&view, block.addr(), &mut buf);
        ptr::write_bytes(GuestPtr::new(block.addr()), &buf);
        Some(block)
    });
    let state = made.map(|block| WvtState { block, contexts, store, msg, chain });
    match state {
        Some(s) => STATES.insert(s).unwrap_or(0),
        None => {
            if chain != 0 {
                k::CertFreeCertificateChain(chain);
            }
            0
        }
    }
}

/// The store and message of a secondary signature's `ContentInfo` `raw`
/// (D1015): crypt32's `CERT_STORE_PROV_PKCS7` store of it and the message
/// `CryptMsgOpenToDecode` and `CryptMsgUpdate` decode from it, each 0 if
/// crypt32 refuses it. That Windows' provider data holds the verified
/// signature's message is inferred.
fn nested_handles(raw: &[u8]) -> (u64, u64) {
    let mut blob = CryptBlob { cb_data: raw.len() as u32, pb_data: nt_types::narrow(raw.as_ptr() as u64) };
    let store = k::CertOpenStore(CERT_STORE_PROV_PKCS7, certs::layout::ENCODING, 0, 0, addr_of(&mut blob));
    let mut msg = k::CryptMsgOpenToDecode(certs::layout::ENCODING, 0, 0, 0, 0, 0);
    if msg != 0 && k::CryptMsgUpdate(msg, raw.as_ptr() as u64, raw.len() as u32, 1) == 0 {
        k::CryptMsgClose(msg);
        msg = 0;
    }
    (store, msg)
}

/// `szOID_PKIX_KP_CODE_SIGNING`, NUL-terminated.
const CODE_SIGNING_OID: &[u8] = b"1.3.6.1.5.5.7.3.3\0";

/// The signer's `pChainContext` (D1000, inferred): crypt32's chain for the
/// signer's certificate (`certs[0]`) at the signer's verification time
/// `time`, searching the message's store, for code signing unless the
/// policy drops the usage; 0 without a signer or when crypt32 fails.
fn signer_chain(certs: &[ProviderCert], store: u64, time: Option<u64>, policy: &Policy) -> u64 {
    let (Some(leaf), Some(mut ft)) = (certs.first(), time) else { return 0 };
    let oid_list = [CODE_SIGNING_OID.as_ptr() as u64];
    let mut para = CertChainParaHead { cb_size: CertChainParaHead::SIZE as u32, ..CertChainParaHead::default() };
    if !policy.no_usage {
        para.c_usage_identifier = 1;
        para.rgpsz_usage_identifier = nt_types::narrow(oid_list.as_ptr() as u64);
    }
    let mut out = 0u64;
    let ok =
        k::CertGetCertificateChain(0, leaf.ctx, addr_of(&mut ft), store, addr_of(&mut para), 0, 0, addr_of(&mut out));
    if ok == 0 { 0 } else { out }
}

const WSS_VERIFY_SPECIFIC: u32 = 0x1;
const WSS_GET_SECONDARY_SIG_COUNT: u32 = 0x2;
const WSS_VERIFY_SEALING: u32 = 0x4;
const CERT_STRONG_SIGN_SERIALIZED_INFO_CHOICE: u32 = 1;
const CERT_STRONG_SIGN_OID_INFO_CHOICE: u32 = 2;
/// The longest OID `pszOID` is read for; the two Learn names are 22 bytes.
const MAX_OID: u64 = 64;

/// What `WINTRUST_DATA.pSignatureSettings` asks (D1015).
#[derive(Clone, Copy)]
struct Settings {
    /// The `WINTRUST_SIGNATURE_SETTINGS` address.
    at: u64,
    flags: u32,
    /// The signature verified: `dwIndex` with `WSS_VERIFY_SPECIFIC`, else 0.
    index: u32,
    strong: Option<Strong>,
}

/// `WINTRUST_DATA` `d`'s signature settings: `None` when its `cbStruct`
/// stops before `pSignatureSettings` or that is NULL (Learn: the member is
/// optional). A short structure or crypto policy, an unknown policy choice
/// or OID: `E_INVALIDARG` (inferred). Sealing and a serialized policy are
/// not supported (limits `wintrust-sealing`, `wintrust-strong-sign`).
fn signature_settings(d: GuestPtr<WintrustData>) -> Result<Option<Settings>, u32> {
    if (field!(d, WintrustData.cb_struct).read() as usize) < WintrustData::SIZE {
        return Ok(None);
    }
    let at = field!(d, WintrustData.p_signature_settings).read();
    if at == 0 {
        return Ok(None);
    }
    let s = GuestPtr::<WintrustSignatureSettings>::new(nt_types::wide(at));
    if (field!(s, WintrustSignatureSettings.cb_struct).read() as usize) < WintrustSignatureSettings::SIZE {
        return Err(status::E_INVALIDARG);
    }
    let flags = field!(s, WintrustSignatureSettings.dw_flags).read();
    if flags & WSS_VERIFY_SEALING != 0 {
        return Err(status::HRESULT_NOT_SUPPORTED);
    }
    let index = if flags & WSS_VERIFY_SPECIFIC != 0 { field!(s, WintrustSignatureSettings.dw_index).read() } else { 0 };
    let policy = GuestPtr::<CertStrongSignPara>::new(nt_types::wide(
        field!(s, WintrustSignatureSettings.p_crypto_policy).read(),
    ));
    let strong = if policy.is_null() {
        None
    } else {
        if (field!(policy, CertStrongSignPara.cb_size).read() as usize) < CertStrongSignPara::SIZE {
            return Err(status::E_INVALIDARG);
        }
        let choice = field!(policy, CertStrongSignPara.p_choice).read();
        match field!(policy, CertStrongSignPara.dw_info_choice).read() {
            CERT_STRONG_SIGN_OID_INFO_CHOICE if choice != 0 => {
                let mut oid = [0u8; MAX_OID as usize];
                let text = GuestPtr::<u8>::new(nt_types::wide(choice));
                let len = (0..MAX_OID as usize).find(|&i| text.add(i).read() == 0).ok_or(status::E_INVALIDARG)?;
                ptr::read_bytes_into(text, &mut oid[..len]);
                Some(Strong::of_oid(&oid[..len]).ok_or(status::E_INVALIDARG)?)
            }
            CERT_STRONG_SIGN_SERIALIZED_INFO_CHOICE => return Err(status::HRESULT_NOT_SUPPORTED),
            _ => return Err(status::E_INVALIDARG),
        }
    };
    Ok(Some(Settings { at: nt_types::wide(at), flags, index, strong }))
}

/// The verdict for the file at `path`, signature `settings`; with `keep`
/// (the caller's `WINTRUST_DATA`), also the state `WTD_STATEACTION_VERIFY`
/// hands back; and the file's number of secondary signatures (D1015).
fn verify_path(path: u64, prov_flags: u32, keep: Option<u64>, settings: Option<Settings>) -> (Verdict, u64, u32) {
    let file = read_file(path);
    let blobs = machine_roots();
    let mut anchors: Vec<Anchor<'_>, ProcessHeap> = Vec::new_in(ProcessHeap::new());
    let extra = blobs.iter().filter_map(|b| store_anchor(b.as_slice()));
    if anchors.try_reserve(certs::roots::PINNED.len() + blobs.len()).is_err() {
        return (Verdict::of(status::ERROR_NOT_ENOUGH_MEMORY), 0, 0);
    }
    // One at a time: a pinned root's `'static` borrow shortens to the
    // blobs' on push (`extend` would need the types equal).
    for a in pinned() {
        anchors.push(a);
    }
    anchors.extend(extra);
    let mut ft = 0u64;
    k::GetSystemTimeAsFileTime(addr_of(&mut ft));
    let mut policy = Policy::of_flags(prov_flags, certs::asn1::unix_of_filetime(ft));
    if let Some(s) = settings {
        policy.index = s.index;
        policy.strong = s.strong;
    }
    let mut cng = certs::bcrypt::Cng::<Bcrypt>::new();
    let verdict = match &file {
        Ok(f) => verify_file(&mut cng, f, &anchors, &policy),
        Err(e) => Verdict::no_signature(*e),
    };
    let state = match keep {
        Some(d) => make_state(&mut cng, path, file.as_deref().ok(), &anchors, &policy, d, prov_flags, verdict),
        None => 0,
    };
    let count = file.as_deref().map_or(0, secondary_count);
    (verdict, state, count)
}

fn done(v: Verdict) -> i32 {
    set_last_error(v.last_error);
    v.result as i32
}

/// `LONG WinVerifyTrust(HWND hwnd, GUID *pgActionID, LPVOID pWVTData)`
/// (D739 §4).
#[unsafe(no_mangle)]
pub extern "system" fn WinVerifyTrust(_hwnd: SPtr, action: Ptr, data: Ptr) -> i32 {
    let action = nt_types::wide(action);
    let data = nt_types::wide(data);
    if action == 0 {
        return done(Verdict::of(status::TRUST_E_PROVIDER_UNKNOWN));
    }
    let mut guid = [0u8; 16];
    ptr::read_bytes_into(GuestPtr::new(action), &mut guid);
    if guid != GENERIC_VERIFY_V2 {
        return done(Verdict::of(status::TRUST_E_PROVIDER_UNKNOWN));
    }
    if data == 0 {
        return done(Verdict::of(status::E_INVALIDARG));
    }
    let d = GuestPtr::<WintrustData>::new(data);
    if field!(d, WintrustData.cb_struct).read() < WINTRUST_DATA_MIN {
        return done(Verdict::of(status::E_INVALIDARG));
    }
    let state = field!(d, WintrustData.h_wvt_state_data);
    match field!(d, WintrustData.dw_state_action).read() {
        WTD_STATEACTION_CLOSE => {
            drop(STATES.remove(nt_types::wide(state.read())));
            state.write(0);
            return done(Verdict::of(status::ERROR_SUCCESS));
        }
        WTD_STATEACTION_IGNORE | WTD_STATEACTION_VERIFY => {}
        a if a <= WTD_STATEACTION_AUTO_CACHE_FLUSH => return done(Verdict::of(status::HRESULT_NOT_SUPPORTED)),
        _ => return done(Verdict::of(status::E_INVALIDARG)),
    }
    let keep = (field!(d, WintrustData.dw_state_action).read() == WTD_STATEACTION_VERIFY).then_some(data);
    let settings = match signature_settings(d) {
        Ok(s) => s,
        Err(e) => return done(Verdict::of(e)),
    };
    let (verdict, made, count) = if field!(d, WintrustData.dw_union_choice).read() != WTD_CHOICE_FILE {
        (Verdict::of(status::HRESULT_NOT_SUPPORTED), 0, 0)
    } else {
        let f = GuestPtr::<WintrustFileInfo>::new(nt_types::wide(field!(d, WintrustData.p_choice).read()));
        if f.is_null()
            || (field!(f, WintrustFileInfo.cb_struct).read() as usize) < WintrustFileInfo::SIZE
            || field!(f, WintrustFileInfo.pcwsz_file_path).read() == 0
        {
            (Verdict::of(status::E_INVALIDARG), 0, 0)
        } else {
            verify_path(
                nt_types::wide(field!(f, WintrustFileInfo.pcwsz_file_path).read()),
                field!(d, WintrustData.dw_prov_flags).read(),
                keep,
                settings,
            )
        }
    };
    if keep.is_some() {
        state.write(nt_types::narrow(made));
    }
    // The settings' outputs (D1015): the count when asked, and the index
    // verified (both written whatever the verdict: inferred).
    if let Some(s) = settings {
        let out = GuestPtr::<WintrustSignatureSettings>::new(s.at);
        if s.flags & WSS_GET_SECONDARY_SIG_COUNT != 0 {
            field!(out, WintrustSignatureSettings.c_secondary_sigs).write(count);
        }
        field!(out, WintrustSignatureSettings.dw_verified_sig_index).write(s.index);
    }
    done(verdict)
}

/// `CRYPT_PROVIDER_DATA *WTHelperProvDataFromStateData(HANDLE hStateData)`
/// (Learn, D954): the state handle is the provider data's address, so it
/// is returned as it is (inferred: Windows' handle is that pointer).
#[unsafe(no_mangle)]
pub extern "system" fn WTHelperProvDataFromStateData(state: Ptr) -> u64 {
    nt_types::wide(state)
}

/// `CRYPT_PROVIDER_SGNR *WTHelperGetProvSignerFromChain(CRYPT_PROVIDER_DATA
/// *pProvData, DWORD idxSigner, BOOL fCounterSigner, DWORD
/// idxCounterSigner)` (Learn, D954): signer `idxSigner`, or its countersigner
/// `idxCounterSigner`; NULL past the end or for a NULL `pProvData`. It reads
/// the caller's structure, whoever made it.
#[unsafe(no_mangle)]
pub extern "system" fn WTHelperGetProvSignerFromChain(data: Ptr, signer: u32, counter: i32, counter_index: u32) -> u64 {
    let data = nt_types::wide(data);
    if data == 0 {
        return 0;
    }
    let d = GuestPtr::<CryptProviderData>::new(data);
    let (n, arr) = (field!(d, CryptProviderData.cs_signers).read(), field!(d, CryptProviderData.pas_signers).read());
    if signer >= n || arr == 0 {
        return 0;
    }
    let s = arr + nt_types::narrow(u64::from(signer) * CryptProviderSgnr::SIZE as u64);
    if counter == 0 {
        return nt_types::wide(s);
    }
    let g = GuestPtr::<CryptProviderSgnr>::new(nt_types::wide(s));
    let (n, arr) = (
        field!(g, CryptProviderSgnr.cs_counter_signers).read(),
        field!(g, CryptProviderSgnr.pas_counter_signers).read(),
    );
    if counter_index >= n || arr == 0 {
        return 0;
    }
    nt_types::wide(arr + nt_types::narrow(u64::from(counter_index) * CryptProviderSgnr::SIZE as u64))
}

/// `CRYPT_PROVIDER_CERT *WTHelperGetProvCertFromChain(CRYPT_PROVIDER_SGNR
/// *pSgnr, DWORD idxCert)` (Learn, D954): certificate `idxCert` of the
/// signer's chain (0 the signer's own), NULL past the end or for a NULL
/// `pSgnr`.
#[unsafe(no_mangle)]
pub extern "system" fn WTHelperGetProvCertFromChain(sgnr: Ptr, index: u32) -> u64 {
    let sgnr = nt_types::wide(sgnr);
    if sgnr == 0 {
        return 0;
    }
    let g = GuestPtr::<CryptProviderSgnr>::new(sgnr);
    let (n, arr) =
        (field!(g, CryptProviderSgnr.cs_cert_chain).read(), field!(g, CryptProviderSgnr.pas_cert_chain).read());
    if index >= n || arr == 0 {
        return 0;
    }
    nt_types::wide(arr + nt_types::narrow(u64::from(index) * CryptProviderCert::SIZE as u64))
}
