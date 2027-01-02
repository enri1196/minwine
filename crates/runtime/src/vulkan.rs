//! `MinwineVulkan` (D754): vulkan-1.dll's one call, served by the
//! `vulkan` crate's engine over the host loader (`sys::vulkan`) and the
//! guest's memory.
//!
//! The engine is the process's: one per guest process, shared by its
//! threads. A call runs on the calling thread's host gate stack, so a
//! driver call that blocks (`vkWaitForFences`) blocks that thread only.

use std::collections::BTreeSet;
use std::ffi::CString;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

use guest_mem::{GuestMemory, GuestMemoryExt, GuestPtr};
use nt_types::NtStatus;
use nt_types::vulkan::{BLOCK_SLOTS, Ret};
use sys::vulkan::{self as host, VkFn};

use std::os::fd::IntoRawFd;

use gateway::InProcessGateway;
use nt_layer::gpushare::{GpuKind, SharedGpuObject};
use nt_types::vulkan::result;

use crate::wsi::WindowSystem;
use vulkan::dispatch::DispatchError;
use vulkan::engine::{CallError, Class, Engine, FifoFrame, Host, Shared, WaylandWindow};
use vulkan::low_memory::Space;
use vulkan::memory::{Fault, HostScratch, Memory};
use vulkan::surface::Snapshot;

pub(crate) mod x86;

/// The host's loader, the process's windows and its handle table (for
/// the shared GPU objects of D938), for the engine.
struct SysHost<'a> {
    windows: &'a dyn WindowSystem,
    nt: Option<&'a InProcessGateway>,
    /// The process is a 32-bit one.
    program32: bool,
}

/// The handle table's kind of a Vulkan object's payload.
fn gpu_kind(class: Class) -> GpuKind {
    match class {
        Class::Memory => GpuKind::Resource,
        Class::Semaphore => GpuKind::Semaphore,
        Class::Fence => GpuKind::Fence,
    }
}

/// `VK_ERROR_INVALID_EXTERNAL_HANDLE`.
const INVALID_EXTERNAL_HANDLE: i32 = vulkan::external::ERROR_INVALID_EXTERNAL_HANDLE;

impl Host for SysHost<'_> {
    type Fn = VkFn;

    fn available(&self) -> bool {
        host::loader().is_some()
    }

    fn program32(&self) -> bool {
        self.program32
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
        // A host extension's changes to the environment, if any, were logged
        // by that extension when they were first put back (D804, D837).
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

    fn presenting<R>(&self, tokens: &[u64], present: impl FnOnce() -> R) -> R {
        let windows: Vec<u64> = tokens.iter().filter_map(|&t| self.windows.window_of(t)).collect();
        let _presenting = sys::sdl::presenting(&windows);
        present()
    }

    fn fifo_frame(&self, token: u64, f: FifoFrame) -> bool {
        self.windows.fifo_frame(token, f)
    }

    fn undrawn(&self, token: u64, look: bool) -> bool {
        self.windows.undrawn(token, look)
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

    fn share_fd(&self, fd: i32, class: Class, name: Option<&[u16]>) -> Result<Shared, i32> {
        // The driver's export: a descriptor this process now owns.
        let owned = sys::shm::adopt_fd(fd).ok_or(INVALID_EXTERNAL_HANDLE)?;
        let Some(nt) = self.nt else { return Err(result::ERROR_OUT_OF_HOST_MEMORY) };
        // A name in use, or a bad one (inferred: Vulkan has no closer code).
        let obj = nt
            .with_nt_layer(|b| b.share_gpu(owned, gpu_kind(class), name))
            .map_err(|_| result::ERROR_OUT_OF_HOST_MEMORY)?;
        Ok(obj)
    }

    fn open_shared(&self, shared: &Shared, access: u32, inherit: bool) -> Result<u64, i32> {
        let obj = shared.clone().downcast::<SharedGpuObject>().map_err(|_| INVALID_EXTERNAL_HANDLE)?;
        let nt = self.nt.ok_or(result::ERROR_OUT_OF_HOST_MEMORY)?;
        nt.with_nt_layer(|b| b.open_gpu_shared(&obj, access, inherit))
            .map(|h| h.0)
            .map_err(|_| result::ERROR_OUT_OF_HOST_MEMORY)
    }

    fn shared_of_handle(&self, handle: u64, class: Class) -> Option<Shared> {
        let obj = self.nt?.with_nt_layer(|b| b.gpu_shared(nt_types::Handle(handle), gpu_kind(class))).ok()?;
        Some(obj.plain())
    }

    fn shared_by_name(&self, name: &[u16], class: Class) -> Option<Shared> {
        let obj = self.nt?.with_nt_layer(|b| b.gpu_shared_by_name(name, gpu_kind(class))).ok()?;
        Some(obj.plain())
    }

    fn global_of(&self, shared: &Shared) -> Result<u64, i32> {
        let obj = shared.clone().downcast::<SharedGpuObject>().map_err(|_| INVALID_EXTERNAL_HANDLE)?;
        let nt = self.nt.ok_or(result::ERROR_OUT_OF_HOST_MEMORY)?;
        nt.with_nt_layer(|b| b.gpu_global(&obj)).map(u64::from).map_err(|_| result::ERROR_OUT_OF_HOST_MEMORY)
    }

    fn shared_of_global(&self, handle: u64, class: Class) -> Option<Shared> {
        // A `HANDLE` of 64 bits whose high half the program left as it was.
        let obj = self.nt?.with_nt_layer(|b| b.gpu_shared_of_global(handle as u32, gpu_kind(class)))?;
        Some(obj)
    }

    fn dup_shared(&self, shared: &Shared) -> Option<i32> {
        Some(shared.downcast_ref::<SharedGpuObject>()?.dup_fd()?.into_raw_fd())
    }

    fn close_fd(&self, fd: i32) {
        drop(sys::shm::adopt_fd(fd));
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

/// [`Engine::paced`].
pub(crate) fn paced(token: u64) -> bool {
    engine().paced(token)
}

/// [`Engine::pace`].
pub(crate) fn pace(token: u64) -> bool {
    engine().pace(token)
}

/// [`Engine::unpace`].
pub(crate) fn unpace() {
    engine().unpace();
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
///
/// `space` is there for a 32-bit process (D1165): its calls are converted.
pub(crate) fn call(
    (windows, nt): (&dyn WindowSystem, Option<&InProcessGateway>),
    space: Option<&dyn Space>,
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
    if let Some(counts) = gate_counts() {
        counts[usize::from(command)].fetch_add(1, Ordering::Relaxed);
    }
    let (host, guest) = (SysHost { windows, nt, program32: space.is_some() }, Guest(mem));
    let r = host::running(command, || match space {
        Some(space) => x86::call(&host, space, log, &guest, command, block),
        None => engine().call(&host, &guest, &mut HostScratch::new(), command, block).map_err(|e| {
            report_void(log, command, e);
            status_of(e)
        }),
    });
    match r {
        Ok(v) => match mem.write_u64(result.addr(), v) {
            Ok(()) => NtStatus::SUCCESS,
            Err(_) => NtStatus::ACCESS_VIOLATION,
        },
        Err(s) => s,
    }
}

/// The status of a call that did not run.
fn status_of(e: CallError) -> NtStatus {
    match e {
        CallError::Fault => NtStatus::ACCESS_VIOLATION,
        CallError::Dispatch(_) => NtStatus::INVALID_HANDLE,
    }
}

/// The host variable that turns on the count of the commands that take the
/// gate rather than a direct call.
pub const GATE_COUNTS_VAR: &str = "MINWINE_VULKAN_GATE_COUNTS";

/// Whether a value of [`GATE_COUNTS_VAR`] turns the count on: set, not
/// empty, not `0` or `off`.
fn counts_wanted(value: Option<&std::ffi::OsStr>) -> bool {
    value.is_some_and(|v| !v.is_empty() && v != "0" && !v.eq_ignore_ascii_case("off"))
}

/// One counter per command, when [`GATE_COUNTS_VAR`] asks for them; the
/// variable is read once. Off, a gate call pays one load and a branch.
fn gate_counts() -> Option<&'static [AtomicU64]> {
    static COUNTS: OnceLock<Option<Box<[AtomicU64]>>> = OnceLock::new();
    COUNTS
        .get_or_init(|| {
            counts_wanted(std::env::var_os(GATE_COUNTS_VAR).as_deref())
                .then(|| nt_types::vulkan::COMMANDS.iter().map(|_| AtomicU64::new(0)).collect())
        })
        .as_deref()
}

/// The process ends: the counts of the commands that took the gate, through
/// `log`, once, when they are on.
pub(crate) fn report_gate_counts(log: &dyn Fn(&str)) {
    static REPORTED: AtomicBool = AtomicBool::new(false);
    let Some(counts) = gate_counts() else { return };
    if REPORTED.swap(true, Ordering::AcqRel) {
        return;
    }
    let counts: Vec<u64> = counts.iter().map(|c| c.load(Ordering::Relaxed)).collect();
    for line in gate_count_lines(&counts) {
        log(&line);
    }
}

/// The report's lines: a total, then each command with a count, most
/// first (by name on a tie).
fn gate_count_lines(counts: &[u64]) -> Vec<String> {
    let mut used: Vec<(u64, &str)> =
        counts.iter().zip(nt_types::vulkan::COMMANDS).filter(|(n, _)| **n != 0).map(|(&n, c)| (n, c.name)).collect();
    used.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(b.1)));
    let total: u64 = used.iter().map(|(n, _)| n).sum();
    let mut lines = vec![format!("vulkan: {total} calls of {} commands took the gate ({GATE_COUNTS_VAR})", used.len())];
    lines.extend(used.iter().map(|(n, name)| format!("vulkan: gate {n:>12} {name}")));
    lines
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

    #[test]
    fn the_gate_count_is_asked_for_by_a_value_that_is_not_off() {
        use std::ffi::OsStr;
        assert!(!counts_wanted(None));
        for off in ["", "0", "off", "OFF"] {
            assert!(!counts_wanted(Some(OsStr::new(off))), "{off:?}");
        }
        for on in ["1", "yes", "on"] {
            assert!(counts_wanted(Some(OsStr::new(on))), "{on:?}");
        }
    }

    #[test]
    fn gate_counts_list_the_commands_used_most_first() {
        let index = |n: &str| usize::from(nt_types::vulkan::command_index(n).unwrap());
        let mut counts = vec![0u64; nt_types::vulkan::COMMANDS.len()];
        counts[index("vkResetFences")] = 3;
        counts[index("vkDestroyBufferView")] = 51;
        counts[index("vkAcquireNextImageKHR")] = 3;
        assert_eq!(
            gate_count_lines(&counts),
            [
                "vulkan: 57 calls of 3 commands took the gate (MINWINE_VULKAN_GATE_COUNTS)",
                "vulkan: gate           51 vkDestroyBufferView",
                "vulkan: gate            3 vkAcquireNextImageKHR",
                "vulkan: gate            3 vkResetFences",
            ]
        );
        assert_eq!(
            gate_count_lines(&vec![0; nt_types::vulkan::COMMANDS.len()]),
            ["vulkan: 0 calls of 0 commands took the gate (MINWINE_VULKAN_GATE_COUNTS)"]
        );
    }
}
