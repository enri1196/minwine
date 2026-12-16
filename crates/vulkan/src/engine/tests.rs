//! The engine against a fake driver in a fake address space.

use std::cell::{Cell, RefCell};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

use nt_types::vulkan::{BLOCK_SLOTS, command_index, make_api_version, result, stype};

use core::mem::offset_of;

use super::{CallError, Engine, Host, WaylandWindow, read_handles};
use crate::dispatch::DispatchError;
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
    released: Vec<u64>,
    acquired_images: u32,
    presented: u32,
    /// D827: each published device and the functions it offered.
    published: Vec<(u64, Vec<&'static str>)>,
    withdrawn: Vec<u64>,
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
const INSTANCE_LEVEL: [&str; 13] = [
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
const DEVICE_LEVEL: [&str; 12] = [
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
                &["VK_KHR_swapchain", "VK_KHR_external_memory_fd", "VK_EXT_physical_device_drm"],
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
                m.write_u64(i[3], SURFACE).unwrap();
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
                m.write_u64(i[3], SWAPCHAIN).unwrap();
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
    assert_eq!(m.read_u32(count), Ok(2));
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
    assert_eq!(h.seen.borrow().published, [(DEVICE, vec!["vkQueueWaitIdle", "vkCreateBuffer", "vkCmdSetDepthBias"])]);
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
        ("vkGetMemoryWin32HandleKHR", Gated::NotHost),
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
            assert!(super::intercepts()[i].is_none(), "{}", c.name);
            assert_eq!(c.allocator != 0, path(c.name) == Path::DirectWithoutAllocator, "{}", c.name);
        }
    }
}
