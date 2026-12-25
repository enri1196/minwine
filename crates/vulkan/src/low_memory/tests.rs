//! [`LowMemory`] over a driver that follows the specification's rules for
//! the commands it gets, and checks them.

use super::*;
use crate::dispatch::DispatchError;
use crate::memory::fake::FakeMemory;
use std::collections::BTreeMap;

const PHYSICAL: u64 = 0x7F00_0000_0010;
const DEVICE: u64 = 0x7F00_0000_0020;
/// Where the driver maps what it is not told to place.
const HIGH: u64 = 0x7F11_0000_0000;
const LIMIT: u64 = 0x7FFF_0000;

/// The process: ranges of 64 KiB from 16 MiB to `end`.
struct FakeSpace {
    ranges: RefCell<BTreeMap<u64, u64>>,
    end: u64,
}

impl FakeSpace {
    fn new(end: u64) -> FakeSpace {
        FakeSpace { ranges: RefCell::default(), end }
    }
    fn used(&self) -> usize {
        self.ranges.borrow().len()
    }
}

impl Space for FakeSpace {
    fn limit(&self) -> u64 {
        LIMIT
    }
    fn granularity(&self) -> u64 {
        0x1_0000
    }
    fn take(&self, size: u64) -> Option<u64> {
        let mut r = self.ranges.borrow_mut();
        let mut at = 0x100_0000;
        for (&base, &len) in r.iter() {
            if at + size <= base {
                break;
            }
            at = (base + len).next_multiple_of(0x1_0000);
        }
        (at + size <= self.end).then(|| {
            r.insert(at, size);
            at
        })
    }
    fn give_back(&self, base: u64) {
        assert!(self.ranges.borrow_mut().remove(&base).is_some(), "{base:#x} was not taken");
    }
}

/// What a memory object of the driver is.
#[derive(Clone, Copy, Debug, Default)]
struct Allocation {
    size: u64,
    imported: Option<u64>,
    mapped: Option<u64>,
}

fn u32_in(mem: &dyn Memory, base: u64, offset: usize) -> u32 {
    let mut b = vec![0; offset + 4];
    mem.read(base, &mut b).unwrap();
    field_u32(&b, offset)
}

fn u64_in(mem: &dyn Memory, base: u64, offset: usize) -> u64 {
    let mut b = vec![0; offset + 8];
    mem.read(base, &mut b).unwrap();
    field_u64(&b, offset)
}

/// Writes `v` at `offset` of the structure at `base`.
fn set(mem: &dyn Memory, base: u64, offset: usize, v: &[u8]) {
    let mut b = vec![0; offset + v.len()];
    mem.read(base, &mut b).unwrap();
    b[offset..].copy_from_slice(v);
    mem.write(base, &b).unwrap();
}

struct Driver {
    version: u32,
    instance_version: u32,
    extensions: Vec<&'static str>,
    features: [u32; 3],
    /// `importable`'s answer.
    types: u32,
    /// The next result of a map.
    map_result: i32,
    /// The result of `vkUnmapMemory2`, and whether `vkUnmapMemory` is not
    /// found.
    unmap_result: i32,
    no_unmap: bool,
    memory: BTreeMap<u64, Allocation>,
    next_memory: u64,
    /// Each map: where, its offset and its size.
    maps: Vec<(Option<u64>, u64, u64)>,
    /// The enabled extensions of the last instance or device.
    enabled: Vec<String>,
    /// The placed features enabled on the device.
    enabled_features: Option<[u32; 3]>,
    /// The commands it got, by name.
    calls: Vec<&'static str>,
    /// The external handle types of the last buffer or image.
    external: Option<u32>,
}

impl Driver {
    fn new(extensions: &[&'static str], features: [u32; 3]) -> Driver {
        Driver {
            version: vulkan1(4),
            instance_version: vulkan1(4),
            extensions: extensions.to_vec(),
            features,
            types: u32::MAX,
            map_result: 0,
            unmap_result: 0,
            no_unmap: false,
            memory: BTreeMap::new(),
            next_memory: 0x77,
            maps: Vec::new(),
            enabled: Vec::new(),
            enabled_features: None,
            calls: Vec::new(),
            external: None,
        }
    }

    fn chain(mem: &dyn Memory, mut at: u64) -> Vec<(u32, u64)> {
        let mut out = Vec::new();
        while at != 0 {
            out.push((mem.read_u32(at).unwrap(), at));
            at = u64_in(mem, at, 8);
        }
        out
    }

    /// The extension names of an instance's or a device's create info, whose
    /// count is at `count`.
    fn names(mem: &dyn Memory, info: u64, count: usize) -> Vec<String> {
        let (n, array) = (u32_in(mem, info, count), u64_in(mem, info, count + 8));
        (0..n as usize)
            .map(|i| String::from_utf8(mem.read_cstr(u64_in(mem, array, 8 * i), 256).unwrap()).unwrap())
            .collect()
    }

    fn enumerate(&self, mem: &dyn Memory, count: u64, list: u64) -> u64 {
        if list != 0 {
            for (i, name) in self.extensions.iter().enumerate() {
                mem.write(list + 260 * i as u64, name.as_bytes()).unwrap();
            }
        }
        mem.write_u32(count, self.extensions.len() as u32).unwrap();
        0
    }

    fn map(&mut self, mem: &dyn Memory, memory: u64, place: Option<u64>, offset: u64, size: u64, out: u64) -> u64 {
        self.maps.push((place, offset, size));
        if self.map_result != 0 {
            return vk_result(self.map_result);
        }
        let ranges = self.enabled_features.is_some_and(|f| f[1] != 0);
        let m = self.memory.get_mut(&memory).unwrap();
        assert_eq!(m.mapped, None, "mapped twice");
        if let Some(at) = place {
            assert_eq!(m.imported, None, "09575");
            assert_eq!(self.enabled_features.unwrap()[0], 1, "09569");
            assert!(at != 0 && at % 0x1000 == 0 && at < LIMIT);
            if ranges {
                assert_eq!(offset % 0x1000, 0, "09573");
            } else {
                assert_eq!(offset, 0, "09571");
                assert!([WHOLE_SIZE, m.size].contains(&size), "09572");
            }
            assert_eq!(if size == WHOLE_SIZE { m.size } else { size } % 0x1000, 0, "09574, 09651");
        }
        let at = place.unwrap_or(m.imported.unwrap_or(HIGH) + offset);
        m.mapped = Some(at);
        mem.write_u64(out, at).unwrap();
        0
    }

    fn call(&mut self, mem: &dyn Memory, index: u16, a: &[u64; BLOCK_SLOTS]) -> Result<u64, CallError> {
        let name = COMMANDS[usize::from(index)].name;
        self.calls.push(name);
        let u32_at = |at, offset| u32_in(mem, at, offset);
        let u64_at = |at, offset| u64_in(mem, at, offset);
        Ok(match name {
            "vkEnumerateInstanceExtensionProperties" => self.enumerate(mem, a[1], a[2]),
            "vkEnumerateDeviceExtensionProperties" => {
                assert_eq!(a[0], PHYSICAL);
                self.enumerate(mem, a[2], a[3])
            }
            "vkCreateInstance" => {
                self.enabled = Driver::names(mem, a[0], 48);
                0
            }
            "vkGetPhysicalDeviceProperties" => {
                mem.write_u32(a[1], self.version).unwrap();
                0
            }
            "vkGetPhysicalDeviceMemoryProperties" => {
                // Type 0 is not host-visible, type 1 is.
                for (offset, v) in [(0, 2), (4, 1), (12, 6u32)] {
                    set(mem, a[1], offset, &v.to_le_bytes());
                }
                0
            }
            "vkGetPhysicalDeviceFeatures2" | "vkGetPhysicalDeviceProperties2" if self.instance_version < vulkan1(1) => {
                return Err(CallError::Dispatch(DispatchError::NoFunction));
            }
            "vkGetPhysicalDeviceFeatures2" | "vkGetPhysicalDeviceFeatures2KHR" => {
                // Every feature is there, but for placed memory.
                for (s_type, at) in Driver::chain(mem, a[1]) {
                    let size = match s_type {
                        stype::PLACED_FEATURES => {
                            for (i, f) in self.features.iter().enumerate() {
                                set(mem, at, 16 + 4 * i, &f.to_le_bytes());
                            }
                            continue;
                        }
                        stype::FEATURES_2 => 236,
                        ATOMIC_INT64 | EXTENDED_SPARSE => 24,
                        ATOMIC_FLOAT | ATOMIC_FLOAT_2 => 64,
                        other => panic!("{other}"),
                    };
                    set(mem, at, 16, &1u32.to_le_bytes().repeat((size - 16) / 4));
                }
                0
            }
            "vkGetPhysicalDeviceFeatures" => {
                mem.write(a[1], &1u32.to_le_bytes().repeat(55)).unwrap();
                0
            }
            // Two families, each with every kind of queue.
            "vkGetPhysicalDeviceQueueFamilyProperties" | "vkGetPhysicalDeviceQueueFamilyProperties2" => {
                mem.write_u32(a[1], 2).unwrap();
                let (size, at) = if name.ends_with('2') { (40, 16) } else { (24, 0) };
                for i in (0..2).filter(|_| a[2] != 0) {
                    set(mem, a[2] + i * size, at, &[0x1F, 0, 0, 0, 7, 0, 0, 0]);
                }
                0
            }
            "vkGetPhysicalDeviceSparseImageFormatProperties" => {
                mem.write_u32(a[6], 1).unwrap();
                0
            }
            "vkGetPhysicalDeviceSparseImageFormatProperties2" => {
                mem.write_u32(a[2], 1).unwrap();
                0
            }
            "vkGetPhysicalDeviceImageFormatProperties" | "vkGetPhysicalDeviceImageFormatProperties2" => 0,
            "vkGetPhysicalDeviceProperties2" | "vkGetPhysicalDeviceProperties2KHR" => {
                let [(stype::PROPERTIES_2, _), (_, at)] = Driver::chain(mem, a[1])[..] else { panic!() };
                set(mem, at, 16, &0x1000u64.to_le_bytes());
                0
            }
            "vkCreateDevice" => {
                self.enabled = Driver::names(mem, a[1], 48);
                assert!(self.enabled.iter().all(|e| self.extensions.contains(&e.as_str())));
                let placed: Vec<u64> = Driver::chain(mem, u64_at(a[1], 8))
                    .into_iter()
                    .filter(|n| n.0 == stype::PLACED_FEATURES)
                    .map(|n| n.1)
                    .collect();
                assert!(placed.len() < 2, "one of each structure");
                self.enabled_features = placed.first().map(|&at| [16, 20, 24].map(|i| u32_at(at, i)));
                mem.write_u64(a[3], DEVICE).unwrap();
                0
            }
            "vkGetDeviceProcAddr" => u64::from(index) + 1,
            "vkGetMemoryHostPointerPropertiesEXT" => {
                assert_eq!((a[1], a[2] % 0x1000), (0x80, 0));
                set(mem, a[3], 16, &self.types.to_le_bytes());
                0
            }
            "vkAllocateMemory" => {
                let imported =
                    Driver::chain(mem, a[1]).into_iter().find(|n| n.0 == stype::IMPORT_MEMORY_HOST_POINTER_INFO);
                let imported = imported.map(|(_, at)| {
                    assert_eq!(u32_at(at, 16), 0x80);
                    u64_at(at, 24)
                });
                let size = u64_at(a[1], 16);
                assert!(imported.is_none() || size % 0x1000 == 0);
                self.next_memory += 1;
                self.memory.insert(self.next_memory, Allocation { size, imported, mapped: None });
                mem.write_u64(a[3], self.next_memory).unwrap();
                0
            }
            "vkFreeMemory" => {
                self.memory.remove(&a[1]).unwrap();
                0
            }
            "vkMapMemory" => self.map(mem, a[1], None, a[2], a[3], a[5]),
            "vkMapMemory2" | "vkMapMemory2KHR" => {
                let chain = Driver::chain(mem, a[1]);
                assert_eq!(chain[0].0, stype::MEMORY_MAP_INFO);
                let placed = chain.iter().find(|n| n.0 == stype::MEMORY_MAP_PLACED_INFO).map(|n| u64_at(n.1, 16));
                assert_eq!(u32_at(a[1], 16), u32::from(placed.is_some()), "09570");
                self.map(mem, u64_at(a[1], 24), placed, u64_at(a[1], 32), u64_at(a[1], 40), a[2])
            }
            "vkUnmapMemory" if self.no_unmap => return Err(CallError::Dispatch(DispatchError::NoFunction)),
            "vkUnmapMemory" => {
                assert!(self.memory.get_mut(&a[1]).unwrap().mapped.take().is_some());
                0
            }
            "vkUnmapMemory2" | "vkUnmapMemory2KHR" => {
                assert_eq!(u32_at(a[1], 0), stype::MEMORY_UNMAP_INFO);
                assert!(u32_at(a[1], 16) == 0 || self.enabled_features.unwrap()[2] == 1, "09579");
                if self.unmap_result != 0 {
                    return Ok(vk_result(self.unmap_result));
                }
                assert!(self.memory.get_mut(&u64_at(a[1], 24)).unwrap().mapped.take().is_some());
                0
            }
            "vkCreateBuffer" | "vkCreateImage" => {
                let ty = stype::EXTERNAL_MEMORY_BUFFER_CREATE_INFO + u32::from(name == "vkCreateImage");
                self.external = Driver::chain(mem, a[1]).into_iter().find(|n| n.0 == ty).map(|n| u32_at(n.1, 16));
                0
            }
            "vkDestroyDevice" | "vkCmdDraw" => 0,
            other => panic!("{other}"),
        })
    }
}

struct Program {
    low: LowMemory,
    space: FakeSpace,
    mem: FakeMemory,
    driver: Driver,
    log: RefCell<Vec<String>>,
}

impl Program {
    fn new(driver: Driver) -> Program {
        Program {
            low: LowMemory::new(),
            space: FakeSpace::new(LIMIT),
            mem: FakeMemory::new(),
            driver,
            log: RefCell::default(),
        }
    }

    fn call(&mut self, name: &str, args: &[u64]) -> i32 {
        self.try_call(name, args).unwrap() as i32
    }

    fn try_call(&mut self, name: &str, args: &[u64]) -> Result<u64, CallError> {
        let driver = &mut self.driver;
        let mut next =
            |mem: &dyn Memory, _: &mut dyn Scratch, index: u16, a: &[u64; BLOCK_SLOTS]| driver.call(mem, index, a);
        let log = |s: &str| self.log.borrow_mut().push(s.to_string());
        self.low.call(
            &self.space,
            &log,
            &mut next,
            &self.mem,
            &mut &self.mem,
            command_index(name).unwrap(),
            &block(args),
        )
    }

    /// A structure of `size` bytes with fields of 4 or 8 bytes.
    fn info(&self, s_type: u32, next: u64, size: usize, fields: &[(usize, u64, usize)]) -> u64 {
        let mut b = vec![0; size];
        set_field_u32(&mut b, 0, s_type);
        set_field_u64(&mut b, 8, next);
        for &(at, v, len) in fields {
            b[at..at + len].copy_from_slice(&v.to_le_bytes()[..len]);
        }
        self.mem.map(&b)
    }

    fn names(&self, names: &[&str]) -> u64 {
        let p: Vec<u8> = names.iter().flat_map(|n| self.mem.cstr(n).to_le_bytes()).collect();
        self.mem.map(&p)
    }

    /// `vkCreateDevice` with `extensions` and `next`.
    fn device(&mut self, extensions: &[&str], next: u64) -> i32 {
        self.device_with(extensions, next, 0)
    }

    /// The same with `pEnabledFeatures`.
    fn device_with(&mut self, extensions: &[&str], next: u64, features: u64) -> i32 {
        let names = self.names(extensions);
        let info = self.info(3, next, 72, &[(48, extensions.len() as u64, 4), (56, names, 8), (64, features, 8)]);
        let out = self.mem.zeroed(8);
        let before = u64_in(&self.mem, info, 8);
        let r = self.call("vkCreateDevice", &[PHYSICAL, info, 0, out]);
        assert_eq!(u64_in(&self.mem, info, 8), before, "the program's create info is as it was");
        assert!(r != 0 || self.mem.read_u64(out) == Ok(DEVICE));
        r
    }

    fn allocate(&mut self, size: u64, ty: u64, next: u64) -> Result<u64, i32> {
        let info = self.info(5, next, 32, &[(16, size, 8), (24, ty, 4)]);
        let out = self.mem.zeroed(8);
        match self.call("vkAllocateMemory", &[DEVICE, info, 0, out]) {
            0 => Ok(self.mem.read_u64(out).unwrap()),
            e => Err(e),
        }
    }

    fn map(&mut self, memory: u64, offset: u64, size: u64) -> Result<u64, i32> {
        let out = self.mem.zeroed(8);
        match self.call("vkMapMemory", &[DEVICE, memory, offset, size, 0, out]) {
            0 => Ok(self.mem.read_u64(out).unwrap()),
            e => Err(e),
        }
    }

    fn unmap(&mut self, memory: u64) {
        self.call("vkUnmapMemory", &[DEVICE, memory]);
    }
}

const ATOMIC_INT64: u32 = 1_000_234_000;
const ATOMIC_FLOAT: u32 = 1_000_260_000;
const ATOMIC_FLOAT_2: u32 = 1_000_273_000;
const EXTENDED_SPARSE: u32 = 1_000_492_000;

const ALL: [&str; 4] = [HOST, MAP_2, EXTERNAL_MEMORY, PLACED];

fn placed(features: [u32; 3]) -> Program {
    let mut p = Program::new(Driver::new(&ALL, features));
    assert_eq!(p.device(&["VK_EXT_external_memory_host"], 0), 0);
    p
}

fn imported() -> Program {
    let mut p = Program::new(Driver::new(&[HOST, EXTERNAL_MEMORY], [0; 3]));
    assert_eq!(p.device(&[], 0), 0);
    p
}

/// RADV's features: whole objects only. The mapping holds all of the memory
/// and the program's address is inside it.
#[test]
fn a_whole_object_is_placed() {
    let mut p = placed([1, 0, 1]);
    assert_eq!(p.driver.enabled, [HOST, PLACED, MAP_2]);
    assert_eq!(p.driver.enabled_features, Some([1, 0, 1]));
    let m = p.allocate(5000, 1, 0).unwrap();
    assert_eq!(p.driver.memory[&m].size, 0x2000, "a multiple of the alignment");
    assert_eq!(p.map(m, 4100, 50), Ok(0x100_0000 + 4100));
    assert_eq!(p.driver.maps, [(Some(0x100_0000), 0, WHOLE_SIZE)]);
    assert_eq!(*p.space.ranges.borrow(), BTreeMap::from([(0x100_0000, 0x2000)]));
    assert_eq!(p.map(m, 0, WHOLE_SIZE), Err(ERROR_MEMORY_MAP_FAILED), "mapped already");
    assert_eq!(p.map(m, 0x2000, WHOLE_SIZE), Err(ERROR_MEMORY_MAP_FAILED), "past its end");
    p.unmap(m);
    assert_eq!(p.driver.calls.last(), Some(&"vkUnmapMemory2KHR"));
    assert_eq!(p.space.used(), 0);
    // The free of mapped memory unmaps it.
    p.map(m, 0, WHOLE_SIZE).unwrap();
    p.call("vkFreeMemory", &[DEVICE, m, 0]);
    assert_eq!(p.space.used(), 0);
    // Memory the program cannot map keeps its size.
    let gpu = p.allocate(5000, 0, 0).unwrap();
    assert_eq!(p.driver.memory[&gpu].size, 5000);
    // An imported object's and a dedicated one's are fixed.
    let dedicated = p.info(stype::MEMORY_DEDICATED_ALLOCATE_INFO, 0, 32, &[]);
    let d = p.allocate(5000, 1, dedicated).unwrap();
    assert_eq!(p.driver.memory[&d].size, 5000);
}

/// An opaque handle is imported with the size it was exported with: the
/// program knows only its own.
#[test]
fn an_exported_object_keeps_its_size() {
    let mut p = placed([1, 0, 1]);
    let export = p.info(stype::EXPORT_MEMORY_ALLOCATE_INFO, 0, 24, &[(16, 2, 4)]);
    let import = p.info(stype::IMPORT_MEMORY_WIN32_HANDLE_INFO, 0, 40, &[(16, 2, 4)]);
    let [e, i] = [export, import].map(|next| p.allocate(5000, 1, next).unwrap());
    assert_eq!((p.driver.memory[&e].size, p.driver.memory[&i].size), (5000, 5000));
}

/// A driver that cannot leave the range reserved leaves the memory mapped:
/// the range goes back once nothing is mapped there.
#[test]
fn an_unmap_that_cannot_reserve() {
    let mut p = placed([1, 0, 1]);
    let m = p.allocate(0x1000, 1, 0).unwrap();
    p.driver.unmap_result = ERROR_MEMORY_MAP_FAILED;
    for v2 in [false, true] {
        p.map(m, 0, WHOLE_SIZE).unwrap();
        if v2 {
            let info = p.info(stype::MEMORY_UNMAP_INFO, 0, 32, &[(24, m, 8)]);
            assert_eq!(p.call("vkUnmapMemory2", &[DEVICE, info]), 0);
        } else {
            p.unmap(m);
        }
        assert_eq!(p.driver.calls[p.driver.calls.len() - 2..], ["vkUnmapMemory2KHR", "vkUnmapMemory"]);
        assert_eq!((p.driver.memory[&m].mapped, p.space.used()), (None, 0));
    }
    // Nothing unmapped it: the range is kept, and goes with the memory.
    p.map(m, 0, WHOLE_SIZE).unwrap();
    p.driver.no_unmap = true;
    assert!(p.try_call("vkUnmapMemory", &[DEVICE, m]).is_err());
    assert_eq!((p.driver.memory[&m].mapped, p.space.used()), (Some(0x100_0000), 1));
    p.call("vkFreeMemory", &[DEVICE, m, 0]);
    assert_eq!(p.space.used(), 0);
}

/// A map whose address the program cannot be given is undone.
#[test]
fn a_map_with_nowhere_to_write_its_address() {
    for mut p in [placed([1, 0, 1]), imported()] {
        let own = p.info(stype::IMPORT_MEMORY_HOST_POINTER_INFO, 0, 32, &[(16, 0x80, 4), (24, 0x4000_0000, 8)]);
        for next in [0, own] {
            let m = p.allocate(0x1000, 1, next).unwrap();
            let used = p.space.used();
            assert_eq!(p.try_call("vkMapMemory", &[DEVICE, m, 0, WHOLE_SIZE, 0, 0x10]), Err(CallError::Fault));
            assert_eq!((p.driver.memory[&m].mapped, p.space.used()), (None, used));
            assert!(p.map(m, 0, WHOLE_SIZE).is_ok());
        }
    }
}

/// With `memoryMapRangePlaced` only the pages asked for take address space.
#[test]
fn a_range_is_placed_at_whole_pages() {
    let mut p = placed([1, 1, 0]);
    let m = p.allocate(0x10_0000, 1, 0).unwrap();
    assert_eq!(p.map(m, 0x3010, 0x1000), Ok(0x100_0010));
    assert_eq!(p.driver.maps, [(Some(0x100_0000), 0x3000, 0x2000)]);
    p.unmap(m);
    assert_eq!(p.driver.calls.last(), Some(&"vkUnmapMemory"), "no feature to keep the range reserved");
    assert_eq!(p.map(m, 0xF_F010, WHOLE_SIZE), Ok(0x100_0010));
    assert_eq!(p.driver.maps[1], (Some(0x100_0000), 0xF_F000, WHOLE_SIZE));
    assert_eq!(*p.space.ranges.borrow(), BTreeMap::from([(0x100_0000, 0x1000)]));
}

/// The program's own use of the extension stays as it is.
#[test]
fn a_program_that_places_memory_itself() {
    let mut p = Program::new(Driver::new(&ALL, [1, 0, 1]));
    let features = p.info(stype::PLACED_FEATURES, 0, 32, &[(16, 1, 4)]);
    let other = p.info(stype::FEATURES_2, features, 240, &[]);
    assert_eq!(p.device(&[PLACED, MAP_2], other), 0);
    assert_eq!(p.driver.enabled, [PLACED, MAP_2]);
    assert_eq!(p.driver.enabled_features, Some([1, 0, 1]));
    let m = p.allocate(0x1000, 1, 0).unwrap();
    let place = p.info(stype::MEMORY_MAP_PLACED_INFO, 0, 24, &[(16, 0x5000_0000, 8)]);
    let info = p.info(stype::MEMORY_MAP_INFO, place, 48, &[(16, 1, 4), (24, m, 8), (40, WHOLE_SIZE, 8)]);
    let out = p.mem.zeroed(8);
    assert_eq!(p.call("vkMapMemory2KHR", &[DEVICE, info, out]), 0);
    assert_eq!((p.mem.read_u64(out), p.space.used()), (Ok(0x5000_0000), 0));
    let info = p.info(stype::MEMORY_UNMAP_INFO, 0, 32, &[(16, 1, 4), (24, m, 8)]);
    assert_eq!(p.call("vkUnmapMemory2KHR", &[DEVICE, info]), 0);
    // `vkMapMemory2` without the flag is placed here.
    let info = p.info(stype::MEMORY_MAP_INFO, 0, 48, &[(24, m, 8), (32, 16, 8), (40, 8, 8)]);
    assert_eq!(p.call("vkMapMemory2", &[DEVICE, info, out]), 0);
    assert_eq!((p.mem.read_u64(out), p.space.used()), (Ok(0x100_0010), 1));
    let info = p.info(stype::MEMORY_UNMAP_INFO, 0, 32, &[(24, m, 8)]);
    assert_eq!(p.call("vkUnmapMemory2", &[DEVICE, info]), 0);
    assert_eq!(p.space.used(), 0);
}

/// Without the placed extension the memory is made of the process's pages.
#[test]
fn memory_is_imported_from_low_pages() {
    let mut p = imported();
    assert_eq!(p.driver.enabled, [HOST, EXTERNAL_MEMORY]);
    let m = p.allocate(5000, 1, 0).unwrap();
    let a = p.driver.memory[&m];
    assert_eq!((a.size, a.imported), (0x2000, Some(0x100_0000)));
    assert_eq!(p.map(m, 100, WHOLE_SIZE), Ok(0x100_0064));
    p.unmap(m);
    assert_eq!(p.space.used(), 1, "the memory's until it is freed");
    p.call("vkFreeMemory", &[DEVICE, m, 0]);
    assert_eq!(p.space.used(), 0);
    // What is bound to it says so.
    let buffer = p.info(12, 0, 56, &[]);
    p.call("vkCreateBuffer", &[DEVICE, buffer, 0, 0]);
    assert_eq!(p.driver.external, Some(0x80));
    let image = p.info(14, 0, 88, &[]);
    p.call("vkCreateImage", &[DEVICE, image, 0, 0]);
    assert_eq!(p.driver.external, Some(0x80));
    let preinitialized = p.info(14, 0, 88, &[(80, 8, 4)]);
    p.call("vkCreateImage", &[DEVICE, preinitialized, 0, 0]);
    assert_eq!(p.driver.external, None);
    let own = p.info(stype::EXTERNAL_MEMORY_BUFFER_CREATE_INFO, 0, 24, &[(16, 2, 4)]);
    let shared = p.info(12, own, 56, &[]);
    p.call("vkCreateBuffer", &[DEVICE, shared, 0, 0]);
    assert_eq!(p.driver.external, Some(2), "the program's own");
    // Memory for another API keeps its handle; the driver's address is of
    // no use.
    let export = p.info(stype::EXPORT_MEMORY_ALLOCATE_INFO, 0, 24, &[(16, 1, 4)]);
    let m = p.allocate(0x1000, 1, export).unwrap();
    assert_eq!(p.driver.memory[&m].imported, None);
    for _ in 0..2 {
        assert_eq!(p.map(m, 0, WHOLE_SIZE), Err(ERROR_MEMORY_MAP_FAILED));
        assert_eq!(p.driver.memory[&m].mapped, None);
    }
    assert_eq!(p.log.borrow().len(), 1, "{:?}", p.log.borrow());
    // A type the pages cannot be imported to is the driver's.
    p.driver.types = 1;
    let m = p.allocate(0x1000, 1, 0).unwrap();
    assert_eq!((p.driver.memory[&m].imported, p.space.used()), (None, 0));
    assert_eq!(p.map(m, 0, WHOLE_SIZE), Err(ERROR_MEMORY_MAP_FAILED));
    let log = p.log.borrow();
    assert!(log.len() == 2 && log[0].contains("shares with another API"), "{log:?}");
    assert!(log[1].contains("cannot import pages for its memory type"), "{log:?}");
}

/// Imported memory has no sparse binding (D1179): the program finds none and
/// cannot enable it. Everything else stays, and so does placed memory's.
#[test]
fn sparse_is_for_placed_memory_only() {
    let core: Vec<usize> = (176..=208).step_by(4).collect();
    let chained = [
        (ATOMIC_INT64, 24, vec![20]),
        (ATOMIC_FLOAT, 64, vec![56, 60]),
        (ATOMIC_FLOAT_2, 64, vec![60]),
        (EXTENDED_SPARSE, 24, vec![16]),
    ];
    for (mut p, sparse) in [(placed([1, 0, 1]), true), (imported(), false)] {
        // The fields of a structure that are off.
        let off = |p: &Program, at: u64, from: usize, end: usize| -> Vec<usize> {
            (from..end).step_by(4).filter(|&f| u32_in(&p.mem, at, f) == 0).collect()
        };
        let hidden = |fields: &[usize]| if sparse { Vec::new() } else { fields.to_vec() };
        let features = p.mem.zeroed(220);
        p.call("vkGetPhysicalDeviceFeatures", &[PHYSICAL, features]);
        assert_eq!(off(&p, features, 0, 220), hidden(&core));
        let mut head = 0;
        let parts: Vec<_> = chained
            .iter()
            .map(|(ty, size, fields)| {
                head = p.info(*ty, head, *size, &[]);
                (head, *size, fields)
            })
            .collect();
        let features_2 = p.info(stype::FEATURES_2, head, 240, &[]);
        p.call("vkGetPhysicalDeviceFeatures2", &[PHYSICAL, features_2]);
        let in_2: Vec<usize> = core.iter().map(|f| f + 16).collect();
        assert_eq!(off(&p, features_2, 16, 236), hidden(&in_2));
        for (at, size, fields) in &parts {
            assert_eq!(off(&p, *at, 16, *size), hidden(fields));
        }

        let count = p.mem.zeroed(4);
        for (name, size, at) in
            [("vkGetPhysicalDeviceQueueFamilyProperties", 24, 0), ("vkGetPhysicalDeviceQueueFamilyProperties2", 40, 16)]
        {
            p.call(name, &[PHYSICAL, count, 0]);
            let families = p.mem.zeroed(2 * size);
            p.call(name, &[PHYSICAL, count, families]);
            for i in 0..2 {
                let (flags, n) = (at + i * size, at + 4 + i * size);
                assert_eq!(u32_in(&p.mem, families, flags), if sparse { 0x1F } else { 0x17 });
                assert_eq!(u32_in(&p.mem, families, n), 7);
            }
        }

        let formats = u32::from(sparse);
        p.call("vkGetPhysicalDeviceSparseImageFormatProperties", &[PHYSICAL, 37, 1, 1, 1, 0, count, 0]);
        assert_eq!(p.mem.read_u32(count), Ok(formats));
        p.mem.write_u32(count, 9).unwrap();
        p.call("vkGetPhysicalDeviceSparseImageFormatProperties2", &[PHYSICAL, 0, count, 0]);
        assert_eq!(p.mem.read_u32(count), Ok(formats));
        let refused = if sparse { 0 } else { -11 };
        for (flags, r) in [(8, 0), (1, refused), (3, refused)] {
            assert_eq!(p.call("vkGetPhysicalDeviceImageFormatProperties", &[PHYSICAL, 37, 1, 0, 1, flags, 0]), r);
            let info = p.info(1_000_059_004, 0, 40, &[(32, flags, 4)]);
            assert_eq!(p.call("vkGetPhysicalDeviceImageFormatProperties2", &[PHYSICAL, info, 0]), r);
        }

        // What it was told, it can enable; more it cannot.
        assert_eq!((p.device_with(&[], 0, features), p.device(&[], features_2)), (0, 0));
        let refused = if sparse { 0 } else { -8 };
        for &f in &core {
            let one = p.mem.zeroed(220);
            set(&p.mem, one, f, &1u32.to_le_bytes());
            assert_eq!(p.device_with(&[], 0, one), refused);
            let one = p.info(stype::FEATURES_2, 0, 240, &[(f + 16, 1, 4)]);
            assert_eq!(p.device(&[], one), refused);
        }
        for (ty, size, fields) in &chained {
            for &f in fields {
                let one = p.info(*ty, 0, *size, &[(f, 1, 4)]);
                assert_eq!(p.device(&[], one), refused);
            }
        }
        // Nor does it get a sparse resource.
        let refused = if sparse { 0 } else { result::ERROR_UNKNOWN };
        for (name, ty, size) in [("vkCreateBuffer", 12, 56), ("vkCreateImage", 14, 88)] {
            for (flags, r) in [(8, 0), (1, refused), (4, refused)] {
                let info = p.info(ty, 0, size, &[(16, flags, 4)]);
                assert_eq!(p.call(name, &[DEVICE, info, 0, 0]), r, "{name} {flags}");
            }
        }
        assert_eq!(p.log.borrow().len(), if sparse { 0 } else { 2 }, "{:?}", p.log.borrow());
    }
}

/// A pointer the program imports itself is a low one already.
#[test]
fn a_programs_own_pages() {
    for mut p in [placed([1, 0, 1]), imported()] {
        let own = p.info(stype::IMPORT_MEMORY_HOST_POINTER_INFO, 0, 32, &[(16, 0x80, 4), (24, 0x4000_0000, 8)]);
        let m = p.allocate(0x1000, 1, own).unwrap();
        assert_eq!(p.map(m, 8, 8), Ok(0x4000_0008));
        p.unmap(m);
        p.call("vkFreeMemory", &[DEVICE, m, 0]);
        assert_eq!(p.space.used(), 0);
    }
}

#[test]
fn a_driver_with_neither_way_has_no_device() {
    // The extension without its feature is no way either.
    for driver in [Driver::new(&[MAP_2], [0; 3]), Driver::new(&[MAP_2, PLACED], [0, 0, 1])] {
        let mut p = Program::new(driver);
        assert_eq!(p.device(&[], 0), result::ERROR_INITIALIZATION_FAILED);
        assert_eq!(p.device(&[], 0), result::ERROR_INITIALIZATION_FAILED);
        assert!(!p.driver.calls.contains(&"vkCreateDevice"));
        let log = p.log.borrow();
        assert!(log.len() == 1 && log[0].contains("neither VK_EXT_map_memory_placed nor"), "{log:?}");
    }
}

#[test]
fn ten_thousand_maps_leave_nothing() {
    for mut p in [placed([1, 0, 1]), placed([1, 1, 0]), imported()] {
        let m = p.allocate(0x8_0000, 1, 0).unwrap();
        let before = p.space.used();
        for i in 0..10_000 {
            let at = p.map(m, i % 0x1000, WHOLE_SIZE).unwrap();
            assert_eq!(at, 0x100_0000 + i % 0x1000);
            p.unmap(m);
        }
        assert_eq!(p.space.used(), before);
        p.call("vkFreeMemory", &[DEVICE, m, 0]);
        assert_eq!(p.space.used(), 0);
    }
}

/// Failures give the range back, and a full address space is the map's
/// failure.
#[test]
fn a_failed_map_takes_nothing() {
    let mut p = placed([1, 0, 1]);
    let m = p.allocate(0x1000, 1, 0).unwrap();
    p.driver.map_result = -2;
    assert_eq!((p.map(m, 0, WHOLE_SIZE), p.space.used()), (Err(-2), 0));
    p.driver.map_result = 0;
    p.space.end = 0x100_8000;
    let big = p.allocate(0x1_0000, 1, 0).unwrap();
    for _ in 0..2 {
        assert_eq!(p.map(big, 0, WHOLE_SIZE), Err(ERROR_MEMORY_MAP_FAILED));
    }
    assert_eq!(p.log.borrow().len(), 1);
    assert!(p.map(m, 0, WHOLE_SIZE).is_ok());
    let mut p = imported();
    p.space.end = 0x100_8000;
    assert_eq!(p.allocate(0x1_0000, 1, 0), Err(result::ERROR_OUT_OF_HOST_MEMORY));
    assert_eq!(p.space.used(), 0);
}

/// Memory the program left goes with its device.
#[test]
fn a_destroyed_device_gives_its_ranges_back() {
    for mut p in [placed([1, 0, 1]), imported()] {
        for _ in 0..3 {
            let m = p.allocate(0x1000, 1, 0).unwrap();
            p.map(m, 0, WHOLE_SIZE).unwrap();
        }
        assert_eq!(p.space.used(), 3);
        p.call("vkDestroyDevice", &[DEVICE, 0]);
        assert_eq!(p.space.used(), 0);
        let s = p.low.state();
        assert!(s.devices.is_empty() && s.objects.is_empty());
    }
}

/// The program finds only the commands it enabled.
#[test]
fn the_extensions_enabled_here_show_no_command() {
    let mut p = placed([1, 0, 1]);
    let name = |p: &Program, n: &str| p.mem.cstr(n);
    let at = name(&p, "vkMapMemory2KHR");
    assert_eq!(p.call("vkGetDeviceProcAddr", &[DEVICE, at]), 0);
    // It enabled this one, and a core command needs no extension.
    for n in ["vkGetMemoryHostPointerPropertiesEXT", "vkMapMemory2", "vkCmdDraw"] {
        let at = name(&p, n);
        assert_ne!(p.call("vkGetDeviceProcAddr", &[DEVICE, at]), 0, "{n}");
    }
}

/// A Vulkan 1.0 program: the instance gets the query extensions, and the
/// queries are made by their KHR names.
#[test]
fn a_vulkan_1_0_program() {
    let mut p =
        Program::new(Driver::new(&[INSTANCE_NEEDS[0], INSTANCE_NEEDS[1], "VK_KHR_surface", PLACED, MAP_2], [1, 0, 1]));
    p.driver.instance_version = vulkan1(0);
    let names = p.names(&["VK_KHR_surface", INSTANCE_NEEDS[1]]);
    let info = p.info(1, 0, 64, &[(48, 2, 4), (56, names, 8)]);
    assert_eq!(p.call("vkCreateInstance", &[info, 0, 0]), 0);
    assert_eq!(p.driver.enabled, ["VK_KHR_surface", INSTANCE_NEEDS[1], INSTANCE_NEEDS[0]]);
    assert_eq!(p.device(&[], 0), 0);
    assert!(p.driver.calls.contains(&"vkGetPhysicalDeviceFeatures2KHR"));
    let app = p.info(0, 0, 48, &[(44, u64::from(vulkan1(1)), 4)]);
    let info = p.info(1, 0, 64, &[(24, app, 8)]);
    assert_eq!(p.call("vkCreateInstance", &[info, 0, 0]), 0);
    assert!(p.driver.enabled.is_empty());
}

/// Every other command goes on as it came.
#[test]
fn other_commands_pass() {
    let mut p = placed([1, 0, 1]);
    assert_eq!(p.call("vkCmdDraw", &[1, 2, 3, 4, 5]), 0);
    assert_eq!(p.driver.calls.last(), Some(&"vkCmdDraw"));
}
