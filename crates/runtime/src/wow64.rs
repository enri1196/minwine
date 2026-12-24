//! A process whose exe is i386 (WoW64; D1124 to D1130): its 32-bit structures
//! and how the host calls its 32-bit code.
//!
//! The process keeps the 64-bit structures the host works with (the PEB,
//! each thread's TEB64 and its process parameters), all placed below the
//! process's 32-bit limit. Beside them it gets what 32-bit code reads: the
//! PEB32, the 32-bit process parameters and, in each thread's TEB block,
//! the TEB32 at the TEB64 plus `0x2000`.

use std::sync::atomic::{AtomicU64, Ordering};

use loader::process::x86::{self as lp32, TebInfo32};
use loader::process::{self as lp, PebInfo, ProcessParams};
use nt_types::abi::Peb;
use pe::Image;
use sys::entry::{GuestReturn, Win64CallFrame};

use crate::RunError;
use crate::dispatch::GuestCaller;
use crate::process::{ExeInfo, Process, ProcessSpec, place};
use crate::vm::{Host, Protect, Vm};

/// `IMAGE_FILE_LARGE_ADDRESS_AWARE`.
const LARGE_ADDRESS_AWARE: u16 = 0x20;

/// The end (exclusive) of what an i386 exe's code can address (D1124, D1128):
/// `0x7FFF_0000`, or `0xFFFF_0000` for a large-address-aware exe.
pub fn limit32(image: &Image) -> u64 {
    if image.characteristics & LARGE_ADDRESS_AWARE != 0 { 0xFFFF_0000 } else { 0x7FFF_0000 }
}

/// `IMAGE_DLLCHARACTERISTICS_NX_COMPAT`.
const NX_COMPAT: u16 = 0x100;

/// Whether data pages run in the process of an i386 exe: data execution
/// prevention is off for one that is not marked compatible with it, the
/// default OptIn policy (D1199).
pub fn data_runs(image: &Image) -> bool {
    image.dll_characteristics & NX_COMPAT == 0
}

/// An address 32-bit code is handed: below 4 GiB, or the start fails.
fn addr32(what: &'static str, v: u64) -> Result<u32, RunError> {
    u32::try_from(v).map_err(|_| RunError::Host { what, err: format!("{v:#x} is above 4 GiB (D1124)") })
}

/// What the call thunks need of a WoW64 process (D1132): its PEB, the
/// PEB32 32-bit code is given instead, and the highest address 32-bit code
/// can use.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Wow64Process {
    pub peb64: u64,
    pub peb32: u64,
    pub user_max: u64,
    /// The 32-bit entry of the transition page, each TEB32's
    /// `WOW32Reserved` (D1128).
    pub transition: u32,
}

/// What 32-bit code starts with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Process32 {
    pub peb: u32,
    pub teb: u32,
    pub stack_base: u32,
    pub entry: u32,
}

/// The 32-bit half of a built process `p` (D1124): the environment block
/// again, the 32-bit process parameters, the PEB32, and the main thread's
/// TEB32 in its TEB block. `transition` is the 32-bit entry of the
/// transition page, for `WOW32Reserved` (D1128).
pub fn build32<H: Host>(
    vm: &mut Vm<H>,
    spec: &ProcessSpec,
    exe: &ExeInfo,
    p: &Process,
    transition: u32,
) -> Result<Process32, RunError> {
    let mut argv = vec![spec.image_path.clone()];
    argv.extend(spec.args.iter().cloned());
    let command_line = match &spec.command_line {
        Some(c) => c.clone(),
        None => lp::command_line(&argv)?,
    };
    let env_block = lp32::environment32(&match &spec.environment_block {
        Some(b) => b.clone(),
        None => lp::environment_block(&lp::environment(spec.number_of_processors, &spec.env)?)?,
    });
    let env_size = env_block.len() as u64;
    let environment = place(vm, "environment (32-bit)", None, env_block.len(), Protect::ReadWrite, |_| Ok(env_block))?;
    let env32 = addr32("the 32-bit environment", environment)?;
    let mut params = ProcessParams::new(spec.image_path.clone(), command_line, environment, env_size);
    params.current_directory = spec.current_directory_path.clone();
    params.std_handles = spec.std_handles;
    params.current_directory_handle = spec.current_directory;
    if spec.console {
        params.console_handle = nt_types::console::CONNECTION_MARKER;
    }
    params.console_flags = spec.console_flags;
    params.show_window = spec.show_window;
    params.runtime_data = spec.runtime_data.clone();
    let len = lp32::process_parameters_len(&params)?;
    let process_parameters = place(vm, "process parameters (32-bit)", None, len, Protect::ReadWrite, |base| {
        Ok(lp32::process_parameters(&params, addr32("the 32-bit process parameters", base)?, env32)?)
    })?;
    let peb_info = PebInfo {
        image_base: exe.base,
        process_parameters,
        number_of_processors: spec.number_of_processors,
        subsystem: exe.subsystem,
        subsystem_version: exe.subsystem_version,
    };
    let image_base = addr32("the exe", exe.base)?;
    let pp = addr32("the 32-bit process parameters", process_parameters)?;
    let peb =
        place(vm, "PEB32", None, Peb::ALLOC_SIZE, Protect::ReadWrite, |_| Ok(lp32::peb(&peb_info, image_base, pp)))?;
    let peb = addr32("the PEB32", peb)?;
    let stack = Stack32 { base: p.stack_base, limit: p.stack_limit, deallocation: p.deallocation_stack };
    let ids = (spec.process_id as u32, spec.thread_id as u32);
    let teb = write_teb32(vm, p.teb, peb, stack, ids, transition)?;
    let stack_base = addr32("the stack", p.stack_base)?;
    Ok(Process32 { peb, teb, stack_base, entry: addr32("the exe's entry point", p.entry)? })
}

/// A thread's stack, as its TEB32 records it.
#[derive(Clone, Copy, Debug)]
pub struct Stack32 {
    pub base: u64,
    pub limit: u64,
    pub deallocation: u64,
}

/// Write the TEB32 of the thread whose TEB block is at `teb64` (D1125): at
/// the TEB64 plus `0x2000`, the TEB64's `WowTebOffset` pointing at it.
/// `ids` is the (process, thread) id pair. Returns the TEB32's address.
pub fn write_teb32<H: Host>(
    vm: &mut Vm<H>,
    teb64: u64,
    peb32: u32,
    stack: Stack32,
    ids: (u32, u32),
    transition: u32,
) -> Result<u32, RunError> {
    let teb = addr32("the TEB32", teb64 + u64::from(lp32::TEB32_OFFSET))?;
    let info = TebInfo32 {
        teb,
        peb: peb32,
        stack_base: addr32("the stack", stack.base)?,
        stack_limit: addr32("the stack", stack.limit)?,
        deallocation_stack: addr32("the stack", stack.deallocation)?,
        process_id: ids.0,
        thread_id: ids.1,
        transition,
    };
    let vm_err = |err| RunError::Vm { what: "TEB32", err };
    vm.write(u64::from(teb), &lp32::teb(&info)).map_err(vm_err)?;
    vm.write(teb64 + lp32::WOW_TEB_OFFSET64 as u64, &(lp32::TEB32_OFFSET as i32).to_le_bytes()).map_err(vm_err)?;
    Ok(teb)
}

/// The 32-bit form of `dispatch::SysCaller`: calls 32-bit code with each
/// argument truncated to 32 bits (`stdcall` on the stack), from host code
/// or from inside a gate call.
#[derive(Debug)]
pub struct Sys32Caller {
    stack_top: AtomicU64,
}

impl Sys32Caller {
    pub fn new(stack_top: u64) -> Sys32Caller {
        Sys32Caller { stack_top: AtomicU64::new(stack_top) }
    }
}

impl GuestCaller for Sys32Caller {
    fn set_stack_top(&self, stack_top: u64) {
        self.stack_top.store(stack_top, Ordering::Relaxed);
    }

    fn call(&self, entry: u64, frame: &Win64CallFrame) -> Result<GuestReturn, RunError> {
        let host = |what: &'static str, err: String| RunError::Host { what, err };
        let entry =
            u32::try_from(entry).map_err(|_| host("calling 32-bit code", format!("{entry:#x} is above 4 GiB")))?;
        let args: Vec<u32> = frame.arguments().iter().map(|&a| a as u32).collect();
        if sys::gate::in_gate_call() {
            sys::gate::call_nested32(entry, &args)
                .map_err(|e| host("calling 32-bit code from a gate call", e.to_string()))
        } else {
            let top = addr32("the stack", self.stack_top.load(Ordering::Relaxed))?;
            sys::wow64::enter_guest32(entry, top, &args).map_err(|e| host("entering 32-bit code", e.to_string()))
        }
    }
}

#[cfg(test)]
mod tests;
