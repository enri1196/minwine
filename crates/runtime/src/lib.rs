//! The guest-process runtime (plan §2).
//!
//! Milestones (plan §5):
//! - M2: VA manager ([`vm`]: 64 KiB granularity, reserve vs commit,
//!   per-page protections, `MAP_FIXED_NOREPLACE` only, never W+X),
//!   KUSER_SHARED_DATA and gate page mapping, image mapping, guest and host
//!   stacks, PEB/TEB/process parameters ([`process`]), and entry ([`run`]).
//! - M3: dispatcher behind the gate: `Local` calls handled here, `Broker`
//!   calls sent through `NtGateway`, unknown numbers return
//!   `STATUS_NOT_IMPLEMENTED`; `catch_unwind` around every call.
//! - M6: thread creation mechanics, `NtWaitForAlertByThreadId` /
//!   `NtAlertThreadByThreadId` on futex.
//!
//! All raw operations go through `sys`; this crate stays `forbid(unsafe)`.

use std::fmt;

use loader::LoadError;
use nt_types::layout::{GUEST_END, GUEST_START};

pub mod process;
pub mod vm;

#[cfg(test)]
mod testing;

pub use process::{Process, ProcessSpec};
use vm::{Host, HostError, Protect, Vm, VmError};

/// Size of the per-thread host stack the gate switches to (plan §4.2).
pub const HOST_GATE_STACK_SIZE: u64 = 256 * 1024;

/// Why `minwine run` could not start or enter the guest.
#[derive(Debug)]
pub enum RunError {
    /// The guest address range is not free (D26).
    GuestRange(String),
    /// The image or process environment was refused by the loader.
    Load(LoadError),
    /// A VA operation for `what` failed.
    Vm { what: &'static str, err: VmError },
    /// `SizeOfStackReserve` above [`process::MAX_STACK_RESERVE`].
    StackTooLarge(u64),
    /// A host operation (stacks, signals, GS) failed.
    Host { what: &'static str, err: String },
}

impl fmt::Display for RunError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RunError::GuestRange(e) => write!(f, "{e}"),
            RunError::Load(e) => e.fmt(f),
            RunError::Vm { what, err } => write!(f, "mapping the {what}: {err}"),
            RunError::StackTooLarge(n) => write!(
                f,
                "SizeOfStackReserve {n:#x} is larger than the {:#x} bytes allowed",
                process::MAX_STACK_RESERVE
            ),
            RunError::Host { what, err } => write!(f, "{what}: {err}"),
        }
    }
}

impl std::error::Error for RunError {}

impl From<LoadError> for RunError {
    fn from(e: LoadError) -> Self {
        RunError::Load(e)
    }
}

/// The production [`Host`]: `sys::mm` for mappings and `process_vm_*` on
/// our own pid for guest memory, so a write the protection forbids is an
/// error rather than a fault.
#[derive(Debug)]
pub struct LinuxHost {
    pid: u32,
}

impl LinuxHost {
    pub fn new() -> Self {
        LinuxHost { pid: std::process::id() }
    }
}

impl Default for LinuxHost {
    fn default() -> Self {
        Self::new()
    }
}

fn host_prot(p: Protect) -> sys::mm::Prot {
    sys::mm::Prot { read: p.readable(), write: p.writable(), exec: p.executable() }
}

fn os(e: std::io::Error) -> HostError {
    if e.raw_os_error() == Some(sys::mm::EEXIST) { HostError::Occupied } else { HostError::Other(e.to_string()) }
}

impl Host for LinuxHost {
    fn reserve(&mut self, addr: u64, len: u64) -> Result<(), HostError> {
        sys::mm::map_fixed_noreplace(addr, len, sys::mm::Prot::NONE).map_err(os)
    }

    fn protect(&mut self, addr: u64, len: u64, prot: Protect) -> Result<(), HostError> {
        sys::mm::protect(addr, len, host_prot(prot)).map_err(os)
    }

    fn decommit(&mut self, addr: u64, len: u64) -> Result<(), HostError> {
        sys::mm::decommit(addr, len).map_err(os)
    }

    fn release(&mut self, addr: u64, len: u64) -> Result<(), HostError> {
        sys::mm::unmap(addr, len).map_err(os)
    }

    fn write(&mut self, addr: u64, data: &[u8]) -> Result<(), HostError> {
        match sys::process_vm::write(self.pid, addr, data) {
            Ok(n) if n == data.len() => Ok(()),
            Ok(n) => Err(HostError::Other(format!("short write at {addr:#x}: {n} of {} bytes", data.len()))),
            Err(e) => Err(os(e)),
        }
    }

    fn read(&self, addr: u64, buf: &mut [u8]) -> Result<(), HostError> {
        match sys::process_vm::read(self.pid, addr, buf) {
            Ok(n) if n == buf.len() => Ok(()),
            Ok(n) => Err(HostError::Other(format!("short read at {addr:#x}: {n} of {} bytes", buf.len()))),
            Err(e) => Err(os(e)),
        }
    }
}

/// What `minwine run` runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunConfig {
    pub exe: Vec<u8>,
    pub file_name: String,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
}

/// A guest thread's host-side resources.
#[derive(Debug)]
pub struct Thread {
    /// The stack the gate switches to (plan §4.2). Allocated with the
    /// thread; used from M3, when the gate exists.
    pub host_gate_stack: sys::mm::HostStack,
}

fn host_err(what: &'static str) -> impl FnOnce(std::io::Error) -> RunError {
    move |e| RunError::Host { what, err: e.to_string() }
}

/// Build the process on this thread and call its entry point. Returns the
/// entry point's return value, which is the process exit code. A fault in
/// the guest never returns: the stopgap handlers exit the process (M2,
/// until M7).
pub fn run(cfg: RunConfig) -> Result<u32, RunError> {
    sys::mm::claim_guest_range(GUEST_START, GUEST_END).map_err(|e| RunError::GuestRange(e.to_string()))?;
    let mut vm = Vm::new(LinuxHost::new(), GUEST_START, GUEST_END);
    let spec = ProcessSpec {
        exe: cfg.exe,
        file_name: cfg.file_name,
        args: cfg.args,
        env: cfg.env,
        process_id: process::PROCESS_ID,
        thread_id: process::MAIN_THREAD_ID,
        number_of_processors: std::thread::available_parallelism().map_or(1, |n| n.get() as u32),
    };
    let p = process::build(&mut vm, &spec)?;
    let _thread =
        Thread { host_gate_stack: sys::mm::HostStack::new(HOST_GATE_STACK_SIZE).map_err(host_err("host gate stack"))? };
    let _alt_stack = sys::signals::install_fault_handlers().map_err(host_err("fault handlers"))?;
    sys::thread::set_gs_base(p.teb).map_err(host_err("setting the GS base"))?;
    sys::entry::enter_guest(p.entry, p.stack_base, p.peb)
        .map_err(|e| RunError::Host { what: "entering the guest", err: e.to_string() })
}
