//! Writing to stores and contexts (D910): `CertCreateContext`,
//! `CertAddCertificateContextToStore`, `CertSetCertificateContextProperty`,
//! and the private-key calls, which find no key (`CryptAcquireCertificatePrivateKey`,
//! `PFXExportCertStoreEx`).
//!
//! Memory stores (a message's and a created context's too) take
//! certificates and properties; a system store is never written (D904,
//! `limit crypt32-stores`) and a collection has no sibling to take them.

use alloc::vec::Vec;
use nt_types::Ptr;

use certs::cert::Cert;
use certs::layout::CertCreateContextPara;
use certs::status;
use guest_common::ptr::{self, GuestPtr};
use nt_types::abi::{CryptBlob, Plain};

use crate::imports::ProcessHeap;
use crate::{
    Bytes, Entry, Kind, MAX_BLOB, Props, STORES, Store, context_cert, copy_in, copy_slice, fail, install, store_of,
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

/// A copy of the properties of context `ctx`'s store entry (none for a
/// context that is not one of ours).
fn props_of(ctx: u64) -> Option<Props> {
    let store = store_of(ctx);
    let copied = STORES.with(store, |s| {
        let i = s.index_of(ctx)?;
        let mut out: Props = Vec::new_in(ProcessHeap::new());
        out.try_reserve_exact(s.certs[i].props.len()).ok()?;
        for (id, v) in &s.certs[i].props {
            out.push((*id, copy_slice(v)?));
        }
        Some(out)
    });
    match copied {
        Some(Some(p)) => Some(p),
        Some(None) => None,
        None => Some(Vec::new_in(ProcessHeap::new())),
    }
}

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
/// own that goes with its last reference: its address. `on_free` is
/// `CertCreateContext`'s `pfnFree(pvFree)`.
pub(crate) fn create_context(cert: Bytes, props: Props, on_free: Option<(u64, u64)>) -> Option<u64> {
    let mut certs = Vec::new_in(ProcessHeap::new());
    certs.try_reserve_exact(1).ok()?;
    certs.push(Entry { cert, props, gone: false });
    let h = install(certs, Kind::Memory)?;
    let ctx = STORES
        .with(h, |s| {
            let c = s.context(0, h)?;
            s.refs[0] = 1;
            s.open = false;
            s.on_free = on_free;
            Some(c)
        })
        .flatten();
    if ctx.is_none() {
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
pub extern "system" fn CertCreateContext(ty: u32, encoding: u32, pb: Ptr, cb: u32, flags: u32, para: Ptr) -> u64 {
    let pb = nt_types::wide(pb);
    let para = nt_types::wide(para);
    let mut on_free = None;
    if flags & CERT_CREATE_CONTEXT_NOCOPY_FLAG != 0 && para != 0 {
        let mut raw = [0u8; CertCreateContextPara::SIZE];
        ptr::read_bytes_into(GuestPtr::new(para), &mut raw);
        if let Some(p) = CertCreateContextPara::read_from(&raw)
            && p.cb_size as usize >= core::mem::offset_of!(CertCreateContextPara, pv_free)
            && p.pfn_free != 0
        {
            let whole = p.cb_size as usize >= CertCreateContextPara::SIZE;
            on_free = Some((
                nt_types::wide(p.pfn_free),
                if whole && p.pv_free != 0 { nt_types::wide(p.pv_free) } else { pb },
            ));
        }
    }
    let failed = |e: u32| {
        if let Some((f, a)) = on_free {
            ptr::call1(f, a);
        }
        fail(e, 0)
    };
    match ty {
        CERT_STORE_CERTIFICATE_CONTEXT => {}
        CERT_STORE_CRL_CONTEXT | CERT_STORE_CTL_CONTEXT => return failed(status::ERROR_NOT_SUPPORTED),
        _ => return failed(status::E_INVALIDARG),
    }
    if encoding & X509_ASN_ENCODING == 0 || pb == 0 || cb as usize > MAX_BLOB {
        return failed(status::E_INVALIDARG);
    }
    let Some(der) = copy_in(pb, cb as usize) else { return failed(status::ERROR_NOT_ENOUGH_MEMORY) };
    if Cert::parse(&der).is_err() {
        return failed(status::CRYPT_E_ASN1_BADTAG);
    }
    match create_context(der, Vec::new_in(ProcessHeap::new()), on_free) {
        Some(c) => c,
        None => failed(status::ERROR_NOT_ENOUGH_MEMORY),
    }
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
pub extern "system" fn CertAddCertificateContextToStore(store: Ptr, ctx: Ptr, disposition: u32, out: Ptr) -> i32 {
    let store = nt_types::wide(store);
    let ctx = nt_types::wide(ctx);
    let out = nt_types::wide(out);
    if out != 0 {
        ptr::write_ptr(out, 0);
    }
    if store == 0 || !(CERT_STORE_ADD_NEW..=CERT_STORE_ADD_NEWER_INHERIT_PROPERTIES).contains(&disposition) {
        return fail(status::E_INVALIDARG, 0);
    }
    let Some(der) = context_cert(ctx) else { return fail(status::E_INVALIDARG, 0) };
    let Ok(cert) = Cert::parse(&der) else { return fail(status::CRYPT_E_ASN1_BADTAG, 0) };
    let not_before = cert.not_before;
    let Some(mut new_props) = props_of(ctx) else { return fail(status::ERROR_NOT_ENOUGH_MEMORY, 0) };
    let Some(der_copy) = copy_slice(&der) else { return fail(status::ERROR_NOT_ENOUGH_MEMORY, 0) };
    let r = STORES.with(store, |s| -> Result<Option<u64>, u32> {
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
        if out == 0 {
            return Ok(None);
        }
        let c = s.context(i, store).ok_or(status::ERROR_NOT_ENOUGH_MEMORY)?;
        s.refs[i] += 1;
        Ok(Some(c))
    });
    match r {
        None => fail(status::E_INVALIDARG, 0),
        Some(Err(e)) => fail(e, 0),
        Some(Ok(c)) => {
            if let Some(c) = c {
                ptr::write_ptr(out, c);
            }
            1
        }
    }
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
pub extern "system" fn CertSetCertificateContextProperty(ctx: Ptr, id: u32, flags: u32, data: Ptr) -> i32 {
    let ctx = nt_types::wide(ctx);
    let data = nt_types::wide(data);
    if ctx == 0 || id == 0 {
        return fail(status::E_INVALIDARG, 0);
    }
    let key_prop = matches!(id, CERT_KEY_PROV_HANDLE_PROP_ID | CERT_KEY_PROV_INFO_PROP_ID | CERT_KEY_CONTEXT_PROP_ID);
    if key_prop && data != 0 {
        return fail(status::ERROR_NOT_SUPPORTED, 0);
    }
    let value = if data == 0 {
        None
    } else {
        let v = match id {
            CERT_KEY_SPEC_PROP_ID => copy_in(data, 4),
            CERT_DATE_STAMP_PROP_ID => copy_in(data, 8),
            _ => {
                let b = GuestPtr::<CryptBlob>::new(data).read();
                let n = b.cb_data as usize;
                if n > MAX_BLOB || (n != 0 && b.pb_data == 0) {
                    return fail(status::E_INVALIDARG, 0);
                }
                copy_in(nt_types::wide(b.pb_data), n)
            }
        };
        match v {
            Some(v) => Some(v),
            None => return fail(status::ERROR_NOT_ENOUGH_MEMORY, 0),
        }
    };
    let store = store_of(ctx);
    let persist = flags & (CERT_SET_PROPERTY_INHIBIT_PERSIST_FLAG | CERT_SET_PROPERTY_IGNORE_PERSIST_ERROR_FLAG) == 0;
    let r = STORES.with(store, |s| -> Result<(), u32> {
        let i = s.index_of(ctx).ok_or(status::E_INVALIDARG)?;
        if s.kind == Kind::System && persist {
            return Err(status::ERROR_NOT_SUPPORTED);
        }
        if set_prop(&mut s.certs[i].props, id, value) { Ok(()) } else { Err(status::ERROR_NOT_ENOUGH_MEMORY) }
    });
    match r {
        Some(Ok(())) => 1,
        Some(Err(e)) => fail(e, 0),
        None => fail(status::E_INVALIDARG, 0),
    }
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
    ctx: Ptr,
    flags: u32,
    params: Ptr,
    out_key: Ptr,
    _out_spec: Ptr,
    _out_free: Ptr,
) -> i32 {
    let ctx = nt_types::wide(ctx);
    let params = nt_types::wide(params);
    let out_key = nt_types::wide(out_key);
    if ctx == 0 || out_key == 0 {
        return fail(status::E_INVALIDARG, 0);
    }
    if (flags & CRYPT_ACQUIRE_NCRYPT_KEY_FLAGS_MASK).count_ones() > 1 {
        return fail(status::E_INVALIDARG, 0);
    }
    if params != 0 && flags & CRYPT_ACQUIRE_WINDOW_HANDLE_FLAG == 0 {
        return fail(status::E_INVALIDARG, 0);
    }
    if context_cert(ctx).is_none() {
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
pub extern "system" fn PFXExportCertStoreEx(store: Ptr, pfx: Ptr, _password: Ptr, para: Ptr, flags: u32) -> i32 {
    let store = nt_types::wide(store);
    let pfx = nt_types::wide(pfx);
    let para = nt_types::wide(para);
    if pfx == 0 || flags & PKCS12_EXPORT_RESERVED_MASK != 0 || (para != 0 && flags & PKCS12_PROTECT_TO_DOMAIN_SIDS == 0)
    {
        return fail(status::E_INVALIDARG, 0);
    }
    let Some(any) = STORES.with(store, |s| s.certs.iter().any(|e| !e.gone)) else {
        return fail(status::E_INVALIDARG, 0);
    };
    if any && flags & REPORT_NO_PRIVATE_KEY != 0 {
        return fail(CRYPT_E_NO_KEY_PROPERTY, 0);
    }
    fail(status::ERROR_NOT_SUPPORTED, 0)
}
