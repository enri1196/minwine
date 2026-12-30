//! Certificate chains (D910): chain engines, `CertGetCertificateChain`'s
//! `CERT_CHAIN_CONTEXT` over `certs::chain::build`, its freeing, and
//! `CertVerifyCertificateChainPolicy`'s base and SSL policies over
//! `certs::policy`.
//!
//! A chain's trusted roots are the engine's root store (the current
//! user's `Root`, which holds the local machine's and `AuthRoot`, D904)
//! and the pinned roots (D739 §5); its other certificates come from the
//! `CA` and `My` stores, the engine's additional stores and the call's
//! `hAdditionalStore`. A chain holds a counted context per element: the
//! leaf's own context duplicated, the others' contexts made for it.

use alloc::boxed::Box;
use alloc::vec::Vec;
use nt_types::wide;

use certs::cert::Cert;
use certs::chain::{self, Want, info};
use certs::layout::{
    self, CertChainContext, CertChainElement, CertChainEngineConfig, CertChainParaHead, CertChainPolicyPara,
    CertChainPolicyStatus, CertSimpleChain, ChainItem, SslExtraPolicyPara,
};
use certs::policy;
use certs::roots::{self, Anchor, Usages};
use certs::status;
use guest_common::field;
use guest_common::handles::HandleTable;
use nt_types::abi::{CertContext, FileTime, Plain};

use crate::context::{CertRef, Context};
use crate::handle::{HCertChainEngine, HCertStore};
use crate::imports::{HeapBlock, ProcessHeap};
use crate::ptr::{self, GuestPtr, read_struct, read_text};
use crate::write::create_context;
use crate::{
    Bcrypt, CURRENT_USER, Entry, LOCAL_MACHINE, STORES, answer, copy_slice, fail, now, system_store, wide_name,
};

const HCCE_LOCAL_MACHINE: u64 = 1;
const HCCE_SERIAL_LOCAL_MACHINE: u64 = 2;
const CERT_CHAIN_USE_LOCAL_MACHINE_STORE: u32 = 0x8;
/// The `CERT_CHAIN_ENGINE_CONFIG` before Windows 7's exclusive stores.
const ENGINE_CONFIG_V1: u32 = 64;
const USAGE_MATCH_TYPE_AND: u32 = 0;
const USAGE_MATCH_TYPE_OR: u32 = 1;
const CERT_CHAIN_POLICY_BASE: u64 = 1;
const CERT_CHAIN_POLICY_SSL: u64 = 4;
const AUTHTYPE_SERVER: u32 = 2;
/// `CERT_CHAIN_POLICY_IGNORE_INVALID_NAME_FLAG`.
const IGNORE_INVALID_NAME: u32 = 0x40;
/// The most usages a chain request names.
const MAX_USAGES: usize = 32;

/// What an engine builds with: its trusted roots, whether they are an
/// exclusive root store's, and the other certificates it searches.
struct Engine {
    roots: Vec<Entry, ProcessHeap>,
    exclusive: bool,
    others: Vec<Entry, ProcessHeap>,
}

static ENGINES: HandleTable<Box<Engine, ProcessHeap>, 32, HCertChainEngine> = HandleTable::new();

/// Chain blocks handed out, by their `CERT_CHAIN_CONTEXT`.
static CHAINS: HandleTable<HeapBlock, 256, GuestPtr<CertChainContext>> = HandleTable::new();

type Entries = Vec<Entry, ProcessHeap>;

fn entries() -> Entries {
    Vec::new_in(ProcessHeap::new())
}

/// Copies of `src`'s entries, appended to `out`.
fn append(out: &mut Entries, src: &[Entry]) -> Option<()> {
    out.try_reserve(src.len()).ok()?;
    for e in src {
        out.push(Entry { cert: copy_slice(&e.cert)?, props: e.copy_props()?, gone: e.gone });
    }
    Some(())
}

/// The live certificates of store `h`, copied: `E_INVALIDARG` if `h` is no
/// store.
fn store_entries(h: HCertStore) -> Result<Entries, u32> {
    let mut stores = STORES.lock();
    let s = stores.get(h).ok_or(status::E_INVALIDARG)?;
    let mut out = entries();
    append(&mut out, &s.certs).ok_or(status::ERROR_NOT_ENOUGH_MEMORY)?;
    out.retain(|e| !e.gone);
    Ok(out)
}

/// The system store `name` (ASCII) at `location`.
fn system(location: u32, name: &str) -> Entries {
    let mut units = [0u16; 8];
    for (u, b) in units.iter_mut().zip(name.bytes()) {
        *u = u16::from(b);
    }
    let mut out = entries();
    let _ = system_store(location, &units[..name.len()], &mut out);
    out
}

/// The default engine of `location`: its `Root`, and its `CA` and `My`
/// (which stores make an engine's other certificates is inferred).
fn default_engine(location: u32) -> Engine {
    let roots = system(location, "Root");
    let mut others = system(location, "CA");
    let mut my = system(location, "My");
    if others.try_reserve(my.len()).is_ok() {
        others.append(&mut my);
    }
    Engine { roots, exclusive: false, others }
}

/// `BOOL CertCreateCertificateChainEngine(PCERT_CHAIN_ENGINE_CONFIG
/// pConfig, HCERTCHAINENGINE *phChainEngine)` (Learn): an engine over the
/// stores the configuration names, read now (inferred: Windows' engine
/// follows its stores until they change). `hExclusiveRoot` makes its roots
/// the only trusted ones; `hRestrictedRoot` keeps those of the system
/// `Root` it holds; `hRestrictedOther` replaces `CA` and `My`; the
/// additional stores are searched too. `hRestrictedTrust` (CTLs) and
/// `hExclusiveTrustedPeople` are not read (`limit crypt32-chain-engine`).
/// A `cbSize` below Windows 7's first form, a NULL argument or a handle
/// that is no store is `E_INVALIDARG` (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn CertCreateCertificateChainEngine(
    config: GuestPtr<CertChainEngineConfig>,
    out: GuestPtr<HCertChainEngine>,
) -> i32 {
    if config.is_null() || out.is_null() {
        return fail(status::E_INVALIDARG, 0);
    }
    answer(create_engine(config).map(|engine| out.write(engine)))
}

fn create_engine(config: GuestPtr<CertChainEngineConfig>) -> Result<HCertChainEngine, u32> {
    let mut raw = [0u8; CertChainEngineConfig::SIZE];
    let cb = field!(config, CertChainEngineConfig.cb_size).read();
    if cb < ENGINE_CONFIG_V1 {
        return Err(status::E_INVALIDARG);
    }
    let n = (cb as usize).min(raw.len());
    ptr::read_bytes_into(config.cast(), &mut raw[..n]);
    let c = CertChainEngineConfig::read_from(&raw).ok_or(status::E_INVALIDARG)?;
    let location = if c.dw_flags & CERT_CHAIN_USE_LOCAL_MACHINE_STORE != 0 { LOCAL_MACHINE } else { CURRENT_USER };
    let from = |h| store_entries(HCertStore::from_wide(wide(h)));
    let mut e = default_engine(location);
    if c.h_exclusive_root != 0 {
        e.roots = from(c.h_exclusive_root)?;
        e.exclusive = true;
    } else if c.h_restricted_root != 0 {
        let restricted = from(c.h_restricted_root)?;
        e.roots.retain(|r| restricted.iter().any(|x| x.cert == r.cert));
    }
    if c.h_restricted_other != 0 {
        e.others = from(c.h_restricted_other)?;
    }
    let additional = GuestPtr::<HCertStore>::new(wide(c.rgh_additional_store));
    for i in 0..c.c_additional_store.min(64) as usize {
        let add = store_entries(additional.add(i).read())?;
        append(&mut e.others, &add).ok_or(status::ERROR_NOT_ENOUGH_MEMORY)?;
    }
    let b = guest_common::try_box!(e, ProcessHeap::new()).map_err(|_| status::ERROR_NOT_ENOUGH_MEMORY)?;
    ENGINES.insert(b).map_err(|_| status::ERROR_NOT_ENOUGH_MEMORY)
}

/// `VOID CertFreeCertificateChainEngine(HCERTCHAINENGINE hChainEngine)`:
/// the default engines and a handle that is no engine are left alone.
#[unsafe(no_mangle)]
pub extern "system" fn CertFreeCertificateChainEngine(engine: HCertChainEngine) {
    if engine.wide() > HCCE_SERIAL_LOCAL_MACHINE {
        drop(ENGINES.remove(engine));
    }
}

/// Engine `h`'s certificates, copied: `None` if `h` is no engine.
fn engine_of(h: HCertChainEngine) -> Option<Engine> {
    match h.wide() {
        0 => return Some(default_engine(CURRENT_USER)),
        HCCE_LOCAL_MACHINE | HCCE_SERIAL_LOCAL_MACHINE => return Some(default_engine(LOCAL_MACHINE)),
        _ => {}
    }
    let mut roots = entries();
    let mut others = entries();
    let mut engines = ENGINES.lock();
    let e = engines.get(h)?;
    append(&mut roots, &e.roots)?;
    append(&mut others, &e.others)?;
    Some(Engine { roots, exclusive: e.exclusive, others })
}

/// A trusted root of a root store's entry: all usages, or its
/// `CERT_ENHKEY_USAGE_PROP_ID` list (D739 §5).
fn anchor_of(e: &Entry) -> Option<Anchor<'_>> {
    let cert = Cert::parse(&e.cert).ok()?;
    let usages = match e.prop(roots::CERT_ENHKEY_USAGE_PROP_ID) {
        Some(u) if roots::usage_list_ok(u) => Usages::Encoded(u),
        Some(_) => return None,
        None => Usages::All,
    };
    Some(Anchor::new(cert, usages))
}

/// The requested usages of a `CERT_CHAIN_PARA` (its dotted OIDs encoded):
/// `(OR, count)` into `bufs`; `Err` for a malformed request.
fn requested(
    head: &CertChainParaHead,
    bufs: &mut [[u8; 64]; MAX_USAGES],
    lens: &mut [usize; MAX_USAGES],
) -> Result<(bool, usize), u32> {
    let or = match head.usage_type {
        USAGE_MATCH_TYPE_AND => false,
        USAGE_MATCH_TYPE_OR => true,
        _ => return Err(status::E_INVALIDARG),
    };
    let n = head.c_usage_identifier as usize;
    if n > MAX_USAGES || (n != 0 && head.rgpsz_usage_identifier == 0) {
        return Err(status::E_INVALIDARG);
    }
    let usages = GuestPtr::<GuestPtr<u8>>::new(wide(head.rgpsz_usage_identifier));
    for i in 0..n {
        let p = usages.add(i).read();
        if p.is_null() {
            return Err(status::E_INVALIDARG);
        }
        let mut dotted = [0u8; 63];
        let mut buf = [0u8; 64];
        let o = certs::name::encode_dotted(read_text(p, &mut dotted), &mut buf).ok_or(status::E_INVALIDARG)?;
        let l = o.len();
        bufs[i][..l].copy_from_slice(o);
        lens[i] = l;
    }
    Ok((or, n))
}

/// `BOOL CertGetCertificateChain(HCERTCHAINENGINE hChainEngine,
/// PCCERT_CONTEXT pCertContext, LPFILETIME pTime, HCERTSTORE
/// hAdditionalStore, PCERT_CHAIN_PARA pChainPara, DWORD dwFlags, LPVOID
/// pvReserved, PCCERT_CHAIN_CONTEXT *ppChainContext)` (Learn): the best
/// chain from the certificate to a trusted root at `pTime` (now when
/// NULL), as one simple chain whose elements carry Learn's trust bits
/// (`certs::chain::build`). The requested usages (AND or OR) mark the
/// elements that refuse them; a revocation check asked by `dwFlags` marks
/// the certificates it covers `REVOCATION_STATUS_UNKNOWN |
/// IS_OFFLINE_REVOCATION` (`limit crypt32-revocation`). TRUE whenever a
/// chain was made, whatever its errors. Each element's
/// `pApplicationUsage` is the purposes it and every issuer allow (NULL:
/// any). The argument checks' codes are inferred.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn CertGetCertificateChain(
    engine: HCertChainEngine,
    ctx: GuestPtr<CertContext>,
    time: GuestPtr<FileTime>,
    additional: HCertStore,
    para: GuestPtr<CertChainParaHead>,
    flags: u32,
    reserved: GuestPtr<u8>,
    out: GuestPtr<GuestPtr<CertChainContext>>,
) -> i32 {
    if out.is_null() || ctx.is_null() || para.is_null() || !reserved.is_null() {
        return fail(status::E_INVALIDARG, 0);
    }
    out.write(GuestPtr::null());
    answer(chain_of(engine, ctx, time, additional, para, flags).map(|chain| out.write(chain)))
}

/// `CertGetCertificateChain`'s chain, its arguments checked for NULL.
fn chain_of(
    engine: HCertChainEngine,
    ctx: GuestPtr<CertContext>,
    time: GuestPtr<FileTime>,
    additional: HCertStore,
    para: GuestPtr<CertChainParaHead>,
    flags: u32,
) -> Result<GuestPtr<CertChainContext>, u32> {
    const NO_MEMORY: u32 = status::ERROR_NOT_ENOUGH_MEMORY;
    if (field!(para, CertChainParaHead.cb_size).read() as usize) < CertChainParaHead::SIZE {
        return Err(status::E_INVALIDARG);
    }
    let head = read_struct(para).ok_or(status::E_INVALIDARG)?;
    let mut bufs = [[0u8; 64]; MAX_USAGES];
    let mut lens = [0usize; MAX_USAGES];
    let (or, n_usages) = requested(&head, &mut bufs, &mut lens)?;
    let wanted_store: [&[u8]; MAX_USAGES] = core::array::from_fn(|i| &bufs[i][..lens[i]]);
    let wanted = &wanted_store[..n_usages];
    let eng = engine_of(engine).ok_or(status::E_INVALIDARG)?;
    let der = ctx.certificate().ok_or(status::E_INVALIDARG)?;
    let leaf = Cert::parse(&der).map_err(|_| status::CRYPT_E_ASN1_BADTAG)?;
    let extra = if additional.is_null() { entries() } else { store_entries(additional)? };
    let time = if time.is_null() { now() } else { time.read() };
    let mut anchors: Vec<Anchor<'_>, ProcessHeap> = Vec::new_in(ProcessHeap::new());
    let mut bag: Vec<Cert<'_>, ProcessHeap> = Vec::new_in(ProcessHeap::new());
    if anchors.try_reserve(eng.roots.len() + roots::PINNED.len()).is_err()
        || bag.try_reserve(extra.len() + eng.others.len()).is_err()
    {
        return Err(NO_MEMORY);
    }
    anchors.extend(eng.roots.iter().filter_map(anchor_of));
    if !eng.exclusive {
        for a in roots::pinned() {
            anchors.push(a);
        }
    }
    bag.extend(extra.iter().chain(eng.others.iter()).filter_map(|e| Cert::parse(&e.cert).ok()));
    let mut cng = certs::bcrypt::Cng::<Bcrypt>::new();
    let want = Want { time: certs::asn1::unix_of_filetime(time.ticks()), purpose: None };
    let mut built = chain::build(&mut cng, &leaf, bag.iter().copied(), &anchors, want);
    policy::apply_usage(&mut built, wanted, or);
    policy::apply_revocation(&mut built, flags);
    let n = built.elements().len();
    if eng.exclusive && built.anchor.is_some() && n > 0 {
        built.elements_mut()[n - 1].info |= info::IS_FROM_EXCLUSIVE_TRUST_STORE;
    }
    // The elements' contexts: the leaf's own, the rest made with their
    // store entries' properties (a root's usage list).
    let mut ctxs: Vec<CertRef, ProcessHeap> = Vec::new_in(ProcessHeap::new());
    ctxs.try_reserve_exact(n).map_err(|_| NO_MEMORY)?;
    for (i, el) in built.elements().iter().enumerate() {
        let c = if i == 0 {
            ctx.duplicate()
        } else {
            let props = eng
                .roots
                .iter()
                .chain(extra.iter())
                .chain(eng.others.iter())
                .find(|e| e.cert.as_slice() == el.cert.raw)
                .and_then(Entry::copy_props)
                .unwrap_or_else(|| Vec::new_in(ProcessHeap::new()));
            copy_slice(el.cert.raw).and_then(|d| create_context(d, props, None)).ok_or(NO_MEMORY)?
        };
        ctxs.push(c);
    }
    // Each element's application usage.
    let mut usage_lists: Vec<Option<Vec<&[u8], ProcessHeap>>, ProcessHeap> = Vec::new_in(ProcessHeap::new());
    usage_lists.try_reserve_exact(n).map_err(|_| NO_MEMORY)?;
    for i in 0..n {
        let mut v: Vec<&[u8], ProcessHeap> = Vec::new_in(ProcessHeap::new());
        let mut ok = true;
        let some = policy::app_usage(&built, i, &mut |o| {
            if v.try_reserve(1).is_ok() {
                v.push(o);
            } else {
                ok = false;
            }
        });
        if !ok {
            return Err(NO_MEMORY);
        }
        usage_lists.push(some.then_some(v));
    }
    let mut items: Vec<ChainItem<'_>, ProcessHeap> = Vec::new_in(ProcessHeap::new());
    items.try_reserve_exact(n).map_err(|_| NO_MEMORY)?;
    for (i, el) in built.elements().iter().enumerate() {
        items.push(ChainItem {
            ctx: ctxs[i].context().addr(),
            error: el.error,
            info: el.info,
            usage: usage_lists[i].as_deref(),
        });
    }
    let size = layout::chain_context_size(&items);
    let block = HeapBlock::new(size as u64).ok_or(NO_MEMORY)?;
    let mut buf = crate::bytes(size).ok_or(NO_MEMORY)?;
    layout::write_chain_context(&items, (built.error(), built.info()), flags, block.addr(), &mut buf);
    ptr::write_bytes(GuestPtr::new(block.addr()), &buf);
    let chain = CHAINS.insert(block).map_err(|_| NO_MEMORY)?;
    // The chain holds the references now.
    for c in ctxs {
        let _ = c.into_raw();
    }
    Ok(chain)
}

/// The elements of `chain` (one of ours): each one's context and error bits.
fn chain_elements(chain: GuestPtr<CertChainContext>, mut f: impl FnMut(usize, &CertChainElement)) {
    let Some(c) = read_struct(chain) else { return };
    if c.c_chain == 0 {
        return;
    }
    let simple = GuestPtr::<GuestPtr<CertSimpleChain>>::new(wide(c.rgp_chain)).read();
    let Some(simple) = read_struct(simple) else { return };
    let elements = GuestPtr::<GuestPtr<CertChainElement>>::new(wide(simple.rgp_element));
    for i in 0..simple.c_element as usize {
        if let Some(e) = read_struct(elements.add(i).read()) {
            f(i, &e);
        }
    }
}

/// The context of a chain's element.
fn context_of(e: &CertChainElement) -> GuestPtr<CertContext> {
    GuestPtr::new(wide(e.p_cert_context))
}

/// `VOID CertFreeCertificateChain(PCCERT_CHAIN_CONTEXT pChainContext)`:
/// the block and its elements' contexts; NULL or a chain that is not ours
/// is left alone.
#[unsafe(no_mangle)]
pub extern "system" fn CertFreeCertificateChain(chain: GuestPtr<CertChainContext>) {
    if !CHAINS.contains(chain) {
        return;
    }
    chain_elements(chain, |_, e| {
        let ctx = context_of(e);
        if !ctx.is_null() {
            drop(CertRef::from_raw(ctx));
        }
    });
    drop(CHAINS.remove(chain));
}

/// `BOOL CertVerifyCertificateChainPolicy(LPCSTR pszPolicyOID,
/// PCCERT_CHAIN_CONTEXT pChainContext, PCERT_CHAIN_POLICY_PARA
/// pPolicyPara, PCERT_CHAIN_POLICY_STATUS pPolicyStatus)` (Learn):
/// `CERT_CHAIN_POLICY_BASE` and `CERT_CHAIN_POLICY_SSL` over the chain's
/// element bits (`certs::policy::base`, its order inferred), the SSL
/// policy's `fdwChecks` as ignore flags and, for `AUTHTYPE_SERVER` with a
/// server name, its name check (`CERT_E_CN_NO_MATCH`). The status's
/// `dwError` and indexes are written (-1 and -1 when it passes, inferred);
/// TRUE. Another policy is FALSE with `ERROR_NOT_SUPPORTED` (`limit
/// crypt32-chain-policies`); a chain that is not ours or a NULL status
/// `E_INVALIDARG` (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn CertVerifyCertificateChainPolicy(
    oid: GuestPtr<u8>,
    chain: GuestPtr<CertChainContext>,
    para: GuestPtr<CertChainPolicyPara>,
    out: GuestPtr<CertChainPolicyStatus>,
) -> i32 {
    if out.is_null() || !CHAINS.contains(chain) {
        return fail(status::E_INVALIDARG, 0);
    }
    let ssl = match oid.addr() {
        CERT_CHAIN_POLICY_BASE => false,
        CERT_CHAIN_POLICY_SSL => true,
        _ => return fail(status::ERROR_NOT_SUPPORTED, 0),
    };
    let p = if para.is_null() { None } else { read_struct(para) }.unwrap_or_default();
    let mut pflags = p.dw_flags;
    let mut name_check = None;
    if ssl && p.pv_extra_policy_para != 0 {
        let x = read_struct(GuestPtr::<SslExtraPolicyPara>::new(wide(p.pv_extra_policy_para))).unwrap_or_default();
        pflags |= policy::ssl_flags(x.fdw_checks);
        if x.dw_auth_type == AUTHTYPE_SERVER
            && x.pwsz_server_name != 0
            && x.fdw_checks & policy::ssl_checks::IGNORE_CERT_CN_INVALID == 0
            && p.dw_flags & IGNORE_INVALID_NAME == 0
        {
            name_check = Some(GuestPtr::<u16>::new(wide(x.pwsz_server_name)));
        }
    }
    let mut errors = [0u32; 16];
    let mut n = 0usize;
    let mut leaf_ctx = GuestPtr::null();
    chain_elements(chain, |i, e| {
        if i == 0 {
            leaf_ctx = context_of(e);
        }
        if n < errors.len() {
            errors[n] = e.error_status;
            n += 1;
        }
    });
    let mut verdict = policy::base(&errors[..n], pflags);
    if verdict.is_none()
        && let Some(server) = name_check
    {
        let name = wide_name(server);
        let der = leaf_ctx.certificate();
        let matched = match (name, der.as_deref().map(Cert::parse)) {
            (Some(nm), Some(Ok(c))) => policy::ssl_name_matches(&c, &nm),
            _ => false,
        };
        if !matched {
            verdict = Some((policy::CERT_E_CN_NO_MATCH, 0));
        }
    }
    let (err, ci, ei) = match verdict {
        Some((e, i)) => (e, 0, i as i32),
        None => (0, -1, -1),
    };
    // `CERT_CHAIN_POLICY_STATUS`'s `dwError`, `lChainIndex` and
    // `lElementIndex`; `cbSize` and `pvExtraPolicyStatus` are the caller's.
    field!(out, CertChainPolicyStatus.dw_error).write(err);
    field!(out, CertChainPolicyStatus.l_chain_index).write(ci);
    field!(out, CertChainPolicyStatus.l_element_index).write(ei);
    1
}
