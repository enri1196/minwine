//! The physical devices, the display's graphics card first (D1086).
//!
//! The Khronos loader orders the devices on Windows as DXGI does, whose first
//! adapter is the one with the primary display, so programs that take the
//! first device get it. The host's order is its loader's; the devices of the
//! card D825 gives the display's adapter LUID come first here, the others in
//! the host's order.

use core::mem::offset_of;

use nt_types::vulkan::{self as vk, BLOCK_SLOTS, Command, result};
use nt_types::window::ADAPTER_LUID;

use super::{CallError, Engine, GROUP_PROPERTIES, Host, vk_result};
use crate::layout::{MAX_DEVICE_GROUP_SIZE, PhysicalDeviceGroupProperties, field_u32, field_u64, set_field_u32};
use crate::memory::{Memory, Scratch};

const STYPE_GROUP_PROPERTIES: u32 = 1_000_070_000;
/// Room asked for beyond the host's count, for a device that arrives between
/// its two calls.
const SPARE: usize = 8;

impl<F: Copy> Engine<F> {
    /// `vkEnumeratePhysicalDevices(instance, pCount, pDevices)`.
    pub(super) fn enumerate_physical_devices<H: Host<Fn = F>>(
        &self,
        host: &H,
        mem: &dyn Memory,
        scratch: &mut dyn Scratch,
        command: &Command,
        index: u16,
        a: &[u64; BLOCK_SLOTS],
    ) -> Result<u64, CallError> {
        if a[2] == 0 {
            return self.forward(host, command, index, a);
        }
        let bytes = match self.host_list(host, scratch, index, a[0], &[0; size_of::<u64>()])? {
            Ok(b) => b,
            Err(e) => return Ok(vk_result(e)),
        };
        let devices: Vec<u64> =
            bytes.as_chunks::<{ size_of::<u64>() }>().0.iter().map(|b| u64::from_le_bytes(*b)).collect();
        self.write().registry.add_physical_devices(a[0], &devices)?;
        let display = self.display_devices(host, scratch, &devices)?;
        let ordered = first_when(devices, |d| display.contains(d));
        let n = ordered.len().min(mem.read_u32(a[1])? as usize);
        let out: Vec<u8> = ordered[..n].iter().flat_map(|d| d.to_le_bytes()).collect();
        mem.write(a[2], &out)?;
        mem.write_u32(a[1], n as u32)?;
        Ok(vk_result(if n < ordered.len() { result::INCOMPLETE } else { result::SUCCESS }))
    }

    /// `vkEnumeratePhysicalDeviceGroups(instance, pCount, pGroups)`: the
    /// groups with the display's card first, and that card first in its
    /// group, as the Khronos loader does on Windows. Of the guest's
    /// structures only the answers are written (nothing extends them in the
    /// registry).
    pub(super) fn enumerate_physical_device_groups<H: Host<Fn = F>>(
        &self,
        host: &H,
        mem: &dyn Memory,
        scratch: &mut dyn Scratch,
        command: &Command,
        index: u16,
        a: &[u64; BLOCK_SLOTS],
    ) -> Result<u64, CallError> {
        const GROUP: usize = GROUP_PROPERTIES as usize;
        const COUNT: usize = offset_of!(PhysicalDeviceGroupProperties, physical_device_count);
        const DEVICES: usize = offset_of!(PhysicalDeviceGroupProperties, physical_devices);
        const SUBSET: usize = offset_of!(PhysicalDeviceGroupProperties, subset_allocation);
        if a[2] == 0 {
            return self.forward(host, command, index, a);
        }
        let mut empty = [0u8; GROUP];
        set_field_u32(&mut empty, offset_of!(PhysicalDeviceGroupProperties, s_type), STYPE_GROUP_PROPERTIES);
        let bytes = match self.host_list(host, scratch, index, a[0], &empty)? {
            Ok(b) => b,
            Err(e) => return Ok(vk_result(e)),
        };
        let members = |g: &[u8; GROUP]| -> Vec<u64> {
            let n = (field_u32(g, COUNT) as usize).min(MAX_DEVICE_GROUP_SIZE);
            (0..n).map(|i| field_u64(g, DEVICES + i * size_of::<u64>())).collect()
        };
        let groups: Vec<&[u8; GROUP]> = bytes.as_chunks::<GROUP>().0.iter().collect();
        let devices: Vec<u64> = groups.iter().flat_map(|g| members(g)).collect();
        self.write().registry.add_physical_devices(a[0], &devices)?;
        let display = self.display_devices(host, scratch, &devices)?;
        let ordered = first_when(groups, |g| members(g).iter().any(|d| display.contains(d)));
        let n = ordered.len().min(mem.read_u32(a[1])? as usize);
        for (i, g) in ordered[..n].iter().enumerate() {
            let at = a[2] + i as u64 * GROUP_PROPERTIES;
            let list = first_when(members(g), |d| display.contains(d));
            let handles: Vec<u8> = list.iter().flat_map(|d| d.to_le_bytes()).collect();
            mem.write_u32(
                at + offset_of!(PhysicalDeviceGroupProperties, physical_device_count) as u64,
                list.len() as u32,
            )?;
            mem.write(at + offset_of!(PhysicalDeviceGroupProperties, physical_devices) as u64, &handles)?;
            mem.write_u32(
                at + offset_of!(PhysicalDeviceGroupProperties, subset_allocation) as u64,
                field_u32(&g[..], SUBSET),
            )?;
        }
        mem.write_u32(a[1], n as u32)?;
        Ok(vk_result(if n < ordered.len() { result::INCOMPLETE } else { result::SUCCESS }))
    }

    /// The host's whole answer to an enumeration `index` of `instance`, as
    /// bytes, each element starting out as `empty`; or its error.
    fn host_list<H: Host<Fn = F>>(
        &self,
        host: &H,
        scratch: &mut dyn Scratch,
        index: u16,
        instance: u64,
        empty: &[u8],
    ) -> Result<Result<Vec<u8>, i32>, CallError> {
        let f = self.read().registry.resolve(index, instance)?;
        let count = scratch.alloc(size_of::<u32>());
        let r = host.call(f, &[instance, count, 0], &[]) as u32 as i32;
        if r != result::SUCCESS {
            return Ok(Err(r));
        }
        let room = scratch.read_u32(count)? as usize + SPARE;
        let count = scratch.put(&(room as u32).to_le_bytes());
        let array = scratch.put(&empty.repeat(room));
        let r = host.call(f, &[instance, count, array], &[]) as u32 as i32;
        if r != result::SUCCESS && r != result::INCOMPLETE {
            return Ok(Err(r));
        }
        let n = (scratch.read_u32(count)? as usize).min(room);
        let mut bytes = vec![0u8; n * empty.len()];
        scratch.read(array, &mut bytes)?;
        Ok(Ok(bytes))
    }

    /// Those of `devices` that are the display's card (D825's LUID for it):
    /// none when there is only one device, or when no card is known (no
    /// device has a DRM node, or the instance cannot be asked for it).
    fn display_devices<H: Host<Fn = F>>(
        &self,
        host: &H,
        scratch: &mut dyn Scratch,
        devices: &[u64],
    ) -> Result<Vec<u64>, CallError> {
        let [first, _, ..] = *devices else { return Ok(Vec::new()) };
        let properties = ["vkGetPhysicalDeviceProperties2", "vkGetPhysicalDeviceProperties2KHR"]
            .into_iter()
            .filter_map(vk::command_index)
            .find(|&i| self.read().registry.resolve(i, first).is_ok());
        let Some(properties) = properties else { return Ok(Vec::new()) };
        let mut out = Vec::new();
        for &d in devices {
            if self.adapter_luid(host, scratch, properties, d)? == Some(ADAPTER_LUID) {
                out.push(d);
            }
        }
        Ok(out)
    }
}

/// `list` with the elements `first` holds for in front, both parts in their
/// order.
fn first_when<T>(list: Vec<T>, first: impl Fn(&T) -> bool) -> Vec<T> {
    let (mut front, back): (Vec<T>, Vec<T>) = list.into_iter().partition(first);
    front.extend(back);
    front
}
