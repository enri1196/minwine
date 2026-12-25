//! The converter between a 32-bit program's memory and a fake driver. The
//! program's structures are lists of 4-byte words, a 64-bit member low word
//! first; the driver's are read at their x86-64 offsets.

use std::cell::RefCell;

use nt_types::vulkan::x86::{by_name, passes};
use nt_types::vulkan::{BLOCK_SLOTS, COMMANDS, Dispatch, command, command_index};

use super::{Error, Handles, call, pool_key, refused_parts};
use crate::dispatch::DispatchError;
use crate::engine::CallError;
use crate::memory::fake::FakeMemory;
use crate::memory::{Fault, HostScratch, Memory, Scratch};

const FAULT: Error = Error::Call(CallError::Fault);
const UNKNOWN_HANDLE: Error = Error::Call(CallError::Dispatch(DispatchError::UnknownHandle));

const INSTANCE: u64 = 0x7F00_0000_1000;
const PHYSICAL: u64 = 0x7F00_0000_2000;
const DEVICE: u64 = 0x7F00_0000_3000;
const QUEUE: u64 = 0x7F00_0000_4000;
const BUFFER: u64 = 0x7F00_0000_5000;
const POOL: u64 = 0xDEAD_0000_0009;

/// The handle table as the runtime's: values from 0x10 on, and parents.
#[derive(Default)]
pub(crate) struct Table {
    /// Kind, handle, parent, value.
    entries: RefCell<Vec<(Dispatch, u64, u64, u32)>>,
    next: std::cell::Cell<u32>,
    full: std::cell::Cell<bool>,
}

impl Table {
    pub(crate) fn value(&self, kind: Dispatch, handle: u64) -> Option<u32> {
        self.entries.borrow().iter().find(|e| (e.0, e.1) == (kind, handle)).map(|e| e.3)
    }

    /// Adds an entry the way a call would.
    fn with(self, kind: Dispatch, handle: u64, parent: u64) -> Table {
        self.to_program(kind, handle, parent).unwrap();
        self
    }

    fn all() -> Table {
        Table::default()
            .with(Dispatch::Instance, INSTANCE, 0)
            .with(Dispatch::PhysicalDevice, PHYSICAL, INSTANCE)
            .with(Dispatch::Device, DEVICE, PHYSICAL)
            .with(Dispatch::Queue, QUEUE, DEVICE)
            .with(Dispatch::Global, pool_key(DEVICE, POOL), DEVICE)
            .with(Dispatch::CommandBuffer, BUFFER, pool_key(DEVICE, POOL))
    }

    fn v(&self, kind: Dispatch, handle: u64) -> u64 {
        self.value(kind, handle).unwrap().into()
    }
}

impl Handles for Table {
    fn to_driver(&self, kind: Dispatch, value: u32) -> Option<u64> {
        self.entries.borrow().iter().find(|e| (e.0, e.3) == (kind, value)).map(|e| e.1)
    }

    fn to_program(&self, kind: Dispatch, handle: u64, parent: u64) -> Option<u32> {
        assert_ne!(handle, 0);
        if let Some(v) = self.value(kind, handle) {
            return Some(v);
        }
        if self.full.get() {
            return None;
        }
        self.next.set(self.next.get() + 0x10);
        self.entries.borrow_mut().push((kind, handle, parent, self.next.get()));
        Some(self.next.get())
    }

    fn forget(&self, kind: Dispatch, handle: u64) {
        let mut gone = vec![(kind, handle)];
        while let Some((kind, handle)) = gone.pop() {
            self.entries.borrow_mut().retain(|e| (e.0, e.1) != (kind, handle));
            gone.extend(self.entries.borrow().iter().filter(|e| e.2 == handle).map(|e| (e.0, e.1)));
        }
    }
}

struct Program {
    mem: FakeMemory,
    handles: Table,
}

impl Program {
    fn new() -> Program {
        Program { mem: FakeMemory::new(), handles: Table::all() }
    }

    /// The address of a structure of these words.
    fn put(&self, words: &[u32]) -> u32 {
        self.mem.map(&words.iter().flat_map(|w| w.to_le_bytes()).collect::<Vec<_>>()) as u32
    }

    fn cstr(&self, s: &str) -> u32 {
        self.mem.cstr(s) as u32
    }

    fn words(&self, at: u32, n: usize) -> Vec<u32> {
        (0..n as u64).map(|i| r32(&self.mem, u64::from(at) + 4 * i)).collect()
    }

    fn device(&self) -> u64 {
        self.handles.v(Dispatch::Device, DEVICE)
    }

    fn call(
        &self,
        name: &str,
        args: &[u64],
        mut driver: impl FnMut(&dyn Memory, &str, &[u64]) -> u64,
    ) -> Result<u64, Error> {
        let mut block = [0; BLOCK_SLOTS];
        block[..args.len()].copy_from_slice(args);
        let mut next = |m: &dyn Memory, s: &mut dyn Scratch, i: u16, b: &[u64; BLOCK_SLOTS]| {
            // Whatever `next` is, it may allocate and write what it allocated.
            let own = s.alloc(16);
            w64(m, own + 8, 7);
            assert_eq!(r64(s, own + 8), 7);
            Ok(driver(m, command(i).unwrap().name, b))
        };
        call(&mut next, &self.mem, &mut HostScratch::new(), &self.handles, command_index(name).unwrap(), &block)
    }

    /// A call that must fail before the driver sees it.
    fn refused(&self, name: &str, args: &[u64]) -> Error {
        self.call(name, args, |_, name, _| panic!("{name} reached the driver")).unwrap_err()
    }
}

fn r32(m: &dyn Memory, at: u64) -> u32 {
    m.read_u32(at).unwrap()
}

fn r64(m: &dyn Memory, at: u64) -> u64 {
    m.read_u64(at).unwrap()
}

fn w32(m: &dyn Memory, at: u64, v: u32) {
    m.write_u32(at, v).unwrap();
}

fn w64(m: &dyn Memory, at: u64, v: u64) {
    m.write_u64(at, v).unwrap();
}

fn text(m: &dyn Memory, at: u64) -> String {
    String::from_utf8(m.read_cstr(at, 256).unwrap()).unwrap()
}

/// The `sType` of each node of the chain of the structure at `at`.
fn chain(m: &dyn Memory, at: u64) -> Vec<u32> {
    let mut p = r64(m, at + 8);
    let mut all = Vec::new();
    while p != 0 {
        all.push(r32(m, p));
        p = r64(m, p + 8);
    }
    all
}

#[test]
fn an_instance_is_created_and_destroyed() {
    let p = Program { mem: FakeMemory::new(), handles: Table::default() };
    let app = p.put(&[0, 0, p.cstr("game"), 3, p.cstr("engine"), 4, 0x40_3000]);
    let names = p.put(&[p.cstr("VK_KHR_surface"), p.cstr("VK_KHR_win32_surface")]);
    // VkValidationFeaturesEXT, two arrays that are the same in both.
    let chained = p.put(&[1_000_247_000, 0, 1, p.put(&[2]), 0, 0]);
    let info = p.put(&[1, chained, 0, app, 0, 0, 2, names]);
    let out = p.put(&[0xCCCC_CCCC, 0xCCCC_CCCC]);
    let create = || {
        p.call("vkCreateInstance", &[info.into(), 0x1234, out.into()], |m, name, a| {
            assert_eq!(name, "vkCreateInstance");
            assert_eq!(a[1], 0, "no allocator");
            assert_eq!((r32(m, a[0]), chain(m, a[0])), (1, vec![1_000_247_000]));
            let features = r64(m, a[0] + 8);
            assert_eq!((r32(m, features + 16), r32(m, r64(m, features + 24))), (1, 2));
            let app = r64(m, a[0] + 24);
            assert_eq!((text(m, r64(m, app + 16)), r32(m, app + 24)), ("game".into(), 3));
            assert_eq!((text(m, r64(m, app + 32)), r32(m, app + 44)), ("engine".into(), 0x40_3000));
            assert_eq!((r32(m, a[0] + 48), r32(m, a[0] + 32)), (2, 0));
            assert_eq!(text(m, r64(m, r64(m, a[0] + 56) + 8)), "VK_KHR_win32_surface");
            w64(m, a[2], INSTANCE);
            0
        })
    };
    assert_eq!(create(), Ok(0));
    let value = p.handles.value(Dispatch::Instance, INSTANCE).unwrap();
    assert_eq!(p.words(out, 2), [value, 0xCCCC_CCCC], "4 bytes and no more");
    assert_eq!(p.handles.entries.borrow()[0].2, 0, "an instance has no parent");

    // Two physical devices in the two calls, and one array too short.
    let two = |m: &dyn Memory, _: &str, a: &[u64]| {
        assert_eq!(a[0], INSTANCE);
        let n = if a[2] == 0 { 2 } else { r32(m, a[1]).min(2) };
        for i in 0..u64::from(if a[2] == 0 { 0 } else { n }) {
            w64(m, a[2] + 8 * i, PHYSICAL + i);
        }
        w32(m, a[1], n);
        if n < 2 { 5 } else { 0 }
    };
    let (count, list) = (p.put(&[9]), p.put(&[0xAAAA_AAAA; 4]));
    let args = |list: u32| [value.into(), u64::from(count), list.into()];
    assert_eq!(p.call("vkEnumeratePhysicalDevices", &args(0), two), Ok(0));
    assert_eq!(p.words(count, 1), [2]);
    w32(&p.mem, count.into(), 1);
    assert_eq!(p.call("vkEnumeratePhysicalDevices", &args(list), two), Ok(5), "VK_INCOMPLETE");
    assert_eq!(p.words(list, 2)[1], 0xAAAA_AAAA);
    w32(&p.mem, count.into(), 4);
    assert_eq!(p.call("vkEnumeratePhysicalDevices", &args(list), two), Ok(0));
    let values = [PHYSICAL, PHYSICAL + 1].map(|h| p.handles.value(Dispatch::PhysicalDevice, h).unwrap());
    assert_eq!(p.words(list, 4), [values[0], values[1], 0xAAAA_AAAA, 0xAAAA_AAAA], "only what there is");

    let r = p.call("vkDestroyInstance", &[value.into(), 0x1234], |_, _, a| {
        assert!(p.handles.entries.borrow().is_empty(), "forgotten, its devices too, before the driver frees it");
        assert_eq!(a[..2], [INSTANCE, 0]);
        0
    });
    assert_eq!(r, Ok(0));
    assert_eq!(p.refused("vkDestroyInstance", &[value.into(), 0]), UNKNOWN_HANDLE);

    // No value left: the driver's instance goes again.
    p.handles.full.set(true);
    let mut seen = Vec::new();
    let r = p.call("vkCreateInstance", &[info.into(), 0, out.into()], |m, name, a| {
        seen.push((name.to_string(), a[0]));
        if name == "vkCreateInstance" {
            w64(m, a[2], INSTANCE);
        }
        0
    });
    assert_eq!(r, Ok(0xFFFF_FFFF), "VK_ERROR_OUT_OF_HOST_MEMORY");
    assert_eq!(seen[1..], [("vkDestroyInstance".to_string(), INSTANCE)]);
}

#[test]
fn a_device_and_its_queues() {
    let p = Program::new();
    let priorities = p.put(&[1f32.to_bits()]);
    let queues = p.put(&[2, 0, 0, 3, 1, priorities, 2, 0, 0, 4, 1, priorities]);
    // VkPhysicalDeviceFeatures2 and, behind it, VkDeviceGroupDeviceCreateInfo.
    let physical = p.handles.v(Dispatch::PhysicalDevice, PHYSICAL);
    let group = p.put(&[1_000_070_001, 0, 1, p.put(&[physical as u32])]);
    let mut features = vec![1_000_059_000, group];
    features.extend([1; 55]);
    let info = p.put(&[3, p.put(&features), 0, 2, queues, 0, 0, 1, p.put(&[p.cstr("VK_KHR_swapchain")]), 0]);
    let out = p.put(&[0]);
    p.handles.forget(Dispatch::Device, DEVICE);
    let r = p.call("vkCreateDevice", &[physical, info.into(), 0, out.into()], |m, _, a| {
        assert_eq!(a[0], PHYSICAL);
        assert_eq!(chain(m, a[1]), [1_000_059_000, 1_000_070_001]);
        let features = r64(m, a[1] + 8);
        assert_eq!((r32(m, features + 16), r32(m, features + 16 + 54 * 4)), (1, 1));
        let group = r64(m, features + 8);
        assert_eq!(r64(m, r64(m, group + 24)), PHYSICAL, "a handle in an array");
        let queues = r64(m, a[1] + 24);
        assert_eq!((r32(m, queues + 20), r32(m, queues + 40 + 20)), (3, 4), "an array of structures");
        assert_eq!(r32(m, r64(m, queues + 40 + 32)), 1f32.to_bits());
        assert_eq!(text(m, r64(m, r64(m, a[1] + 56))), "VK_KHR_swapchain");
        w64(m, a[3], DEVICE);
        0
    });
    assert_eq!(r, Ok(0));
    let device = p.words(out, 1)[0];
    assert_eq!(p.handles.to_driver(Dispatch::Device, device), Some(DEVICE));
    assert!(p.handles.entries.borrow().iter().any(|e| e.1 == DEVICE && e.2 == PHYSICAL));
    let r = p.call("vkGetDeviceQueue", &[device.into(), 3, 0, out.into()], |m, _, a| {
        assert_eq!(a[..3], [DEVICE, 3, 0]);
        w64(m, a[3], QUEUE);
        0
    });
    assert_eq!((r, p.words(out, 1)[0]), (Ok(0), p.handles.value(Dispatch::Queue, QUEUE).unwrap()));
    assert!(p.handles.entries.borrow().iter().any(|e| e.1 == QUEUE && e.2 == DEVICE));
}

#[test]
fn memory_buffers_and_images() {
    let p = Program::new();
    let out = p.put(&[0, 0]);
    let flags = p.put(&[1_000_060_000, 0, 2, 0]);
    let info = p.put(&[5, flags, 0x10, 1, 7, 0]);
    let r = p.call("vkAllocateMemory", &[p.device(), info.into(), 0, out.into()], |m, _, a| {
        assert_eq!((r64(m, a[1] + 16), r32(m, a[1] + 24)), (0x1_0000_0010, 7));
        assert_eq!(chain(m, a[1]), [1_000_060_000]);
        w64(m, a[3], 0xABCD_0000_0001);
        0
    });
    assert_eq!((r, p.words(out, 2)), (Ok(0), vec![1, 0xABCD]), "a 64-bit handle is the program's own memory's");

    // vkMapMemory: device, memory, offset, size, flags, ppData.
    let map = |address: u64| {
        w64(&p.mem, out.into(), 0x5555_5555_5555_5555);
        p.call("vkMapMemory", &[p.device(), 0xABCD_0000_0001, 0, u64::MAX, 0, out.into()], |m, _, a| {
            assert_eq!((a[1], a[3]), (0xABCD_0000_0001, u64::MAX));
            w64(m, a[5], address);
            0
        })
    };
    assert_eq!(map(0x1234_0000), Ok(0));
    assert_eq!(p.words(out, 2), [0x1234_0000, 0x5555_5555]);
    assert_eq!(map(0x7F00_1234_0000), Err(Error::AddressTooHigh));
    assert_eq!(p.words(out, 2), [0x5555_5555, 0x5555_5555]);

    // VkBufferCreateInfo: size at 16, the queue families last.
    let info = p.put(&[12, 0, 0, 0, 0x100, 0, 0x80, 1, 2, p.put(&[4, 5])]);
    let r = p.call("vkCreateBuffer", &[p.device(), info.into(), 0, out.into()], |m, _, a| {
        assert_eq!((r64(m, a[1] + 24), r32(m, a[1] + 32), r32(m, a[1] + 40)), (0x100, 0x80, 2));
        assert_eq!(r32(m, r64(m, a[1] + 48) + 4), 5);
        0
    });
    assert_eq!(r, Ok(0));
    let mut image = [0u32; 17];
    (image[0], image[4], image[5], image[14], image[15]) = (14, 44, 640, 1, p.put(&[9]));
    image[16] = 8;
    let info = p.put(&image);
    let r = p.call("vkCreateImage", &[p.device(), info.into(), 0, out.into()], |m, _, a| {
        assert_eq!((r32(m, a[1] + 24), r32(m, a[1] + 28)), (44, 640));
        assert_eq!((r32(m, a[1] + 64), r32(m, r64(m, a[1] + 72)), r32(m, a[1] + 80)), (1, 9, 8));
        0
    });
    assert_eq!(r, Ok(0));
}

/// The words of a VkGraphicsPipelineCreateInfo with one stage.
fn pipeline(stages: u32, states: [u32; 9]) -> Vec<u32> {
    let mut w = vec![28, 0, 0, 1, stages];
    w.extend(states);
    w.extend([0x11, 0, 0x22, 0, 3, 0, 0x33, 0, u32::MAX, 0]);
    w
}

#[test]
fn pipelines() {
    let p = Program::new();
    // Specialization constants: a size_t in each entry, one for the data.
    let entries = p.put(&[1, 0, 4, 2, 4, 8]);
    let data = p.put(&[10, 20, 30]);
    let constants = p.put(&[2, entries, 12, data]);
    let stage = |bit: u32| [18, 0, 0, bit, 0x77, 0x1, p.cstr("main"), constants];
    let stages = p.put(&stage(1));
    let raster = p.put(&[23, 0, 0, 0, 0, 2, 0, 0, 0, 0, 0, 0, 0]);
    let input = p.put(&[19, 0, 0, 0, 0, 0, 0]);
    let assembly = p.put(&[20, 0, 0, 3, 0]);
    let garbage = 0xBAD0_0000;
    let (viewport, blend) = (p.put(&[22, 0, 0, 1, 0, 1, 0]), p.put(&[26, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]));
    let multisample = p.put(&[24, 0, 0, 1, 0, 0, 0, 0, 0]);
    let dynamic = p.put(&[27, 0, 0, 1, p.put(&[1_000_377_001])]);
    let out = p.put(&[0; 4]);
    let run = |info: u32, n: u32, check: &dyn Fn(&dyn Memory, u64)| {
        let args = [p.device(), 0, n.into(), info.into(), 0, out.into()];
        p.call("vkCreateGraphicsPipelines", &args, |m, _, a| {
            assert_eq!(a[2], u64::from(n));
            check(m, a[3]);
            0
        })
    };
    // No tessellation: that state is not read, whatever it is. The depth
    // state is not one either.
    let info = pipeline(stages, [input, assembly, garbage, viewport, raster, multisample, stages, blend, 0]);
    let r = run(p.put(&info), 1, &|m, i| {
        let stage = r64(m, i + 24);
        assert_eq!(
            (r32(m, stage + 20), r64(m, stage + 24), text(m, r64(m, stage + 32))),
            (1, 0x1_0000_0077, "main".into())
        );
        let c = r64(m, stage + 40);
        assert_eq!((r32(m, c), r64(m, c + 16), r32(m, r64(m, c + 24) + 8)), (2, 12, 30));
        let e = r64(m, c + 8);
        assert_eq!((r32(m, e + 16), r32(m, e + 20), r64(m, e + 24)), (2, 4, 8), "the second entry");
        let states: Vec<u32> =
            (0..9).map(|k| r64(m, i + 32 + 8 * k)).map(|s| if s == 0 { 0 } else { r32(m, s) }).collect();
        assert_eq!(states, [19, 20, 0, 22, 23, 24, 0, 26, 0]);
        assert_eq!((r64(m, i + 104), r64(m, i + 112), r32(m, i + 120)), (0x11, 0x22, 3));
        assert_eq!((r64(m, i + 128), r32(m, i + 136)), (0x33, u32::MAX));
    });
    assert_eq!(r, Ok(0));

    // Rasterization off: neither are the four that follow it.
    let off = p.put(&[23, 0, 0, 0, 1, 2, 0, 0, 0, 0, 0, 0, 0]);
    let info = pipeline(stages, [input, assembly, 0, viewport, off, multisample, garbage, blend, 0]);
    let twice = [info.clone(), info].concat();
    let r = run(p.put(&twice), 2, &|m, i| {
        for i in [i, i + 144] {
            assert_eq!((r32(m, i), r64(m, i + 56), r64(m, i + 72), r64(m, i + 88)), (28, 0, 0, 0));
            assert_ne!(r64(m, i + 64), 0);
        }
    });
    assert_eq!(r, Ok(0));
    // Unless it is dynamic.
    let info = pipeline(stages, [input, assembly, 0, viewport, off, multisample, 0, blend, dynamic]);
    let r = run(p.put(&info), 1, &|m, i| assert_ne!(r64(m, i + 56), 0));
    assert_eq!(r, Ok(0));

    // A compute pipeline embeds its stage, with its own chain.
    let mut info = vec![29, 0, 0, 0];
    let size = p.put(&[1_000_225_001, 0, 32]);
    info.extend([18, size, 0, 0x20, 0x77, 0, p.cstr("main"), constants]);
    info.extend([0x44, 0, 0, 0, 0, 0]);
    info.splice(2..4, [0]);
    // sType, pNext, flags, (padding), stage at 16.
    info.insert(3, 0);
    let args = [p.device(), 0, 1, p.put(&info).into(), 0, out.into()];
    let r = p.call("vkCreateComputePipelines", &args, |m, _, a| {
        let i = a[3];
        assert_eq!((r32(m, i + 24), chain(m, i + 24), r32(m, i + 44)), (18, vec![1_000_225_001], 0x20));
        assert_eq!((r64(m, r64(m, i + 64) + 16), r64(m, i + 72)), (12, 0x44));
        0
    });
    assert_eq!(r, Ok(0));
}

#[test]
fn command_buffers_and_submission() {
    let p = Program::new();
    let out = p.put(&[0; 3]);
    let key = pool_key(DEVICE, POOL + 1);
    let r = p.call("vkCreateCommandPool", &[p.device(), p.put(&[39, 0, 2, 0]).into(), 0, out.into()], |m, _, a| {
        w64(m, a[3], POOL + 1);
        0
    });
    assert_eq!(r, Ok(0));
    assert!(p.handles.entries.borrow().iter().any(|e| (e.0, e.1, e.2) == (Dispatch::Global, key, DEVICE)));

    let pool = POOL + 1;
    let info = p.put(&[40, 0, pool as u32, (pool >> 32) as u32, 0, 3]);
    let give = |m: &dyn Memory, name: &str, a: &[u64]| {
        if name == "vkAllocateCommandBuffers" {
            assert_eq!((r64(m, a[1] + 16), r32(m, a[1] + 28)), (pool, 3));
            for i in 0..3 {
                w64(m, a[2] + 8 * i, BUFFER + 0x10 + i);
            }
        }
        0
    };
    assert_eq!(p.call("vkAllocateCommandBuffers", &[p.device(), info.into(), out.into()], give), Ok(0));
    let buffers = p.words(out, 3);
    let handles = |v: &[u32]| v.iter().map(|&v| p.handles.to_driver(Dispatch::CommandBuffer, v)).collect::<Vec<_>>();
    assert_eq!(handles(&buffers), [0x10, 0x11, 0x12].map(|i| Some(BUFFER + i)));
    assert!(p.handles.entries.borrow().iter().any(|e| e.1 == BUFFER + 0x10 && e.2 == key), "they belong to the pool");

    // VkSubmitInfo: two wait semaphores, two buffers, a timeline chain.
    let queue = p.handles.v(Dispatch::Queue, QUEUE);
    let values = p.put(&[5, 0, 6, 0]);
    let timeline = p.put(&[1_000_207_003, 0, 2, values, 0, 0]);
    let submit = p.put(&[4, timeline, 2, p.put(&[1, 0, 2, 0]), p.put(&[8, 8]), 2, p.put(&buffers[..2]), 0, 0]);
    let r = p.call("vkQueueSubmit", &[queue, 1, submit.into(), 0x99], |m, _, a| {
        assert_eq!((a[0], a[1], a[3]), (QUEUE, 1, 0x99));
        let s = a[2];
        assert_eq!((r32(m, s + 16), r64(m, r64(m, s + 24) + 8), r32(m, r64(m, s + 32) + 4)), (2, 2, 8));
        assert_eq!((r32(m, s + 40), r64(m, r64(m, s + 48) + 8)), (2, BUFFER + 0x11));
        let t = r64(m, s + 8);
        assert_eq!((r32(m, t), r32(m, t + 16), r64(m, r64(m, t + 24) + 8)), (1_000_207_003, 2, 6));
        0
    });
    assert_eq!(r, Ok(0));
    // VkSubmitInfo2: the handle is in a structure of an array.
    let infos = p.put(&[1_000_314_006, 0, buffers[0], 1, 1_000_314_006, 0, buffers[2], 1]);
    let submit = p.put(&[1_000_314_004, 0, 0, 0, 0, 2, infos, 0, 0]);
    let r = p.call("vkQueueSubmit2", &[queue, 1, submit.into(), 0], |m, _, a| {
        let infos = r64(m, a[2] + 40);
        assert_eq!((r32(m, a[2] + 32), r64(m, infos + 32 + 16), r32(m, infos + 32 + 24)), (2, BUFFER + 0x12, 1));
        0
    });
    assert_eq!(r, Ok(0));

    // A primary buffer's pInheritanceInfo is ignored.
    let begin = p.put(&[42, 0, 1, 0xBAD0_0000]);
    let r = p.call("vkBeginCommandBuffer", &[buffers[0].into(), begin.into()], |m, _, a| {
        assert_eq!((a[0], r32(m, a[1] + 16), r64(m, a[1] + 24)), (BUFFER + 0x10, 1, 0));
        0
    });
    assert_eq!(r, Ok(0));
    let r = p.call("vkCmdExecuteCommands", &[buffers[0].into(), 1, u64::from(out) + 4], |m, _, a| {
        assert_eq!((a[0], r64(m, a[2])), (BUFFER + 0x10, BUFFER + 0x11));
        0
    });
    assert_eq!(r, Ok(0));

    // Freed one at a time, NULL among them, then with the pool.
    let some = p.put(&[buffers[0], 0]);
    let r = p.call("vkFreeCommandBuffers", &[p.device(), pool, 2, some.into()], |m, _, a| {
        assert_eq!((r64(m, a[3]), r64(m, a[3] + 8)), (BUFFER + 0x10, 0));
        assert_eq!(handles(&buffers)[0], None, "forgotten before the driver frees it");
        0
    });
    assert_eq!(r, Ok(0));
    assert_eq!(handles(&buffers), [None, Some(BUFFER + 0x11), Some(BUFFER + 0x12)]);
    assert_eq!(p.refused("vkEndCommandBuffer", &[buffers[0].into()]), UNKNOWN_HANDLE);
    assert_eq!(
        p.refused("vkQueueSubmit", &[queue, 1, p.put(&[4, 0, 0, 0, 0, 1, some, 0, 0]).into(), 0]),
        UNKNOWN_HANDLE
    );
    let r = p.call("vkDestroyCommandPool", &[p.device(), pool, 0x1234], |_, _, a| {
        assert_eq!((a[1], a[2]), (pool, 0));
        assert_eq!(handles(&buffers), [None, None, None]);
        0
    });
    assert_eq!(r, Ok(0));

    // A failure leaves NULLs; no value left frees what the driver made.
    let failed = p.call("vkAllocateCommandBuffers", &[p.device(), info.into(), out.into()], |_, _, _| 0xFFFF_FFFE);
    assert_eq!((failed, p.words(out, 3)), (Ok(0xFFFF_FFFE), vec![0; 3]));
    p.handles.full.set(true);
    let mut freed = Vec::new();
    let r = p.call("vkAllocateCommandBuffers", &[p.device(), info.into(), out.into()], |m, name, a| {
        if name == "vkFreeCommandBuffers" {
            freed = vec![a[0], a[1], a[2], r64(m, a[3] + 16)];
        }
        give(m, name, a)
    });
    assert_eq!(r, Ok(0xFFFF_FFFF));
    assert_eq!(freed, [DEVICE, pool, 3, BUFFER + 0x12]);
}

#[test]
fn a_command_that_passes_costs_no_scratch() {
    let p = Program::new();
    struct NoScratch;
    impl Memory for NoScratch {
        fn read(&self, _: u64, _: &mut [u8]) -> Result<(), Fault> {
            panic!()
        }
        fn write(&self, _: u64, _: &[u8]) -> Result<(), Fault> {
            panic!()
        }
    }
    impl Scratch for NoScratch {
        fn alloc(&mut self, _: usize) -> u64 {
            panic!()
        }
    }
    let run = |name: &str, args: &[u64]| {
        let mut block = [0; BLOCK_SLOTS];
        block[..args.len()].copy_from_slice(args);
        let mut got = [0; BLOCK_SLOTS];
        let mut next = |_: &dyn Memory, _: &mut dyn Scratch, _: u16, b: &[u64; BLOCK_SLOTS]| {
            got = *b;
            Ok(0xDEAD)
        };
        let i = command_index(name).unwrap();
        assert!(passes(i) || COMMANDS[usize::from(i)].ret == nt_types::vulkan::Ret::Ptr, "{name}");
        let r = call(&mut next, &p.mem, &mut NoScratch, &p.handles, i, &block);
        r.map(|r| (r, got[..args.len()].to_vec()))
    };
    let cb = p.handles.v(Dispatch::CommandBuffer, BUFFER);
    let bias = 1.5f32.to_bits().into();
    assert_eq!(run("vkCmdSetDepthBias", &[cb, bias, 0, 7]), Ok((0xDEAD, vec![BUFFER, bias, 0, 7])));
    assert_eq!(run("vkCmdDraw", &[cb, 3, 1, 0, 0]), Ok((0xDEAD, vec![BUFFER, 3, 1, 0, 0])));
    assert_eq!(run("vkCmdDraw", &[0, 3, 1, 0, 0]), Ok((0xDEAD, vec![0, 3, 1, 0, 0])), "NULL is next's to refuse");
    assert_eq!(run("vkCmdDraw", &[cb + 1, 3, 1, 0, 0]), Err(UNKNOWN_HANDLE));
    assert_eq!(run("vkCmdDraw", &[p.device(), 3, 1, 0, 0]), Err(UNKNOWN_HANDLE), "a device is no command buffer");
    assert_eq!(run("vkDestroyBuffer", &[p.device(), 5, 0x1234]), Ok((0xDEAD, vec![DEVICE, 5, 0])), "no allocator");
    assert_eq!(run("vkGetInstanceProcAddr", &[0, 0x1234]), Ok((0xDEAD, vec![0, 0x1234])));
    assert_eq!(run("vkEnumerateInstanceVersion", &[0x1234]), Ok((0xDEAD, vec![0x1234])));
}

#[test]
fn an_answer_changes_only_what_the_driver_changed() {
    let p = Program::new();
    let physical = p.handles.v(Dispatch::PhysicalDevice, PHYSICAL);
    // VkPhysicalDeviceProperties: minMemoryMapAlignment, a size_t, is in the
    // limits (x86-64: 296 + 304).
    let layout = by_name("VkPhysicalDeviceProperties").unwrap();
    let out = p.put(&vec![0xCCCC_CCCC; layout.size32 as usize / 4 + 1]);
    let size_t = layout.fields.iter().find(|f| f.kind == nt_types::vulkan::x86::Kind::Size).unwrap();
    let r = p.call("vkGetPhysicalDeviceProperties", &[physical, out.into()], |m, _, a| {
        w32(m, a[1], 0x40_2000);
        w64(m, a[1] + u64::from(size_t.at64), 0x1_0000_0000);
        0
    });
    assert_eq!(r, Ok(0));
    let after = p.words(out, layout.size32 as usize / 4 + 1);
    assert_eq!(after[0], 0x40_2000);
    assert_eq!(after[usize::from(size_t.at32) / 4], u32::MAX, "a size_t it cannot hold is the most it can");
    assert_eq!(after.iter().filter(|&&w| w == 0xCCCC_CCCC).count(), after.len() - 2);

    // An array of structures with chains, the count behind a pointer, and
    // one more than there are.
    let priority = p.put(&[&[1_000_388_001, 0][..], &[9; 17]].concat());
    let mut families = [0xCCCC_CCCC; 24];
    (families[0], families[1], families[8], families[9]) = (1_000_059_005, 0, 1_000_059_005, 0);
    (families[16], families[17]) = (1_000_059_005, priority);
    let (count, families) = (p.put(&[3]), p.put(&families));
    let args = [physical, count.into(), families.into()];
    let r = p.call("vkGetPhysicalDeviceQueueFamilyProperties2", &args, |m, _, a| {
        assert_eq!(chain(m, a[2] + 80), [1_000_388_001]);
        w32(m, a[2] + 16, 0xF);
        w32(m, a[2] + 40 + 20, 2);
        w32(m, a[2] + 80 + 20, 77);
        w32(m, a[1], 2);
        0
    });
    assert_eq!((r, p.words(count, 1)), (Ok(0), vec![2]));
    assert_eq!(p.words(families, 4), [1_000_059_005, 0, 0xF, 0xCCCC_CCCC]);
    assert_eq!(p.words(families + 32, 4), [1_000_059_005, 0, 0xCCCC_CCCC, 2]);
    assert_eq!(p.words(families + 64, 4), [1_000_059_005, priority, 0xCCCC_CCCC, 0xCCCC_CCCC], "past the answer");

    // A chain of answers, each its own.
    let vulkan11 = by_name("VkPhysicalDeviceVulkan12Features").unwrap();
    let mut words = vec![0xCCCC_CCCC; vulkan11.size32 as usize / 4];
    (words[0], words[1]) = (51, 0);
    let second = p.put(&words);
    let mut words = vec![0xCCCC_CCCC; 2 + 55];
    (words[0], words[1]) = (1_000_059_000, second);
    let first = p.put(&words);
    let r = p.call("vkGetPhysicalDeviceFeatures2", &[physical, first.into()], |m, _, a| {
        w32(m, a[1] + 16, 1);
        w32(m, r64(m, a[1] + 8) + 20, 1);
        0
    });
    assert_eq!(r, Ok(0));
    assert_eq!(p.words(first, 4), [1_000_059_000, second, 1, 0xCCCC_CCCC], "pNext stays the program's");
    assert_eq!(p.words(second, 5), [51, 0, 0xCCCC_CCCC, 1, 0xCCCC_CCCC]);

    // vkGetPipelineCacheData: a size_t in and out, the data as it is.
    let size = p.put(&[100, 0xCCCC_CCCC]);
    let r = p.call("vkGetPipelineCacheData", &[p.device(), 1, size.into(), 0x4000], |m, _, a| {
        assert_eq!((r64(m, a[2]), a[3]), (100, 0x4000));
        w64(m, a[2], 32);
        0
    });
    assert_eq!((r, p.words(size, 2)), (Ok(0), vec![32, 0xCCCC_CCCC]));

    // Device groups: a count and handles in a structure, both the driver's.
    let mut group = vec![0xCCCC_CCCC; by_name("VkPhysicalDeviceGroupProperties").unwrap().size32 as usize / 4];
    (group[0], group[1]) = (1_000_070_000, 0);
    let (count, group) = (p.put(&[1]), p.put(&group));
    let instance = p.handles.v(Dispatch::Instance, INSTANCE);
    let r = p.call("vkEnumeratePhysicalDeviceGroups", &[instance, count.into(), group.into()], |m, _, a| {
        assert_eq!(r64(m, a[2] + 24), 0, "what was in the program's array is no handle");
        w32(m, a[2] + 16, 1);
        w64(m, a[2] + 24, PHYSICAL);
        0
    });
    assert_eq!((r, p.words(group, 5)), (Ok(0), vec![1_000_070_000, 0, 1, physical as u32, 0xCCCC_CCCC]));
}

#[test]
fn bad_data_fails_the_call() {
    let p = Program::new();
    let out = p.put(&[0]);
    let create = |info: u32| p.refused("vkCreateBuffer", &[p.device(), info.into(), 0, out.into()]);
    assert_eq!(create(0xBAD0_0000), FAULT);
    assert_eq!(create(p.put(&[12, 0, 0])), FAULT, "the end of it is not there");
    let buffer = |next: u32| p.put(&[12, next, 0, 0, 0x100, 0, 0x80, 0, 0, 0]);
    assert_eq!(create(buffer(0xBAD0_0000)), FAULT);
    assert_eq!(create(buffer(p.put(&[0x7777_7777, 0]))), Error::UnknownStructure(0x7777_7777));
    // VkBufferCollectionCreateInfoFUCHSIA, whose size the registry does not
    // say.
    assert_eq!(create(buffer(p.put(&[1_000_366_000, 0]))), Error::UnknownStructure(1_000_366_000));
    assert_eq!(
        create(buffer(p.put(&[1_000_366_005, 0]))),
        Error::Unconverted("VkBufferCollectionBufferCreateInfoFUCHSIA")
    );
    // A chain that ends in itself, and structures that contain themselves.
    let node = p.put(&[1_000_072_000, 0, 1]);
    w32(&p.mem, u64::from(node) + 4, node);
    assert_eq!(create(buffer(node)), FAULT);
    // VkGraphicsPipelineShaderGroupsCreateInfoNV: groups in a chain of the
    // structure they are in.
    let groups = p.put(&[1_000_277_002, 0, 1, 0, 0, 0]);
    let group = p.put(&[1_000_277_001, groups, 0, 0, 0, 0]);
    w32(&p.mem, u64::from(groups) + 12, group);
    let mut info = pipeline(0, [0; 9]);
    (info[1], info[3]) = (groups, 0);
    let args = [p.device(), 0, 1, p.put(&info).into(), 0, out.into()];
    assert_eq!(p.refused("vkCreateGraphicsPipelines", &args), FAULT);

    // Counts the memory does not hold allocate nothing.
    let queue = p.handles.v(Dispatch::Queue, QUEUE);
    assert_eq!(p.refused("vkQueueSubmit", &[queue, 0xFFFF_FFFF, p.put(&[4; 9]).into(), 0]), FAULT);
    let n = p.put(&[0xFFFF_FFFF]);
    let instance = p.handles.v(Dispatch::Instance, INSTANCE);
    assert_eq!(p.refused("vkEnumeratePhysicalDevices", &[instance, n.into(), out.into()]), FAULT);
    assert_eq!(p.refused("vkEnumeratePhysicalDevices", &[instance, 0xBAD0_0000, out.into()]), FAULT);
    assert_eq!(p.refused("vkEnumeratePhysicalDevices", &[7, n.into(), out.into()]), UNKNOWN_HANDLE);
    let cb = p.handles.v(Dispatch::CommandBuffer, BUFFER);
    assert_eq!(p.refused("vkCreateXlibSurfaceKHR", &[instance]), Error::Unconverted("vkCreateXlibSurfaceKHR"));
    // NULL where the specification wants a pointer is next's to refuse.
    let r = p.call("vkBeginCommandBuffer", &[cb, 0], |_, _, a| u64::from(a[1] != 0));
    assert_eq!(r, Ok(0));
    let r = call(&mut |_, _, _, _| panic!(), &p.mem, &mut HostScratch::new(), &p.handles, u16::MAX, &[0; BLOCK_SLOTS]);
    assert!(matches!(r, Err(Error::Unconverted(_))));
    // An answer that cannot be written.
    let r = p.call("vkGetDeviceQueue", &[p.device(), 0, 0, u64::from(p.put(&[0])) + 2], |_, _, _| 0);
    assert_eq!(r, Err(FAULT));
}

/// A VkAccelerationStructureGeometryKHR of triangles at these addresses.
fn triangles(vertices: u64, indices: u64) -> Vec<u32> {
    let (v, i) = ([vertices as u32, (vertices >> 32) as u32], [indices as u32, (indices >> 32) as u32]);
    vec![1_000_150_006, 0, 0, 0xCC, 1_000_150_005, 0, 106, 0xCC, v[0], v[1], 12, 0, 99, 1, i[0], i[1], 0, 0, 1, 0xCC]
}

#[test]
fn acceleration_structures_on_the_device_and_the_host() {
    let p = Program::new();
    let far = 0x5_0000_0000u64;
    let build = |geometries: u32, pointers: u32, scratch: u64| {
        let scratch = [scratch as u32, (scratch >> 32) as u32];
        p.put(&[1_000_150_000, 0, 1, 4, 0, 0, 0, 0, 0x55, 0, 1, geometries, pointers, 0, scratch[0], scratch[1]])
    };
    let info = build(p.put(&triangles(far, far + 0x100)), 0, far + 0x200);
    let cb = p.handles.v(Dispatch::CommandBuffer, BUFFER);
    let ranges = p.put(&[p.put(&[1, 0, 0, 0])]);
    let args = [cb, 1, info.into(), ranges.into()];
    let r = p.call("vkCmdBuildAccelerationStructuresKHR", &args, |m, _, a| {
        let i = a[2];
        assert_eq!((r32(m, i + 16), r32(m, i + 20), r64(m, i + 40), r32(m, i + 48)), (1, 4, 0x55, 1));
        assert_eq!((r64(m, i + 64), r64(m, i + 72)), (0, far + 0x200), "a device address keeps its 64 bits");
        let g = r64(m, i + 56);
        assert_eq!((r32(m, g + 16), r32(m, g + 24), r32(m, g + 40)), (0, 1_000_150_005, 106));
        assert_eq!((r64(m, g + 48), r64(m, g + 56), r32(m, g + 64)), (far, 12, 99));
        assert_eq!((r32(m, g + 68), r64(m, g + 72), r32(m, g + 88)), (1, far + 0x100, 1));
        assert_eq!(r32(m, r64(m, a[3])), 1, "an array of pointers to ranges, which are the same in both");
        0
    });
    assert_eq!(r, Ok(0));
    // The same through ppGeometries.
    let info = build(0, p.put(&[p.put(&triangles(far, 0))]), 0);
    let sizes = p.put(&[1_000_150_020, 0, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC]);
    let count = p.put(&[1]);
    let query = |build_type: u64, info: u32, check: &dyn Fn(&dyn Memory, u64)| {
        let args = [p.device(), build_type, info.into(), count.into(), sizes.into()];
        p.call("vkGetAccelerationStructureBuildSizesKHR", &args, |m, _, a| {
            check(m, a[2]);
            w64(m, a[4] + 16, 0x1_0000_0001);
            0
        })
    };
    let r = query(1, info, &|m, i| assert_eq!(r64(m, r64(m, r64(m, i + 64)) + 48), far));
    assert_eq!((r, p.words(sizes, 6)), (Ok(0), vec![1_000_150_020, 0, 1, 1, 0xCC, 0xCC]));

    // Built on the host, it is a pointer: the other half is not the
    // program's to set.
    let info = build(p.put(&triangles(0xDEAD_0000_1234, 0)), 0, 0xDEAD_0000_5678);
    let r = query(0, info, &|m, i| {
        assert_eq!((r64(m, i + 72), r64(m, r64(m, i + 56) + 48)), (0x5678, 0x1234));
    });
    assert_eq!(r, Ok(0));
    // Instances behind an array of pointers.
    let instances = |of_pointers: u32| {
        let mut g = vec![0; 20];
        (g[0], g[2], g[4], g[6], g[8]) = (1_000_150_006, 2, 1_000_150_004, of_pointers, 0x4000);
        build(p.put(&g), 0, 0)
    };
    let ok = |m: &dyn Memory, i: u64| {
        let g = r64(m, i + 56);
        assert_eq!((r32(m, g + 24), r32(m, g + 40), r64(m, g + 48)), (1_000_150_004, r32(m, g + 40) & 1, 0x4000));
    };
    assert_eq!(query(0, instances(0), &ok), Ok(0));
    assert_eq!(query(1, instances(1), &ok), Ok(0), "device addresses are 8 bytes in both");
    let Err(Error::Unconverted(part)) = query(0, instances(1), &|_, _| panic!()) else { panic!() };
    assert!(refused_parts().iter().any(|r| r.0 == part), "{part}");
    // A type no registry has.
    let mut g = triangles(0, 0);
    g[2] = 77;
    let r = query(1, build(p.put(&g), 0, 0), &|_, _| panic!());
    assert_eq!(r, Err(Error::Unconverted("VkAccelerationStructureGeometryDataKHR")));
}

#[test]
fn win32_handles_and_objects() {
    let p = Program::new();
    let instance = p.handles.v(Dispatch::Instance, INSTANCE);
    let out = p.put(&[0, 0xCC]);
    // hinstance and hwnd, the latter with its high bit set.
    let info = p.put(&[1_000_009_000, 0, 0, 0x40_0000, 0xFFFF_0123]);
    let r = p.call("vkCreateWin32SurfaceKHR", &[instance, info.into(), 0, out.into()], |m, _, a| {
        assert_eq!((r64(m, a[1] + 24), r64(m, a[1] + 32)), (0x40_0000, 0xFFFF_FFFF_FFFF_0123));
        0
    });
    assert_eq!(r, Ok(0));
    let info = p.put(&[1_000_073_003, 0, 0x77, 0, 2, 0]);
    let r = p.call("vkGetMemoryWin32HandleKHR", &[p.device(), info.into(), out.into()], |m, _, a| {
        assert_eq!((r64(m, a[1] + 16), r32(m, a[1] + 24)), (0x77, 2));
        w64(m, a[2], 0x144);
        0
    });
    assert_eq!((r, p.words(out, 2)), (Ok(0), vec![0x144, 0xCC]));
    // SECURITY_ATTRIBUTES in a chain, and a name.
    let security = p.put(&[12, 0x5000, 1]);
    let export = p.put(&[1_000_073_001, 0, security, 0x1000_0000, 0x6000]);
    let r =
        p.call("vkAllocateMemory", &[p.device(), p.put(&[5, export, 16, 0, 0, 0]).into(), 0, out.into()], |m, _, a| {
            let e = r64(m, a[1] + 8);
            assert_eq!((r32(m, e + 24), r64(m, e + 32)), (0x1000_0000, 0x6000));
            let s = r64(m, e + 16);
            assert_eq!((r64(m, s + 8), r32(m, s + 16)), (0x5000, 1));
            0
        });
    assert_eq!(r, Ok(0));

    // An object's handle in 64 bits: the driver's for a dispatchable one,
    // and as it is for the others.
    let name = p.cstr("mine");
    let named = |ty: u32, handle: u64| {
        let info = p.put(&[1_000_128_000, 0, ty, 0xCC, handle as u32, (handle >> 32) as u32, name, 0]);
        let mut seen = 0;
        p.call("vkSetDebugUtilsObjectNameEXT", &[p.device(), info.into()], |m, _, a| {
            assert_eq!((r32(m, a[1] + 16), text(m, r64(m, a[1] + 32))), (ty, "mine".into()));
            seen = r64(m, a[1] + 24);
            0
        })
        .map(|_| seen)
    };
    assert_eq!(named(3, p.device()), Ok(DEVICE));
    assert_eq!(named(6, p.handles.v(Dispatch::CommandBuffer, BUFFER)), Ok(BUFFER));
    assert_eq!(named(9, 0x1_0000_0002), Ok(0x1_0000_0002));
    assert_eq!(named(3, 0x9999), Err(UNKNOWN_HANDLE));
    let queue = p.handles.v(Dispatch::Queue, QUEUE);
    let r = p.call("vkSetPrivateData", &[p.device(), 4, queue, 0x33, 0x1_0000_0044], |_, _, a| {
        assert_eq!(a[..5], [DEVICE, 4, QUEUE, 0x33, 0x1_0000_0044]);
        0
    });
    assert_eq!(r, Ok(0));
}

#[test]
fn unions_strings_and_sizes_behind_plain_pointers() {
    let p = Program::new();
    // VkDescriptorGetInfoEXT: a sampler's handle, a buffer's address, none.
    let sampler = p.put(&[0x71, 0x72]);
    let address = p.put(&[1_000_316_003, 0, 0x1000, 0x5, 0x100, 0, 0, 0]);
    let get = |ty: u32, data: [u32; 2], check: &dyn Fn(&dyn Memory, u64)| {
        let info = p.put(&[1_000_316_004, 0, ty, 0xCC, data[0], data[1]]);
        p.call("vkGetDescriptorEXT", &[p.device(), info.into(), 32, 0x4000], |m, _, a| {
            assert_eq!((r32(m, a[1] + 16), a[2], a[3]), (ty, 32, 0x4000));
            check(m, r64(m, a[1] + 24));
            0
        })
    };
    assert_eq!(get(0, [sampler, 0xCC], &|m, d| assert_eq!(r64(m, d), 0x72_0000_0071)), Ok(0));
    let r = get(6, [address, 0xCC], &|m, d| {
        assert_eq!((r32(m, d), r64(m, d + 16), r64(m, d + 24)), (1_000_316_003, 0x5_0000_1000, 0x100));
    });
    assert_eq!(r, Ok(0));
    assert_eq!(get(1_000_150_000, [1, 2], &|_, d| assert_eq!(d, 0x2_0000_0001)), Ok(0));
    assert_eq!(get(5, [0, 0xCC], &|_, d| assert_eq!(d, 0, "a null descriptor")), Ok(0));
    // A token without data: whatever is there is ignored.
    let token = [1_000_572_011, 0, 5, 0xBAD0_0000, 0];
    let layout = p.put(&[1_000_572_006, 0, 0, 1, 16, 0, 0, 0, 1, p.put(&token)]);
    let args = [p.device(), layout.into(), 0, p.put(&[0, 0]).into()];
    let r = p.call("vkCreateIndirectCommandsLayoutEXT", &args, |m, _, a| {
        let t = r64(m, a[1] + 48);
        assert_eq!((r32(m, t), r32(m, t + 16), r64(m, t + 24)), (1_000_572_011, 5, 0));
        0
    });
    assert_eq!(r, Ok(0));

    // VkLayerSettingEXT: strings are pointers, the rest is not.
    let (text32, numbers) = (p.put(&[p.cstr("on")]), p.put(&[7]));
    let settings = p.put(&[1, 2, 7, 1, text32, 1, 2, 1, 1, numbers]);
    let chained = p.put(&[1_000_496_000, 0, 2, settings]);
    let info = p.put(&[1, chained, 0, 0, 0, 0, 0, 0]);
    let r = p.call("vkCreateInstance", &[info.into(), 0, p.put(&[0]).into()], |m, _, a| {
        let s = r64(m, r64(m, a[0] + 8) + 24);
        assert_eq!((r32(m, s + 16), text(m, r64(m, r64(m, s + 24)))), (7, "on".into()));
        assert_eq!((r32(m, s + 32 + 16), r32(m, r64(m, s + 32 + 24))), (1, 7));
        1 << 31
    });
    assert_eq!(r, Ok(1 << 31));

    // VkDisplayPropertiesKHR::displayName: the host's, which the program
    // cannot reach.
    let physical = p.handles.v(Dispatch::PhysicalDevice, PHYSICAL);
    let display = p.put(&[0xCC; 10]);
    let args = [physical, p.put(&[1]).into(), display.into()];
    let r = p.call("vkGetPhysicalDeviceDisplayPropertiesKHR", &args, |m, _, a| {
        w64(m, a[2], 0x99);
        w64(m, a[2] + 8, 0x7F00_1234_0000);
        0
    });
    assert_eq!((r, p.words(display, 4)), (Ok(0), vec![0x99, 0, 0, 0xCC]));

    // vkGetShaderInfoAMD: the statistics have two size_t.
    let layout = by_name("VkShaderStatisticsInfoAMD").unwrap();
    let (size, info) = (p.put(&[0]), p.put(&vec![0xCC; layout.size32 as usize / 4]));
    let ask = |have: u32, info: u32, what: u64| {
        w32(&p.mem, size.into(), have);
        let r = p.call("vkGetShaderInfoAMD", &[p.device(), 1, 1, what, size.into(), info.into()], |m, _, a| {
            if a[5] != 0 && r64(m, a[4]) < layout.size64.into() {
                w64(m, a[4], 0);
                return 5;
            }
            w64(m, a[4], layout.size64.into());
            if a[5] != 0 {
                w32(m, a[5], 0x1F);
                for f in layout.fields.iter().filter(|f| f.kind == nt_types::vulkan::x86::Kind::Size) {
                    w64(m, a[5] + u64::from(f.at64), 0x222);
                }
            }
            0
        });
        (r, p.words(size, 1)[0])
    };
    assert_eq!(ask(0, 0, 0), (Ok(0), layout.size32));
    assert_eq!(ask(layout.size32 - 1, info, 0), (Ok(5), 0), "too small: VK_INCOMPLETE");
    assert_eq!(ask(layout.size32, info, 0), (Ok(0), layout.size32));
    let words = p.words(info, layout.size32 as usize / 4);
    assert_eq!((words[0], words.iter().filter(|&&w| w == 0x222).count()), (0x1F, 2));
    assert_eq!(ask(8, 0, 1), (Ok(0), layout.size64), "the binary's size is the driver's");
}

/// What an update template and a push descriptor read from the program's own
/// memory is the same in both, so `vkUpdateDescriptorSetWithTemplate` passes.
/// The template itself has a size_t offset and stride.
#[test]
fn update_templates() {
    for n in ["VkDescriptorImageInfo", "VkDescriptorBufferInfo"] {
        assert!(by_name(n).is_none(), "{n}");
    }
    for n in ["vkUpdateDescriptorSetWithTemplate", "vkCmdPushDescriptorSetWithTemplate"] {
        assert!(passes(command_index(n).unwrap()), "{n}");
    }
    let p = Program::new();
    let entries = p.put(&[0, 0, 1, 6, 0x10, 24, 1, 0, 2, 1, 0x40, 16]);
    let info = p.put(&[1_000_085_000, 0, 0, 2, entries, 0, 0x88, 0, 0, 0, 0, 0, 0, 0]);
    let args = [p.device(), info.into(), 0, p.put(&[0, 0]).into()];
    let r = p.call("vkCreateDescriptorUpdateTemplate", &args, |m, _, a| {
        assert_eq!((r32(m, a[1] + 20), r64(m, a[1] + 40)), (2, 0x88));
        let second = r64(m, a[1] + 24) + 32;
        assert_eq!((r32(m, second), r32(m, second + 8), r32(m, second + 12)), (1, 2, 1));
        assert_eq!((r64(m, second + 16), r64(m, second + 24)), (0x40, 16));
        0
    });
    assert_eq!(r, Ok(0));
}

/// The parts of a converted command which are refused, one by one: each is an
/// error with a name, and nothing is added to them unseen.
#[test]
fn the_refused_parts_are_a_known_list() {
    let refused: Vec<_> = refused_parts().iter().map(|r| r.0).collect();
    assert_eq!(refused, ["VkAccelerationStructureGeometryInstancesDataKHR::arrayOfPointers in a host build"]);
}

/// Every command with arguments and structures that are mostly nonsense:
/// whatever the program passes, the answer is a result or an error.
#[test]
fn nonsense_never_panics() {
    let p = Program::new();
    let mut seed = 0x9E37_79B9_7F4A_7C15u64;
    let mut random = move || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };
    const WORDS: usize = 4096;
    let base = p.put(&[0; WORDS]);
    let values: Vec<u32> = p.handles.entries.borrow().iter().map(|e| e.3).collect();
    let (mut reached, mut failed) = (0, 0);
    for round in 0..8 {
        for i in 0..WORDS as u64 {
            let r = random();
            let pick = (r >> 32) as usize;
            let word = match r % 16 {
                0..5 => 0,
                5..8 => pick as u32 % 4,
                8..12 => base + pick as u32 % (4 * WORDS as u32),
                12 | 13 => nt_types::vulkan::x86::BY_STYPE[pick % nt_types::vulkan::x86::BY_STYPE.len()].0,
                14 => values[pick % values.len()],
                _ => pick as u32,
            };
            w32(&p.mem, u64::from(base) + 4 * i, word);
        }
        for (index, c) in COMMANDS.iter().enumerate() {
            let mut block = [0; BLOCK_SLOTS];
            for a in &mut block[..usize::from(c.params)] {
                *a = match random() % 8 {
                    0 => 0,
                    1 => random() % 8,
                    2 => random(),
                    _ => u64::from(base) + random() % (4 * WORDS as u64),
                };
            }
            // Its table is fresh, as a call may destroy the device.
            let handles = Table::all();
            if c.dispatch != Dispatch::Global {
                let entries = handles.entries.borrow();
                block[0] = entries.iter().find(|e| e.0 == c.dispatch).unwrap().3.into();
            }
            // The driver writes some handles above 4 GiB and small counts.
            let mut next = |m: &dyn Memory, _: &mut dyn Scratch, _: u16, b: &[u64; BLOCK_SLOTS]| {
                for (k, &a) in b[1..usize::from(c.params).max(1)].iter().enumerate() {
                    let v = if round % 2 == 0 { 3 } else { 0x7F00_0000_9000 + k as u64 };
                    let _ = m.write_u64(a, v);
                }
                Ok(0)
            };
            match call(&mut next, &p.mem, &mut HostScratch::new(), &handles, index as u16, &block) {
                Ok(_) => reached += 1,
                Err(_) => failed += 1,
            }
        }
    }
    assert!(reached > 500 && failed > 500, "{reached} reached the driver, {failed} did not");
}

/// Two devices may give their pools the same 64-bit handle.
#[test]
fn a_pool_is_its_devices() {
    const SECOND: u64 = DEVICE + 0x40;
    let p = Program::new();
    let second = p.handles.to_program(Dispatch::Device, SECOND, PHYSICAL).unwrap();
    let out = p.put(&[0, 0]);
    let mut buffers = Vec::new();
    for (device, buffer) in [(p.device(), BUFFER + 0x100), (second.into(), BUFFER + 0x200)] {
        let r = p.call("vkCreateCommandPool", &[device, p.put(&[39, 0, 0, 0]).into(), 0, out.into()], |m, _, a| {
            w64(m, a[3], 1);
            0
        });
        assert_eq!((r, p.words(out, 2)), (Ok(0), vec![1, 0]));
        let info = p.put(&[40, 0, 1, 0, 0, 1]);
        let r = p.call("vkAllocateCommandBuffers", &[device, info.into(), out.into()], |m, _, a| {
            assert_eq!(r64(m, a[1] + 16), 1, "the driver gets its own handle");
            w64(m, a[2], buffer);
            0
        });
        assert_eq!(r, Ok(0));
        buffers.push(p.words(out, 1)[0]);
    }
    let live = || [0, 1].map(|i| p.handles.to_driver(Dispatch::CommandBuffer, buffers[i]).is_some());
    assert_eq!(live(), [true, true]);
    assert_eq!(p.call("vkDestroyCommandPool", &[p.device(), 1, 0], |_, _, a| (a[1] != 1).into()), Ok(0));
    assert_eq!(live(), [false, true], "the other device's pool lives");
    // Nor does the end of one device take the other's.
    let r = p.call("vkCreateCommandPool", &[p.device(), p.put(&[39, 0, 0, 0]).into(), 0, out.into()], |m, _, a| {
        w64(m, a[3], 1);
        0
    });
    assert_eq!(r, Ok(0));
    assert_eq!(p.call("vkDestroyDevice", &[p.device(), 0], |_, _, _| 0), Ok(0));
    assert_eq!(live(), [false, true]);
    assert_eq!(p.call("vkDestroyDevice", &[second.into(), 0], |_, _, _| 0), Ok(0));
    assert_eq!(live(), [false, false]);
    // A pool that is NULL has nothing to forget.
    assert_eq!(Program::new().call("vkDestroyCommandPool", &[0x30, 0, 0], |_, _, _| 0), Ok(0));

    let keys: std::collections::HashSet<u64> =
        (0..64).flat_map(|d| (0..256).map(move |h| pool_key(DEVICE + 0x40 * d, h))).collect();
    assert_eq!(keys.len(), 64 * 256);
    assert!(keys.iter().all(|k| k >> 63 == 1), "no address of the driver's");
}

/// The driver would read the converted data after the call, so every command
/// that may be deferred is done in it.
#[test]
fn nothing_is_deferred() {
    use nt_types::vulkan::x86::{Kind, PLANS, Plan};
    const NOT_DEFERRED: u64 = 1_000_268_003;
    const COMPILE_REQUIRED: u64 = 1_000_297_000;
    let p = Program::new();
    let mut n = 0;
    for (c, plan) in COMMANDS.iter().zip(PLANS) {
        let Plan::Converts(fields, _) = plan else { continue };
        let Some(at) = fields.iter().position(|f| f.kind == Kind::Deferred) else { continue };
        let run = |operation: u64, answer: u64| {
            let mut args = vec![0; usize::from(c.params)];
            (args[0], args[at]) = (p.device(), operation);
            p.call(c.name, &args, |_, _, a| {
                assert_eq!(a[at], 0, "{}", c.name);
                answer
            })
        };
        assert_eq!(run(0x1_0000_0055, 0), Ok(NOT_DEFERRED), "{}", c.name);
        assert_eq!(run(0, 0), Ok(0), "{}: none was asked for", c.name);
        assert_eq!(run(0x55, 0xFFFF_FFFF), Ok(0xFFFF_FFFF), "{}: a failure stays one", c.name);
        assert_eq!(run(0x55, COMPILE_REQUIRED), Ok(COMPILE_REQUIRED), "{}", c.name);
        n += 1;
    }
    assert_eq!(n, 10);

    // "A deferred operation is created complete with an initial result value
    // of VK_SUCCESS": the driver's own never leaves that state, and it
    // answers for it.
    let operation = std::cell::Cell::new(None);
    let driver = |m: &dyn Memory, name: &str, a: &[u64]| match name {
        "vkCreateDeferredOperationKHR" => {
            operation.set(Some("complete"));
            w64(m, a[2], 0x77);
            0
        }
        "vkBuildAccelerationStructuresKHR" => {
            if a[1] == 0x77 {
                operation.set(Some("pending"));
            }
            0
        }
        _ => {
            assert_eq!((a[1], operation.get()), (0x77, Some("complete")), "{name}");
            0
        }
    };
    let out = p.put(&[0, 0]);
    assert_eq!(p.call("vkCreateDeferredOperationKHR", &[p.device(), 0, out.into()], driver), Ok(0));
    assert_eq!(p.words(out, 2), [0x77, 0]);
    assert_eq!(p.call("vkBuildAccelerationStructuresKHR", &[p.device(), 0x77, 0, 0, 0], driver), Ok(NOT_DEFERRED));
    for (name, says) in [
        ("vkDeferredOperationJoinKHR", "VK_SUCCESS: complete"),
        ("vkGetDeferredOperationResultKHR", "VK_SUCCESS"),
        ("vkGetDeferredOperationMaxConcurrencyKHR", "0: complete"),
        ("vkDestroyDeferredOperationKHR", ""),
    ] {
        assert_eq!(p.call(name, &[p.device(), 0x77, 0], driver), Ok(0), "{name}: {says}");
    }
}

/// `VkBaseOutStructure*`: the structure is the one its `sType` says.
#[test]
fn an_output_of_any_structure() {
    let p = Program::new();
    let info = p.put(&[1_000_269_001, 0, 0x99, 0]);
    let out = p.put(&[1_000_372_000, 0, 9, 9, 9, 9, 0xCCCC_CCCC]);
    let get = |out: u32| {
        p.call("vkGetPipelinePropertiesEXT", &[p.device(), info.into(), out.into()], |m, _, a| {
            assert_eq!((r32(m, a[1]), r64(m, a[1] + 16)), (1_000_269_001, 0x99));
            if a[2] != 0 {
                assert_eq!((r32(m, a[2]), r64(m, a[2] + 8)), (1_000_372_000, 0));
                m.write(a[2] + 16, b"0123456789abcdef").unwrap();
            }
            0
        })
    };
    assert_eq!(get(out), Ok(0));
    let text = [*b"0123", *b"4567", *b"89ab", *b"cdef"].map(u32::from_le_bytes);
    assert_eq!(p.words(out, 7), [&[1_000_372_000, 0][..], &text, &[0xCCCC_CCCC]].concat());
    assert_eq!(get(0), Ok(0));
    assert_eq!(get(p.put(&[0x7777_7777, 0])), Err(Error::UnknownStructure(0x7777_7777)));

    // The other one, with a structure behind the first.
    let name = "vkGetPhysicalDeviceQueueFamilyDataGraphEngineOperationPropertiesARM";
    let physical = p.handles.v(Dispatch::PhysicalDevice, PHYSICAL);
    let last = p.put(&[1_000_372_000, 0, 9, 9, 9, 9]);
    let first = p.put(&[1_000_372_000, last, 9, 9, 9, 9]);
    let r = p.call(name, &[physical, 3, 0, first.into()], |m, _, a| {
        assert_eq!(a[..3], [PHYSICAL, 3, 0]);
        w32(m, a[3] + 16, 1);
        w32(m, r64(m, a[3] + 8) + 28, 2);
        0
    });
    assert_eq!(r, Ok(0));
    assert_eq!(
        (p.words(first, 6), p.words(last, 6)),
        (vec![1_000_372_000, last, 1, 9, 9, 9], vec![1_000_372_000, 0, 9, 9, 9, 2],)
    );
}

/// `VkPerformanceValueINTEL`: neither the type nor the value means anything
/// before the call.
#[test]
fn a_union_the_driver_writes() {
    let p = Program::new();
    // UINT32 0, UINT64 1, FLOAT 2, BOOL 3, STRING 4.
    for before in [0, 1, 2, 3, 4, 0xCCCC_CCCC] {
        let out = p.put(&[before, 0xCCCC_CCCC, 0xCCCC_CCCC, 0xCCCC_CCCC]);
        let get = |ty: u32, value: u64| {
            w32(&p.mem, out.into(), before);
            w64(&p.mem, u64::from(out) + 8, 0xCCCC_CCCC_CCCC_CCCC);
            let r = p.call("vkGetPerformanceParameterINTEL", &[p.device(), 0, out.into()], |m, _, a| {
                w32(m, a[2], ty);
                if ty == 1 || ty == 4 {
                    w64(m, a[2] + 8, value);
                } else {
                    w32(m, a[2] + 8, value as u32);
                }
                0
            });
            r.map(|_| p.words(out, 4))
        };
        const C: u32 = 0xCCCC_CCCC;
        assert_eq!(get(1, 0), Ok(vec![1, C, 0, 0]), "from {before:#x}");
        assert_eq!(get(1, 0x5_0000_0000), Ok(vec![1, C, 0, 5]), "from {before:#x}");
        assert_eq!(get(1, 0xCCCC_CCCC_CCCC_CCCC), Ok(vec![1, C, C, C]), "from {before:#x}");
        assert_eq!(get(0, 0), Ok(vec![0, C, 0, C]), "from {before:#x}");
        assert_eq!(get(3, 0), Ok(vec![3, C, 0, C]), "from {before:#x}");
        assert_eq!(get(4, 0x4000), Ok(vec![4, C, 0x4000, C]), "from {before:#x}");
        assert_eq!(get(4, 0), Ok(vec![4, C, 0, C]), "from {before:#x}");
        assert_eq!(get(4, 0x7F00_0000_0000), Err(Error::AddressTooHigh), "from {before:#x}");
        // A failure that wrote nothing changes nothing.
        w32(&p.mem, out.into(), before);
        w64(&p.mem, u64::from(out) + 8, 0xCCCC_CCCC_CCCC_CCCC);
        let r = p.call("vkGetPerformanceParameterINTEL", &[p.device(), 0, out.into()], |_, _, _| 0xFFFF_FFFE);
        assert_eq!((r, p.words(out, 4)), (Ok(0xFFFF_FFFE), vec![before, C, C, C]));
    }
}

/// Which of a graphics pipeline's pointers may be anything, and which have to
/// be good.
#[test]
fn ignored_pipeline_states() {
    const BAD: u32 = 0xBAD0_0000;
    // The states in their order, and where they are for the driver.
    const VERTEX: usize = 0;
    const ASSEMBLY: usize = 1;
    const TESSELLATION: usize = 2;
    const VIEWPORT: usize = 3;
    const RASTER: usize = 4;
    const MULTISAMPLE: usize = 5;
    const DEPTH: usize = 6;
    const BLEND: usize = 7;
    let p = Program::new();
    let stage = |bit: u32| vec![18, 0, 0, bit, 0x77, 0, p.cstr("main"), 0];
    let stages = |bits: &[u32]| p.put(&bits.iter().flat_map(|&b| stage(b)).collect::<Vec<_>>());
    let good = [
        p.put(&[19, 0, 0, 0, 0, 0, 0]),
        p.put(&[20, 0, 0, 3, 0]),
        p.put(&[21, 0, 0, 3]),
        p.put(&[22, 0, 0, 1, 0, 1, 0]),
        p.put(&[23, 0, 0, 0, 0, 2, 0, 0, 0, 0, 0, 0, 0]),
        p.put(&[24, 0, 0, 1, 0, 0, 0, 0, 0]),
        p.put(&[&[25][..], &[0; 25]].concat()),
        p.put(&[26, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]),
    ];
    let off = p.put(&[23, 0, 0, 0, 1, 2, 0, 0, 0, 0, 0, 0, 0]);
    let dynamic = |state: u32| p.put(&[27, 0, 0, 2, p.put(&[0, state])]);
    let out = p.put(&[0, 0]);
    // Which states the driver gets when all are good but the one at `bad`.
    let run = |next: u32, flags: u32, bits: &[u32], raster: u32, dynamic: u32, bad: Option<usize>| {
        let mut states = [0; 9];
        states[..8].copy_from_slice(&good);
        (states[RASTER], states[8]) = (raster, dynamic);
        if let Some(bad) = bad {
            states[bad] = BAD;
        }
        let mut info = pipeline(stages(bits), states);
        (info[1], info[2], info[3]) = (next, flags, bits.len() as u32);
        let mut got = Vec::new();
        let args = [p.device(), 0, 1, p.put(&info).into(), 0, out.into()];
        p.call("vkCreateGraphicsPipelines", &args, |m, _, a| {
            got = (0..8).filter(|k| r64(m, a[3] + 32 + 8 * k) != 0).map(|k| k as usize).collect();
            0
        })
        .map(|_| got)
    };
    // The ones that may be bad, for a kind of pipeline.
    let ignored = |next: u32, flags: u32, bits: &[u32], raster: u32, dynamic: u32| {
        let all = run(next, flags, bits, raster, dynamic, None).unwrap();
        (0..8)
            .filter(|&k| match run(next, flags, bits, raster, dynamic, Some(k)) {
                Ok(got) => {
                    let without: Vec<_> = all.iter().copied().filter(|&g| g != k).collect();
                    assert_eq!(got, without, "{k}");
                    true
                }
                Err(e) => {
                    assert_eq!(e, FAULT, "{k}: a visible failure");
                    assert!(all.contains(&k), "{k}");
                    false
                }
            })
            .collect::<Vec<_>>()
    };
    let raster = good[RASTER];
    // What the render pass says about the last two is not known.
    assert_eq!(ignored(0, 0, &[1, 0x10], raster, 0), [TESSELLATION, DEPTH, BLEND]);
    assert_eq!(ignored(0, 0, &[1, 2, 4, 0x10], raster, 0), [DEPTH, BLEND]);
    assert_eq!(ignored(0, 0, &[0x40, 0x80, 0x10], raster, 0), [VERTEX, ASSEMBLY, TESSELLATION, DEPTH, BLEND]);
    assert_eq!(ignored(0, 0, &[1], off, 0), [TESSELLATION, VIEWPORT, MULTISAMPLE, DEPTH, BLEND]);
    assert_eq!(ignored(0, 0, &[1], off, dynamic(1_000_377_001)), [TESSELLATION, DEPTH, BLEND], "off is dynamic");
    assert_eq!(ignored(0, 0, &[1], raster, dynamic(1_000_352_000)), [VERTEX, TESSELLATION, DEPTH, BLEND]);

    // Pipeline libraries: the parts that this one has.
    let part = |flags: u32| p.put(&[1_000_320_002, 0, flags]);
    let but = |keep: &[usize]| (0..8).filter(|k| !keep.contains(k)).collect::<Vec<_>>();
    assert_eq!(ignored(part(1), 0x800, &[], raster, 0), but(&[VERTEX, ASSEMBLY]));
    assert_eq!(ignored(part(2), 0x800, &[1], raster, 0), but(&[VIEWPORT, RASTER]));
    assert_eq!(ignored(part(4), 0x800, &[0x10], raster, 0), but(&[MULTISAMPLE]));
    assert_eq!(ignored(part(8), 0x800, &[], raster, 0), but(&[MULTISAMPLE]));
    assert_eq!(run(part(4), 0x800, &[0x10], BAD, 0, None), Ok(vec![MULTISAMPLE, DEPTH]), "no rasterization state");
    // Linked from libraries, and a library that names no parts: none.
    let libraries = p.put(&[1_000_290_000, 0, 1, p.put(&[1, 0])]);
    assert_eq!(ignored(libraries, 0, &[], raster, 0), but(&[]));
    assert_eq!(ignored(0, 0x800, &[1], raster, 0), but(&[]));
    let flags2 = |flags: u32| p.put(&[1_000_470_005, 0, flags, 0]);
    assert_eq!(ignored(flags2(0x800), 0, &[1], raster, 0), but(&[]));
    assert_eq!(ignored(flags2(1), 0x800, &[1], raster, 0), [TESSELLATION, DEPTH, BLEND], "those flags are not used");
    let no_libraries = p.put(&[1_000_290_000, 0, 0, 0]);
    assert_eq!(ignored(no_libraries, 0, &[1], raster, 0), [TESSELLATION, DEPTH, BLEND]);

    // VkGraphicsShaderGroupCreateInfoNV has rules of its own, and the
    // pipeline's after it stay.
    let group = |bits: &[u32], vertex: u32, tessellation: u32| {
        let group = p.put(&[1_000_277_001, 0, bits.len() as u32, stages(bits), vertex, tessellation]);
        p.put(&[1_000_277_002, 0, 1, group, 0, 0])
    };
    let groups = |next: u32, dynamic: u32| run(next, 0, &[1], raster, dynamic, None).map(|got| got.len());
    assert_eq!(groups(group(&[1], good[VERTEX], BAD), 0), Ok(7));
    assert_eq!(groups(group(&[1, 2, 4], good[VERTEX], BAD), 0), Err(FAULT));
    assert_eq!(groups(group(&[1], BAD, 0), 0), Err(FAULT));
    assert_eq!(groups(group(&[0x80], BAD, BAD), 0), Ok(7), "a mesh group in a vertex pipeline");
    assert_eq!(groups(group(&[1], BAD, 0), dynamic(1_000_352_000)), Ok(6));

    // VkPipelineViewportShadingRateImageStateCreateInfoNV, behind the viewport
    // state.
    let palettes = |enable: u32, at: u32, dynamic: u32| {
        let rates = p.put(&[1_000_164_000, 0, enable, 2, at]);
        let mut states = [0; 9];
        states[..8].copy_from_slice(&good);
        (states[VIEWPORT], states[8]) = (p.put(&[22, rates, 0, 1, 0, 1, 0]), dynamic);
        let args = [p.device(), 0, 1, p.put(&pipeline(stages(&[1]), states)).into(), 0, out.into()];
        let mut got = Vec::new();
        p.call("vkCreateGraphicsPipelines", &args, |m, _, a| {
            let rates = r64(m, r64(m, a[3] + 32 + 8 * VIEWPORT as u64) + 8);
            assert_eq!((r32(m, rates), r32(m, rates + 20)), (1_000_164_000, 2));
            let list = r64(m, rates + 24);
            if list != 0 {
                got = (0..2).map(|i| (r32(m, list + 16 * i), r64(m, list + 16 * i + 8))).collect();
            }
            0
        })
        .map(|_| got)
    };
    let list = p.put(&[1, 0x4000, 3, 0x5000]);
    let both = Ok(vec![(1, 0x4000), (3, 0x5000)]);
    assert_eq!(palettes(1, list, 0), both);
    assert_eq!(palettes(1, BAD, 0), Err(FAULT));
    assert_eq!(palettes(1, BAD, dynamic(1_000_164_004)), Ok(vec![]));
    assert_eq!(palettes(0, BAD, 0), Ok(vec![]), "nothing reads them");
    assert_eq!(palettes(0, list, 0), both, "the enable may be dynamic");
}

/// Whole structures as bytes, written by hand from the C declarations for
/// both Windows ABIs: nothing here comes from the tables. A pointer is `P`,
/// and what it points to is compared on its own.
#[test]
fn bytes_by_hand() {
    const P: u8 = 0xEE;
    fn at<const N: usize>(m: &dyn Memory, addr: u64) -> [u8; N] {
        let mut b = [0; N];
        m.read(addr, &mut b).unwrap();
        b
    }
    // Hides the pointers at these offsets after a look at what they are.
    fn pointers<const N: usize>(mut b: [u8; N], offsets: &[usize]) -> ([u8; N], Vec<u64>) {
        let all = offsets.iter().map(|&o| {
            let p = u64::from_le_bytes(b[o..o + 8].try_into().unwrap());
            b[o..o + 8].fill(P);
            p
        });
        let all = all.collect();
        (b, all)
    }
    let p = Program::new();
    let bytes = |b: &[u8]| p.mem.map(b) as u32;
    let le = |v: u32| v.to_le_bytes();
    let out = p.put(&[0, 0]);

    // VkMemoryAllocateInfo { sType, pNext, allocationSize, memoryTypeIndex }
    // and VkMemoryDedicatedAllocateInfo { sType, pNext, image, buffer }.
    let dedicated = bytes(&[
        0x19, 0xBA, 0x9C, 0x3B, 0, 0, 0, 0, // sType 1000127001, pNext
        0x11, 0x12, 0x13, 0x14, 0x15, 0x16, 0x17, 0x18, // image
        0x21, 0x22, 0x23, 0x24, 0x25, 0x26, 0x27, 0x28, // buffer
    ]);
    let mut info = [
        5, 0, 0, 0, P, P, P, P, // sType, pNext
        0x31, 0x32, 0x33, 0x34, 0x35, 0x36, 0x37, 0x38, // allocationSize
        0x41, 0x42, 0x43, 0x44, 0xCC, 0xCC, 0xCC, 0xCC, // memoryTypeIndex, padding
    ];
    info[4..8].copy_from_slice(&le(dedicated));
    let r = p.call("vkAllocateMemory", &[p.device(), bytes(&info).into(), 0, out.into()], |m, _, a| {
        let (info, to) = pointers(at::<32>(m, a[1]), &[8]);
        assert_eq!(
            info,
            [
                5, 0, 0, 0, 0, 0, 0, 0, // sType, padding
                P, P, P, P, P, P, P, P, // pNext
                0x31, 0x32, 0x33, 0x34, 0x35, 0x36, 0x37, 0x38, // allocationSize
                0x41, 0x42, 0x43, 0x44, 0, 0, 0, 0, // memoryTypeIndex, padding
            ]
        );
        assert_eq!(
            at::<32>(m, to[0]),
            [
                0x19, 0xBA, 0x9C, 0x3B, 0, 0, 0, 0, // sType 1000127001, padding
                0, 0, 0, 0, 0, 0, 0, 0, // pNext
                0x11, 0x12, 0x13, 0x14, 0x15, 0x16, 0x17, 0x18, // image
                0x21, 0x22, 0x23, 0x24, 0x25, 0x26, 0x27, 0x28, // buffer
            ]
        );
        0
    });
    assert_eq!(r, Ok(0));

    // VkCommandBufferSubmitInfo { sType, pNext, commandBuffer, deviceMask },
    // two of them, in VkSubmitInfo2.
    let buffer = p.handles.v(Dispatch::CommandBuffer, BUFFER) as u32;
    let one = [le(1_000_314_006), le(0), le(buffer), [1, 2, 3, 4]].concat();
    let infos = bytes(&[one.clone(), one].concat());
    let submit = bytes(
        &[
            le(1_000_314_004),
            le(0),
            le(7), // sType, pNext, flags
            le(0),
            le(0), // waitSemaphoreInfoCount, pWaitSemaphoreInfos
            le(2),
            le(infos), // commandBufferInfoCount, pCommandBufferInfos
            le(0),
            le(0), // signalSemaphoreInfoCount, pSignalSemaphoreInfos
        ]
        .concat(),
    );
    let queue = p.handles.v(Dispatch::Queue, QUEUE);
    let r = p.call("vkQueueSubmit2", &[queue, 1, submit.into(), 0], |m, _, a| {
        let (submit, to) = pointers(at::<64>(m, a[2]), &[40]);
        assert_eq!(
            submit,
            [
                0x94, 0x94, 0x9F, 0x3B, 0, 0, 0, 0, // sType 1000314004, padding
                0, 0, 0, 0, 0, 0, 0, 0, // pNext
                7, 0, 0, 0, 0, 0, 0, 0, // flags, waitSemaphoreInfoCount
                0, 0, 0, 0, 0, 0, 0, 0, // pWaitSemaphoreInfos
                2, 0, 0, 0, 0, 0, 0, 0, // commandBufferInfoCount, padding
                P, P, P, P, P, P, P, P, // pCommandBufferInfos
                0, 0, 0, 0, 0, 0, 0, 0, // signalSemaphoreInfoCount, padding
                0, 0, 0, 0, 0, 0, 0, 0, // pSignalSemaphoreInfos
            ]
        );
        let one = [
            0x96, 0x94, 0x9F, 0x3B, 0, 0, 0, 0, // sType 1000314006, padding
            0, 0, 0, 0, 0, 0, 0, 0, // pNext
            0x00, 0x50, 0x00, 0x00, 0x00, 0x7F, 0, 0, // commandBuffer: BUFFER
            1, 2, 3, 4, 0, 0, 0, 0, // deviceMask, padding
        ];
        assert_eq!((at::<32>(m, to[0]), at::<32>(m, to[0] + 32)), (one, one));
        0
    });
    assert_eq!(r, Ok(0));

    // VkDebugUtilsLabelEXT { sType, pNext, pLabelName, color[4] }.
    let name = p.cstr("label");
    let color = [0, 0, 0x80, 0x3F, 0, 0, 0, 0x3F, 0, 0, 0x80, 0x3E, 0, 0, 0, 0x3E];
    let label = bytes(&[&le(1_000_128_002)[..], &le(0), &le(name), &color].concat());
    let r = p.call("vkCmdBeginDebugUtilsLabelEXT", &[buffer.into(), label.into()], |m, _, a| {
        let (label, to) = pointers(at::<40>(m, a[1]), &[16]);
        assert_eq!(
            label,
            [
                2, 0xBE, 0x9C, 0x3B, 0, 0, 0, 0, // sType 1000128002, padding
                0, 0, 0, 0, 0, 0, 0, 0, // pNext
                P, P, P, P, P, P, P, P, // pLabelName
                0, 0, 0x80, 0x3F, 0, 0, 0, 0x3F, // color
                0, 0, 0x80, 0x3E, 0, 0, 0, 0x3E,
            ]
        );
        assert_eq!(to, [u64::from(name)]);
        0
    });
    assert_eq!(r, Ok(0));

    // An answer: VkMemoryRequirements2 { sType, pNext, { size, alignment,
    // memoryTypeBits } }, with VkMemoryDedicatedRequirements behind it.
    let last = bytes(&[&le(1_000_127_000)[..], &[0; 4], &[0xCC; 8]].concat());
    let first = bytes(&[&le(1_000_146_003)[..], &le(last), &[0xCC; 24]].concat());
    let info = bytes(&[&le(1_000_146_000)[..], &le(0), &[1, 2, 3, 4, 5, 6, 7, 8]].concat());
    let r = p.call("vkGetBufferMemoryRequirements2", &[p.device(), info.into(), first.into()], |m, _, a| {
        assert_eq!(at::<8>(m, a[1] + 16), [1, 2, 3, 4, 5, 6, 7, 8]);
        m.write(a[2] + 16, &[1, 0, 0, 0, 2, 0, 0, 0, 0x40, 0, 0, 0, 0, 0, 0, 0, 0x7F, 0, 0, 0]).unwrap();
        m.write(r64(m, a[2] + 8) + 16, &[1, 0, 0, 0, 0, 0, 0, 0]).unwrap();
        0
    });
    assert_eq!(r, Ok(0));
    let mut expected = [
        0, 0, 0, 0, 0, 0, 0, 0, // sType, pNext: as they were
        1, 0, 0, 0, 2, 0, 0, 0, // size
        0x40, 0, 0, 0, 0, 0, 0, 0, // alignment
        0x7F, 0, 0, 0, 0xCC, 0xCC, 0xCC, 0xCC, // memoryTypeBits, padding
    ];
    expected[..4].copy_from_slice(&le(1_000_146_003));
    expected[4..8].copy_from_slice(&le(last));
    assert_eq!(at::<32>(&p.mem, first.into()), expected);
    assert_eq!(at::<8>(&p.mem, u64::from(last) + 8), [1, 0, 0, 0, 0, 0, 0, 0]);
}
