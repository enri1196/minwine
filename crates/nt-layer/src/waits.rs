//! Events, mutexes and semaphores, waits and the named-object namespace
//! (M6, D69, D74, D75): NT semantics over the sync engine ([`crate::sync`]).
//!
//! - A handle holds a [`SyncHandle`]: the engine object and its NT name.
//!   Mutex owners are the calling thread's synthetic id.
//! - A wait resolves its handles under the broker lock and returns a
//!   [`Blocking`] wait, which the gateway runs after releasing the lock
//!   (D69). Threads and the process are waitable through engine events;
//!   synchronous file objects are always signaled, as a synchronous file
//!   object's event is between operations; an asynchronous one has its own
//!   event (D260).
//! - The unified wait contract (D243): a [`WaitOp`] is the resolved NT
//!   objects, then any runtime [`ReadySource`]s its owning task appends
//!   ([`WaitOp::add_ready`]), waited for in one engine wait. Wait-any
//!   takes the lowest signaled index; wait-all takes everything in one
//!   step. An alertable wait ends with `STATUS_ALERTED` on an alert (Task
//!   07 turns that into APC delivery). `NtSignalAndWaitForSingleObject`
//!   signals and queues its wait in one engine step.
//! - Named objects live in two flat directories, the global
//!   `\BaseNamedObjects` and the session's `\Sessions\1\BaseNamedObjects`
//!   (kernelbase maps `Global\` and `Local\` names onto them, D75). There
//!   are no directory objects: `RootDirectory` must be NULL. Names are
//!   case-sensitive unless `OBJ_CASE_INSENSITIVE` is given.

use std::collections::HashMap;
use std::sync::{Arc, Weak};

use guest_mem::to_bytes;
use nt_abi::{EventOp, NtReply, ObjectAttributes, Output, SyncKind, SyncParams};
use nt_types::abi::{
    ClientId, EventBasicInformation, MutantBasicInformation, MutantOwnerInformation, Plain, SemaphoreBasicInformation,
};
use nt_types::file::{OBJ_CASE_INSENSITIVE, OBJ_INHERIT, access::SYNCHRONIZE};
use nt_types::sync::{self, Mapping, event, mutant, semaphore, timer};
use nt_types::{Handle, NtStatus};

use crate::base::BaseObject;
use crate::base::names::{Known, TRIES, catalog_name, full_name, object_at};
pub(crate) use crate::base::names::{Use, object_name};
use crate::family::{Family, Guard, ObjId, ObjState};
use crate::handles::Entry;
use crate::sync::{
    Engine, MAX_WAIT_OBJECTS, ReadySource, Signal, SyncBackend, SyncError, SyncObject, Timeout, WaitSpec, Woken,
};
use crate::{Access, CallCtx, NtLayer, Object};

/// An event, mutex, semaphore or timer, as handles see it.
#[derive(Debug)]
pub struct SyncHandle {
    pub kind: SyncKind,
    pub obj: SyncObject,
    /// The full NT name (`\BaseNamedObjects\x`), for named objects.
    pub name: Option<String>,
    /// A timer's own state beside its event (D253); `None` for the others.
    pub(crate) timer: Option<std::sync::Mutex<crate::timers::TimerState>>,
}

/// Most named objects at once (plan §8, invariant 5).
pub const MAX_NAMES: usize = 1 << 16;

/// A named object: events, mutexes, semaphores and sections share one
/// namespace (D170).
#[derive(Clone, Debug)]
pub(crate) enum Named {
    Sync(Arc<SyncHandle>),
    Section(Arc<crate::sections::SectionObject>),
    Port(Arc<crate::ports::PortObject>),
    Job(Arc<crate::jobs::Job>),
    /// A shared GPU object (D938).
    GpuShared(Arc<crate::gpushare::SharedGpuObject>),
    /// A keyed event (D978).
    KeyedEvent(Arc<crate::keyed::KeyedEvent>),
    /// An object directory or symbolic link (D1300).
    Base(Arc<crate::base::BaseObject>),
}

impl Named {
    /// The object, as a handle has it.
    pub(crate) fn object(self) -> Object {
        match self {
            Named::Sync(o) => Object::Sync(o),
            Named::Section(o) => Object::Section(o),
            Named::Port(o) => Object::IoCompletion(o),
            Named::Job(o) => Object::Job(o),
            Named::GpuShared(o) => Object::GpuShared(o),
            Named::KeyedEvent(o) => Object::KeyedEvent(o),
            Named::Base(o) => Object::Base(o),
        }
    }
}

/// A namespace entry, held weakly.
#[derive(Debug)]
enum WeakNamed {
    Sync(Weak<SyncHandle>),
    Section(Weak<crate::sections::SectionObject>),
    Port(Weak<crate::ports::PortObject>),
    Job(Weak<crate::jobs::Job>),
    GpuShared(Weak<crate::gpushare::SharedGpuObject>),
    KeyedEvent(Weak<crate::keyed::KeyedEvent>),
    Base(Weak<crate::base::BaseObject>),
}

impl WeakNamed {
    fn upgrade(&self) -> Option<Named> {
        match self {
            WeakNamed::Sync(w) => w.upgrade().map(Named::Sync),
            WeakNamed::Section(w) => w.upgrade().map(Named::Section),
            WeakNamed::Port(w) => w.upgrade().map(Named::Port),
            WeakNamed::Job(w) => w.upgrade().map(Named::Job),
            WeakNamed::GpuShared(w) => w.upgrade().map(Named::GpuShared),
            WeakNamed::KeyedEvent(w) => w.upgrade().map(Named::KeyedEvent),
            WeakNamed::Base(w) => w.upgrade().map(Named::Base),
        }
    }

    fn alive(&self) -> bool {
        match self {
            WeakNamed::Sync(w) => w.strong_count() > 0,
            WeakNamed::Section(w) => w.strong_count() > 0,
            WeakNamed::Port(w) => w.strong_count() > 0,
            WeakNamed::Job(w) => w.strong_count() > 0,
            WeakNamed::GpuShared(w) => w.strong_count() > 0,
            WeakNamed::KeyedEvent(w) => w.strong_count() > 0,
            WeakNamed::Base(w) => w.strong_count() > 0,
        }
    }
}

/// The named objects: weak, so an object goes away with its last handle.
#[derive(Debug, Default)]
pub struct Names {
    map: HashMap<String, WeakNamed>,
}

impl Names {
    pub(crate) fn find(&self, name: &str, case_insensitive: bool) -> Option<Named> {
        if let Some(h) = self.map.get(name).and_then(WeakNamed::upgrade) {
            return Some(h);
        }
        if !case_insensitive {
            return None;
        }
        let upcase = |s: &str| s.encode_utf16().map(rtl::case::upcase).collect::<Vec<u16>>();
        let up = upcase(name);
        self.map.iter().filter(|(k, _)| upcase(k) == up).find_map(|(_, w)| w.upgrade())
    }

    pub(crate) fn insert(&mut self, name: &str, h: Named) -> Result<(), NtStatus> {
        if self.map.len() >= MAX_NAMES {
            self.map.retain(|_, w| w.alive());
            if self.map.len() >= MAX_NAMES {
                return Err(NtStatus::INSUFFICIENT_RESOURCES);
            }
        }
        let weak = match &h {
            Named::Sync(s) => WeakNamed::Sync(Arc::downgrade(s)),
            Named::Section(s) => WeakNamed::Section(Arc::downgrade(s)),
            Named::Port(p) => WeakNamed::Port(Arc::downgrade(p)),
            Named::Job(j) => WeakNamed::Job(Arc::downgrade(j)),
            Named::GpuShared(o) => WeakNamed::GpuShared(Arc::downgrade(o)),
            Named::KeyedEvent(k) => WeakNamed::KeyedEvent(Arc::downgrade(k)),
            Named::Base(o) => WeakNamed::Base(Arc::downgrade(o)),
        };
        self.map.insert(name.to_string(), weak);
        Ok(())
    }

    /// The objects there are, by full name.
    pub(crate) fn all(&self) -> impl Iterator<Item = (&str, Named)> {
        self.map.iter().filter_map(|(name, w)| Some((name.as_str(), w.upgrade()?)))
    }

    /// The object stays, but not under `name`.
    pub(crate) fn forget(&mut self, name: &str) {
        self.map.remove(name);
    }
}

/// A name in the family catalog (D273), as a local named object. `None` without
/// a family or the name; `STATUS_OBJECT_TYPE_MISMATCH` for another kind of
/// object.
fn family_find(b: &mut NtLayer, name: &str, ci: bool) -> Result<Option<Named>, NtStatus> {
    let Some(fam) = b.engine.family().cloned() else { return Ok(None) };
    let units = catalog_name(name);
    let h = {
        let g = fam.lock();
        let Some(fid) = fam.lookup_name(&g, &units, ci) else { return Ok(None) };
        take(b, &fam, &g, fid, name)?
    };
    entered(b, h).map(Some)
}

/// The family's event, mutex or semaphore `fid`, which was looked up as `name`
/// under the lock `g`: imported with a reference for this member under the same
/// hold, so that it cannot go away between being found and being referenced
/// (D1257). [`entered`] is to follow, without the lock.
fn take(b: &NtLayer, fam: &Family, g: &Guard<'_>, fid: ObjId, name: &str) -> Result<Arc<SyncHandle>, NtStatus> {
    let kind = match fam.state(g, fid) {
        Ok(ObjState::Event { .. }) if fam.mark(g, fid) == 0 => SyncKind::Event,
        Ok(ObjState::Mutex { .. }) => SyncKind::Mutant,
        Ok(ObjState::Semaphore { .. }) => SyncKind::Semaphore,
        // A section, a directory or a link; port names stay in their process
        // (D273).
        Ok(_) | Err(_) => return Err(NtStatus::OBJECT_TYPE_MISMATCH),
    };
    fam.add_ref(g, fid, fam.member());
    // The name it was given, which may differ in case.
    let name = full_name(name, &fam.name_and_text(g, fid).0);
    let obj = b.engine.import_with(g, fid).map_err(|_| NtStatus::INSUFFICIENT_RESOURCES)?;
    Ok(Arc::new(SyncHandle { kind, obj, name: Some(name), timer: None }))
}

/// Enter `h` in this process's table, so that later lookups find the same object.
fn entered(b: &mut NtLayer, h: Arc<SyncHandle>) -> Result<Named, NtStatus> {
    if let Some(name) = &h.name {
        b.names.insert(name, Named::Sync(h.clone()))?;
    }
    Ok(Named::Sync(h))
}

/// Enter this process's live named events, mutexes and semaphores in its
/// new family's catalog (D273), promoting each, and its named pagefile
/// sections (D532).
pub(crate) fn promote_names(b: &mut NtLayer, fam: &crate::family::Family) -> Result<(), NtStatus> {
    let named: Vec<(String, Arc<SyncHandle>)> = b
        .names
        .map
        .iter()
        .filter_map(|(k, w)| match w.upgrade() {
            Some(Named::Sync(s)) if s.kind != SyncKind::Timer => Some((k.clone(), s)),
            _ => None,
        })
        .collect();
    for (name, s) in named {
        let fid = b.engine.promote(&s.obj)?;
        let units = catalog_name(&name);
        let g = fam.lock();
        fam.insert_name(&g, &units, fid)?;
    }
    // Named pagefile sections with a file in `run/sections/` too (D532);
    // one backed by a memfd (no prefix directory) stays in this process.
    let sections: Vec<(String, Arc<crate::sections::SectionObject>)> = b
        .names
        .map
        .iter()
        .filter_map(|(k, w)| match w.upgrade() {
            Some(Named::Section(s)) => Some((k.clone(), s)),
            _ => None,
        })
        .collect();
    let fam = b.engine.family().cloned().ok_or(NtStatus::INTERNAL_ERROR)?;
    // Object directories and links (D1300), but not a private namespace that
    // was deleted.
    for (name, n) in b.names.all() {
        if let Named::Base(o) = n
            && o.path() == Some(name)
        {
            crate::base::names::enter(b, &o, false, |_, _, _| ())?;
        }
    }
    for (name, s) in sections {
        let units = catalog_name(&name);
        if s.core.enter_family(&fam, &units, false, |_, _| ())?.is_some() {
            return Err(NtStatus::OBJECT_NAME_COLLISION);
        }
    }
    Ok(())
}

/// The access mapping of a type.
pub(crate) fn mapping(kind: SyncKind) -> &'static Mapping {
    match kind {
        SyncKind::Event => &event::MAPPING,
        SyncKind::Mutant => &mutant::MAPPING,
        SyncKind::Semaphore => &semaphore::MAPPING,
        SyncKind::Timer => &timer::MAPPING,
    }
}

pub(crate) fn new_entry(object: Object, access: u32, attributes: u32) -> Entry {
    Entry { object, access: Access(access), inherit: attributes & OBJ_INHERIT != 0, protect: false }
}

/// `NtCreateEvent`, `NtCreateMutant`, `NtCreateSemaphore`, `NtCreateTimer`.
pub(crate) fn create(
    b: &mut NtLayer,
    ctx: &CallCtx,
    kind: SyncKind,
    handle_out: guest_mem::GuestPtr<Handle>,
    access: u32,
    object: Option<&ObjectAttributes>,
    params: SyncParams,
) -> Result<NtReply, NtStatus> {
    for _ in 0..TRIES {
        if let Some(r) = try_create(b, ctx, kind, handle_out, access, object, params)? {
            return Ok(r);
        }
    }
    Err(NtStatus::OBJECT_NAME_COLLISION)
}

/// [`create`] once: `None` when another member made a directory or link of the
/// name meanwhile.
fn try_create(
    b: &mut NtLayer,
    ctx: &CallCtx,
    kind: SyncKind,
    handle_out: guest_mem::GuestPtr<Handle>,
    access: u32,
    object: Option<&ObjectAttributes>,
    params: SyncParams,
) -> Result<Option<NtReply>, NtStatus> {
    match params {
        SyncParams::Event { event_type, .. } if event_type > event::SYNCHRONIZATION => {
            return Err(NtStatus::INVALID_PARAMETER);
        }
        SyncParams::Semaphore { initial, maximum } if maximum <= 0 || initial < 0 || initial > maximum => {
            return Err(NtStatus::INVALID_PARAMETER);
        }
        _ => {}
    }
    let attributes = object.map_or(0, |o| o.attributes);
    let (name, known) = match object {
        Some(o) => object_at(b, o, Use::Create)?.map_or((None, Known::Nothing), |(n, k)| (Some(n), k)),
        None => (None, Known::Nothing),
    };
    let granted = mapping(kind).map(access);
    let ci = attributes & OBJ_CASE_INSENSITIVE != 0;
    // Without OBJ_OPENIF any existing name collides; with it, only an object
    // of the same type can be opened (the oracle).
    if !matches!(known, Known::Nothing) && attributes & sync::OBJ_OPENIF == 0 {
        return Err(NtStatus::OBJECT_NAME_COLLISION);
    }
    let found = match (known, &name) {
        (Known::Here(o), _) => Some(o),
        (Known::Elsewhere, Some(n)) => family_find(b, n, ci)?,
        _ => None,
    };
    let exists = |b: &mut NtLayer, existing: Named| {
        let existing = match existing {
            Named::Sync(s) if s.kind == kind => s,
            _ => return Err(NtStatus::OBJECT_TYPE_MISMATCH),
        };
        let handle = b.handles.insert_entry(new_entry(Object::Sync(existing), granted, attributes))?;
        let status = NtStatus::OBJECT_NAME_EXISTS;
        Ok(Some(NtReply::Handle { status, handle, handle_out, extra: Vec::new() }))
    };
    if let Some(existing) = found {
        return exists(b, existing);
    }
    // A named event, mutex or semaphore in a family member is a family
    // object with a catalog entry (D273); a timer stays in this process.
    if let Some(n) = &name
        && let Some(fam) = b.engine.family().cloned()
    {
        let units = catalog_name(n);
        let state = match params {
            SyncParams::Event { event_type, signaled } => {
                Some(ObjState::Event { manual: event_type == event::NOTIFICATION, signaled })
            }
            SyncParams::Mutant { initial_owner: true } => {
                Some(ObjState::Mutex { owner: ctx.tid, count: 1, dead: false })
            }
            SyncParams::Mutant { initial_owner: false } => Some(ObjState::Mutex { owner: 0, count: 0, dead: false }),
            SyncParams::Semaphore { initial, maximum } => {
                Some(ObjState::Semaphore { count: initial as u32, max: maximum as u32 })
            }
            SyncParams::Timer { .. } | SyncParams::Timer2 { .. } => None,
        };
        let g = fam.lock();
        if let Some(fid) = fam.lookup_name(&g, &units, ci) {
            // Created by another member since the lookup above: open it, if
            // that will do (D1257), under this lock.
            if attributes & sync::OBJ_OPENIF == 0 {
                return Err(NtStatus::OBJECT_NAME_COLLISION);
            }
            if fam.mark(&g, fid) != 0 {
                return Ok(None);
            }
            let h = take(b, &fam, &g, fid, n)?;
            drop(g);
            let existing = entered(b, h)?;
            return exists(b, existing);
        }
        if let Some(state) = state {
            let fid = fam.create_object(&g, state)?;
            if let Err(s) = fam.insert_name(&g, &units, fid) {
                fam.release_with(&g, fid);
                return Err(s);
            }
            drop(g);
            let obj = b.engine.import(fid).map_err(|_| NtStatus::INSUFFICIENT_RESOURCES)?;
            let h = Arc::new(SyncHandle { kind, obj, name: name.clone(), timer: None });
            let handle = b.handles.insert_entry(new_entry(Object::Sync(h.clone()), granted, attributes))?;
            if let Err(s) = b.names.insert(n, Named::Sync(h)) {
                let _ = b.handles.remove(handle);
                return Err(s);
            }
            return Ok(Some(NtReply::Handle { status: NtStatus::SUCCESS, handle, handle_out, extra: Vec::new() }));
        }
    }
    let e = &b.engine;
    // Events and semaphores of this process get the guest-side fast path
    // when the NT layer has an arena (D421); a family member's named ones
    // were made above, as family objects.
    let obj = match params {
        SyncParams::Event { event_type, signaled } => {
            Ok(e.create_event_fast(event_type == event::NOTIFICATION, signaled))
        }
        SyncParams::Mutant { initial_owner: true } => e.create_mutex(ctx.tid, 1),
        SyncParams::Mutant { initial_owner: false } => e.create_mutex(0, 0),
        SyncParams::Semaphore { initial, maximum } => e.create_semaphore_fast(initial as u32, maximum as u32),
        // A notification timer is a manual-reset event, a synchronization
        // timer an auto-reset one; both start unsignalled (D253).
        SyncParams::Timer { notification } | SyncParams::Timer2 { notification } => e.create_event(notification, false),
    }
    .map_err(|_| NtStatus::INVALID_PARAMETER)?;
    let timer = matches!(params, SyncParams::Timer { .. } | SyncParams::Timer2 { .. }).then(Default::default);
    let h = Arc::new(SyncHandle { kind, obj, name: name.clone(), timer });
    // NtCreateTimer2's IRTimer (D345).
    if matches!(params, SyncParams::Timer2 { .. }) {
        crate::timers::mark_timer2(&h);
    }
    let handle = b.handles.insert_entry(new_entry(Object::Sync(h.clone()), granted, attributes))?;
    if let Some(n) = &name
        && let Err(s) = b.names.insert(n, Named::Sync(h))
    {
        let _ = b.handles.remove(handle);
        return Err(s);
    }
    Ok(Some(NtReply::Handle { status: NtStatus::SUCCESS, handle, handle_out, extra: Vec::new() }))
}

/// `NtOpenEvent`, `NtOpenMutant`, `NtOpenSemaphore`, `NtOpenTimer`.
pub(crate) fn open(
    b: &mut NtLayer,
    kind: SyncKind,
    handle_out: guest_mem::GuestPtr<Handle>,
    access: u32,
    object: &ObjectAttributes,
) -> Result<NtReply, NtStatus> {
    let (name, known) = object_at(b, object, Use::Open)?.ok_or(NtStatus::OBJECT_PATH_SYNTAX_BAD)?;
    let ci = object.attributes & OBJ_CASE_INSENSITIVE != 0;
    let found = match known {
        Known::Here(o) => Some(o),
        Known::Elsewhere => family_find(b, &name, ci)?,
        Known::Nothing => None,
    };
    let h = match found.ok_or(NtStatus::OBJECT_NAME_NOT_FOUND)? {
        Named::Sync(h) if h.kind == kind => h,
        _ => return Err(NtStatus::OBJECT_TYPE_MISMATCH),
    };
    let granted = mapping(kind).map(access);
    let handle = b.handles.insert_entry(new_entry(Object::Sync(h), granted, object.attributes))?;
    Ok(NtReply::Handle { status: NtStatus::SUCCESS, handle, handle_out, extra: Vec::new() })
}

/// The object behind `h`, which must be of `kind`, with `needed` access.
pub(crate) fn sync_of(b: &NtLayer, h: Handle, kind: SyncKind, needed: u32) -> Result<Arc<SyncHandle>, NtStatus> {
    if h.is_pseudo() {
        return Err(NtStatus::OBJECT_TYPE_MISMATCH);
    }
    let e = b.handles.get(h)?;
    match &e.object {
        Object::Sync(s) if s.kind == kind => {
            if e.access.0 & needed != needed {
                return Err(NtStatus::ACCESS_DENIED);
            }
            Ok(s.clone())
        }
        _ => Err(NtStatus::OBJECT_TYPE_MISMATCH),
    }
}

/// A previous count or state, as the `LONG` the calls return.
fn previous(status: NtStatus, out: Option<guest_mem::GuestPtr<u32>>, v: i32) -> NtReply {
    match out {
        Some(p) => NtReply::Out { status, outputs: vec![Output::u32(p, v as u32)] },
        None => NtReply::Status(status),
    }
}

/// `NtSetEvent` and friends.
pub(crate) fn event_op(
    b: &mut NtLayer,
    op: EventOp,
    h: Handle,
    out: Option<guest_mem::GuestPtr<u32>>,
) -> Result<NtReply, NtStatus> {
    let s = sync_of(b, h, SyncKind::Event, event::MODIFY_STATE)?;
    let e = &b.engine;
    let prev = match op {
        EventOp::Set | EventOp::SetBoost => e.set_event(&s.obj),
        EventOp::Reset | EventOp::Clear => e.reset_event(&s.obj),
        EventOp::Pulse => e.pulse_event(&s.obj),
    }
    .map_err(|_| NtStatus::OBJECT_TYPE_MISMATCH)?;
    Ok(previous(NtStatus::SUCCESS, out, prev as i32))
}

/// A mutex's `CurrentCount`: 1 when free, then down by one per acquisition.
fn mutant_count(recursion: u32) -> i32 {
    1i32.wrapping_sub(recursion as i32)
}

/// `NtReleaseMutant`: only the owner may.
pub(crate) fn release_mutant(
    b: &mut NtLayer,
    ctx: &CallCtx,
    h: Handle,
    out: Option<guest_mem::GuestPtr<u32>>,
) -> Result<NtReply, NtStatus> {
    let s = sync_of(b, h, SyncKind::Mutant, 0)?;
    let prev = signal_mutant(b, ctx, &s)?;
    Ok(previous(NtStatus::SUCCESS, out, mutant_count(prev)))
}

fn signal_mutant(b: &NtLayer, ctx: &CallCtx, s: &SyncHandle) -> Result<u32, NtStatus> {
    b.engine.unlock_mutex(&s.obj, ctx.tid).map_err(|e| match e {
        SyncError::NotOwner => NtStatus::MUTANT_NOT_OWNED,
        _ => NtStatus::INVALID_PARAMETER,
    })
}

fn signal_semaphore(b: &NtLayer, s: &SyncHandle, count: i32) -> Result<u32, NtStatus> {
    if count <= 0 {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    b.engine.release_semaphore(&s.obj, count as u32).map_err(|e| match e {
        SyncError::Overflow => NtStatus::SEMAPHORE_LIMIT_EXCEEDED,
        _ => NtStatus::INVALID_PARAMETER,
    })
}

/// `NtReleaseSemaphore`.
pub(crate) fn release_semaphore(
    b: &mut NtLayer,
    h: Handle,
    count: i32,
    out: Option<guest_mem::GuestPtr<u32>>,
) -> Result<NtReply, NtStatus> {
    let s = sync_of(b, h, SyncKind::Semaphore, semaphore::MODIFY_STATE)?;
    let prev = signal_semaphore(b, &s, count)?;
    Ok(previous(NtStatus::SUCCESS, out, prev as i32))
}

/// `NtQueryEvent`, `NtQueryMutant`, `NtQuerySemaphore`: the data for the
/// buffer.
pub(crate) fn query(
    b: &mut NtLayer,
    ctx: &CallCtx,
    kind: SyncKind,
    h: Handle,
    class: u32,
    length: u32,
    buffer: u64,
) -> Result<Vec<u8>, NtStatus> {
    let size = match (kind, class) {
        (SyncKind::Event, event::BASIC_INFORMATION) => EventBasicInformation::SIZE,
        (SyncKind::Mutant, mutant::BASIC_INFORMATION) => MutantBasicInformation::SIZE,
        (SyncKind::Mutant, mutant::OWNER_INFORMATION) => MutantOwnerInformation::SIZE,
        (SyncKind::Semaphore, semaphore::BASIC_INFORMATION) => SemaphoreBasicInformation::SIZE,
        _ => return Err(NtStatus::INVALID_INFO_CLASS),
    };
    if length as usize != size {
        return Err(NtStatus::INFO_LENGTH_MISMATCH);
    }
    if !buffer.is_multiple_of(4) {
        return Err(NtStatus::DATATYPE_MISALIGNMENT);
    }
    let s = sync_of(b, h, kind, 1)?;
    let e = &b.engine;
    let v = match (kind, class) {
        (SyncKind::Event, _) => {
            let (manual, signaled) = e.read_event(&s.obj).map_err(|_| NtStatus::OBJECT_TYPE_MISMATCH)?;
            let event_type = if manual { event::NOTIFICATION } else { event::SYNCHRONIZATION };
            to_bytes(&EventBasicInformation { event_type, event_state: signaled as i32 })
        }
        (SyncKind::Mutant, mutant::BASIC_INFORMATION) => {
            let m = e.read_mutex(&s.obj).map_err(|_| NtStatus::OBJECT_TYPE_MISMATCH)?;
            to_bytes(&MutantBasicInformation {
                current_count: mutant_count(m.count),
                owned_by_caller: (m.owner != 0 && m.owner == ctx.tid) as u8,
                abandoned_state: m.abandoned as u8,
                ..Default::default()
            })
        }
        (SyncKind::Mutant, _) => {
            let m = e.read_mutex(&s.obj).map_err(|_| NtStatus::OBJECT_TYPE_MISMATCH)?;
            let pid = if m.owner != 0 { b.process_id } else { 0 };
            to_bytes(&MutantOwnerInformation {
                client_id: ClientId { unique_process: pid, unique_thread: m.owner as u64 },
            })
        }
        (SyncKind::Semaphore, _) => {
            let (count, max) = e.read_semaphore(&s.obj).map_err(|_| NtStatus::OBJECT_TYPE_MISMATCH)?;
            to_bytes(&SemaphoreBasicInformation { current_count: count as i32, maximum_count: max as i32 })
        }
        // No query call takes a timer (`NtQueryTimer` is not implemented).
        (SyncKind::Timer, _) => return Err(NtStatus::INVALID_INFO_CLASS),
    };
    Ok(v)
}

/// The engine object a wait on `h` waits for. Needs `SYNCHRONIZE`.
fn waitable(b: &NtLayer, ctx: &CallCtx, h: Handle) -> Result<SyncObject, NtStatus> {
    match h {
        Handle::CURRENT_PROCESS => return Ok(b.process_event.clone()),
        Handle::CURRENT_THREAD => return b.threads.current(ctx).map(|t| t.exited.clone()),
        _ => {}
    }
    let e = b.handles.get(h)?;
    if e.access.0 & SYNCHRONIZE == 0 {
        return Err(NtStatus::ACCESS_DENIED);
    }
    // D173: check SYNCHRONIZE first; a section still is not waitable, nor
    // a key (which never holds SYNCHRONIZE, D305).
    if matches!(
        e.object,
        Object::Section(_)
            | Object::Key(_)
            | Object::Token(_)
            | Object::Job(_)
            | Object::Socket(_)
            | Object::GpuShared(_)
            | Object::KeyedEvent(_)
            | Object::Namespace(_)
    ) {
        return Err(NtStatus::OBJECT_TYPE_MISMATCH);
    }
    if let Object::Base(o) = &e.object {
        return base_event(o).cloned().ok_or(NtStatus::OBJECT_TYPE_MISMATCH);
    }
    Ok(match &e.object {
        Object::Sync(s) => s.obj.clone(),
        Object::Thread(t) => t.exited.clone(),
        Object::Process => b.process_event.clone(),
        // Set when the child has ended and its exit code is known (D278).
        Object::Child(c) | Object::ChildThread(c) => c.exited.clone(),
        // An asynchronous file object waits for its own event (D260).
        Object::File(f) => f.signal.clone().unwrap_or_else(|| b.always_signaled.clone()),
        Object::StdStream(_) | Object::NullDevice(_) | Object::NamedPipeRoot(_) | Object::CngDevice(_) => {
            b.always_signaled.clone()
        }
        // An input handle is signalled while input is there (D652 item 4).
        Object::Console(crate::console::ConsoleHandle { output: false, console: Some(c), .. }) => {
            crate::console::input::wait_object(b, c).unwrap_or(&b.always_signaled).clone()
        }
        Object::Console(_) => b.always_signaled.clone(),
        // Signalled while a packet is queued; a wait takes none (D267).
        Object::IoCompletion(p) => p.obj.clone(),
        Object::Section(_)
        | Object::Key(_)
        | Object::Token(_)
        | Object::Job(_)
        | Object::Socket(_)
        | Object::GpuShared(_)
        | Object::KeyedEvent(_)
        | Object::Namespace(_)
        | Object::Base(_) => {
            unreachable!("refused above")
        }
    })
}

/// The engine's timeout for a wait's `LARGE_INTEGER`: negative is relative
/// in 100 ns units, positive an absolute system time, NULL forever.
pub fn timeout(t: Option<i64>) -> Timeout {
    match t {
        None => Timeout::Infinite,
        Some(v) if v <= 0 => Timeout::Relative(std::time::Duration::from_nanos(v.unsigned_abs().saturating_mul(100))),
        Some(v) => Timeout::Absolute((v.saturating_sub(sync::UNIX_EPOCH_AS_NT).max(0) as u64).saturating_mul(100)),
    }
}

/// A wait that blocks outside the broker lock (D69, D243).
#[derive(Debug)]
pub struct WaitOp {
    pub(crate) engine: Engine,
    pub(crate) objs: Vec<SyncObject>,
    pub(crate) all: bool,
    pub(crate) owner: u32,
    pub(crate) timeout: Timeout,
    /// An alert ends the wait (`STATUS_ALERTED`), unless an object
    /// satisfies it first; queued user APCs end it before any object is
    /// tried (D247): the guest's `Alertable` (D245). The runtime turns it
    /// into user APC delivery and `STATUS_USER_APC`.
    pub(crate) alertable: bool,
    /// `NtSignalAndWaitForSingleObject`'s object, signalled in the same
    /// engine step that starts the wait.
    pub(crate) signal: Option<(SyncObject, SyncKind)>,
}

impl WaitOp {
    pub(crate) fn new(engine: Engine, objs: Vec<SyncObject>, all: bool, owner: u32, timeout: Timeout) -> WaitOp {
        WaitOp { engine, objs, all, owner, timeout, alertable: false, signal: None }
    }

    /// Append a runtime readiness source (a message queue, a port, a
    /// timer) after the NT objects; returns its index in the wait's
    /// result. The wait observes it and never consumes it.
    pub fn add_ready(&mut self, src: &ReadySource) -> Result<u32, NtStatus> {
        if self.objs.len() >= MAX_WAIT_OBJECTS {
            return Err(NtStatus::INVALID_PARAMETER);
        }
        self.objs.push(src.object().clone());
        Ok(self.objs.len() as u32 - 1)
    }

    /// Wait; `None` if the waiter was cancelled.
    pub fn run(&self) -> Option<NtReply> {
        // The objects by reference, on the stack: a wait allocates nothing
        // it does not keep (at most `MAX_WAIT_OBJECTS`, as `add_ready` and
        // `wait` enforce; a longer list takes the engine's refusal).
        let buf: [&SyncObject; MAX_WAIT_OBJECTS];
        let heap: Vec<&SyncObject>;
        let refs: &[&SyncObject] = match self.objs.first() {
            None => &[],
            Some(first) if self.objs.len() <= MAX_WAIT_OBJECTS => {
                let mut b = [first; MAX_WAIT_OBJECTS];
                for (slot, o) in b.iter_mut().zip(&self.objs) {
                    *slot = o;
                }
                buf = b;
                &buf[..self.objs.len()]
            }
            Some(_) => {
                heap = self.objs.iter().collect();
                &heap
            }
        };
        let signal = self.signal.as_ref().map(|(o, kind)| {
            let s = match kind {
                // A timer is never stored: signal_and_wait refuses it.
                SyncKind::Event | SyncKind::Timer => Signal::SetEvent,
                SyncKind::Semaphore => Signal::ReleaseSemaphore,
                SyncKind::Mutant => Signal::UnlockMutex,
            };
            (o, s)
        });
        let spec = WaitSpec {
            objs: refs,
            all: self.all,
            owner: self.owner,
            timeout: self.timeout,
            alertable: self.alertable,
            signal,
        };
        let status = match self.engine.wait_with(spec) {
            Ok(w) => woken_status(w),
            Err(SyncError::Timeout) => NtStatus::TIMEOUT,
            Err(SyncError::Cancelled) => return None,
            Err(SyncError::Alerted) => NtStatus::ALERTED,
            // Only a removal from a completion port is abandoned (D267).
            Err(SyncError::Abandoned) => NtStatus::ABANDONED_WAIT_0,
            // The signal's own errors, as NtReleaseMutant and
            // NtReleaseSemaphore report them.
            Err(SyncError::NotOwner) => NtStatus::MUTANT_NOT_OWNED,
            Err(SyncError::Overflow) => NtStatus::SEMAPHORE_LIMIT_EXCEEDED,
            Err(SyncError::Invalid) => NtStatus::INVALID_PARAMETER,
            // No free waiter slot in the family arena (D272).
            Err(SyncError::Resources) => NtStatus::INSUFFICIENT_RESOURCES,
        };
        Some(NtReply::Status(status))
    }
}

/// The status of a satisfied wait: `STATUS_WAIT_0 + index`, or
/// `STATUS_ABANDONED_WAIT_0 + index` for an abandoned mutex.
fn woken_status(Woken { index, abandoned }: Woken) -> NtStatus {
    NtStatus(if abandoned { sync::STATUS_ABANDONED_WAIT_0 } else { sync::STATUS_WAIT_0 } + index)
}

/// What [`waitable`] resolves `h` to, by reference into the handle table;
/// `None` for the current thread's pseudo-handle and for every handle
/// [`waitable`] refuses, which [`wait`] then reports.
fn waitable_ref(b: &NtLayer, h: Handle) -> Option<&SyncObject> {
    if h == Handle::CURRENT_PROCESS {
        return Some(&b.process_event);
    }
    if h == Handle::CURRENT_THREAD {
        return None;
    }
    let e = b.handles.get(h).ok()?;
    if e.access.0 & SYNCHRONIZE == 0 {
        return None;
    }
    Some(match &e.object {
        Object::Sync(s) => &s.obj,
        Object::Thread(t) => &t.exited,
        Object::Process => &b.process_event,
        Object::Child(c) | Object::ChildThread(c) => &c.exited,
        Object::File(f) => f.signal.as_ref().unwrap_or(&b.always_signaled),
        Object::StdStream(_) | Object::NullDevice(_) | Object::NamedPipeRoot(_) | Object::CngDevice(_) => {
            &b.always_signaled
        }
        Object::Console(crate::console::ConsoleHandle { output: false, console: Some(c), .. }) => {
            crate::console::input::wait_object(b, c).unwrap_or(&b.always_signaled)
        }
        Object::Console(_) => &b.always_signaled,
        Object::IoCompletion(p) => &p.obj,
        Object::Section(_)
        | Object::Key(_)
        | Object::Token(_)
        | Object::Job(_)
        | Object::Socket(_)
        | Object::GpuShared(_)
        | Object::KeyedEvent(_)
        | Object::Namespace(_) => return None,
        Object::Base(o) => return base_event(o),
    })
}

/// What a wait on an object of [`crate::base`] waits for: a debug object's
/// events, the end of a debuggee's thread (D1326). The others cannot be waited
/// for.
fn base_event(o: &BaseObject) -> Option<&SyncObject> {
    match o {
        BaseObject::Debug(d) => Some(&d.ready),
        BaseObject::RemoteThread(t) => Some(&t.exited),
        _ => None,
    }
}

/// A wait with a zero timeout (a poll, as a game loop's), done whole under
/// the NT-layer lock without cloning its objects: it cannot block, so the
/// engine's answer is final and nothing has to outlive the lock. It is the
/// same engine step as [`wait`]'s with the same deadline (queued user APCs,
/// then the objects, then a pending alert, then the timeout: D243, D247).
/// `None` for a cancelled owner and for what [`wait`] refuses, which then
/// takes the ordinary path. Waits that may block do not come here: a failed
/// attempt before every blocking wait cost the event ping-pong 5%.
pub(crate) fn poll(b: &NtLayer, ctx: &CallCtx, handles: &[Handle], all: bool, alertable: bool) -> Option<NtReply> {
    let (&h0, rest) = handles.split_first()?;
    if handles.len() > MAX_WAIT_OBJECTS {
        return None;
    }
    let first = waitable_ref(b, h0)?;
    let mut buf = [first; MAX_WAIT_OBJECTS];
    for (slot, &h) in buf[1..].iter_mut().zip(rest) {
        *slot = waitable_ref(b, h)?;
    }
    let objs = &buf[..handles.len()];
    if all && objs.iter().enumerate().any(|(i, o)| objs[..i].contains(o)) {
        return None;
    }
    let spec = WaitSpec {
        objs,
        all,
        owner: ctx.tid,
        timeout: Timeout::Relative(std::time::Duration::ZERO),
        alertable,
        signal: None,
    };
    match b.engine.wait_with(spec) {
        Ok(w) => Some(NtReply::Status(woken_status(w))),
        Err(SyncError::Alerted) => Some(NtReply::Status(NtStatus::ALERTED)),
        Err(SyncError::Timeout) => Some(NtReply::Status(NtStatus::TIMEOUT)),
        Err(_) => None,
    }
}

/// `NtWaitForSingleObject` and `NtWaitForMultipleObjects`: resolve the
/// handles now, wait later.
pub(crate) fn wait(
    b: &NtLayer,
    ctx: &CallCtx,
    handles: &[Handle],
    all: bool,
    alertable: bool,
    t: Option<i64>,
) -> Result<WaitOp, NtStatus> {
    let mut objs = Vec::with_capacity(handles.len());
    for &h in handles {
        objs.push(waitable(b, ctx, h)?);
    }
    if all && objs.iter().enumerate().any(|(i, o)| objs[..i].contains(o)) {
        return Err(NtStatus::INVALID_PARAMETER_MIX);
    }
    let mut op = WaitOp::new(b.engine.clone(), objs, all, ctx.tid, timeout(t));
    op.alertable = alertable;
    Ok(op)
}

/// An alertable `NtDelayExecution` (D245): a wait for no object, which
/// only an alert (a user APC) or the timeout ends.
pub(crate) fn delay(b: &NtLayer, ctx: &CallCtx, interval: i64) -> WaitOp {
    let mut op = WaitOp::new(b.engine.clone(), Vec::new(), false, ctx.tid, timeout(Some(interval)));
    op.alertable = true;
    op
}

/// `NtSignalAndWaitForSingleObject`: signal one object (an event is set, a
/// semaphore released once, a mutex released) and start waiting for the
/// other in one engine step, so a wake the signal causes cannot be lost
/// (D243). Handles and access are checked here, the signal's own errors
/// when the wait runs.
pub(crate) fn signal_and_wait(
    b: &mut NtLayer,
    ctx: &CallCtx,
    signal: Handle,
    wait_on: Handle,
    alertable: bool,
    t: Option<i64>,
) -> Result<WaitOp, NtStatus> {
    let mut op = wait(b, ctx, &[wait_on], false, alertable, t)?;
    if signal.is_pseudo() {
        return Err(NtStatus::OBJECT_TYPE_MISMATCH);
    }
    let e = b.handles.get(signal)?;
    // Only an event, a semaphore or a mutex can be signalled: a timer is
    // the scheduler's to set (D253).
    let Object::Sync(s) = &e.object else { return Err(NtStatus::OBJECT_TYPE_MISMATCH) };
    if s.kind == SyncKind::Timer {
        return Err(NtStatus::OBJECT_TYPE_MISMATCH);
    }
    let (s, granted) = (s.clone(), e.access.0);
    if matches!(s.kind, SyncKind::Event | SyncKind::Semaphore) && granted & event::MODIFY_STATE == 0 {
        return Err(NtStatus::ACCESS_DENIED);
    }
    op.signal = Some((s.obj.clone(), s.kind));
    Ok(op)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timeouts_convert() {
        use std::time::Duration;
        assert_eq!(timeout(None), Timeout::Infinite);
        assert_eq!(timeout(Some(0)), Timeout::Relative(Duration::ZERO));
        assert_eq!(timeout(Some(-10_000)), Timeout::Relative(Duration::from_millis(1)));
        assert_eq!(timeout(Some(i64::MIN)).clone(), Timeout::Relative(Duration::from_nanos(u64::MAX)));
        assert_eq!(timeout(Some(sync::UNIX_EPOCH_AS_NT + 10)), Timeout::Absolute(1000));
        assert_eq!(timeout(Some(1)), Timeout::Absolute(0), "before 1970: already past");
        assert_eq!(mutant_count(0), 1);
        assert_eq!(mutant_count(2), -1);
    }
}
