//! What `WTD_STATEACTION_VERIFY` keeps (D954) and the `WTHelper*` functions
//! read: a `CRYPT_PROVIDER_DATA` block and what it refers to.

use alloc::vec::Vec;

use certs::layout::{
    CertChainContext, CertChainParaHead, CryptProviderData, CryptProviderSgnr, ProviderCert, ProviderView, confidence,
};
use certs::trust::{Policy, Provider, Verdict};
use certs::{chain, layout, status};
use guest_common::handles::{HandleTable, Owner};
use nt_types::abi::{CryptBlob, WintrustData};

use crate::handle::{
    Certificate, Chain, HCertChainEngine, HCertStore, HCryptMsg, HCryptProv, HWvtState, Message, Store,
};
use crate::imports::{self as k, HeapBlock, ProcessHeap};
use crate::ptr::{self, GuestPtr, start_of};
use crate::{GENERIC_VERIFY_V2, bytes};

const CERT_STORE_CERTIFICATE_CONTEXT: u32 = 1;
const CERT_STORE_PROV_PKCS7: u64 = 5;
/// `szOID_PKIX_KP_CODE_SIGNING`, NUL-terminated.
const CODE_SIGNING_OID: &[u8] = b"1.3.6.1.5.5.7.3.3\0";

/// The states that programs hold. A handle is its block's address, and
/// `WTD_STATEACTION_CLOSE` takes the state out and drops it.
pub static STATES: HandleTable<State, 64, HWvtState> = HandleTable::new();

/// One state. Its fields give back what they hold when it is dropped.
pub struct State {
    /// The `CRYPT_PROVIDER_DATA` and its parts.
    block: HeapBlock,
    /// What the block names by handle or address.
    _held: Held,
}

struct Held {
    /// The signer's `pChainContext` (D1000).
    chain: Option<Chain>,
    /// The `pCert` of the signer's chain, and of the timestamp's.
    certs: Vec<Certificate, ProcessHeap>,
    store: Option<Store>,
    msg: Option<Message>,
}

impl Owner for State {
    fn handle(&self) -> u64 {
        self.block.addr()
    }
}

/// The call that a state is of.
pub struct Call {
    pub data: GuestPtr<WintrustData>,
    pub prov_flags: u32,
    pub verdict: Verdict,
    /// When it began, as a `FILETIME`.
    pub now: u64,
}

impl State {
    /// The state of `call`, whose file's signature is `provider` (`None` if it
    /// has none, or could not be read); `None` without memory.
    pub fn new(call: &Call, provider: Option<&Provider<'_>>, policy: &Policy) -> Option<State> {
        let mut held = Held { chain: None, certs: Vec::new_in(ProcessHeap::new()), store: None, msg: None };
        let mut signer_certs = Vec::new_in(ProcessHeap::new());
        let mut stamp_certs = Vec::new_in(ProcessHeap::new());
        let stamp = provider.and_then(|p| p.stamp.as_ref());
        if let Some(p) = provider {
            (held.store, held.msg) = signature_handles(p.sd.raw);
            // Without memory a chain is left out, as before (D954).
            signer_certs = provider_certs(&p.chain, &mut held.certs).unwrap_or(signer_certs);
        }
        if let Some(t) = stamp {
            stamp_certs = provider_certs(&t.chain, &mut held.certs).unwrap_or(stamp_certs);
        }
        let store = held.store.as_ref().map_or(HCertStore::NULL, |s| s.0);
        let time = provider.map(|p| certs::asn1::filetime(p.time));
        held.chain = signer_certs.first().zip(time).and_then(|(leaf, time)| signer_chain(leaf, store, time, policy));
        let result = call.verdict.result;
        let view = ProviderView {
            wintrust_data: call.data.addr(),
            // The provider has closed the file again, if it opened it: not TRUE in
            // run 52106714478 for a path either (D1417).
            opened_file: false,
            action: GENERIC_VERIFY_V2,
            prov_flags: call.prov_flags,
            final_error: result,
            system_time: call.now,
            store: store.wide(),
            msg: held.msg.as_ref().map_or(HCryptMsg::NULL, |m| m.0).wide(),
            // A failed verdict is the signer's error; success is 0.
            signer: provider.zip(time).map(|(p, time)| (&p.signer, result, time)),
            certs: &signer_certs,
            chain_context: held.chain.as_ref().map_or(0, |c| c.0.addr()),
            stamp: stamp.map(|t| (&t.signer, certs::asn1::filetime(t.time), stamp_certs.as_slice())),
        };
        let mut raw = bytes(layout::provider_data_size(&view))?;
        let block = HeapBlock::new(raw.len() as u64)?;
        layout::write_provider_data(&view, block.addr(), &mut raw);
        ptr::write_bytes(GuestPtr::new(block.addr()), &raw);
        Some(State { block, _held: held })
    }

    /// Hand the state to the program: its handle, NULL if no more can be held.
    pub fn publish(self) -> HWvtState {
        STATES.insert(self).unwrap_or(HWvtState::NULL)
    }
}

/// The store and the message of the verified signature, the `ContentInfo`
/// `raw`: crypt32's `CERT_STORE_PROV_PKCS7` store of it (D1015) and the message
/// that `CryptMsgOpenToDecode` and `CryptMsgUpdate` decode from it, each `None`
/// if crypt32 refuses it. They are made of the bytes that were verified, not of
/// the file, which may be another one by now (D1362).
fn signature_handles(raw: &[u8]) -> (Option<Store>, Option<Message>) {
    let mut blob = CryptBlob { cb_data: raw.len() as u32, pb_data: start_of(raw).arg() };
    let store = HCertStore::from_wide(k::CertOpenStore(
        CERT_STORE_PROV_PKCS7,
        layout::ENCODING,
        HCryptProv::NULL,
        0,
        GuestPtr::of(&mut blob),
    ));
    let store = (!store.is_null()).then_some(Store(store));
    let msg = HCryptMsg::from_wide(k::CryptMsgOpenToDecode(layout::ENCODING, 0, 0, HCryptProv::NULL, 0, 0));
    let msg = (!msg.is_null()).then_some(Message(msg));
    let msg = msg.filter(|m| k::CryptMsgUpdate(m.0, start_of(raw), raw.len() as u32, 1) != 0);
    (store, msg)
}

/// The `CRYPT_PROVIDER_CERT` members of each chain element (D954, all
/// inferred: Learn names the members, not when each is set). A context is
/// a copy of the certificate (`CertCreateContext`), which `held` keeps; its
/// confidence bits are what the chain shows: a good signature, a valid time, a
/// validity within the issuer's, an authority key identifier that matches.
fn provider_certs(
    chain: &chain::Built<'_>,
    held: &mut Vec<Certificate, ProcessHeap>,
) -> Option<Vec<ProviderCert, ProcessHeap>> {
    use certs::chain::{error, info};
    let els = chain.elements();
    let mut out = Vec::new_in(ProcessHeap::new());
    out.try_reserve_exact(els.len()).ok()?;
    held.try_reserve(els.len()).ok()?;
    for (i, e) in els.iter().enumerate() {
        let raw = e.cert.raw;
        let ctx = GuestPtr::new(k::CertCreateContext(
            CERT_STORE_CERTIFICATE_CONTEXT,
            layout::ENCODING,
            start_of(raw),
            raw.len() as u32,
            0,
            0,
        ));
        if ctx.is_null() {
            return None;
        }
        held.push(Certificate(ctx));
        let up = els.get(i + 1);
        let nests =
            up.is_none_or(|up| up.cert.not_before <= e.cert.not_before && e.cert.not_after <= up.cert.not_after);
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
        out.push(ProviderCert {
            ctx: ctx.addr(),
            trusted_root: up.is_none() && chain.anchor.is_some(),
            self_signed: e.info & info::IS_SELF_SIGNED != 0,
            confidence: c,
            error: err,
        });
    }
    Some(out)
}

/// The signer's `pChainContext` (D1000, inferred): crypt32's chain for the
/// signer's certificate `leaf` at the signer's verification time `time`,
/// searching the message's store, for code signing unless the policy drops the
/// usage; `None` when crypt32 fails.
fn signer_chain(leaf: &ProviderCert, store: HCertStore, mut time: u64, policy: &Policy) -> Option<Chain> {
    let mut usages = [start_of(CODE_SIGNING_OID)];
    let mut para = CertChainParaHead { cb_size: size_of::<CertChainParaHead>() as u32, ..Default::default() };
    if !policy.no_usage {
        para.c_usage_identifier = 1;
        para.rgpsz_usage_identifier = GuestPtr::of(&mut usages).arg();
    }
    let mut out = GuestPtr::<CertChainContext>::null();
    let ok = k::CertGetCertificateChain(
        HCertChainEngine::NULL,
        GuestPtr::new(leaf.ctx),
        GuestPtr::of(&mut time),
        store,
        GuestPtr::of(&mut para),
        0,
        0,
        GuestPtr::of(&mut out),
    );
    (ok != 0 && !out.is_null()).then_some(Chain(out))
}

/// Element `index` of the `count` structures from `array`, NULL past the end or
/// without an array.
pub fn element<T>(array: GuestPtr<T>, count: u32, index: u32) -> GuestPtr<T> {
    if index >= count || array.is_null() { GuestPtr::null() } else { array.add(index as usize) }
}

/// The signers of `data`, which is not NULL.
pub fn signer_of(data: GuestPtr<CryptProviderData>, index: u32) -> GuestPtr<CryptProviderSgnr> {
    use guest_common::field;
    element(
        field!(data, CryptProviderData.pas_signers).cast::<GuestPtr<CryptProviderSgnr>>().read(),
        field!(data, CryptProviderData.cs_signers).read(),
        index,
    )
}
