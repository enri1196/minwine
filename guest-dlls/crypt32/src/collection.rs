//! Collection stores' siblings (D954): `CertAddStoreToCollection`.
//!
//! A collection holds copies of its siblings' certificates (and their
//! properties), taken when a sibling is added and again before each find
//! or enumeration, so a certificate added to a sibling later is seen too.
//! Its contexts are the collection's own (`hCertStore` is the collection,
//! inferred). A sibling closed by its caller keeps its certificates in the
//! collection: Learn's collection holds its own reference to a sibling.
//! Siblings are taken highest priority first (Learn's `dwPriority`).

use alloc::vec::Vec;
use nt_types::Ptr;

use certs::status;

use crate::imports::ProcessHeap;
use crate::{Bytes, Entry, Kind, Props, STORES, copy_slice, fail};

/// How deep collections of collections are followed.
const MAX_DEPTH: u32 = 8;

/// One sibling entry copied out: its index, certificate and properties.
type Copied = Vec<(usize, Bytes, Props), ProcessHeap>;

/// Copies of store `h`'s live entries, `None` if `h` is not a store or
/// memory ran out.
fn copy_entries(h: u64) -> Option<Copied> {
    STORES
        .with(h, |s| {
            let mut out: Copied = Vec::new_in(ProcessHeap::new());
            for (i, e) in s.certs.iter().enumerate() {
                if e.gone {
                    continue;
                }
                let cert = copy_slice(&e.cert)?;
                let mut props: Props = Vec::new_in(ProcessHeap::new());
                props.try_reserve_exact(e.props.len()).ok()?;
                for (id, v) in &e.props {
                    props.push((*id, copy_slice(v)?));
                }
                out.try_reserve(1).ok()?;
                out.push((i, cert, props));
            }
            Some(out)
        })
        .flatten()
}

/// Bring collection `h`'s copies up to date with its siblings (nothing for
/// another kind of store).
pub(crate) fn sync(h: u64) {
    sync_depth(h, 0);
}

fn sync_depth(h: u64, depth: u32) {
    let sibs = STORES.with(h, |s| {
        if s.kind != Kind::Collection || s.siblings.is_empty() {
            return None;
        }
        let mut v: Vec<(u64, u32), ProcessHeap> = Vec::new_in(ProcessHeap::new());
        v.try_reserve_exact(s.siblings.len()).ok()?;
        v.extend_from_slice(&s.siblings);
        Some(v)
    });
    let Some(Some(mut sibs)) = sibs else { return };
    sibs.sort_by_key(|a| core::cmp::Reverse(a.1));
    for (sib, _) in sibs {
        if depth < MAX_DEPTH {
            sync_depth(sib, depth + 1);
        }
        let Some(copied) = copy_entries(sib) else { continue };
        STORES.with(h, |c| {
            for (i, cert, props) in copied {
                if c.mirrors.contains(&(sib, i)) {
                    continue;
                }
                if c.mirrors.try_reserve(1).is_err() {
                    break;
                }
                if c.push(Entry { cert, props, gone: false }).is_none() {
                    break;
                }
                c.mirrors.push((sib, i));
            }
        });
    }
}

/// `BOOL CertAddStoreToCollection(HCERTSTORE hCollectionStore, HCERTSTORE
/// hSiblingStore, DWORD dwUpdateFlags, DWORD dwPriority)` (Learn, D954):
/// the sibling's certificates join the collection. A store that is not a
/// collection, or a sibling that is not a store, is `E_INVALIDARG`
/// (inferred). `dwUpdateFlags` only matters for writes, which a collection
/// does not take (`limit crypt32-store-writes`).
#[unsafe(no_mangle)]
pub extern "system" fn CertAddStoreToCollection(coll: Ptr, sibling: Ptr, _update: u32, priority: u32) -> i32 {
    let coll = nt_types::wide(coll);
    let sibling = nt_types::wide(sibling);
    if coll == sibling || STORES.with(sibling, |_| ()).is_none() {
        return fail(status::E_INVALIDARG, 0);
    }
    let added = STORES.with(coll, |s| {
        if s.kind != Kind::Collection {
            return Err(status::E_INVALIDARG);
        }
        if s.siblings.iter().any(|&(h, _)| h == sibling) {
            return Ok(());
        }
        s.siblings.try_reserve(1).map_err(|_| status::ERROR_NOT_ENOUGH_MEMORY)?;
        s.siblings.push((sibling, priority));
        Ok(())
    });
    match added {
        None => fail(status::E_INVALIDARG, 0),
        Some(Err(e)) => fail(e, 0),
        Some(Ok(())) => {
            sync(coll);
            1
        }
    }
}
