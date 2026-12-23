//! `VK_EXT_debug_utils`, offered whatever the host has (D1086).
//!
//! The Khronos loader offers the extension on Windows without any driver's
//! help, so programs may count on it. Names, tags and labels go to the
//! host's functions when the host has the extension (its driver and layers
//! then show them), and succeed without effect when it has not. A messenger
//! is a handle of minwine's own that never fires: the host is never given
//! the program's callback, neither here nor in an instance's chain
//! (`copy_chain`), since host code may not call the guest.

use core::mem::offset_of;

use nt_types::vulkan::{BLOCK_SLOTS, Command, result};

use super::{CallError, Engine, Host, vk_result};
use crate::dispatch::DispatchError;
use crate::layout::DebugUtilsObject;
use crate::memory::Memory;

/// `VK_OBJECT_TYPE_DEBUG_UTILS_MESSENGER_EXT`: the one kind of Vulkan object
/// whose handles are minwine's (a Win32 surface's is the host's own).
const OBJECT_TYPE_MESSENGER: u32 = 1_000_128_000;

impl<F: Copy> Engine<F> {
    /// `vkCreateDebugUtilsMessengerEXT(instance, pCreateInfo, pAllocator,
    /// pMessenger)`: a handle no other messenger has; its callback is never
    /// called.
    pub(super) fn create_messenger(&self, mem: &dyn Memory, a: &[u64; BLOCK_SLOTS]) -> Result<u64, CallError> {
        let messenger = {
            let mut s = self.write();
            if !s.registry.has_instance(a[0]) {
                return Err(DispatchError::UnknownHandle.into());
            }
            if !s.debug_instances.contains(&a[0]) {
                return Ok(vk_result(result::ERROR_EXTENSION_NOT_PRESENT));
            }
            s.last_messenger += 1;
            s.last_messenger
        };
        mem.write_u64(a[3], messenger)?;
        Ok(vk_result(result::SUCCESS))
    }

    /// `vkDestroyDebugUtilsMessengerEXT` and `vkSubmitDebugUtilsMessageEXT`:
    /// nothing is kept for a messenger, and none fires.
    pub(super) fn messenger_no_op(&self, a: &[u64; BLOCK_SLOTS]) -> Result<u64, CallError> {
        if self.read().registry.has_instance(a[0]) { Ok(0) } else { Err(DispatchError::UnknownHandle.into()) }
    }

    /// `vkSetDebugUtilsObjectNameEXT` and `vkSetDebugUtilsObjectTagEXT`: a
    /// messenger's handle never reaches the host, which does not know it.
    pub(super) fn name_object<H: Host<Fn = F>>(
        &self,
        host: &H,
        mem: &dyn Memory,
        command: &Command,
        index: u16,
        a: &[u64; BLOCK_SLOTS],
    ) -> Result<u64, CallError> {
        if mem.read_u32(a[1] + offset_of!(DebugUtilsObject, object_type) as u64)? == OBJECT_TYPE_MESSENGER {
            return Ok(vk_result(result::SUCCESS));
        }
        self.forward_if_host_has(host, command, index, a)
    }

    /// The host's function, or `VK_SUCCESS` (nothing for a label) without
    /// effect when the host lacks the extension.
    pub(super) fn forward_if_host_has<H: Host<Fn = F>>(
        &self,
        host: &H,
        command: &Command,
        index: u16,
        a: &[u64; BLOCK_SLOTS],
    ) -> Result<u64, CallError> {
        match self.forward(host, command, index, a) {
            Err(CallError::Dispatch(DispatchError::NoFunction)) => Ok(vk_result(result::SUCCESS)),
            r => r,
        }
    }
}
