//! `MinwineVulkan` (D754): vulkan-1.dll's one call, served by the
//! `vulkan` crate's engine over the host loader (`sys::vulkan`) and the
//! guest's memory.
//!
//! The engine is the process's: one per guest process, shared by its
//! threads. A call runs on the calling thread's host stack, so a driver
//! call that blocks (`vkWaitForFences`) blocks that thread only.

use std::ffi::CString;
use std::sync::OnceLock;

use guest_mem::{GuestMemory, GuestMemoryExt, GuestPtr};
use nt_types::NtStatus;
use nt_types::vulkan::BLOCK_SLOTS;
use sys::vulkan::{self as host, VkFn};

use crate::wsi::WindowSystem;
use vulkan::engine::{CallError, Engine, Host, WaylandWindow};
use vulkan::memory::{Fault, HostScratch, Memory};
use vulkan::surface::Snapshot;

/// The host's loader and the process's windows, for the engine.
struct SysHost<'a> {
    windows: &'a dyn WindowSystem,
}

impl Host for SysHost<'_> {
    type Fn = VkFn;

    fn available(&self) -> bool {
        host::loader().is_some()
    }

    fn instance_proc(&self, instance: u64, name: &str) -> Option<VkFn> {
        host::loader()?.instance_proc(instance, &CString::new(name).ok()?)
    }

    fn device_proc(&self, instance: u64, device: u64, name: &str) -> Option<VkFn> {
        host::loader()?.device_lookup(instance)?.proc(device, &CString::new(name).ok()?)
    }

    fn call(&self, f: VkFn, ints: &[u64], floats: &[f32]) -> u64 {
        host::call(f, ints, floats).expect("the generator bounds every shape")
    }

    fn acquire_window(&self, hwnd: u64) -> Result<WaylandWindow, i32> {
        self.windows.acquire(hwnd)
    }

    fn release_window(&self, token: u64) {
        self.windows.release(token);
    }

    fn window_snapshot(&self, token: u64) -> Option<Snapshot> {
        self.windows.snapshot(token)
    }

    fn wayland_display(&self) -> u64 {
        self.windows.wayland_display()
    }
}

/// The guest's memory, for the engine.
struct Guest<'a>(&'a dyn GuestMemory);

impl Memory for Guest<'_> {
    fn read(&self, addr: u64, buf: &mut [u8]) -> Result<(), Fault> {
        self.0.read(addr, buf).map_err(|_| Fault)
    }

    fn write(&self, addr: u64, data: &[u8]) -> Result<(), Fault> {
        self.0.write(addr, data).map_err(|_| Fault)
    }
}

fn engine() -> &'static Engine<VkFn> {
    static ENGINE: OnceLock<Engine<VkFn>> = OnceLock::new();
    ENGINE.get_or_init(Engine::new)
}

/// One call: the result slot written and `STATUS_SUCCESS`; a bad guest
/// pointer is `STATUS_ACCESS_VIOLATION`, a handle the host never returned
/// `STATUS_INVALID_HANDLE` (the DLL's thunk then answers
/// `VK_ERROR_INITIALIZATION_FAILED`).
pub(crate) fn call(
    windows: &dyn WindowSystem,
    mem: &dyn GuestMemory,
    command: u16,
    block: &[u64; BLOCK_SLOTS],
    result: GuestPtr<u64>,
) -> NtStatus {
    let mut scratch = HostScratch::new();
    match engine().call(&SysHost { windows }, &Guest(mem), &mut scratch, command, block) {
        Ok(v) => match mem.write_u64(result.addr(), v) {
            Ok(()) => NtStatus::SUCCESS,
            Err(_) => NtStatus::ACCESS_VIOLATION,
        },
        Err(CallError::Fault) => NtStatus::ACCESS_VIOLATION,
        Err(CallError::Dispatch(_)) => NtStatus::INVALID_HANDLE,
    }
}
