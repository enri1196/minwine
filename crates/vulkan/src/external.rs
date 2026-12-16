//! Vulkan's Win32 external handles over the host's file descriptors (D938).
//!
//! `VK_KHR_external_memory_win32`, `VK_KHR_external_semaphore_win32` and
//! `VK_KHR_external_fence_win32` are served by minwine over the host's
//! `VK_KHR_external_memory_fd`, `VK_KHR_external_semaphore_fd` and
//! `VK_KHR_external_fence_fd`. Every Win32 handle type a Windows driver
//! serves through one opaque payload maps to the host's `OPAQUE_FD`; the
//! payload's descriptor is kept by a shared GPU object in the process's
//! handle table (nt-layer's `gpushare`), which the runtime reaches through
//! [`crate::engine::Host`].
//!
//! This module holds the pure rules: the handle-type mapping, the
//! structures' layouts, the Win32 object name as an NT name, and the
//! rewriting of `pNext` chains. The engine applies them
//! (`engine/external.rs`).

// Only `offset_of!` and `size_of` use the layout types.
#![allow(dead_code)]

use core::mem::offset_of;

use nt_types::vulkan::{self as vk, result};

use crate::layout::{BaseStructure, set_field_u64};
use crate::memory::{Fault, Memory, Scratch};

/// The served extensions, the host extension each stands on, and the spec
/// version advertised (the pinned registry's).
pub const SERVED: [(&str, &str, u32); 3] = [
    ("VK_KHR_external_memory_win32", "VK_KHR_external_memory_fd", 1),
    ("VK_KHR_external_semaphore_win32", "VK_KHR_external_semaphore_fd", 1),
    ("VK_KHR_external_fence_win32", "VK_KHR_external_fence_fd", 1),
];

/// The host extension a served one stands on.
pub fn host_extension(name: &str) -> Option<&'static str> {
    SERVED.iter().find(|(n, _, _)| *n == name).map(|(_, h, _)| *h)
}

/// A served extension's spec version.
pub fn spec_version(name: &str) -> Option<u32> {
    SERVED.iter().find(|(n, _, _)| *n == name).map(|(_, _, v)| *v)
}

/// The host function a served command stands on, by the served command's
/// name. Its presence on a device says the host extension is enabled.
pub fn host_command(name: &str) -> Option<&'static str> {
    Some(match name {
        "vkGetMemoryWin32HandleKHR" | "vkGetMemoryWin32HandlePropertiesKHR" => "vkGetMemoryFdKHR",
        "vkGetSemaphoreWin32HandleKHR" => "vkGetSemaphoreFdKHR",
        "vkImportSemaphoreWin32HandleKHR" => "vkImportSemaphoreFdKHR",
        "vkGetFenceWin32HandleKHR" => "vkGetFenceFdKHR",
        "vkImportFenceWin32HandleKHR" => "vkImportFenceFdKHR",
        _ => return None,
    })
}

/// What a handle exports.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Class {
    Memory,
    Semaphore,
    Fence,
}

/// `VkExternal*HandleTypeFlagBits` (doc, the registry).
pub mod bits {
    /// The same bit for memory, semaphores and fences.
    pub const OPAQUE_FD: u32 = 0x1;
    pub const OPAQUE_WIN32: u32 = 0x2;
    pub const OPAQUE_WIN32_KMT: u32 = 0x4;
    // Memory.
    pub const D3D11_TEXTURE: u32 = 0x8;
    pub const D3D11_TEXTURE_KMT: u32 = 0x10;
    pub const D3D12_HEAP: u32 = 0x20;
    pub const D3D12_RESOURCE: u32 = 0x40;
    pub const HOST_ALLOCATION: u32 = 0x80;
    pub const HOST_MAPPED_FOREIGN_MEMORY: u32 = 0x100;
    // Semaphores.
    pub const D3D12_FENCE: u32 = 0x8;
}

impl Class {
    /// The Win32 handle types served over the host's `OPAQUE_FD`.
    pub const fn over_fd(self) -> u32 {
        use bits::*;
        match self {
            Class::Memory => {
                OPAQUE_WIN32 | OPAQUE_WIN32_KMT | D3D11_TEXTURE | D3D11_TEXTURE_KMT | D3D12_HEAP | D3D12_RESOURCE
            }
            Class::Semaphore => OPAQUE_WIN32 | OPAQUE_WIN32_KMT | D3D12_FENCE,
            Class::Fence => OPAQUE_WIN32 | OPAQUE_WIN32_KMT,
        }
    }

    /// The global (KMT) handle types among them: not NT handles.
    pub const fn kmt(self) -> u32 {
        match self {
            Class::Memory => bits::OPAQUE_WIN32_KMT | bits::D3D11_TEXTURE_KMT,
            Class::Semaphore | Class::Fence => bits::OPAQUE_WIN32_KMT,
        }
    }

    /// The types `vkGetMemoryWin32HandlePropertiesKHR` takes: not the
    /// opaque ones (doc, its valid usage).
    pub const fn non_opaque(self) -> u32 {
        self.over_fd() & !(bits::OPAQUE_WIN32 | bits::OPAQUE_WIN32_KMT)
    }

    /// Types the guest and the host share as they are: host memory
    /// (`VK_EXT_external_memory_host`, which is offered).
    pub const fn passthrough(self) -> u32 {
        match self {
            Class::Memory => bits::HOST_ALLOCATION | bits::HOST_MAPPED_FOREIGN_MEMORY,
            Class::Semaphore | Class::Fence => 0,
        }
    }

    /// The handle types the guest may name.
    pub const fn guest_types(self) -> u32 {
        self.over_fd() | self.passthrough()
    }

    /// A guest's handle types as the host gets them: any type served over
    /// `OPAQUE_FD` becomes it, host memory stays, and a type the guest was
    /// never offered (the host's own descriptors among them) is dropped.
    pub const fn to_host(self, guest: u32) -> u32 {
        let fd = if guest & self.over_fd() != 0 { bits::OPAQUE_FD } else { 0 };
        (guest & self.passthrough()) | fd
    }

    /// A host answer's handle types as the guest sees them: `OPAQUE_FD`
    /// stands for every type served over it.
    pub const fn to_guest(self, host: u32) -> u32 {
        let win32 = if host & bits::OPAQUE_FD != 0 { self.over_fd() } else { 0 };
        (host & self.passthrough()) | win32
    }

    /// Whether `ty` is one handle type served over `OPAQUE_FD`.
    pub const fn is_served(self, ty: u32) -> bool {
        ty.count_ones() == 1 && ty & self.over_fd() != 0
    }
}

/// `VkStructureType`s (doc, the registry; checked against the generated
/// table in the tests).
pub mod st {
    pub const PHYSICAL_DEVICE_EXTERNAL_IMAGE_FORMAT_INFO: u32 = 1_000_071_000;
    pub const EXTERNAL_IMAGE_FORMAT_PROPERTIES: u32 = 1_000_071_001;
    pub const PHYSICAL_DEVICE_EXTERNAL_BUFFER_INFO: u32 = 1_000_071_002;
    pub const EXTERNAL_BUFFER_PROPERTIES: u32 = 1_000_071_003;
    pub const EXTERNAL_MEMORY_BUFFER_CREATE_INFO: u32 = 1_000_072_000;
    pub const EXTERNAL_MEMORY_IMAGE_CREATE_INFO: u32 = 1_000_072_001;
    pub const EXPORT_MEMORY_ALLOCATE_INFO: u32 = 1_000_072_002;
    pub const IMPORT_MEMORY_WIN32_HANDLE_INFO: u32 = 1_000_073_000;
    pub const EXPORT_MEMORY_WIN32_HANDLE_INFO: u32 = 1_000_073_001;
    pub const MEMORY_WIN32_HANDLE_PROPERTIES: u32 = 1_000_073_002;
    pub const MEMORY_GET_WIN32_HANDLE_INFO: u32 = 1_000_073_003;
    pub const IMPORT_MEMORY_FD_INFO: u32 = 1_000_074_000;
    pub const MEMORY_GET_FD_INFO: u32 = 1_000_074_002;
    pub const PHYSICAL_DEVICE_EXTERNAL_SEMAPHORE_INFO: u32 = 1_000_076_000;
    pub const EXTERNAL_SEMAPHORE_PROPERTIES: u32 = 1_000_076_001;
    pub const EXPORT_SEMAPHORE_CREATE_INFO: u32 = 1_000_077_000;
    pub const IMPORT_SEMAPHORE_WIN32_HANDLE_INFO: u32 = 1_000_078_000;
    pub const EXPORT_SEMAPHORE_WIN32_HANDLE_INFO: u32 = 1_000_078_001;
    pub const D3D12_FENCE_SUBMIT_INFO: u32 = 1_000_078_002;
    pub const SEMAPHORE_GET_WIN32_HANDLE_INFO: u32 = 1_000_078_003;
    pub const IMPORT_SEMAPHORE_FD_INFO: u32 = 1_000_079_000;
    pub const SEMAPHORE_GET_FD_INFO: u32 = 1_000_079_001;
    pub const PHYSICAL_DEVICE_EXTERNAL_FENCE_INFO: u32 = 1_000_112_000;
    pub const EXTERNAL_FENCE_PROPERTIES: u32 = 1_000_112_001;
    pub const EXPORT_FENCE_CREATE_INFO: u32 = 1_000_113_000;
    pub const IMPORT_FENCE_WIN32_HANDLE_INFO: u32 = 1_000_114_000;
    pub const EXPORT_FENCE_WIN32_HANDLE_INFO: u32 = 1_000_114_001;
    pub const FENCE_GET_WIN32_HANDLE_INFO: u32 = 1_000_114_002;
    pub const IMPORT_FENCE_FD_INFO: u32 = 1_000_115_000;
    pub const FENCE_GET_FD_INFO: u32 = 1_000_115_001;
    pub const TIMELINE_SEMAPHORE_SUBMIT_INFO: u32 = 1_000_207_003;
}

/// `VK_ERROR_INVALID_EXTERNAL_HANDLE` (`VK_KHR_external_memory`, offset 3).
pub const ERROR_INVALID_EXTERNAL_HANDLE: i32 = -1_000_072_003;
/// `VK_ERROR_FORMAT_NOT_SUPPORTED`.
pub const ERROR_FORMAT_NOT_SUPPORTED: i32 = -11;

// ---------------------------------------------------------------- layouts

/// A structure whose one field after the head is a handle-type mask:
/// `VkExternalMemory{Buffer,Image}CreateInfo`, `VkExport{Memory,Semaphore,
/// Fence}*Info`, `VkPhysicalDeviceExternal{ImageFormat,Semaphore,Fence}Info`.
#[derive(Debug)]
#[repr(C)]
pub struct HandleTypes {
    pub s_type: u32,
    pub p_next: u64,
    pub handle_types: u32,
}

/// `VkExport{Memory,Semaphore,Fence}Win32HandleInfoKHR`.
#[derive(Debug)]
#[repr(C)]
pub struct ExportWin32 {
    pub s_type: u32,
    pub p_next: u64,
    pub p_attributes: u64,
    pub dw_access: u32,
    pub name: u64,
}

/// `SECURITY_ATTRIBUTES`.
#[derive(Debug)]
#[repr(C)]
pub struct SecurityAttributes {
    pub length: u32,
    pub descriptor: u64,
    pub inherit_handle: u32,
}

/// `VkImportMemoryWin32HandleInfoKHR`.
#[derive(Debug)]
#[repr(C)]
pub struct ImportMemoryWin32 {
    pub s_type: u32,
    pub p_next: u64,
    pub handle_type: u32,
    pub handle: u64,
    pub name: u64,
}

/// `VkImportMemoryFdInfoKHR`.
#[derive(Debug)]
#[repr(C)]
pub struct ImportMemoryFd {
    pub s_type: u32,
    pub p_next: u64,
    pub handle_type: u32,
    pub fd: i32,
}

/// `Vk{Memory,Semaphore,Fence}Get{Win32Handle,Fd}Info*`.
#[derive(Debug)]
#[repr(C)]
pub struct GetInfo {
    pub s_type: u32,
    pub p_next: u64,
    pub object: u64,
    pub handle_type: u32,
}

/// `VkImport{Semaphore,Fence}Win32HandleInfoKHR`.
#[derive(Debug)]
#[repr(C)]
pub struct ImportSyncWin32 {
    pub s_type: u32,
    pub p_next: u64,
    pub object: u64,
    pub flags: u32,
    pub handle_type: u32,
    pub handle: u64,
    pub name: u64,
}

/// `VkImport{Semaphore,Fence}FdInfoKHR`.
#[derive(Debug)]
#[repr(C)]
pub struct ImportSyncFd {
    pub s_type: u32,
    pub p_next: u64,
    pub object: u64,
    pub flags: u32,
    pub handle_type: u32,
    pub fd: i32,
}

/// `VkMemoryWin32HandlePropertiesKHR`.
#[derive(Debug)]
#[repr(C)]
pub struct MemoryWin32Properties {
    pub s_type: u32,
    pub p_next: u64,
    pub memory_type_bits: u32,
}

/// `VkPhysicalDeviceExternalBufferInfo`.
#[derive(Debug)]
#[repr(C)]
pub struct ExternalBufferInfo {
    pub s_type: u32,
    pub p_next: u64,
    pub flags: u32,
    pub usage: u32,
    pub handle_type: u32,
}

/// `VkExternalMemoryProperties`.
#[derive(Debug)]
#[repr(C)]
pub struct ExternalMemoryProperties {
    pub features: u32,
    pub export_from_imported: u32,
    pub compatible: u32,
}

/// `VkExternalBufferProperties` and `VkExternalImageFormatProperties`.
#[derive(Debug)]
#[repr(C)]
pub struct ExternalMemoryAnswer {
    pub s_type: u32,
    pub p_next: u64,
    pub properties: ExternalMemoryProperties,
}

/// `VkExternalSemaphoreProperties` and `VkExternalFenceProperties`.
#[derive(Debug)]
#[repr(C)]
pub struct ExternalSyncAnswer {
    pub s_type: u32,
    pub p_next: u64,
    pub export_from_imported: u32,
    pub compatible: u32,
    pub features: u32,
}

/// `VkSubmitInfo`.
#[derive(Debug)]
#[repr(C)]
pub struct SubmitInfo {
    pub s_type: u32,
    pub p_next: u64,
    pub wait_semaphore_count: u32,
    pub p_wait_semaphores: u64,
    pub p_wait_dst_stage_mask: u64,
    pub command_buffer_count: u32,
    pub p_command_buffers: u64,
    pub signal_semaphore_count: u32,
    pub p_signal_semaphores: u64,
}

/// `VkDevice{Buffer,Image}MemoryRequirements`: the create info they carry.
#[derive(Debug)]
#[repr(C)]
pub struct DeviceRequirementsInfo {
    pub s_type: u32,
    pub p_next: u64,
    pub p_create_info: u64,
}

/// `VkMemoryType`.
#[derive(Debug)]
#[repr(C)]
pub struct MemoryType {
    pub property_flags: u32,
    pub heap_index: u32,
}

/// `VkMemoryHeap`.
#[derive(Debug)]
#[repr(C)]
pub struct MemoryHeap {
    pub size: u64,
    pub flags: u32,
}

/// `VkPhysicalDeviceMemoryProperties`.
#[derive(Debug)]
#[repr(C)]
pub struct PhysicalDeviceMemoryProperties {
    pub memory_type_count: u32,
    pub memory_types: [MemoryType; 32],
    pub memory_heap_count: u32,
    pub memory_heaps: [MemoryHeap; 16],
}

/// `VK_MEMORY_PROPERTY_DEVICE_LOCAL_BIT`.
pub const DEVICE_LOCAL: u32 = 0x1;

/// The memory types `vkGetMemoryWin32HandlePropertiesKHR` answers: the
/// device-local ones of `props` (a `VkPhysicalDeviceMemoryProperties`'
/// bytes). Inferred: a payload another API shared lives in video memory.
pub fn device_local_types(props: &[u8]) -> u32 {
    let count = crate::layout::field_u32(props, offset_of!(PhysicalDeviceMemoryProperties, memory_type_count)).min(32);
    let types = offset_of!(PhysicalDeviceMemoryProperties, memory_types);
    (0..count)
        .filter(|&i| {
            let at = types + i as usize * size_of::<MemoryType>() + offset_of!(MemoryType, property_flags);
            crate::layout::field_u32(props, at) & DEVICE_LOCAL != 0
        })
        .fold(0, |m, i| m | (1 << i))
}

// ---------------------------------------------------------------- names

/// The longest Win32 object name read, in UTF-16 units (`UNICODE_STRING`'s
/// bound).
pub const MAX_NAME: usize = 0x7FFF;

/// A NUL-terminated UTF-16 string from guest memory; `Fault` past the
/// mapping or without a NUL within [`MAX_NAME`] units. Units are read one
/// by one: the guest's string may be unaligned.
pub fn read_wide(mem: &dyn Memory, addr: u64) -> Result<Vec<u16>, Fault> {
    let mut out = Vec::new();
    for i in 0..=MAX_NAME as u64 {
        let mut b = [0u8; 2];
        mem.read(addr.checked_add(2 * i).ok_or(Fault)?, &mut b)?;
        let u = u16::from_le_bytes(b);
        if u == 0 {
            return Ok(out);
        }
        out.push(u);
    }
    Err(Fault)
}

/// The NT name of a Win32 object name, as `CreateEventW` makes it:
/// `Global\x` is `\BaseNamedObjects\x`, `Local\x` and `x` are in the
/// session's directory (D75; the prefixes are case-sensitive, D536).
/// Inferred: Windows names a shared GPU object as it names an event.
pub fn nt_object_name(win32: &[u16]) -> Vec<u16> {
    let starts = |p: &str| win32.len() >= p.len() && p.encode_utf16().zip(win32).all(|(a, &b)| a == b);
    let (dir, skip) = if starts("Global\\") {
        (nt_types::sync::GLOBAL_OBJECTS, 7)
    } else if starts("Local\\") {
        (nt_types::sync::SESSION_OBJECTS, 6)
    } else {
        (nt_types::sync::SESSION_OBJECTS, 0)
    };
    dir.encode_utf16().chain(win32[skip..].iter().copied()).collect()
}

// ---------------------------------------------------------------- chains

/// What a rule does to one node of a chain.
#[derive(Debug, PartialEq, Eq)]
pub enum Edit {
    /// Left as the guest wrote it.
    Keep,
    /// Replaced by these bytes (a structure with its own `sType`; the
    /// `pNext` is set when the chain is linked).
    Replace(Vec<u8>),
    /// Taken out of the chain.
    Drop,
}

/// The longest chain walked: a guard against a loop (as `copy_chain`'s).
const MAX_CHAIN: usize = 4096;

/// The chain at `head` with `rule` applied to each node whose `sType` is
/// in `types` (given the node's bytes, of the registry's size). When every
/// node is kept, the guest's head; else the nodes up to the last edited
/// one copied to scratch memory and linked, the rest still the guest's.
/// The inner `Err` is a `VkResult` to answer: the rule's, or
/// `VK_ERROR_INITIALIZATION_FAILED` for a node of unknown size before an
/// edited one (and for a chain that does not end).
pub fn rewrite_chain(
    mem: &dyn Memory,
    scratch: &mut dyn Scratch,
    head: u64,
    types: &[u32],
    mut rule: impl FnMut(u32, Vec<u8>) -> Result<Edit, i32>,
) -> Result<Result<u64, i32>, Fault> {
    let mut nodes: Vec<(u64, u32, Edit)> = Vec::new();
    let mut p = head;
    while p != 0 {
        if nodes.len() == MAX_CHAIN {
            return Ok(Err(result::ERROR_INITIALIZATION_FAILED));
        }
        let st = mem.read_u32(p)?;
        let edit = if types.contains(&st) {
            let Some(s) = vk::structure(st) else { return Ok(Err(result::ERROR_INITIALIZATION_FAILED)) };
            let mut bytes = vec![0u8; s.size as usize];
            mem.read(p, &mut bytes)?;
            match rule(st, bytes) {
                Ok(e) => e,
                Err(r) => return Ok(Err(r)),
            }
        } else {
            Edit::Keep
        };
        nodes.push((p, st, edit));
        p = mem.read_u64(p + offset_of!(BaseStructure, p_next) as u64)?;
    }
    let Some(last) = nodes.iter().rposition(|(_, _, e)| *e != Edit::Keep) else { return Ok(Ok(head)) };
    let tail = nodes.get(last + 1).map_or(0, |&(addr, _, _)| addr);
    let mut copies = Vec::new();
    for (addr, st, edit) in nodes.drain(..=last) {
        match edit {
            Edit::Drop => {}
            Edit::Replace(bytes) => copies.push(bytes),
            Edit::Keep => {
                let Some(s) = vk::structure(st) else { return Ok(Err(result::ERROR_INITIALIZATION_FAILED)) };
                let mut bytes = vec![0u8; s.size as usize];
                mem.read(addr, &mut bytes)?;
                copies.push(bytes);
            }
        }
    }
    let mut next = tail;
    for bytes in copies.iter_mut().rev() {
        set_field_u64(bytes, offset_of!(BaseStructure, p_next), next);
        next = scratch.put(bytes);
    }
    Ok(Ok(next))
}

/// The structure at `addr` (of a type the registry sizes) with its chain
/// rewritten by [`rewrite_chain`]: `addr` itself when nothing changed,
/// else a copy in scratch memory pointing at the new chain.
pub fn rewrite_struct(
    mem: &dyn Memory,
    scratch: &mut dyn Scratch,
    addr: u64,
    types: &[u32],
    rule: impl FnMut(u32, Vec<u8>) -> Result<Edit, i32>,
) -> Result<Result<u64, i32>, Fault> {
    let next_at = addr + offset_of!(BaseStructure, p_next) as u64;
    let head = mem.read_u64(next_at)?;
    let chain = match rewrite_chain(mem, scratch, head, types, rule)? {
        Ok(c) => c,
        Err(e) => return Ok(Err(e)),
    };
    if chain == head {
        return Ok(Ok(addr));
    }
    let st = mem.read_u32(addr)?;
    let Some(s) = vk::structure(st) else { return Ok(Err(result::ERROR_INITIALIZATION_FAILED)) };
    let mut bytes = vec![0u8; s.size as usize];
    mem.read(addr, &mut bytes)?;
    set_field_u64(&mut bytes, offset_of!(BaseStructure, p_next), chain);
    Ok(Ok(scratch.put(&bytes)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::{field_u32, field_u64, set_field_u32};
    use crate::memory::fake::FakeMemory;

    /// `VkMemoryAllocateInfo`.
    #[allow(dead_code)]
    #[repr(C)]
    struct MemoryAllocateInfo {
        s_type: u32,
        p_next: u64,
        allocation_size: u64,
        memory_type_index: u32,
    }

    #[test]
    fn handle_types_map_to_and_from_opaque_fd() {
        use bits::*;
        // Every Win32 memory type a driver serves through one payload.
        for t in [OPAQUE_WIN32, OPAQUE_WIN32_KMT, D3D11_TEXTURE, D3D11_TEXTURE_KMT, D3D12_HEAP, D3D12_RESOURCE] {
            assert_eq!(Class::Memory.to_host(t), OPAQUE_FD, "{t:#x}");
            assert!(Class::Memory.is_served(t));
        }
        assert_eq!(Class::Memory.to_host(OPAQUE_WIN32 | D3D12_RESOURCE), OPAQUE_FD, "one host type");
        assert_eq!(Class::Memory.to_host(HOST_ALLOCATION), HOST_ALLOCATION, "host memory passes");
        assert_eq!(Class::Memory.to_host(OPAQUE_WIN32 | HOST_ALLOCATION), OPAQUE_FD | HOST_ALLOCATION);
        assert_eq!(Class::Memory.to_host(OPAQUE_FD), 0, "the host's own descriptors are never offered");
        assert_eq!(Class::Memory.to_host(0x200), 0, "dma-buf");
        assert_eq!(Class::Memory.to_guest(OPAQUE_FD | 0x200), Class::Memory.over_fd());
        assert_eq!(Class::Memory.to_guest(0x200), 0);
        assert_eq!(Class::Memory.to_guest(HOST_ALLOCATION), HOST_ALLOCATION);
        assert!(!Class::Memory.is_served(OPAQUE_WIN32 | D3D12_HEAP), "one type at a time");
        assert_eq!(Class::Memory.non_opaque(), D3D11_TEXTURE | D3D11_TEXTURE_KMT | D3D12_HEAP | D3D12_RESOURCE);
        // Semaphores: a D3D12 fence too; SYNC_FD (0x10) is the host's.
        assert_eq!(Class::Semaphore.to_host(D3D12_FENCE), OPAQUE_FD);
        assert_eq!(Class::Semaphore.to_host(0x10), 0);
        assert_eq!(Class::Semaphore.to_guest(OPAQUE_FD | 0x10), OPAQUE_WIN32 | OPAQUE_WIN32_KMT | D3D12_FENCE);
        // Fences: SYNC_FD is 0x8 there.
        assert_eq!(Class::Fence.to_host(OPAQUE_WIN32_KMT), OPAQUE_FD);
        assert_eq!(Class::Fence.to_guest(OPAQUE_FD | 0x8), OPAQUE_WIN32 | OPAQUE_WIN32_KMT);
        assert_eq!(Class::Fence.to_host(0x8), 0);
        assert_eq!(Class::Memory.kmt(), OPAQUE_WIN32_KMT | D3D11_TEXTURE_KMT);
    }

    #[test]
    fn served_extensions_and_commands() {
        assert_eq!(host_extension("VK_KHR_external_memory_win32"), Some("VK_KHR_external_memory_fd"));
        assert_eq!(host_extension("VK_KHR_external_fence_win32"), Some("VK_KHR_external_fence_fd"));
        assert_eq!(host_extension("VK_NV_external_memory_win32"), None);
        assert_eq!(spec_version("VK_KHR_external_semaphore_win32"), Some(1));
        assert_eq!(host_command("vkGetMemoryWin32HandleKHR"), Some("vkGetMemoryFdKHR"));
        assert_eq!(host_command("vkImportSemaphoreWin32HandleKHR"), Some("vkImportSemaphoreFdKHR"));
        assert_eq!(host_command("vkGetMemoryWin32HandleNV"), None);
        for (name, host, _) in SERVED {
            let e = vk::extension(name).unwrap();
            assert_eq!(e.platform, Some("win32"), "{name}");
            assert!(vk::extension(host).unwrap().platform.is_none(), "{host}");
        }
    }

    #[test]
    fn layouts_match_the_registry() {
        let size = |st: u32| vk::structure(st).map(|s| (s.size as usize, s.name));
        let checks: [(u32, usize, &str); 26] = [
            (st::EXTERNAL_MEMORY_BUFFER_CREATE_INFO, size_of::<HandleTypes>(), "VkExternalMemoryBufferCreateInfo"),
            (st::EXTERNAL_MEMORY_IMAGE_CREATE_INFO, size_of::<HandleTypes>(), "VkExternalMemoryImageCreateInfo"),
            (st::EXPORT_MEMORY_ALLOCATE_INFO, size_of::<HandleTypes>(), "VkExportMemoryAllocateInfo"),
            (st::EXPORT_SEMAPHORE_CREATE_INFO, size_of::<HandleTypes>(), "VkExportSemaphoreCreateInfo"),
            (st::EXPORT_FENCE_CREATE_INFO, size_of::<HandleTypes>(), "VkExportFenceCreateInfo"),
            (
                st::PHYSICAL_DEVICE_EXTERNAL_IMAGE_FORMAT_INFO,
                size_of::<HandleTypes>(),
                "VkPhysicalDeviceExternalImageFormatInfo",
            ),
            (
                st::PHYSICAL_DEVICE_EXTERNAL_SEMAPHORE_INFO,
                size_of::<HandleTypes>(),
                "VkPhysicalDeviceExternalSemaphoreInfo",
            ),
            (st::PHYSICAL_DEVICE_EXTERNAL_FENCE_INFO, size_of::<HandleTypes>(), "VkPhysicalDeviceExternalFenceInfo"),
            (st::EXPORT_MEMORY_WIN32_HANDLE_INFO, size_of::<ExportWin32>(), "VkExportMemoryWin32HandleInfoKHR"),
            (st::EXPORT_SEMAPHORE_WIN32_HANDLE_INFO, size_of::<ExportWin32>(), "VkExportSemaphoreWin32HandleInfoKHR"),
            (st::EXPORT_FENCE_WIN32_HANDLE_INFO, size_of::<ExportWin32>(), "VkExportFenceWin32HandleInfoKHR"),
            (st::IMPORT_MEMORY_WIN32_HANDLE_INFO, size_of::<ImportMemoryWin32>(), "VkImportMemoryWin32HandleInfoKHR"),
            (st::IMPORT_MEMORY_FD_INFO, size_of::<ImportMemoryFd>(), "VkImportMemoryFdInfoKHR"),
            (st::MEMORY_GET_WIN32_HANDLE_INFO, size_of::<GetInfo>(), "VkMemoryGetWin32HandleInfoKHR"),
            (st::MEMORY_GET_FD_INFO, size_of::<GetInfo>(), "VkMemoryGetFdInfoKHR"),
            (st::SEMAPHORE_GET_WIN32_HANDLE_INFO, size_of::<GetInfo>(), "VkSemaphoreGetWin32HandleInfoKHR"),
            (st::SEMAPHORE_GET_FD_INFO, size_of::<GetInfo>(), "VkSemaphoreGetFdInfoKHR"),
            (st::FENCE_GET_WIN32_HANDLE_INFO, size_of::<GetInfo>(), "VkFenceGetWin32HandleInfoKHR"),
            (st::FENCE_GET_FD_INFO, size_of::<GetInfo>(), "VkFenceGetFdInfoKHR"),
            (
                st::IMPORT_SEMAPHORE_WIN32_HANDLE_INFO,
                size_of::<ImportSyncWin32>(),
                "VkImportSemaphoreWin32HandleInfoKHR",
            ),
            (st::IMPORT_FENCE_WIN32_HANDLE_INFO, size_of::<ImportSyncWin32>(), "VkImportFenceWin32HandleInfoKHR"),
            (st::IMPORT_SEMAPHORE_FD_INFO, size_of::<ImportSyncFd>(), "VkImportSemaphoreFdInfoKHR"),
            (st::IMPORT_FENCE_FD_INFO, size_of::<ImportSyncFd>(), "VkImportFenceFdInfoKHR"),
            (
                st::MEMORY_WIN32_HANDLE_PROPERTIES,
                size_of::<MemoryWin32Properties>(),
                "VkMemoryWin32HandlePropertiesKHR",
            ),
            (
                st::PHYSICAL_DEVICE_EXTERNAL_BUFFER_INFO,
                size_of::<ExternalBufferInfo>(),
                "VkPhysicalDeviceExternalBufferInfo",
            ),
            (st::EXTERNAL_BUFFER_PROPERTIES, size_of::<ExternalMemoryAnswer>(), "VkExternalBufferProperties"),
        ];
        for (st, ours, name) in checks {
            assert_eq!(size(st), Some((ours, name)), "{name}");
        }
        assert_eq!(size(st::EXTERNAL_IMAGE_FORMAT_PROPERTIES).unwrap().0, size_of::<ExternalMemoryAnswer>());
        assert_eq!(size(st::EXTERNAL_SEMAPHORE_PROPERTIES).unwrap().0, size_of::<ExternalSyncAnswer>());
        assert_eq!(size(st::EXTERNAL_FENCE_PROPERTIES).unwrap().0, size_of::<ExternalSyncAnswer>());
        // A D3D12 fence's submit info is a timeline one with another sType.
        let d3d12 = size(st::D3D12_FENCE_SUBMIT_INFO).unwrap();
        assert_eq!(d3d12, (48, "VkD3D12FenceSubmitInfoKHR"));
        assert_eq!(size(st::TIMELINE_SEMAPHORE_SUBMIT_INFO).unwrap().0, 48);
        assert_eq!(size(4).unwrap(), (size_of::<SubmitInfo>(), "VkSubmitInfo"));
        assert_eq!(offset_of!(ExportWin32, dw_access), 24);
        assert_eq!(offset_of!(ExportWin32, name), 32);
        assert_eq!(offset_of!(ImportMemoryWin32, handle), 24);
        assert_eq!(offset_of!(ImportSyncWin32, handle_type), 28);
        assert_eq!(offset_of!(ImportSyncWin32, name), 40);
        assert_eq!(offset_of!(ImportSyncFd, fd), 32);
        assert_eq!(offset_of!(ExternalBufferInfo, handle_type), 24);
        assert_eq!(offset_of!(ExternalSyncAnswer, features), 24);
        assert_eq!(offset_of!(SecurityAttributes, inherit_handle), 16);
        assert_eq!(size_of::<PhysicalDeviceMemoryProperties>(), 520);
        assert_eq!(offset_of!(DeviceRequirementsInfo, p_create_info), 16);
    }

    #[test]
    fn device_local_types_from_the_memory_properties() {
        let mut p = vec![0u8; size_of::<PhysicalDeviceMemoryProperties>()];
        set_field_u32(&mut p, 0, 3);
        let ty = |i: usize| offset_of!(PhysicalDeviceMemoryProperties, memory_types) + i * 8;
        set_field_u32(&mut p, ty(0), DEVICE_LOCAL);
        set_field_u32(&mut p, ty(1), 0x6);
        set_field_u32(&mut p, ty(2), DEVICE_LOCAL | 0x6);
        set_field_u32(&mut p, ty(3), DEVICE_LOCAL);
        assert_eq!(device_local_types(&p), 0b101, "only the counted types");
    }

    #[test]
    fn win32_names_become_nt_names() {
        let w = |s: &str| s.encode_utf16().collect::<Vec<u16>>();
        let s = |v: Vec<u16>| String::from_utf16(&v).unwrap();
        assert_eq!(s(nt_object_name(&w("heap"))), r"\Sessions\1\BaseNamedObjects\heap");
        assert_eq!(s(nt_object_name(&w("Local\\heap"))), r"\Sessions\1\BaseNamedObjects\heap");
        assert_eq!(s(nt_object_name(&w("Global\\heap"))), r"\BaseNamedObjects\heap");
        assert_eq!(s(nt_object_name(&w("GLOBAL\\heap"))), r"\Sessions\1\BaseNamedObjects\GLOBAL\heap", "case matters");
        let m = FakeMemory::new();
        let at = m.map(&[b'h', 0, b'i', 0, 0, 0]);
        assert_eq!(read_wide(&m, at), Ok(w("hi")));
        assert_eq!(read_wide(&m, m.map(&[b'h', 0])), Err(Fault), "no NUL in the mapping");
    }

    /// A chain of `(sType, size)` nodes in fake memory; its head.
    fn chain(m: &FakeMemory, nodes: &[(u32, usize)]) -> Vec<u64> {
        let addrs: Vec<u64> = nodes.iter().map(|&(_, n)| m.zeroed(n)).collect();
        for (i, &(st, _)) in nodes.iter().enumerate() {
            m.write_u32(addrs[i], st).unwrap();
            m.write_u64(addrs[i] + offset_of!(BaseStructure, p_next) as u64, addrs.get(i + 1).copied().unwrap_or(0))
                .unwrap();
        }
        addrs
    }

    #[test]
    fn chains_are_rewritten_up_to_the_last_edit() {
        let m = FakeMemory::new();
        let dedicated = 1_000_127_001; // VkMemoryDedicatedAllocateInfo, 32 bytes
        let flags = 1_000_060_000; // VkMemoryAllocateFlagsInfo, 24 bytes
        let a = chain(
            &m,
            &[
                (dedicated, 32),
                (st::EXPORT_MEMORY_ALLOCATE_INFO, 24),
                (st::EXPORT_MEMORY_WIN32_HANDLE_INFO, 40),
                (flags, 24),
            ],
        );
        m.write_u32(a[1] + offset_of!(HandleTypes, handle_types) as u64, bits::OPAQUE_WIN32 | bits::D3D12_RESOURCE)
            .unwrap();
        let mut scratch = &m;
        let types = [st::EXPORT_MEMORY_ALLOCATE_INFO, st::EXPORT_MEMORY_WIN32_HANDLE_INFO];
        let mut seen = Vec::new();
        let head = rewrite_chain(&m, &mut scratch, a[0], &types, |st, mut b| {
            seen.push(st);
            Ok(match st {
                st::EXPORT_MEMORY_ALLOCATE_INFO => {
                    let t = Class::Memory.to_host(field_u32(&b, 16));
                    set_field_u32(&mut b, 16, t);
                    Edit::Replace(b)
                }
                _ => Edit::Drop,
            })
        })
        .unwrap()
        .unwrap();
        assert_eq!(seen, types);
        assert_ne!(head, a[0], "copied");
        // dedicated (copy) -> export (rewritten) -> flags (the guest's own).
        assert_eq!(m.read_u32(head), Ok(dedicated));
        let export = m.read_u64(head + offset_of!(BaseStructure, p_next) as u64).unwrap();
        assert_eq!(m.read_u32(export), Ok(st::EXPORT_MEMORY_ALLOCATE_INFO));
        assert_eq!(m.read_u32(export + offset_of!(HandleTypes, handle_types) as u64), Ok(bits::OPAQUE_FD));
        assert_eq!(m.read_u64(export + offset_of!(BaseStructure, p_next) as u64), Ok(a[3]));
        // The guest's chain is untouched.
        assert_eq!(
            m.read_u32(a[1] + offset_of!(HandleTypes, handle_types) as u64),
            Ok(bits::OPAQUE_WIN32 | bits::D3D12_RESOURCE)
        );
        assert_eq!(m.read_u64(a[1] + offset_of!(BaseStructure, p_next) as u64), Ok(a[2]));
        // Nothing to edit: the guest's head.
        let same = rewrite_chain(&m, &mut scratch, a[0], &[], |_, _| Ok(Edit::Drop)).unwrap();
        assert_eq!(same, Ok(a[0]));
        // A rule's error is the answer.
        let refused = rewrite_chain(&m, &mut scratch, a[0], &types, |_, _| Err(ERROR_INVALID_EXTERNAL_HANDLE));
        assert_eq!(refused.unwrap(), Err(ERROR_INVALID_EXTERNAL_HANDLE));
        // An unknown structure before an edit cannot be copied.
        let b = chain(&m, &[(0x7FFF_0000, 16), (st::EXPORT_MEMORY_WIN32_HANDLE_INFO, 40)]);
        let unknown = rewrite_chain(&m, &mut scratch, b[0], &types, |_, _| Ok(Edit::Drop)).unwrap();
        assert_eq!(unknown, Err(result::ERROR_INITIALIZATION_FAILED));
        // ... after one, it stays the guest's.
        let c = chain(&m, &[(st::EXPORT_MEMORY_WIN32_HANDLE_INFO, 40), (0x7FFF_0000, 16)]);
        assert_eq!(rewrite_chain(&m, &mut scratch, c[0], &types, |_, _| Ok(Edit::Drop)).unwrap(), Ok(c[1]));
        // A loop ends.
        let d = chain(&m, &[(dedicated, 32)]);
        m.write_u64(d[0] + offset_of!(BaseStructure, p_next) as u64, d[0]).unwrap();
        assert_eq!(
            rewrite_chain(&m, &mut scratch, d[0], &types, |_, _| Ok(Edit::Keep)).unwrap(),
            Err(result::ERROR_INITIALIZATION_FAILED)
        );
        // A bad pointer in the chain faults.
        let e = chain(&m, &[(dedicated, 32)]);
        m.write_u64(e[0] + offset_of!(BaseStructure, p_next) as u64, 0xDEAD_0000).unwrap();
        assert_eq!(rewrite_chain(&m, &mut scratch, e[0], &types, |_, _| Ok(Edit::Keep)), Err(Fault));
    }

    #[test]
    fn a_structure_is_copied_only_when_its_chain_changes() {
        let m = FakeMemory::new();
        let info = m.zeroed(32); // VkMemoryAllocateInfo
        m.write_u32(info, 5).unwrap();
        m.write_u64(info + offset_of!(MemoryAllocateInfo, allocation_size) as u64, 4096).unwrap();
        let mut scratch = &m;
        let types = [st::EXPORT_MEMORY_WIN32_HANDLE_INFO];
        assert_eq!(rewrite_struct(&m, &mut scratch, info, &types, |_, _| Ok(Edit::Drop)).unwrap(), Ok(info));
        let a = chain(&m, &[(st::EXPORT_MEMORY_WIN32_HANDLE_INFO, 40)]);
        m.write_u64(info + offset_of!(BaseStructure, p_next) as u64, a[0]).unwrap();
        let copy = rewrite_struct(&m, &mut scratch, info, &types, |_, _| Ok(Edit::Drop)).unwrap().unwrap();
        assert_ne!(copy, info);
        assert_eq!(m.read_u64(copy + offset_of!(BaseStructure, p_next) as u64), Ok(0), "the export info taken out");
        assert_eq!(m.read_u64(copy + offset_of!(MemoryAllocateInfo, allocation_size) as u64), Ok(4096));
        assert_eq!(field_u64(&[0u8; 8], 0), 0);
    }
}
