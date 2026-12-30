//! Our wintrust.dll (M9 Task 46 step 3, D739 §4): `WinVerifyTrust` with
//! `WINTRUST_ACTION_GENERIC_VERIFY_V2` on a file. The verdict is
//! `crates/certs`' (`certs::trust`): the file's digest (a PE or, D1631, a cabinet), the signer, the
//! timestamp and the chain, offline. The trusted roots are the pinned ones,
//! the machine's root store (D739 §5) and its `AuthRoot` store, the host's
//! CA bundle that `minwine run` puts there (D863), read from the registry at
//! each call (`machine-roots`). Hashes and signatures go through bcrypt.dll
//! ([`Bcrypt`]).
//!
//! - `file.rs`: the file, by the program's handle or its path (D1362).
//! - `settings.rs`: which of its signatures, and by which policy (D1015).
//! - `state.rs`: what `WTD_STATEACTION_VERIFY` keeps (D954).
//!
//! The DLL has no lock of its own but the table of states: a call works on its
//! own copy of the file and of the roots, so threads verify at once.

#![no_std]
#![allow(non_snake_case)]

extern crate alloc;

mod file;
mod handle;
mod imports;
mod ptr;
mod settings;
mod state;

use alloc::vec::Vec;

use certs::bcrypt::Cng;
use certs::layout::{CryptProviderCert, CryptProviderData, CryptProviderSgnr};
use certs::roots::{Anchor, pinned};
use certs::status;
use certs::trust::{Policy, SignedFile, Verdict, provider, secondary_count, store_anchor, verify_file};
use guest_common::field;
use guest_common::hwnd::Hwnd;
use nt_types::abi::WintrustData;

use file::Subject;
use handle::{HBcryptAlg, HBcryptHash, HBcryptKey, HWvtState};
use imports::{self as k, ProcessHeap};
use ptr::{GuestPtr, set_last_error, start_of, start_of_mut};
use settings::Settings;
use state::{Call, STATES, State, element, signer_of};

#[cfg(windows)]
core::arch::global_asm!(include_str!(concat!(env!("OUT_DIR"), "/forwarders.s")));

guest_common::dll_entry!();

guest_common::explicit_allocators_only!();

/// `WINTRUST_ACTION_GENERIC_VERIFY_V2`, `{00AAC56B-CD44-11d0-8CC2-00C04FC295EE}`.
const GENERIC_VERIFY_V2: [u8; 16] =
    [0x6B, 0xC5, 0xAA, 0x00, 0x44, 0xCD, 0xD0, 0x11, 0x8C, 0xC2, 0x00, 0xC0, 0x4F, 0xC2, 0x95, 0xEE];
const WTD_STATEACTION_IGNORE: u32 = 0;
const WTD_STATEACTION_VERIFY: u32 = 1;
const WTD_STATEACTION_CLOSE: u32 = 2;
const WTD_STATEACTION_AUTO_CACHE: u32 = 3;
const WTD_STATEACTION_AUTO_CACHE_FLUSH: u32 = 4;
/// `WINTRUST_DATA` up to `dwUIContext` (before `pSignatureSettings`).
const WINTRUST_DATA_MIN: u32 = core::mem::offset_of!(WintrustData, p_signature_settings) as u32;

type Bytes = Vec<u8, ProcessHeap>;

fn bytes(n: usize) -> Option<Bytes> {
    let mut v = Vec::new_in(ProcessHeap::new());
    v.try_reserve_exact(n).ok()?;
    v.resize(n, 0);
    Some(v)
}

/// bcrypt.dll's exports for `certs::bcrypt`. Its handles are numbers to
/// `crates/certs`, which runs on the host too.
struct Bcrypt;

impl certs::bcrypt::Calls for Bcrypt {
    fn create_hash(alg: u64) -> Option<u64> {
        let mut h = HBcryptHash::NULL;
        let (alg, none) = (HBcryptAlg::from_wide(alg), GuestPtr::null());
        (k::BCryptCreateHash(alg, GuestPtr::of(&mut h), none, 0, none, 0, 0) == 0).then_some(h.wide())
    }
    fn hash_data(hash: u64, data: &[u8]) -> bool {
        k::BCryptHashData(HBcryptHash::from_wide(hash), start_of(data), data.len() as u32, 0) == 0
    }
    fn finish_hash(hash: u64, out: &mut [u8]) -> bool {
        let n = out.len() as u32;
        k::BCryptFinishHash(HBcryptHash::from_wide(hash), start_of_mut(out), n, 0) == 0
    }
    fn destroy_hash(hash: u64) {
        k::BCryptDestroyHash(HBcryptHash::from_wide(hash));
    }
    fn import_key(alg: u64, blob_type: &[u16], blob: &[u8]) -> Option<u64> {
        let mut key = HBcryptKey::NULL;
        let st = k::BCryptImportKeyPair(
            HBcryptAlg::from_wide(alg),
            HBcryptKey::NULL,
            start_of(blob_type),
            GuestPtr::of(&mut key),
            start_of(blob),
            blob.len() as u32,
            0,
        );
        (st == 0).then_some(key.wide())
    }
    fn verify(key: u64, pkcs1: Option<&[u16]>, flags: u32, digest: &[u8], signature: &[u8]) -> bool {
        // `BCRYPT_PKCS1_PADDING_INFO { LPCWSTR pszAlgId }`.
        let mut info = pkcs1.map_or(GuestPtr::null(), start_of);
        let padding = if pkcs1.is_some() { GuestPtr::of(&mut info) } else { GuestPtr::null() };
        k::BCryptVerifySignature(
            HBcryptKey::from_wide(key),
            padding.addr(),
            start_of(digest),
            digest.len() as u32,
            start_of(signature),
            signature.len() as u32,
            flags,
        ) == 0
    }
    fn destroy_key(key: u64) {
        k::BCryptDestroyKey(HBcryptKey::from_wide(key));
    }
}

/// The `Blob` values of the machine's root stores: `ROOT` (D739 §5) and
/// `AuthRoot` (D863). `None` without memory for all of them.
fn machine_roots() -> Option<Vec<Bytes, ProcessHeap>> {
    let mut roots = Some(Vec::new_in(ProcessHeap::new()));
    for store in [machine_roots::Store::Root, machine_roots::Store::AuthRoot] {
        machine_roots::for_each_blob(store, |blob| {
            roots = roots.take().and_then(|mut all| {
                let mut copy = bytes(blob.len())?;
                copy.copy_from_slice(blob);
                all.try_reserve(1).ok()?;
                all.push(copy);
                Some(all)
            });
        });
    }
    roots
}

/// What a verification hands back.
struct Outcome {
    verdict: Verdict,
    /// NULL unless a state was asked for and there was memory for it.
    state: HWvtState,
    /// The file's number of secondary signatures (D1015).
    secondary: u32,
}

impl From<Verdict> for Outcome {
    fn from(verdict: Verdict) -> Outcome {
        Outcome { verdict, state: HWvtState::NULL, secondary: 0 }
    }
}

/// Verify `subject`, the file of `data`, as `settings` ask, and `keep` a state
/// for the `WTHelper*` functions.
fn verify(subject: Subject, data: GuestPtr<WintrustData>, settings: Option<Settings>, keep: bool) -> Outcome {
    let file = subject.read();
    let no_memory = Verdict::of(status::ERROR_NOT_ENOUGH_MEMORY);
    let Some(blobs) = machine_roots() else { return no_memory.into() };
    let mut anchors: Vec<Anchor<'_>, ProcessHeap> = Vec::new_in(ProcessHeap::new());
    if anchors.try_reserve(certs::roots::PINNED.len() + blobs.len()).is_err() {
        return no_memory.into();
    }
    // One at a time: a pinned root's `'static` borrow shortens to the
    // blobs' on push (`extend` would need the types equal).
    for a in pinned() {
        anchors.push(a);
    }
    anchors.extend(blobs.iter().filter_map(|b| store_anchor(b.as_slice())));
    let mut now = 0u64;
    k::GetSystemTimeAsFileTime(GuestPtr::of(&mut now));
    let prov_flags = field!(data, WintrustData.dw_prov_flags).read();
    let mut policy = Policy::of_flags(prov_flags, certs::asn1::unix_of_filetime(now));
    if let Some(s) = settings {
        policy.index = s.index;
        policy.strong = s.strong;
    }
    let mut cng = Cng::<Bcrypt>::new();
    let verdict = match &file {
        Ok(f) => match verify_file(&mut cng, f, &anchors, &policy) {
            v if matches!(v.result, status::TRUST_E_SUBJECT_FORM_UNKNOWN | status::TRUST_E_NOSIGNATURE) => v,
            _ if subject.is_overlapped() => Verdict::of(status::TRUST_E_BAD_DIGEST),
            v => v,
        },
        Err(unread) => *unread,
    };
    let file = file.as_deref().unwrap_or(&[]);
    let state = if keep {
        let signature = SignedFile::parse(file).ok().and_then(|f| provider(&mut cng, &f, &anchors, &policy));
        let call = Call { data, prov_flags, verdict, now };
        State::new(&call, signature.as_ref(), &policy).map_or(HWvtState::NULL, State::publish)
    } else {
        HWvtState::NULL
    };
    Outcome { verdict, state, secondary: secondary_count(file) }
}

/// The work of [`WinVerifyTrust`]; `Err` for a call that verifies nothing.
fn verify_trust(action: GuestPtr<[u8; 16]>, data: GuestPtr<WintrustData>) -> Result<Verdict, Verdict> {
    if action.is_null() || action.read() != GENERIC_VERIFY_V2 {
        return Err(Verdict::of(status::TRUST_E_PROVIDER_UNKNOWN));
    }
    if data.is_null() || field!(data, WintrustData.cb_struct).read() < WINTRUST_DATA_MIN {
        return Err(Verdict::of(status::E_INVALIDARG));
    }
    let state = field!(data, WintrustData.h_wvt_state_data).cast::<HWvtState>();
    let keep = match field!(data, WintrustData.dw_state_action).read() {
        WTD_STATEACTION_IGNORE => false,
        WTD_STATEACTION_VERIFY => true,
        WTD_STATEACTION_CLOSE => {
            drop(STATES.remove(state.read()));
            state.write(HWvtState::NULL);
            return Ok(Verdict::of(status::ERROR_SUCCESS));
        }
        WTD_STATEACTION_AUTO_CACHE | WTD_STATEACTION_AUTO_CACHE_FLUSH => {
            return Err(Verdict::of(status::HRESULT_NOT_SUPPORTED));
        }
        _ => return Err(Verdict::of(status::E_INVALIDARG)),
    };
    let settings = Settings::of(data)?;
    let outcome = match Subject::of(data) {
        Ok(subject) => verify(subject, data, settings, keep),
        Err(refused) => refused.into(),
    };
    if keep {
        state.write(outcome.state);
    }
    if let Some(s) = settings {
        s.report(outcome.secondary);
    }
    Ok(outcome.verdict)
}

/// `LONG WinVerifyTrust(HWND hwnd, GUID *pgActionID, LPVOID pWVTData)`
/// (D739 §4).
#[unsafe(no_mangle)]
pub extern "system" fn WinVerifyTrust(_window: Hwnd, action: GuestPtr<[u8; 16]>, data: GuestPtr<WintrustData>) -> i32 {
    let verdict = verify_trust(action, data).unwrap_or_else(|refused| refused);
    set_last_error(verdict.last_error);
    verdict.result as i32
}

/// `CRYPT_PROVIDER_DATA *WTHelperProvDataFromStateData(HANDLE hStateData)`
/// (Learn, D954): the state handle is the provider data's address, so it
/// is returned as it is (inferred: Windows' handle is that pointer).
#[unsafe(no_mangle)]
pub extern "system" fn WTHelperProvDataFromStateData(state: HWvtState) -> GuestPtr<CryptProviderData> {
    state.data()
}

/// `CRYPT_PROVIDER_SGNR *WTHelperGetProvSignerFromChain(CRYPT_PROVIDER_DATA
/// *pProvData, DWORD idxSigner, BOOL fCounterSigner, DWORD
/// idxCounterSigner)` (Learn, D954): signer `idxSigner`, or its countersigner
/// `idxCounterSigner`; NULL past the end or for a NULL `pProvData`. It reads
/// the caller's structure, whoever made it.
#[unsafe(no_mangle)]
pub extern "system" fn WTHelperGetProvSignerFromChain(
    data: GuestPtr<CryptProviderData>,
    signer: u32,
    counter: i32,
    counter_index: u32,
) -> GuestPtr<CryptProviderSgnr> {
    if data.is_null() {
        return GuestPtr::null();
    }
    let signer = signer_of(data, signer);
    if signer.is_null() || counter == 0 {
        return signer;
    }
    let counters = field!(signer, CryptProviderSgnr.pas_counter_signers).cast::<GuestPtr<CryptProviderSgnr>>().read();
    element(counters, field!(signer, CryptProviderSgnr.cs_counter_signers).read(), counter_index)
}

/// `CRYPT_PROVIDER_CERT *WTHelperGetProvCertFromChain(CRYPT_PROVIDER_SGNR
/// *pSgnr, DWORD idxCert)` (Learn, D954): certificate `idxCert` of the
/// signer's chain (0 the signer's own), NULL past the end or for a NULL
/// `pSgnr`.
#[unsafe(no_mangle)]
pub extern "system" fn WTHelperGetProvCertFromChain(
    signer: GuestPtr<CryptProviderSgnr>,
    index: u32,
) -> GuestPtr<CryptProviderCert> {
    if signer.is_null() {
        return GuestPtr::null();
    }
    let certs = field!(signer, CryptProviderSgnr.pas_cert_chain).cast::<GuestPtr<CryptProviderCert>>().read();
    element(certs, field!(signer, CryptProviderSgnr.cs_cert_chain).read(), index)
}
