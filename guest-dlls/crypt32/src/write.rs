//! Writing to stores and contexts (D910): `CertCreateContext`,
//! `CertAddCertificateContextToStore`, `CertSetCertificateContextProperty`,
//! and the private-key calls, which find no key (`CryptAcquireCertificatePrivateKey`,
//! `PFXExportCertStoreEx`).
//!
//! Memory stores (a message's and a created context's too) take
//! certificates and properties; a system store is never written (D904,
//! `limit crypt32-stores`) and a collection has no sibling to take them.

use alloc::vec::Vec;

use certs::cert::Cert;
use certs::layout::CertCreateContextPara;
use certs::status;
use nt_types::abi::{CertContext, CryptBlob, FileTime, Plain};

use crate::context::{CertRef, Context};
use crate::handle::{HCertStore, HCryptProv};
use crate::imports::ProcessHeap;
use crate::ptr::{GuestFn, GuestPtr, GuestSlice, read_struct};
use crate::{
    Bytes, Entry, Kind, MAX_BLOB, OnFree, Props, STORES, Store, answer, copy_blob, copy_in, copy_slice, fail, install,
};

const CERT_STORE_CERTIFICATE_CONTEXT: u32 = 1;
const CERT_STORE_CRL_CONTEXT: u32 = 2;
const CERT_STORE_CTL_CONTEXT: u32 = 3;
const X509_ASN_ENCODING: u32 = 1;
const CERT_CREATE_CONTEXT_NOCOPY_FLAG: u32 = 0x1;

const CERT_STORE_ADD_NEW: u32 = 1;
const CERT_STORE_ADD_USE_EXISTING: u32 = 2;
const CERT_STORE_ADD_REPLACE_EXISTING: u32 = 3;
const CERT_STORE_ADD_REPLACE_EXISTING_INHERIT_PROPERTIES: u32 = 5;
const CERT_STORE_ADD_NEWER: u32 = 6;
const CERT_STORE_ADD_NEWER_INHERIT_PROPERTIES: u32 = 7;

const CERT_KEY_PROV_HANDLE_PROP_ID: u32 = 1;
const CERT_KEY_PROV_INFO_PROP_ID: u32 = 2;
const CERT_KEY_CONTEXT_PROP_ID: u32 = 5;
const CERT_KEY_SPEC_PROP_ID: u32 = 6;
const CERT_DATE_STAMP_PROP_ID: u32 = 27;
const CERT_SET_PROPERTY_INHIBIT_PERSIST_FLAG: u32 = 0x4000_0000;
const CERT_SET_PROPERTY_IGNORE_PERSIST_ERROR_FLAG: u32 = 0x8000_0000;

const CRYPT_ACQUIRE_WINDOW_HANDLE_FLAG: u32 = 0x80;
const CRYPT_ACQUIRE_NCRYPT_KEY_FLAGS_MASK: u32 = 0x7_0000;

const REPORT_NO_PRIVATE_KEY: u32 = 0x1;
const PKCS12_PROTECT_TO_DOMAIN_SIDS: u32 = 0x20;
const PKCS12_EXPORT_RESERVED_MASK: u32 = 0xFFFF_0000;

const E_ACCESSDENIED: u32 = 0x8007_0005;
const CRYPT_E_EXISTS: u32 = 0x8009_2005;
const CRYPT_E_NO_KEY_PROPERTY: u32 = 0x8009_200B;

/// Set property `id` of `props` to `v` (`None` deletes it).
fn set_prop(props: &mut Props, id: u32, v: Option<Bytes>) -> bool {
    props.retain(|(i, _)| *i != id);
    match v {
        Some(v) => {
            if props.try_reserve(1).is_err() {
                return false;
            }
            props.push((id, v));
            true
        }
        None => true,
    }
}

/// A new context of the certificate `cert` with `props`, in a store of its
/// own that goes with its last reference.
pub(crate) fn create_context(cert: Bytes, props: Props, on_free: Option<OnFree>) -> Option<CertRef> {
    let mut certs = Vec::new_in(ProcessHeap::new());
    certs.try_reserve_exact(1).ok()?;
    certs.push(Entry { cert, props, gone: false });
    let h = install(certs, Kind::Memory)?;
    let mut stores = STORES.lock();
    let s = stores.get(h)?;
    let ctx = s.reference(0, h);
    if ctx.is_some() {
        s.open = false;
        s.on_free = on_free;
    } else {
        drop(stores);
        drop(STORES.remove(h));
    }
    ctx
}

/// `const void *CertCreateContext(DWORD dwContextType, DWORD
/// dwEncodingType, const BYTE *pbEncoded, DWORD cbEncoded, DWORD dwFlags,
/// PCERT_CREATE_CONTEXT_PARA pCreatePara)` (Learn): a certificate context
/// in a store of its own. CRLs and CTLs are `ERROR_NOT_SUPPORTED` (`limit
/// crypt32-crl-ctl`). With `CERT_CREATE_CONTEXT_NOCOPY_FLAG` the bytes are
/// copied all the same and `pfnFree(pvFree, or pbEncoded)` is called when
/// the context goes, or at once when the call fails (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn CertCreateContext(
    ty: u32,
    encoding: u32,
    pb: GuestPtr<u8>,
    cb: u32,
    flags: u32,
    para: GuestPtr<CertCreateContextPara>,
) -> GuestPtr<CertContext> {
    let mut on_free = None;
    if flags & CERT_CREATE_CONTEXT_NOCOPY_FLAG != 0
        && !para.is_null()
        && let Some(p) = read_struct(para)
        && p.cb_size as usize >= core::mem::offset_of!(CertCreateContextPara, pv_free)
        && p.pfn_free != 0
    {
        let whole = p.cb_size as usize >= CertCreateContextPara::SIZE;
        on_free = Some(OnFree {
            function: GuestFn::new(nt_types::wide(p.pfn_free)),
            arg: if whole && p.pv_free != 0 { p.pv_free } else { pb.arg() },
        });
    }
    match certificate_context(ty, encoding, GuestSlice::new(pb, cb as usize), on_free) {
        Ok(ctx) => ctx.into_raw(),
        Err(e) => {
            if let Some(f) = on_free {
                f.call();
            }
            fail(e, GuestPtr::null())
        }
    }
}

/// `CertCreateContext`'s context of the encoding `from`.
fn certificate_context(ty: u32, encoding: u32, from: GuestSlice<u8>, on_free: Option<OnFree>) -> Result<CertRef, u32> {
    match ty {
        CERT_STORE_CERTIFICATE_CONTEXT => {}
        CERT_STORE_CRL_CONTEXT | CERT_STORE_CTL_CONTEXT => return Err(status::ERROR_NOT_SUPPORTED),
        _ => return Err(status::E_INVALIDARG),
    }
    if encoding & X509_ASN_ENCODING == 0 || from.ptr().is_null() || from.len() > MAX_BLOB {
        return Err(status::E_INVALIDARG);
    }
    let der = copy_in(from).ok_or(status::ERROR_NOT_ENOUGH_MEMORY)?;
    if Cert::parse(&der).is_err() {
        return Err(status::CRYPT_E_ASN1_BADTAG);
    }
    create_context(der, Vec::new_in(ProcessHeap::new()), on_free).ok_or(status::ERROR_NOT_ENOUGH_MEMORY)
}

/// Whether store `s` takes new certificates: `E_ACCESSDENIED` for a
/// system store (never written, `limit crypt32-stores`), a collection
/// (no sibling) and a store opened read-only (all inferred).
fn writable(s: &Store) -> Result<(), u32> {
    if s.kind != Kind::Memory || s.readonly { Err(E_ACCESSDENIED) } else { Ok(()) }
}

/// The live entry of `s` with the same issuer and serial number as `cert`
/// (the matching certificate, inferred).
fn matching(s: &Store, cert: &Cert<'_>) -> Option<usize> {
    s.certs.iter().position(|e| {
        !e.gone && Cert::parse(&e.cert).is_ok_and(|c| c.issuer == cert.issuer && c.serial_is(cert.serial))
    })
}

/// `BOOL CertAddCertificateContextToStore(HCERTSTORE hCertStore,
/// PCCERT_CONTEXT pCertContext, DWORD dwAddDisposition, PCCERT_CONTEXT
/// *ppStoreContext)` (Learn): a copy of the certificate and its properties,
/// by Learn's seven dispositions. A matching certificate is one with the
/// same issuer and serial number (inferred). A replaced one leaves the
/// store; its contexts stay valid.
#[unsafe(no_mangle)]
pub extern "system" fn CertAddCertificateContextToStore(
    store: HCertStore,
    ctx: GuestPtr<CertContext>,
    disposition: u32,
    out: GuestPtr<GuestPtr<CertContext>>,
) -> i32 {
    if !out.is_null() {
        out.write(GuestPtr::null());
    }
    if store.is_null() || !(CERT_STORE_ADD_NEW..=CERT_STORE_ADD_NEWER_INHERIT_PROPERTIES).contains(&disposition) {
        return fail(status::E_INVALIDARG, 0);
    }
    answer(add(store, ctx, disposition, !out.is_null()).map(|added| {
        if let Some(ctx) = added {
            out.write(ctx.into_raw());
        }
    }))
}

/// Add a copy of `ctx` to `store`; the store's context of it if `wanted`.
fn add(store: HCertStore, ctx: GuestPtr<CertContext>, disposition: u32, wanted: bool) -> Result<Option<CertRef>, u32> {
    let der = ctx.certificate().ok_or(status::E_INVALIDARG)?;
    let cert = Cert::parse(&der).map_err(|_| status::CRYPT_E_ASN1_BADTAG)?;
    let not_before = cert.not_before;
    let mut new_props = ctx.properties().ok_or(status::ERROR_NOT_ENOUGH_MEMORY)?;
    let der_copy = copy_slice(&der).ok_or(status::ERROR_NOT_ENOUGH_MEMORY)?;
    let mut stores = STORES.lock();
    let s = stores.get(store).ok_or(status::E_INVALIDARG)?;
    writable(s)?;
    let existing = matching(s, &cert);
    let inherit = matches!(
        disposition,
        CERT_STORE_ADD_REPLACE_EXISTING_INHERIT_PROPERTIES | CERT_STORE_ADD_NEWER_INHERIT_PROPERTIES
    );
    let target = match (disposition, existing) {
        (CERT_STORE_ADD_NEW, Some(_)) => return Err(CRYPT_E_EXISTS),
        (CERT_STORE_ADD_USE_EXISTING, Some(i)) => {
            // The new context's properties are added to the existing
            // certificate's (Learn).
            while let Some((id, v)) = new_props.pop() {
                if !set_prop(&mut s.certs[i].props, id, Some(v)) {
                    return Err(status::ERROR_NOT_ENOUGH_MEMORY);
                }
            }
            Some(i)
        }
        (CERT_STORE_ADD_NEWER | CERT_STORE_ADD_NEWER_INHERIT_PROPERTIES, Some(i))
            if Cert::parse(&s.certs[i].cert).is_ok_and(|c| c.not_before >= not_before) =>
        {
            return Err(CRYPT_E_EXISTS);
        }
        // `CERT_STORE_ADD_ALWAYS` (4) adds a second copy; the rest add
        // when nothing matches.
        _ => None,
    };
    let i = match target {
        Some(i) => i,
        None => {
            let mut props = new_props;
            let replace = matches!(
                disposition,
                CERT_STORE_ADD_REPLACE_EXISTING
                    | CERT_STORE_ADD_REPLACE_EXISTING_INHERIT_PROPERTIES
                    | CERT_STORE_ADD_NEWER
                    | CERT_STORE_ADD_NEWER_INHERIT_PROPERTIES
            );
            if let Some(old) = existing
                && replace
            {
                if inherit {
                    let mut merged: Props = Vec::new_in(ProcessHeap::new());
                    for (id, v) in &s.certs[old].props {
                        let c = copy_slice(v).ok_or(status::ERROR_NOT_ENOUGH_MEMORY)?;
                        if !set_prop(&mut merged, *id, Some(c)) {
                            return Err(status::ERROR_NOT_ENOUGH_MEMORY);
                        }
                    }
                    while let Some((id, v)) = props.pop() {
                        if !set_prop(&mut merged, id, Some(v)) {
                            return Err(status::ERROR_NOT_ENOUGH_MEMORY);
                        }
                    }
                    props = merged;
                }
                s.certs[old].gone = true;
            }
            s.push(Entry { cert: der_copy, props, gone: false }).ok_or(status::ERROR_NOT_ENOUGH_MEMORY)?
        }
    };
    if !wanted {
        return Ok(None);
    }
    s.reference(i, store).map(Some).ok_or(status::ERROR_NOT_ENOUGH_MEMORY)
}

/// `BOOL CertSetCertificateContextProperty(PCCERT_CONTEXT pCertContext,
/// DWORD dwPropId, DWORD dwFlags, const void *pvData)` (Learn): the value
/// on the context's store entry, so every context of it sees it; a NULL
/// `pvData` deletes it. `CERT_KEY_SPEC_PROP_ID` is a `DWORD`,
/// `CERT_DATE_STAMP_PROP_ID` a `FILETIME`, the rest a `CRYPT_DATA_BLOB`.
/// The key handle, key provider and key context properties are
/// `ERROR_NOT_SUPPORTED` (`limit crypt32-key-props`: minwine has no keys
/// for a certificate). A system store's entry is set only with
/// `CERT_SET_PROPERTY_INHIBIT_PERSIST_FLAG` or
/// `..._IGNORE_PERSIST_ERROR_FLAG`, else `ERROR_NOT_SUPPORTED` (`limit
/// crypt32-stores`).
#[unsafe(no_mangle)]
pub extern "system" fn CertSetCertificateContextProperty(
    ctx: GuestPtr<CertContext>,
    id: u32,
    flags: u32,
    data: GuestPtr<u8>,
) -> i32 {
    if ctx.is_null() || id == 0 {
        return fail(status::E_INVALIDARG, 0);
    }
    answer(set_property(ctx, id, flags, data))
}

fn set_property(ctx: GuestPtr<CertContext>, id: u32, flags: u32, data: GuestPtr<u8>) -> Result<(), u32> {
    let key_prop = matches!(id, CERT_KEY_PROV_HANDLE_PROP_ID | CERT_KEY_PROV_INFO_PROP_ID | CERT_KEY_CONTEXT_PROP_ID);
    if key_prop && !data.is_null() {
        return Err(status::ERROR_NOT_SUPPORTED);
    }
    let plain = |n| copy_in(GuestSlice::new(data, n)).ok_or(status::ERROR_NOT_ENOUGH_MEMORY);
    let value = match id {
        _ if data.is_null() => None,
        CERT_KEY_SPEC_PROP_ID => Some(plain(size_of::<u32>())?),
        CERT_DATE_STAMP_PROP_ID => Some(plain(size_of::<FileTime>())?),
        _ => Some(copy_blob(data.cast::<CryptBlob>().read(), MAX_BLOB, status::E_INVALIDARG)?),
    };
    let store = ctx.store();
    let persist = flags & (CERT_SET_PROPERTY_INHIBIT_PERSIST_FLAG | CERT_SET_PROPERTY_IGNORE_PERSIST_ERROR_FLAG) == 0;
    let mut stores = STORES.lock();
    let s = stores.get(store).ok_or(status::E_INVALIDARG)?;
    let i = s.index_of(ctx).ok_or(status::E_INVALIDARG)?;
    if s.kind == Kind::System && persist {
        return Err(status::ERROR_NOT_SUPPORTED);
    }
    if set_prop(&mut s.certs[i].props, id, value) { Ok(()) } else { Err(status::ERROR_NOT_ENOUGH_MEMORY) }
}

/// `BOOL CryptAcquireCertificatePrivateKey(PCCERT_CONTEXT pCert, DWORD
/// dwFlags, void *pvParameters, HCRYPTPROV_OR_NCRYPT_KEY_HANDLE
/// *phCryptProvOrNCryptKey, DWORD *pdwKeySpec, BOOL *pfCallerFreeProvOrNCryptKey)`
/// (Learn): a certificate's key comes from its `CERT_KEY_PROV_INFO_PROP_ID`
/// or `CERT_KEY_CONTEXT_PROP_ID`, which no minwine certificate has (they
/// cannot be set, `limit crypt32-key-props`), so after the argument checks
/// it is `CRYPT_E_NO_KEY_PROPERTY` (Learn's code for that case). The
/// argument checks' codes are inferred.
#[unsafe(no_mangle)]
pub extern "system" fn CryptAcquireCertificatePrivateKey(
    ctx: GuestPtr<CertContext>,
    flags: u32,
    params: GuestPtr<u8>,
    out_key: GuestPtr<HCryptProv>,
    _out_spec: GuestPtr<u32>,
    _out_free: GuestPtr<i32>,
) -> i32 {
    if ctx.is_null() || out_key.is_null() {
        return fail(status::E_INVALIDARG, 0);
    }
    if (flags & CRYPT_ACQUIRE_NCRYPT_KEY_FLAGS_MASK).count_ones() > 1 {
        return fail(status::E_INVALIDARG, 0);
    }
    if !params.is_null() && flags & CRYPT_ACQUIRE_WINDOW_HANDLE_FLAG == 0 {
        return fail(status::E_INVALIDARG, 0);
    }
    if ctx.certificate().is_none() {
        return fail(status::E_INVALIDARG, 0);
    }
    fail(CRYPT_E_NO_KEY_PROPERTY, 0)
}

/// `BOOL PFXExportCertStoreEx(HCERTSTORE hStore, CRYPT_DATA_BLOB *pPFX,
/// LPCWSTR szPassword, void *pvPara, DWORD dwFlags)` (Learn). No
/// certificate has a private key, so `REPORT_NO_PRIVATE_KEY` with any
/// certificate in the store fails with `CRYPT_E_NO_KEY_PROPERTY`
/// (inferred code). Otherwise the PFX would hold the certificates only,
/// and minwine writes no PKCS #12 yet: `ERROR_NOT_SUPPORTED` (`limit
/// crypt32-pfx`). Reserved flags, a `pvPara` without
/// `PKCS12_PROTECT_TO_DOMAIN_SIDS`, a NULL `pPFX` and a handle that is no
/// store are `E_INVALIDARG` (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn PFXExportCertStoreEx(
    store: HCertStore,
    pfx: GuestPtr<CryptBlob>,
    _password: GuestPtr<u16>,
    para: GuestPtr<u8>,
    flags: u32,
) -> i32 {
    if pfx.is_null()
        || flags & PKCS12_EXPORT_RESERVED_MASK != 0
        || (!para.is_null() && flags & PKCS12_PROTECT_TO_DOMAIN_SIDS == 0)
    {
        return fail(status::E_INVALIDARG, 0);
    }
    let any = {
        let mut stores = STORES.lock();
        let Some(s) = stores.get(store) else { return fail(status::E_INVALIDARG, 0) };
        s.certs.iter().any(|e| !e.gone)
    };
    if any && flags & REPORT_NO_PRIVATE_KEY != 0 {
        return fail(CRYPT_E_NO_KEY_PROPERTY, 0);
    }
    fail(status::ERROR_NOT_SUPPORTED, 0)
}
