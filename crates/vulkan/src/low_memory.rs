//! Device memory mapped below 4 GiB, for 32-bit programs (D1167).
//!
//! The host's driver maps device memory wherever the kernel puts it, which is
//! above what a 32-bit pointer holds. [`LowMemory::call`] stands in front of
//! the engine ([`crate::x86::Next`]) and sees 64-bit calls only. Two ways to
//! get a low address, picked when the program creates a device:
//!
//! - **placed** (`VK_EXT_map_memory_placed`): `vkMapMemory2` puts the
//!   mapping over a range the process reserved for it. The range goes back to
//!   the process with the unmap or the free.
//! - **imported** (`VK_EXT_external_memory_host`): host-visible memory is
//!   allocated from pages the process has below the limit, which the driver
//!   imports. They stay with the memory object until it is freed.
//!
//! The extensions a way needs are enabled on the device next to the
//! program's. A driver with neither way fails `vkCreateDevice`. Imported memory
//! has no sparse resources ([`sparse`]).
//!
//! The lock is never held across a driver call.

use core::cell::{Cell, RefCell};
use core::mem::offset_of;
use std::collections::HashSet;
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};

use nt_types::vulkan::{BLOCK_SLOTS, COMMANDS, command_index, make_api_version, result};

use crate::dispatch::HandleMap;
use crate::engine::CallError;
use crate::layout::{
    ApplicationInfo, BaseStructure, BufferCreateInfo, DeviceCreateInfo, ExtensionProperties, ImageCreateInfo,
    ImportMemoryHostPointerInfo, InstanceCreateInfo, MAX_EXTENSION_NAME_SIZE, MapMemoryPlacedFeatures,
    MemoryAllocateInfo, MemoryMapInfo, MemoryUnmapInfo, OneU32, OneU64, PhysicalDeviceMemoryProperties, field_u32,
    field_u64, set_field_u32, set_field_u64,
};
use crate::memory::{Fault, Memory, Scratch};
use crate::x86::Next;

mod sparse;

const ERROR_MEMORY_MAP_FAILED: i32 = -5;

const PLACED: &str = "VK_EXT_map_memory_placed";
const MAP_2: &str = "VK_KHR_map_memory2";
const HOST: &str = "VK_EXT_external_memory_host";
const EXTERNAL_MEMORY: &str = "VK_KHR_external_memory";
/// What an instance below Vulkan 1.1 needs for the queries made here.
const INSTANCE_NEEDS: [&str; 2] = ["VK_KHR_get_physical_device_properties2", "VK_KHR_external_memory_capabilities"];

/// The `VkStructureType`s used here.
mod stype {
    pub const FEATURES_2: u32 = 1_000_059_000;
    pub const PROPERTIES_2: u32 = 1_000_059_001;
    pub const IMAGE_SWAPCHAIN_CREATE_INFO: u32 = 1_000_060_008;
    pub const EXTERNAL_MEMORY_BUFFER_CREATE_INFO: u32 = 1_000_072_000;
    pub const EXTERNAL_MEMORY_IMAGE_CREATE_INFO: u32 = 1_000_072_001;
    pub const EXPORT_MEMORY_ALLOCATE_INFO: u32 = 1_000_072_002;
    pub const IMPORT_MEMORY_WIN32_HANDLE_INFO: u32 = 1_000_073_000;
    pub const IMPORT_MEMORY_FD_INFO: u32 = 1_000_074_000;
    pub const MEMORY_DEDICATED_ALLOCATE_INFO: u32 = 1_000_127_001;
    pub const IMPORT_MEMORY_HOST_POINTER_INFO: u32 = 1_000_178_000;
    pub const MEMORY_HOST_POINTER_PROPERTIES: u32 = 1_000_178_001;
    pub const EXTERNAL_MEMORY_HOST_PROPERTIES: u32 = 1_000_178_002;
    pub const MEMORY_MAP_INFO: u32 = 1_000_271_000;
    pub const MEMORY_UNMAP_INFO: u32 = 1_000_271_001;
    pub const PLACED_FEATURES: u32 = 1_000_272_000;
    pub const PLACED_PROPERTIES: u32 = 1_000_272_001;
    pub const MEMORY_MAP_PLACED_INFO: u32 = 1_000_272_002;
}

const MAP_PLACED_BIT: u32 = 1;
const UNMAP_RESERVE_BIT: u32 = 1;
/// `VK_EXTERNAL_MEMORY_HANDLE_TYPE_HOST_ALLOCATION_BIT_EXT`.
const HOST_ALLOCATION_BIT: u32 = 0x80;
const MEMORY_PROPERTY_HOST_VISIBLE_BIT: u32 = 2;
const WHOLE_SIZE: u64 = u64::MAX;
/// `VkPhysicalDeviceFeatures2` and `VkPhysicalDeviceProperties2` on x64.
const FEATURES_2_SIZE: usize = 240;
const PROPERTIES_2_SIZE: usize = 840;
/// `VkPhysicalDeviceMemoryProperties` on x64.
const MEMORY_PROPERTIES_SIZE: usize = 520;
/// The longest `pNext` chain walked, as the engine's.
const MAX_CHAIN: usize = 4096;

/// The program's address space: where low ranges come from.
pub trait Space {
    /// The end (exclusive) of what the program can address.
    fn limit(&self) -> u64;
    /// What every range's base is a multiple of.
    fn granularity(&self) -> u64;
    /// `size` bytes below the limit, zeroed, that the program may read and
    /// write and nothing else gets, or `None` when there is no such range.
    fn take(&self, size: u64) -> Option<u64>;
    /// A range of [`Space::take`] is free again, whatever the driver mapped
    /// over it is gone.
    fn give_back(&self, base: u64);
}

/// The commands this module looks at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Of {
    CreateInstance,
    CreateDevice,
    DestroyDevice,
    DeviceProcAddr,
    Allocate,
    Free,
    Map,
    Map2,
    Unmap,
    Unmap2,
    /// `vkCreateBuffer`, `vkCreateImage`.
    Buffer,
    Image,
    /// What says whether there is sparse memory. Of each pair of commands,
    /// the later one (or its KHR name) has a chain.
    Features,
    Features2,
    QueueFamilies,
    QueueFamilies2,
    SparseFormats,
    SparseFormats2,
    ImageFormat,
    ImageFormat2,
}

/// What this module does with command `index`: nothing, for nearly all.
fn of(index: u16) -> Option<Of> {
    static TABLE: OnceLock<Vec<Option<Of>>> = OnceLock::new();
    let table =
        TABLE.get_or_init(|| {
            COMMANDS
                .iter()
                .map(|c| {
                    Some(match c.name {
                        "vkCreateInstance" => Of::CreateInstance,
                        "vkCreateDevice" => Of::CreateDevice,
                        "vkDestroyDevice" => Of::DestroyDevice,
                        "vkGetDeviceProcAddr" => Of::DeviceProcAddr,
                        "vkAllocateMemory" => Of::Allocate,
                        "vkFreeMemory" => Of::Free,
                        "vkMapMemory" => Of::Map,
                        "vkMapMemory2" | "vkMapMemory2KHR" => Of::Map2,
                        "vkUnmapMemory" => Of::Unmap,
                        "vkUnmapMemory2" | "vkUnmapMemory2KHR" => Of::Unmap2,
                        "vkCreateBuffer" => Of::Buffer,
                        "vkCreateImage" => Of::Image,
                        "vkGetPhysicalDeviceFeatures" => Of::Features,
                        "vkGetPhysicalDeviceFeatures2" | "vkGetPhysicalDeviceFeatures2KHR" => Of::Features2,
                        "vkGetPhysicalDeviceQueueFamilyProperties" => Of::QueueFamilies,
                        "vkGetPhysicalDeviceQueueFamilyProperties2"
                        | "vkGetPhysicalDeviceQueueFamilyProperties2KHR" => Of::QueueFamilies2,
                        "vkGetPhysicalDeviceSparseImageFormatProperties" => Of::SparseFormats,
                        "vkGetPhysicalDeviceSparseImageFormatProperties2"
                        | "vkGetPhysicalDeviceSparseImageFormatProperties2KHR" => Of::SparseFormats2,
                        "vkGetPhysicalDeviceImageFormatProperties" => Of::ImageFormat,
                        "vkGetPhysicalDeviceImageFormatProperties2"
                        | "vkGetPhysicalDeviceImageFormatProperties2KHR" => Of::ImageFormat2,
                        _ => return None,
                    })
                })
                .collect()
        });
    table.get(usize::from(index)).copied().flatten()
}

/// Whether [`LowMemory::call`] does more with command `index` than pass it on:
/// such a call must come through it.
pub fn has_part_in(index: u16) -> bool {
    of(index).is_some()
}

fn index(name: &str) -> u16 {
    command_index(name).expect("a command of the registry")
}

fn vk_result(r: i32) -> u64 {
    r as i64 as u64
}

fn is_success(r: u64) -> bool {
    r as u32 as i32 >= 0
}

/// How a device's memory gets a low address.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Way {
    Placed {
        /// `minPlacedMemoryMapAlignment`.
        align: u64,
        /// `memoryMapRangePlaced`: a part of the memory can be placed.
        range: bool,
        /// `memoryUnmapReserve`: an unmap can leave the range reserved.
        reserve: bool,
        /// `vkMapMemory2` and `vkUnmapMemory2`, or their KHR names.
        map: u16,
        unmap: u16,
    },
    Imported {
        /// `minImportedHostPointerAlignment`.
        align: u64,
    },
}

/// What [`LowMemory::pick`] picked for a physical device.
#[derive(Debug)]
struct Pick {
    way: Way,
    /// [`LowMemory::placed_features`], for [`Way::Placed`].
    features: [u32; 3],
    /// The extensions it needs.
    wants: Vec<&'static str>,
}

#[derive(Debug)]
struct Device {
    way: Way,
    /// The host-visible memory types, a bit each.
    host_visible: u32,
    /// Commands of the extensions the program did not enable itself.
    hidden: Vec<&'static str>,
}

/// A memory object.
#[derive(Clone, Copy, Debug)]
struct Object {
    size: u64,
    kind: Kind,
    /// Its mapping's range, of a [`Kind::Placed`] one.
    mapped: Option<u64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    /// Mapped over a range taken for the mapping.
    Placed,
    /// Allocated from the range at this base.
    Imported(u64),
    /// The program's own host pointer, or an object that can only be mapped
    /// where the driver wants.
    AsItIs,
    /// The driver's own memory: pages cannot be imported for its type.
    NotImportable,
}

#[derive(Debug, Default)]
struct State {
    devices: HandleMap<u64, Device>,
    /// (device, memory) -> the object.
    objects: HandleMap<(u64, u64), Object>,
    /// The reports made: each once.
    reported: HashSet<&'static str>,
}

/// The process's low memory.
#[derive(Debug, Default)]
pub struct LowMemory {
    state: Mutex<State>,
}

/// Structures built here for the driver and the engine, freed with the call.
/// [`Cell`]s, as the engine and the driver write some of them.
#[derive(Debug, Default)]
struct Own(RefCell<Vec<Box<[Cell<u64>]>>>);

impl Own {
    fn alloc(&self, len: usize) -> u64 {
        let b: Box<[Cell<u64>]> = (0..len.div_ceil(8).max(1)).map(|_| Cell::new(0)).collect();
        let at = b.as_ptr() as u64;
        self.0.borrow_mut().push(b);
        at
    }

    fn put(&self, data: &[u8]) -> u64 {
        let at = self.alloc(data.len());
        self.write(at, data).expect("just made");
        at
    }

    /// Runs `f` with each byte of `addr..addr + len`: its word and its place
    /// in it.
    fn bytes(&self, addr: u64, len: usize, mut f: impl FnMut(usize, &Cell<u64>, usize)) -> Result<(), Fault> {
        let buffers = self.0.borrow();
        let inside = |b: &[Cell<u64>]| {
            let base = b.as_ptr() as u64;
            addr >= base && addr.checked_add(len as u64).is_some_and(|e| e <= base + 8 * b.len() as u64)
        };
        let b = buffers.iter().find(|b| inside(b)).ok_or(Fault)?;
        let first = (addr - b.as_ptr() as u64) as usize;
        for k in 0..len {
            f(k, &b[(first + k) / 8], (first + k) % 8);
        }
        Ok(())
    }
}

impl Memory for Own {
    fn read(&self, addr: u64, buf: &mut [u8]) -> Result<(), Fault> {
        self.bytes(addr, buf.len(), |k, word, i| buf[k] = word.get().to_le_bytes()[i])
    }

    fn write(&self, addr: u64, data: &[u8]) -> Result<(), Fault> {
        self.bytes(addr, data.len(), |k, word, i| {
            let mut w = word.get().to_le_bytes();
            w[i] = data[k];
            word.set(u64::from_le_bytes(w));
        })
    }
}

/// The memory of a call made from here: [`Own`]'s structures, then the
/// caller's memory.
struct Both<'a> {
    own: &'a Own,
    mem: &'a dyn Memory,
}

impl Memory for Both<'_> {
    fn read(&self, addr: u64, buf: &mut [u8]) -> Result<(), Fault> {
        self.own.read(addr, buf).or_else(|_| self.mem.read(addr, buf))
    }

    fn write(&self, addr: u64, data: &[u8]) -> Result<(), Fault> {
        self.own.write(addr, data).or_else(|_| self.mem.write(addr, data))
    }
}

/// One call on its way: what it needs of its surroundings.
struct Call<'a, 'n> {
    space: &'a dyn Space,
    log: &'a dyn Fn(&str),
    next: &'a mut Next<'n>,
    both: Both<'a>,
    scratch: &'a mut dyn Scratch,
}

impl Call<'_, '_> {
    /// Command `index` with `args`, to the engine.
    fn next(&mut self, index: u16, args: &[u64]) -> Result<u64, CallError> {
        let mut block = [0; BLOCK_SLOTS];
        block[..args.len()].copy_from_slice(args);
        (self.next)(&self.both, self.scratch, index, &block)
    }

    /// The core command `name`, or its KHR form on an instance that has
    /// only the extension.
    fn next_or_khr(&mut self, name: &str, khr: &str, args: &[u64]) -> Result<u64, CallError> {
        match self.next(index(name), args) {
            Err(CallError::Dispatch(crate::dispatch::DispatchError::NoFunction)) => self.next(index(khr), args),
            r => r,
        }
    }

    fn read<const N: usize>(&self, at: u64) -> Result<[u8; N], Fault> {
        let mut b = [0; N];
        self.both.read(at, &mut b)?;
        Ok(b)
    }

    /// The `pNext` chain at `head`: each structure's address and `sType`.
    fn chain(&self, head: u64) -> Result<Vec<(u64, u32)>, Fault> {
        let mut out = Vec::new();
        let mut at = head;
        while at != 0 && out.len() < MAX_CHAIN {
            out.push((at, self.both.read_u32(at)?));
            at = self.both.read_u64(at + offset_of!(BaseStructure, p_next) as u64)?;
        }
        Ok(out)
    }

    /// The names of an enumeration of `VkExtensionProperties`: command
    /// `index` with `first`, a layer name of NULL, the count and the array.
    fn extensions(&mut self, index: u16, first: &[u64]) -> Result<Vec<String>, CallError> {
        const SIZE: usize = size_of::<ExtensionProperties>();
        let count = self.both.own.alloc(4);
        let mut args = first.to_vec();
        args.extend([0, count, 0]);
        if !is_success(self.next(index, &args)?) {
            return Ok(Vec::new());
        }
        let n = self.both.read_u32(count)? as usize;
        let list = self.both.own.alloc(n * SIZE);
        *args.last_mut().expect("three were added") = list;
        if !is_success(self.next(index, &args)?) {
            return Ok(Vec::new());
        }
        let mut bytes = vec![0; (self.both.read_u32(count)? as usize).min(n) * SIZE];
        self.both.read(list, &mut bytes)?;
        let name = |p: &[u8; SIZE]| {
            let name = &p[..MAX_EXTENSION_NAME_SIZE];
            let end = name.iter().position(|&b| b == 0).unwrap_or(name.len());
            String::from_utf8_lossy(&name[..end]).into_owned()
        };
        Ok(bytes.as_chunks::<SIZE>().0.iter().map(name).collect())
    }

    /// The array of names at `array` with `more` after it, and its length.
    fn names_with(&self, array: u64, count: u32, more: &[&str]) -> Result<(u64, u32), Fault> {
        let mut pointers = vec![0; count as usize * 8];
        self.both.read(array, &mut pointers)?;
        for name in more {
            let mut s = name.as_bytes().to_vec();
            s.push(0);
            pointers.extend(self.both.own.put(&s).to_le_bytes());
        }
        Ok((self.both.own.put(&pointers), count + more.len() as u32))
    }

    /// The names of the array at `array`.
    fn names(&self, array: u64, count: u32) -> Result<Vec<String>, Fault> {
        let mut pointers = vec![0; count as usize * 8];
        self.both.read(array, &mut pointers)?;
        let pointers = pointers.as_chunks::<8>().0;
        pointers
            .iter()
            .map(|p| {
                let name = self.both.read_cstr(u64::from_le_bytes(*p), MAX_EXTENSION_NAME_SIZE)?;
                Ok(String::from_utf8_lossy(&name).into_owned())
            })
            .collect()
    }

    /// A structure of `N` bytes with `s_type`, filled in by `f`.
    fn put<const N: usize>(&self, s_type: u32, next: u64, f: impl FnOnce(&mut [u8; N])) -> u64 {
        let mut b = [0; N];
        set_field_u32(&mut b, offset_of!(BaseStructure, s_type), s_type);
        set_field_u64(&mut b, offset_of!(BaseStructure, p_next), next);
        f(&mut b);
        self.both.own.put(&b)
    }
}

const FEATURES: usize = size_of::<MapMemoryPlacedFeatures>();
const ONE_U64: usize = size_of::<OneU64>();
const ONE_U32: usize = size_of::<OneU32>();

/// The version `minor` of Vulkan 1.
const fn vulkan1(minor: u32) -> u32 {
    make_api_version(0, 1, minor, 0)
}

impl LowMemory {
    pub fn new() -> LowMemory {
        LowMemory::default()
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// `text` in the log, the first time only.
    fn report(&self, log: &dyn Fn(&str), text: &'static str) {
        if self.state().reported.insert(text) {
            log(text);
        }
    }

    /// One 64-bit call of a 32-bit program, on its way to `next`. The memory
    /// commands' addresses are low ones; `space` has the ranges.
    #[allow(clippy::too_many_arguments)]
    pub fn call(
        &self,
        space: &dyn Space,
        log: &dyn Fn(&str),
        next: &mut Next<'_>,
        mem: &dyn Memory,
        scratch: &mut dyn Scratch,
        index: u16,
        block: &[u64; BLOCK_SLOTS],
    ) -> Result<u64, CallError> {
        let Some(of) = of(index) else { return next(mem, scratch, index, block) };
        let own = Own::default();
        let mut c = Call { space, log, next, both: Both { own: &own, mem }, scratch };
        match of {
            Of::CreateInstance => self.create_instance(&mut c, index, block),
            Of::CreateDevice => self.create_device(&mut c, index, block),
            Of::DestroyDevice => self.destroy_device(&mut c, index, block),
            Of::DeviceProcAddr => self.device_proc_addr(&mut c, index, block),
            Of::Allocate => self.allocate(&mut c, index, block),
            Of::Free => self.free(&mut c, index, block),
            Of::Map => self.map(&mut c, index, block, (block[1], block[2], block[3], block[4] as u32), block[5]),
            Of::Map2 => {
                let info: [u8; size_of::<MemoryMapInfo>()] = c.read(block[1])?;
                let flags = field_u32(&info, offset_of!(MemoryMapInfo, flags));
                let field = |at| field_u64(&info, at);
                let what = (
                    field(offset_of!(MemoryMapInfo, memory)),
                    field(offset_of!(MemoryMapInfo, offset)),
                    field(offset_of!(MemoryMapInfo, size)),
                    flags,
                );
                self.map(&mut c, index, block, what, block[2])
            }
            Of::Unmap => self.unmap(&mut c, index, block, block[1]),
            Of::Unmap2 => {
                let info: [u8; size_of::<MemoryUnmapInfo>()] = c.read(block[1])?;
                self.unmap(&mut c, index, block, field_u64(&info, offset_of!(MemoryUnmapInfo, memory)))
            }
            Of::Buffer => {
                self.create_resource(&mut c, index, block, stype::EXTERNAL_MEMORY_BUFFER_CREATE_INFO, |_| true)
            }
            // An external image starts undefined.
            Of::Image => self.create_resource(&mut c, index, block, stype::EXTERNAL_MEMORY_IMAGE_CREATE_INFO, |info| {
                field_u32(info, offset_of!(ImageCreateInfo, initial_layout)) == 0
            }),
            Of::Features => self.features(&mut c, index, block, false),
            Of::Features2 => self.features(&mut c, index, block, true),
            Of::QueueFamilies => self.queue_families(&mut c, index, block, false),
            Of::QueueFamilies2 => self.queue_families(&mut c, index, block, true),
            Of::SparseFormats => self.sparse_formats(&mut c, index, block, block[6]),
            Of::SparseFormats2 => self.sparse_formats(&mut c, index, block, block[2]),
            Of::ImageFormat => self.image_format(&mut c, index, block, block[5] as u32),
            Of::ImageFormat2 => {
                let flags = LowMemory::image_flags(&c, block[1])?;
                self.image_format(&mut c, index, block, flags)
            }
        }
    }

    /// `vkCreateInstance`: a program that asks for Vulkan 1.0 gets, when the
    /// host has them, the two extensions the queries here need.
    fn create_instance(&self, c: &mut Call, index: u16, a: &[u64; BLOCK_SLOTS]) -> Result<u64, CallError> {
        let mut info: [u8; size_of::<InstanceCreateInfo>()] = c.read(a[0])?;
        let app = field_u64(&info, offset_of!(InstanceCreateInfo, p_application_info));
        let version = match app {
            0 => 0,
            at => c.both.read_u32(at + offset_of!(ApplicationInfo, api_version) as u64)?,
        };
        if version >= vulkan1(1) {
            return c.next(index, &a[..3]);
        }
        let (count_at, names_at) = (
            offset_of!(InstanceCreateInfo, enabled_extension_count),
            offset_of!(InstanceCreateInfo, pp_enabled_extension_names),
        );
        let (count, names) = (field_u32(&info, count_at), field_u64(&info, names_at));
        let has = c.names(names, count)?;
        let offered = c.extensions(self::index("vkEnumerateInstanceExtensionProperties"), &[])?;
        let more: Vec<&str> = INSTANCE_NEEDS
            .into_iter()
            .filter(|n| offered.iter().any(|o| o == n) && !has.iter().any(|h| h == n))
            .collect();
        let (names, count) = c.names_with(names, count, &more)?;
        set_field_u32(&mut info, count_at, count);
        set_field_u64(&mut info, names_at, names);
        let info = c.both.own.put(&info);
        c.next(index, &[info, a[1], a[2]])
    }

    /// The way a device of `physical` gets low memory, if there is one.
    fn pick(&self, c: &mut Call, physical: u64) -> Result<Option<Pick>, CallError> {
        let offered = c.extensions(index("vkEnumerateDeviceExtensionProperties"), &[physical])?;
        let offers = |name: &str| offered.iter().any(|o| o == name);
        let version = {
            let props = c.both.own.alloc(PROPERTIES_2_SIZE);
            c.next(index("vkGetPhysicalDeviceProperties"), &[physical, props])?;
            c.both.read_u32(props)?
        };
        if offers(PLACED) && (offers(MAP_2) || version >= vulkan1(4)) {
            let features = self.placed_features(c, physical)?;
            let align = self.property(c, physical, stype::PLACED_PROPERTIES)?;
            if features[0] != 0 && c.space.granularity().is_multiple_of(align) {
                let khr = offers(MAP_2);
                let way = Way::Placed {
                    align,
                    range: features[1] != 0,
                    reserve: features[2] != 0,
                    map: index(if khr { "vkMapMemory2KHR" } else { "vkMapMemory2" }),
                    unmap: index(if khr { "vkUnmapMemory2KHR" } else { "vkUnmapMemory2" }),
                };
                let wants = if khr { vec![PLACED, MAP_2] } else { vec![PLACED] };
                return Ok(Some(Pick { way, features, wants }));
            }
        }
        if offers(HOST) {
            let align = self.property(c, physical, stype::EXTERNAL_MEMORY_HOST_PROPERTIES)?;
            if c.space.granularity().is_multiple_of(align) {
                let wants = if offers(EXTERNAL_MEMORY) { vec![HOST, EXTERNAL_MEMORY] } else { vec![HOST] };
                return Ok(Some(Pick { way: Way::Imported { align }, features: [0; 3], wants }));
            }
        }
        Ok(None)
    }

    /// `vkCreateDevice`: the way is picked and its extensions enabled.
    fn create_device(&self, c: &mut Call, index: u16, a: &[u64; BLOCK_SLOTS]) -> Result<u64, CallError> {
        let physical = a[0];
        let mut info: [u8; size_of::<DeviceCreateInfo>()] = c.read(a[1])?;
        let Some(Pick { way, features, mut wants }) = self.pick(c, physical)? else {
            self.report(
                c.log,
                "vulkan: vkCreateDevice fails: a 32-bit program's device memory must be mapped below 4 GiB, and the \
                 host's driver has neither VK_EXT_map_memory_placed nor VK_EXT_external_memory_host (D1167)",
            );
            return Ok(vk_result(result::ERROR_INITIALIZATION_FAILED));
        };
        if matches!(way, Way::Imported { .. })
            && let Some(refused) = self.refuse_sparse(c, &info)?
        {
            return Ok(refused);
        }

        let (count_at, names_at) = (
            offset_of!(DeviceCreateInfo, enabled_extension_count),
            offset_of!(DeviceCreateInfo, pp_enabled_extension_names),
        );
        let (count, names) = (field_u32(&info, count_at), field_u64(&info, names_at));
        let has = c.names(names, count)?;
        wants.retain(|w| !has.iter().any(|h| h == w));
        let (names, count) = c.names_with(names, count, &wants)?;
        set_field_u32(&mut info, count_at, count);
        set_field_u64(&mut info, names_at, names);
        if matches!(way, Way::Placed { .. }) {
            let head = field_u64(&info, offset_of!(DeviceCreateInfo, p_next));
            let offsets = [
                offset_of!(MapMemoryPlacedFeatures, memory_map_placed),
                offset_of!(MapMemoryPlacedFeatures, memory_map_range_placed),
                offset_of!(MapMemoryPlacedFeatures, memory_unmap_reserve),
            ];
            match c.chain(head)?.iter().find(|n| n.1 == stype::PLACED_FEATURES) {
                // The program's own: a chain has one of each.
                Some(&(at, _)) => {
                    let mut own: [u8; FEATURES] = c.read(at)?;
                    for (offset, v) in offsets.into_iter().zip(features) {
                        if v != 0 {
                            set_field_u32(&mut own, offset, v);
                        }
                    }
                    c.both.write(at, &own)?;
                }
                None => {
                    let at = c.put::<FEATURES>(stype::PLACED_FEATURES, head, |b| {
                        for (offset, v) in offsets.into_iter().zip(features) {
                            set_field_u32(b, offset, v);
                        }
                    });
                    set_field_u64(&mut info, offset_of!(DeviceCreateInfo, p_next), at);
                }
            }
        }
        let host_visible = {
            let props = c.both.own.alloc(MEMORY_PROPERTIES_SIZE);
            c.next(self::index("vkGetPhysicalDeviceMemoryProperties"), &[physical, props])?;
            let props: [u8; MEMORY_PROPERTIES_SIZE] = c.read(props)?;
            let types = field_u32(&props, offset_of!(PhysicalDeviceMemoryProperties, memory_type_count)).min(32);
            let first = offset_of!(PhysicalDeviceMemoryProperties, memory_types);
            (0..types)
                .filter(|&i| field_u32(&props, first + 8 * i as usize) & MEMORY_PROPERTY_HOST_VISIBLE_BIT != 0)
                .fold(0, |bits: u32, i| bits | 1 << i)
        };
        let hidden = COMMANDS
            .iter()
            .map(|cmd| cmd.name)
            .filter(|n| match *n {
                "vkMapMemory2KHR" | "vkUnmapMemory2KHR" => wants.contains(&MAP_2),
                "vkGetMemoryHostPointerPropertiesEXT" => wants.contains(&HOST),
                _ => false,
            })
            .collect();
        let info = c.both.own.put(&info);
        let r = c.next(index, &[physical, info, a[2], a[3]])?;
        if is_success(r) {
            let device = c.both.read_u64(a[3])?;
            self.state().devices.insert(device, Device { way, host_visible, hidden });
        }
        Ok(r)
    }

    /// `VkPhysicalDeviceMapMemoryPlacedFeaturesEXT`'s three features.
    fn placed_features(&self, c: &mut Call, physical: u64) -> Result<[u32; 3], CallError> {
        let features = c.put::<FEATURES>(stype::PLACED_FEATURES, 0, |_| {});
        let all = c.put::<FEATURES_2_SIZE>(stype::FEATURES_2, features, |_| {});
        c.next_or_khr("vkGetPhysicalDeviceFeatures2", "vkGetPhysicalDeviceFeatures2KHR", &[physical, all])?;
        let b: [u8; FEATURES] = c.read(features)?;
        Ok([
            field_u32(&b, offset_of!(MapMemoryPlacedFeatures, memory_map_placed)),
            field_u32(&b, offset_of!(MapMemoryPlacedFeatures, memory_map_range_placed)),
            field_u32(&b, offset_of!(MapMemoryPlacedFeatures, memory_unmap_reserve)),
        ])
    }

    /// The 64-bit property of the structure `s_type`: an alignment, 1 at
    /// least.
    fn property(&self, c: &mut Call, physical: u64, s_type: u32) -> Result<u64, CallError> {
        let one = c.put::<ONE_U64>(s_type, 0, |_| {});
        let all = c.put::<PROPERTIES_2_SIZE>(stype::PROPERTIES_2, one, |_| {});
        c.next_or_khr("vkGetPhysicalDeviceProperties2", "vkGetPhysicalDeviceProperties2KHR", &[physical, all])?;
        Ok(c.both.read_u64(one + offset_of!(OneU64, value) as u64)?.max(1))
    }

    /// `vkDestroyDevice`: the ranges of memory the program left go back.
    fn destroy_device(&self, c: &mut Call, index: u16, a: &[u64; BLOCK_SLOTS]) -> Result<u64, CallError> {
        let device = a[0];
        let left: Vec<Object> = {
            let mut s = self.state();
            s.devices.remove(&device);
            let keys: Vec<(u64, u64)> = s.objects.keys().filter(|k| k.0 == device).copied().collect();
            keys.iter().filter_map(|k| s.objects.remove(k)).collect()
        };
        let r = c.next(index, &a[..2]);
        left.into_iter().for_each(|o| give_back(c.space, o));
        r
    }

    /// `vkGetDeviceProcAddr`: not the commands of an extension the program
    /// did not enable.
    fn device_proc_addr(&self, c: &mut Call, index: u16, a: &[u64; BLOCK_SLOTS]) -> Result<u64, CallError> {
        let r = c.next(index, &a[..2])?;
        if r != 0 {
            let name = c.both.read_cstr(a[1], MAX_EXTENSION_NAME_SIZE)?;
            if self.state().devices.get(&a[0]).is_some_and(|d| d.hidden.iter().any(|h| h.as_bytes() == name)) {
                return Ok(0);
            }
        }
        Ok(r)
    }

    /// `vkAllocateMemory(device, pAllocateInfo, pAllocator, pMemory)`.
    fn allocate(&self, c: &mut Call, index: u16, a: &[u64; BLOCK_SLOTS]) -> Result<u64, CallError> {
        let device = a[0];
        let Some((way, host_visible)) = self.state().devices.get(&device).map(|d| (d.way, d.host_visible)) else {
            return c.next(index, &a[..4]);
        };
        let mut info: [u8; size_of::<MemoryAllocateInfo>()] = c.read(a[1])?;
        let size = field_u64(&info, offset_of!(MemoryAllocateInfo, allocation_size));
        let ty = field_u32(&info, offset_of!(MemoryAllocateInfo, memory_type_index));
        let visible = ty < 32 && host_visible & (1 << ty) != 0;
        let head = field_u64(&info, offset_of!(MemoryAllocateInfo, p_next));
        let chain = c.chain(head)?;
        let has = |t: u32| chain.iter().any(|n| n.1 == t);
        let imports = [stype::IMPORT_MEMORY_WIN32_HANDLE_INFO, stype::IMPORT_MEMORY_FD_INFO].into_iter().any(has);
        let mut object = Object { size, kind: Kind::AsItIs, mapped: None };
        let mut range = None;
        match way {
            _ if !visible || has(stype::IMPORT_MEMORY_HOST_POINTER_INFO) => {}
            Way::Placed { align, .. } => {
                object.kind = Kind::Placed;
                // A placed mapping of the whole memory needs its size to be
                // a multiple of the alignment
                // (VUID-VkMemoryMapInfo-flags-09651); a dedicated
                // allocation's and an import's are fixed, and the import of an
                // opaque handle gives the size its export had.
                let fixed = [stype::MEMORY_DEDICATED_ALLOCATE_INFO, stype::EXPORT_MEMORY_ALLOCATE_INFO];
                if !imports && !fixed.into_iter().any(has) {
                    object.size = size.checked_next_multiple_of(align).unwrap_or(size);
                    set_field_u64(&mut info, offset_of!(MemoryAllocateInfo, allocation_size), object.size);
                }
            }
            Way::Imported { align } if !imports && !has(stype::EXPORT_MEMORY_ALLOCATE_INFO) => {
                object.size = size.checked_next_multiple_of(align).unwrap_or(size);
                let Some(base) = c.space.take(object.size) else {
                    self.report(c.log, "vulkan: no room below 4 GiB for a 32-bit program's device memory (D1167)");
                    return Ok(vk_result(result::ERROR_OUT_OF_HOST_MEMORY));
                };
                // A driver may refuse the pages for this type: then the
                // memory is the driver's, as without this module.
                if self.importable(c, device, base)? & (1 << ty) == 0 {
                    object.kind = Kind::NotImportable;
                    c.space.give_back(base);
                } else {
                    let import = c.put::<{ size_of::<ImportMemoryHostPointerInfo>() }>(
                        stype::IMPORT_MEMORY_HOST_POINTER_INFO,
                        head,
                        |b| {
                            set_field_u32(b, offset_of!(ImportMemoryHostPointerInfo, handle_type), HOST_ALLOCATION_BIT);
                            set_field_u64(b, offset_of!(ImportMemoryHostPointerInfo, p_host_pointer), base);
                        },
                    );
                    set_field_u64(&mut info, offset_of!(MemoryAllocateInfo, p_next), import);
                    set_field_u64(&mut info, offset_of!(MemoryAllocateInfo, allocation_size), object.size);
                    object.kind = Kind::Imported(base);
                    range = Some(base);
                }
            }
            Way::Imported { .. } => {}
        }
        let info = c.both.own.put(&info);
        let memory = c.next(index, &[device, info, a[2], a[3]]).and_then(|r| {
            let handle = if is_success(r) { c.both.read_u64(a[3])? } else { 0 };
            Ok((r, handle))
        });
        match memory {
            Ok((r, memory)) if is_success(r) => {
                self.state().objects.insert((device, memory), object);
                Ok(r)
            }
            other => {
                if let Some(base) = range {
                    c.space.give_back(base);
                }
                other.map(|(r, _)| r)
            }
        }
    }

    /// The memory types that can import the pages at `base`.
    fn importable(&self, c: &mut Call, device: u64, base: u64) -> Result<u32, CallError> {
        let props = c.put::<ONE_U32>(stype::MEMORY_HOST_POINTER_PROPERTIES, 0, |_| {});
        let args = [device, u64::from(HOST_ALLOCATION_BIT), base, props];
        let r = c.next(index("vkGetMemoryHostPointerPropertiesEXT"), &args);
        Ok(match r {
            Ok(r) if is_success(r) => c.both.read_u32(props + offset_of!(OneU32, value) as u64)?,
            _ => 0,
        })
    }

    /// `vkFreeMemory`, which also unmaps. The object leaves the records
    /// first: the driver may give its handle to the next one at once (D761).
    fn free(&self, c: &mut Call, index: u16, a: &[u64; BLOCK_SLOTS]) -> Result<u64, CallError> {
        let object = self.state().objects.remove(&(a[0], a[1]));
        let r = c.next(index, &a[..3]);
        if let Some(o) = object {
            give_back(c.space, o);
        }
        r
    }

    /// A map of `size` bytes from `offset` of `memory` with `flags`, whose
    /// address goes to `out`; `a` is the call as the program made it.
    fn map(
        &self,
        c: &mut Call,
        index: u16,
        a: &[u64; BLOCK_SLOTS],
        (memory, offset, size, flags): (u64, u64, u64, u32),
        out: u64,
    ) -> Result<u64, CallError> {
        let device = a[0];
        let (way, object) = {
            let s = self.state();
            (s.devices.get(&device).map(|d| d.way), s.objects.get(&(device, memory)).copied())
        };
        let kind = object.map_or(Kind::AsItIs, |o| o.kind);
        // The program places it itself, in a range of its own.
        if index != self::index("vkMapMemory") && flags & MAP_PLACED_BIT != 0 {
            return c.next(index, &a[..3]);
        }
        if let (Kind::Placed, Some(Way::Placed { align, range, map, .. }), Some(object)) = (kind, way, object) {
            let whole = object.size;
            // Invalid use: refused, rather than the first range lost.
            if object.mapped.is_some() || offset >= whole {
                return Ok(vk_result(ERROR_MEMORY_MAP_FAILED));
            }
            // A placed offset is a multiple of the alignment
            // (VUID-VkMemoryMapInfo-flags-09573), and without
            // `memoryMapRangePlaced` all of the memory is mapped
            // (VUID-VkMemoryMapInfo-flags-09571 and 09572): the mapping
            // starts at or before what the program asked for.
            let from = if range { offset / align * align } else { 0 };
            let to = match offset.checked_add(size).filter(|_| range && size != WHOLE_SIZE) {
                Some(end) => end.checked_next_multiple_of(align).unwrap_or(whole).min(whole),
                None => whole,
            };
            let len = if to == whole { WHOLE_SIZE } else { to - from };
            let Some(base) = (to - from).checked_next_multiple_of(align).and_then(|n| c.space.take(n)) else {
                self.report(c.log, "vulkan: no room below 4 GiB to map a 32-bit program's device memory (D1167)");
                return Ok(vk_result(ERROR_MEMORY_MAP_FAILED));
            };
            let placed = c.put::<ONE_U64>(stype::MEMORY_MAP_PLACED_INFO, 0, |b| {
                set_field_u64(b, offset_of!(OneU64, value), base);
            });
            let info = c.put::<{ size_of::<MemoryMapInfo>() }>(stype::MEMORY_MAP_INFO, placed, |b| {
                set_field_u32(b, offset_of!(MemoryMapInfo, flags), flags | MAP_PLACED_BIT);
                set_field_u64(b, offset_of!(MemoryMapInfo, memory), memory);
                set_field_u64(b, offset_of!(MemoryMapInfo, offset), from);
                set_field_u64(b, offset_of!(MemoryMapInfo, size), len);
            });
            let at = c.both.own.alloc(8);
            let r = c.next(map, &[device, info, at]);
            if !r.is_ok_and(is_success) {
                c.space.give_back(base);
                return r;
            }
            if let Some(o) = self.state().objects.get_mut(&(device, memory)) {
                o.mapped = Some(base);
            }
            if c.both.read_u64(at)? != base || c.both.write_u64(out, base + (offset - from)).is_err() {
                self.unmap(c, self::index("vkUnmapMemory"), &block(&[device, memory]), memory)?;
                return Err(CallError::Fault);
            }
            return r;
        }

        // The driver maps it where it wants.
        let at = c.both.own.alloc(8);
        let r = match index == self::index("vkMapMemory") {
            true => c.next(index, &[device, memory, offset, size, u64::from(flags), at])?,
            false => c.next(index, &[device, a[1], at])?,
        };
        if !is_success(r) {
            return Ok(r);
        }
        let address = match kind {
            // The same pages, at the process's address for them.
            Kind::Imported(base) => base + offset,
            _ => c.both.read_u64(at)?,
        };
        if address >= c.space.limit() {
            c.next(self::index("vkUnmapMemory"), &[device, memory])?;
            let why = if kind == Kind::NotImportable {
                "vulkan: a map of a 32-bit program's device memory fails: the driver cannot import pages for its \
                 memory type, and can only map it above 4 GiB (D1167)"
            } else {
                "vulkan: a map of memory that a 32-bit program shares with another API or process fails: the driver \
                 can only map it above 4 GiB (D1167)"
            };
            self.report(c.log, why);
            return Ok(vk_result(ERROR_MEMORY_MAP_FAILED));
        }
        if let Err(fault) = c.both.write_u64(out, address) {
            // The program does not know of the mapping.
            c.next(self::index("vkUnmapMemory"), &[device, memory])?;
            return Err(fault.into());
        }
        Ok(r)
    }

    /// An unmap of `memory`; `a` is the call as the program made it.
    fn unmap(&self, c: &mut Call, index: u16, a: &[u64; BLOCK_SLOTS], memory: u64) -> Result<u64, CallError> {
        let device = a[0];
        let (way, base) = {
            let mut s = self.state();
            (s.devices.get(&device).map(|d| d.way), s.objects.get_mut(&(device, memory)).and_then(|o| o.mapped.take()))
        };
        let (Some(base), Some(Way::Placed { reserve, unmap, .. })) = (base, way) else {
            return c.next(index, &a[..2]);
        };
        // The range stays reserved until the process has it back, when the
        // driver can do that: no mapping of the host's gets in between.
        let reserved = reserve && {
            let info = c.put::<{ size_of::<MemoryUnmapInfo>() }>(stype::MEMORY_UNMAP_INFO, 0, |b| {
                set_field_u32(b, offset_of!(MemoryUnmapInfo, flags), UNMAP_RESERVE_BIT);
                set_field_u64(b, offset_of!(MemoryUnmapInfo, memory), memory);
            });
            c.next(unmap, &[device, info]).is_ok_and(is_success)
        };
        // A driver that could not reserve it has left the memory mapped, and
        // a plain unmap cannot fail.
        if !reserved && let Err(e) = c.next(self::index("vkUnmapMemory"), &[device, memory]) {
            // The driver was not called: the range is still the mapping's.
            if let Some(o) = self.state().objects.get_mut(&(device, memory)) {
                o.mapped = Some(base);
            }
            return Err(e);
        }
        c.space.give_back(base);
        Ok(0)
    }

    /// `vkCreateBuffer` and `vkCreateImage` on a device whose memory is
    /// imported: a resource is bound to such memory only when its create
    /// info says so (VUID-VkBindBufferMemoryInfo-memory-02985,
    /// VUID-VkBindImageMemoryInfo-memory-02989). `may` says whether the
    /// create info can.
    fn create_resource(
        &self,
        c: &mut Call,
        index: u16,
        a: &[u64; BLOCK_SLOTS],
        s_type: u32,
        may: impl Fn(&[u8]) -> bool,
    ) -> Result<u64, CallError> {
        let way = self.state().devices.get(&a[0]).map(|d| d.way);
        if !matches!(way, Some(Way::Imported { .. })) {
            return c.next(index, &a[..4]);
        }
        let mut info = match s_type {
            stype::EXTERNAL_MEMORY_BUFFER_CREATE_INFO => vec![0; size_of::<BufferCreateInfo>()],
            _ => vec![0; size_of::<ImageCreateInfo>()],
        };
        c.both.read(a[1], &mut info)?;
        // `flags` is at the same place in both.
        if sparse::is_sparse(field_u32(&info, offset_of!(BufferCreateInfo, flags))) {
            self.report(
                c.log,
                "vulkan: a sparse buffer or image of a 32-bit program fails: the memory of this driver, imported from \
                 the program's pages, has no sparse binding (D1179)",
            );
            return Ok(vk_result(result::ERROR_UNKNOWN));
        }
        let head = field_u64(&info, offset_of!(BaseStructure, p_next));
        let chain = c.chain(head)?;
        // An image of a swapchain has its memory from there.
        // One with external memory of its own is not bound to ours.
        if !may(&info) || chain.iter().any(|n| [stype::IMAGE_SWAPCHAIN_CREATE_INFO, s_type].contains(&n.1)) {
            return c.next(index, &a[..4]);
        }
        let external = c.put::<ONE_U32>(s_type, head, |b| {
            set_field_u32(b, offset_of!(OneU32, value), HOST_ALLOCATION_BIT);
        });
        set_field_u64(&mut info, offset_of!(BaseStructure, p_next), external);
        let info = c.both.own.put(&info);
        c.next(index, &[a[0], info, a[2], a[3]])
    }
}

/// An object that is gone gives its range back.
fn give_back(space: &dyn Space, o: Object) {
    match (o.kind, o.mapped) {
        (Kind::Imported(base), _) | (_, Some(base)) => space.give_back(base),
        _ => {}
    }
}

fn block(args: &[u64]) -> [u64; BLOCK_SLOTS] {
    let mut b = [0; BLOCK_SLOTS];
    b[..args.len()].copy_from_slice(args);
    b
}

#[cfg(test)]
mod tests;
