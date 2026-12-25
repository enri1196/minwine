//! Reserve objects (D1301): one user APC or one completion packet that can be
//! queued without memory being found for it (phnt's comments of
//! `NtAllocateReserveObject` and `NtSetIoCompletionEx`).
//!
//! A reserve is in use while what it backs is queued. A port the family
//! shares does not say which of its packets are left, so there a reserve is
//! never in use (`limit reserve-shared-port`).

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use guest_mem::GuestPtr;
use nt_abi::{NtReply, ObjectAttributes};
use nt_types::file::OBJ_CASE_INSENSITIVE;
use nt_types::sync::memory_reserve;
use nt_types::{Handle, NtStatus};

use super::{BaseObject, names, reply};
use crate::sync::{Packet, SyncError, SyncObject};
use crate::waits::Named;
use crate::{NtLayer, Object};

/// A reserve object.
#[derive(Debug)]
pub struct Reserve {
    pub name: Option<String>,
    pub backs: Backs,
}

/// What a reserve backs.
#[derive(Debug)]
pub enum Backs {
    /// A user APC, known in its thread's queue by this source.
    Apc(u64),
    /// A packet: the port it was last queued on, and its number there.
    Packet(Mutex<Option<(SyncObject, u64)>>),
}

/// The first source of a reserve's APC: a timer's are its set generations,
/// which count from 1.
const FIRST_SOURCE: u64 = 1 << 63;

/// `NtAllocateReserveObject`. The handle has every right, as phnt has it seen.
/// No call opens one by its name, so a name in use is a collision whatever the
/// attributes say (inferred).
pub(super) fn create(
    b: &mut NtLayer,
    handle_out: GuestPtr<Handle>,
    object: Option<&ObjectAttributes>,
    kind: u32,
) -> Result<NtReply, NtStatus> {
    static NEXT: AtomicU64 = AtomicU64::new(FIRST_SOURCE);
    let backs = match kind {
        memory_reserve::USER_APC => Backs::Apc(NEXT.fetch_add(1, Ordering::Relaxed)),
        memory_reserve::IO_COMPLETION => Backs::Packet(Mutex::new(None)),
        _ => return Err(NtStatus::INVALID_PARAMETER),
    };
    let attributes = object.map_or(0, |o| o.attributes);
    let name = match object {
        Some(o) => names::object_name(b, o)?,
        None => None,
    };
    if name.as_ref().is_some_and(|n| b.names.find(n, attributes & OBJ_CASE_INSENSITIVE != 0).is_some()) {
        return Err(NtStatus::OBJECT_NAME_COLLISION);
    }
    let o = Arc::new(BaseObject::Reserve(Reserve { name: name.clone(), backs }));
    if let Some(name) = &name {
        b.names.insert(name, Named::Base(o.clone()))?;
    }
    reply(b, NtStatus::SUCCESS, o, memory_reserve::ALL_ACCESS, attributes, handle_out)
}

/// The reserve behind `h`, whose handle needs the right to use it.
fn reserve_of(b: &NtLayer, h: Handle) -> Result<Arc<BaseObject>, NtStatus> {
    if h.is_pseudo() {
        return Err(NtStatus::OBJECT_TYPE_MISMATCH);
    }
    let e = b.handles.get(h)?;
    let Object::Base(o) = &e.object else { return Err(NtStatus::OBJECT_TYPE_MISMATCH) };
    if !matches!(&**o, BaseObject::Reserve(_)) {
        return Err(NtStatus::OBJECT_TYPE_MISMATCH);
    }
    if e.access.0 & memory_reserve::USE == 0 {
        return Err(NtStatus::ACCESS_DENIED);
    }
    Ok(o.clone())
}

/// The source of the APC that the reserve behind `h` backs.
pub(crate) fn apc_source(b: &NtLayer, h: Handle) -> Result<u64, NtStatus> {
    match &*reserve_of(b, h)? {
        BaseObject::Reserve(Reserve { backs: Backs::Apc(source), .. }) => Ok(*source),
        _ => Err(NtStatus::OBJECT_TYPE_MISMATCH),
    }
}

/// `NtSetIoCompletionEx`: queue `packet` on `port` with the reserve behind
/// `h`, whose last packet must have been removed.
pub(crate) fn post(b: &NtLayer, port: &SyncObject, h: Handle, packet: Packet) -> Result<(), NtStatus> {
    let o = reserve_of(b, h)?;
    let BaseObject::Reserve(Reserve { backs: Backs::Packet(last), .. }) = &*o else {
        return Err(NtStatus::OBJECT_TYPE_MISMATCH);
    };
    let mut last = last.lock().unwrap_or_else(PoisonError::into_inner);
    if last.as_ref().is_some_and(|(port, n)| b.engine.queued(port, *n)) {
        return Err(NtStatus::INVALID_PARAMETER_2);
    }
    match b.engine.post_numbered(port, packet, true) {
        Ok(n) => {
            *last = n.map(|n| (port.clone(), n));
            Ok(())
        }
        Err(SyncError::Overflow) => Err(NtStatus::INSUFFICIENT_RESOURCES),
        Err(_) => Err(NtStatus::INVALID_HANDLE),
    }
}
