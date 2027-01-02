//! Shared GPU objects (D938): the NT handles `vulkan-1.dll` returns for
//! `VK_KHR_external_memory_win32`, `VK_KHR_external_semaphore_win32` and
//! `VK_KHR_external_fence_win32`.
//!
//! An object owns one host file descriptor, the host driver's export of a
//! GPU payload (an `OPAQUE_FD` of memory, a semaphore or a fence). It is
//! an ordinary handle-table object: closing its last handle closes the
//! descriptor, `NtDuplicateObject` gives another handle to it, and a named
//! object lives in the process's object namespace beside events and
//! sections. Nothing in it is Vulkan's: the `vulkan` crate decides what the
//! payload is, this module only keeps the descriptor and hands out copies.
//!
//! gdi32's D3DKMT calls work on the same objects (D1661), through
//! `MinwineGpuShare` ([`call`]). For them
//!
//! - a resource has a description, the bytes its creator leaves for whoever
//!   opens it. It is the payload's: every object over that payload has it;
//! - a resource shared together with a keyed mutex and a synchronization
//!   object is an object of its own over the same payload, which has the two;
//! - a keyed mutex is an object without a descriptor;
//! - an object has a global number (a "KMT handle") once one is asked for.
//!   It names the object while the object lives.
//!
//! The NT object type names are `DxgkSharedResource` and
//! `DxgkSharedSyncObject`, the types Windows gives the handles of D3D
//! shared resources and fences, and `DxgkSharedKeyedMutexObject` (recalled, not
//! observed by a native run here).

use std::collections::BTreeMap;
use std::os::fd::{AsFd, BorrowedFd, OwnedFd};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};

use guest_mem::GuestPtr;
use nt_abi::gpushare::{Kind, Request, Source};
use nt_abi::{NtReply, ObjectAttributes, Output, SyncKind};
use nt_types::{Handle, NtStatus};

use crate::sync::SyncBackend;
use crate::waits::{Named, SyncHandle, Use, new_entry, object_name, sync_of};
use crate::{NtLayer, Object};

/// What a shared GPU object is; all but the last export a descriptor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GpuKind {
    /// Device memory (a resource or a heap).
    Resource,
    /// A semaphore, binary or timeline (a D3D12 fence among them).
    Semaphore,
    /// A fence.
    Fence,
    /// A keyed mutex (`IDXGIKeyedMutex`).
    KeyedMutex,
}

impl GpuKind {
    /// The NT object type name (`NtQueryObject(ObjectTypeInformation)`).
    pub const fn type_name(self) -> &'static str {
        match self {
            GpuKind::Resource => "DxgkSharedResource",
            GpuKind::Semaphore | GpuKind::Fence => "DxgkSharedSyncObject",
            GpuKind::KeyedMutex => "DxgkSharedKeyedMutexObject",
        }
    }

    /// D3DKMT does not tell Vulkan's semaphores and fences apart.
    fn is(self, kind: Kind) -> bool {
        match self {
            GpuKind::Resource => kind == Kind::Resource,
            GpuKind::Semaphore | GpuKind::Fence => kind == Kind::Sync,
            GpuKind::KeyedMutex => kind == Kind::KeyedMutex,
        }
    }
}

/// The access rights of a shared GPU object (inferred: one specific right,
/// as `DXGI_SHARED_RESOURCE_WRITE` is 1; generic read maps to the standard
/// read rights alone).
pub mod access {
    use nt_types::file::access::{READ_CONTROL, STANDARD_RIGHTS_REQUIRED, SYNCHRONIZE};
    use nt_types::sync::Mapping;

    pub const WRITE: u32 = 0x0001;
    pub const ALL_ACCESS: u32 = STANDARD_RIGHTS_REQUIRED | SYNCHRONIZE | WRITE;
    pub const MAPPING: Mapping = Mapping {
        read: READ_CONTROL | SYNCHRONIZE,
        write: READ_CONTROL | WRITE,
        execute: READ_CONTROL,
        all: ALL_ACCESS,
    };
}

/// A keyed mutex: it can be acquired with `key` while nobody holds it.
#[derive(Debug)]
struct KeyedMutex {
    key: u64,
    held: bool,
    /// What the last release gave for the next holder: the value the GPU's work
    /// reaches in the synchronization object beside the mutex.
    fence_value: u64,
    /// The events to set at the next release.
    waiters: Vec<Weak<SyncHandle>>,
}

#[derive(Debug)]
enum What {
    Descriptor(OwnedFd),
    KeyedMutex(Mutex<KeyedMutex>),
}

/// What an object shares; several objects can share the same.
#[derive(Debug)]
struct Payload {
    what: What,
    /// The description of a resource, empty until its creator gives one.
    info: Mutex<Vec<u8>>,
}

/// A shared GPU object, as handles see it.
#[derive(Debug)]
pub struct SharedGpuObject {
    payload: Arc<Payload>,
    kind: GpuKind,
    /// The full NT name, for a named object.
    name: Option<String>,
    /// The keyed mutex and the synchronization object shared with a resource.
    with: Option<[Arc<SharedGpuObject>; 2]>,
    /// The object that was shared once more, with a name or with others.
    of: Option<Arc<SharedGpuObject>>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

impl SharedGpuObject {
    fn new(what: What, kind: GpuKind, name: Option<String>) -> SharedGpuObject {
        SharedGpuObject {
            payload: Arc::new(Payload { what, info: Mutex::default() }),
            kind,
            name,
            with: None,
            of: None,
        }
    }

    pub fn kind(&self) -> GpuKind {
        self.kind
    }

    pub fn name(&self) -> Option<&str> {
        self.name.as_deref()
    }

    /// The object itself, when it was shared with a name or with others: what
    /// Vulkan, which knows neither, goes on with.
    pub fn plain(self: Arc<Self>) -> Arc<SharedGpuObject> {
        self.of.clone().unwrap_or(self)
    }

    /// A new descriptor for the payload, for a driver's import (which takes
    /// ownership of what it is given). `None` for a keyed mutex, and when the host
    /// has no descriptor left.
    pub fn dup_fd(&self) -> Option<OwnedFd> {
        match &self.payload.what {
            What::Descriptor(fd) => fd.try_clone().ok(),
            What::KeyedMutex(_) => None,
        }
    }

    /// Can a child process have it (D1661)?
    pub(crate) fn crosses(&self) -> bool {
        self.with.is_none() && self.kind != GpuKind::KeyedMutex
    }

    /// What a child process gets of one that crosses: the descriptor, the kind as a
    /// number, the description.
    pub(crate) fn parts(&self) -> Option<(BorrowedFd<'_>, u32, Vec<u8>)> {
        let What::Descriptor(fd) = &self.payload.what else { return None };
        let kind = CROSSING.iter().position(|&k| k == self.kind)?;
        self.crosses().then(|| (fd.as_fd(), kind as u32, lock(&self.payload.info).clone()))
    }

    /// The object of [`parts`](Self::parts) in the child.
    pub(crate) fn from_parts(fd: OwnedFd, kind: u32, name: String, info: Vec<u8>) -> Option<SharedGpuObject> {
        let kind = *CROSSING.get(kind as usize)?;
        let o = SharedGpuObject::new(What::Descriptor(fd), kind, (!name.is_empty()).then_some(name));
        *lock(&o.payload.info) = info;
        Some(o)
    }

    fn keyed_mutex(&self) -> Result<MutexGuard<'_, KeyedMutex>, NtStatus> {
        match &self.payload.what {
            What::KeyedMutex(m) => Ok(lock(m)),
            What::Descriptor(_) => Err(NtStatus::OBJECT_TYPE_MISMATCH),
        }
    }
}

/// The kinds a child process can have, by their numbers in the bootstrap.
const CROSSING: [GpuKind; 3] = [GpuKind::Resource, GpuKind::Semaphore, GpuKind::Fence];

/// The global numbers given out (D1661): one per object, never reused.
#[derive(Debug, Default)]
pub(crate) struct Globals {
    objects: BTreeMap<u32, Weak<SharedGpuObject>>,
    last: u32,
}

/// The global numbers are `GLOBAL_BASE + 4n`. vkd3d-proton takes a handle with
/// bit 30 or 31 set for a global one (its `d3dkmt_open_resource`); the step keeps
/// them aligned as handles are.
const GLOBAL_BASE: u32 = 0x4000_0000;

/// The attributes of the name `name` (UTF-16, already under
/// `\BaseNamedObjects\` or the session's directory).
fn named(name: &[u16]) -> ObjectAttributes {
    ObjectAttributes { root: Handle::NULL, name: Some(name.to_vec()), attributes: 0 }
}

/// The NT name `name` as the namespace keys it.
fn nt_name(b: &NtLayer, name: &[u16]) -> Result<String, NtStatus> {
    object_name(b, &named(name), Use::Open)?.ok_or(NtStatus::OBJECT_NAME_INVALID)
}

impl NtLayer {
    /// A new shared GPU object owning `fd`, and a handle to it with
    /// `access` (generic rights mapped). A named one enters the namespace;
    /// a name in use is `STATUS_OBJECT_NAME_COLLISION`, and `fd` is closed
    /// on every failure.
    pub fn create_gpu_shared(
        &mut self,
        fd: OwnedFd,
        kind: GpuKind,
        name: Option<&[u16]>,
        access: u32,
        inherit: bool,
    ) -> Result<(Handle, Arc<SharedGpuObject>), NtStatus> {
        let obj = self.share_gpu(fd, kind, name)?;
        let handle = self.open_gpu_shared(&obj, access, inherit)?;
        Ok((handle, obj))
    }

    /// A new shared GPU object owning `fd`, without a handle: it lives,
    /// and keeps its name, while its holder keeps it or a handle refers to
    /// it (Vulkan's exporting object keeps it, D938). Failures as
    /// [`NtLayer::create_gpu_shared`]'s.
    pub fn share_gpu(
        &mut self,
        fd: OwnedFd,
        kind: GpuKind,
        name: Option<&[u16]>,
    ) -> Result<Arc<SharedGpuObject>, NtStatus> {
        let name = match name.filter(|n| !n.is_empty()) {
            Some(n) => self.new_gpu_name(&named(n))?,
            None => None,
        };
        self.enter_gpu_shared(SharedGpuObject::new(What::Descriptor(fd), kind, name))
    }

    /// The name of a new object: `None` without one, and
    /// `STATUS_OBJECT_NAME_COLLISION` for one in use.
    fn new_gpu_name(&self, object: &ObjectAttributes) -> Result<Option<String>, NtStatus> {
        let Some(n) = object_name(self, object, Use::Open)? else { return Ok(None) };
        let any_case = object.attributes & nt_types::file::OBJ_CASE_INSENSITIVE != 0;
        if self.names.find(&n, any_case).is_some() { Err(NtStatus::OBJECT_NAME_COLLISION) } else { Ok(Some(n)) }
    }

    /// `obj`, in the namespace if it has a name.
    fn enter_gpu_shared(&mut self, obj: SharedGpuObject) -> Result<Arc<SharedGpuObject>, NtStatus> {
        let obj = Arc::new(obj);
        if let Some(n) = obj.name() {
            self.names.insert(n, Named::GpuShared(obj.clone()))?;
        }
        Ok(obj)
    }

    /// The global number of `obj`, the same each time.
    pub fn gpu_global(&mut self, obj: &Arc<SharedGpuObject>) -> Result<u32, NtStatus> {
        let g = &mut self.gpu_globals;
        // The ones whose object is gone are never found again.
        g.objects.retain(|_, o| o.strong_count() != 0);
        if let Some((&n, _)) = g.objects.iter().find(|(_, o)| std::ptr::eq(o.as_ptr(), Arc::as_ptr(obj))) {
            return Ok(n);
        }
        if g.last >= GLOBAL_BASE / 4 - 1 {
            return Err(NtStatus::INSUFFICIENT_RESOURCES);
        }
        g.last += 1;
        let n = GLOBAL_BASE + 4 * g.last;
        g.objects.insert(n, Arc::downgrade(obj));
        Ok(n)
    }

    /// The object of `kind` with the global number `n`, while it lives.
    pub fn gpu_shared_of_global(&self, n: u32, kind: GpuKind) -> Option<Arc<SharedGpuObject>> {
        self.global_object(n).filter(|o| o.kind == kind)
    }

    fn global_object(&self, n: u32) -> Option<Arc<SharedGpuObject>> {
        self.gpu_globals.objects.get(&n)?.upgrade()
    }

    /// The object of `kind` that `source` names. What no object has as its global
    /// number is `STATUS_INVALID_PARAMETER`, the number of another kind of object too
    /// (inferred).
    fn gpu_object(&self, source: Source, kind: Kind) -> Result<Arc<SharedGpuObject>, NtStatus> {
        match source {
            Source::Handle(h) => self.any_gpu_shared(h).and_then(|o| {
                let is = o.kind.is(kind);
                is.then_some(o).ok_or(NtStatus::OBJECT_TYPE_MISMATCH)
            }),
            Source::Global(n) => self.global_object(n).filter(|o| o.kind.is(kind)).ok_or(NtStatus::INVALID_PARAMETER),
        }
    }

    fn any_gpu_shared(&self, h: Handle) -> Result<Arc<SharedGpuObject>, NtStatus> {
        if h.is_pseudo() {
            return Err(NtStatus::OBJECT_TYPE_MISMATCH);
        }
        match &self.handles.get(h)?.object {
            Object::GpuShared(o) => Ok(o.clone()),
            _ => Err(NtStatus::OBJECT_TYPE_MISMATCH),
        }
    }

    /// Another handle to `obj`, with `access` (generic rights mapped).
    pub fn open_gpu_shared(
        &mut self,
        obj: &Arc<SharedGpuObject>,
        access: u32,
        inherit: bool,
    ) -> Result<Handle, NtStatus> {
        let granted = access::MAPPING.map(access);
        let attributes = if inherit { nt_types::file::OBJ_INHERIT } else { 0 };
        self.handles.insert_entry(new_entry(Object::GpuShared(obj.clone()), granted, attributes))
    }

    /// The shared GPU object of `kind` behind `h`: a pseudo-handle or
    /// another object is `STATUS_OBJECT_TYPE_MISMATCH`, a handle not in
    /// the table `STATUS_INVALID_HANDLE`.
    pub fn gpu_shared(&self, h: Handle, kind: GpuKind) -> Result<Arc<SharedGpuObject>, NtStatus> {
        let o = self.any_gpu_shared(h)?;
        if o.kind == kind { Ok(o) } else { Err(NtStatus::OBJECT_TYPE_MISMATCH) }
    }

    /// The named shared GPU object of `kind`: `STATUS_OBJECT_NAME_NOT_FOUND`
    /// when there is none, `STATUS_OBJECT_TYPE_MISMATCH` when the name is
    /// another object's. Names are case-sensitive, as `Open*W` makes them
    /// (D536).
    pub fn gpu_shared_by_name(&self, name: &[u16], kind: GpuKind) -> Result<Arc<SharedGpuObject>, NtStatus> {
        let name = nt_name(self, name)?;
        match self.names.find(&name, false) {
            Some(Named::GpuShared(o)) if o.kind == kind => Ok(o),
            Some(_) => Err(NtStatus::OBJECT_TYPE_MISMATCH),
            None => Err(NtStatus::OBJECT_NAME_NOT_FOUND),
        }
    }
}

/// The results of a call, from the block's first slot on.
fn answer(block: GuestPtr<u64>, results: &[u64]) -> Output {
    Output::new(block.addr(), results.iter().flat_map(|v| v.to_le_bytes()).collect())
}

fn out(block: GuestPtr<u64>, results: &[u64]) -> Result<NtReply, NtStatus> {
    Ok(NtReply::Out { status: NtStatus::SUCCESS, outputs: vec![answer(block, results)] })
}

/// A new handle with every right, for a D3DKMT object of the process.
fn open(b: &mut NtLayer, obj: &Arc<SharedGpuObject>) -> Result<Handle, NtStatus> {
    b.open_gpu_shared(obj, access::ALL_ACCESS, false)
}

/// `MinwineGpuShare` (D1661): D3DKMT's calls on shared GPU objects.
pub(crate) fn call(b: &mut NtLayer, request: Request, block: GuestPtr<u64>) -> Result<NtReply, NtStatus> {
    match request {
        Request::Open { source, kind } => {
            let obj = b.gpu_object(source, kind)?;
            let mut opened = vec![open(b, &obj)?];
            for other in obj.with.iter().flatten() {
                match open(b, other) {
                    Ok(h) => opened.push(h),
                    Err(status) => {
                        for h in opened {
                            let _ = b.handles.remove(h);
                        }
                        return Err(status);
                    }
                }
            }
            opened.resize(3, Handle::NULL);
            out(block, &[opened[0].0, opened[1].0, opened[2].0])
        }
        Request::Info { source, buffer, length } => {
            let obj = b.gpu_object(source, Kind::Resource)?;
            let info = lock(&obj.payload.info).clone();
            let size = answer(block, &[info.len() as u64]);
            if buffer.is_null() {
                return Ok(NtReply::Out { status: NtStatus::SUCCESS, outputs: vec![size] });
            }
            if (length as usize) < info.len() {
                return Ok(NtReply::Out { status: NtStatus::BUFFER_TOO_SMALL, outputs: vec![size] });
            }
            Ok(NtReply::Out { status: NtStatus::SUCCESS, outputs: vec![Output::new(buffer.addr(), info), size] })
        }
        Request::SetInfo { resource, data } => {
            let obj = b.gpu_object(Source::Handle(resource), Kind::Resource)?;
            *lock(&obj.payload.info) = data;
            Ok(NtReply::Status(NtStatus::SUCCESS))
        }
        Request::Share { objects, object, access } => {
            let objects = objects.into_iter().map(|h| b.any_gpu_shared(h)).collect::<Result<Vec<_>, _>>()?;
            let with = match &objects[..] {
                [_] => None,
                [r, m, s] if r.kind.is(Kind::Resource) && m.kind.is(Kind::KeyedMutex) && s.kind.is(Kind::Sync) => {
                    Some([m.clone(), s.clone()])
                }
                _ => return Err(NtStatus::INVALID_PARAMETER),
            };
            let first = &objects[0];
            let name = b.new_gpu_name(&object)?;
            // Without more than the object has, a handle to it is enough.
            let shared = if name.is_none() && with.is_none() {
                first.clone()
            } else {
                let with = with.or_else(|| first.with.clone());
                let (payload, of) = (first.payload.clone(), Some(first.clone().plain()));
                b.enter_gpu_shared(SharedGpuObject { payload, kind: first.kind, name, with, of })?
            };
            let inherit = object.attributes & nt_types::file::OBJ_INHERIT != 0;
            let h = b.open_gpu_shared(&shared, access, inherit)?;
            out(block, &[h.0])
        }
        Request::Close { object, kind } => {
            b.gpu_object(Source::Handle(object), kind)?;
            b.handles.remove(object)?;
            Ok(NtReply::Status(NtStatus::SUCCESS))
        }
        Request::CreateKeyedMutex { key } => {
            let state = KeyedMutex { key, held: false, fence_value: 0, waiters: Vec::new() };
            let what = What::KeyedMutex(Mutex::new(state));
            let obj = Arc::new(SharedGpuObject::new(what, GpuKind::KeyedMutex, None));
            let global = b.gpu_global(&obj)?;
            let h = open(b, &obj)?;
            out(block, &[h.0, global.into()])
        }
        Request::Acquire { mutex, key, event } => {
            let obj = b.gpu_object(Source::Handle(mutex), Kind::KeyedMutex)?;
            let event = match event {
                Some(h) => Some(sync_of(b, h, SyncKind::Event, nt_types::sync::event::MODIFY_STATE)?),
                None => None,
            };
            let mut m = obj.keyed_mutex()?;
            if !m.held && m.key == key {
                m.held = true;
                let value = m.fence_value;
                drop(m);
                return out(block, &[value]);
            }
            // The waiters that gave up closed their events.
            m.waiters.retain(|w| w.strong_count() != 0);
            m.waiters.extend(event.as_ref().map(Arc::downgrade));
            Err(NtStatus::PENDING)
        }
        Request::Release { mutex, key, fence_value } => {
            let obj = b.gpu_object(Source::Handle(mutex), Kind::KeyedMutex)?;
            let mut m = obj.keyed_mutex()?;
            if !m.held {
                return Err(NtStatus::INVALID_PARAMETER);
            }
            (m.key, m.held, m.fence_value) = (key, false, fence_value);
            for event in m.waiters.drain(..).filter_map(|w| w.upgrade()) {
                let _ = b.engine.set_event(&event.obj);
            }
            Ok(NtReply::Status(NtStatus::SUCCESS))
        }
    }
}
