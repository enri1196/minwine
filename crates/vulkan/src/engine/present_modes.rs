//! `VK_PRESENT_MODE_IMMEDIATE_KHR` on every Win32 surface (D1086).
//!
//! When the host's surface lacks the mode, minwine offers it and the host
//! gets the mode that stands for it ([`win32::effective_present_mode`]). The
//! stand-in holds wherever the registry has a `VkPresentModeKHR`:
//! - the surface's modes, and the lists of modes compatible with one
//!   (`VkSurfacePresentModeCompatibilityKHR`) or good for low latency
//!   (`VkLatencySurfaceCapabilitiesNV`), have `IMMEDIATE` where they have the
//!   stand-in;
//! - a surface query about a mode (`VkSurfacePresentModeKHR`), a swapchain's
//!   create info and its list of modes, and the modes of a present
//!   (`VkSwapchainPresentModeInfoKHR`) name the stand-in to the host.
//!
//! While minwine paces a device's frames (D1089) it has `IMMEDIATE` as if the
//! host lacked it, where the host has `MAILBOX`: they should not tear.
//!
//! What the program wrote stays as it is: the host reads copies. A surface
//! minwine did not make is the host's own business.

use core::mem::offset_of;

use nt_types::vulkan::{self as vk, BLOCK_SLOTS, Command, result};

use super::win32_handles::find_in_chain;
use super::{CallError, Engine, Fifo, Host, Immediate, failed, vk_result};
use crate::external::{Edit, rewrite_chain};
use crate::layout::{
    BaseStructure, PhysicalDeviceSurfaceInfo2, PresentInfo, PresentModeList, SurfaceCapabilities2, SurfacePresentMode,
    SwapchainCreateInfo, field_u32, field_u64, set_field_u32, set_field_u64,
};
use crate::memory::{Fault, Memory, Scratch};
use crate::win32::{
    self,
    present_mode::{IMMEDIATE, MAILBOX},
};

// `VkStructureType`s (the KHR and EXT names share them).
const SURFACE_CAPABILITIES_2: u32 = 1_000_119_001;
const SURFACE_PRESENT_MODE: u32 = 1_000_274_000;
const SURFACE_PRESENT_MODE_COMPATIBILITY: u32 = 1_000_274_002;
const SWAPCHAIN_PRESENT_MODES_CREATE_INFO: u32 = 1_000_275_002;
pub(super) const SWAPCHAIN_PRESENT_MODE_INFO: u32 = 1_000_275_003;
const LATENCY_SURFACE_CAPABILITIES: u32 = 1_000_505_008;

/// Room asked for beyond the host's count of modes.
const SPARE: usize = 8;
/// No present mode: marks the entries of a list the driver did not write.
const UNWRITTEN: u32 = u32::MAX;

const P_NEXT: usize = offset_of!(BaseStructure, p_next);
const LIST_COUNT: usize = offset_of!(PresentModeList, count);
const LIST_MODES: usize = offset_of!(PresentModeList, p_present_modes);

/// A list of modes the guest chained to its `VkSurfaceCapabilities2KHR`: its
/// type, where it is, and the array and room it had before the call.
struct GuestList {
    s_type: u32,
    at: u64,
    room: u32,
    modes: u64,
}

impl<F: Copy> Engine<F> {
    /// The host's present modes for `surface`, or its error.
    fn host_present_modes<H: Host<Fn = F>>(
        &self,
        host: &H,
        scratch: &mut dyn Scratch,
        physical: u64,
        surface: u64,
    ) -> Result<Result<Vec<u32>, i32>, CallError> {
        let index = vk::command_index("vkGetPhysicalDeviceSurfacePresentModesKHR").expect("in the registry");
        let f = self.read().registry.resolve(index, physical)?;
        let count = scratch.alloc(size_of::<u32>());
        let r = host.call(f, &[physical, surface, count, 0], &[]) as u32 as i32;
        if r != result::SUCCESS {
            return Ok(Err(r));
        }
        let room = scratch.read_u32(count)? as usize + SPARE;
        let count = scratch.put(&(room as u32).to_le_bytes());
        let array = scratch.alloc(room * size_of::<u32>());
        let r = host.call(f, &[physical, surface, count, array], &[]) as u32 as i32;
        if r != result::SUCCESS && r != result::INCOMPLETE {
            return Ok(Err(r));
        }
        let n = (scratch.read_u32(count)? as usize).min(room);
        Ok(Ok(read_modes(&*scratch, array, n)?))
    }

    /// `vkGetPhysicalDeviceSurfacePresentModesKHR(physicalDevice, surface,
    /// pCount, pModes)`.
    pub(super) fn surface_present_modes<H: Host<Fn = F>>(
        &self,
        host: &H,
        mem: &dyn Memory,
        scratch: &mut dyn Scratch,
        command: &Command,
        index: u16,
        a: &[u64; BLOCK_SLOTS],
    ) -> Result<u64, CallError> {
        match self.window_of(host, a[1]) {
            None => return self.forward(host, command, index, a),
            Some(Err(e)) => return Ok(failed(command, e)),
            Some(Ok(_)) => {}
        }
        let modes = match self.host_present_modes(host, scratch, a[0], a[1])? {
            Ok(m) => win32::offered_present_modes(&m, &m),
            Err(e) => return Ok(vk_result(e)),
        };
        if a[3] == 0 {
            mem.write_u32(a[2], modes.len() as u32)?;
            return Ok(vk_result(result::SUCCESS));
        }
        let n = modes.len().min(mem.read_u32(a[2])? as usize);
        mem.write(a[3], &mode_bytes(&modes[..n]))?;
        mem.write_u32(a[2], n as u32)?;
        Ok(vk_result(if n < modes.len() { result::INCOMPLETE } else { result::SUCCESS }))
    }

    /// The `VkPhysicalDeviceSurfaceInfo2KHR` at `info`, about a Win32
    /// surface, as the host gets it: itself, or a copy when it asks about
    /// `IMMEDIATE` and another mode stands for it.
    pub(super) fn host_surface_info<H: Host<Fn = F>>(
        &self,
        host: &H,
        mem: &dyn Memory,
        scratch: &mut dyn Scratch,
        physical: u64,
        info: u64,
    ) -> Result<Result<u64, i32>, CallError> {
        const MODE: usize = offset_of!(SurfacePresentMode, present_mode);
        let head = mem.read_u64(info + offset_of!(BaseStructure, p_next) as u64)?;
        let asks = match find_in_chain(mem, head, SURFACE_PRESENT_MODE)? {
            Some(at) => mem.read_u32(at + offset_of!(SurfacePresentMode, present_mode) as u64)? == IMMEDIATE,
            None => false,
        };
        if !asks {
            return Ok(Ok(info));
        }
        let surface = mem.read_u64(info + offset_of!(PhysicalDeviceSurfaceInfo2, surface) as u64)?;
        let modes = self.host_present_modes(host, scratch, physical, surface)?.unwrap_or_default();
        let stand_in = win32::effective_present_mode(IMMEDIATE, &modes);
        if stand_in == IMMEDIATE {
            return Ok(Ok(info));
        }
        let chain = rewrite_chain(mem, scratch, head, &[SURFACE_PRESENT_MODE], |_, mut b| {
            let mode = win32::effective_present_mode(field_u32(&b, MODE), &modes);
            set_field_u32(&mut b, MODE, mode);
            Ok(Edit::Replace(b))
        })?;
        Ok(match chain {
            Ok(head) => Ok(relinked(mem, scratch, info, size_of::<PhysicalDeviceSurfaceInfo2>(), head)?),
            Err(e) => Err(e),
        })
    }

    /// `vkGetPhysicalDeviceSurfaceCapabilities2KHR(physicalDevice, pInfo,
    /// pCapabilities)`: about the stand-in when it asks about `IMMEDIATE`;
    /// the lists of modes chained to the answer completed.
    pub(super) fn surface_capabilities_2<H: Host<Fn = F>>(
        &self,
        host: &H,
        mem: &dyn Memory,
        scratch: &mut dyn Scratch,
        command: &Command,
        index: u16,
        a: &[u64; BLOCK_SLOTS],
    ) -> Result<u64, CallError> {
        let surface = mem.read_u64(a[1] + offset_of!(PhysicalDeviceSurfaceInfo2, surface) as u64)?;
        let caps = a[2] + offset_of!(SurfaceCapabilities2, surface_capabilities) as u64;
        if !matches!(self.window_of(host, surface), Some(Ok(_))) {
            return self.surface_capabilities(host, mem, command, index, a, surface, caps);
        }
        let mut block = *a;
        block[1] = match self.host_surface_info(host, mem, scratch, a[0], a[1])? {
            Ok(info) => info,
            Err(e) => return Ok(vk_result(e)),
        };
        // Read before the driver writes its counts over the guest's room.
        let mut lists = Vec::new();
        let head = mem.read_u64(a[2] + offset_of!(BaseStructure, p_next) as u64)?;
        for s_type in [SURFACE_PRESENT_MODE_COMPATIBILITY, LATENCY_SURFACE_CAPABILITIES] {
            if let Some(at) = find_in_chain(mem, head, s_type)? {
                let (room, modes) = (
                    mem.read_u32(at + offset_of!(PresentModeList, count) as u64)?,
                    mem.read_u64(at + offset_of!(PresentModeList, p_present_modes) as u64)?,
                );
                lists.push(GuestList { s_type, at, room, modes });
            }
        }
        let r = self.surface_capabilities(host, mem, command, index, &block, surface, caps)?;
        if r as i32 != result::SUCCESS || lists.is_empty() {
            return Ok(r);
        }
        let of_surface = self.host_present_modes(host, scratch, a[0], surface)?.unwrap_or_default();
        if win32::effective_present_mode(IMMEDIATE, &of_surface) == IMMEDIATE {
            return Ok(r);
        }
        let f = self.read().registry.resolve(index, a[0])?;
        for list in lists {
            // The host's whole list, whatever room the guest had.
            let room = of_surface.len() + SPARE;
            let array = scratch.put(&mode_bytes(&vec![UNWRITTEN; room]));
            let mut node = [0u8; size_of::<PresentModeList>()];
            set_field_u32(&mut node, 0, list.s_type);
            set_field_u32(&mut node, LIST_COUNT, room as u32);
            set_field_u64(&mut node, LIST_MODES, array);
            let node = scratch.put(&node);
            let size = vk::structure(SURFACE_CAPABILITIES_2).expect("in the registry").size as usize;
            let mut answer = vec![0u8; size];
            set_field_u32(&mut answer, 0, SURFACE_CAPABILITIES_2);
            set_field_u64(&mut answer, P_NEXT, node);
            let answer = scratch.put(&answer);
            if host.call(f, &[a[0], block[1], answer], &[]) as u32 as i32 != result::SUCCESS {
                continue;
            }
            let n = (scratch.read_u32(node + offset_of!(PresentModeList, count) as u64)? as usize).min(room);
            let mut modes = read_modes(&*scratch, array, n)?;
            // A driver without the structure's extension writes nothing.
            modes.truncate(modes.iter().position(|&m| m == UNWRITTEN).unwrap_or(n));
            let modes = win32::offered_present_modes(&modes, &of_surface);
            let n = if list.modes == 0 {
                modes.len()
            } else {
                let n = modes.len().min(list.room as usize);
                mem.write(list.modes, &mode_bytes(&modes[..n]))?;
                n
            };
            if !modes.is_empty() {
                mem.write_u32(list.at + offset_of!(PresentModeList, count) as u64, n as u32)?;
            }
        }
        Ok(r)
    }

    /// The bytes `info` of a `VkSwapchainCreateInfoKHR` on a Win32 surface
    /// as the host gets them, and what stands for `IMMEDIATE` on the
    /// swapchain. The inner error is the call's `VkResult`.
    pub(super) fn host_swapchain_info<H: Host<Fn = F>>(
        &self,
        host: &H,
        mem: &dyn Memory,
        scratch: &mut dyn Scratch,
        device: u64,
        token: u64,
        info: &mut [u8],
    ) -> Result<Result<(Immediate, Option<Fifo>), i32>, CallError> {
        const MODE: usize = offset_of!(SwapchainCreateInfo, present_mode);
        let mode = field_u32(info, MODE);
        let head = field_u64(info, P_NEXT);
        let list = match find_in_chain(mem, head, SWAPCHAIN_PRESENT_MODES_CREATE_INFO)? {
            Some(at) => guest_modes(mem, at)?,
            None => Vec::new(),
        };
        let immediate = mode == IMMEDIATE || list.contains(&IMMEDIATE);
        let named = win32::is_fifo(mode) || list.iter().any(|&m| win32::is_fifo(m));
        let mut fifo = named.then(|| Fifo {
            number: 0,
            undrawn: host.undrawn(token, false),
            stand_in: None,
            now: win32::is_fifo(mode),
            pending: false,
        });
        let undrawn = fifo.is_some_and(|f| f.undrawn);
        if !immediate && !undrawn {
            return Ok(Ok((Immediate::default(), fifo)));
        }
        // An unknown device is the forwarded call's error to give.
        let Some(physical) = self.read().physical_of.get(&device).copied() else {
            return Ok(Ok((Immediate::default(), fifo)));
        };
        let surface = field_u64(info, offset_of!(SwapchainCreateInfo, surface));
        let mut modes = self.host_present_modes(host, scratch, physical, surface)?.unwrap_or_default();
        if undrawn {
            let stand_in = [MAILBOX, IMMEDIATE].into_iter().find(|m| modes.contains(m));
            fifo = fifo.map(|f| Fifo { stand_in, ..f });
        }
        let both = immediate && modes.contains(&IMMEDIATE) && modes.contains(&MAILBOX);
        let paced = both.then(|| self.read().paced.contains(&device));
        if paced == Some(true) {
            modes.retain(|&m| m != IMMEDIATE);
        }
        let stand_in = immediate.then(|| win32::effective_present_mode(IMMEDIATE, &modes)).filter(|&m| m != IMMEDIATE);
        let immediate = Immediate { stand_in, paced };
        let host_mode = |m| host_mode(m, immediate, fifo);
        if stand_in.is_none() && fifo.is_none_or(|f| f.stand_in.is_none()) {
            return Ok(Ok((immediate, fifo)));
        }
        set_field_u32(info, MODE, host_mode(mode));
        let mut mapped: Vec<u32> = Vec::with_capacity(list.len());
        for &m in &list {
            let m = host_mode(m);
            if !mapped.contains(&m) {
                mapped.push(m);
            }
        }
        if mapped != list {
            match with_modes(mem, scratch, head, SWAPCHAIN_PRESENT_MODES_CREATE_INFO, &mapped)? {
                Ok(head) => set_field_u64(info, P_NEXT, head),
                Err(e) => return Ok(Err(e)),
            }
        }
        Ok(Ok((immediate, fifo)))
    }

    /// The `VkPresentInfoKHR` at `info` as the host gets it: itself, or a
    /// copy when it names `IMMEDIATE` for a swapchain that has a stand-in.
    pub(super) fn host_present_info(
        &self,
        mem: &dyn Memory,
        scratch: &mut dyn Scratch,
        info: u64,
        swapchains: &[u64],
    ) -> Result<Result<u64, i32>, CallError> {
        let chains: Vec<(Immediate, Option<Fifo>)> = {
            let s = self.read();
            let of = |h: &u64| s.swapchains.get(h).map(|c| (c.immediate, c.fifo)).unwrap_or_default();
            swapchains.iter().map(of).collect()
        };
        if chains.iter().all(|(i, f)| i.stand_in.is_none() && f.is_none_or(|f| f.stand_in.is_none())) {
            return Ok(Ok(info));
        }
        let head = mem.read_u64(info + offset_of!(BaseStructure, p_next) as u64)?;
        let Some(at) = find_in_chain(mem, head, SWAPCHAIN_PRESENT_MODE_INFO)? else { return Ok(Ok(info)) };
        let mut modes = guest_modes(mem, at)?;
        for (mode, (immediate, fifo)) in modes.iter_mut().zip(chains) {
            *mode = host_mode(*mode, immediate, fifo);
        }
        Ok(match with_modes(mem, scratch, head, SWAPCHAIN_PRESENT_MODE_INFO, &modes)? {
            Ok(head) => Ok(relinked(mem, scratch, info, size_of::<PresentInfo>(), head)?),
            Err(e) => Err(e),
        })
    }
}

/// The host's mode for the program's `mode` on a swapchain.
fn host_mode(mode: u32, immediate: Immediate, fifo: Option<Fifo>) -> u32 {
    let stand_in = if mode == IMMEDIATE {
        immediate.stand_in
    } else if win32::is_fifo(mode) {
        fifo.and_then(|f| f.stand_in)
    } else {
        None
    };
    stand_in.unwrap_or(mode)
}

/// The chain at `head` with the [`PresentModeList`] of type `s_type` naming
/// `modes` instead.
fn with_modes(
    mem: &dyn Memory,
    scratch: &mut dyn Scratch,
    head: u64,
    s_type: u32,
    modes: &[u32],
) -> Result<Result<u64, i32>, Fault> {
    let array = scratch.put(&mode_bytes(modes));
    rewrite_chain(mem, scratch, head, &[s_type], |_, mut b| {
        set_field_u32(&mut b, LIST_COUNT, modes.len() as u32);
        set_field_u64(&mut b, LIST_MODES, array);
        Ok(Edit::Replace(b))
    })
}

/// A copy of the `size` bytes of a structure at `addr`, its chain `head`.
fn relinked(mem: &dyn Memory, scratch: &mut dyn Scratch, addr: u64, size: usize, head: u64) -> Result<u64, Fault> {
    let mut bytes = vec![0u8; size];
    mem.read(addr, &mut bytes)?;
    set_field_u64(&mut bytes, P_NEXT, head);
    Ok(scratch.put(&bytes))
}

/// The modes of the guest's [`PresentModeList`] at `at`.
pub(super) fn guest_modes(mem: &dyn Memory, at: u64) -> Result<Vec<u32>, Fault> {
    let n = mem.read_u32(at + offset_of!(PresentModeList, count) as u64)? as usize;
    read_modes(mem, mem.read_u64(at + offset_of!(PresentModeList, p_present_modes) as u64)?, n)
}

/// `n` modes at `at`, read one by one: a count the guest got wrong faults on
/// its array before it costs memory.
fn read_modes<M: Memory + ?Sized>(mem: &M, at: u64, n: usize) -> Result<Vec<u32>, Fault> {
    let mut out = Vec::new();
    for i in 0..n as u64 {
        let element = at.checked_add(i * size_of::<u32>() as u64).ok_or(Fault)?;
        out.push(mem.read_u32(element)?);
    }
    Ok(out)
}

fn mode_bytes(modes: &[u32]) -> Vec<u8> {
    modes.iter().flat_map(|m| m.to_le_bytes()).collect()
}
