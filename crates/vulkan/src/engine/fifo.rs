//! FIFO presents to a window the compositor does not draw (D1090).
//!
//! A Wayland driver without `wp_fifo_v1` waits in a present for the frame of
//! the last FIFO one, for good while the window is not drawn. The host tells
//! before each present whether the driver would ([`Host::fifo_frame`]):
//!
//! - it would: the driver does not get the present. The present's semaphores
//!   are waited for and its fences signalled by empty submissions, and the
//!   program gets `VK_ERROR_OUT_OF_DATE_KHR`, as when a window is resized;
//! - the swapchain it makes next names `MAILBOX` to the driver wherever the
//!   program wrote FIFO, and the host lets its frames go at the pace of the
//!   display (D1091);
//! - once the window is drawn again, that swapchain is out of date in turn,
//!   and the next one is FIFO.

use core::mem::offset_of;

use nt_types::vulkan::{self as vk, BLOCK_SLOTS, Command, result};

use super::present_modes::{SWAPCHAIN_PRESENT_MODE_INFO, guest_modes};
use super::win32_handles::find_in_chain;
use super::{CallError, Engine, FifoFrame, Host, Swapchain, read_handles, vk_result};
use crate::external::SubmitInfo;
use crate::layout::{
    BaseStructure, PresentFences, PresentInfo, PresentWait2Info, field_u64, set_field_u32, set_field_u64,
};
use crate::memory::{Memory, Scratch};
use crate::win32;

const SUBMIT_INFO: u32 = 4;
const SWAPCHAIN_PRESENT_FENCE_INFO: u32 = 1_000_275_001;
/// `VK_TIMEOUT`.
const TIMEOUT: i32 = 2;
const STAGE_ALL_COMMANDS: u32 = 0x1_0000;
/// How long a wait for a present stays in the driver before it is looked
/// whether the window is drawn. A driver that counts a frame as shown when
/// nothing tells for a while (Mesa: 100 ms per frame under way) does so
/// within it.
const WAIT: u64 = 500_000_000;
/// The same once the window is known not to be drawn: its frames have their
/// pace from [`Host::fifo_frame`], and this adds none (D1091).
const WAIT_UNDRAWN: u64 = 1_000_000;
/// How long a `vkWaitForPresent2KHR` stays in the driver before the window's
/// size is looked at (D1102): a little more than a frame at 60 Hz.
/// `vkWaitForPresentKHR` keeps [`WAIT`], for the driver's own count above.
const WAIT_RESIZED: u64 = 20_000_000;

impl<F: Copy> Engine<F> {
    /// Before the driver gets the present at `info`: whether it may.
    pub(super) fn fifo_frames<H: Host<Fn = F>>(
        &self,
        host: &H,
        mem: &dyn Memory,
        info: u64,
        swapchains: &[u64],
    ) -> Result<bool, CallError> {
        {
            let s = self.read();
            if !swapchains.iter().any(|h| s.swapchains.get(h).is_some_and(|c| c.fifo.is_some())) {
                return Ok(true);
            }
        }
        let head = mem.read_u64(info + offset_of!(BaseStructure, p_next) as u64)?;
        let modes = match find_in_chain(mem, head, SWAPCHAIN_PRESENT_MODE_INFO)? {
            Some(at) => guest_modes(mem, at)?,
            None => Vec::new(),
        };
        let mut frames = Vec::new();
        {
            let mut s = self.write();
            for (i, h) in swapchains.iter().enumerate() {
                let Some(c) = s.swapchains.get_mut(h) else { continue };
                let (token, Some(f)) = (c.token, &mut c.fifo) else { continue };
                f.now = modes.get(i).map_or(f.now, |&m| win32::is_fifo(m));
                let stand_in = f.stand_in.is_some();
                if f.now || f.pending {
                    frames.push((token, FifoFrame { swapchain: f.number, fifo: f.now, stand_in }));
                }
                f.pending = f.now && !stand_in;
            }
        }
        // With no lock held: this waits for the compositor.
        Ok(frames.iter().all(|&(token, f)| host.fifo_frame(token, f)))
    }

    /// The present at `info` of `queue` the driver does not get because the
    /// window is not drawn: its swapchains are out of date.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn drop_present<H: Host<Fn = F>>(
        &self,
        host: &H,
        mem: &dyn Memory,
        scratch: &mut dyn Scratch,
        queue: u64,
        info: u64,
        swapchains: &[u64],
        results: u64,
    ) -> Result<u64, CallError> {
        {
            let mut s = self.write();
            for h in swapchains {
                if let Some(c) = s.swapchains.get_mut(h) {
                    c.dropped = true;
                }
            }
        }
        let r = self.refuse_present(host, mem, scratch, queue, info)?;
        if r < 0 {
            return Ok(vk_result(r));
        }
        if results != 0 {
            mem.write(results, &result::ERROR_OUT_OF_DATE_KHR.to_le_bytes().repeat(swapchains.len()))?;
        }
        Ok(vk_result(result::ERROR_OUT_OF_DATE_KHR))
    }

    /// What the present at `info` does on `queue` although nothing is
    /// presented: a present that is out of date or whose surface is lost still
    /// waits for its semaphores and signals its fences (the specification,
    /// "vkQueuePresentKHR"). The `VkResult` of that.
    pub(super) fn refuse_present<H: Host<Fn = F>>(
        &self,
        host: &H,
        mem: &dyn Memory,
        scratch: &mut dyn Scratch,
        queue: u64,
        info: u64,
    ) -> Result<i32, CallError> {
        let count = mem.read_u32(info + offset_of!(PresentInfo, wait_semaphore_count) as u64)?;
        let semaphores = match count {
            0 => Vec::new(),
            n => {
                read_handles(mem, mem.read_u64(info + offset_of!(PresentInfo, p_wait_semaphores) as u64)?, n as usize)?
            }
        };
        let head = mem.read_u64(info + offset_of!(BaseStructure, p_next) as u64)?;
        let mut fences = match find_in_chain(mem, head, SWAPCHAIN_PRESENT_FENCE_INFO)? {
            Some(at) => {
                let n = mem.read_u32(at + offset_of!(PresentFences, swapchain_count) as u64)?;
                read_handles(mem, mem.read_u64(at + offset_of!(PresentFences, p_fences) as u64)?, n as usize)?
            }
            None => Vec::new(),
        };
        fences.retain(|&f| f != 0);
        let index = vk::command_index("vkQueueSubmit").expect("in the registry");
        let f = self.read().registry.resolve(index, queue)?;
        let mut submit = [0u8; size_of::<SubmitInfo>()];
        set_field_u32(&mut submit, 0, SUBMIT_INFO);
        set_field_u32(&mut submit, offset_of!(SubmitInfo, wait_semaphore_count), count);
        let handles: Vec<u8> = semaphores.iter().flat_map(|h| h.to_le_bytes()).collect();
        let stages: Vec<u8> = semaphores.iter().flat_map(|_| STAGE_ALL_COMMANDS.to_le_bytes()).collect();
        set_field_u64(&mut submit, offset_of!(SubmitInfo, p_wait_semaphores), scratch.put(&handles));
        set_field_u64(&mut submit, offset_of!(SubmitInfo, p_wait_dst_stage_mask), scratch.put(&stages));
        let submit = scratch.put(&submit);
        // One submission waits; a fence each.
        for i in 0..fences.len().max(1) {
            let fence = fences.get(i).copied().unwrap_or(0);
            let r =
                host.call(f, &[queue, u64::from(i == 0), if i == 0 { submit } else { 0 }, fence], &[]) as u32 as i32;
            if r < 0 {
                return Ok(r);
            }
        }
        Ok(result::SUCCESS)
    }

    /// `vkWaitForPresentKHR(device, swapchain, presentId, timeout)` and
    /// `vkWaitForPresent2KHR(device, swapchain, pInfo)`: a present the driver
    /// did not get is never shown, and one to a window that has changed its
    /// size may not be before the program presents at the new size (D1102).
    #[allow(clippy::too_many_arguments)]
    pub(super) fn wait_for_present<H: Host<Fn = F>>(
        &self,
        host: &H,
        mem: &dyn Memory,
        scratch: &mut dyn Scratch,
        command: &Command,
        index: u16,
        a: &[u64; BLOCK_SLOTS],
        two: bool,
    ) -> Result<u64, CallError> {
        const TIMEOUT_AT: usize = offset_of!(PresentWait2Info, timeout);
        let mut info = [0u8; size_of::<PresentWait2Info>()];
        let mut left = a[3];
        if two {
            mem.read(a[2], &mut info)?;
            left = field_u64(&info, TIMEOUT_AT);
        }
        let mut block = *a;
        // The timeout in `block`, and the time since the last look whether
        // the window is drawn.
        let (mut given, mut unlooked) = (None, 0);
        loop {
            let chain = self.read().swapchains.get(&a[1]).copied();
            let Some(Swapchain { token, fifo, dropped, .. }) = chain.filter(|c| two || c.fifo.is_some()) else {
                return self.forward(host, command, index, a);
            };
            if dropped {
                return Ok(vk_result(result::ERROR_OUT_OF_DATE_KHR));
            }
            let undrawn = fifo.is_some_and(|f| f.undrawn);
            let slice = left.min(match (undrawn, two) {
                (true, _) => WAIT_UNDRAWN,
                (false, true) => WAIT_RESIZED,
                (false, false) => WAIT,
            });
            if given != Some(slice) {
                given = Some(slice);
                if two {
                    set_field_u64(&mut info, TIMEOUT_AT, slice);
                    block[2] = scratch.put(&info);
                } else {
                    block[3] = slice;
                }
            }
            let r = self.forward(host, command, index, &block)?;
            if left != u64::MAX {
                left -= slice;
            }
            if r as u32 as i32 != TIMEOUT || left == 0 {
                return Ok(r);
            }
            if let Some(Err(e)) = self.swapchain_window(host, a[1]) {
                return Ok(vk_result(e));
            }
            unlooked += slice;
            if fifo.is_none() || !undrawn && unlooked < WAIT {
                continue;
            }
            unlooked = 0;
            if host.undrawn(token, true) {
                // The frame may never be shown. A swapchain made for that
                // goes on; a FIFO one is out of date.
                return Ok(vk_result(if undrawn { result::SUCCESS } else { result::ERROR_OUT_OF_DATE_KHR }));
            }
        }
    }
}
