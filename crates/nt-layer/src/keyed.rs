//! Keyed events (M11, D978): `NtCreateKeyedEvent`, `NtOpenKeyedEvent`,
//! `NtWaitForKeyedEvent` and `NtReleaseKeyedEvent`, as native run
//! 50316184658 shows them on Windows 26100.
//!
//! - A keyed event has no state a program can see beyond pairing: a wait
//!   with key K pairs with a release with key K. Whichever comes first
//!   queues and blocks until the other comes or its timeout passes; one that
//!   timed out leaves nothing behind (observed). Parties pair first in,
//!   first out (inferred).
//! - A NULL handle names the system's keyed event,
//!   `\KernelObjects\CritSecOutOfMemoryEvent` (observed). minwine keeps one
//!   per process, which pairs the same threads as Windows' one per system
//!   because Windows pairs only threads of the same process (inferred:
//!   ReactOS and Windows Internals, not observed).
//! - A blocked party waits for an engine event of its own outside the
//!   NT-layer lock, as every wait does (D69, D243), so alerts, user APCs,
//!   timeouts and process exit end it the way they end the other waits.

use std::sync::{Arc, Mutex};

use nt_abi::{NtReply, ObjectAttributes};
use nt_types::file::OBJ_CASE_INSENSITIVE;
use nt_types::file::access::{MAXIMUM_ALLOWED, READ_CONTROL};
use nt_types::sync::{OBJ_OPENIF, keyed_event as ke};
use nt_types::{Handle, NtStatus};

use crate::sync::{SyncBackend, SyncObject};
use crate::waits::{Named, Use, WaitOp, new_entry, object_name};
use crate::{CallCtx, NtLayer, Object};

/// A keyed event, as handles see it.
#[derive(Debug, Default)]
pub struct KeyedEvent {
    /// The full NT name, for a named one.
    pub name: Option<String>,
    /// The parties waiting for a partner, oldest first.
    queue: Mutex<Vec<Party>>,
}

/// A thread blocked in a wait (`release` false) or a release (true).
#[derive(Debug)]
struct Party {
    key: u64,
    release: bool,
    /// Set by the partner that takes this party off the queue.
    done: SyncObject,
}

impl KeyedEvent {
    fn queue(&self) -> std::sync::MutexGuard<'_, Vec<Party>> {
        self.queue.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Parties queued now (for tests).
    pub fn queued(&self) -> usize {
        self.queue().len()
    }
}

/// The access the system keyed event grants a program: wait, wake and
/// `READ_CONTROL`. Observed: `KEYEDEVENT_ALL_ACCESS | SYNCHRONIZE` is
/// `STATUS_ACCESS_DENIED`; which rights besides are granted is inferred.
const SYSTEM_GRANTS: u32 = ke::WAIT | ke::WAKE | READ_CONTROL;

/// `NtCreateKeyedEvent`.
pub(crate) fn create(
    b: &mut NtLayer,
    handle_out: guest_mem::GuestPtr<Handle>,
    access: u32,
    object: Option<&ObjectAttributes>,
) -> Result<NtReply, NtStatus> {
    let attributes = object.map_or(0, |o| o.attributes);
    let name = match object {
        Some(o) => object_name(b, o, Use::Create)?,
        None => None,
    };
    let granted = ke::MAPPING.map(access);
    if let Some(n) = &name
        && let Some(existing) = b.names.find(n, attributes & OBJ_CASE_INSENSITIVE != 0)
    {
        if attributes & OBJ_OPENIF == 0 {
            return Err(NtStatus::OBJECT_NAME_COLLISION);
        }
        let Named::KeyedEvent(k) = existing else { return Err(NtStatus::OBJECT_TYPE_MISMATCH) };
        let handle = b.handles.insert_entry(new_entry(Object::KeyedEvent(k), granted, attributes))?;
        return Ok(NtReply::Handle { status: NtStatus::OBJECT_NAME_EXISTS, handle, handle_out, extra: Vec::new() });
    }
    let k = Arc::new(KeyedEvent { name: name.clone(), queue: Mutex::default() });
    let handle = b.handles.insert_entry(new_entry(Object::KeyedEvent(k.clone()), granted, attributes))?;
    if let Some(n) = &name
        && let Err(s) = b.names.insert(n, Named::KeyedEvent(k))
    {
        let _ = b.handles.remove(handle);
        return Err(s);
    }
    Ok(NtReply::Handle { status: NtStatus::SUCCESS, handle, handle_out, extra: Vec::new() })
}

/// Is `oa` the system keyed event's name?
fn names_system(oa: &ObjectAttributes) -> bool {
    let Some(units) = oa.name.as_deref() else { return false };
    if oa.root != Handle::NULL {
        return false;
    }
    let name = String::from_utf16_lossy(units);
    if oa.attributes & OBJ_CASE_INSENSITIVE != 0 {
        name.eq_ignore_ascii_case(ke::SYSTEM_NAME)
    } else {
        name == ke::SYSTEM_NAME
    }
}

/// `NtOpenKeyedEvent`: the system keyed event by its name, or a named one
/// of this process.
pub(crate) fn open(
    b: &mut NtLayer,
    handle_out: guest_mem::GuestPtr<Handle>,
    access: u32,
    object: &ObjectAttributes,
) -> Result<NtReply, NtStatus> {
    if names_system(object) {
        let granted = if access & MAXIMUM_ALLOWED != 0 {
            SYSTEM_GRANTS
        } else {
            let g = ke::MAPPING.map(access);
            if g & !SYSTEM_GRANTS != 0 {
                return Err(NtStatus::ACCESS_DENIED);
            }
            g
        };
        let k = b.keyed_system.clone();
        let handle = b.handles.insert_entry(new_entry(Object::KeyedEvent(k), granted, object.attributes))?;
        return Ok(NtReply::Handle { status: NtStatus::SUCCESS, handle, handle_out, extra: Vec::new() });
    }
    let name = object_name(b, object, Use::Open)?.ok_or(NtStatus::OBJECT_PATH_SYNTAX_BAD)?;
    let found =
        b.names.find(&name, object.attributes & OBJ_CASE_INSENSITIVE != 0).ok_or(NtStatus::OBJECT_NAME_NOT_FOUND)?;
    let Named::KeyedEvent(k) = found else { return Err(NtStatus::OBJECT_TYPE_MISMATCH) };
    let granted = ke::MAPPING.map(access);
    let handle = b.handles.insert_entry(new_entry(Object::KeyedEvent(k), granted, object.attributes))?;
    Ok(NtReply::Handle { status: NtStatus::SUCCESS, handle, handle_out, extra: Vec::new() })
}

/// The keyed event behind `h` with `needed` access: NULL is the system's;
/// a pseudo-handle or another type is `STATUS_OBJECT_TYPE_MISMATCH`, a
/// handle that is not open `STATUS_INVALID_HANDLE`, missing access
/// `STATUS_ACCESS_DENIED` (all observed).
fn keyed_of(b: &NtLayer, h: Handle, needed: u32) -> Result<Arc<KeyedEvent>, NtStatus> {
    if h == Handle::NULL {
        return Ok(b.keyed_system.clone());
    }
    if h.is_pseudo() {
        return Err(NtStatus::OBJECT_TYPE_MISMATCH);
    }
    let e = b.handles.get(h)?;
    let Object::KeyedEvent(k) = &e.object else { return Err(NtStatus::OBJECT_TYPE_MISMATCH) };
    if e.access.0 & needed != needed {
        return Err(NtStatus::ACCESS_DENIED);
    }
    Ok(k.clone())
}

/// What a wait or release comes to under the NT-layer lock.
#[derive(Debug)]
pub enum Prepared {
    /// A partner was queued: both are done.
    Paired,
    /// Queued: block for a partner.
    Block(KeyedOp),
}

/// `NtWaitForKeyedEvent` (`release` false) and `NtReleaseKeyedEvent`: pair
/// with the oldest party of the other kind on the same key, or queue. The
/// key and the timeout were checked by the decoder (D978's order).
pub(crate) fn prepare(
    b: &NtLayer,
    ctx: &CallCtx,
    release: bool,
    h: Handle,
    key: u64,
    alertable: bool,
    timeout: Option<i64>,
) -> Result<Prepared, NtStatus> {
    let k = keyed_of(b, h, if release { ke::WAKE } else { ke::WAIT })?;
    let mut q = k.queue();
    if let Some(i) = q.iter().position(|p| p.key == key && p.release != release) {
        let p = q.remove(i);
        // Set under the queue lock: a party that finds itself gone from the
        // queue after its wait ended knows its partner came.
        let _ = b.engine.set_event(&p.done);
        return Ok(Prepared::Paired);
    }
    let done = b.engine.create_event(false, false).map_err(|_| NtStatus::INSUFFICIENT_RESOURCES)?;
    q.push(Party { key, release, done: done.clone() });
    drop(q);
    let mut wait = WaitOp::new(b.engine.clone(), vec![done.clone()], false, ctx.tid, crate::waits::timeout(timeout));
    wait.alertable = alertable;
    Ok(Prepared::Block(KeyedOp { wait, event: k, done }))
}

/// A queued wait or release, blocking outside the NT-layer lock.
#[derive(Debug)]
pub struct KeyedOp {
    wait: WaitOp,
    event: Arc<KeyedEvent>,
    done: SyncObject,
}

impl KeyedOp {
    /// Block for a partner; `None` if the thread's waits were cancelled.
    /// A wait that ended without its partner (a timeout, an alert, a user
    /// APC, cancellation) leaves the queue; one whose partner took it off
    /// the queue as it ended is a success.
    pub fn run(&self) -> Option<NtReply> {
        let r = self.wait.run();
        if matches!(r, Some(NtReply::Status(NtStatus::SUCCESS))) {
            return r;
        }
        let mut q = self.event.queue();
        match q.iter().position(|p| p.done == self.done) {
            Some(i) => {
                q.remove(i);
                r
            }
            None => r.map(|_| NtReply::Status(NtStatus::SUCCESS)),
        }
    }
}
