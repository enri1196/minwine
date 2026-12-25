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
//! The NT object type names are `DxgkSharedResource` and
//! `DxgkSharedSyncObject`, the types Windows gives the handles of D3D
//! shared resources and fences (recalled, not observed by a native run
//! here).

use std::os::fd::OwnedFd;
use std::sync::Arc;

use nt_abi::ObjectAttributes;
use nt_types::{Handle, NtStatus};

use crate::waits::{Named, Use, new_entry, object_name};
use crate::{NtLayer, Object};

/// What a shared GPU object's descriptor exports.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GpuKind {
    /// Device memory (a resource or a heap).
    Resource,
    /// A semaphore, binary or timeline (a D3D12 fence among them).
    Semaphore,
    /// A fence.
    Fence,
}

impl GpuKind {
    /// The NT object type name (`NtQueryObject(ObjectTypeInformation)`).
    pub const fn type_name(self) -> &'static str {
        match self {
            GpuKind::Resource => "DxgkSharedResource",
            GpuKind::Semaphore | GpuKind::Fence => "DxgkSharedSyncObject",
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

/// A shared GPU object, as handles see it.
#[derive(Debug)]
pub struct SharedGpuObject {
    fd: OwnedFd,
    kind: GpuKind,
    /// The full NT name, for a named object.
    name: Option<String>,
}

impl SharedGpuObject {
    pub fn kind(&self) -> GpuKind {
        self.kind
    }

    pub fn name(&self) -> Option<&str> {
        self.name.as_deref()
    }

    /// A new descriptor for the payload, for a driver's import (which takes
    /// ownership of what it is given). `None` when the host has no
    /// descriptor left.
    pub fn dup_fd(&self) -> Option<OwnedFd> {
        self.fd.try_clone().ok()
    }
}

/// The NT name `name` (UTF-16, already under `\BaseNamedObjects\` or the
/// session's directory) as the namespace keys it.
fn nt_name(b: &NtLayer, name: &[u16]) -> Result<String, NtStatus> {
    let oa = ObjectAttributes { root: Handle::NULL, name: Some(name.to_vec()), attributes: 0 };
    object_name(b, &oa, Use::Open)?.ok_or(NtStatus::OBJECT_NAME_INVALID)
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
            Some(n) => Some(nt_name(self, n)?),
            None => None,
        };
        if let Some(n) = &name
            && self.names.find(n, false).is_some()
        {
            return Err(NtStatus::OBJECT_NAME_COLLISION);
        }
        let obj = Arc::new(SharedGpuObject { fd, kind, name: name.clone() });
        if let Some(n) = &name {
            self.names.insert(n, Named::GpuShared(obj.clone()))?;
        }
        Ok(obj)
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
        if h.is_pseudo() {
            return Err(NtStatus::OBJECT_TYPE_MISMATCH);
        }
        match &self.handles.get(h)?.object {
            Object::GpuShared(o) if o.kind == kind => Ok(o.clone()),
            _ => Err(NtStatus::OBJECT_TYPE_MISMATCH),
        }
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
