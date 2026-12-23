//! Dispatch tables and the handles that lead to them (D754 "Dispatch").
//!
//! The host's handles pass through unchanged. An instance's table holds
//! the host's instance-level functions (`vkGetInstanceProcAddr`), a
//! device's its device-level ones (`vkGetDeviceProcAddr`). A physical
//! device leads to its instance, a queue or a command buffer to its
//! device: the mapping is recorded when the host returns the handle and
//! dropped when it is freed.

use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hasher};
use std::sync::Arc;

use nt_types::vulkan::{COMMANDS, Command, Dispatch};

use crate::extensions::{self, Route};

/// Whether a table holds the host's function for `c`: a command the host
/// serves, and `VK_EXT_debug_utils`' device-level ones (names, tags and
/// labels). Its messenger commands never lead to the host, which would call
/// the guest's callback (D1086).
fn from_host(c: &Command) -> bool {
    match extensions::route(c) {
        Route::Host => true,
        Route::DebugUtils => c.dispatch.is_device_level(),
        Route::Win32Surface | Route::Win32Handles | Route::Hidden => false,
    }
}

/// One instance's or device's host functions, by command index. `F` is
/// the host's function handle (`sys::vulkan::VkFn`; plain numbers in
/// tests).
#[derive(Debug)]
pub struct Table<F> {
    procs: Box<[Option<F>]>,
}

impl<F: Copy> Table<F> {
    fn build(level: impl Fn(Dispatch) -> bool, mut lookup: impl FnMut(&'static str) -> Option<F>) -> Table<F> {
        let procs =
            COMMANDS.iter().map(|c| if level(c.dispatch) && from_host(c) { lookup(c.name) } else { None }).collect();
        Table { procs }
    }

    /// The global commands (`vkCreateInstance`, the instance-level
    /// enumerations), from the loader's `vkGetInstanceProcAddr(NULL, ..)`.
    pub fn global(lookup: impl FnMut(&'static str) -> Option<F>) -> Table<F> {
        Table::build(|d| d == Dispatch::Global, lookup)
    }

    /// An instance's commands, from `vkGetInstanceProcAddr(instance, ..)`.
    pub fn instance(lookup: impl FnMut(&'static str) -> Option<F>) -> Table<F> {
        Table::build(Dispatch::is_instance_level, lookup)
    }

    /// A device's commands, from `vkGetDeviceProcAddr(device, ..)`.
    pub fn device(lookup: impl FnMut(&'static str) -> Option<F>) -> Table<F> {
        Table::build(Dispatch::is_device_level, lookup)
    }

    /// The host function for a command index.
    pub fn get(&self, index: u16) -> Option<F> {
        self.procs.get(usize::from(index)).copied().flatten()
    }
}

/// The handle maps' hasher (D826): every Vulkan call looks its first
/// handle up, and SipHash was 3 % of the busiest DXVK thread's time (D820's
/// profile). The keys are the host driver's handles, not chosen by an
/// adversary, so the multiply-rotate hash of rustc's `FxHasher` serves.
#[derive(Clone, Copy, Debug, Default)]
pub struct HandleHasher(u64);

const SEED: u64 = 0x51_7c_c1_b7_27_22_0a_95;

impl HandleHasher {
    fn add(&mut self, v: u64) {
        self.0 = (self.0.rotate_left(5) ^ v).wrapping_mul(SEED);
    }
}

impl Hasher for HandleHasher {
    fn write(&mut self, bytes: &[u8]) {
        for c in bytes.chunks(8) {
            let mut b = [0u8; 8];
            b[..c.len()].copy_from_slice(c);
            self.add(u64::from_le_bytes(b));
        }
    }
    fn write_u64(&mut self, v: u64) {
        self.add(v);
    }
    fn finish(&self) -> u64 {
        // The high bits carry the multiply's mixing; hashbrown takes its
        // control byte from the top 7 bits and the bucket from the low ones.
        self.0.rotate_left(26)
    }
}

/// A map keyed by handles, with [`HandleHasher`].
pub type HandleMap<K, V> = HashMap<K, V, BuildHasherDefault<HandleHasher>>;

/// Why a command cannot be dispatched.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DispatchError {
    /// The first argument is not a handle the host returned (or it was
    /// freed).
    UnknownHandle,
    /// The host has no function for the command, or it is hidden.
    NoFunction,
}

#[derive(Debug)]
struct Device<F> {
    instance: u64,
    table: Arc<Table<F>>,
}

/// Every live dispatchable handle.
#[derive(Debug)]
pub struct Registry<F> {
    global: Option<Arc<Table<F>>>,
    instances: HandleMap<u64, Arc<Table<F>>>,
    physical: HandleMap<u64, u64>,
    devices: HandleMap<u64, Device<F>>,
    /// Queues and command buffers: handle -> device.
    children: HandleMap<u64, u64>,
    /// (device, command pool) -> its command buffers.
    pools: HandleMap<(u64, u64), Vec<u64>>,
}

impl<F> Default for Registry<F> {
    fn default() -> Registry<F> {
        Registry {
            global: None,
            instances: HandleMap::default(),
            physical: HandleMap::default(),
            devices: HandleMap::default(),
            children: HandleMap::default(),
            pools: HandleMap::default(),
        }
    }
}

impl<F: Copy> Registry<F> {
    pub fn new() -> Registry<F> {
        Registry::default()
    }

    pub fn set_global(&mut self, table: Table<F>) {
        self.global = Some(Arc::new(table));
    }

    pub fn add_instance(&mut self, instance: u64, table: Table<F>) {
        self.instances.insert(instance, Arc::new(table));
    }

    /// `vkDestroyInstance`: the instance and everything under it. The
    /// physical devices and devices it had, for the caller's own records.
    pub fn remove_instance(&mut self, instance: u64) -> (Vec<u64>, Vec<u64>) {
        self.instances.remove(&instance);
        let physical: Vec<u64> = self.physical.iter().filter(|(_, i)| **i == instance).map(|(&h, _)| h).collect();
        for p in &physical {
            self.physical.remove(p);
        }
        let devices: Vec<u64> = self.devices.iter().filter(|(_, d)| d.instance == instance).map(|(&h, _)| h).collect();
        for &d in &devices {
            self.remove_device(d);
        }
        (physical, devices)
    }

    /// `vkEnumeratePhysicalDevices` (and the group enumeration) returned
    /// `handles` for `instance`.
    pub fn add_physical_devices(&mut self, instance: u64, handles: &[u64]) -> Result<(), DispatchError> {
        if !self.instances.contains_key(&instance) {
            return Err(DispatchError::UnknownHandle);
        }
        for &h in handles {
            self.physical.insert(h, instance);
        }
        Ok(())
    }

    /// True for a live instance.
    pub fn has_instance(&self, instance: u64) -> bool {
        self.instances.contains_key(&instance)
    }

    /// The instance a device belongs to.
    pub fn instance_of_device(&self, device: u64) -> Option<u64> {
        self.devices.get(&device).map(|d| d.instance)
    }

    /// The devices of `instance`.
    pub fn devices_of(&self, instance: u64) -> Vec<u64> {
        self.devices.iter().filter(|(_, d)| d.instance == instance).map(|(&h, _)| h).collect()
    }

    /// The instance a physical device belongs to.
    pub fn instance_of(&self, physical: u64) -> Option<u64> {
        self.physical.get(&physical).copied()
    }

    /// `vkCreateDevice` on `physical` returned `device`.
    pub fn add_device(&mut self, physical: u64, device: u64, table: Table<F>) -> Result<(), DispatchError> {
        let instance = self.instance_of(physical).ok_or(DispatchError::UnknownHandle)?;
        self.devices.insert(device, Device { instance, table: Arc::new(table) });
        Ok(())
    }

    /// `vkDestroyDevice`: the device, its queues and command buffers.
    pub fn remove_device(&mut self, device: u64) {
        self.devices.remove(&device);
        self.children.retain(|_, d| *d != device);
        self.pools.retain(|(d, _), _| *d != device);
    }

    /// `vkGetDeviceQueue` (or `2`) returned `queue`.
    pub fn add_queue(&mut self, device: u64, queue: u64) -> Result<(), DispatchError> {
        if !self.devices.contains_key(&device) {
            return Err(DispatchError::UnknownHandle);
        }
        self.children.insert(queue, device);
        Ok(())
    }

    /// `vkAllocateCommandBuffers` returned `handles` from `pool`.
    pub fn add_command_buffers(&mut self, device: u64, pool: u64, handles: &[u64]) -> Result<(), DispatchError> {
        if !self.devices.contains_key(&device) {
            return Err(DispatchError::UnknownHandle);
        }
        for &h in handles {
            self.children.insert(h, device);
        }
        self.pools.entry((device, pool)).or_default().extend_from_slice(handles);
        Ok(())
    }

    /// `vkFreeCommandBuffers`.
    pub fn free_command_buffers(&mut self, device: u64, pool: u64, handles: &[u64]) {
        for h in handles {
            self.children.remove(h);
        }
        if let Some(list) = self.pools.get_mut(&(device, pool)) {
            list.retain(|h| !handles.contains(h));
        }
    }

    /// `vkDestroyCommandPool`: its command buffers go with it.
    pub fn remove_pool(&mut self, device: u64, pool: u64) {
        for h in self.pools.remove(&(device, pool)).unwrap_or_default() {
            self.children.remove(&h);
        }
    }

    /// The device a device-level handle belongs to.
    pub fn device_of(&self, dispatch: Dispatch, handle: u64) -> Option<u64> {
        match dispatch {
            Dispatch::Device => self.devices.contains_key(&handle).then_some(handle),
            Dispatch::Queue | Dispatch::CommandBuffer => self.children.get(&handle).copied(),
            _ => None,
        }
    }

    /// The host function for command `index` whose first argument is
    /// `first`.
    pub fn resolve(&self, index: u16, first: u64) -> Result<F, DispatchError> {
        let command: &Command = COMMANDS.get(usize::from(index)).ok_or(DispatchError::NoFunction)?;
        let table = match command.dispatch {
            Dispatch::Global => self.global.as_ref().ok_or(DispatchError::NoFunction)?,
            Dispatch::Instance => self.instances.get(&first).ok_or(DispatchError::UnknownHandle)?,
            Dispatch::PhysicalDevice => {
                let instance = self.instance_of(first).ok_or(DispatchError::UnknownHandle)?;
                self.instances.get(&instance).ok_or(DispatchError::UnknownHandle)?
            }
            d @ (Dispatch::Device | Dispatch::Queue | Dispatch::CommandBuffer) => {
                let device = self.device_of(d, first).ok_or(DispatchError::UnknownHandle)?;
                &self.devices[&device].table
            }
        };
        table.get(index).ok_or(DispatchError::NoFunction)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nt_types::vulkan::command_index;

    fn idx(name: &str) -> u16 {
        command_index(name).unwrap()
    }

    /// A fake host: every function's address is its index plus 0x1000.
    fn lookup(name: &'static str) -> Option<usize> {
        Some(usize::from(idx(name)) + 0x1000)
    }

    fn lookup_ok(name: &'static str) -> usize {
        lookup(name).unwrap()
    }

    #[test]
    fn tables_hold_their_level_only() {
        let t: Table<usize> = Table::instance(lookup);
        assert!(t.get(idx("vkEnumeratePhysicalDevices")).is_some());
        assert!(t.get(idx("vkGetPhysicalDeviceProperties")).is_some());
        assert_eq!(t.get(idx("vkCmdDraw")), None);
        assert_eq!(t.get(idx("vkCreateWin32SurfaceKHR")), None, "served by minwine");
        assert_eq!(t.get(idx("vkCreateWaylandSurfaceKHR")), None, "hidden");
        for n in ["vkCreateDebugUtilsMessengerEXT", "vkDestroyDebugUtilsMessengerEXT", "vkSubmitDebugUtilsMessageEXT"] {
            assert_eq!(t.get(idx(n)), None, "{n}: minwine's own (D1086)");
        }
        let d = Table::device(lookup);
        assert!(d.get(idx("vkCmdDraw")).is_some());
        assert!(d.get(idx("vkQueueSubmit")).is_some());
        assert_eq!(d.get(idx("vkGetMemoryFdKHR")), None, "hidden");
        assert!(d.get(idx("vkCmdBeginDebugUtilsLabelEXT")).is_some());
        assert!(d.get(idx("vkSetDebugUtilsObjectNameEXT")).is_some());
        assert_eq!(d.get(idx("vkEnumeratePhysicalDevices")), None);
        let g = Table::global(lookup);
        assert!(g.get(idx("vkCreateInstance")).is_some());
        assert_eq!(g.get(idx("vkCreateDevice")), None);
    }

    #[test]
    fn handles_lead_to_their_tables() {
        let mut r: Registry<usize> = Registry::new();
        assert_eq!(r.resolve(idx("vkCreateInstance"), 0), Err(DispatchError::NoFunction));
        r.set_global(Table::global(lookup));
        assert_eq!(r.resolve(idx("vkCreateInstance"), 0), Ok(lookup_ok("vkCreateInstance")));

        r.add_instance(0x10, Table::instance(lookup));
        assert_eq!(r.add_physical_devices(0x99, &[1]), Err(DispatchError::UnknownHandle));
        r.add_physical_devices(0x10, &[0x20, 0x21]).unwrap();
        assert_eq!(
            r.resolve(idx("vkGetPhysicalDeviceProperties"), 0x21),
            Ok(lookup_ok("vkGetPhysicalDeviceProperties"))
        );
        assert_eq!(r.resolve(idx("vkGetPhysicalDeviceProperties"), 0x22), Err(DispatchError::UnknownHandle));

        r.add_device(0x20, 0x30, Table::device(lookup)).unwrap();
        r.add_queue(0x30, 0x40).unwrap();
        r.add_command_buffers(0x30, 0x50, &[0x60, 0x61]).unwrap();
        assert_eq!(r.resolve(idx("vkQueueSubmit"), 0x40), Ok(lookup_ok("vkQueueSubmit")));
        assert_eq!(r.resolve(idx("vkCmdDraw"), 0x61), Ok(lookup_ok("vkCmdDraw")));
        assert_eq!(r.resolve(idx("vkCreateBuffer"), 0x30), Ok(lookup_ok("vkCreateBuffer")));
        assert_eq!(r.resolve(idx("vkGetMemoryFdKHR"), 0x30), Err(DispatchError::NoFunction));

        r.free_command_buffers(0x30, 0x50, &[0x60]);
        assert_eq!(r.resolve(idx("vkCmdDraw"), 0x60), Err(DispatchError::UnknownHandle));
        r.remove_pool(0x30, 0x50);
        assert_eq!(r.resolve(idx("vkCmdDraw"), 0x61), Err(DispatchError::UnknownHandle));

        r.add_command_buffers(0x30, 0x51, &[0x62]).unwrap();
        let (mut physical, devices) = r.remove_instance(0x10);
        physical.sort_unstable();
        assert_eq!((physical, devices), (vec![0x20, 0x21], vec![0x30]));
        assert_eq!(r.resolve(idx("vkQueueSubmit"), 0x40), Err(DispatchError::UnknownHandle));
        assert_eq!(r.resolve(idx("vkCmdDraw"), 0x62), Err(DispatchError::UnknownHandle));
        assert_eq!(r.resolve(idx("vkCreateBuffer"), 0x30), Err(DispatchError::UnknownHandle));
        assert_eq!(r.instance_of(0x20), None);
        assert_eq!(r.resolve(u16::MAX, 0), Err(DispatchError::NoFunction));
    }
}
