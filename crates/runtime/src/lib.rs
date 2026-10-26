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
//! - M8a: [`run`] uses typed NT-layer identity and handles, one shared direct
//!   memory adapter, typed PEB/thread registration and a shared in-process
//!   gateway (D93). [`run_guest`] is the transitional M5 ring entry only;
//!   its wire bootstrap and slot machinery remain until the separate
//!   transport-deletion checkpoint passes.
//! - M6: threads ([`threads`], `spawn`): `NtCreateThreadEx` on a host
//!   thread per guest thread, each with its own identity, static TLS and
//!   thread notifications under the loader lock; `NtWaitForAlertByThreadId`
//!   and `NtAlertThreadByThreadId` on a futex; parking at process exit
//!   (D71 to D75).
//!
//! All raw operations go through `sys`; this crate stays `forbid(unsafe)`.

use std::fmt;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use gateway::ring::{Bootstrap, MAIN_SLOT};
use gateway::{CallCtx, Completion, Gateways, InProcessGateway};
use guest_mem::{DirectMemory, GuestMemory};
use loader::LoadError;
use nt_abi::Limits;
use nt_layer::{AllowAll, NtLayer, Roots, StartupInfo, Streams, SystemInfo, Vfs};
use nt_types::layout::{GUEST_END, GUEST_START};
use nt_types::{Handle, NtStatus};
use sys::entry::GuestReturn;
use threads::{Current, ThreadInfo};

pub mod client;
pub mod clock;
pub mod dispatch;
pub mod local;
pub mod modules;
pub mod process;
mod spawn;
pub mod threads;
pub mod vm;

#[cfg(test)]
mod testing;

pub use dispatch::{GuestCaller, Runtime, SysCaller};
pub use process::{Process, ProcessSpec};
use vm::{Host, HostError, Protect, Vm, VmError};

/// Size of the per-thread host stack the gate switches to (plan §4.2).
pub const HOST_GATE_STACK_SIZE: u64 = 256 * 1024;

/// Why `minwine run` could not start or enter the guest.
#[derive(Clone, Debug)]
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

impl RunError {
    /// Startup failures with an NT error retain it; host/loader failures
    /// without an NT equivalent use STATUS_UNSUCCESSFUL in the D94 record.
    pub fn terminal_status(&self) -> u32 {
        match self {
            Self::Status { status, .. } => status.to_raw(),
            _ => NtStatus::UNSUCCESSFUL.to_raw(),
        }
    }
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

/// The production [`Host`]: `sys::mm` for mappings and guarded direct copies
/// for guest memory, so bad pointers and permission
/// faults become errors without acquiring the VM mutex again (D92).
#[derive(Debug)]
pub struct LinuxHost;

impl LinuxHost {
    pub fn new() -> Self {
        LinuxHost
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
        sys::guest_copy::GuestAccess::new()
            .and_then(|m| m.write(addr, data))
            .map_err(|e| HostError::Other(e.to_string()))
    }

    fn read(&self, addr: u64, buf: &mut [u8]) -> Result<(), HostError> {
        sys::guest_copy::GuestAccess::new().and_then(|m| m.read(addr, buf)).map_err(|e| HostError::Other(e.to_string()))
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

fn host_err(what: &'static str) -> impl FnOnce(std::io::Error) -> RunError {
    move |e| RunError::Host { what, err: e.to_string() }
}

fn direct_memory() -> Result<Arc<dyn GuestMemory>, RunError> {
    DirectMemory::new()
        .map(|m| Arc::new(m) as Arc<dyn GuestMemory>)
        .map_err(|e| RunError::Host { what: "direct guest memory", err: e.to_string() })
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

/// The NT layer for `cfg`: the virtual FS over its directories, the host's
/// std streams, and a fresh process cookie (D65).
pub fn nt_layer(cfg: &RunConfig, number_of_processors: u32) -> Result<NtLayer, RunError> {
    let roots = Roots { system32: &cfg.system32, app: &cfg.app_dir, work: &cfg.work_dir };
    let vfs = Vfs::new(&roots).map_err(host_err("opening the virtual file system"))?;
    let system = SystemInfo { number_of_processors, physical_pages: SystemInfo::DEFAULT_PHYSICAL_PAGES };
    let mut nt_layer = NtLayer::new(Box::new(AllowAll), Streams::host(), vfs, system);
    nt_layer.set_cookie(random_u32());
    Ok(nt_layer)
}

/// What the broker tells the runtime before it starts (D65): no host
/// paths.
pub fn bootstrap(cfg: &RunConfig, nt_layer: &NtLayer, number_of_processors: u32) -> Bootstrap {
    Bootstrap {
        process_id: nt_layer.process_id() as u32,
        main_thread_id: nt_layer.main_thread_id() as u32,
        number_of_processors,
        file_name: cfg.file_name.clone(),
        args: cfg.args.clone(),
        env: cfg.env.clone(),
    }
}

/// Typed process parameters for host startup, independent of the legacy wire
/// format. The NT layer supplies identity and actual allocated handles (D93).
#[derive(Clone, Debug)]
struct Startup {
    identity: StartupInfo,
    file_name: String,
    args: Vec<String>,
    env: Vec<(String, String)>,
}

/// Run one process with direct in-process NT dispatch (D93). This is not a
/// reusable embedding API: guest-range and signal state live until host exit.
pub fn run(cfg: RunConfig) -> Result<u32, RunError> {
    let vm = claim_guest_range()?;
    let nproc = number_of_processors();
    let nt_layer = nt_layer(&cfg, nproc)?;
    let startup = Startup { identity: nt_layer.startup_info(), file_name: cfg.file_name, args: cfg.args, env: cfg.env };
    let mem = direct_memory()?;
    let gw = Arc::new(InProcessGateway::new(nt_layer, mem, Limits::default()));
    let rt = Runtime::new_in_process(vm, gw, startup.identity.main_thread);
    run_prepared(rt, startup, None)
}

/// Host stack of the guest main thread's host thread: process
/// initialization (the loader) runs there, outside the gate.
const MAIN_HOST_STACK: usize = 8 << 20;

/// Build the process and run it: ntdll's process initialization, every
/// DLL's `DllMain` and TLS callbacks in dependency order, then the exe's
/// TLS callbacks and its entry point, on a guest main thread of its own
/// (M6). Returns, once a thread has ended the process, the exit code the
/// broker recorded: by the Windows rule, the last thread's exit code or the
/// `NtTerminateProcess` status (D75). A fault in the guest is an exception
/// (D76), and an unhandled one ends the process with its code (D79).
pub fn run_guest(
    boot: &Bootstrap,
    vm: Arc<Mutex<Vm<LinuxHost>>>,
    gateways: Arc<dyn Gateways>,
) -> Result<u32, RunError> {
    let mem = direct_memory()?;
    let ctx = CallCtx { pid: boot.process_id, tid: boot.main_thread_id };
    let rt = Runtime::new_shared(vm, gateways.for_slot(MAIN_SLOT), mem, ctx);
    rt.set_gateways(gateways.clone());
    // Transitional wire decoding ends at this edge. The direct path above
    // constructs Startup from NT state and never touches Bootstrap.
    let startup = Startup {
        identity: StartupInfo {
            main_thread: ctx,
            number_of_processors: boot.number_of_processors,
            std_handles: [Handle::STD_INPUT, Handle::STD_OUTPUT, Handle::STD_ERROR],
        },
        file_name: boot.file_name.clone(),
        args: boot.args.clone(),
        env: boot.env.clone(),
    };
    run_prepared(rt, startup, Some(gateways))
}

fn run_prepared(
    rt: Arc<Runtime<LinuxHost>>,
    startup: Startup,
    legacy_gateways: Option<Arc<dyn Gateways>>,
) -> Result<u32, RunError> {
    sys::park::install_handler().map_err(host_err("the park signal"))?;
    let r = rt.clone();
    std::thread::Builder::new()
        .name("guest-main".into())
        .stack_size(MAIN_HOST_STACK)
        .spawn(move || {
            r.host_thread(|| match main_thread(&r, &startup) {
                Ok(Ended::Process(code)) => r.process_exit(code),
                Ok(Ended::Thread) => {
                    r.threads.remove(startup.identity.main_thread.tid);
                    if let Some(gateways) = legacy_gateways {
                        gateways.release(MAIN_SLOT);
                    }
                }
                Err(e) => r.process_failed(e),
            })
        })
        .map_err(host_err("starting the guest main thread"))?;
    rt.wait_for_end()
}

/// How the guest main thread's run ended.
enum Ended {
    /// The process ends with this code (not yet recorded by the broker).
    Process(u32),
    /// Only the main thread ended; the process goes on.
    Thread,
}

impl Ended {
    /// How a guest call that did not return ended the thread.
    fn of(r: GuestReturn) -> Option<Ended> {
        match r {
            GuestReturn::Returned(_) => None,
            GuestReturn::Exited(code) => Some(Ended::Process(code)),
            GuestReturn::ThreadExited(_) => Some(Ended::Thread),
        }
    }
}

/// The guest main thread: build the process and run it.
fn main_thread(rt: &Arc<Runtime<LinuxHost>>, startup: &Startup) -> Result<Ended, RunError> {
    // Loading and PEB/TEB construction use guarded copies before SEH is armed.
    let _alt_stack = sys::signals::install_fault_handlers().map_err(host_err("fault handlers"))?;
    let file_name = &startup.file_name;
    let identity = startup.identity;
    rt.with_vm(|vm| process::map_fixed_pages(vm, sys::gate::gate_entry_address()))?;
    rt.set_clock(live_kuser_shared_data(rt.time(), identity.number_of_processors)?);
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
        args: startup.args.clone(),
        env: startup.env.clone(),
        process_id: identity.main_thread.pid as u64,
        thread_id: identity.main_thread.tid as u64,
        number_of_processors: identity.number_of_processors,
        std_handles: identity.std_handles,
        current_directory: cwd,
    };
    let p = rt.with_vm(|vm| process::build(vm, &spec, &process::ExeInfo::new(&image, base)))?;
    rt.process_started(p.peb)
        .map_err(|status| RunError::Status { what: "registering the process PEB".into(), status })?;
    rt.set_peb(p.peb)?;
    rt.set_main_teb(p.teb)?;
    let thread_start = rt.set_thread_start(image.stack_reserve);

    let host_gate_stack = sys::mm::HostStack::new(HOST_GATE_STACK_SIZE).map_err(host_err("host gate stack"))?;
    let dispatcher = rt.clone();
    let _gate = sys::gate::install(&host_gate_stack, Rc::new(move |call| dispatcher.dispatch(call)));
    let _armed = rt.arm_faults(p.deallocation_stack);
    sys::thread::set_gs_base(p.teb).map_err(host_err("setting the GS base"))?;
    let info = ThreadInfo::new(identity.main_thread.tid, p.teb);
    rt.threads.add(info.clone());
    let _park = sys::park::register(info.park.clone());
    info.set_host_tid(sys::thread::gettid());
    let caller = Arc::new(SysCaller { stack_top: p.stack_base });
    rt.set_caller(caller.clone());
    let _current = threads::enter(Current { gw: rt.main_gateway(), ctx: rt.main_ctx(), caller, info });
    match rt.thread_started(p.teb) {
        Completion::Return(s) if s.is_success() => {}
        Completion::ExitProcess(code) => return Ok(Ended::Process(code)),
        Completion::Park => sys::park::park_now(),
        other => {
            return Err(RunError::Host { what: "starting the main thread", err: format!("{other:?}") });
        }
    }
    let enter = |entry, args| {
        sys::entry::enter_guest(entry, p.stack_base, args)
            .map_err(|e| RunError::Host { what: "entering the guest", err: e.to_string() })
    };

    // ntdll's process initialization (the process heap) comes first.
    if let Some(ntdll) = rt.ntdll_entry() {
        match enter(ntdll.1, [ntdll.0, DLL_PROCESS_ATTACH, p.peb])? {
            GuestReturn::Returned(0) => {
                return Err(RunError::Host {
                    what: "initializing ntdll.dll",
                    err: "its entry point returned FALSE".into(),
                });
            }
            r => {
                if let Some(e) = Ended::of(r) {
                    return Ok(e);
                }
            }
        }
    }
    if let Some(code) = rt.start_process(file_name)? {
        return Ok(Ended::Process(code));
    }
    match thread_start {
        // The Windows rule (D75): the main thread starts like any other.
        Some(start) => match enter(start, [p.entry, p.peb, 0])? {
            GuestReturn::Returned(code) => Ok(match rt.exit_thread_from_host(code) {
                Some(code) => Ended::Process(code),
                None => Ended::Thread,
            }),
            r => Ok(Ended::of(r).expect("not Returned")),
        },
        // An ntdll without RtlUserThreadStart: returning from the entry
        // point ends the process as ExitProcess does, the DLLs detached
        // first (NtTerminateProcess skips that).
        None => match enter(p.entry, [p.peb, 0, 0])? {
            GuestReturn::Returned(code) => Ok(Ended::Process(rt.end_process()?.unwrap_or(code))),
            r => Ok(Ended::of(r).expect("not Returned")),
        },
    }
}
