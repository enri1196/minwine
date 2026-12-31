//! The guest-process runtime (plan §2).
//!
//! Milestones (plan §5):
//! - M2: VA manager ([`vm`]: 64 KiB granularity, reserve vs commit,
//!   per-page protections, `MAP_FIXED_NOREPLACE` only; W+X since M8a, D98),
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
//!   gateway (D93). This is the sole execution path; no child transport remains.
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

use gateway::{Completion, InProcessGateway};
use guest_mem::{DirectMemory, GuestMemory};
use loader::LoadError;
use nt_abi::Limits;
use nt_layer::{NtLayer, Roots, StartupInfo, Streams, SystemInfo, Vfs};
use nt_types::NtStatus;
use nt_types::layout::{GUEST_END, GUEST_START};
use sys::entry::GuestReturn;
use threads::{Current, ThreadInfo};

pub mod actctx;
mod apc;
pub mod call_trace;
pub mod callbacks;
pub mod children;
pub mod client;
pub mod clock;
mod crash;
mod ctrl;
pub mod debug;
mod dispatch;
pub mod extension;
pub mod identity;
mod image;
pub mod image_section;
pub mod io;
pub mod launch;
pub mod local;
pub mod misses;
pub mod modules;
pub mod newconsole;
mod platform;
pub mod process;
mod spawn;
pub mod threads;
mod timers;
pub mod vm;
pub mod wait_trace;
pub mod window_trace;
pub mod working_set;
pub mod wow64;

#[cfg(test)]
mod testing;

pub use dispatch::{GuestCaller, Runtime, SysCaller};
pub use process::{Process, ProcessSpec};
use vm::{Host, HostError, Protect, Vm, VmError};

/// Size of the per-thread host stack the gate switches to (plan §4.2,
/// D761): the 8 MiB a native Linux thread gets from glibc under the usual
/// `RLIMIT_STACK`, which is what host libraries running inside a gate call
/// are written for (a Vulkan driver compiles pipelines with LLVM on the
/// calling thread). Its pages are committed as they are touched.
pub const HOST_GATE_STACK_SIZE: u64 = 8 << 20;

/// The inaccessible region below each host gate stack (D761): 1 MiB, the
/// kernel's default `stack_guard_gap` (256 pages), so that a host frame
/// larger than a page faults instead of stepping over the guard.
pub const HOST_GATE_STACK_GUARD: u64 = 1 << 20;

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
/// Write watches (D730) use the process's userfaultfd, opened at the first
/// watched allocation and kept, with the reason, if it cannot be.
#[derive(Debug)]
pub struct LinuxHost {
    write_watch: Option<Result<sys::write_watch::WriteWatch, String>>,
    /// Opened at the first working-set query (D1118).
    page_map: std::cell::OnceCell<sys::pagemap::PageMap>,
    /// Every readable page runs: data execution prevention is off (D1199).
    data_runs: bool,
}

impl LinuxHost {
    pub fn new() -> Self {
        LinuxHost { write_watch: None, page_map: std::cell::OnceCell::new(), data_runs: false }
    }

    /// The open write watch: watched ranges exist only once it opened.
    fn ww(&self) -> Result<&sys::write_watch::WriteWatch, HostError> {
        match &self.write_watch {
            Some(Ok(w)) => Ok(w),
            _ => Err(HostError::Other("write watches are not open".into())),
        }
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

/// Run `f` with the host protection of `p`: executable too for a readable
/// page when `data_runs` (D1199), unless the host refuses that for a page
/// whose own protection does not ask for it (a file on a `noexec` mount).
fn with_prot(data_runs: bool, p: Protect, f: impl Fn(sys::mm::Prot) -> std::io::Result<()>) -> std::io::Result<()> {
    let own = host_prot(p);
    if !data_runs || own.exec || !own.read {
        return f(own);
    }
    match f(sys::mm::Prot { exec: true, ..own }) {
        Err(e) if refused(&e) => f(own),
        r => r,
    }
}

/// `EACCES` and `EPERM`: the host refuses the protection.
fn refused(e: &std::io::Error) -> bool {
    const EPERM: i32 = 1;
    const EACCES: i32 = 13;
    matches!(e.raw_os_error(), Some(EPERM | EACCES))
}

fn os(e: std::io::Error) -> HostError {
    if e.raw_os_error() == Some(sys::mm::EEXIST) { HostError::Occupied } else { HostError::Other(e.to_string()) }
}

/// A view's `mmap` failure: `EACCES` and `EPERM` refuse the protection
/// (D170 step 13).
fn view_os(e: std::io::Error) -> HostError {
    if refused(&e) { HostError::Denied } else { os(e) }
}

impl Host for LinuxHost {
    type Source = Arc<sys::mm::Backing>;

    fn source(backing: Arc<sys::mm::Backing>) -> Self::Source {
        backing
    }

    fn source_is_anonymous(source: &Self::Source) -> bool {
        source.is_anonymous()
    }

    /// `/proc` names a file's descriptor by its path, with a mark after it
    /// once the file is deleted.
    fn source_path(source: &Self::Source) -> Option<Vec<u8>> {
        use std::os::fd::AsRawFd;
        use std::os::unix::ffi::OsStringExt;
        if source.is_anonymous() {
            return None;
        }
        let link = std::fs::read_link(format!("/proc/self/fd/{}", source.descriptor().as_raw_fd())).ok()?;
        Some(link.into_os_string().into_vec()).filter(|p| p.starts_with(b"/") && !p.ends_with(b" (deleted)"))
    }

    fn page_states(&self, addr: u64, out: &mut [sys::pagemap::PageState]) -> Result<(), HostError> {
        let map = match self.page_map.get() {
            Some(m) => m,
            None => {
                let m = sys::pagemap::PageMap::open().map_err(os)?;
                self.page_map.get_or_init(|| m)
            }
        };
        map.read(addr, out).map_err(os)
    }

    fn map_view(
        &mut self,
        addr: u64,
        len: u64,
        prot: Protect,
        source: &Self::Source,
        offset: u64,
        shared: bool,
    ) -> Result<(), HostError> {
        with_prot(self.data_runs, prot, |p| source.map_into_guest(addr, len, p, offset, shared)).map_err(view_os)
    }

    fn map_over(&mut self, source: &Self::Source, pieces: &[(u64, u64, u64, Protect)]) -> Result<(), HostError> {
        let prot = |p| {
            let own = host_prot(p);
            sys::mm::Prot { exec: own.exec || (self.data_runs && own.read), ..own }
        };
        let pieces: Vec<sys::mm::FilePiece> = pieces
            .iter()
            .map(|&(addr, len, offset, p)| sys::mm::FilePiece { addr, len, offset, prot: prot(p) })
            .collect();
        source.map_over(&pieces).map_err(view_os)
    }

    fn sync_view(source: &Self::Source, offset: u64, len: u64) -> Result<(), HostError> {
        source.sync_range(offset, len).map_err(os)
    }

    fn reserve(&mut self, addr: u64, len: u64) -> Result<(), HostError> {
        sys::mm::map_fixed_noreplace(addr, len, sys::mm::Prot::NONE).map_err(os)
    }

    fn conflict_end(&self, addr: u64, len: u64) -> Option<u64> {
        sys::procmap::conflict_end(addr, addr.saturating_add(len))
    }

    fn protect(&mut self, addr: u64, len: u64, prot: Protect) -> Result<(), HostError> {
        with_prot(self.data_runs, prot, |p| sys::mm::protect(addr, len, p)).map_err(os)
    }

    fn reserve_committed(&mut self, addr: u64, len: u64, prot: Protect) -> Result<(), HostError> {
        with_prot(self.data_runs, prot, |p| sys::mm::map_fixed_noreplace(addr, len, p)).map_err(os)
    }

    fn run_data(&mut self) {
        self.data_runs = true;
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

    fn write_watch_ready(&mut self) -> Result<(), String> {
        let w = self.write_watch.get_or_insert_with(|| sys::write_watch::WriteWatch::open().map_err(|e| e.to_string()));
        w.as_ref().map(drop).map_err(Clone::clone)
    }

    fn watch(&mut self, addr: u64, len: u64) -> Result<(), HostError> {
        let w = self.ww()?;
        w.register(addr, len).map_err(os)?;
        // Registered pages read as written until write-protected; nothing
        // has written them yet (D730 host fact 2).
        if let Err(e) = w.protect(addr, len) {
            let _ = w.unregister(addr, len);
            return Err(os(e));
        }
        Ok(())
    }

    fn rewatch(&mut self, addr: u64, len: u64) -> Result<(), HostError> {
        self.ww()?.protect(addr, len).map_err(os)
    }

    fn unwatch(&mut self, addr: u64, len: u64) -> Result<(), HostError> {
        self.ww()?.unregister(addr, len).map_err(os)
    }

    fn written(&mut self, addr: u64, len: u64, max: u64, reset: bool, pages: &mut Vec<u64>) -> Result<(), HostError> {
        self.ww()?.scan(addr, len, max, reset, pages).map_err(os)
    }

    fn lock(&mut self, addr: u64, len: u64, watched: bool) -> Result<(), HostError> {
        let lock = if watched { sys::residency::lock_unwritten } else { sys::residency::lock };
        lock(addr, len).map_err(os)
    }

    fn unlock(&mut self, addr: u64, len: u64) -> Result<(), HostError> {
        sys::residency::unlock(addr, len).map_err(os)
    }

    fn discard(&mut self, addr: u64, len: u64) -> Result<(), HostError> {
        sys::residency::discard(addr, len).map_err(os)
    }

    fn cold(&mut self, addr: u64, len: u64) -> Result<(), HostError> {
        sys::residency::cold(addr, len).map_err(os)
    }

    fn will_need(&mut self, addr: u64, len: u64) -> Result<(), HostError> {
        sys::residency::will_need(addr, len).map_err(os)
    }
}

/// What `minwine run` runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunConfig {
    /// Absolute DOS paths selected by prefix translation.
    pub image_path: String,
    pub current_directory: String,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
    pub drive_c: PathBuf,
    /// The System32 overlay: `--system32`'s folder or the DLL set beside the
    /// binary (D1084); None uses the prefix's own System32.
    pub system32: Option<PathBuf>,
    /// The explicit `C:\work` overlay (`--work-dir`).
    pub work_dir: Option<PathBuf>,
    /// The private child entry, `minwine-child` (D278); None: no
    /// `CreateProcess`.
    pub child_entry: Option<PathBuf>,
    /// The app id `--app-id` declared (D375); None derives it from the exe.
    /// A child process derives its own.
    pub app_id: Option<String>,
    /// Give the process a console when one of its host std descriptors is
    /// a terminal (D650 item 1, D651 item 1); `--console=none` turns it off
    /// (D57's model).
    pub console: bool,
    /// The terminal command new consoles run (`--new-console-terminal`,
    /// D655 item 2); None: new consoles are headless.
    pub new_console_terminal: Option<newconsole::NewConsoleTerminal>,
    /// The host extensions and export redirects the embedder set up
    /// (D837); its children inherit them.
    pub host: extension::HostSetup,
}

/// The NT layer's launcher for new consoles' terminal, when the user named
/// one (D655 item 2).
fn console_launcher(t: &Option<newconsole::NewConsoleTerminal>) -> Option<nt_layer::console::TerminalLauncher> {
    let log: Arc<dyn Fn(&str) + Send + Sync> = Arc::new(|m: &str| eprintln!("minwine: {m}"));
    t.clone().map(|t| newconsole::launcher(t, log))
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
/// host thread keeps its clocks current (D53). minwine's diagnostic flags
/// go in once, from the host environment (D853).
fn live_kuser_shared_data(time: clock::TimeBase, processors: u32) -> Result<clock::Clock, RunError> {
    let page = std::sync::Arc::new(sys::mm::SharedPage::new().map_err(host_err("KUSER_SHARED_DATA"))?);
    page.write(0, &loader::process::kuser_shared_data()).map_err(host_err("KUSER_SHARED_DATA"))?;
    clock::static_fields(&page, processors, SystemInfo::DEFAULT_PHYSICAL_PAGES, random_u32())
        .map_err(host_err("KUSER_SHARED_DATA"))?;
    let flags = crash::minwine_flags(std::env::var_os(crash::EXIT_STACK_VAR).as_deref());
    page.store_u32(core::mem::offset_of!(nt_types::abi::KuserSharedDataPage, minwine_flags), flags)
        .map_err(host_err("KUSER_SHARED_DATA"))?;
    page.map_into_guest(nt_types::layout::KUSER_SHARED_DATA).map_err(host_err("KUSER_SHARED_DATA"))?;
    clock::Clock::start(page, time).map_err(host_err("the clock thread"))
}

/// The environment switch that turns the guest-side fast path for events
/// and semaphores off (D421): `MINWINE_FAST_SYNC=0` (or `off`). The arena is
/// mapped either way; off, it has no entries, so every operation takes the
/// gateway, as before D421.
pub const FAST_SYNC_VAR: &str = "MINWINE_FAST_SYNC";

/// The host variable that turns the dispatch of raw `syscall`
/// instructions off (D953): `MINWINE_RAW_SYSCALLS=0` (or `off`). They then
/// go to Linux, as before D953.
pub const RAW_SYSCALLS_VAR: &str = "MINWINE_RAW_SYSCALLS";

/// Map the fast-sync arena over its reserved range and give it to the NT
/// layer (D421), unless [`FAST_SYNC_VAR`] turns it off.
fn live_fast_sync(rt: &Arc<Runtime<LinuxHost>>) -> Result<(), RunError> {
    let arena = nt_layer::fastsync::Arena::new().map_err(host_err("the fast-sync arena"))?;
    arena.map_into_guest().map_err(host_err("the fast-sync arena"))?;
    if std::env::var(FAST_SYNC_VAR).is_ok_and(|v| matches!(v.as_str(), "0" | "off")) {
        return Ok(());
    }
    rt.attach_fast_sync(arena.clone())
        .map_err(|status| RunError::Status { what: "attaching the fast-sync arena".into(), status })?;
    // Thread alerts through the arena's words (D423).
    rt.threads.attach_alerts(arena);
    Ok(())
}

/// The host's processor count, as the guest sees it (D37).
pub fn number_of_processors() -> u32 {
    ::nt_layer::sync::host_processors() as u32
}

/// Claim the guest range and start the VA manager (D26).
pub fn claim_guest_range() -> Result<Arc<Mutex<Vm<LinuxHost>>>, RunError> {
    sys::mm::claim_guest_range(GUEST_START, GUEST_END).map_err(|e| RunError::GuestRange(e.to_string()))?;
    Ok(Arc::new(Mutex::new(Vm::new(LinuxHost::new(), GUEST_START, GUEST_END))))
}

/// The guest diagnostics on the host's stderr, with the line limit the
/// host variable `MINWINE_GUEST_LOG_LIMIT` sets (D851). A value that is not
/// a number is reported on the same stream, and the default applies.
fn guest_diagnostics() -> ::nt_layer::Diagnostics {
    let d = ::nt_layer::Diagnostics::stderr();
    match ::nt_layer::diag::parse_limit(std::env::var_os(::nt_layer::diag::LIMIT_VAR).as_deref()) {
        Ok(limit) => d.with_limit(limit),
        Err(m) => {
            (d.line_writer())(&m);
            d
        }
    }
}

/// The virtual FS over `roots`, of a first process and of a child alike. The
/// empty images of the DLLs minwine does not have (D735) are a last resort in
/// it: a file a program installed under the name goes before one (D1215).
pub(crate) fn open_vfs(roots: &Roots<'_>) -> std::io::Result<Vfs> {
    let mut vfs = Vfs::new(roots)?;
    vfs.set_absent_images(loader::thunks::absent_dlls().map(str::to_string).collect(), pe::absent_dll_image);
    Ok(vfs)
}

/// The NT layer for `cfg`: the virtual FS over its directories, the host's
/// std streams, and a fresh process cookie (D65).
pub fn nt_layer(cfg: &RunConfig, number_of_processors: u32) -> Result<NtLayer, RunError> {
    let roots = Roots { drive_c: &cfg.drive_c, system32: cfg.system32.as_deref(), work: cfg.work_dir.as_deref() };
    let vfs = open_vfs(&roots).map_err(host_err("opening the virtual file system"))?;
    let system = SystemInfo { number_of_processors, physical_pages: SystemInfo::DEFAULT_PHYSICAL_PAGES };
    let mut nt_layer = NtLayer::new(Streams::host(), vfs, system);
    let diagnostics = guest_diagnostics();
    let log = diagnostics.line_writer();
    nt_layer.set_diagnostics(diagnostics);
    nt_layer.set_cookie(random_u32());
    let log: Arc<dyn Fn(&str) + Send + Sync> = Arc::new(log);
    nt_layer.set_topology_source(host_cpu::topology(log.clone()));
    // The prefix's object region (D537): before any id is handed out.
    nt_layer
        .join_prefix()
        .map_err(|status| RunError::Status { what: "joining the prefix object region (run/objects)".into(), status })?;
    // The console (D651 item 1), once the process id is the region's. Its
    // original title is the image path the process was started with.
    if cfg.console {
        let title: Vec<u16> = cfg.image_path.encode_utf16().collect();
        nt_layer.attach_host_console(&title).map_err(host_err("the console"))?;
    }
    nt_layer.set_console_terminal(console_launcher(&cfg.new_console_terminal));
    // The host's monitors' EDIDs and display adapters' class keys, in
    // memory only, and the vendor driver DLLs its cards have (D825, D845,
    // D848).
    display_devices::set_up(&mut nt_layer);
    set_up_hid(&mut nt_layer, log);
    // The host's TPM behind `\Device\TPM` (D955); one that cannot be
    // opened is a PC without a TPM.
    nt_layer.set_tpm_paths(Some(sys::tpm::Paths::host()));
    Ok(nt_layer)
}

/// The host's HID collections (D942), or a test script's instead
/// (`MINWINE_TEST_HID`, D944), for a process and for each child process.
/// The XInput twin rule's lines go to the diagnostics: the rule runs under
/// the NT-layer lock, where a `MinwineLog` call would wait for that lock
/// (D943).
fn set_up_hid(nt_layer: &mut NtLayer, log: Arc<dyn Fn(&str) + Send + Sync>) {
    match std::env::var_os(::nt_layer::hid::SCRIPT_VAR) {
        Some(path) => match ::nt_layer::hid::ScriptFile::open(path.into()) {
            Ok(s) => nt_layer.set_hid_backend(Arc::new(s)),
            Err(e) => log(&format!("hid-test FAIL script: {e}")),
        },
        None => nt_layer.set_hid_backend(Arc::new(::nt_layer::hid::HostBackend)),
    }
    nt_layer.hid_twins().set_log(log);
}

/// Host startup parameters, including NT-layer identity and allocated handles (D93).
#[derive(Clone, Debug)]
struct Startup {
    identity: StartupInfo,
    image_path: String,
    current_directory: String,
    args: Vec<String>,
    env: Vec<(String, String)>,
    /// An application child's exact command line and environment block
    /// (D278).
    command_line: Option<String>,
    environment_block: Option<Vec<u8>>,
    /// A suspended child's bootstrap socket: its initial thread waits there
    /// for the resume record (D278).
    resume: Option<Arc<std::os::fd::OwnedFd>>,
    /// The initial `ConsoleFlags` (D654 item 2).
    console_flags: u32,
    /// An application child's `wShowWindow` (D1138).
    show_window: Option<u16>,
    /// An application child's `RuntimeData`, its creator's
    /// `STARTUPINFO.lpReserved2` bytes (D674 item 7).
    runtime_data: Option<Vec<u8>>,
    /// The main image may be a DLL: an `NtCreateUserProcess` child (D991).
    dll_main_image: bool,
}

/// Run one process with direct in-process NT dispatch (D93). This is not a
/// reusable embedding API: guest-range and signal state live until host exit.
/// `extensions` gives the host extensions `cfg.host` enables (D837).
pub fn run(cfg: RunConfig, extensions: extension::Provider<'_>) -> Result<u32, RunError> {
    let vm = claim_guest_range()?;
    let nproc = number_of_processors();
    let mut nt_layer = nt_layer(&cfg, nproc)?;
    nt_layer.set_create_time(clock::TimeBase::new().system_time());
    use std::os::unix::ffi::OsStrExt;
    let bytes = |p: &PathBuf| p.as_os_str().as_bytes().to_vec();
    let prefix = children::Prefix {
        drive_c: Some(bytes(&cfg.drive_c)),
        system32: cfg.system32.as_ref().map(bytes),
        work: cfg.work_dir.as_ref().map(bytes),
    };
    let startup = Startup {
        identity: nt_layer.startup_info(),
        image_path: cfg.image_path,
        current_directory: cfg.current_directory,
        args: cfg.args,
        // The display drivers' variables (D856), then the program's own,
        // which replace them.
        env: display_devices::host_driver_environment().into_iter().chain(cfg.env).collect(),
        command_line: None,
        environment_block: None,
        resume: None,
        console_flags: 0,
        show_window: None,
        runtime_data: None,
        dll_main_image: false,
    };
    let mem = direct_memory()?;
    let gw = Arc::new(InProcessGateway::new(nt_layer, mem, Limits::default()));
    let rt = Runtime::new_in_process(vm, gw, startup.identity.main_thread);
    set_up_host(&rt, &cfg.host, extensions);
    if let Some(child_entry) = cfg.child_entry {
        let new_console_terminal = cfg.new_console_terminal.as_ref().map(|t| t.command.clone());
        let _ = rt.launch.set(launch::Launch { child_entry, prefix, new_console_terminal, host: cfg.host });
    }
    if let Some(id) = cfg.app_id {
        let _ = rt.app_declared.set(id);
    }
    run_prepared(rt, startup)
}

/// The embedder's host setup for `rt` (D837): its extensions, from
/// `provider`, and the loader's export redirects and added exports (D1610).
fn set_up_host(rt: &Runtime<LinuxHost>, host: &extension::HostSetup, provider: extension::Provider<'_>) {
    let table = extension::Table::from_ids(&host.extensions, provider, &|m| rt.log(m));
    let _ = rt.extensions.set(table);
    rt.with_modules(|m, _| {
        m.set_export_redirects(host.redirects.clone());
        m.set_added_exports(host.added_exports.clone());
    });
}

/// The private child entry (D278): build this process from the bootstrap on
/// `sock` (descriptor 3), acknowledge, and run it. Before the acknowledgement
/// every failure is acknowledged with its NTSTATUS and returned. The terminal
/// channel (descriptor 4) is the caller's to install first. `extensions`
/// gives the host extensions the bootstrap's setup enables (D837).
pub fn run_child(
    sock: std::os::fd::OwnedFd,
    child_entry: Option<PathBuf>,
    new_console_terminal: Option<newconsole::NewConsoleTerminal>,
    extensions: extension::Provider<'_>,
) -> Result<u32, RunError> {
    use std::os::fd::AsFd;
    let refuse = |sock: &std::os::fd::OwnedFd, what: String, status: NtStatus| {
        let _ = children::ack(sock.as_fd(), status.to_raw());
        RunError::Status { what, status }
    };
    let (boot, mut fds) = children::receive(sock.as_fd()).map_err(|e| {
        let status = match e {
            children::BootError::Malformed(_) | children::BootError::Truncated => NtStatus::INVALID_PARAMETER,
            _ => NtStatus::UNSUCCESSFUL,
        };
        refuse(&sock, format!("the bootstrap: {e:?}"), status)
    })?;
    let text = |units: &[u16], what: &str| {
        String::from_utf16(units).map_err(|_| refuse(&sock, format!("the {what}"), NtStatus::INVALID_PARAMETER))
    };
    let image_path = text(&boot.image, "image path")?;
    let current_directory = text(&boot.current_directory, "current directory")?;
    let command_line = text(&boot.command_line, "command line")?;
    let environment_block: Vec<u8> = boot.environment.iter().flat_map(|u| u.to_le_bytes()).collect();
    let vm = claim_guest_range().map_err(|e| refuse(&sock, e.to_string(), NtStatus::NO_MEMORY))?;
    let nproc = number_of_processors();
    let system = SystemInfo { number_of_processors: nproc, physical_pages: SystemInfo::DEFAULT_PHYSICAL_PAGES };
    let mut nt_layer = children::nt_layer(&boot, &mut fds, Streams::host(), system)
        .map_err(|s| refuse(&sock, "the child's NT layer".into(), s))?;
    let diagnostics = guest_diagnostics();
    let log = diagnostics.line_writer();
    nt_layer.set_diagnostics(diagnostics);
    // The host's processor layout too (D1072).
    let log: Arc<dyn Fn(&str) + Send + Sync> = Arc::new(log);
    nt_layer.set_topology_source(host_cpu::topology(log.clone()));
    // The same display devices as the creator's (D825, D845, D848).
    display_devices::set_up(&mut nt_layer);
    // The same HID collections (D942): a game Steam starts runs as the
    // `steam.exe` helper's child.
    set_up_hid(&mut nt_layer, log.clone());
    // And the host's TPM (D955).
    nt_layer.set_tpm_paths(Some(sys::tpm::Paths::host()));
    nt_layer.set_console_terminal(console_launcher(&new_console_terminal));
    nt_layer.set_elevated(boot.thread_flags & children::THREAD_ELEVATED != 0);
    children::start_console(&boot, &mut nt_layer).map_err(|s| refuse(&sock, "the child's console".into(), s))?;
    nt_layer.set_cookie(random_u32());
    nt_layer.set_create_time(clock::TimeBase::new().system_time());
    let identity = nt_layer.startup_info();
    let mem = direct_memory().map_err(|e| refuse(&sock, e.to_string(), NtStatus::NO_MEMORY))?;
    let gw = Arc::new(InProcessGateway::new(nt_layer, mem, Limits::default()));
    let rt = Runtime::new_in_process(vm, gw, identity.main_thread);
    // The creator's host setup, inherited (D837).
    set_up_host(&rt, &boot.host, extensions);
    let report = boot.host.report_programs.then(|| image_path.clone());
    if let Some(child_entry) = child_entry {
        let new_console_terminal = new_console_terminal.map(|t| t.command);
        let _ = rt.launch.set(launch::Launch {
            child_entry,
            prefix: boot.prefix.clone(),
            new_console_terminal,
            host: boot.host.clone(),
        });
    }
    rt.start_family_timers().map_err(|s| refuse(&sock, "the timers' io_uring reactor".into(), s))?;
    if let Some(place) = &boot.debugger {
        rt.come_to_debugger(place, false)
            .map_err(|e| refuse(&sock, format!("coming to the debugger: {e}"), NtStatus::DEBUGGER_INACTIVE))?;
    }
    let suspended = boot.thread_flags & children::THREAD_SUSPENDED != 0;
    let dll_main_image = boot.thread_flags & children::THREAD_DLL_IMAGE != 0;
    children::ack(sock.as_fd(), 0).map_err(host_err("acknowledging the bootstrap"))?;
    let startup = Startup {
        identity,
        image_path,
        current_directory,
        args: Vec::new(),
        env: Vec::new(),
        command_line: Some(command_line),
        environment_block: Some(environment_block),
        resume: suspended.then(|| Arc::new(sock)),
        console_flags: boot.console_flags,
        show_window: boot.show_window,
        runtime_data: boot.runtime_data.clone(),
        dll_main_image,
    };
    let ended = run_prepared(rt, startup);
    // Before this process ends, so before its creator can (D1614).
    if let (Some(image), Ok(code)) = (report, &ended) {
        log(&launch::ended(&image, *code));
    }
    ended
}

/// A suspended child's initial thread (D278): wait for the resume record on
/// the bootstrap socket. A parent that ends first leaves it suspended, as on
/// Windows.
fn wait_for_resume(sock: &std::os::fd::OwnedFd) {
    use std::os::fd::AsFd;
    loop {
        let mut buf = [0u8; 17];
        match sys::fd::recv_with_fds(sock.as_fd(), &mut buf) {
            Ok(r) if r.len == 16 && buf[..16] == nt_layer::process::RESUME_RECORD => return,
            Ok(r) if r.len == 0 && r.fds.is_empty() => loop {
                std::thread::park();
            },
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(_) => loop {
                std::thread::park();
            },
        }
    }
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
fn run_prepared(rt: Arc<Runtime<LinuxHost>>, startup: Startup) -> Result<u32, RunError> {
    sys::park::install_handler().map_err(host_err("the park signal"))?;
    let mut backend = ::platform::service::SdlBackend::from_env()
        .map_err(|err| RunError::Host { what: "SDL main-thread owner", err })?;
    let fonts = rt.fonts.clone();
    backend.set_titler(sys::window::Titler(Arc::new(move |title, em, room| {
        text::title(&mut dispatch::lock(&fonts), title, em, room)
    })));
    let (mut owner, client) = ::platform::service::Owner::new(backend);
    if let Some(b) = rt.owner_bell() {
        client.set_bell(b);
    }
    let _ = rt.platform.set(client);
    let r = rt.clone();
    std::thread::Builder::new()
        .name("guest-main".into())
        .stack_size(MAIN_HOST_STACK)
        .spawn(move || {
            r.host_thread(|| {
                let ended = main_thread(&r, &startup);
                match &ended {
                    Ok(Ended::Process(code)) => r.debug_process_ended(startup.identity.main_thread.tid, *code),
                    Ok(Ended::Thread) => {}
                    Err(e) => r.debug_process_ended(startup.identity.main_thread.tid, e.terminal_status()),
                }
                // Out of guest code for good: leave the table before the
                // owner's `park_others`, which would otherwise wait all of
                // `PARK_WAIT` for a thread that never parks (D310). Other
                // threads do the same in `thread_main`.
                r.threads.remove(startup.identity.main_thread.tid);
                match ended {
                    Ok(Ended::Process(code)) => r.process_exit(code),
                    Ok(Ended::Thread) => {}
                    Err(e) => r.process_failed(e),
                }
            })
        })
        .map_err(host_err("starting the guest main thread"))?;
    owner.run(|| {
        rt.threads.detach_callbacks();
        rt.threads.park_others(0);
    });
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
/// Where an i386 process's transition page goes: the gate page's address
/// (D1128).
const TRANSITION_PAGE: u32 = nt_types::layout::GATE_PAGE as u32;

// The signal prologue and the gate find the host FS base through the
// TEB32 (`sys::wow64`); the field must be where they look.
const _: () = assert!(
    std::mem::offset_of!(nt_types::abi::TebBlock, wow64_host_fs) as i64 == sys::wow64::HOST_FS_FROM_TEB32 + 0x2000
);

fn main_thread(rt: &Arc<Runtime<LinuxHost>>, startup: &Startup) -> Result<Ended, RunError> {
    // Loading and PEB/TEB construction use guarded copies before SEH is armed.
    let _alt_stack = sys::signals::install_fault_handlers().map_err(host_err("fault handlers"))?;
    let file_name = startup.image_path.rsplit('\\').next().expect("image file name");
    let identity = startup.identity;
    let image_path = &startup.image_path;
    let exe = rt
        .read_image(&format!(r"\??\{image_path}"))
        .map_err(|status| RunError::Status { what: format!("reading {image_path}"), status })?;
    if startup.dll_main_image {
        rt.with_modules(|m, _| m.allow_dll_main_image());
    }
    // An AnyCPU .NET program is a 64-bit one (D1621).
    let exe = match pe::managed::for_x64(&exe, pe::managed::Use::Program) {
        std::borrow::Cow::Owned(wide) => wide,
        std::borrow::Cow::Borrowed(_) => exe,
    };
    // An i386 exe runs as a WoW64 process (D1124 to D1130): its code is
    // 32-bit, its addresses below its 32-bit limit.
    let x86 = pe::parse_x86(&exe).ok();
    let wow64 = x86.is_some();
    let limit32 = x86.as_ref().map(wow64::limit32).unwrap_or(0x7FFF_0000);
    if wow64 {
        if !sys::wow64::host_supports_wow64() {
            return Err(RunError::Host {
                what: "starting a 32-bit program",
                err: "the host kernel does not let user code use FSGSBASE (D1125)".into(),
            });
        }
        rt.with_vm(|vm| {
            vm.set_limit32(limit32);
            if x86.as_ref().is_some_and(wow64::data_runs) {
                vm.run_data();
            }
            process::map_fixed_pages_wow64(vm, sys::wow64::transition_page(TRANSITION_PAGE))
        })?;
        rt.set_wow64();
    } else {
        rt.with_vm(|vm| process::map_fixed_pages(vm, sys::gate::gate_entry_address()))?;
    }
    rt.set_clock(live_kuser_shared_data(rt.time(), identity.number_of_processors)?);
    live_fast_sync(rt)?;
    // The manifest, before any guest code (D314): a bad one ends the start.
    // Its assemblies' DLLs are the exe's imports (D1198).
    let context = actctx::process_context(&**rt, image_path, &exe, wow64).map_err(|e| RunError::Status {
        what: format!("the side-by-side configuration of {image_path} (manifest error {e:?})"),
        status: NtStatus(e.status()),
    })?;
    rt.with_modules(|m, _| m.set_activation_context(context.clone()));
    let (image, base) = rt.load_process_modules(image_path, &exe)?;
    // The app identity, before any window (D375).
    let _ = rt.app.set(identity::of(rt.app_declared.get().map(String::as_str), file_name, &exe));
    let information = pe::section_image(&exe, false)
        .map(|s| s.info)
        .map_err(|e| RunError::Host { what: "reading the program's headers", err: format!("{e:?}") })?;
    // The file's bytes are not needed past here; this thread runs the guest
    // until the process ends, so they go now (D831).
    drop(exe);
    if let Some(c) = context.as_deref() {
        rt.manifest_dpi(c);
        // An executable that requires an administrator runs elevated
        // however it was started (D1138).
        if actctx::requires_administrator(c)
            && let Some(g) = &rt.in_process
        {
            g.with_nt_layer(|nt| nt.set_elevated(true));
        }
    }
    let cwd = rt
        .open_directory(&startup.current_directory)
        .map_err(|status| RunError::Status { what: "opening the current directory".into(), status })?;
    let spec = ProcessSpec {
        image_path: image_path.clone(),
        current_directory_path: startup.current_directory.clone(),
        args: startup.args.clone(),
        env: startup.env.clone(),
        command_line: startup.command_line.clone(),
        environment_block: startup.environment_block.clone(),
        process_id: identity.main_thread.pid as u64,
        thread_id: identity.main_thread.tid as u64,
        number_of_processors: identity.number_of_processors,
        std_handles: identity.std_handles,
        current_directory: cwd,
        console: identity.console,
        console_flags: startup.console_flags,
        show_window: startup.show_window,
        runtime_data: startup.runtime_data.clone(),
    };
    let mut exe_info = process::ExeInfo::new(&image, base);
    if let Some(entry) = rt.with_modules(|m, _| m.exe_entry()) {
        exe_info.entry = entry;
    }
    let p = rt.with_vm(|vm| process::build(vm, &spec, &exe_info))?;
    let p32 = if wow64 {
        let entry = TRANSITION_PAGE + sys::wow64::ENTRY32_OFFSET;
        let p32 = rt.with_vm(|vm| wow64::build32(vm, &spec, &exe_info, &p, entry))?;
        rt.set_wow64_process(wow64::Wow64Process {
            peb64: p.peb,
            peb32: u64::from(p32.peb),
            user_max: limit32 - 1,
            transition: entry,
        });
        Some(p32)
    } else {
        None
    };
    let system = if wow64 { actctx::SYSTEM_DEFAULT_X86 } else { actctx::SYSTEM_DEFAULT };
    let peb32 = p32.as_ref().map(|p| p.peb);
    rt.with_vm(|vm| process::place_activation_contexts(vm, p.peb, peb32, context.as_deref(), system))?;
    rt.process_started(p.peb)
        .map_err(|status| RunError::Status { what: "registering the process PEB".into(), status })?;
    let information =
        nt_types::abi::SectionImageInformation { transfer_address: base + u64::from(image.entry_rva), ..information };
    rt.image_started(image_path, information, &spec.whole_command_line()?);
    rt.set_peb(p.peb)?;
    if let Some(w) = &p32 {
        rt.set_peb32(w.peb)?;
    }
    rt.set_main_teb(p.teb)?;
    let thread_start = rt.set_thread_start(image.stack_reserve, image.stack_commit);

    let host_gate_stack = sys::mm::HostStack::with_guard(HOST_GATE_STACK_SIZE, HOST_GATE_STACK_GUARD)
        .map_err(host_err("host gate stack"))?;
    let dispatcher = rt.clone();
    let _gate = sys::gate::install(&host_gate_stack, Rc::new(move |call| dispatcher.dispatch(call)));
    let _armed = rt.arm_faults(p.deallocation_stack);
    sys::thread::set_gs_base(p.teb).map_err(host_err("setting the GS base"))?;
    // 32-bit code's FS: an LDT entry on the TEB32; the host's own FS base
    // saved in the TEB64 for the way back (D1125).
    let _ldt = match &p32 {
        Some(w) => {
            let e = sys::wow64::LdtEntry::new(w.teb, nt_types::abi::Teb::ALLOC_SIZE as u32)
                .map_err(host_err("the TEB32's LDT entry"))?;
            e.use_on_this_thread();
            let fs = sys::wow64::host_fs_base().map_err(host_err("reading the host FS base"))?;
            let at = p.teb + std::mem::offset_of!(nt_types::abi::TebBlock, wow64_host_fs) as u64;
            rt.with_vm(|vm| vm.write(at, &fs.to_le_bytes())).map_err(|err| RunError::Vm { what: "TEB64", err })?;
            sys::wow64::activate(TRANSITION_PAGE);
            Some(e)
        }
        None => None,
    };
    let info = ThreadInfo::new(identity.main_thread.tid, p.teb);
    // Its registers while it starts, and how other threads stop it (D1106).
    let start = thread_start.map(|at| match &p32 {
        Some(w) => spawn::initial_context32(at, p.entry, w.peb.into(), p.stack_base),
        None => spawn::initial_context(at, p.entry, p.peb, p.stack_base),
    });
    if let Some(c) = &start {
        info.park.set_start(c);
    }
    if let Some(g) = &rt.in_process {
        g.with_nt_layer(|nt| nt.set_thread_park(info.tid, info.teb, info.park.clone()));
    }
    rt.threads.add(info.clone());
    let _park = sys::park::register(info.park.clone());
    info.set_host_tid(sys::thread::gettid());
    rt.debug_built(p.peb);
    let caller: Arc<dyn dispatch::GuestCaller> =
        if wow64 { Arc::new(wow64::Sys32Caller::new(p.stack_base)) } else { Arc::new(SysCaller::new(p.stack_base)) };
    rt.set_caller(caller.clone());
    let _current = threads::enter(Current { gw: rt.main_gateway(), ctx: rt.main_ctx(), caller, info });
    match rt.thread_started(p.teb) {
        Completion::Return(s) if s.is_success() => {}
        Completion::ExitProcess(code) => return Ok(Ended::Process(code)),
        Completion::Park => {
            sys::park::killed_or_park();
        }
        other => {
            return Err(RunError::Host { what: "starting the main thread", err: format!("{other:?}") });
        }
    }
    // CREATE_SUSPENDED (D278): no guest code before the resume.
    if let Some(sock) = &startup.resume {
        wait_for_resume(sock);
    }
    rt.debug_started();
    let ended = main_thread_started(rt, file_name, &p, p32, start);
    // Another thread ended it (D1106).
    match rt.finish_killed_thread(identity.main_thread.tid) {
        Some(code) => Ok(Ended::Process(code)),
        None if sys::park::killed().is_some() => Ok(Ended::Thread),
        None => ended,
    }
}

/// The guest main thread's run once it has passed its start gate: ntdll's
/// process initialization, the DLLs, then the exe, as `start` says. `p32`
/// is the 32-bit half of an i386 exe's process.
fn main_thread_started(
    rt: &Arc<Runtime<LinuxHost>>,
    file_name: &str,
    p: &process::Process,
    p32: Option<wow64::Process32>,
    start: Option<nt_types::abi::Context>,
) -> Result<Ended, RunError> {
    let enter = |entry, args: [u64; 3]| match &p32 {
        // stdcall: the arguments truncated to 32 bits on the stack.
        Some(w) => sys::wow64::enter_guest32(entry as u32, w.stack_base, &args.map(|a| a as u32))
            .map_err(|e| RunError::Host { what: "entering 32-bit code", err: e.to_string() }),
        None => sys::entry::enter_guest(entry, p.stack_base, args)
            .map_err(|e| RunError::Host { what: "entering the guest", err: e.to_string() }),
    };
    // What 32-bit code is handed: the PEB32, not the PEB64.
    let peb = p32.map_or(p.peb, |w| u64::from(w.peb));

    // ntdll's process initialization (the process heap) comes first.
    if let Some(ntdll) = rt.ntdll_entry() {
        match enter(ntdll.1, [ntdll.0, DLL_PROCESS_ATTACH, peb])? {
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
    match start {
        // The Windows rule (D75): the main thread starts like any other.
        Some(start) => match rt
            .enter_start(start, None)
            .map_err(|e| RunError::Host { what: "entering the guest", err: e.to_string() })?
        {
            None => Ok(Ended::Thread),
            Some(GuestReturn::Returned(code)) => {
                Ok(match rt.exit_thread_from_host(sys::entry::IntegerReturn(code).u32()) {
                    Some(code) => Ended::Process(code),
                    None => Ended::Thread,
                })
            }
            Some(r) => Ok(Ended::of(r).expect("not Returned")),
        },
        // An ntdll without RtlUserThreadStart: returning from the entry
        // point ends the process as ExitProcess does, the DLLs detached
        // first (NtTerminateProcess skips that).
        None => match enter(p.entry, [peb, 0, 0])? {
            GuestReturn::Returned(code) => {
                Ok(Ended::Process(rt.end_process()?.unwrap_or(sys::entry::IntegerReturn(code).u32())))
            }
            r => Ok(Ended::of(r).expect("not Returned")),
        },
    }
}

mod atoms;
mod audio;
mod clipboard;
mod cursor;
mod dinput;
mod display_devices;
mod focus;
mod gamepad;
mod gdi_dc;
mod gdi_ext;
mod gdiplus;
mod geometry;
mod hooks;
mod host_cpu;
mod imm;
mod inject;
mod keyboard;
mod menu;
mod mouse;
mod network;
mod paint;
mod power;
mod rawinput;
mod scroll;
mod shape;
mod text;
mod uniscribe;
mod vulkan;
mod windows;
mod wsi;
