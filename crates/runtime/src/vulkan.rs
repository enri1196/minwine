//! `MinwineVulkan` (D754): vulkan-1.dll's one call, served by the
//! `vulkan` crate's engine over the host loader (`sys::vulkan`) and the
//! guest's memory.
//!
//! The engine is the process's: one per guest process, shared by its
//! threads. A call runs on the calling thread's host gate stack, so a
//! driver call that blocks (`vkWaitForFences`) blocks that thread only.

use std::collections::BTreeSet;
use std::ffi::CString;
use std::sync::{Mutex, OnceLock};

use guest_mem::{GuestMemory, GuestMemoryExt, GuestPtr};
use nt_types::NtStatus;
use nt_types::vulkan::{BLOCK_SLOTS, Ret};
use sys::vulkan::{self as host, VkFn};

use crate::wsi::WindowSystem;
use vulkan::dispatch::DispatchError;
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

    fn before_create(&self) {
        // The Steam client's changes, if any, were logged by the steam
        // engine when they were first put back (D804).
        sys::hostenv::restore();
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

    fn adapter_luid(&self, minor: u32) -> Option<u64> {
        self.windows.adapter_luid(minor)
    }

    fn publish_device(&self, device: u64, fns: &[(u16, VkFn)]) {
        host::publish_device(device, fns);
    }

    fn withdraw_device(&self, device: u64) {
        host::withdraw_device(device);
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

/// One call: the result slot written and `STATUS_SUCCESS`. A bad pointer
/// the engine reads or writes itself (a create info, a count, an output
/// handle, a copied `pNext` node) is `STATUS_ACCESS_VIOLATION`, a handle
/// the host never returned `STATUS_INVALID_HANDLE`; the DLL's thunk then
/// answers its return kind's failure value (D761). A `void` command has no
/// result to show the failure in, so it is logged, once per command.
///
/// Pointers passed through to the driver unread are not checked: a bad one
/// faults in the driver, in host code, and ends the process after a line
/// naming the command (D761, an exception to invariant 2).
pub(crate) fn call(
    windows: &dyn WindowSystem,
    log: &dyn Fn(&str),
    mem: &dyn GuestMemory,
    command: u16,
    block: &[u64; BLOCK_SLOTS],
    result: GuestPtr<u64>,
) -> NtStatus {
    // D827: the address of the directory of direct calls.
    if command == nt_types::vulkan::FAST_DEVICES {
        return match mem.write_u64(result.addr(), host::fast_devices()) {
            Ok(()) => NtStatus::SUCCESS,
            Err(_) => NtStatus::ACCESS_VIOLATION,
        };
    }
    let mut scratch = HostScratch::new();
    let r = host::running(command, || engine().call(&SysHost { windows }, &Guest(mem), &mut scratch, command, block));
    if let Err(e) = r {
        report_void(log, command, e);
    }
    match r {
        Ok(v) => match mem.write_u64(result.addr(), v) {
            Ok(()) => NtStatus::SUCCESS,
            Err(_) => NtStatus::ACCESS_VIOLATION,
        },
        Err(CallError::Fault) => NtStatus::ACCESS_VIOLATION,
        Err(CallError::Dispatch(_)) => NtStatus::INVALID_HANDLE,
    }
}

/// The diagnostic of a failed `void` command (invariant 5), once per
/// command and process.
fn report_void(log: &dyn Fn(&str), command: u16, e: CallError) {
    let Some(c) = nt_types::vulkan::command(command).filter(|c| c.ret == Ret::Void) else { return };
    static REPORTED: Mutex<BTreeSet<u16>> = Mutex::new(BTreeSet::new());
    if !REPORTED.lock().unwrap_or_else(|p| p.into_inner()).insert(command) {
        return;
    }
    log(&void_failure(c.name, e));
}

/// The text of [`report_void`]'s line.
fn void_failure(name: &str, e: CallError) -> String {
    let why = match e {
        CallError::Fault => "a pointer minwine reads for its own rules is bad",
        CallError::Dispatch(DispatchError::UnknownHandle) => "its first handle is not one the host returned",
        CallError::Dispatch(DispatchError::NoFunction) => "the host's loader has no such function",
    };
    format!("vulkan: {name} did nothing: {why} (reported once per command)")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn void_failures_name_the_command_and_the_reason() {
        let unknown = CallError::Dispatch(DispatchError::UnknownHandle);
        assert_eq!(
            void_failure("vkCmdDraw", unknown),
            "vulkan: vkCmdDraw did nothing: its first handle is not one the host returned (reported once per command)"
        );
        let lines = std::cell::RefCell::new(Vec::new());
        let log = |m: &str| lines.borrow_mut().push(m.to_string());
        let draw = nt_types::vulkan::command_index("vkCmdDraw").unwrap();
        let submit = nt_types::vulkan::command_index("vkQueueSubmit").unwrap();
        report_void(&log, draw, unknown);
        report_void(&log, draw, CallError::Fault);
        report_void(&log, submit, unknown);
        assert_eq!(lines.borrow().len(), 1, "once per command; a VkResult command shows its failure itself");
    }
}
