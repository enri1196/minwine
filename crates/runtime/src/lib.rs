//! The guest-process runtime (plan §2).
//!
//! Milestones (plan §5):
//! - M2: VA manager ([`vm`]: 64 KiB granularity, reserve vs commit,
//!   per-page protections, `MAP_FIXED_NOREPLACE` only, never W+X),
//!   KUSER_SHARED_DATA and gate page mapping, image mapping, guest and host
//!   stacks, PEB/TEB/process parameters ([`process`]), and entry ([`run`]).
//! - M3: the dispatcher behind the gate ([`dispatch`]): `Local` calls are
//!   handled here (the virtual-memory calls in [`local`], the `Ldr*` calls
//!   in [`modules`]), `Broker` calls go through `NtGateway`, unknown
//!   numbers return `STATUS_NOT_IMPLEMENTED`; `sys::gate` runs it inside
//!   `catch_unwind`. The process starts with ntdll loaded and initialized,
//!   and the exe's imports bound (D46).
//! - M4: loader completion ([`modules`]: search order, LDR lists, static
//!   TLS, `DllMain` and TLS callbacks, fail-closed thunks, synthesized
//!   modules), the time calls and the live `KUSER_SHARED_DATA` clocks
//!   ([`clock`]).
//! - M5: the process split. [`run_guest`] runs the same way under both
//!   gateways: in this process behind [`InProcessGateway`] ([`run`]), or
//!   in the guest child behind `RingGateway` (the CLI's `__guest` mode).
//!   Setup data comes from a [`Bootstrap`], the PEB goes back through
//!   `MinwineProcessStarted`, diagnostics through `MinwineLog`, and every
//!   orderly exit through `NtTerminateProcess` (D65, D66).
//! - M6: thread creation mechanics, `NtWaitForAlertByThreadId` /
//!   `NtAlertThreadByThreadId` on futex.
//!
//! All raw operations go through `sys`; this crate stays `forbid(unsafe)`.

use std::fmt;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use broker::{AllowAll, Broker, Roots, Streams, SystemInfo, Vfs};
use gateway::ring::Bootstrap;
use gateway::{CallCtx, InProcessGateway, NtGateway};
use guest_mem::{GuestMemory, ProcessVmMemory};
use loader::LoadError;
use nt_abi::Limits;
use nt_types::layout::{GUEST_END, GUEST_START};
use nt_types::{Handle, NtStatus};
use sys::entry::GuestReturn;

pub mod client;
pub mod clock;
pub mod dispatch;
pub mod local;
pub mod modules;
pub mod process;
pub mod vm;

#[cfg(test)]
mod testing;

pub use dispatch::{GuestCaller, Runtime, SysCaller};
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
    /// A broker request for the process itself failed.
    Status { what: String, status: NtStatus },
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
            RunError::Status { what, status } => write!(f, "{what}: {status}"),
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
    /// The exe's file name; the exe is `C:\app\<file_name>`.
    pub file_name: String,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
    /// Host directories behind `C:\app`, `C:\Windows\System32` and
    /// `C:\work` (plan §4.4).
    pub app_dir: PathBuf,
    pub system32: PathBuf,
    pub work_dir: PathBuf,
}

/// A guest thread's host-side resources.
#[derive(Debug)]
pub struct Thread {
    /// The stack the gate switches to (plan §4.2).
    pub host_gate_stack: sys::mm::HostStack,
}

fn host_err(what: &'static str) -> impl FnOnce(std::io::Error) -> RunError {
    move |e| RunError::Host { what, err: e.to_string() }
}

/// The VA manager's reservations, as the regions phase-1 guest memory may
/// touch (plan §4.3).
#[derive(Debug)]
pub struct VmRegions<H>(pub Arc<Mutex<Vm<H>>>);

impl<H: Host + Send + std::fmt::Debug> guest_mem::GuestRegions for VmRegions<H> {
    fn contains(&self, addr: u64, end: u64) -> bool {
        self.0.lock().is_ok_and(|vm| vm.contains_range(addr, end))
    }
}

/// `DLL_PROCESS_ATTACH`.
const DLL_PROCESS_ATTACH: u64 = 1;

/// A random 32-bit value for the pointer-encoding cookies, from the
/// standard library's per-process hash keys (no extra dependency).
pub fn random_u32() -> u32 {
    use std::hash::{BuildHasher, Hasher};
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    h.write_u64(std::process::id() as u64);
    h.finish() as u32
}

/// Make `KUSER_SHARED_DATA` live: its contents move to a shared page that
/// replaces the anonymous one `process::map_fixed_pages` mapped, and a
/// host thread keeps its clocks current (D53).
fn live_kuser_shared_data(time: clock::TimeBase, processors: u32) -> Result<clock::Clock, RunError> {
    let page = std::sync::Arc::new(sys::mm::SharedPage::new().map_err(host_err("KUSER_SHARED_DATA"))?);
    page.write(0, &loader::process::kuser_shared_data()).map_err(host_err("KUSER_SHARED_DATA"))?;
    clock::static_fields(&page, processors, SystemInfo::DEFAULT_PHYSICAL_PAGES, random_u32())
        .map_err(host_err("KUSER_SHARED_DATA"))?;
    page.map_into_guest(nt_types::layout::KUSER_SHARED_DATA).map_err(host_err("KUSER_SHARED_DATA"))?;
    clock::Clock::start(page, time).map_err(host_err("the clock thread"))
}

/// The host's processor count, as the guest sees it (D37).
pub fn number_of_processors() -> u32 {
    std::thread::available_parallelism().map_or(1, |n| n.get() as u32)
}

/// Claim the guest range and start the VA manager (D26).
pub fn claim_guest_range() -> Result<Arc<Mutex<Vm<LinuxHost>>>, RunError> {
    sys::mm::claim_guest_range(GUEST_START, GUEST_END).map_err(|e| RunError::GuestRange(e.to_string()))?;
    Ok(Arc::new(Mutex::new(Vm::new(LinuxHost::new(), GUEST_START, GUEST_END))))
}

/// The broker for `cfg`: the virtual FS over its directories, the host's
/// std streams, and a fresh process cookie (D65).
pub fn broker(cfg: &RunConfig, number_of_processors: u32) -> Result<Broker, RunError> {
    let roots = Roots { system32: &cfg.system32, app: &cfg.app_dir, work: &cfg.work_dir };
    let vfs = Vfs::new(&roots).map_err(host_err("opening the virtual file system"))?;
    let system = SystemInfo { number_of_processors, physical_pages: SystemInfo::DEFAULT_PHYSICAL_PAGES };
    let mut broker = Broker::new(Box::new(AllowAll), Streams::host(), vfs, system);
    broker.set_cookie(random_u32());
    Ok(broker)
}

/// What the broker tells the runtime before it starts (D65): no host
/// paths.
pub fn bootstrap(cfg: &RunConfig, broker: &Broker, number_of_processors: u32) -> Bootstrap {
    Bootstrap {
        process_id: broker.process_id() as u32,
        main_thread_id: broker.main_thread_id() as u32,
        number_of_processors,
        file_name: cfg.file_name.clone(),
        args: cfg.args.clone(),
        env: cfg.env.clone(),
    }
}

/// Run the process with the broker in this process (`--gateway=inproc`).
/// The setup data takes the same path as across the ring: encoded and
/// decoded, so the two cannot drift (D65).
pub fn run(cfg: RunConfig) -> Result<u32, RunError> {
    let vm = claim_guest_range()?;
    let nproc = number_of_processors();
    let broker = broker(&cfg, nproc)?;
    let boot = Bootstrap::decode(&bootstrap(&cfg, &broker, nproc).encode())
        .map_err(|err| RunError::Host { what: "the bootstrap data", err })?;
    let mem: Arc<dyn GuestMemory> =
        Arc::new(ProcessVmMemory::with_regions(std::process::id(), Arc::new(VmRegions(vm.clone()))));
    let gw = Arc::new(InProcessGateway::new(broker, mem, Limits::default()));
    run_guest(&boot, vm, gw)
}

/// Build the process on this thread and run it: ntdll's process
/// initialization, every DLL's `DllMain` and TLS callbacks in dependency
/// order, then the exe's TLS callbacks and entry point. When the entry
/// point returns, the DLLs are detached. Returns the exit code the broker
/// recorded: the entry point's return value, or the `NtTerminateProcess`
/// status. A fault in the guest never returns: the stopgap handlers exit
/// the process (M2, until M7).
pub fn run_guest(boot: &Bootstrap, vm: Arc<Mutex<Vm<LinuxHost>>>, gw: Arc<dyn NtGateway>) -> Result<u32, RunError> {
    let mem: Arc<dyn GuestMemory> =
        Arc::new(ProcessVmMemory::with_regions(std::process::id(), Arc::new(VmRegions(vm.clone()))));
    let ctx = CallCtx { pid: boot.process_id, tid: boot.main_thread_id };
    let rt = Rc::new(Runtime::new(vm, gw, mem, ctx));
    let file_name = &boot.file_name;

    rt.with_vm(|vm| process::map_fixed_pages(vm, sys::gate::gate_entry_address()))?;
    let _clock = live_kuser_shared_data(rt.time(), boot.number_of_processors)?;
    let image_path = loader::process::image_path(file_name)?;
    let exe = rt
        .read_file(&format!(r"\??\{image_path}"))
        .map_err(|status| RunError::Status { what: format!("reading {image_path}"), status })?;
    let (image, base) = rt.load_process_modules(file_name, &exe)?;
    let cwd = rt
        .open_directory(loader::process::WORK_DIR)
        .map_err(|status| RunError::Status { what: "opening the current directory".into(), status })?;
    let spec = ProcessSpec {
        file_name: file_name.clone(),
        args: boot.args.clone(),
        env: boot.env.clone(),
        process_id: boot.process_id as u64,
        thread_id: boot.main_thread_id as u64,
        number_of_processors: boot.number_of_processors,
        std_handles: [Handle::STD_INPUT, Handle::STD_OUTPUT, Handle::STD_ERROR],
        current_directory: cwd,
    };
    let p = rt.with_vm(|vm| process::build(vm, &spec, &process::ExeInfo::new(&image, base)))?;
    rt.process_started(p.peb).map_err(|status| RunError::Status { what: "MinwineProcessStarted".into(), status })?;
    rt.set_peb(p.peb)?;
    rt.set_main_teb(p.teb)?;

    let thread =
        Thread { host_gate_stack: sys::mm::HostStack::new(HOST_GATE_STACK_SIZE).map_err(host_err("host gate stack"))? };
    let dispatcher = rt.clone();
    let _gate = sys::gate::install(&thread.host_gate_stack, Rc::new(move |call| dispatcher.dispatch(call)));
    let _alt_stack = sys::signals::install_fault_handlers().map_err(host_err("fault handlers"))?;
    sys::thread::set_gs_base(p.teb).map_err(host_err("setting the GS base"))?;
    rt.set_caller(Arc::new(SysCaller { stack_top: p.stack_base }));
    let enter = |entry, args| {
        sys::entry::enter_guest(entry, p.stack_base, args)
            .map_err(|e| RunError::Host { what: "entering the guest", err: e.to_string() })
    };

    // ntdll's process initialization (the process heap) comes first.
    if let Some(ntdll) = rt.ntdll_entry() {
        match enter(ntdll.1, [ntdll.0, DLL_PROCESS_ATTACH, p.peb])? {
            GuestReturn::Exited(code) => return Ok(rt.finish(code)),
            GuestReturn::Returned(0) => {
                return Err(RunError::Host {
                    what: "initializing ntdll.dll",
                    err: "its entry point returned FALSE".into(),
                });
            }
            GuestReturn::Returned(_) => {}
        }
    }
    if let Some(code) = rt.start_process(file_name)? {
        return Ok(rt.finish(code));
    }
    let code = match enter(p.entry, [p.peb, 0, 0])? {
        // Returning from the entry point ends the process as ExitProcess
        // does: the DLLs are detached first (NtTerminateProcess skips that).
        GuestReturn::Returned(code) => rt.end_process()?.unwrap_or(code),
        GuestReturn::Exited(code) => code,
    };
    Ok(rt.finish(code))
}
