//! Our wintrust.dll (M9 Task 46 step 3, D739 §4): `WinVerifyTrust` with
//! `WINTRUST_ACTION_GENERIC_VERIFY_V2` on a file. The verdict is
//! `crates/certs`' (`certs::trust`): the PE digest, the signer, the
//! timestamp and the chain, offline. The trusted roots are the pinned ones,
//! the machine's root store (D739 §5) and its `AuthRoot` store, the host's
//! CA bundle that `minwine run` puts there (D863), read from the registry at
//! each call. Hashes and signatures go through bcrypt.dll ([`Bcrypt`]).

#![no_std]
#![allow(non_snake_case)]

extern crate alloc;

mod imports;

use alloc::boxed::Box;
use alloc::vec::Vec;

use certs::roots::{Anchor, pinned};
use certs::status;
use certs::trust::{Policy, Verdict, store_anchor, verify_file};
use guest_common::field;
use guest_common::handles::Table;
use guest_common::ptr::{self, GuestPtr, addr_of, set_last_error};
use nt_types::abi::{
    BuffPtr, KeyBasicInformation, KeyValuePartialInformation, ObjectAttributes, Plain, UnicodeString, WintrustData,
    WintrustFileInfo,
};

use imports::{self as k, ProcessHeap};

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
const WINTRUST_DATA_MIN: u32 = 80;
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
    oa.root_directory = root;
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

/// What `WTD_STATEACTION_VERIFY` hands back: the verdict it reached.
struct WvtState {
    _result: u32,
}

static STATES: Table<Box<WvtState, ProcessHeap>, 64> = Table::new();

/// The verdict for the file at `path`.
fn verify_path(path: u64, prov_flags: u32) -> Verdict {
    let file = match read_file(path) {
        Ok(f) => f,
        Err(e) => return Verdict::no_signature(e),
    };
    let blobs = machine_roots();
    let mut anchors: Vec<Anchor<'_>, ProcessHeap> = Vec::new_in(ProcessHeap::new());
    let extra = blobs.iter().filter_map(|b| store_anchor(b.as_slice()));
    if anchors.try_reserve(certs::roots::PINNED.len() + blobs.len()).is_err() {
        return Verdict::of(status::ERROR_NOT_ENOUGH_MEMORY);
    }
    // One at a time: a pinned root's `'static` borrow shortens to the
    // blobs' on push (`extend` would need the types equal).
    for a in pinned() {
        anchors.push(a);
    }
    anchors.extend(extra);
    let mut ft = 0u64;
    k::GetSystemTimeAsFileTime(addr_of(&mut ft));
    let policy = Policy::of_flags(prov_flags, certs::asn1::unix_of_filetime(ft));
    let mut cng = certs::bcrypt::Cng::<Bcrypt>::new();
    verify_file(&mut cng, &file, &anchors, &policy)
}

fn done(v: Verdict) -> i32 {
    set_last_error(v.last_error);
    v.result as i32
}

/// `LONG WinVerifyTrust(HWND hwnd, GUID *pgActionID, LPVOID pWVTData)`
/// (D739 §4).
#[unsafe(no_mangle)]
pub extern "system" fn WinVerifyTrust(_hwnd: u64, action: u64, data: u64) -> i32 {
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
            drop(STATES.remove(state.read()));
            state.write(0);
            return done(Verdict::of(status::ERROR_SUCCESS));
        }
        WTD_STATEACTION_IGNORE | WTD_STATEACTION_VERIFY => {}
        a if a <= WTD_STATEACTION_AUTO_CACHE_FLUSH => return done(Verdict::of(status::HRESULT_NOT_SUPPORTED)),
        _ => return done(Verdict::of(status::E_INVALIDARG)),
    }
    let verdict = if field!(d, WintrustData.dw_union_choice).read() != WTD_CHOICE_FILE {
        Verdict::of(status::HRESULT_NOT_SUPPORTED)
    } else {
        let f = GuestPtr::<WintrustFileInfo>::new(field!(d, WintrustData.p_choice).read());
        if f.is_null()
            || (field!(f, WintrustFileInfo.cb_struct).read() as usize) < WintrustFileInfo::SIZE
            || field!(f, WintrustFileInfo.pcwsz_file_path).read() == 0
        {
            Verdict::of(status::E_INVALIDARG)
        } else {
            verify_path(
                field!(f, WintrustFileInfo.pcwsz_file_path).read(),
                field!(d, WintrustData.dw_prov_flags).read(),
            )
        }
    };
    if field!(d, WintrustData.dw_state_action).read() == WTD_STATEACTION_VERIFY {
        let h = guest_common::try_box!(WvtState { _result: verdict.result }, ProcessHeap::new())
            .ok()
            .and_then(|b| STATES.insert(b).ok())
            .unwrap_or(0);
        state.write(h);
    }
    done(verdict)
}
