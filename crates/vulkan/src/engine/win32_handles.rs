//! The engine's side of Vulkan's Win32 external handles (D938): the
//! commands that take or return a Win32 handle, and the structures that
//! carry handle types, rewritten for the host's file descriptors by the
//! rules of [`crate::external`].
//!
//! A Win32 handle is made when the program first asks for one: the host
//! driver exports the object as an `OPAQUE_FD`, the host keeps the
//! descriptor in a shared GPU object of the handle table, and each request
//! after that opens another handle to the same object. The engine keeps
//! the object while the Vulkan object lives (its export record). An object that
//! was imported from a Win32 handle gives handles to the shared object it came
//! from (D1661): DXVK asks for one of each image it opens.

use core::mem::offset_of;

use nt_types::vulkan::{self as vk, BLOCK_SLOTS, Command, result};

use super::{CallError, Engine, Host, Shared, failed, vk_result};
use crate::dispatch::DispatchError;
use crate::external::{self as x, Class, Edit, bits, st};
use crate::layout::{BaseStructure, field_u32, field_u64, set_field_u32, set_field_u64};
use crate::memory::{Fault, Memory, Scratch};

/// What one exportable object's Win32 handles are made with.
#[derive(Clone, Debug)]
pub(super) struct Export {
    pub device: u64,
    /// The handle types the program asked to export (`VkExport*Info`).
    pub types: u32,
    /// The NT name (`VkExport*Win32HandleInfoKHR`).
    pub name: Option<Vec<u16>>,
    /// The handles' access, and whether they are inheritable.
    pub access: u32,
    pub inherit: bool,
    /// The shared GPU object, once a handle was asked for.
    pub shared: Option<Shared>,
}

impl Export {
    /// The record of an object of `class` that `device` imported from
    /// `shared`.
    fn imported(device: u64, class: Class, shared: Shared) -> Export {
        Export { device, types: class.over_fd(), name: None, access: GENERIC_ALL, inherit: false, shared: Some(shared) }
    }
}

/// `GENERIC_ALL`: a handle's access when the program names none
/// (`dwAccess` 0, or no `VkExport*Win32HandleInfoKHR`; inferred).
const GENERIC_ALL: u32 = 0x1000_0000;
const SEMAPHORE_TYPE_CREATE_INFO: u32 = 1_000_207_002;
const SEMAPHORE_TYPE_TIMELINE: u32 = 1;
/// `VK_SEMAPHORE_IMPORT_TEMPORARY_BIT` and `VK_FENCE_IMPORT_TEMPORARY_BIT`.
const IMPORT_TEMPORARY: u32 = 1;
/// A guest fault inside a chain rule (no `VkResult` has this value).
const FAULT: i32 = i32::MIN;
/// The longest chain searched.
const MAX_CHAIN: usize = 4096;

/// The host's export command and its info's `sType`.
fn fd_get(class: Class) -> (&'static str, u32) {
    match class {
        Class::Memory => ("vkGetMemoryFdKHR", st::MEMORY_GET_FD_INFO),
        Class::Semaphore => ("vkGetSemaphoreFdKHR", st::SEMAPHORE_GET_FD_INFO),
        Class::Fence => ("vkGetFenceFdKHR", st::FENCE_GET_FD_INFO),
    }
}

/// The host's import command and its info's `sType` (semaphores, fences).
fn fd_import(class: Class) -> (&'static str, u32) {
    match class {
        Class::Semaphore => ("vkImportSemaphoreFdKHR", st::IMPORT_SEMAPHORE_FD_INFO),
        Class::Memory | Class::Fence => ("vkImportFenceFdKHR", st::IMPORT_FENCE_FD_INFO),
    }
}

/// The first node of `sType` `ty` in the chain at `head`.
pub(super) fn find_in_chain(mem: &dyn Memory, head: u64, ty: u32) -> Result<Option<u64>, Fault> {
    let mut p = head;
    for _ in 0..MAX_CHAIN {
        if p == 0 {
            return Ok(None);
        }
        if mem.read_u32(p)? == ty {
            return Ok(Some(p));
        }
        p = mem.read_u64(p + offset_of!(BaseStructure, p_next) as u64)?;
    }
    Ok(None)
}

/// The structure at `top` in scratch memory copied with `node` linked
/// right after it.
fn link_after(scratch: &mut dyn Scratch, top: u64, mut node: Vec<u8>) -> Result<u64, Fault> {
    let size = vk::structure(scratch.read_u32(top)?).ok_or(Fault)?.size as usize;
    let mut bytes = vec![0u8; size];
    scratch.read(top, &mut bytes)?;
    set_field_u64(&mut node, offset_of!(BaseStructure, p_next), field_u64(&bytes, offset_of!(BaseStructure, p_next)));
    let n = scratch.put(&node);
    set_field_u64(&mut bytes, offset_of!(BaseStructure, p_next), n);
    Ok(scratch.put(&bytes))
}

/// A `VkSemaphoreTypeCreateInfo` for a timeline semaphore.
fn timeline_info() -> Vec<u8> {
    let mut t = vec![0u8; 32];
    set_field_u32(&mut t, 0, SEMAPHORE_TYPE_CREATE_INFO);
    set_field_u32(&mut t, 16, SEMAPHORE_TYPE_TIMELINE);
    t
}

/// A rule that gives a handle-type mask at offset 16 the host's types.
fn map_types(class: Class) -> impl FnMut(u32, Vec<u8>) -> Result<Edit, i32> {
    move |_, mut b| {
        let t = field_u32(&b, offset_of!(x::HandleTypes, handle_types));
        let h = class.to_host(t);
        if h == t {
            return Ok(Edit::Keep);
        }
        set_field_u32(&mut b, offset_of!(x::HandleTypes, handle_types), h);
        Ok(Edit::Replace(b))
    }
}

/// A rewritten chain's outcome as the call's: a fault, a `VkResult` to
/// answer, or the new address.
enum Rewritten {
    At(u64),
    Answer(u64),
}

fn rewritten(command: &Command, r: Result<Result<u64, i32>, Fault>) -> Result<Rewritten, CallError> {
    match r? {
        Ok(at) => Ok(Rewritten::At(at)),
        Err(FAULT) => Err(CallError::Fault),
        Err(e) => Ok(Rewritten::Answer(failed(command, e))),
    }
}

/// `VkExport*Win32HandleInfoKHR`: the NT name, the access and whether the
/// handles are inheritable (`SECURITY_ATTRIBUTES.bInheritHandle`).
fn export_info(mem: &dyn Memory, b: &[u8]) -> Result<(Option<Vec<u16>>, u32, bool), Fault> {
    let attributes = field_u64(b, offset_of!(x::ExportWin32, p_attributes));
    let inherit =
        attributes != 0 && mem.read_u32(attributes + offset_of!(x::SecurityAttributes, inherit_handle) as u64)? != 0;
    let access = match field_u32(b, offset_of!(x::ExportWin32, dw_access)) {
        0 => GENERIC_ALL,
        a => a,
    };
    let name = match field_u64(b, offset_of!(x::ExportWin32, name)) {
        0 => None,
        p => Some(x::nt_object_name(&x::read_wide(mem, p)?)),
    };
    Ok((name, access, inherit))
}

impl<F: Copy> Engine<F> {
    /// The shared GPU object a Win32 handle of `class` and type `ty` names:
    /// a KMT handle's, an NT handle's of the process's handle table, else the
    /// named object.
    fn shared_for<H: Host<Fn = F>>(
        &self,
        host: &H,
        mem: &dyn Memory,
        class: Class,
        ty: u32,
        handle: u64,
        name: u64,
    ) -> Result<Option<Shared>, Fault> {
        if !class.is_served(ty) {
            return Ok(None);
        }
        Ok(if class.kmt() & ty != 0 {
            host.shared_of_global(handle, class)
        } else if handle != 0 {
            host.shared_of_handle(handle, class)
        } else if name != 0 {
            host.shared_by_name(&x::nt_object_name(&x::read_wide(mem, name)?), class)
        } else {
            None
        })
    }

    /// The object a Win32 handle names and a descriptor for a driver's import
    /// of it, or the `VkResult`: `VK_ERROR_INVALID_EXTERNAL_HANDLE` for a handle that
    /// names no shared object of the class ([`FAULT`] for a bad name).
    fn import_fd<H: Host<Fn = F>>(
        &self,
        host: &H,
        mem: &dyn Memory,
        class: Class,
        ty: u32,
        handle: u64,
        name: u64,
    ) -> Result<(Shared, i32), i32> {
        let shared = self.shared_for(host, mem, class, ty, handle, name).map_err(|_| FAULT)?;
        let shared = shared.ok_or(x::ERROR_INVALID_EXTERNAL_HANDLE)?;
        let fd = host.dup_shared(&shared).ok_or(x::ERROR_INVALID_EXTERNAL_HANDLE)?;
        Ok((shared, fd))
    }

    /// `vkGet{Memory,Semaphore,Fence}Win32HandleKHR(device, pGetInfo,
    /// pHandle)`.
    pub(super) fn win32_get<H: Host<Fn = F>>(
        &self,
        host: &H,
        mem: &dyn Memory,
        scratch: &mut dyn Scratch,
        class: Class,
        a: &[u64; BLOCK_SLOTS],
    ) -> Result<u64, CallError> {
        let (device, info, out) = (a[0], a[1], a[2]);
        let instance = self.read().registry.instance_of_device(device).ok_or(DispatchError::UnknownHandle)?;
        let object = mem.read_u64(info + offset_of!(x::GetInfo, object) as u64)?;
        let ty = mem.read_u32(info + offset_of!(x::GetInfo, handle_type) as u64)?;
        let key = (class, object);
        let Some(export) = self.read().exports.get(&key).cloned() else {
            return Ok(vk_result(result::ERROR_UNKNOWN));
        };
        if export.device != device || !class.is_served(ty) || export.types & ty == 0 {
            return Ok(vk_result(result::ERROR_UNKNOWN));
        }
        let shared = match export.shared {
            Some(s) => s,
            None => {
                let (name, get_type) = fd_get(class);
                let Some(f) = host.device_proc(instance, device, name) else {
                    return Ok(vk_result(result::ERROR_UNKNOWN));
                };
                let mut g = [0u8; size_of::<x::GetInfo>()];
                set_field_u32(&mut g, offset_of!(x::GetInfo, s_type), get_type);
                set_field_u64(&mut g, offset_of!(x::GetInfo, object), object);
                set_field_u32(&mut g, offset_of!(x::GetInfo, handle_type), bits::OPAQUE_FD);
                let get = scratch.put(&g);
                let fd_out = scratch.alloc(4);
                let r = host.call(f, &[device, get, fd_out], &[]) as u32 as i32;
                if r != result::SUCCESS {
                    return Ok(vk_result(r));
                }
                let fd = scratch.read_u32(fd_out)? as i32;
                let made = match host.share_fd(fd, class, export.name.as_deref()) {
                    Ok(s) => s,
                    Err(e) => return Ok(vk_result(e)),
                };
                // Another thread may have made it meanwhile: the first stays.
                let mut s = self.write();
                match s.exports.get_mut(&key) {
                    Some(e) => e.shared.get_or_insert(made).clone(),
                    None => return Ok(vk_result(result::ERROR_UNKNOWN)),
                }
            }
        };
        let handle = if class.kmt() & ty != 0 {
            host.global_of(&shared)
        } else {
            host.open_shared(&shared, export.access, export.inherit)
        };
        let handle = match handle {
            Ok(h) => h,
            Err(e) => return Ok(vk_result(e)),
        };
        mem.write_u64(out, handle)?;
        Ok(vk_result(result::SUCCESS))
    }

    /// `vkImport{Semaphore,Fence}Win32HandleKHR(device, pImportInfo)`.
    pub(super) fn win32_import<H: Host<Fn = F>>(
        &self,
        host: &H,
        mem: &dyn Memory,
        scratch: &mut dyn Scratch,
        class: Class,
        a: &[u64; BLOCK_SLOTS],
    ) -> Result<u64, CallError> {
        let device = a[0];
        let instance = self.read().registry.instance_of_device(device).ok_or(DispatchError::UnknownHandle)?;
        let mut b = [0u8; size_of::<x::ImportSyncWin32>()];
        mem.read(a[1], &mut b)?;
        let field = |off: usize| field_u64(&b, off);
        let (object, handle, name) = (
            field(offset_of!(x::ImportSyncWin32, object)),
            field(offset_of!(x::ImportSyncWin32, handle)),
            field(offset_of!(x::ImportSyncWin32, name)),
        );
        let flags = field_u32(&b, offset_of!(x::ImportSyncWin32, flags));
        let ty = field_u32(&b, offset_of!(x::ImportSyncWin32, handle_type));
        let (import, import_type) = fd_import(class);
        let Some(f) = host.device_proc(instance, device, import) else {
            return Ok(vk_result(x::ERROR_INVALID_EXTERNAL_HANDLE));
        };
        let (shared, fd) = match self.import_fd(host, mem, class, ty, handle, name) {
            Ok(found) => found,
            Err(FAULT) => return Err(CallError::Fault),
            Err(e) => return Ok(vk_result(e)),
        };
        let mut i = [0u8; size_of::<x::ImportSyncFd>()];
        set_field_u32(&mut i, offset_of!(x::ImportSyncFd, s_type), import_type);
        set_field_u64(&mut i, offset_of!(x::ImportSyncFd, object), object);
        set_field_u32(&mut i, offset_of!(x::ImportSyncFd, flags), flags);
        set_field_u32(&mut i, offset_of!(x::ImportSyncFd, handle_type), bits::OPAQUE_FD);
        set_field_u32(&mut i, offset_of!(x::ImportSyncFd, fd), fd as u32);
        let info = scratch.put(&i);
        let r = host.call(f, &[device, info], &[]) as u32 as i32;
        if r != result::SUCCESS {
            // A failed import leaves the descriptor with the caller.
            host.close_fd(fd);
        } else if flags & IMPORT_TEMPORARY == 0 {
            self.write().exports.insert((class, object), Export::imported(device, class, shared));
        }
        Ok(vk_result(r))
    }

    /// `vkGetMemoryWin32HandlePropertiesKHR(device, handleType, handle,
    /// pMemoryWin32HandleProperties)`: a shared payload may be bound to
    /// the device-local memory types (inferred).
    pub(super) fn memory_win32_properties<H: Host<Fn = F>>(
        &self,
        host: &H,
        mem: &dyn Memory,
        scratch: &mut dyn Scratch,
        a: &[u64; BLOCK_SLOTS],
    ) -> Result<u64, CallError> {
        let (device, ty, handle, props) = (a[0], a[1] as u32, a[2], a[3]);
        let physical = self.read().physical_of.get(&device).copied().ok_or(DispatchError::UnknownHandle)?;
        // Not the opaque types (the command's valid usage).
        if Class::Memory.non_opaque() & ty == 0 || self.shared_for(host, mem, Class::Memory, ty, handle, 0)?.is_none() {
            return Ok(vk_result(x::ERROR_INVALID_EXTERNAL_HANDLE));
        }
        let index = vk::command_index("vkGetPhysicalDeviceMemoryProperties").expect("core command");
        let f = self.read().registry.resolve(index, physical)?;
        let out = scratch.alloc(size_of::<x::PhysicalDeviceMemoryProperties>());
        host.call(f, &[physical, out], &[]);
        let mut p = vec![0u8; size_of::<x::PhysicalDeviceMemoryProperties>()];
        scratch.read(out, &mut p)?;
        let at = props + offset_of!(x::MemoryWin32Properties, memory_type_bits) as u64;
        mem.write_u32(at, x::device_local_types(&p))?;
        Ok(vk_result(result::SUCCESS))
    }

    /// `vkAllocateMemory`, `vkCreateSemaphore`, `vkCreateFence` (device,
    /// pInfo, pAllocator, pObject): the export types become the host's, the
    /// Win32 export info is recorded and taken out, a Win32 import becomes
    /// a descriptor import, and a D3D12 fence is a timeline semaphore.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn create_exportable<H: Host<Fn = F>>(
        &self,
        host: &H,
        mem: &dyn Memory,
        scratch: &mut dyn Scratch,
        class: Class,
        command: &Command,
        index: u16,
        a: &[u64; BLOCK_SLOTS],
    ) -> Result<u64, CallError> {
        let (export_type, win32_type) = match class {
            Class::Memory => (st::EXPORT_MEMORY_ALLOCATE_INFO, st::EXPORT_MEMORY_WIN32_HANDLE_INFO),
            Class::Semaphore => (st::EXPORT_SEMAPHORE_CREATE_INFO, st::EXPORT_SEMAPHORE_WIN32_HANDLE_INFO),
            Class::Fence => (st::EXPORT_FENCE_CREATE_INFO, st::EXPORT_FENCE_WIN32_HANDLE_INFO),
        };
        let memory = [export_type, win32_type, st::IMPORT_MEMORY_WIN32_HANDLE_INFO];
        let semaphore = [export_type, win32_type, SEMAPHORE_TYPE_CREATE_INFO];
        let types: &[u32] = match class {
            Class::Memory => &memory,
            Class::Semaphore => &semaphore,
            Class::Fence => &memory[..2],
        };
        // A D3D12 fence is a timeline semaphore (as Proton makes it).
        let head = mem.read_u64(a[1] + offset_of!(BaseStructure, p_next) as u64)?;
        let d3d12 = class == Class::Semaphore
            && match find_in_chain(mem, head, export_type)? {
                Some(e) => mem.read_u32(e + offset_of!(x::HandleTypes, handle_types) as u64)? & bits::D3D12_FENCE != 0,
                None => false,
            };
        let mut export =
            Export { device: a[0], types: 0, name: None, access: GENERIC_ALL, inherit: false, shared: None };
        let mut imported: Vec<i32> = Vec::new();
        let mut from: Option<Shared> = None;
        let mut typed = false;
        let r = x::rewrite_struct(mem, scratch, a[1], types, |ty, mut b| {
            if ty == export_type {
                let t = field_u32(&b, offset_of!(x::HandleTypes, handle_types));
                export.types = t & class.over_fd();
                set_field_u32(&mut b, offset_of!(x::HandleTypes, handle_types), class.to_host(t));
                Ok(Edit::Replace(b))
            } else if ty == win32_type {
                let (name, access, inherit) = export_info(mem, &b).map_err(|_| FAULT)?;
                (export.name, export.access, export.inherit) = (name, access, inherit);
                Ok(Edit::Drop)
            } else if ty == SEMAPHORE_TYPE_CREATE_INFO {
                typed = true;
                if !d3d12 {
                    return Ok(Edit::Keep);
                }
                set_field_u32(&mut b, 16, SEMAPHORE_TYPE_TIMELINE);
                Ok(Edit::Replace(b))
            } else {
                // `VkImportMemoryWin32HandleInfoKHR`.
                let handle_type = field_u32(&b, offset_of!(x::ImportMemoryWin32, handle_type));
                let handle = field_u64(&b, offset_of!(x::ImportMemoryWin32, handle));
                let name = field_u64(&b, offset_of!(x::ImportMemoryWin32, name));
                let (shared, fd) = self.import_fd(host, mem, class, handle_type, handle, name)?;
                imported.push(fd);
                from = Some(shared);
                let mut i = vec![0u8; size_of::<x::ImportMemoryFd>()];
                set_field_u32(&mut i, offset_of!(x::ImportMemoryFd, s_type), st::IMPORT_MEMORY_FD_INFO);
                set_field_u32(&mut i, offset_of!(x::ImportMemoryFd, handle_type), bits::OPAQUE_FD);
                set_field_u32(&mut i, offset_of!(x::ImportMemoryFd, fd), fd as u32);
                Ok(Edit::Replace(i))
            }
        });
        let close = |fds: &[i32]| fds.iter().for_each(|&fd| host.close_fd(fd));
        let mut info = match rewritten(command, r) {
            Ok(Rewritten::At(at)) => at,
            Ok(Rewritten::Answer(v)) => {
                close(&imported);
                return Ok(v);
            }
            Err(e) => {
                close(&imported);
                return Err(e);
            }
        };
        if d3d12 && !typed {
            info = link_after(scratch, info, timeline_info())?;
        }
        let mut b = *a;
        b[1] = info;
        let r = match self.forward(host, command, index, &b) {
            Ok(r) => r,
            Err(e) => {
                close(&imported);
                return Err(e);
            }
        };
        if r as i32 != result::SUCCESS {
            close(&imported);
            return Ok(r);
        }
        if let Some(shared) = from {
            export = Export::imported(a[0], class, shared);
        }
        if export.types != 0 {
            let object = mem.read_u64(a[3])?;
            self.write().exports.insert((class, object), export);
        }
        Ok(r)
    }

    /// `vkCreateBuffer` and `vkCreateImage`: the external memory handle
    /// types are the host's.
    pub(super) fn create_resource<H: Host<Fn = F>>(
        &self,
        host: &H,
        mem: &dyn Memory,
        scratch: &mut dyn Scratch,
        command: &Command,
        index: u16,
        a: &[u64; BLOCK_SLOTS],
    ) -> Result<u64, CallError> {
        let types = [st::EXTERNAL_MEMORY_BUFFER_CREATE_INFO, st::EXTERNAL_MEMORY_IMAGE_CREATE_INFO];
        match rewritten(command, x::rewrite_struct(mem, scratch, a[1], &types, map_types(Class::Memory)))? {
            Rewritten::Answer(v) => Ok(v),
            Rewritten::At(at) => {
                let mut b = *a;
                b[1] = at;
                self.forward(host, command, index, &b)
            }
        }
    }

    /// `vkGetDevice{Buffer,Image,ImageSparse}MemoryRequirements(device,
    /// pInfo, ...)`: as [`Engine::create_resource`] for the create info in
    /// `pInfo`.
    pub(super) fn device_requirements<H: Host<Fn = F>>(
        &self,
        host: &H,
        mem: &dyn Memory,
        scratch: &mut dyn Scratch,
        command: &Command,
        index: u16,
        a: &[u64; BLOCK_SLOTS],
    ) -> Result<u64, CallError> {
        let at = a[1] + offset_of!(x::DeviceRequirementsInfo, p_create_info) as u64;
        let create = mem.read_u64(at)?;
        if create == 0 {
            return self.forward(host, command, index, a);
        }
        let types = [st::EXTERNAL_MEMORY_BUFFER_CREATE_INFO, st::EXTERNAL_MEMORY_IMAGE_CREATE_INFO];
        let copy = match rewritten(command, x::rewrite_struct(mem, scratch, create, &types, map_types(Class::Memory)))?
        {
            Rewritten::Answer(v) => return Ok(v),
            Rewritten::At(c) if c == create => return self.forward(host, command, index, a),
            Rewritten::At(c) => c,
        };
        let size =
            vk::structure(mem.read_u32(a[1])?).map_or(size_of::<x::DeviceRequirementsInfo>(), |s| s.size as usize);
        let mut info = vec![0u8; size];
        mem.read(a[1], &mut info)?;
        set_field_u64(&mut info, offset_of!(x::DeviceRequirementsInfo, p_create_info), copy);
        let mut b = *a;
        b[1] = scratch.put(&info);
        self.forward(host, command, index, &b)
    }

    /// `vkQueueSubmit(queue, submitCount, pSubmits, fence)`: a D3D12
    /// fence's values are a timeline semaphore's (the same layout).
    pub(super) fn queue_submit<H: Host<Fn = F>>(
        &self,
        host: &H,
        mem: &dyn Memory,
        scratch: &mut dyn Scratch,
        command: &Command,
        index: u16,
        a: &[u64; BLOCK_SLOTS],
    ) -> Result<u64, CallError> {
        let (count, submits) = (a[1] as u32 as u64, a[2]);
        if count == 0 || submits == 0 {
            return self.forward(host, command, index, a);
        }
        const SIZE: u64 = size_of::<x::SubmitInfo>() as u64;
        let mut changed = false;
        // Read one by one: a count past the array faults before it costs
        // memory.
        let mut copy = Vec::new();
        for i in 0..count {
            let mut s = [0u8; SIZE as usize];
            mem.read(submits.checked_add(i * SIZE).ok_or(Fault)?, &mut s)?;
            let head = field_u64(&s, offset_of!(x::SubmitInfo, p_next));
            let rule = |_, mut b: Vec<u8>| {
                set_field_u32(&mut b, 0, st::TIMELINE_SEMAPHORE_SUBMIT_INFO);
                Ok(Edit::Replace(b))
            };
            match x::rewrite_chain(mem, scratch, head, &[st::D3D12_FENCE_SUBMIT_INFO], rule)? {
                Ok(h) if h != head => {
                    changed = true;
                    set_field_u64(&mut s, offset_of!(x::SubmitInfo, p_next), h);
                }
                Ok(_) => {}
                Err(e) => return Ok(vk_result(e)),
            }
            copy.extend_from_slice(&s);
        }
        if !changed {
            return self.forward(host, command, index, a);
        }
        let mut b = *a;
        b[2] = scratch.put(&copy);
        self.forward(host, command, index, &b)
    }

    /// `vkGetPhysicalDeviceExternal{Buffer,Semaphore,Fence}Properties(
    /// physicalDevice, pInfo, pProperties)`: a Win32 type is asked as the
    /// host's `OPAQUE_FD`, and the answer's types are the guest's; a type
    /// the guest was not offered is not supported (all zero, as the
    /// command answers an unsupported type).
    #[allow(clippy::too_many_arguments)]
    pub(super) fn external_properties<H: Host<Fn = F>>(
        &self,
        host: &H,
        mem: &dyn Memory,
        scratch: &mut dyn Scratch,
        class: Class,
        command: &Command,
        index: u16,
        a: &[u64; BLOCK_SLOTS],
    ) -> Result<u64, CallError> {
        let (size, type_at, export_at, compatible_at) = match class {
            Class::Memory => (
                size_of::<x::ExternalBufferInfo>(),
                offset_of!(x::ExternalBufferInfo, handle_type),
                offset_of!(x::ExternalMemoryAnswer, properties)
                    + offset_of!(x::ExternalMemoryProperties, export_from_imported),
                offset_of!(x::ExternalMemoryAnswer, properties) + offset_of!(x::ExternalMemoryProperties, compatible),
            ),
            Class::Semaphore | Class::Fence => (
                size_of::<x::HandleTypes>(),
                offset_of!(x::HandleTypes, handle_types),
                offset_of!(x::ExternalSyncAnswer, export_from_imported),
                offset_of!(x::ExternalSyncAnswer, compatible),
            ),
        };
        let mut info = vec![0u8; size];
        mem.read(a[1], &mut info)?;
        let ty = field_u32(&info, type_at);
        let props = a[2];
        let b = if class.is_served(ty) {
            set_field_u32(&mut info, type_at, bits::OPAQUE_FD);
            let mut copy = scratch.put(&info);
            if class == Class::Semaphore && ty == bits::D3D12_FENCE {
                let head = field_u64(&info, offset_of!(BaseStructure, p_next));
                if find_in_chain(mem, head, SEMAPHORE_TYPE_CREATE_INFO)?.is_none() {
                    copy = link_after(scratch, copy, timeline_info())?;
                }
            }
            let mut b = *a;
            b[1] = copy;
            b
        } else if ty.count_ones() == 1 && class.passthrough() & ty != 0 {
            *a
        } else {
            // Features, export-from and compatible types: none.
            mem.write(props + 16, &[0u8; 12])?;
            return Ok(0);
        };
        let r = self.forward(host, command, index, &b)?;
        for at in [export_at, compatible_at] {
            let p = props + at as u64;
            mem.write_u32(p, class.to_guest(mem.read_u32(p)?))?;
        }
        Ok(r)
    }

    /// `vkGetPhysicalDeviceImageFormatProperties2(physicalDevice,
    /// pImageFormatInfo, pImageFormatProperties)`: the external handle type
    /// asked is the host's, and the answer's types are the guest's; a type
    /// the guest was not offered is `VK_ERROR_FORMAT_NOT_SUPPORTED`.
    pub(super) fn image_format_properties<H: Host<Fn = F>>(
        &self,
        host: &H,
        mem: &dyn Memory,
        scratch: &mut dyn Scratch,
        command: &Command,
        index: u16,
        a: &[u64; BLOCK_SLOTS],
    ) -> Result<u64, CallError> {
        let head = mem.read_u64(a[1] + offset_of!(BaseStructure, p_next) as u64)?;
        let Some(ext) = find_in_chain(mem, head, st::PHYSICAL_DEVICE_EXTERNAL_IMAGE_FORMAT_INFO)? else {
            return self.forward(host, command, index, a);
        };
        let ty = mem.read_u32(ext + offset_of!(x::HandleTypes, handle_types) as u64)?;
        let mut b = *a;
        if Class::Memory.is_served(ty) {
            let types = [st::PHYSICAL_DEVICE_EXTERNAL_IMAGE_FORMAT_INFO];
            match rewritten(command, x::rewrite_struct(mem, scratch, a[1], &types, map_types(Class::Memory)))? {
                Rewritten::Answer(v) => return Ok(v),
                Rewritten::At(at) => b[1] = at,
            }
        } else if ty != 0 && !(ty.count_ones() == 1 && Class::Memory.passthrough() & ty != 0) {
            return Ok(vk_result(x::ERROR_FORMAT_NOT_SUPPORTED));
        }
        let r = self.forward(host, command, index, &b)?;
        if r as i32 != result::SUCCESS {
            return Ok(r);
        }
        let out_head = mem.read_u64(a[2] + offset_of!(BaseStructure, p_next) as u64)?;
        if let Some(p) = find_in_chain(mem, out_head, st::EXTERNAL_IMAGE_FORMAT_PROPERTIES)? {
            let base = p + offset_of!(x::ExternalMemoryAnswer, properties) as u64;
            for at in [
                offset_of!(x::ExternalMemoryProperties, export_from_imported),
                offset_of!(x::ExternalMemoryProperties, compatible),
            ] {
                let q = base + at as u64;
                mem.write_u32(q, Class::Memory.to_guest(mem.read_u32(q)?))?;
            }
        }
        Ok(r)
    }
}
