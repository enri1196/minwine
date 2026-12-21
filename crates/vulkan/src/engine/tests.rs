//! The engine against a fake driver in a fake address space.

use std::cell::{Cell, RefCell};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

use nt_types::vulkan::{BLOCK_SLOTS, command_index, make_api_version, result, stype};

use core::mem::offset_of;

use super::{CallError, Class, Engine, Host, Shared, WaylandWindow, read_handles};
use crate::dispatch::DispatchError;
use crate::external as x;
use crate::layout::{
    BaseStructure, CommandBufferAllocateInfo, DeviceCreateInfo, ExtensionProperties, Extent2D, InstanceCreateInfo,
    PhysicalDeviceDrmProperties, PhysicalDeviceIdProperties, PresentInfo, SurfaceCapabilities, SwapchainCreateInfo,
    WaylandSurfaceCreateInfo, Win32SurfaceCreateInfo,
};
use crate::memory::fake::FakeMemory;
use crate::memory::{Memory, Scratch};
use crate::surface::Snapshot;

const INSTANCE: u64 = 0x1000;
const PHYSICAL: u64 = 0x2000;
const DEVICE: u64 = 0x3000;
const QUEUE: u64 = 0x4000;
const HWND: u64 = 0x0001_0003;
const TOKEN: u64 = 0x0003_0000_0000;
const DISPLAY: u64 = 0xD15;
const WL_SURFACE: u64 = 0x5EF;
const SURFACE: u64 = 0x6000;
const SWAPCHAIN: u64 = 0x7000;
const WINDOW: Snapshot = Snapshot { width: 800, height: 600, scale: 1.0, minimized: false, size_generation: 0 };

/// What the fake driver saw.
#[derive(Debug, Default)]
struct Seen {
    instance_extensions: Vec<String>,
    instance_chain: Vec<u32>,
    instance_allocator: u64,
    device_extensions: Vec<String>,
    buffer_allocator: Option<u64>,
    depth_bias: Option<(u64, Vec<f32>)>,
    destroyed: Vec<&'static str>,
    wayland_surface: Option<(u64, u64)>,
    /// The surfaces made, and the (surface, oldSwapchain) of each
    /// swapchain creation the driver got (D949).
    surfaces_made: u64,
    swapchains_asked: Vec<(u64, u64)>,
    released: Vec<u64>,
    acquired_images: u32,
    presented: u32,
    /// D827: each published device and the functions it offered.
    published: Vec<(u64, Vec<&'static str>)>,
    withdrawn: Vec<u64>,
    /// D938: what the driver got.
    allocations: Vec<Vec<(u32, u32, u32)>>,
    semaphores: Vec<Vec<(u32, u32)>>,
    fd_exports: Vec<(&'static str, u32)>,
    imports: Vec<(u32, u32)>,
    submit_chain: Vec<u32>,
    external_asked: Vec<u32>,
}

/// A fake shared GPU object: its descriptor and NT name.
#[derive(Debug)]
struct FakeShared {
    fd: i32,
    name: Option<String>,
}

/// The fake handle table's shared GPU objects (D938).
#[derive(Debug, Default)]
struct Shares {
    handles: Vec<(u64, Class, Shared)>,
    named: Vec<(Vec<u16>, Class, Shared)>,
    opened: Vec<(u32, bool)>,
    closed: Vec<i32>,
}

struct FakeHost<'m> {
    mem: &'m FakeMemory,
    available: bool,
    seen: RefCell<Seen>,
    next_cb: Cell<u64>,
    /// The acquired window's snapshot; `None` once it is destroyed.
    window: Cell<Option<Snapshot>>,
    /// A driver function (or `release_window`) that stops until the test
    /// lets it go.
    block: Option<Block>,
    shares: RefCell<Shares>,
}

/// Where a [`FakeHost`] stops: it says it got there, then waits.
struct Block {
    at: &'static str,
    entered: Sender<()>,
    go: Receiver<()>,
}

const GLOBAL: [&str; 4] = [
    "vkEnumerateInstanceExtensionProperties",
    "vkEnumerateInstanceVersion",
    "vkCreateInstance",
    "vkEnumerateInstanceLayerProperties",
];
const INSTANCE_LEVEL: [&str; 16] = [
    "vkGetPhysicalDeviceMemoryProperties",
    "vkGetPhysicalDeviceExternalBufferProperties",
    "vkGetPhysicalDeviceExternalSemaphoreProperties",
    "vkDestroyInstance",
    "vkCreateWaylandSurfaceKHR",
    "vkDestroySurfaceKHR",
    "vkGetPhysicalDeviceSurfaceCapabilitiesKHR",
    "vkGetPhysicalDeviceSurfaceFormatsKHR",
    "vkGetPhysicalDeviceWaylandPresentationSupportKHR",
    "vkEnumeratePhysicalDevices",
    "vkGetPhysicalDeviceProperties",
    "vkGetPhysicalDeviceProperties2",
    "vkEnumerateDeviceExtensionProperties",
    "vkCreateDevice",
    "vkGetDeviceProcAddr",
    "vkGetInstanceProcAddr",
];
const DEVICE_LEVEL: [&str; 20] = [
    "vkGetMemoryFdKHR",
    "vkGetSemaphoreFdKHR",
    "vkImportSemaphoreFdKHR",
    "vkAllocateMemory",
    "vkFreeMemory",
    "vkCreateSemaphore",
    "vkQueueSubmit",
    "vkCreateImage",
    "vkDestroyDevice",
    "vkCreateSwapchainKHR",
    "vkDestroySwapchainKHR",
    "vkAcquireNextImageKHR",
    "vkQueuePresentKHR",
    "vkGetDeviceQueue",
    "vkQueueWaitIdle",
    "vkAllocateCommandBuffers",
    "vkFreeCommandBuffers",
    "vkCmdSetDepthBias",
    "vkCreateBuffer",
    "vkDestroyCommandPool",
];

impl<'m> FakeHost<'m> {
    fn new(mem: &'m FakeMemory) -> FakeHost<'m> {
        FakeHost {
            mem,
            available: true,
            seen: RefCell::default(),
            next_cb: Cell::new(0x5000),
            window: Cell::new(None),
            block: None,
            shares: RefCell::default(),
        }
    }

    /// A host that stops in `at` until `go` (after telling `entered`).
    fn blocking(mem: &'m FakeMemory, at: &'static str, entered: Sender<()>, go: Receiver<()>) -> FakeHost<'m> {
        FakeHost { block: Some(Block { at, entered, go }), ..FakeHost::new(mem) }
    }

    fn pause(&self, at: &str) {
        if let Some(b) = self.block.as_ref().filter(|b| b.at == at) {
            b.entered.send(()).unwrap();
            b.go.recv().unwrap();
        }
    }

    fn extensions(&self, names: &[&str], count: u64, props: u64) -> u64 {
        if props == 0 {
            self.mem.write_u32(count, names.len() as u32).unwrap();
            return 0;
        }
        for (i, n) in names.iter().enumerate() {
            let mut p = [0u8; 260];
            p[..n.len()].copy_from_slice(n.as_bytes());
            p[256..].copy_from_slice(&(i as u32 + 1).to_le_bytes());
            self.mem.write(props + 260 * i as u64, &p).unwrap();
        }
        self.mem.write_u32(count, names.len() as u32).unwrap();
        0
    }

    fn names(&self, array: u64, count: u32) -> Vec<String> {
        read_handles(self.mem, array, count as usize)
            .unwrap()
            .into_iter()
            .map(|p| String::from_utf8(self.mem.read_cstr(p, 256).unwrap()).unwrap())
            .collect()
    }
}

impl Host for FakeHost<'_> {
    type Fn = &'static str;

    fn publish_device(&self, device: u64, fns: &[(u16, &'static str)]) {
        for (i, f) in fns {
            assert_eq!(nt_types::vulkan::COMMANDS[usize::from(*i)].name, *f, "a command's own function");
        }
        self.seen.borrow_mut().published.push((device, fns.iter().map(|&(_, f)| f).collect()));
    }

    fn withdraw_device(&self, device: u64) {
        self.seen.borrow_mut().withdrawn.push(device);
    }

    fn available(&self) -> bool {
        self.available
    }

    fn instance_proc(&self, instance: u64, name: &str) -> Option<&'static str> {
        let list: &[&'static str] = if instance == 0 { &GLOBAL } else { &[] };
        let found = list.iter().chain(if instance == INSTANCE { INSTANCE_LEVEL.iter() } else { [].iter() });
        let found = found.chain(if instance == INSTANCE { DEVICE_LEVEL.iter() } else { [].iter() });
        found.copied().find(|&n| n == name)
    }

    fn device_proc(&self, instance: u64, device: u64, name: &str) -> Option<&'static str> {
        (instance == INSTANCE && device == DEVICE).then(|| DEVICE_LEVEL.iter().copied().find(|&n| n == name)).flatten()
    }

    fn call(&self, f: &'static str, i: &[u64], x: &[f32]) -> u64 {
        self.pause(f);
        let m = self.mem;
        let mut seen = self.seen.borrow_mut();
        match f {
            "vkEnumerateInstanceExtensionProperties" => self.extensions(
                &[
                    "VK_KHR_surface",
                    "VK_KHR_wayland_surface",
                    "VK_EXT_debug_utils",
                    "VK_KHR_get_physical_device_properties2",
                ],
                i[1],
                i[2],
            ),
            "vkEnumerateInstanceVersion" => {
                m.write_u32(i[0], make_api_version(0, 1, 5, 300)).unwrap();
                0
            }
            "vkCreateInstance" => {
                let info = i[0];
                let names = m.read_u64(info + offset_of!(InstanceCreateInfo, pp_enabled_extension_names) as u64);
                let count = m.read_u32(info + offset_of!(InstanceCreateInfo, enabled_extension_count) as u64);
                seen.instance_extensions = self.names(names.unwrap(), count.unwrap());
                let mut p = m.read_u64(info + offset_of!(InstanceCreateInfo, p_next) as u64).unwrap();
                while p != 0 {
                    seen.instance_chain.push(m.read_u32(p).unwrap());
                    p = m.read_u64(p + offset_of!(BaseStructure, p_next) as u64).unwrap();
                }
                seen.instance_allocator = i[1];
                m.write_u64(i[2], INSTANCE).unwrap();
                0
            }
            "vkEnumeratePhysicalDevices" => {
                if i[2] == 0 {
                    m.write_u32(i[1], 1).unwrap();
                } else {
                    m.write_u64(i[2], PHYSICAL).unwrap();
                    m.write_u32(i[1], 1).unwrap();
                }
                0
            }
            "vkGetPhysicalDeviceProperties2" => {
                // A Linux driver: no LUID; card 1's primary node.
                let next = |at: u64| m.read_u64(at + offset_of!(BaseStructure, p_next) as u64).unwrap();
                let mut p = next(i[1]);
                while p != 0 {
                    if m.read_u32(p + offset_of!(BaseStructure, s_type) as u64).unwrap() == 1_000_353_000 {
                        let field = |off: usize| p + off as u64;
                        m.write_u32(field(offset_of!(PhysicalDeviceDrmProperties, has_primary)), 1).unwrap();
                        m.write_u64(field(offset_of!(PhysicalDeviceDrmProperties, primary_minor)), 1).unwrap();
                    }
                    p = next(p);
                }
                0
            }
            "vkGetPhysicalDeviceProperties" => {
                m.write_u32(i[1], make_api_version(0, 1, 5, 300)).unwrap();
                0
            }
            "vkEnumerateDeviceExtensionProperties" => self.extensions(
                &[
                    "VK_KHR_swapchain",
                    "VK_KHR_external_memory_fd",
                    "VK_EXT_physical_device_drm",
                    "VK_KHR_external_semaphore_fd",
                ],
                i[2],
                i[3],
            ),
            "vkCreateDevice" => {
                let names = m.read_u64(i[1] + offset_of!(DeviceCreateInfo, pp_enabled_extension_names) as u64);
                let count = m.read_u32(i[1] + offset_of!(DeviceCreateInfo, enabled_extension_count) as u64);
                seen.device_extensions = self.names(names.unwrap(), count.unwrap());
                m.write_u64(i[3], DEVICE).unwrap();
                0
            }
            "vkGetDeviceQueue" => {
                m.write_u64(i[3], QUEUE).unwrap();
                0
            }
            "vkQueueWaitIdle" => 0,
            "vkAllocateMemory" => {
                let mut chain = Vec::new();
                let mut p = m.read_u64(i[1] + offset_of!(BaseStructure, p_next) as u64).unwrap();
                while p != 0 {
                    chain.push((
                        m.read_u32(p).unwrap(),
                        m.read_u32(p + offset_of!(x::HandleTypes, handle_types) as u64).unwrap(),
                        m.read_u32(p + offset_of!(x::ImportMemoryFd, fd) as u64).unwrap(),
                    ));
                    p = m.read_u64(p + offset_of!(BaseStructure, p_next) as u64).unwrap();
                }
                seen.allocations.push(chain);
                m.write_u64(i[3], 0xA000 + seen.allocations.len() as u64).unwrap();
                0
            }
            "vkCreateSemaphore" => {
                let mut chain = Vec::new();
                let mut p = m.read_u64(i[1] + offset_of!(BaseStructure, p_next) as u64).unwrap();
                while p != 0 {
                    chain.push((
                        m.read_u32(p).unwrap(),
                        m.read_u32(p + offset_of!(x::HandleTypes, handle_types) as u64).unwrap(),
                    ));
                    p = m.read_u64(p + offset_of!(BaseStructure, p_next) as u64).unwrap();
                }
                seen.semaphores.push(chain);
                m.write_u64(i[3], 0x5E00 + seen.semaphores.len() as u64).unwrap();
                0
            }
            "vkGetMemoryFdKHR" | "vkGetSemaphoreFdKHR" => {
                seen.fd_exports.push((f, m.read_u32(i[1] + offset_of!(x::GetInfo, handle_type) as u64).unwrap()));
                m.write_u32(i[2], 70 + seen.fd_exports.len() as u32).unwrap();
                0
            }
            "vkImportSemaphoreFdKHR" => {
                seen.imports.push((
                    m.read_u32(i[1] + offset_of!(x::ImportSyncFd, handle_type) as u64).unwrap(),
                    m.read_u32(i[1] + offset_of!(x::ImportSyncFd, fd) as u64).unwrap(),
                ));
                if m.read_u32(i[1] + offset_of!(x::ImportSyncFd, fd) as u64).unwrap() == 666 {
                    result::ERROR_INITIALIZATION_FAILED as u32 as u64
                } else {
                    0
                }
            }
            "vkQueueSubmit" => {
                let mut p = m.read_u64(i[2] + offset_of!(x::SubmitInfo, p_next) as u64).unwrap();
                while p != 0 {
                    seen.submit_chain.push(m.read_u32(p).unwrap());
                    p = m.read_u64(p + offset_of!(BaseStructure, p_next) as u64).unwrap();
                }
                0
            }
            "vkGetPhysicalDeviceMemoryProperties" => {
                m.write_u32(i[1], 3).unwrap();
                m.write_u32(i[1] + offset_of!(x::PhysicalDeviceMemoryProperties, memory_types) as u64, 0x6).unwrap();
                m.write_u32(i[1] + offset_of!(x::PhysicalDeviceMemoryProperties, memory_types) as u64 + 8, 0x1)
                    .unwrap();
                m.write_u32(i[1] + offset_of!(x::PhysicalDeviceMemoryProperties, memory_types) as u64 + 16, 0x7)
                    .unwrap();
                0
            }
            "vkGetPhysicalDeviceExternalBufferProperties" | "vkGetPhysicalDeviceExternalSemaphoreProperties" => {
                // Features, export-from, compatible: the host's fd and dma-buf.
                if f.contains("Buffer") {
                    let ty = m.read_u32(i[1] + offset_of!(x::ExternalBufferInfo, handle_type) as u64).unwrap();
                    seen.external_asked.push(ty);
                    let props = i[2] + offset_of!(x::ExternalMemoryAnswer, properties) as u64;
                    m.write_u32(props + offset_of!(x::ExternalMemoryProperties, features) as u64, 0x6).unwrap();
                    m.write_u32(props + offset_of!(x::ExternalMemoryProperties, export_from_imported) as u64, 0x201)
                        .unwrap();
                    m.write_u32(props + offset_of!(x::ExternalMemoryProperties, compatible) as u64, 0x201).unwrap();
                } else {
                    seen.external_asked
                        .push(m.read_u32(i[1] + offset_of!(x::HandleTypes, handle_types) as u64).unwrap());
                    m.write_u32(i[2] + offset_of!(x::ExternalSyncAnswer, features) as u64, 0x6).unwrap();
                    m.write_u32(i[2] + offset_of!(x::ExternalSyncAnswer, export_from_imported) as u64, 0x201).unwrap();
                    m.write_u32(i[2] + offset_of!(x::ExternalSyncAnswer, compatible) as u64, 0x201).unwrap();
                }
                0
            }
            "vkAllocateCommandBuffers" => {
                let n = m.read_u32(i[1] + offset_of!(CommandBufferAllocateInfo, command_buffer_count) as u64).unwrap();
                let handles: Vec<u8> = (0..u64::from(n))
                    .flat_map(|_| {
                        let cb = self.next_cb.get();
                        self.next_cb.set(cb + 1);
                        cb.to_le_bytes()
                    })
                    .collect();
                m.write(i[2], &handles).unwrap();
                0
            }
            "vkCmdSetDepthBias" => {
                seen.depth_bias = Some((i[0], x.to_vec()));
                0xDEAD
            }
            "vkCreateBuffer" => {
                seen.buffer_allocator = Some(i[2]);
                m.write_u64(i[3], 0xB0F).unwrap();
                0
            }
            "vkCreateWaylandSurfaceKHR" => {
                let display = m.read_u64(i[1] + offset_of!(WaylandSurfaceCreateInfo, display) as u64).unwrap();
                let surface = m.read_u64(i[1] + offset_of!(WaylandSurfaceCreateInfo, surface) as u64).unwrap();
                seen.wayland_surface = Some((display, surface));
                m.write_u64(i[3], SURFACE + seen.surfaces_made).unwrap();
                seen.surfaces_made += 1;
                0
            }
            "vkGetPhysicalDeviceSurfaceCapabilitiesKHR" => {
                // A Wayland driver: the application picks the extent.
                m.write_u32(i[2] + offset_of!(SurfaceCapabilities, min_image_count) as u64, 2).unwrap();
                for at in [
                    offset_of!(SurfaceCapabilities, current_extent),
                    offset_of!(SurfaceCapabilities, min_image_extent),
                    offset_of!(SurfaceCapabilities, max_image_extent),
                ] {
                    m.write_u32(i[2] + (at + offset_of!(Extent2D, width)) as u64, u32::MAX).unwrap();
                    m.write_u32(i[2] + (at + offset_of!(Extent2D, height)) as u64, u32::MAX).unwrap();
                }
                0
            }
            "vkGetPhysicalDeviceSurfaceFormatsKHR" => {
                m.write_u32(i[2], 1).unwrap();
                0
            }
            "vkGetPhysicalDeviceWaylandPresentationSupportKHR" => u64::from(i[2] == DISPLAY),
            "vkCreateSwapchainKHR" => {
                // Each new swapchain a new handle; a minImageCount of 99
                // fails.
                let field = |at: usize| i[1] + at as u64;
                let surface = m.read_u64(field(offset_of!(SwapchainCreateInfo, surface))).unwrap();
                let old = m.read_u64(field(offset_of!(SwapchainCreateInfo, old_swapchain))).unwrap();
                let n = seen.swapchains_asked.len() as u64;
                seen.swapchains_asked.push((surface, old));
                if m.read_u32(field(offset_of!(SwapchainCreateInfo, min_image_count))).unwrap() == 99 {
                    return result::ERROR_INITIALIZATION_FAILED as u32 as u64;
                }
                m.write_u64(i[3], SWAPCHAIN + n).unwrap();
                0
            }
            "vkAcquireNextImageKHR" => {
                seen.acquired_images += 1;
                m.write_u32(i[5], 0).unwrap();
                0
            }
            "vkQueuePresentKHR" => {
                seen.presented += 1;
                let results = m.read_u64(i[1] + offset_of!(PresentInfo, p_results) as u64).unwrap();
                if results != 0 {
                    m.write_u32(results, 0).unwrap();
                }
                0
            }
            other => {
                seen.destroyed.push(other);
                0
            }
        }
    }

    fn acquire_window(&self, hwnd: u64) -> Result<WaylandWindow, i32> {
        if hwnd != HWND {
            return Err(result::ERROR_INITIALIZATION_FAILED);
        }
        self.window.set(Some(WINDOW));
        Ok(WaylandWindow { token: TOKEN, display: DISPLAY, surface: WL_SURFACE })
    }

    fn release_window(&self, token: u64) {
        self.pause("release_window");
        self.seen.borrow_mut().released.push(token);
    }

    fn window_snapshot(&self, token: u64) -> Option<Snapshot> {
        if token == TOKEN { self.window.get() } else { None }
    }

    fn adapter_luid(&self, minor: u32) -> Option<u64> {
        (minor == 1).then_some(0x1000)
    }

    fn wayland_display(&self) -> u64 {
        DISPLAY
    }

    fn share_fd(&self, fd: i32, class: Class, name: Option<&[u16]>) -> Result<Shared, i32> {
        let mut s = self.shares.borrow_mut();
        if let Some(n) = name
            && s.named.iter().any(|(m, _, _)| m == n)
        {
            s.closed.push(fd);
            return Err(result::ERROR_OUT_OF_HOST_MEMORY);
        }
        let shared: Shared = std::sync::Arc::new(FakeShared { fd, name: name.map(String::from_utf16_lossy) });
        if let Some(n) = name {
            s.named.push((n.to_vec(), class, shared.clone()));
        }
        Ok(shared)
    }

    fn open_shared(&self, shared: &Shared, access: u32, inherit: bool) -> Result<u64, i32> {
        let mut s = self.shares.borrow_mut();
        s.opened.push((access, inherit));
        let h = 0x100 + 4 * s.handles.len() as u64;
        let class = s.named.iter().find(|(_, _, o)| std::sync::Arc::ptr_eq(o, shared)).map(|(_, c, _)| *c);
        s.handles.push((h, class.unwrap_or(Class::Memory), shared.clone()));
        Ok(h)
    }

    fn shared_of_handle(&self, handle: u64, class: Class) -> Option<Shared> {
        let s = self.shares.borrow();
        s.handles
            .iter()
            .find(|(h, c, _)| *h == handle && (*c == class || class != Class::Fence))
            .map(|(_, _, o)| o.clone())
    }

    fn shared_by_name(&self, name: &[u16], class: Class) -> Option<Shared> {
        self.shares.borrow().named.iter().find(|(n, c, _)| n == name && *c == class).map(|(_, _, o)| o.clone())
    }

    fn dup_shared(&self, shared: &Shared) -> Option<i32> {
        Some(shared.downcast_ref::<FakeShared>()?.fd + 100)
    }

    fn close_fd(&self, fd: i32) {
        self.shares.borrow_mut().closed.push(fd);
    }
}

fn call(e: &Engine<&'static str>, h: &FakeHost, name: &str, args: &[u64]) -> Result<u64, CallError> {
    let mut block = [0u64; BLOCK_SLOTS];
    block[..args.len()].copy_from_slice(args);
    let mut scratch: &FakeMemory = h.mem;
    e.call(h, h.mem, &mut scratch as &mut dyn Scratch, command_index(name).unwrap(), &block)
}

fn vk(r: Result<u64, CallError>) -> i32 {
    r.unwrap() as i32
}

/// A guest `VkInstanceCreateInfo` with these extensions and `pNext`.
fn instance_info(m: &FakeMemory, extensions: &[&str], next: u64) -> u64 {
    let ptrs: Vec<u8> = extensions.iter().flat_map(|e| m.cstr(e).to_le_bytes()).collect();
    let array = m.map(&ptrs);
    let mut info = vec![0u8; 64];
    info[0..4].copy_from_slice(&1u32.to_le_bytes());
    info[8..16].copy_from_slice(&next.to_le_bytes());
    info[48..52].copy_from_slice(&(extensions.len() as u32).to_le_bytes());
    info[56..64].copy_from_slice(&array.to_le_bytes());
    m.map(&info)
}

/// A chain node of `size` bytes.
fn node(m: &FakeMemory, st: u32, size: usize, next: u64) -> u64 {
    let mut b = vec![0u8; size];
    b[0..4].copy_from_slice(&st.to_le_bytes());
    b[8..16].copy_from_slice(&next.to_le_bytes());
    m.map(&b)
}

fn names(m: &FakeMemory, count: u64, props: u64) -> Vec<String> {
    let n = m.read_u32(count).unwrap();
    (0..u64::from(n)).map(|i| String::from_utf8(m.read_cstr(props + 260 * i, 256).unwrap()).unwrap()).collect()
}

/// An instance, its physical device and a device with a queue.
fn setup<'m>(m: &'m FakeMemory) -> (Engine<&'static str>, FakeHost<'m>) {
    let e = Engine::new();
    let h = FakeHost::new(m);
    let out = m.zeroed(8);
    assert_eq!(vk(call(&e, &h, "vkCreateInstance", &[instance_info(m, &[], 0), 0, out])), 0);
    let count = m.zeroed(4);
    m.write_u32(count, 1).unwrap();
    let pds = m.zeroed(8);
    assert_eq!(vk(call(&e, &h, "vkEnumeratePhysicalDevices", &[INSTANCE, count, pds])), 0);
    let mut info = vec![0u8; 72];
    info[0..4].copy_from_slice(&3u32.to_le_bytes());
    let dev = m.zeroed(8);
    assert_eq!(vk(call(&e, &h, "vkCreateDevice", &[PHYSICAL, m.map(&info), 0, dev])), 0);
    assert_eq!(m.read_u64(dev), Ok(DEVICE));
    let q = m.zeroed(8);
    call(&e, &h, "vkGetDeviceQueue", &[DEVICE, 0, 0, q]).unwrap();
    (e, h)
}

#[test]
fn instance_extensions_are_filtered() {
    let m = FakeMemory::new();
    let e = Engine::new();
    let h = FakeHost::new(&m);
    let count = m.zeroed(4);
    assert_eq!(vk(call(&e, &h, "vkEnumerateInstanceExtensionProperties", &[0, count, 0])), 0);
    assert_eq!(m.read_u32(count), Ok(3), "surface, properties2 and win32_surface");
    let props = m.zeroed(260 * 3);
    assert_eq!(vk(call(&e, &h, "vkEnumerateInstanceExtensionProperties", &[0, count, props])), 0);
    assert_eq!(
        names(&m, count, props),
        ["VK_KHR_surface", "VK_KHR_get_physical_device_properties2", "VK_KHR_win32_surface"]
    );
    assert_eq!(
        m.read_u32(props + offset_of!(ExtensionProperties, spec_version) as u64),
        Ok(1),
        "the host's spec version"
    );
    // Too little room: VK_INCOMPLETE and the count written.
    m.write_u32(count, 1).unwrap();
    assert_eq!(vk(call(&e, &h, "vkEnumerateInstanceExtensionProperties", &[0, count, props])), result::INCOMPLETE);
    assert_eq!(m.read_u32(count), Ok(1));
    // A layer: none exists.
    let layer = m.cstr("VK_LAYER_KHRONOS_validation");
    assert_eq!(
        vk(call(&e, &h, "vkEnumerateInstanceExtensionProperties", &[layer, count, 0])),
        result::ERROR_LAYER_NOT_PRESENT
    );
    assert_eq!(vk(call(&e, &h, "vkEnumerateInstanceLayerProperties", &[count, 0])), 0);
    assert_eq!(m.read_u32(count), Ok(0));
}

#[test]
fn versions_are_clamped() {
    let m = FakeMemory::new();
    let (e, h) = setup(&m);
    let v = m.zeroed(4);
    assert_eq!(vk(call(&e, &h, "vkEnumerateInstanceVersion", &[v])), 0);
    assert_eq!(m.read_u32(v), Ok(make_api_version(0, 1, 4, 363)));
    let props = m.zeroed(824);
    call(&e, &h, "vkGetPhysicalDeviceProperties", &[PHYSICAL, props]).unwrap();
    assert_eq!(m.read_u32(props), Ok(make_api_version(0, 1, 4, 363)));
}

#[test]
fn create_instance_rewrites_its_create_info() {
    let m = FakeMemory::new();
    let e = Engine::new();
    let h = FakeHost::new(&m);
    // A chain: validation features (kept), a debug messenger (removed),
    // then a structure of unknown size left in the guest.
    let unknown = node(&m, 0x7FFF_0000, 16, 0);
    let messenger = node(&m, stype::DEBUG_UTILS_MESSENGER_CREATE_INFO_EXT, 48, unknown);
    let features = node(&m, 1_000_247_000, 48, messenger);
    let out = m.zeroed(8);
    let info = instance_info(&m, &["VK_KHR_surface", "VK_KHR_get_physical_device_properties2"], features);
    let allocator = m.zeroed(48);
    assert_eq!(vk(call(&e, &h, "vkCreateInstance", &[info, allocator, out])), 0);
    assert_eq!(m.read_u64(out), Ok(INSTANCE));
    let seen = h.seen.borrow();
    assert_eq!(seen.instance_extensions, ["VK_KHR_surface", "VK_KHR_get_physical_device_properties2"]);
    assert_eq!(seen.instance_chain, [1_000_247_000, 0x7FFF_0000]);
    assert_eq!(seen.instance_allocator, 0);
    // The guest's own chain is untouched.
    assert_eq!(m.read_u64(features + offset_of!(BaseStructure, p_next) as u64), Ok(messenger));
}

#[test]
fn long_device_chains_reach_the_driver() {
    let m = FakeMemory::new();
    let (e, h) = setup(&m);
    // vkd3d-proton's VkDeviceCreateInfo: VkPhysicalDeviceFeatures2's chain,
    // up to 86 structures in 3.2, beyond the 64 walked before.
    let mut next = 0;
    for i in 0..120u32 {
        next = node(&m, 1_000_900_000 + i, 16, next);
    }
    let mut info = vec![0u8; 72];
    info[0..4].copy_from_slice(&3u32.to_le_bytes());
    info[8..16].copy_from_slice(&next.to_le_bytes());
    let dev = m.zeroed(8);
    assert_eq!(vk(call(&e, &h, "vkCreateDevice", &[PHYSICAL, m.map(&info), 0, dev])), 0);
    assert_eq!(m.read_u64(dev), Ok(DEVICE));
    // A chain that loops is still refused, without reaching the driver.
    let looped = node(&m, 1_000_900_000, 16, 0);
    m.write_u64(looped + offset_of!(BaseStructure, p_next) as u64, looped).unwrap();
    info[8..16].copy_from_slice(&looped.to_le_bytes());
    let dev = m.zeroed(8);
    assert_eq!(
        vk(call(&e, &h, "vkCreateDevice", &[PHYSICAL, m.map(&info), 0, dev])),
        result::ERROR_INITIALIZATION_FAILED
    );
    assert_eq!(m.read_u64(dev), Ok(0));
}

#[test]
fn create_instance_refusals() {
    let m = FakeMemory::new();
    let e = Engine::new();
    let h = FakeHost::new(&m);
    let out = m.zeroed(8);
    let hidden = instance_info(&m, &["VK_EXT_debug_utils"], 0);
    assert_eq!(vk(call(&e, &h, "vkCreateInstance", &[hidden, 0, out])), result::ERROR_EXTENSION_NOT_PRESENT);
    // An unknown structure before a removed one cannot be copied.
    let messenger = node(&m, stype::DEBUG_UTILS_MESSENGER_CREATE_INFO_EXT, 48, 0);
    let unknown = node(&m, 0x7FFF_0000, 16, messenger);
    let info = instance_info(&m, &[], unknown);
    assert_eq!(vk(call(&e, &h, "vkCreateInstance", &[info, 0, out])), result::ERROR_INITIALIZATION_FAILED);
    // Layers.
    let info = instance_info(&m, &[], 0);
    m.write_u32(info + offset_of!(InstanceCreateInfo, enabled_layer_count) as u64, 1).unwrap();
    assert_eq!(vk(call(&e, &h, "vkCreateInstance", &[info, 0, out])), result::ERROR_LAYER_NOT_PRESENT);
    // A bad output pointer: the instance is destroyed again.
    let info = instance_info(&m, &[], 0);
    assert_eq!(call(&e, &h, "vkCreateInstance", &[info, 0, 8]), Err(CallError::Fault));
    assert!(h.seen.borrow().destroyed.contains(&"vkDestroyInstance"));
}

#[test]
fn without_a_loader() {
    let m = FakeMemory::new();
    let e = Engine::new();
    let mut h = FakeHost::new(&m);
    h.available = false;
    let out = m.zeroed(8);
    let info = instance_info(&m, &[], 0);
    assert_eq!(vk(call(&e, &h, "vkCreateInstance", &[info, 0, out])), result::ERROR_INCOMPATIBLE_DRIVER);
    let count = m.zeroed(4);
    m.write_u32(count, 9).unwrap();
    assert_eq!(vk(call(&e, &h, "vkEnumerateInstanceExtensionProperties", &[0, count, 0])), 0);
    assert_eq!(m.read_u32(count), Ok(0));
    let name = m.cstr("vkCreateInstance");
    assert_eq!(
        call(&e, &h, "vkGetInstanceProcAddr", &[0, name]),
        Ok(u64::from(command_index("vkCreateInstance").unwrap()) + 1)
    );
}

#[test]
fn proc_addrs() {
    let m = FakeMemory::new();
    let (e, h) = setup(&m);
    let gipa = |instance: u64, name: &str| call(&e, &h, "vkGetInstanceProcAddr", &[instance, m.cstr(name)]).unwrap();
    let idx = |n: &str| u64::from(command_index(n).unwrap()) + 1;
    assert_eq!(gipa(0, "vkCreateInstance"), idx("vkCreateInstance"));
    assert_eq!(gipa(0, "vkEnumeratePhysicalDevices"), 0, "not global");
    assert_eq!(gipa(INSTANCE, "vkEnumeratePhysicalDevices"), idx("vkEnumeratePhysicalDevices"));
    assert_eq!(gipa(INSTANCE, "vkQueueWaitIdle"), idx("vkQueueWaitIdle"));
    assert_eq!(gipa(INSTANCE, "vkCmdDraw"), 0, "the host has none");
    assert_eq!(gipa(INSTANCE, "vkCreateWaylandSurfaceKHR"), 0, "hidden");
    assert_eq!(gipa(INSTANCE, "vkCreateWin32SurfaceKHR"), 0, "not enabled");
    assert_eq!(gipa(INSTANCE, "vkNotAThing"), 0);
    let gdpa = |device: u64, name: &str| call(&e, &h, "vkGetDeviceProcAddr", &[device, m.cstr(name)]);
    assert_eq!(gdpa(DEVICE, "vkQueueWaitIdle"), Ok(idx("vkQueueWaitIdle")));
    assert_eq!(gdpa(DEVICE, "vkEnumeratePhysicalDevices"), Ok(0), "instance-level");
    assert_eq!(gdpa(0x9999, "vkQueueWaitIdle"), Err(CallError::Dispatch(DispatchError::UnknownHandle)));
}

#[test]
fn devices_queues_and_command_buffers() {
    let m = FakeMemory::new();
    let (e, h) = setup(&m);
    // Device extensions: the fd one is hidden; the swapchain and DRM ones
    // pass.
    let count = m.zeroed(4);
    assert_eq!(vk(call(&e, &h, "vkEnumerateDeviceExtensionProperties", &[PHYSICAL, 0, count, 0])), 0);
    assert_eq!(m.read_u32(count), Ok(4), "with the two Win32 ones");
    // The queue dispatches to its device.
    assert_eq!(vk(call(&e, &h, "vkQueueWaitIdle", &[QUEUE])), 0);
    // Command buffers.
    let mut info = vec![0u8; 32];
    info[16..24].copy_from_slice(&0xC0u64.to_le_bytes());
    info[28..32].copy_from_slice(&2u32.to_le_bytes());
    let info = m.map(&info);
    let cbs = m.zeroed(16);
    assert_eq!(vk(call(&e, &h, "vkAllocateCommandBuffers", &[DEVICE, info, cbs])), 0);
    let cb = m.read_u64(cbs).unwrap();
    let floats: Vec<u64> = [1.5f32, -2.0, 0.25].iter().map(|f| u64::from(f.to_bits())).collect();
    assert_eq!(call(&e, &h, "vkCmdSetDepthBias", &[cb, floats[0], floats[1], floats[2]]), Ok(0), "void");
    assert_eq!(h.seen.borrow().depth_bias, Some((cb, vec![1.5, -2.0, 0.25])));
    call(&e, &h, "vkFreeCommandBuffers", &[DEVICE, 0xC0, 1, cbs]).unwrap();
    assert_eq!(
        call(&e, &h, "vkCmdSetDepthBias", &[cb, 0, 0, 0]),
        Err(CallError::Dispatch(DispatchError::UnknownHandle))
    );
    let other = read_handles(&m, cbs, 2).unwrap()[1];
    call(&e, &h, "vkDestroyCommandPool", &[DEVICE, 0xC0, 0]).unwrap();
    assert!(call(&e, &h, "vkCmdSetDepthBias", &[other, 0, 0, 0]).is_err());
    // pAllocator is NULL for the host.
    let out = m.zeroed(8);
    assert_eq!(vk(call(&e, &h, "vkCreateBuffer", &[DEVICE, m.zeroed(56), m.zeroed(48), out])), 0);
    assert_eq!(h.seen.borrow().buffer_allocator, Some(0));
    // A hidden device extension is refused.
    let ptr = m.cstr("VK_KHR_external_memory_fd").to_le_bytes();
    let mut dinfo = vec![0u8; 72];
    dinfo[48..52].copy_from_slice(&1u32.to_le_bytes());
    dinfo[56..64].copy_from_slice(&m.map(&ptr).to_le_bytes());
    let dev = m.zeroed(8);
    assert_eq!(
        vk(call(&e, &h, "vkCreateDevice", &[PHYSICAL, m.map(&dinfo), 0, dev])),
        result::ERROR_EXTENSION_NOT_PRESENT
    );
    // D827, and every device-level command by default: the device offered
    // the commands the gate forwards unchanged (its own too; vkCreateBuffer
    // with a NULL pAllocator), and nothing served here or of the window
    // system's.
    // Without a Win32 external-handle extension (D938) every direct one.
    let all = [
        "vkQueueSubmit",
        "vkQueueWaitIdle",
        "vkAllocateMemory",
        "vkFreeMemory",
        "vkCreateSemaphore",
        "vkCreateBuffer",
        "vkCreateImage",
        "vkCmdSetDepthBias",
    ];
    assert_eq!(h.seen.borrow().published, [(DEVICE, all.to_vec())]);
    // Destroying the device forgets its queues, after withdrawing it.
    call(&e, &h, "vkDestroyDevice", &[DEVICE, 0]).unwrap();
    assert_eq!(h.seen.borrow().withdrawn, [DEVICE]);
    assert!(call(&e, &h, "vkQueueWaitIdle", &[QUEUE]).is_err());
    call(&e, &h, "vkDestroyInstance", &[INSTANCE, 0]).unwrap();
    assert!(call(&e, &h, "vkEnumeratePhysicalDevices", &[INSTANCE, count, 0]).is_err());
}

/// A guest `VkSwapchainCreateInfoKHR` on `surface` at this extent.
fn swapchain_info(m: &FakeMemory, surface: u64, width: u32, height: u32) -> u64 {
    let info = m.zeroed(size_of::<SwapchainCreateInfo>());
    m.write_u64(info + offset_of!(SwapchainCreateInfo, surface) as u64, surface).unwrap();
    let extent = offset_of!(SwapchainCreateInfo, image_extent);
    m.write_u32(info + (extent + offset_of!(Extent2D, width)) as u64, width).unwrap();
    m.write_u32(info + (extent + offset_of!(Extent2D, height)) as u64, height).unwrap();
    info
}

/// A guest `VkPresentInfoKHR` of one swapchain, with its results array.
fn present_info(m: &FakeMemory) -> (u64, u64) {
    let info = m.zeroed(size_of::<PresentInfo>());
    let results = m.zeroed(4);
    m.write_u32(info + offset_of!(PresentInfo, swapchain_count) as u64, 1).unwrap();
    m.write_u64(info + offset_of!(PresentInfo, p_swapchains) as u64, m.map(&SWAPCHAIN.to_le_bytes())).unwrap();
    m.write_u64(info + offset_of!(PresentInfo, p_image_indices) as u64, m.zeroed(4)).unwrap();
    m.write_u64(info + offset_of!(PresentInfo, p_results) as u64, results).unwrap();
    (info, results)
}

fn extent_at(m: &FakeMemory, caps: u64, at: usize) -> (u32, u32) {
    (
        m.read_u32(caps + (at + offset_of!(Extent2D, width)) as u64).unwrap(),
        m.read_u32(caps + (at + offset_of!(Extent2D, height)) as u64).unwrap(),
    )
}

#[test]
fn win32_surfaces() {
    let m = FakeMemory::new();
    let e = Engine::new();
    let h = FakeHost::new(&m);
    let out = m.zeroed(8);
    let info = instance_info(&m, &["VK_KHR_surface", "VK_KHR_win32_surface"], 0);
    assert_eq!(vk(call(&e, &h, "vkCreateInstance", &[info, 0, out])), 0);
    assert_eq!(h.seen.borrow().instance_extensions, ["VK_KHR_surface", "VK_KHR_wayland_surface"]);
    let count = m.zeroed(4);
    m.write_u32(count, 1).unwrap();
    call(&e, &h, "vkEnumeratePhysicalDevices", &[INSTANCE, count, m.zeroed(8)]).unwrap();
    let dev = m.zeroed(8);
    call(&e, &h, "vkCreateDevice", &[PHYSICAL, m.zeroed(72), 0, dev]).unwrap();
    call(&e, &h, "vkGetDeviceQueue", &[DEVICE, 0, 0, m.zeroed(8)]).unwrap();
    let gipa = |name: &str| call(&e, &h, "vkGetInstanceProcAddr", &[INSTANCE, m.cstr(name)]).unwrap();
    assert_eq!(gipa("vkCreateWin32SurfaceKHR"), u64::from(command_index("vkCreateWin32SurfaceKHR").unwrap()) + 1);
    assert_eq!(call(&e, &h, "vkGetPhysicalDeviceWin32PresentationSupportKHR", &[PHYSICAL, 0]), Ok(1));

    // Acquire: a window the window system refuses, then the window.
    let create = m.zeroed(size_of::<Win32SurfaceCreateInfo>());
    let surface = m.zeroed(8);
    let args = [INSTANCE, create, 0, surface];
    assert_eq!(vk(call(&e, &h, "vkCreateWin32SurfaceKHR", &args)), result::ERROR_INITIALIZATION_FAILED);
    m.write_u64(create + offset_of!(Win32SurfaceCreateInfo, hwnd) as u64, HWND).unwrap();
    assert_eq!(vk(call(&e, &h, "vkCreateWin32SurfaceKHR", &args)), 0);
    assert_eq!(m.read_u64(surface), Ok(SURFACE));
    assert_eq!(h.seen.borrow().wayland_surface, Some((DISPLAY, WL_SURFACE)));

    // The extents are the window's.
    let caps = m.zeroed(52);
    assert_eq!(vk(call(&e, &h, "vkGetPhysicalDeviceSurfaceCapabilitiesKHR", &[PHYSICAL, SURFACE, caps])), 0);
    assert_eq!(m.read_u32(caps + offset_of!(SurfaceCapabilities, min_image_count) as u64), Ok(2));
    for at in [
        offset_of!(SurfaceCapabilities, current_extent),
        offset_of!(SurfaceCapabilities, min_image_extent),
        offset_of!(SurfaceCapabilities, max_image_extent),
    ] {
        assert_eq!(extent_at(&m, caps, at), (800, 600));
    }

    // A swapchain must be the window's size.
    let sc = m.zeroed(8);
    let wrong = swapchain_info(&m, SURFACE, 640, 480);
    assert_eq!(vk(call(&e, &h, "vkCreateSwapchainKHR", &[DEVICE, wrong, 0, sc])), result::ERROR_OUT_OF_DATE_KHR);
    let right = swapchain_info(&m, SURFACE, 800, 600);
    assert_eq!(vk(call(&e, &h, "vkCreateSwapchainKHR", &[DEVICE, right, 0, sc])), 0);
    let image = m.zeroed(4);
    let acquire = [DEVICE, SWAPCHAIN, u64::MAX, 0, 0, image];
    assert_eq!(vk(call(&e, &h, "vkAcquireNextImageKHR", &acquire)), 0);
    let (present, results) = present_info(&m);
    assert_eq!(vk(call(&e, &h, "vkQueuePresentKHR", &[QUEUE, present])), 0);
    assert_eq!(m.read_u32(results), Ok(0));

    // The window is resized: out of date before the driver acquires, and
    // after it presents.
    h.window.set(Some(Snapshot { width: 1024, height: 768, size_generation: 1, ..WINDOW }));
    assert_eq!(vk(call(&e, &h, "vkAcquireNextImageKHR", &acquire)), result::ERROR_OUT_OF_DATE_KHR);
    assert_eq!(h.seen.borrow().acquired_images, 1);
    assert_eq!(vk(call(&e, &h, "vkQueuePresentKHR", &[QUEUE, present])), result::ERROR_OUT_OF_DATE_KHR);
    assert_eq!(m.read_u32(results), Ok(result::ERROR_OUT_OF_DATE_KHR as u32));
    call(&e, &h, "vkGetPhysicalDeviceSurfaceCapabilitiesKHR", &[PHYSICAL, SURFACE, caps]).unwrap();
    assert_eq!(extent_at(&m, caps, offset_of!(SurfaceCapabilities, current_extent)), (1024, 768));

    // Minimized: (0, 0), and no swapchain can be made.
    h.window.set(Some(Snapshot { minimized: true, size_generation: 2, ..WINDOW }));
    call(&e, &h, "vkGetPhysicalDeviceSurfaceCapabilitiesKHR", &[PHYSICAL, SURFACE, caps]).unwrap();
    assert_eq!(extent_at(&m, caps, offset_of!(SurfaceCapabilities, max_image_extent)), (0, 0));
    assert_eq!(vk(call(&e, &h, "vkCreateSwapchainKHR", &[DEVICE, right, 0, sc])), result::ERROR_OUT_OF_DATE_KHR);

    // DestroyWindow: every surface call is lost before the driver.
    h.window.set(None);
    let lost = result::ERROR_SURFACE_LOST_KHR;
    assert_eq!(vk(call(&e, &h, "vkGetPhysicalDeviceSurfaceCapabilitiesKHR", &[PHYSICAL, SURFACE, caps])), lost);
    assert_eq!(vk(call(&e, &h, "vkGetPhysicalDeviceSurfaceFormatsKHR", &[PHYSICAL, SURFACE, count, 0])), lost);
    assert_eq!(vk(call(&e, &h, "vkCreateSwapchainKHR", &[DEVICE, right, 0, sc])), lost);
    assert_eq!(vk(call(&e, &h, "vkAcquireNextImageKHR", &acquire)), lost);
    assert_eq!(vk(call(&e, &h, "vkQueuePresentKHR", &[QUEUE, present])), lost);
    assert_eq!(h.seen.borrow().presented, 2, "the lost present never reached the driver");
    assert_eq!(m.read_u32(results), Ok(lost as u32));

    // Teardown releases the window once the driver let go of it.
    call(&e, &h, "vkDestroySwapchainKHR", &[DEVICE, SWAPCHAIN, 0]).unwrap();
    call(&e, &h, "vkDestroySurfaceKHR", &[INSTANCE, SURFACE, 0]).unwrap();
    let seen = h.seen.borrow();
    assert_eq!(seen.released, [TOKEN]);
    assert!(seen.destroyed.ends_with(&["vkDestroySwapchainKHR", "vkDestroySurfaceKHR"]));
}

#[test]
fn win32_surface_needs_the_extension() {
    let m = FakeMemory::new();
    let (e, h) = setup(&m);
    let create = m.zeroed(size_of::<Win32SurfaceCreateInfo>());
    m.write_u64(create + offset_of!(Win32SurfaceCreateInfo, hwnd) as u64, HWND).unwrap();
    let args = [INSTANCE, create, 0, m.zeroed(8)];
    assert_eq!(vk(call(&e, &h, "vkCreateWin32SurfaceKHR", &args)), result::ERROR_EXTENSION_NOT_PRESENT);
    assert_eq!(call(&e, &h, "vkGetPhysicalDeviceWin32PresentationSupportKHR", &[PHYSICAL, 0]), Ok(0));
    assert!(h.window.get().is_none(), "no window acquired");
}

/// An instance with `VK_KHR_win32_surface`, its device and queue, and a
/// surface on the window.
fn win32_setup<'m>(m: &'m FakeMemory) -> (Engine<&'static str>, FakeHost<'m>) {
    let e = Engine::new();
    let h = FakeHost::new(m);
    let info = instance_info(m, &["VK_KHR_surface", "VK_KHR_win32_surface"], 0);
    assert_eq!(vk(call(&e, &h, "vkCreateInstance", &[info, 0, m.zeroed(8)])), 0);
    let count = m.zeroed(4);
    m.write_u32(count, 1).unwrap();
    call(&e, &h, "vkEnumeratePhysicalDevices", &[INSTANCE, count, m.zeroed(8)]).unwrap();
    call(&e, &h, "vkCreateDevice", &[PHYSICAL, m.zeroed(72), 0, m.zeroed(8)]).unwrap();
    call(&e, &h, "vkGetDeviceQueue", &[DEVICE, 0, 0, m.zeroed(8)]).unwrap();
    let create = m.zeroed(size_of::<Win32SurfaceCreateInfo>());
    m.write_u64(create + offset_of!(Win32SurfaceCreateInfo, hwnd) as u64, HWND).unwrap();
    assert_eq!(vk(call(&e, &h, "vkCreateWin32SurfaceKHR", &[INSTANCE, create, 0, m.zeroed(8)])), 0);
    (e, h)
}

/// While one thread is stopped in `at` inside `first`, another thread's
/// `second` must finish (D754 "Threading": no lock is held across a driver
/// call or a round trip to the owner). `first`'s arguments are made in its
/// thread's own memory. Both results.
fn while_stopped(
    e: &Engine<&'static str>,
    at: &'static str,
    first: (&'static str, fn(&FakeMemory) -> Vec<u64>),
    second: (&'static str, Vec<u64>),
) -> (Result<u64, CallError>, Result<u64, CallError>) {
    let (entered_tx, entered_rx) = channel();
    let (go_tx, go_rx) = channel();
    let (done_tx, done_rx) = channel();
    std::thread::scope(|scope| {
        let a = scope.spawn(move || {
            let m = FakeMemory::new();
            let h = FakeHost::blocking(&m, at, entered_tx, go_rx);
            call(e, &h, first.0, &first.1(&m))
        });
        entered_rx.recv_timeout(Duration::from_secs(10)).expect("the first call reaches its stop");
        scope.spawn(move || {
            let m = FakeMemory::new();
            let h = FakeHost::new(&m);
            done_tx.send(call(e, &h, second.0, &second.1)).unwrap();
        });
        let other = done_rx.recv_timeout(Duration::from_secs(10));
        go_tx.send(()).unwrap();
        let other = other.expect("the second call does not wait for the first");
        (a.join().unwrap(), other)
    })
}

#[test]
fn no_lock_is_held_across_a_window_release() {
    let m = FakeMemory::new();
    let (e, _h) = win32_setup(&m);
    let (destroyed, other) = while_stopped(
        &e,
        "release_window",
        ("vkDestroySurfaceKHR", |_| vec![INSTANCE, SURFACE, 0]),
        ("vkQueueWaitIdle", vec![QUEUE]),
    );
    assert_eq!((destroyed, other), (Ok(0), Ok(0)));
}

#[test]
fn no_lock_is_held_across_a_failed_device_creation() {
    let m = FakeMemory::new();
    let (e, _h) = setup(&m);
    // A bad pDevice: the new device is destroyed again, and a call that
    // takes the write lock meanwhile does not wait for the driver.
    let (created, other) = while_stopped(
        &e,
        "vkDestroyDevice",
        ("vkCreateDevice", |m| vec![PHYSICAL, m.zeroed(72), 0, 8]),
        ("vkDestroyCommandPool", vec![DEVICE, 0xC0, 0]),
    );
    assert_eq!(created, Err(CallError::Fault));
    assert_eq!(other, Err(CallError::Dispatch(DispatchError::UnknownHandle)), "the device was forgotten first");
}

#[test]
fn a_handle_the_driver_hands_out_again_keeps_its_new_entry() {
    let m = FakeMemory::new();
    let (e, h) = setup(&m);
    let mut info = vec![0u8; 32];
    info[16..24].copy_from_slice(&0xC0u64.to_le_bytes());
    info[28..32].copy_from_slice(&1u32.to_le_bytes());
    let info = m.map(&info);
    let cbs = m.zeroed(8);
    assert_eq!(vk(call(&e, &h, "vkAllocateCommandBuffers", &[DEVICE, info, cbs])), 0);
    let cb = m.read_u64(cbs).unwrap();
    // One thread frees the command buffer; while the driver frees it,
    // another thread allocates and the driver hands out the same handle.
    let (entered_tx, entered_rx) = channel();
    let (go_tx, go_rx) = channel();
    std::thread::scope(|scope| {
        let e = &e;
        let a = scope.spawn(move || {
            let m = FakeMemory::new();
            let h = FakeHost::blocking(&m, "vkFreeCommandBuffers", entered_tx, go_rx);
            let array = m.map(&cb.to_le_bytes());
            call(e, &h, "vkFreeCommandBuffers", &[DEVICE, 0xC0, 1, array])
        });
        entered_rx.recv_timeout(Duration::from_secs(10)).unwrap();
        let again = FakeHost::new(&m);
        let out = m.zeroed(8);
        assert_eq!(vk(call(e, &again, "vkAllocateCommandBuffers", &[DEVICE, info, out])), 0);
        assert_eq!(m.read_u64(out), Ok(cb), "the same handle");
        go_tx.send(()).unwrap();
        assert_eq!(a.join().unwrap(), Ok(0));
    });
    assert!(call(&e, &h, "vkCmdSetDepthBias", &[cb, 0, 0, 0]).is_ok(), "the new command buffer still dispatches");
}

#[test]
fn destroying_an_instance_or_device_forgets_what_was_under_it() {
    let m = FakeMemory::new();
    let (e, h) = win32_setup(&m);
    let sc = m.zeroed(8);
    let info = swapchain_info(&m, SURFACE, 800, 600);
    assert_eq!(vk(call(&e, &h, "vkCreateSwapchainKHR", &[DEVICE, info, 0, sc])), 0);
    h.window.set(None);
    let image = m.zeroed(4);
    let acquire = [DEVICE, SWAPCHAIN, u64::MAX, 0, 0, image];
    assert_eq!(vk(call(&e, &h, "vkAcquireNextImageKHR", &acquire)), result::ERROR_SURFACE_LOST_KHR);
    // The device goes without its swapchain (invalid use): a swapchain the
    // driver later hands out with the same handle is not the Win32 one.
    call(&e, &h, "vkDestroyDevice", &[DEVICE, 0]).unwrap();
    call(&e, &h, "vkCreateDevice", &[PHYSICAL, m.zeroed(72), 0, m.zeroed(8)]).unwrap();
    assert_eq!(vk(call(&e, &h, "vkAcquireNextImageKHR", &acquire)), 0, "forwarded");
    // The instance goes without its surface: the window is released.
    call(&e, &h, "vkDestroyInstance", &[INSTANCE, 0]).unwrap();
    assert_eq!(h.seen.borrow().released, [TOKEN]);
}

/// D949: a window has one swapchain that is not retired. A second one, on
/// any surface of the window, is VK_ERROR_NATIVE_WINDOW_IN_USE_KHR before
/// the driver sees it; `oldSwapchain` hands the window over; the window is
/// free again once its swapchain is destroyed, a creation fails or the
/// device goes.
#[test]
fn a_window_has_one_swapchain() {
    let m = FakeMemory::new();
    let (e, h) = win32_setup(&m);
    let create = m.zeroed(size_of::<Win32SurfaceCreateInfo>());
    m.write_u64(create + offset_of!(Win32SurfaceCreateInfo, hwnd) as u64, HWND).unwrap();
    let second = m.zeroed(8);
    assert_eq!(vk(call(&e, &h, "vkCreateWin32SurfaceKHR", &[INSTANCE, create, 0, second])), 0);
    let second = m.read_u64(second).unwrap();
    assert_ne!(second, SURFACE);
    let in_use = result::ERROR_NATIVE_WINDOW_IN_USE_KHR;
    let make = |surface: u64, old: u64| {
        let info = swapchain_info(&m, surface, 800, 600);
        m.write_u64(info + offset_of!(SwapchainCreateInfo, old_swapchain) as u64, old).unwrap();
        let out = m.zeroed(8);
        let r = vk(call(&e, &h, "vkCreateSwapchainKHR", &[DEVICE, info, 0, out]));
        (r, m.read_u64(out).unwrap())
    };
    let asked = || h.seen.borrow().swapchains_asked.len();

    let (r, first) = make(SURFACE, 0);
    assert_eq!((r, first), (0, SWAPCHAIN));
    // Another surface of the window, and the same surface: in use.
    assert_eq!(make(second, 0).0, in_use);
    assert_eq!(make(SURFACE, 0).0, in_use);
    assert_eq!(asked(), 1, "the driver saw neither");

    // oldSwapchain hands the window over, from any surface of it.
    let (r, next) = make(second, first);
    assert_eq!(r, 0);
    assert_eq!(h.seen.borrow().swapchains_asked[1], (second, first));
    assert_eq!(make(SURFACE, first).0, in_use, "the retired one cannot hand it over again");
    // Destroying the retired one leaves the window to the new one.
    call(&e, &h, "vkDestroySwapchainKHR", &[DEVICE, first, 0]).unwrap();
    assert_eq!(make(SURFACE, 0).0, in_use);
    // Destroying the window's swapchain frees the window.
    call(&e, &h, "vkDestroySwapchainKHR", &[DEVICE, next, 0]).unwrap();
    // Two on the window in one shared creation: in use, nothing taken.
    let mut one = vec![0u8; size_of::<SwapchainCreateInfo>()];
    m.read(swapchain_info(&m, second, 800, 600), &mut one).unwrap();
    let pair = m.map(&[one.clone(), one].concat());
    let before = asked();
    assert_eq!(vk(call(&e, &h, "vkCreateSharedSwapchainsKHR", &[DEVICE, 2, pair, 0, m.zeroed(16)])), in_use);
    assert_eq!(asked(), before, "the driver saw neither");
    let (r, third) = make(SURFACE, 0);
    assert_eq!(r, 0);

    // A creation that fails retires its oldSwapchain: the window is free.
    let info = swapchain_info(&m, second, 800, 600);
    m.write_u64(info + offset_of!(SwapchainCreateInfo, old_swapchain) as u64, third).unwrap();
    m.write_u32(info + offset_of!(SwapchainCreateInfo, min_image_count) as u64, 99).unwrap();
    let r = vk(call(&e, &h, "vkCreateSwapchainKHR", &[DEVICE, info, 0, m.zeroed(8)]));
    assert_eq!(r, result::ERROR_INITIALIZATION_FAILED);
    assert_eq!(make(second, 0).0, 0);

    // The device goes with its swapchain (invalid use): the window is free.
    call(&e, &h, "vkDestroyDevice", &[DEVICE, 0]).unwrap();
    call(&e, &h, "vkCreateDevice", &[PHYSICAL, m.zeroed(72), 0, m.zeroed(8)]).unwrap();
    assert_eq!(make(SURFACE, 0).0, 0);
}

/// D1028 (the user's answer of 2026-12-21): a surface destroyed before its
/// swapchain (invalid use, VUID-vkDestroySurfaceKHR-surface-01266) keeps
/// its window from GDI until the last swapchain of the window goes, by
/// vkDestroySwapchainKHR, vkDestroyDevice or vkDestroyInstance.
#[test]
fn a_window_goes_back_to_gdi_only_after_its_last_swapchain() {
    let m = FakeMemory::new();
    let (e, h) = win32_setup(&m);
    let released = || h.seen.borrow().released.len();
    let create = m.zeroed(size_of::<Win32SurfaceCreateInfo>());
    m.write_u64(create + offset_of!(Win32SurfaceCreateInfo, hwnd) as u64, HWND).unwrap();
    let surface = || {
        let out = m.zeroed(8);
        assert_eq!(vk(call(&e, &h, "vkCreateWin32SurfaceKHR", &[INSTANCE, create, 0, out])), 0);
        m.read_u64(out).unwrap()
    };
    let swapchain = |surface: u64| {
        let out = m.zeroed(8);
        let info = swapchain_info(&m, surface, 800, 600);
        assert_eq!(vk(call(&e, &h, "vkCreateSwapchainKHR", &[DEVICE, info, 0, out])), 0);
        m.read_u64(out).unwrap()
    };

    // vkDestroySwapchainKHR, after the surface.
    let sc = swapchain(SURFACE);
    call(&e, &h, "vkDestroySurfaceKHR", &[INSTANCE, SURFACE, 0]).unwrap();
    assert_eq!(released(), 0, "held while its swapchain exists");
    call(&e, &h, "vkDestroySwapchainKHR", &[DEVICE, sc, 0]).unwrap();
    assert_eq!(h.seen.borrow().released, [TOKEN]);

    // A retired swapchain holds it too.
    let s = surface();
    let first = swapchain(s);
    let info = swapchain_info(&m, s, 800, 600);
    m.write_u64(info + offset_of!(SwapchainCreateInfo, old_swapchain) as u64, first).unwrap();
    let next = m.zeroed(8);
    assert_eq!(vk(call(&e, &h, "vkCreateSwapchainKHR", &[DEVICE, info, 0, next])), 0);
    call(&e, &h, "vkDestroySwapchainKHR", &[DEVICE, m.read_u64(next).unwrap(), 0]).unwrap();
    call(&e, &h, "vkDestroySurfaceKHR", &[INSTANCE, s, 0]).unwrap();
    assert_eq!(released(), 1, "the retired one is left");
    call(&e, &h, "vkDestroySwapchainKHR", &[DEVICE, first, 0]).unwrap();
    assert_eq!(released(), 2);

    // vkDestroyDevice with the swapchain (invalid use too).
    let s = surface();
    swapchain(s);
    call(&e, &h, "vkDestroySurfaceKHR", &[INSTANCE, s, 0]).unwrap();
    assert_eq!(released(), 2);
    call(&e, &h, "vkDestroyDevice", &[DEVICE, 0]).unwrap();
    assert_eq!(released(), 3);

    // vkDestroyInstance with the device and the swapchain.
    call(&e, &h, "vkCreateDevice", &[PHYSICAL, m.zeroed(72), 0, m.zeroed(8)]).unwrap();
    let s = surface();
    swapchain(s);
    call(&e, &h, "vkDestroySurfaceKHR", &[INSTANCE, s, 0]).unwrap();
    assert_eq!(released(), 3);
    call(&e, &h, "vkDestroyInstance", &[INSTANCE, 0]).unwrap();
    assert_eq!(h.seen.borrow().released, [TOKEN; 4]);
}

/// The guest's memory, recording the longest single access.
struct Recording<'m> {
    inner: &'m FakeMemory,
    longest: Cell<usize>,
}

impl Memory for Recording<'_> {
    fn read(&self, addr: u64, buf: &mut [u8]) -> Result<(), crate::memory::Fault> {
        self.longest.set(self.longest.get().max(buf.len()));
        self.inner.read(addr, buf)
    }

    fn write(&self, addr: u64, data: &[u8]) -> Result<(), crate::memory::Fault> {
        self.longest.set(self.longest.get().max(data.len()));
        self.inner.write(addr, data)
    }
}

#[test]
fn guest_counts_are_read_before_they_size_anything() {
    let m = FakeMemory::new();
    let (e, h) = win32_setup(&m);
    let rec = Recording { inner: &m, longest: Cell::new(0) };
    let run = |name: &str, args: &[u64]| {
        let mut block = [0u64; BLOCK_SLOTS];
        block[..args.len()].copy_from_slice(args);
        let mut scratch: &FakeMemory = &m;
        e.call(&h, &rec, &mut scratch as &mut dyn Scratch, command_index(name).unwrap(), &block)
    };
    // Two handles' worth of array behind a count of 2^32 - 1.
    let two = m.zeroed(16);
    assert_eq!(run("vkFreeCommandBuffers", &[DEVICE, 0xC0, u64::from(u32::MAX), two]), Err(CallError::Fault));
    let (present, _) = present_info(&m);
    m.write_u32(present + offset_of!(PresentInfo, swapchain_count) as u64, u32::MAX).unwrap();
    assert_eq!(run("vkQueuePresentKHR", &[QUEUE, present]), Err(CallError::Fault));
    let info = swapchain_info(&m, SURFACE, 800, 600);
    assert_eq!(
        run("vkCreateSharedSwapchainsKHR", &[DEVICE, u64::from(u32::MAX), info, 0, m.zeroed(8)]),
        Err(CallError::Fault)
    );
    assert!(rec.longest.get() <= 4096, "the longest access was {} bytes", rec.longest.get());
    // A count that matches its array still reads all of it.
    let many: Vec<u8> = (0..1000u64).flat_map(|i| (0x9000 + i).to_le_bytes()).collect();
    let handles = read_handles(&m, m.map(&many), 1000).unwrap();
    assert_eq!((handles.len(), handles[999]), (1000, 0x9000 + 999));
}

/// D825: the display card's device reports the adapter LUID in its ID
/// properties, found through its DRM node; a LUID the driver set stays.
#[test]
fn the_adapter_luid_is_filled_in() {
    let m = FakeMemory::new();
    let (e, h) = setup(&m);
    let other = node(&m, 1_000_059_000, 64, 0);
    let ids = node(&m, 50, 128, other);
    let props = node(&m, 1_000_059_001, 840, ids);
    assert_eq!(vk(call(&e, &h, "vkGetPhysicalDeviceProperties2", &[PHYSICAL, props])), 0);
    let luid = |ids: u64| ids + offset_of!(PhysicalDeviceIdProperties, device_luid) as u64;
    let valid = |ids: u64| ids + offset_of!(PhysicalDeviceIdProperties, device_luid_valid) as u64;
    assert_eq!(m.read_u64(luid(ids)), Ok(0x1000));
    assert_eq!(m.read_u32(ids + offset_of!(PhysicalDeviceIdProperties, device_node_mask) as u64), Ok(1));
    assert_eq!(m.read_u32(valid(ids)), Ok(1));
    let ids = node(&m, 1_000_071_004, 64, 0);
    m.write_u64(luid(ids), 0x77).unwrap();
    m.write_u32(valid(ids), 1).unwrap();
    let props = node(&m, 1_000_059_001, 840, ids);
    assert_eq!(vk(call(&e, &h, "vkGetPhysicalDeviceProperties2", &[PHYSICAL, props])), 0);
    assert_eq!(m.read_u64(luid(ids)), Ok(0x77), "the driver's own");
}

/// D827, and every device-level command by default: which commands may be
/// called directly, which only with a NULL `pAllocator`, and why the rest
/// keep the gate.
#[test]
fn direct_commands() {
    use super::{Gated, Path};
    let path = |n: &str| super::path(command_index(n).unwrap());
    for n in [
        "vkCmdDraw",
        "vkCmdSetViewport",
        "vkCmdBindDescriptorSets",
        "vkQueueSubmit",
        "vkEndCommandBuffer",
        // A device's own, forwarded unchanged.
        "vkWriteResourceDescriptorsEXT",
        "vkGetSemaphoreCounterValue",
        "vkResetCommandPool",
        "vkResetFences",
        "vkUpdateDescriptorSets",
        "vkGetBufferDeviceAddress",
        // Blocking: the gate defers a park the same way (D72).
        "vkWaitForFences",
        "vkWaitSemaphores",
        "vkDeviceWaitIdle",
        "vkQueueWaitIdle",
        "vkGetQueryPoolResults",
    ] {
        assert_eq!(path(n), Path::Direct, "{n}");
    }
    for n in ["vkCreateBuffer", "vkDestroyBufferView", "vkAllocateMemory", "vkCreatePipelineLayout", "vkCreateFence"] {
        assert_eq!(path(n), Path::DirectWithoutAllocator, "{n}");
    }
    for (n, why) in [
        ("vkCreateInstance", Gated::NotDeviceLevel),
        ("vkGetPhysicalDeviceProperties", Gated::NotDeviceLevel),
        ("vkEnumeratePhysicalDevices", Gated::NotDeviceLevel),
        ("vkCreateDevice", Gated::NotDeviceLevel),
        ("vkGetDeviceProcAddr", Gated::Served),
        ("vkDestroyDevice", Gated::Served),
        ("vkGetDeviceQueue", Gated::Served),
        ("vkAllocateCommandBuffers", Gated::Served),
        ("vkFreeCommandBuffers", Gated::Served),
        ("vkDestroyCommandPool", Gated::Served),
        ("vkQueuePresentKHR", Gated::Served),
        ("vkAcquireNextImageKHR", Gated::Served),
        ("vkCreateSwapchainKHR", Gated::Served),
        ("vkGetSwapchainImagesKHR", Gated::WindowSystem),
        ("vkSetHdrMetadataEXT", Gated::WindowSystem),
        ("vkGetMemoryFdKHR", Gated::NotHost),
        ("vkGetMemoryWin32HandleKHR", Gated::Served),
        ("vkGetSemaphoreFdKHR", Gated::NotHost),
        ("vkSetDebugUtilsObjectNameEXT", Gated::NotHost),
        // Compilers and other deep driver work keep the gate's 8 MiB stack
        // (D761 §1).
        ("vkCreateGraphicsPipelines", Gated::DriverWork),
        ("vkCreateComputePipelines", Gated::DriverWork),
        ("vkCreateRayTracingPipelinesKHR", Gated::DriverWork),
        ("vkCreateRayTracingPipelinesNV", Gated::DriverWork),
        ("vkCreateDataGraphPipelinesARM", Gated::DriverWork),
        ("vkCreateShaderModule", Gated::DriverWork),
        ("vkCreateShadersEXT", Gated::DriverWork),
        ("vkCreatePipelineBinariesKHR", Gated::DriverWork),
        ("vkCreateCuModuleNVX", Gated::DriverWork),
        ("vkCompileDeferredNV", Gated::DriverWork),
        ("vkDeferredOperationJoinKHR", Gated::DriverWork),
        ("vkGetPipelineExecutableInternalRepresentationsKHR", Gated::DriverWork),
        ("vkGetShaderInfoAMD", Gated::DriverWork),
        ("vkBuildAccelerationStructuresKHR", Gated::DriverWork),
        ("vkBuildMicromapsEXT", Gated::DriverWork),
        ("vkCopyAccelerationStructureKHR", Gated::DriverWork),
        ("vkCopyAccelerationStructureToMemoryKHR", Gated::DriverWork),
        ("vkCopyMemoryToAccelerationStructureKHR", Gated::DriverWork),
        ("vkCopyMicromapEXT", Gated::DriverWork),
        ("vkCopyMicromapToMemoryEXT", Gated::DriverWork),
        ("vkCopyMemoryToMicromapEXT", Gated::DriverWork),
    ] {
        assert_eq!(path(n), Path::Gate(why), "{n}");
    }
    assert!(super::direct(command_index("vkDestroyBufferView").unwrap()), "published, the thunk checks pAllocator");
    assert!(!super::direct(command_index("vkDestroyDevice").unwrap()));
    assert!(!super::direct(u16::MAX));
    // Bounded work next to them stays direct: recording a build, a shader's
    // stored binary, a pipeline cache, a pipeline's statistics.
    for n in [
        "vkCmdBuildAccelerationStructuresKHR",
        "vkCmdCopyAccelerationStructureKHR",
        "vkGetShaderBinaryDataEXT",
        "vkGetPipelineCacheData",
        "vkGetPipelineExecutableStatisticsKHR",
        "vkWriteAccelerationStructuresPropertiesKHR",
    ] {
        assert_eq!(path(n), Path::Direct, "{n}");
    }
    for n in ["vkCreateShaderInstrumentationARM", "vkCreatePipelineCache", "vkCreatePipelineLayout"] {
        assert_eq!(path(n), Path::DirectWithoutAllocator, "{n}");
    }
    // Every pipeline creation of the table keeps the gate.
    for c in nt_types::vulkan::COMMANDS {
        if c.name.starts_with("vkCreate") && c.name.contains("Pipelines") {
            assert!(matches!(path(c.name), Path::Gate(_)), "{}", c.name);
        }
    }
    // Every direct command is a device-level one the gate forwards: never
    // served here, never a function pointer.
    for (i, c) in nt_types::vulkan::COMMANDS.iter().enumerate() {
        if super::direct(i as u16) {
            assert!(c.dispatch.is_device_level() && c.ret != nt_types::vulkan::Ret::Ptr, "{}", c.name);
            assert!(super::intercepts()[i].is_none_or(|x| x.per_device()), "{}", c.name);
            assert_eq!(c.allocator != 0, path(c.name) == Path::DirectWithoutAllocator, "{}", c.name);
        }
    }
}

// ------------------------------------------------- Win32 external handles

/// `VkMemoryAllocateInfo`.
#[allow(dead_code)]
#[repr(C)]
struct MemoryAllocateInfo {
    s_type: u32,
    p_next: u64,
    allocation_size: u64,
    memory_type_index: u32,
}

const OPAQUE_WIN32: u32 = 0x2;
const KMT: u32 = 0x4;
const D3D12_HEAP: u32 = 0x20;
const D3D12_FENCE: u32 = 0x8;

fn wide(m: &FakeMemory, s: &str) -> u64 {
    let units: Vec<u8> = s.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect();
    m.map(&units)
}

/// An instance, its physical device and a device that enabled
/// `extensions`.
fn device_with<'m>(m: &'m FakeMemory, extensions: &[&str]) -> (Engine<&'static str>, FakeHost<'m>) {
    let e = Engine::new();
    let h = FakeHost::new(m);
    assert_eq!(vk(call(&e, &h, "vkCreateInstance", &[instance_info(m, &[], 0), 0, m.zeroed(8)])), 0);
    let count = m.zeroed(4);
    m.write_u32(count, 1).unwrap();
    call(&e, &h, "vkEnumeratePhysicalDevices", &[INSTANCE, count, m.zeroed(8)]).unwrap();
    let ptrs: Vec<u8> = extensions.iter().flat_map(|x| m.cstr(x).to_le_bytes()).collect();
    let mut info = vec![0u8; 72];
    info[0..4].copy_from_slice(&3u32.to_le_bytes());
    info[48..52].copy_from_slice(&(extensions.len() as u32).to_le_bytes());
    info[56..64].copy_from_slice(&m.map(&ptrs).to_le_bytes());
    assert_eq!(vk(call(&e, &h, "vkCreateDevice", &[PHYSICAL, m.map(&info), 0, m.zeroed(8)])), 0);
    call(&e, &h, "vkGetDeviceQueue", &[DEVICE, 0, 0, m.zeroed(8)]).unwrap();
    (e, h)
}

/// `VkMemoryAllocateInfo` with `next`; the new memory.
fn allocate(e: &Engine<&'static str>, h: &FakeHost, next: u64) -> (i32, u64) {
    let m = h.mem;
    let info = node(m, 5, 32, next);
    m.write_u64(info + offset_of!(MemoryAllocateInfo, allocation_size) as u64, 0x10000).unwrap();
    let out = m.zeroed(8);
    let r = vk(call(e, h, "vkAllocateMemory", &[DEVICE, info, 0, out]));
    (r, m.read_u64(out).unwrap())
}

/// `vkGet*Win32HandleKHR`: its result and the handle.
fn get_handle(e: &Engine<&'static str>, h: &FakeHost, command: &str, object: u64, ty: u32) -> (i32, u64) {
    let m = h.mem;
    let info = node(m, 0, 32, 0);
    m.write_u64(info + offset_of!(x::GetInfo, object) as u64, object).unwrap();
    m.write_u32(info + offset_of!(x::GetInfo, handle_type) as u64, ty).unwrap();
    let out = m.zeroed(8);
    let r = vk(call(e, h, command, &[DEVICE, info, out]));
    (r, m.read_u64(out).unwrap())
}

/// A `VkImportMemoryWin32HandleInfoKHR`.
fn import_memory(m: &FakeMemory, ty: u32, handle: u64, name: u64) -> u64 {
    let i = node(m, 1_000_073_000, 40, 0);
    m.write_u32(i + offset_of!(x::ImportMemoryWin32, handle_type) as u64, ty).unwrap();
    m.write_u64(i + offset_of!(x::ImportMemoryWin32, handle) as u64, handle).unwrap();
    m.write_u64(i + offset_of!(x::ImportMemoryWin32, name) as u64, name).unwrap();
    i
}

#[test]
fn the_win32_extensions_are_the_hosts_fd_ones() {
    let m = FakeMemory::new();
    let (e, h) =
        device_with(&m, &["VK_KHR_swapchain", "VK_KHR_external_memory_win32", "VK_KHR_external_semaphore_win32"]);
    assert_eq!(
        h.seen.borrow().device_extensions,
        ["VK_KHR_swapchain", "VK_KHR_external_memory_fd", "VK_KHR_external_semaphore_fd"]
    );
    // The commands whose structures carry handle types take the gate.
    assert_eq!(h.seen.borrow().published, [(DEVICE, vec!["vkQueueWaitIdle", "vkCmdSetDepthBias"])]);
    let idx = |n: &str| u64::from(command_index(n).unwrap()) + 1;
    let gdpa = |name: &str| call(&e, &h, "vkGetDeviceProcAddr", &[DEVICE, m.cstr(name)]);
    assert_eq!(gdpa("vkGetMemoryWin32HandleKHR"), Ok(idx("vkGetMemoryWin32HandleKHR")));
    assert_eq!(gdpa("vkImportSemaphoreWin32HandleKHR"), Ok(idx("vkImportSemaphoreWin32HandleKHR")));
    assert_eq!(gdpa("vkGetFenceWin32HandleKHR"), Ok(0), "the host has no fence fd");
    assert_eq!(gdpa("vkGetMemoryFdKHR"), Ok(0), "the host's own stays hidden");
    // The fd extensions are not the guest's to enable.
    let m2 = FakeMemory::new();
    let e2 = Engine::new();
    let h2 = FakeHost::new(&m2);
    call(&e2, &h2, "vkCreateInstance", &[instance_info(&m2, &[], 0), 0, m2.zeroed(8)]).unwrap();
    let count = m2.zeroed(4);
    m2.write_u32(count, 1).unwrap();
    call(&e2, &h2, "vkEnumeratePhysicalDevices", &[INSTANCE, count, m2.zeroed(8)]).unwrap();
    let mut info = vec![0u8; 72];
    info[48..52].copy_from_slice(&1u32.to_le_bytes());
    info[56..64].copy_from_slice(&m2.map(&m2.cstr("VK_KHR_external_memory_fd").to_le_bytes()).to_le_bytes());
    let r = vk(call(&e2, &h2, "vkCreateDevice", &[PHYSICAL, m2.map(&info), 0, m2.zeroed(8)]));
    assert_eq!(r, result::ERROR_EXTENSION_NOT_PRESENT);
}

#[test]
fn memory_is_exported_as_an_nt_handle_and_imported_from_it() {
    let m = FakeMemory::new();
    let (e, h) = device_with(&m, &["VK_KHR_external_memory_win32"]);
    // Export: OPAQUE_WIN32 and D3D12_HEAP, named, inheritable.
    let attributes = m.zeroed(24);
    m.write_u32(attributes + offset_of!(x::SecurityAttributes, inherit_handle) as u64, 1).unwrap();
    let win32 = node(&m, 1_000_073_001, 40, 0);
    m.write_u64(win32 + offset_of!(x::ExportWin32, p_attributes) as u64, attributes).unwrap();
    m.write_u64(win32 + offset_of!(x::ExportWin32, name) as u64, wide(&m, "heap")).unwrap();
    let export = node(&m, 1_000_072_002, 24, win32);
    m.write_u32(export + offset_of!(x::HandleTypes, handle_types) as u64, OPAQUE_WIN32 | D3D12_HEAP).unwrap();
    let (r, memory) = allocate(&e, &h, export);
    assert_eq!(r, 0);
    assert_eq!(h.seen.borrow().allocations[0], [(1_000_072_002, 1, 0)], "OPAQUE_FD, the Win32 info out");
    assert_eq!(
        m.read_u32(export + offset_of!(x::HandleTypes, handle_types) as u64),
        Ok(OPAQUE_WIN32 | D3D12_HEAP),
        "the guest's own untouched"
    );
    // The first handle exports the memory; the next one opens the object.
    let (r, first) = get_handle(&e, &h, "vkGetMemoryWin32HandleKHR", memory, OPAQUE_WIN32);
    assert_eq!(r, 0);
    let (r, second) = get_handle(&e, &h, "vkGetMemoryWin32HandleKHR", memory, D3D12_HEAP);
    assert_eq!(r, 0);
    assert_ne!(first, second);
    assert_eq!(h.seen.borrow().fd_exports, [("vkGetMemoryFdKHR", 1)], "one host export, as OPAQUE_FD");
    {
        let s = h.shares.borrow();
        assert_eq!(s.opened, [(0x1000_0000, true), (0x1000_0000, true)], "GENERIC_ALL, inheritable");
        let named = s.named[0].2.downcast_ref::<FakeShared>().unwrap();
        assert_eq!(named.name.as_deref(), Some(r"\Sessions\1\BaseNamedObjects\heap"));
        assert_eq!(named.fd, 71);
    }
    // Types not exported, and the host's own.
    assert_eq!(get_handle(&e, &h, "vkGetMemoryWin32HandleKHR", memory, KMT).0, result::ERROR_UNKNOWN);
    assert_eq!(get_handle(&e, &h, "vkGetMemoryWin32HandleKHR", memory, 1).0, result::ERROR_UNKNOWN);
    assert_eq!(get_handle(&e, &h, "vkGetMemoryWin32HandleKHR", 0xBAD, OPAQUE_WIN32).0, result::ERROR_UNKNOWN);
    // Import into a second allocation: a copy of the descriptor.
    let (r, _) = allocate(&e, &h, import_memory(&m, OPAQUE_WIN32, first, 0));
    assert_eq!(r, 0);
    assert_eq!(h.seen.borrow().allocations[1], [(1_000_074_000, 1, 171)], "VkImportMemoryFdInfoKHR");
    // By name, as a D3D12 heap.
    let (r, _) = allocate(&e, &h, import_memory(&m, D3D12_HEAP, 0, wide(&m, "Local\\heap")));
    assert_eq!(r, 0);
    assert_eq!(h.seen.borrow().allocations[2], [(1_000_074_000, 1, 171)]);
    // A handle that names nothing never reaches the driver.
    let before = h.seen.borrow().allocations.len();
    assert_eq!(allocate(&e, &h, import_memory(&m, OPAQUE_WIN32, 0x7FFC, 0)).0, -1_000_072_003);
    assert_eq!(allocate(&e, &h, import_memory(&m, OPAQUE_WIN32, 0, wide(&m, "absent"))).0, -1_000_072_003);
    assert_eq!(allocate(&e, &h, import_memory(&m, 1, first, 0)).0, -1_000_072_003, "the host's own type");
    let bad_name = node(&m, 5, 32, import_memory(&m, OPAQUE_WIN32, 0, 0xDEAD_0000));
    assert_eq!(call(&e, &h, "vkAllocateMemory", &[DEVICE, bad_name, 0, m.zeroed(8)]), Err(CallError::Fault));
    assert_eq!(h.seen.borrow().allocations.len(), before);
    // Freed: no more handles.
    call(&e, &h, "vkFreeMemory", &[DEVICE, memory, 0]).unwrap();
    assert_eq!(get_handle(&e, &h, "vkGetMemoryWin32HandleKHR", memory, OPAQUE_WIN32).0, result::ERROR_UNKNOWN);
    // A second export by the same name cannot make its object.
    let (_, other) = allocate(&e, &h, export_named(&m, "heap"));
    let (r, _) = get_handle(&e, &h, "vkGetMemoryWin32HandleKHR", other, OPAQUE_WIN32);
    assert_eq!(r, result::ERROR_OUT_OF_HOST_MEMORY);
    assert_eq!(h.shares.borrow().closed, [72], "its descriptor closed");
}

/// An export chain with a name, for OPAQUE_WIN32.
fn export_named(m: &FakeMemory, name: &str) -> u64 {
    let win32 = node(m, 1_000_073_001, 40, 0);
    m.write_u64(win32 + offset_of!(x::ExportWin32, name) as u64, wide(m, name)).unwrap();
    let export = node(m, 1_000_072_002, 24, win32);
    m.write_u32(export + offset_of!(x::HandleTypes, handle_types) as u64, OPAQUE_WIN32).unwrap();
    export
}

#[test]
fn kmt_handles_live_while_their_memory_does() {
    let m = FakeMemory::new();
    let (e, h) = device_with(&m, &["VK_KHR_external_memory_win32"]);
    let export = node(&m, 1_000_072_002, 24, 0);
    m.write_u32(export + offset_of!(x::HandleTypes, handle_types) as u64, KMT).unwrap();
    let (_, memory) = allocate(&e, &h, export);
    let (r, kmt) = get_handle(&e, &h, "vkGetMemoryWin32HandleKHR", memory, KMT);
    assert_eq!(r, 0);
    assert_eq!(kmt & 0xC000_0000, 0x4000_0000, "as vkd3d-proton tells a KMT handle");
    assert_eq!(get_handle(&e, &h, "vkGetMemoryWin32HandleKHR", memory, KMT).1, kmt, "one per object");
    assert!(h.shares.borrow().opened.is_empty(), "no NT handle");
    assert_eq!(allocate(&e, &h, import_memory(&m, KMT, kmt, 0)).0, 0);
    assert_eq!(allocate(&e, &h, import_memory(&m, OPAQUE_WIN32, kmt, 0)).0, -1_000_072_003, "not an NT handle");
    call(&e, &h, "vkFreeMemory", &[DEVICE, memory, 0]).unwrap();
    assert_eq!(allocate(&e, &h, import_memory(&m, KMT, kmt, 0)).0, -1_000_072_003, "gone with its memory");
}

#[test]
fn a_d3d12_fence_is_a_shared_timeline_semaphore() {
    let m = FakeMemory::new();
    let (e, h) = device_with(&m, &["VK_KHR_external_semaphore_win32"]);
    let export = node(&m, 1_000_077_000, 24, 0);
    m.write_u32(export + offset_of!(x::HandleTypes, handle_types) as u64, D3D12_FENCE).unwrap();
    let info = node(&m, 9, 24, export);
    let out = m.zeroed(8);
    assert_eq!(vk(call(&e, &h, "vkCreateSemaphore", &[DEVICE, info, 0, out])), 0);
    let semaphore = m.read_u64(out).unwrap();
    assert_eq!(h.seen.borrow().semaphores[0], [(1_000_207_002, 1), (1_000_077_000, 1)], "timeline, OPAQUE_FD");
    // A binary type the program chose becomes a timeline.
    let typed = node(&m, 1_000_207_002, 32, 0);
    let export2 = node(&m, 1_000_077_000, 24, typed);
    m.write_u32(export2 + offset_of!(x::HandleTypes, handle_types) as u64, D3D12_FENCE).unwrap();
    call(&e, &h, "vkCreateSemaphore", &[DEVICE, node(&m, 9, 24, export2), 0, m.zeroed(8)]).unwrap();
    assert_eq!(h.seen.borrow().semaphores[1], [(1_000_077_000, 1), (1_000_207_002, 1)]);
    // Exported as a D3D12 fence, imported into another semaphore.
    let (r, handle) = get_handle(&e, &h, "vkGetSemaphoreWin32HandleKHR", semaphore, D3D12_FENCE);
    assert_eq!(r, 0);
    assert_eq!(h.seen.borrow().fd_exports, [("vkGetSemaphoreFdKHR", 1)]);
    let import = |ty: u32, handle: u64| {
        let i = node(&m, 1_000_078_000, 48, 0);
        m.write_u64(i + offset_of!(x::ImportSyncWin32, object) as u64, 0x5E99).unwrap();
        m.write_u32(i + offset_of!(x::ImportSyncWin32, handle_type) as u64, ty).unwrap();
        m.write_u64(i + offset_of!(x::ImportSyncWin32, handle) as u64, handle).unwrap();
        vk(call(&e, &h, "vkImportSemaphoreWin32HandleKHR", &[DEVICE, i]))
    };
    assert_eq!(import(D3D12_FENCE, handle), 0);
    assert_eq!(h.seen.borrow().imports, [(1, 171)]);
    assert_eq!(import(D3D12_FENCE, 0x7FFC), -1_000_072_003);
    assert_eq!(import(0x10, handle), -1_000_072_003, "SYNC_FD is the host's");
    // A failed import closes its descriptor.
    h.shares.borrow_mut().handles.push((
        0x900,
        Class::Semaphore,
        std::sync::Arc::new(FakeShared { fd: 566, name: None }),
    ));
    assert_eq!(import(OPAQUE_WIN32, 0x900), result::ERROR_INITIALIZATION_FAILED);
    assert_eq!(h.shares.borrow().closed, [666]);
    // A D3D12 fence's values reach the host as a timeline's.
    let values = node(&m, 1_000_078_002, 48, 0);
    let submit = node(&m, 4, 72, values);
    assert_eq!(vk(call(&e, &h, "vkQueueSubmit", &[QUEUE, 1, submit, 0])), 0);
    assert_eq!(h.seen.borrow().submit_chain, [1_000_207_003]);
    assert_eq!(m.read_u32(values), Ok(1_000_078_002), "the guest's own untouched");
}

#[test]
fn external_properties_are_asked_and_answered_in_win32_types() {
    let m = FakeMemory::new();
    let (e, h) = device_with(&m, &["VK_KHR_external_memory_win32"]);
    let ask = |ty: u32| {
        let info = node(&m, 1_000_071_002, 32, 0);
        m.write_u32(info + offset_of!(x::ExternalBufferInfo, handle_type) as u64, ty).unwrap();
        let props = node(&m, 1_000_071_003, 32, 0);
        call(&e, &h, "vkGetPhysicalDeviceExternalBufferProperties", &[PHYSICAL, info, props]).unwrap();
        (
            m.read_u32(
                props
                    + (offset_of!(x::ExternalMemoryAnswer, properties)
                        + offset_of!(x::ExternalMemoryProperties, features)) as u64,
            )
            .unwrap(),
            m.read_u32(
                props
                    + (offset_of!(x::ExternalMemoryAnswer, properties)
                        + offset_of!(x::ExternalMemoryProperties, export_from_imported)) as u64,
            )
            .unwrap(),
            m.read_u32(
                props
                    + (offset_of!(x::ExternalMemoryAnswer, properties)
                        + offset_of!(x::ExternalMemoryProperties, compatible)) as u64,
            )
            .unwrap(),
        )
    };
    assert_eq!(ask(OPAQUE_WIN32), (0x6, 0x7E, 0x7E));
    assert_eq!(ask(0x200), (0, 0, 0), "dma-buf is never offered");
    assert_eq!(ask(1), (0, 0, 0), "nor the host's fd");
    assert_eq!(h.seen.borrow().external_asked, [1], "the driver is asked once, for OPAQUE_FD");
    // A D3D12 fence is asked about as a timeline semaphore.
    let info = node(&m, 1_000_076_000, 24, 0);
    m.write_u32(info + offset_of!(x::HandleTypes, handle_types) as u64, D3D12_FENCE).unwrap();
    let props = node(&m, 1_000_076_001, 32, 0);
    call(&e, &h, "vkGetPhysicalDeviceExternalSemaphoreProperties", &[PHYSICAL, info, props]).unwrap();
    assert_eq!(h.seen.borrow().external_asked, [1, 1]);
    assert_eq!(
        m.read_u32(props + offset_of!(x::ExternalSyncAnswer, compatible) as u64),
        Ok(0xE),
        "OPAQUE_WIN32, KMT and D3D12_FENCE"
    );
    // The memory types a D3D12 resource's handle may go to: device-local.
    let export = node(&m, 1_000_072_002, 24, 0);
    m.write_u32(export + offset_of!(x::HandleTypes, handle_types) as u64, OPAQUE_WIN32).unwrap();
    let (_, memory) = allocate(&e, &h, export);
    let (_, handle) = get_handle(&e, &h, "vkGetMemoryWin32HandleKHR", memory, OPAQUE_WIN32);
    let props = node(&m, 1_000_073_002, 24, 0);
    let ask = |ty: u32, handle: u64| {
        vk(call(&e, &h, "vkGetMemoryWin32HandlePropertiesKHR", &[DEVICE, u64::from(ty), handle, props]))
    };
    assert_eq!(ask(0x40, handle), 0);
    assert_eq!(m.read_u32(props + offset_of!(x::MemoryWin32Properties, memory_type_bits) as u64), Ok(0b110));
    assert_eq!(ask(OPAQUE_WIN32, handle), -1_000_072_003, "not an opaque type");
    assert_eq!(ask(0x40, 0x7FFC), -1_000_072_003);
}
