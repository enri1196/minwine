//! Certificate contexts: what crypt32 does with a `PCCERT_CONTEXT` of the
//! program's ([`Context`]), and a reference to one that is given back when it
//! drops ([`CertRef`]).

use alloc::vec::Vec;

use guest_common::field;
use nt_types::abi::CertContext;

use crate::handle::HCertStore;
use crate::imports::ProcessHeap;
use crate::ptr::{GuestPtr, GuestSlice};
use crate::{Bytes, MAX_BLOB, Props, STORES, copy_in, copy_slice, dispose};

/// A `PCCERT_CONTEXT`. The program may pass any address, so each of these
/// asks the store that the context names whether it is one of its own.
pub(crate) trait Context: Copy {
    /// The store the context names.
    fn store(self) -> HCertStore;
    /// Its encoded certificate, copied; `None` for NULL and for a context
    /// without one.
    fn certificate(self) -> Option<Bytes>;
    /// Property `id` of its store entry, copied.
    fn property(self, id: u32) -> Option<Bytes>;
    /// The properties of its store entry, copied (none for a context that is
    /// not one of ours); `None` without memory.
    fn properties(self) -> Option<Props>;
    /// One more reference to it.
    fn duplicate(self) -> CertRef;
}

impl Context for GuestPtr<CertContext> {
    fn store(self) -> HCertStore {
        HCertStore::from_wide(nt_types::wide(field!(self, CertContext.h_cert_store).read()))
    }

    fn certificate(self) -> Option<Bytes> {
        if self.is_null() {
            return None;
        }
        let c = self.read();
        let n = c.cb_cert_encoded as usize;
        if n > MAX_BLOB || c.pb_cert_encoded == 0 {
            return None;
        }
        copy_in(GuestSlice::new(GuestPtr::new(nt_types::wide(c.pb_cert_encoded)), n))
    }

    fn property(self, id: u32) -> Option<Bytes> {
        let store = self.store();
        let mut stores = STORES.lock();
        let s = stores.get(store)?;
        s.certs[s.index_of(self)?].prop(id).and_then(copy_slice)
    }

    fn properties(self) -> Option<Props> {
        let store = self.store();
        let mut stores = STORES.lock();
        let Some(s) = stores.get(store) else { return Some(Vec::new_in(ProcessHeap::new())) };
        s.certs[s.index_of(self)?].copy_props()
    }

    fn duplicate(self) -> CertRef {
        let store = self.store();
        let mut stores = STORES.lock();
        if let Some(s) = stores.get(store)
            && let Some(i) = s.index_of(self)
        {
            s.refs[i] += 1;
        }
        CertRef(self)
    }
}

/// A counted reference to a context, given back when it drops: the last one
/// of a closed store frees the store. The drop locks [`STORES`], and may call
/// the program's `pfnFree`, so a `CertRef` never drops while the table is
/// locked.
#[must_use = "the reference is given back when it drops"]
pub(crate) struct CertRef(GuestPtr<CertContext>);

impl CertRef {
    /// The reference to `ctx` that the program hands over, which is not NULL.
    pub(crate) fn from_raw(ctx: GuestPtr<CertContext>) -> CertRef {
        CertRef(ctx)
    }

    /// The context, still referenced: for the program, which gives the
    /// reference back with `CertFreeCertificateContext`.
    pub(crate) fn into_raw(self) -> GuestPtr<CertContext> {
        let ctx = self.0;
        core::mem::forget(self);
        ctx
    }

    pub(crate) fn context(&self) -> GuestPtr<CertContext> {
        self.0
    }
}

impl Drop for CertRef {
    fn drop(&mut self) {
        let store = self.0.store();
        {
            let mut stores = STORES.lock();
            let Some(s) = stores.get(store) else { return };
            if let Some(i) = s.index_of(self.0) {
                s.refs[i] = s.refs[i].saturating_sub(1);
            }
            if s.open || s.in_use() {
                return;
            }
        }
        if let Some(s) = STORES.remove(store) {
            dispose(s);
        }
    }
}
