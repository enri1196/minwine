//! The engine against a fake driver in a fake address space.

use std::cell::{Cell, RefCell};

use nt_types::vulkan::{BLOCK_SLOTS, command_index, make_api_version, result, stype};

use core::mem::offset_of;

use super::{CallError, Engine, Host, read_handles};
use crate::dispatch::DispatchError;
use crate::layout::{
    BaseStructure, CommandBufferAllocateInfo, DeviceCreateInfo, ExtensionProperties, InstanceCreateInfo,
};
use crate::memory::fake::FakeMemory;
use crate::memory::{Memory, Scratch};

const INSTANCE: u64 = 0x1000;
const PHYSICAL: u64 = 0x2000;
const DEVICE: u64 = 0x3000;
const QUEUE: u64 = 0x4000;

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
}

struct FakeHost<'m> {
    mem: &'m FakeMemory,
    available: bool,
    seen: RefCell<Seen>,
    next_cb: Cell<u64>,
}

const GLOBAL: [&str; 4] = [
    "vkEnumerateInstanceExtensionProperties",
    "vkEnumerateInstanceVersion",
    "vkCreateInstance",
    "vkEnumerateInstanceLayerProperties",
];
const INSTANCE_LEVEL: [&str; 7] = [
    "vkDestroyInstance",
    "vkEnumeratePhysicalDevices",
    "vkGetPhysicalDeviceProperties",
    "vkEnumerateDeviceExtensionProperties",
    "vkCreateDevice",
    "vkGetDeviceProcAddr",
    "vkGetInstanceProcAddr",
];
const DEVICE_LEVEL: [&str; 8] = [
    "vkDestroyDevice",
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
        FakeHost { mem, available: true, seen: RefCell::default(), next_cb: Cell::new(0x5000) }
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
                m.write_u32(i[0], make_api_version(0, 1, 4, 300)).unwrap();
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
            "vkGetPhysicalDeviceProperties" => {
                m.write_u32(i[1], make_api_version(0, 1, 4, 300)).unwrap();
                0
            }
            "vkEnumerateDeviceExtensionProperties" => {
                self.extensions(&["VK_KHR_swapchain", "VK_KHR_external_memory_fd"], i[2], i[3])
            }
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
            other => {
                seen.destroyed.push(other);
                0
            }
        }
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
    assert_eq!(m.read_u32(count), Ok(2), "surface and properties2; win32_surface waits for slice 3");
    let props = m.zeroed(260 * 2);
    assert_eq!(vk(call(&e, &h, "vkEnumerateInstanceExtensionProperties", &[0, count, props])), 0);
    assert_eq!(names(&m, count, props), ["VK_KHR_surface", "VK_KHR_get_physical_device_properties2"]);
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
    assert_eq!(m.read_u32(v), Ok(make_api_version(0, 1, 3, 275)));
    let props = m.zeroed(824);
    call(&e, &h, "vkGetPhysicalDeviceProperties", &[PHYSICAL, props]).unwrap();
    assert_eq!(m.read_u32(props), Ok(make_api_version(0, 1, 3, 275)));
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
fn create_instance_refusals() {
    let m = FakeMemory::new();
    let e = Engine::new();
    let h = FakeHost::new(&m);
    let out = m.zeroed(8);
    let hidden = instance_info(&m, &["VK_EXT_debug_utils"], 0);
    assert_eq!(vk(call(&e, &h, "vkCreateInstance", &[hidden, 0, out])), result::ERROR_EXTENSION_NOT_PRESENT);
    let win32 = instance_info(&m, &["VK_KHR_win32_surface"], 0);
    assert_eq!(vk(call(&e, &h, "vkCreateInstance", &[win32, 0, out])), result::ERROR_EXTENSION_NOT_PRESENT);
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
    assert_eq!(gipa(INSTANCE, "vkCreateWin32SurfaceKHR"), 0, "slice 3");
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
    // Device extensions: the fd one is hidden.
    let count = m.zeroed(4);
    assert_eq!(vk(call(&e, &h, "vkEnumerateDeviceExtensionProperties", &[PHYSICAL, 0, count, 0])), 0);
    assert_eq!(m.read_u32(count), Ok(1));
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
    // Destroying the device forgets its queues.
    call(&e, &h, "vkDestroyDevice", &[DEVICE, 0]).unwrap();
    assert!(call(&e, &h, "vkQueueWaitIdle", &[QUEUE]).is_err());
    call(&e, &h, "vkDestroyInstance", &[INSTANCE, 0]).unwrap();
    assert!(call(&e, &h, "vkEnumeratePhysicalDevices", &[INSTANCE, count, 0]).is_err());
}
