//! The dispatcher behind the gate (plan §4.2).
//!
//! `sys::gate` calls [`Runtime::dispatch`] on the host gate stack with the
//! guest address of a `RawCall`. The record is copied out of guest memory
//! once, then routed by the syscall table: `Local` calls run here, `Broker`
//! calls go through the gateway, and unknown numbers return
//! `STATUS_NOT_IMPLEMENTED`.
//!
//! Module initialization (M4) calls guest code: `DllMain` and TLS
//! callbacks, at process start on the main guest stack and from
//! `LdrLoadDll`, `LdrUnloadDll` and `LdrShutdownProcess` nested inside the
//! gate call ([`GuestCaller`]). The module lock is never held while guest
//! code runs, so that code can call the loader again.
//!
//! M6: every guest thread dispatches through the same runtime, with its own
//! gateway, `CallCtx` and guest caller ([`crate::threads::Current`]). The
//! loader lock (D73) is held across loads, unloads, shutdown and thread
//! notifications, guest callbacks included. Thread creation and the thread
//! calls are in [`crate::spawn`].

use std::mem::offset_of;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, Weak};

use crate::wow64::Wow64Process;
use std::time::{Duration, Instant};

use gateway::{CallCtx, Completion, InProcessGateway, NtGateway};
use guest_mem::GuestMemory;
use nt_abi::local::{LOCK_TRY_ONLY, LocalRequest, MapView};
use nt_abi::{NtReply, Output};
use nt_types::abi::{Peb, Plain};
use nt_types::file::access;
use nt_types::layout::PAGE_SIZE;
use nt_types::memory::{
    MEMORY_MAPPED_FILENAME_INFORMATION, MEMORY_WORKING_SET_EX_INFORMATION, MEMORY_WORKING_SET_INFORMATION,
    MEMORY_WORKING_SET_X86,
};
use nt_types::{Class, Handle, NtStatus, RawCall, Sysno};
use pe::{Image, Symbol};
use sys::entry::{GuestReturn, IntegerReturn, Win64CallFrame};
use sys::gate::GateResult;

use crate::client::{Client, SCRATCH_SIZE};
use crate::clock::{Clock, TimeBase};
use crate::image::ImageFile;
use crate::modules::{
    self, DLL_PROCESS_ATTACH, DLL_PROCESS_DETACH, DLL_THREAD_ATTACH, DllPath, InitStep, ModuleEnv, Modules, Search,
};
use crate::threads::{self, LoaderLock, ProcessEnd, ThreadTable};
use crate::vm::{Host, MemType, Protect, Vm};
use crate::{RAW_SYSCALLS_VAR, RunError, local};

/// Explicit Win64 scalar call frame; full integer/pointer return.
pub trait GuestCaller: Send + Sync {
    fn call(&self, entry: u64, frame: &Win64CallFrame) -> Result<GuestReturn, RunError>;

    /// Calls outside a gate call put their frame below `stack_top` from now
    /// on (D792, D1191).
    fn set_stack_top(&self, stack_top: u64) {
        let _ = stack_top;
    }
}

/// The caller before the process can run guest code: refuses.
#[derive(Debug)]
struct NoGuest;

impl GuestCaller for NoGuest {
    fn call(&self, entry: u64, _: &Win64CallFrame) -> Result<GuestReturn, RunError> {
        Err(RunError::Host { what: "calling guest code", err: format!("no guest thread to call {entry:#x} on") })
    }
}

/// The production caller: on the thread's guest stack outside a gate call
/// (process and thread start), nested inside the gate call from the
/// dispatcher (`sys::gate::call_nested`).
#[derive(Debug)]
pub struct SysCaller {
    /// Top of the thread's guest stack: where calls outside a gate call
    /// put their frame. A thread whose start context was set starts its
    /// calls below that context's RSP (D792).
    stack_top: AtomicU64,
}

impl SysCaller {
    pub fn new(stack_top: u64) -> SysCaller {
        SysCaller { stack_top: AtomicU64::new(stack_top) }
    }
}

impl GuestCaller for SysCaller {
    fn set_stack_top(&self, stack_top: u64) {
        self.stack_top.store(stack_top, Ordering::Relaxed);
    }

    fn call(&self, entry: u64, frame: &Win64CallFrame) -> Result<GuestReturn, RunError> {
        if sys::gate::in_gate_call() {
            sys::gate::call_nested_frame(entry, frame)
                .map_err(|e| RunError::Host { what: "calling guest code from a gate call", err: e.to_string() })
        } else {
            sys::entry::enter_frame(entry, self.stack_top.load(Ordering::Relaxed), frame)
                .map_err(|e| RunError::Host { what: "entering the guest", err: e.to_string() })
        }
    }
}

/// Why initialization stopped.
#[derive(Debug)]
pub enum InitError {
    /// The guest exited the process from inside a callback.
    Exit(u32),
    /// The guest ended the calling thread from inside a callback.
    ThreadExit(u32),
    /// This module's `DllMain(PROCESS_ATTACH)` returned FALSE.
    Failed(String),
    Host(RunError),
}

/// The guest process's runtime state: what the dispatcher needs.
pub struct Runtime<H: Host> {
    pub(crate) vm: Arc<Mutex<Vm<H>>>,
    gw: Arc<dyn NtGateway>,
    /// Typed host setup; absent only for isolated dispatcher tests.
    pub(crate) in_process: Option<Arc<InProcessGateway>>,
    /// The console this process is attached to (D652): its exit paths
    /// detach from it without the gateway's lock. It changes with
    /// `FreeConsole`, `AllocConsole` and `AttachConsole` (D655 item 3).
    pub(crate) console: Mutex<Option<Arc<nt_layer::console::Console>>>,
    pub(crate) mem: Arc<dyn GuestMemory>,
    /// Synthetic process/main-thread identity from typed NT-layer startup.
    pub(crate) ctx: CallCtx,
    /// The broker has recorded the process's exit (it answered a call with
    /// `ExitProcess`).
    exit_recorded: AtomicBool,
    pub(crate) modules: Mutex<Modules>,
    time: TimeBase,
    /// GetTickCount's clock for messages and window timers (D427).
    ticks: crate::clock::TickMs,
    caller: Mutex<Arc<dyn GuestCaller>>,
    /// The PEB, once built: passed as `lpReserved` for static loads.
    pub(crate) peb: Mutex<u64>,
    /// The runtime itself, to start threads that share it.
    pub(crate) me: OnceLock<Weak<Runtime<H>>>,
    pub(crate) threads: ThreadTable,
    pub(crate) loader: LoaderLock,
    pub(crate) end: ProcessEnd,
    /// `ntdll!RtlUserThreadStart`, where every thread starts (D75).
    pub(crate) thread_start: AtomicU64,
    /// `ntdll!KiUserExceptionDispatcher`, where guest faults resume (D76).
    pub(crate) exception_dispatcher: AtomicU64,
    /// `ntdll!RtlRestoreContext`: where a thread whose start context was
    /// set starts (D792).
    pub(crate) context_restore: AtomicU64,
    /// `ntdll!minwine_call_init_routine`, minwine's private export that
    /// calls a `DllMain(DLL_THREAD_ATTACH)` under a frame of NULL (D687).
    pub(crate) init_routine: AtomicU64,
    /// `ntdll!minwine_call_tls_callback`, minwine's private export that
    /// calls a TLS callback with `DLL_THREAD_ATTACH` and ends it on an
    /// exception it does not handle (D981).
    pub(crate) tls_routine: AtomicU64,
    /// `ntdll!minwine_dll_notification`, minwine's private export that tells
    /// the functions of `LdrRegisterDllNotification` of a DLL (D1277).
    pub(crate) notification: AtomicU64,
    /// `ntdll!minwine_module_context`, which puts the context of a DLL's own
    /// manifest on the thread's stack for its entry point (D1625).
    pub(crate) module_context: AtomicU64,
    /// `ntdll!minwine_raw_syscall`, where a guest's raw `syscall` resumes
    /// (D953); 0 when ntdll has none or [`RAW_SYSCALLS_VAR`] turns it off.
    pub(crate) raw_syscall_entry: AtomicU64,
    /// The exe is i386 (WoW64, D1125): calls come from 32-bit code and go
    /// through `nt_abi::wow64` (D1130).
    pub(crate) wow64: AtomicBool,
    /// The WoW64 process's PEB, PEB32 and 32-bit limit, once built: what
    /// the call thunks need (D1132).
    pub(crate) wow64_process: OnceLock<Wow64Process>,
    /// The exe's `SizeOfStackReserve`, for threads that ask for no size.
    pub(crate) default_stack: AtomicU64,
    /// The exe's `SizeOfStackCommit` (D805).
    pub(crate) default_commit: AtomicU64,
    /// The `KUSER_SHARED_DATA` clock, kept as long as the process runs.
    clock: Mutex<Option<Clock>>,
    pub(crate) platform: OnceLock<platform::service::Client>,
    pub(crate) windows: Arc<Mutex<nt_layer::windows::Desktop>>,
    /// GDI objects (M9 Task 24): DCs, bitmaps, brushes, regions. Lock
    /// order: `windows` is never taken while this is held.
    pub(crate) gdi: Arc<Mutex<gdi::objects::Gdi>>,
    /// The process's fonts (M9 Task 26, D385); never locked with `gdi`.
    pub(crate) fonts: Arc<Mutex<text::Engine>>,
    /// The pictures gdiplus.dll had decoded and has yet to take (D1623).
    pub(crate) pictures: Arc<Mutex<crate::gdiplus::Pictures>>,
    /// Each window's client frame, which GDI draws into and the platform
    /// owner presents (D337).
    pub(crate) frames: Arc<Mutex<std::collections::HashMap<u64, ::platform::video::SharedFrame>>>,
    /// The windows Vulkan surfaces hold (D754 §1); its lock is a leaf.
    pub(crate) wsi: Arc<crate::wsi::Wsi>,
    /// The engine of message-queue sources for a runtime without the
    /// in-process NT layer (dispatcher tests); otherwise the NT layer's.
    pub(crate) ui_engine: OnceLock<nt_layer::sync::Engine>,
    /// The thread that moves messages other processes posted into this
    /// process's queues (D539), started with its first window.
    pub(crate) inbox: OnceLock<()>,
    /// The io_uring reactor (D257), the NT layer's executor of
    /// asynchronous requests and the waitable timers' (D722); its ring
    /// starts at the first request or timer set.
    pub(crate) io: Option<crate::io::Reactor>,
    /// The child entry and prefix for `CreateProcess` (D278).
    pub(crate) launch: OnceLock<crate::launch::Launch>,
    /// The process's app identity (M9 Task 26, D375): the app id `minwine
    /// run --app-id` declared, the identity made from the exe, and whether
    /// the compositor was told and the first toplevel's line logged.
    pub(crate) app_declared: OnceLock<String>,
    pub(crate) app: OnceLock<crate::identity::Identity>,
    pub(crate) app_sent: std::sync::atomic::AtomicBool,
    pub(crate) app_logged: std::sync::atomic::AtomicBool,
    /// `xdg-toplevel-icon-v1` as the first icon set found it: 0 not known,
    /// 1 present, 2 absent.
    pub(crate) icon_protocol: std::sync::atomic::AtomicU8,
    /// XInput's pads (M9 Task 29, D454), under their own lock: never taken
    /// with `windows`, never held across a platform round trip.
    pub(crate) gamepads: Arc<Mutex<crate::gamepad::GamepadState>>,
    /// The platform's gamepad part was asked for at the first XInput call:
    /// whether it runs.
    pub(crate) gamepad_start: OnceLock<bool>,
    /// A foreground DirectInput device is acquired: each window call is
    /// followed by a focus check (M9 Task 30, D463).
    pub(crate) dinput_watch: AtomicBool,
    /// This runtime among the process's: what a thread's cached answers
    /// about its state are keyed by (D600).
    pub(crate) id: u64,
    /// A clipboard offer waits for the keyboard focus (D403): only then
    /// does a message retrieval look at the clipboard under the window
    /// lock (D600). Set before the offer is stored; a stale `true` only
    /// costs that look.
    pub(crate) clipboard_deferred: AtomicBool,
    /// [`platform::video::marks`] when a finished redraw last asked for the
    /// dirty frames (D426): while it holds, no frame became dirty since.
    pub(crate) frames_seen: AtomicU64,
    /// The monitors were read from the compositor (`DisplayState::known`,
    /// which never goes back to false): `display_ready` then takes no lock.
    pub(crate) display_known: AtomicBool,
    /// The audio service's process state (M9 Task 31, D469, D475): made
    /// at the first AUDIO call.
    pub(crate) audio: OnceLock<Arc<crate::audio::AudioState>>,
    /// The platform's audio part was asked for at the first call that
    /// needs it: whether it runs.
    pub(crate) audio_start: OnceLock<bool>,
    /// The lookup-miss log (D745): opened at the first miss, `None` when
    /// it is off or could not be opened.
    misses: OnceLock<Option<crate::misses::MissLog>>,
    /// The host extensions the embedder enabled for this process (D837):
    /// set once at start; unset, every `MinwineExtension` call is
    /// `STATUS_NOT_IMPLEMENTED`.
    pub(crate) extensions: OnceLock<crate::extension::Table>,
    /// The process's debugger, if it has one (D1326).
    pub(crate) debug: crate::debug::Debugged,
}

impl<H: Host> std::fmt::Debug for Runtime<H> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Runtime").field("ctx", &self.ctx).finish_non_exhaustive()
    }
}

/// [`ModuleEnv`] over the runtime: image bytes through the broker, the VA
/// manager behind its lock.
pub(crate) struct Env<'a, H: Host> {
    rt: &'a Runtime<H>,
}

impl<H: Host> ModuleEnv for Env<'_, H> {
    type H = H;
    fn open_image(&mut self, nt_path: &str) -> Result<ImageFile, NtStatus> {
        self.rt.open_image(nt_path)
    }
    fn files(&self) -> Option<&dyn crate::actctx::Files> {
        Some(self.rt)
    }
    fn log(&mut self, msg: &str) {
        self.rt.log(msg);
    }
    fn lookup_miss(&mut self, what: &str) {
        self.rt.lookup_miss(what);
    }
    fn vm<R>(&mut self, f: impl FnOnce(&mut Vm<H>) -> R) -> R {
        f(&mut self.rt.lock_vm())
    }
}

pub(crate) fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    // A poisoned lock means a panic in the gate, which terminated the
    // guest (plan §4.2); the state is only read on the way out.
    m.lock().unwrap_or_else(|p| p.into_inner())
}

/// The threads' TLS cells for the NT layer (D1216): the runtime's thread
/// table and its guest memory.
struct TlsCells<H: Host>(Weak<Runtime<H>>);

impl<H: Host> std::fmt::Debug for TlsCells<H> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("TlsCells")
    }
}

impl<H: Host> nt_layer::threads::TlsCells for TlsCells<H> {
    fn zero(&self, cell: u32) -> Result<(), NtStatus> {
        let rt = self.0.upgrade().ok_or(NtStatus::PROCESS_IS_TERMINATING)?;
        rt.threads.zero_tls_cell(&*rt.mem, rt.is_wow64(), cell).map_err(|_| NtStatus::ACCESS_VIOLATION)
    }
}

/// Copy a reply out and return its status to the guest.
pub(crate) fn reply(r: NtReply, mem: &dyn GuestMemory) -> GateResult {
    GateResult::Return(nt_abi::complete(&r, mem).status.to_raw())
}

pub(crate) fn status(s: NtStatus) -> GateResult {
    GateResult::Return(s.to_raw())
}

/// The gate's result for a completion of the calling thread's own call.
pub(crate) fn completion(c: Completion) -> GateResult {
    match c {
        Completion::Return(s) => status(s),
        Completion::ExitProcess(code) => GateResult::Exit(code),
        Completion::ExitThread(code) => GateResult::ExitThread(code),
        // The call was cancelled or is not served: the process exits, or
        // another thread ends this one (D1106).
        Completion::Park => GateResult::ExitThread(sys::park::killed_or_park()),
    }
}

/// Where and how a `DllMain(DLL_THREAD_ATTACH)` is called (D687): through
/// `via` (`ntdll!minwine_call_init_routine`, which takes the entry first)
/// when it is known, otherwise `entry` itself.
fn init_call(via: u64, entry: u64, args: [u64; 3]) -> (u64, Win64CallFrame) {
    if via == 0 { (entry, args.into()) } else { (via, [entry, args[0], args[1], args[2]].into()) }
}

/// An NT timeout (`LARGE_INTEGER`: negative is relative in 100 ns units,
/// positive an absolute system time) as a deadline, `system_time` being
/// the current system time.
pub(crate) fn deadline(t: i64, system_time: u64) -> Instant {
    let ticks = if t <= 0 { t.unsigned_abs() } else { (t as u64).saturating_sub(system_time) };
    let wait = Duration::from_nanos(ticks.saturating_mul(100));
    Instant::now().checked_add(wait).unwrap_or_else(|| Instant::now() + Duration::from_secs(1 << 40))
}

/// The next [`Runtime::id`].
static NEXT_RUNTIME_ID: AtomicU64 = AtomicU64::new(1);

impl<H: Host> crate::actctx::Files for Runtime<H> {
    fn read(&self, path: &str) -> Result<Vec<u8>, NtStatus> {
        self.read_file(path)
    }
    fn list(&self, directory: &str) -> Vec<String> {
        self.with_client(|c| c.list_directory(directory)).unwrap_or_default()
    }
}

impl<H: Host> Runtime<H> {
    pub fn new(vm: Arc<Mutex<Vm<H>>>, gw: Arc<dyn NtGateway>, mem: Arc<dyn GuestMemory>, ctx: CallCtx) -> Self {
        // The NT layer's image sections parse with the loader's PE code (D445).
        crate::image_section::install();
        Runtime {
            vm,
            gw,
            in_process: None,
            console: Mutex::new(None),
            mem,
            ctx,
            exit_recorded: AtomicBool::new(false),
            modules: Mutex::new(Modules::new()),
            time: TimeBase::new(),
            ticks: crate::clock::TickMs::default(),
            caller: Mutex::new(Arc::new(NoGuest)),
            peb: Mutex::new(0),
            me: OnceLock::new(),
            threads: ThreadTable::default(),
            loader: LoaderLock::default(),
            end: ProcessEnd::default(),
            thread_start: AtomicU64::new(0),
            exception_dispatcher: AtomicU64::new(0),
            context_restore: AtomicU64::new(0),
            init_routine: AtomicU64::new(0),
            tls_routine: AtomicU64::new(0),
            notification: AtomicU64::new(0),
            module_context: AtomicU64::new(0),
            raw_syscall_entry: AtomicU64::new(0),
            wow64: AtomicBool::new(false),
            wow64_process: OnceLock::new(),
            default_stack: AtomicU64::new(0),
            default_commit: AtomicU64::new(0),
            clock: Mutex::new(None),
            platform: OnceLock::new(),
            windows: Arc::new(Mutex::new(nt_layer::windows::Desktop::default())),
            gdi: Arc::new(Mutex::new(gdi::objects::Gdi::new())),
            fonts: Arc::new(Mutex::new(text::Engine::default())),
            pictures: Arc::default(),
            frames: Arc::default(),
            wsi: Arc::default(),
            ui_engine: OnceLock::new(),
            inbox: OnceLock::new(),
            io: None,
            launch: OnceLock::new(),
            app_declared: OnceLock::new(),
            app: OnceLock::new(),
            app_sent: std::sync::atomic::AtomicBool::new(false),
            app_logged: std::sync::atomic::AtomicBool::new(false),
            icon_protocol: std::sync::atomic::AtomicU8::new(0),
            gamepads: Arc::default(),
            gamepad_start: OnceLock::new(),
            dinput_watch: AtomicBool::new(false),
            id: NEXT_RUNTIME_ID.fetch_add(1, Ordering::Relaxed),
            clipboard_deferred: AtomicBool::new(false),
            frames_seen: AtomicU64::new(0),
            display_known: AtomicBool::new(false),
            audio: OnceLock::new(),
            audio_start: OnceLock::new(),
            misses: OnceLock::new(),
            extensions: OnceLock::new(),
            debug: crate::debug::Debugged::default(),
        }
    }

    /// A runtime that can start threads: shared, and knowing itself.
    pub fn new_shared(
        vm: Arc<Mutex<Vm<H>>>,
        gw: Arc<dyn NtGateway>,
        mem: Arc<dyn GuestMemory>,
        ctx: CallCtx,
    ) -> Arc<Self> {
        let rt = Arc::new(Self::new(vm, gw, mem, ctx));
        let _ = rt.me.set(Arc::downgrade(&rt));
        rt
    }

    /// Production in-process ownership: one gateway and exactly its memory
    /// adapter, shared by runtime, loader clients and NT dispatch (D93).
    pub fn new_in_process(vm: Arc<Mutex<Vm<H>>>, gateway: Arc<InProcessGateway>, ctx: CallCtx) -> Arc<Self> {
        let mut rt = Self::new(vm, gateway.clone(), gateway.memory(), ctx);
        // The reactor's ring and thread start only at the first asynchronous
        // request (D257); without its eventfd, those requests run on the
        // blocking executor, as before Task 10.
        if let Ok(reactor) = crate::io::Reactor::for_gateway(&gateway) {
            let executor = reactor.executor();
            // D262's diagnostic hold keeps every data request pending: a
            // cached read must not complete before the reactor sees it (D392).
            let holds = reactor.holds();
            gateway.with_nt_layer(|nt| {
                nt.set_executor(executor);
                if holds {
                    nt.set_try_cached_reads(false);
                }
            });
            rt.io = Some(reactor);
        }
        // Windows get their HWNDs from the prefix region's table (D538).
        if let Some(region) = gateway.with_nt_layer(|nt| nt.region()) {
            rt.windows.lock().unwrap_or_else(|p| p.into_inner()).windows.region = Some(region);
        }
        // A process attached to a terminal console (D652 item 4): its
        // watcher keeps waits and the record's size current, and SIGWINCH
        // wakes it.
        if let Some(c) = gateway.with_nt_layer(|nt| nt.start_console_watcher()) {
            let _ = sys::signals::watch_window_size(c.watch_fd());
            // SIGINT and SIGHUP become control events (D654 item 3); a
            // process without a console keeps their default actions.
            let _ = sys::signals::watch_control(c.watch_fd());
            rt.console = Mutex::new(Some(c));
        }
        rt.in_process = Some(gateway);
        let rt = Arc::new(rt);
        let _ = rt.me.set(Arc::downgrade(&rt));
        // What `ThreadZeroTlsCell` writes through (D1216).
        if let Some(g) = &rt.in_process {
            g.with_nt_layer(|nt| nt.set_tls_cells(Arc::new(TlsCells(Arc::downgrade(&rt)))));
        }
        // Its control events' watcher (D654 item 4).
        rt.start_ctrl_watcher();
        rt
    }

    /// Catch panics in host setup/teardown as well as those inside the gate.
    /// Do not call a gateway here: another thread may hold its lock forever.
    pub(crate) fn host_thread(&self, run: impl FnOnce()) {
        if std::panic::catch_unwind(std::panic::AssertUnwindSafe(run)).is_err() {
            let code = sys::terminal::select(sys::terminal::Kind::Panic, NtStatus::INTERNAL_ERROR.to_raw());
            self.leave_console();
            self.end.set(Ok(code));
            self.stop_platform();
        }
    }

    /// Give the NT layer the fast-sync arena (D421). Without an in-process
    /// gateway (unit tests) there is nothing to attach it to.
    pub fn attach_fast_sync(&self, arena: Arc<nt_layer::fastsync::Arena>) -> Result<(), NtStatus> {
        match &self.in_process {
            Some(gateway) => gateway.with_nt_layer(|nt| nt.attach_fast_sync(arena)),
            None => Ok(()),
        }
    }

    /// Keep the `KUSER_SHARED_DATA` clock running for the process.
    pub fn set_clock(&self, c: Clock) {
        self.ticks.set(c.page());
        *lock(&self.clock) = Some(c);
    }

    /// Set or clear one of minwine's flags in `KUSER_SHARED_DATA`.
    pub(crate) fn set_kuser_flag(&self, flag: u32, on: bool) {
        const AT: usize = offset_of!(nt_types::abi::KuserSharedDataPage, minwine_flags);
        // The clock's lock is the flags' too.
        if let Some(page) = lock(&self.clock).as_ref().map(Clock::page) {
            let flags = page.load_u32(AT).unwrap_or(0);
            let _ = page.store_u32(AT, if on { flags | flag } else { flags & !flag });
        }
    }

    /// The message clock: GetTickCount's milliseconds (D427).
    pub(crate) fn ticks(&self) -> crate::clock::TickMs {
        self.ticks.clone()
    }

    /// The message clock's milliseconds now, read without taking a
    /// reference to either clock (D600).
    pub(crate) fn tick_ms(&self) -> u64 {
        self.ticks.now(&self.time)
    }

    /// The calling thread's gateway and identity: its own, or the
    /// runtime's (the main thread before it runs, unit tests).
    pub(crate) fn gateway(&self) -> (Arc<dyn NtGateway>, CallCtx) {
        match threads::current() {
            Some(c) => (c.gw.clone(), c.ctx),
            None => (self.gw.clone(), self.ctx),
        }
    }

    /// The main thread's gateway and identity.
    pub(crate) fn main_gateway(&self) -> Arc<dyn NtGateway> {
        self.gw.clone()
    }

    pub(crate) fn main_ctx(&self) -> CallCtx {
        self.ctx
    }

    /// End the calling thread from host code, after its start routine
    /// returned outside `RtlUserThreadStart`; the process's exit code if
    /// that ends the process.
    pub(crate) fn exit_thread_from_host(&self, code: u32) -> Option<u32> {
        match self.exit_thread(code) {
            GateResult::Exit(code) => Some(code),
            _ => None,
        }
    }

    /// The calling thread's guest id.
    pub(crate) fn tid(&self) -> u32 {
        threads::current_tid().unwrap_or(self.ctx.tid)
    }

    /// Wait until a thread has ended the process; its exit code.
    pub fn wait_for_end(&self) -> Result<u32, RunError> {
        self.end.wait()
    }

    /// The process ends with `code`, from the calling thread: the broker
    /// records it (unless it has) and `run` returns.
    pub(crate) fn process_exit(&self, code: u32) {
        let c = self.finish(code);
        self.leave_console();
        self.end.set(Ok(c));
        self.stop_platform();
    }

    /// The process could not be run.
    pub(crate) fn process_failed(&self, e: RunError) {
        self.leave_console();
        self.end.set(Err(e));
        self.stop_platform();
    }

    /// Leave the console: the last process restores the terminal's state
    /// (D652 item 1). Takes no gateway lock.
    fn leave_console(&self) {
        if let Some(c) = lock(&self.console).as_ref() {
            c.detach();
        }
        // The pseudoconsoles it holds close with it (D655 item 4).
        nt_layer::console::pseudo::close_all_at_exit();
        // The settings the serial ports had (D1305). They are the process's:
        // a unit test's process has other runtimes, whose ports stay open.
        if !cfg!(test) {
            sys::serial::restore_all();
        }
    }

    /// The process's console changed (`FreeConsole`, `AllocConsole`,
    /// `AttachConsole`, D655 item 3): the old console's watchers end with
    /// its detach; a new one gets its watcher, `SIGWINCH`'s and the control
    /// signals' eventfd, and its control watcher (D654 item 4).
    pub(crate) fn console_changed(&self) {
        let Some(gateway) = self.in_process.clone() else { return };
        let new = gateway.with_nt_layer(|nt| nt.start_console_watcher());
        let mut cur = lock(&self.console);
        let same = match (&*cur, &new) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        };
        if same {
            return;
        }
        *cur = new.clone();
        drop(cur);
        if let Some(c) = new {
            let _ = sys::signals::watch_window_size(c.watch_fd());
            let _ = sys::signals::watch_control(c.watch_fd());
            if let Some(rt) = self.me.get().and_then(Weak::upgrade) {
                rt.start_ctrl_watcher();
            }
        }
    }

    fn stop_platform(&self) {
        // The pads' motors stop before the platform does (D454).
        self.stop_gamepads();
        // DirectInput's devices are unacquired (D463).
        self.end_dinput();
        // Every audio stream's relay ends and the stream closes before SDL's
        // audio quits (D469).
        self.stop_audio();
        if let Some(client) = self.platform.get() {
            client.stop();
        }
    }

    fn lock_vm(&self) -> MutexGuard<'_, Vm<H>> {
        lock(&self.vm)
    }

    /// Run `f` on the VA manager.
    pub fn with_vm<R>(&self, f: impl FnOnce(&mut Vm<H>) -> R) -> R {
        f(&mut self.lock_vm())
    }

    /// Run `f` on the module table.
    pub(crate) fn with_modules<R>(&self, f: impl FnOnce(&mut Modules, &mut Env<'_, H>) -> R) -> R {
        let mut m = lock(&self.modules);
        f(&mut m, &mut Env { rt: self })
    }

    /// The process's time base.
    pub fn time(&self) -> TimeBase {
        self.time.clone()
    }

    /// How guest code is called from now on.
    pub fn set_caller(&self, caller: Arc<dyn GuestCaller>) {
        *lock(&self.caller) = caller;
    }

    pub(crate) fn call_guest(&self, entry: u64, frame: &Win64CallFrame) -> Result<GuestReturn, RunError> {
        let caller = match threads::current() {
            Some(c) => c.caller.clone(),
            None => lock(&self.caller).clone(),
        };
        caller.call(entry, frame)
    }

    /// Run `f` with a broker client whose scratch region is a fresh
    /// read-write reservation, released afterwards. The VA manager is not
    /// locked while `f` runs: a call may block or reenter the runtime. Direct
    /// guest copies themselves do not acquire it (D92).
    pub(crate) fn with_client<R>(&self, f: impl FnOnce(&Client<'_>) -> Result<R, NtStatus>) -> Result<R, NtStatus> {
        let scratch = self
            .with_vm(|vm| {
                let b = vm.reserve(None, SCRATCH_SIZE, MemType::Private, Protect::ReadWrite)?;
                vm.commit(b, SCRATCH_SIZE, Protect::ReadWrite).map(|()| b)
            })
            .map_err(|_| NtStatus::NO_MEMORY)?;
        let (gw, ctx) = self.gateway();
        let client = Client { gw: gw.as_ref(), mem: &*self.mem, ctx, scratch };
        let r = f(&client);
        let _ = self.with_vm(|vm| vm.release(scratch));
        r
    }

    /// A broker call on the calling thread's gateway; notes an exit the
    /// broker recorded. While it waits for the reply, the thread counts as
    /// parked (D75).
    pub(crate) fn gw_call(&self, call: &RawCall) -> Completion {
        let cur = threads::current();
        let c = match &cur {
            Some(cur) => {
                cur.info.park.set_in_broker(true);
                // Any call may wait with a deadline (D391).
                sys::thread::apply_timer_slack();
                let c = cur.gw.call(cur.ctx, call);
                cur.info.park.set_in_broker(false);
                c
            }
            None => self.gw.call(self.ctx, call),
        };
        match c {
            Completion::ExitProcess(_) => self.exit_recorded.store(true, Ordering::Release),
            Completion::ExitThread(code) => self.debug_thread_ended(self.tid(), code),
            _ => {}
        }
        c
    }

    /// A diagnostic line through `MinwineLog`, which the broker prints as
    /// `minwine[guest]: ...` (D66). Best effort: without guest memory for
    /// the message, it is dropped.
    pub fn log(&self, msg: &str) {
        let _ = self.with_client(|c| c.log(msg));
    }

    /// A failed procedure lookup for the lookup-miss log (D745); nothing
    /// when `MINWINE_LOOKUP_MISSES` is unset. A log that cannot be opened
    /// is reported once.
    pub(crate) fn lookup_miss(&self, what: &str) {
        let log = self.misses.get_or_init(|| match crate::misses::MissLog::from_env() {
            crate::misses::Opened::On(l) => Some(l),
            crate::misses::Opened::Off => None,
            crate::misses::Opened::Failed(m) => {
                self.log(&m);
                None
            }
        });
        if let Some(l) = log {
            l.note(what);
        }
    }

    /// Register the PEB in the NT layer through the host setup API.
    pub fn process_started(&self, peb_addr: u64) -> Result<(), NtStatus> {
        if let Some(gateway) = &self.in_process {
            return gateway.with_nt_layer(|nt| nt.register_process(peb_addr));
        }
        Err(NtStatus::NOT_SUPPORTED)
    }

    /// The main image's path as the guest sees it (D543), for
    /// `QueryFullProcessImageNameW` here and in other processes, what the
    /// image says of itself and the command line (D1645).
    pub fn image_started(&self, path: &str, image: nt_types::abi::SectionImageInformation, command_line: &str) {
        if let Some(gateway) = &self.in_process {
            gateway.with_nt_layer(|nt| {
                nt.set_image_path(path);
                nt.set_image_information(image, command_line);
            });
        }
    }

    /// Typed thread start. The suspended start gate never holds the NT lock.
    pub(crate) fn thread_started(&self, teb: u64) -> Completion {
        let Some(gateway) = &self.in_process else {
            return Completion::Return(NtStatus::NOT_SUPPORTED);
        };
        let cur = threads::current();
        if let Some(cur) = &cur {
            cur.info.park.set_in_broker(true);
        }
        let ctx = cur.as_ref().map_or(self.ctx, |cur| cur.ctx);
        let c = gateway.start_thread(ctx, teb);
        if let Some(cur) = &cur {
            cur.info.park.set_in_broker(false);
        }
        c
    }

    /// The NT layer recorded the process's exit without a gateway call.
    pub(crate) fn note_exit_recorded(&self) {
        self.exit_recorded.store(true, Ordering::Release);
    }

    /// The process ends with `code`. Every orderly exit goes through the
    /// broker (D66): unless the broker recorded the exit already, it gets
    /// `NtTerminateProcess(-1, code)` now. Returns the exit code the broker
    /// recorded.
    pub fn finish(&self, code: u32) -> u32 {
        if self.exit_recorded.load(Ordering::Acquire) {
            return code;
        }
        match self.gw_call(&RawCall::new(Sysno::NtTerminateProcess, &[Handle::CURRENT_PROCESS.0, code as u64])) {
            Completion::ExitProcess(c) => c,
            _ => code,
        }
    }

    /// Read a whole file that is not an image through the broker
    /// ([`Client::read_file`]).
    pub fn read_file(&self, nt_path: &str) -> Result<Vec<u8>, NtStatus> {
        self.with_client(|c| c.read_file(nt_path))
    }

    /// Read an image file whole through the NT layer
    /// ([`Client::read_image`], D831).
    pub(crate) fn read_image(&self, nt_path: &str) -> Result<Vec<u8>, NtStatus> {
        self.with_client(|c| c.with_file(nt_path, |h| c.read_image(h)))
    }

    /// Open an image file for the loader through the NT layer, with an
    /// ordinary open (its path, sharing and statuses), and take the file
    /// itself: the loader reads what it needs of it, or maps it (D1064).
    pub(crate) fn open_image(&self, nt_path: &str) -> Result<ImageFile, NtStatus> {
        use nt_layer::{Object, sections::LoaderFile};
        self.with_client(|c| {
            c.with_file(nt_path, |h| {
                let object = self.in_process.as_ref().map(|gw| {
                    gw.with_nt_layer(|nt| match &nt.handles().get(h)?.object {
                        Object::File(f) => Ok::<_, NtStatus>(Some(f.clone())),
                        _ => Ok(None),
                    })
                });
                match object.transpose()?.flatten() {
                    Some(f) => LoaderFile::of(&f).map(ImageFile::File),
                    // Not a file of the drives, or a gateway without a typed
                    // side: its bytes, as any program reads them.
                    None => c.read_image(h).map(ImageFile::Bytes),
                }
            })
        })
    }

    /// Open a directory through the broker; the handle stays open.
    pub fn open_directory(&self, dos_path: &str) -> Result<Handle, NtStatus> {
        self.with_client(|c| {
            c.open(&format!(r"\??\{dos_path}"), access::FILE_TRAVERSE, nt_types::file::options::FILE_DIRECTORY_FILE)
        })
    }

    /// Load ntdll, then the exe from `bytes` with its imports, in the range
    /// it asks for (D1135). Returns the exe's image and base.
    pub fn load_process_modules(&self, image_path: &str, bytes: &[u8]) -> Result<(Image, u64), RunError> {
        self.with_modules(|m, env| {
            m.set_application_path(image_path)?;
            m.hold_exe_range(env, bytes)?;
            m.load_dll(env, "ntdll.dll", "")?;
            m.move_ldr_data(env)?;
            // Windows' process start loads kernel32 (and with it kernelbase)
            // before the exe's imports, so they follow ntdll in the loader
            // lists whatever the exe imports (D952). A System32 without
            // kernel32 (a test's minimal ntdll) is no error here: an exe
            // that imports it still fails at its own import.
            match m.load_dll(env, "kernel32.dll", "") {
                Err(RunError::Load(loader::LoadError::DllNotFound(_))) => {}
                r => {
                    r?;
                }
            }
            m.load_exe(env, image_path, bytes)
        })
    }

    /// ntdll's base and entry point.
    pub fn ntdll_entry(&self) -> Option<(u64, u64)> {
        let m = lock(&self.modules);
        let ntdll = m.get("ntdll.dll")?;
        Some((ntdll.base, ntdll.entry?))
    }

    /// The PEB is built: point `PEB.Ldr` at the loader data.
    pub fn set_peb(&self, peb_addr: u64) -> Result<(), RunError> {
        *lock(&self.peb) = peb_addr;
        self.loader.attach(self.mem.clone(), peb_addr + offset_of!(Peb, loader_lock) as u64);
        let ldr = lock(&self.modules).ldr_data().unwrap_or(0);
        self.with_vm(|vm| vm.write(peb_addr + offset_of!(Peb, ldr) as u64, &ldr.to_le_bytes()))
            .map_err(|err| RunError::Vm { what: "PEB", err })
    }

    /// A WoW64 process's PEB32 is built: point its `Ldr` at the loader
    /// data, which is in the i686 layout there (D1132), and tell the NT layer
    /// where it is (D1152).
    pub fn set_peb32(&self, peb32: u32) -> Result<(), RunError> {
        let ldr = lock(&self.modules).ldr_data().unwrap_or(0) as u32;
        let at = u64::from(peb32) + Peb::x86_offset("ldr") as u64;
        if let Some(gateway) = &self.in_process {
            gateway.with_nt_layer(|nt| nt.set_wow64_peb(peb32));
        }
        self.with_vm(|vm| vm.write(at, &ldr.to_le_bytes())).map_err(|err| RunError::Vm { what: "PEB32", err })
    }

    /// The main thread's TEB is built: lay out its static TLS.
    pub fn set_main_teb(&self, teb: u64) -> Result<(), RunError> {
        self.with_modules(|m, env| m.set_main_teb(env, teb))
    }

    /// The address of ntdll's export `name`.
    pub(crate) fn ntdll_export(&self, name: &str) -> Option<u64> {
        let (ntdll, symbol) = (self.ntdll_entry()?.0, Symbol::Name(name.into()));
        self.with_modules(|m, env| m.procedure(env, ntdll, &symbol)).ok().map(|(addr, _)| addr)
    }

    /// Where threads start: `ntdll!RtlUserThreadStart`, if ntdll exports
    /// it (D75). Also notes the exe's default stack reserve and commit
    /// (D805), and where
    /// guest faults resume: `ntdll!KiUserExceptionDispatcher` (D76), and
    /// what `DLL_THREAD_ATTACH` is called through:
    /// `ntdll!minwine_call_init_routine` (D687), and where a raw `syscall`
    /// resumes: `ntdll!minwine_raw_syscall` (D953), and what a TLS callback
    /// with `DLL_THREAD_ATTACH` is called through:
    /// `ntdll!minwine_call_tls_callback` (D981), and what is told of a DLL
    /// loaded or unloaded: `ntdll!minwine_dll_notification` (D1277), and what
    /// puts a DLL's own context on the stack: `ntdll!minwine_module_context`
    /// (D1625), and what every call from here into guest code goes through:
    /// `ntdll!minwine_call_from_host` (D1642).
    pub fn set_thread_start(&self, stack_reserve: u64, stack_commit: u64) -> Option<u64> {
        self.default_stack.store(stack_reserve, Ordering::Relaxed);
        self.default_commit.store(stack_commit, Ordering::Relaxed);
        let export = |name: &str| self.ntdll_export(name);
        if let Some(addr) = export("KiUserExceptionDispatcher") {
            self.exception_dispatcher.store(addr, Ordering::Relaxed);
        }
        if let Some(addr) = export("minwine_dll_notification") {
            self.notification.store(addr, Ordering::Relaxed);
        }
        if let Some(addr) = export("minwine_module_context") {
            self.module_context.store(addr, Ordering::Relaxed);
        }
        // In a WoW64 process that is the 32-bit ntdll's dispatcher, which
        // takes the x86 frame (D1131), and the 32-bit RtlUserThreadStart,
        // stdcall (start, parameter). Its other routines take 32-bit frames
        // and contexts the host does not build yet (D1130).
        if self.is_wow64() {
            let addr = export("RtlUserThreadStart")?;
            self.thread_start.store(addr, Ordering::Relaxed);
            return Some(addr);
        }
        if let Some(addr) = export("minwine_call_from_host") {
            sys::entry::set_guest_caller(addr);
        }
        if let Some(addr) = export("RtlRestoreContext") {
            self.context_restore.store(addr, Ordering::Relaxed);
        }
        if let Some(addr) = export("minwine_call_init_routine") {
            self.init_routine.store(addr, Ordering::Relaxed);
        }
        if let Some(addr) = export("minwine_call_tls_callback") {
            self.tls_routine.store(addr, Ordering::Relaxed);
        }
        if let Some(addr) = export("minwine_raw_syscall")
            && !std::env::var(RAW_SYSCALLS_VAR).is_ok_and(|v| matches!(v.as_str(), "0" | "off"))
        {
            self.raw_syscall_entry.store(addr, Ordering::Relaxed);
        }
        let addr = export("RtlUserThreadStart")?;
        self.thread_start.store(addr, Ordering::Relaxed);
        Some(addr)
    }

    /// Deliver the calling thread's guest faults to the guest (D76), if
    /// ntdll exports `KiUserExceptionDispatcher`; `deallocation_stack` is
    /// the base of its stack, the guard page. Without it, faults stay fatal.
    /// Its raw `syscall` instructions resume in ntdll (D953) when ntdll has
    /// `minwine_raw_syscall` and the host can dispatch them; otherwise they
    /// go to Linux, and the first thread that could not logs why.
    pub(crate) fn arm_faults(
        &self,
        deallocation_stack: u64,
    ) -> (Option<sys::signals::Armed>, Option<sys::signals::RawSyscalls>) {
        // A fatal fault in guest code reports the guest's stack (D843).
        crate::crash::install();
        let dispatcher = self.exception_dispatcher.load(Ordering::Relaxed);
        let armed = (dispatcher != 0)
            .then(|| sys::signals::arm(dispatcher, deallocation_stack, deallocation_stack + PAGE_SIZE));
        let entry = self.raw_syscall_entry.load(Ordering::Relaxed);
        let raw = if entry == 0 {
            None
        } else {
            match sys::signals::dispatch_raw_syscalls(entry) {
                Ok(r) => Some(r),
                Err(e) => {
                    static LOGGED: std::sync::Once = std::sync::Once::new();
                    LOGGED.call_once(|| {
                        self.log(&format!(
                            "raw syscall instructions go to Linux: Syscall User Dispatch is unavailable ({e}); \
                             it needs Linux 5.11 (D953)"
                        ))
                    });
                    None
                }
            }
        };
        (armed, raw)
    }

    /// Process start, after ntdll's own initialization: initialize every
    /// DLL in dependency order, then run the exe's TLS callbacks. Returns
    /// the exit code if the process must end instead of entering the exe.
    pub fn start_process(&self, exe: &str) -> Result<Option<u32>, RunError> {
        let _loader = self.loader.guard(self.tid());
        self.with_modules(|m, env| {
            m.begin_init(env, "ntdll.dll");
            m.end_init(env, "ntdll.dll");
        });
        let steps = lock(&self.modules).init_steps(exe);
        let peb_addr = *lock(&self.peb);
        let r = self.run_init(steps, peb_addr);
        lock(&self.modules).end_process_start();
        match r {
            Ok(()) => Ok(None),
            Err(InitError::Exit(code)) => Ok(Some(code)),
            Err(InitError::Failed(name)) => {
                self.log(&format!("{name}: DllMain failed during process initialization"));
                Ok(Some(NtStatus::DLL_INIT_FAILED.to_raw()))
            }
            Err(InitError::ThreadExit(_)) => {
                Err(RunError::Host { what: "initializing the process", err: "a DllMain ended the main thread".into() })
            }
            Err(InitError::Host(e)) => Err(e),
        }
    }

    /// The exe's entry point returned: detach every DLL. Returns a new exit
    /// code if a callback exited the process.
    pub fn end_process(&self) -> Result<Option<u32>, RunError> {
        let _loader = self.loader.guard(self.tid());
        let steps = self.with_modules(|m, env| m.shutdown_steps(env));
        let peb_addr = *lock(&self.peb);
        match self.run_detach(steps, peb_addr) {
            Ok(()) | Err(InitError::Failed(_)) | Err(InitError::ThreadExit(_)) => Ok(None),
            Err(InitError::Exit(code)) => Ok(Some(code)),
            Err(InitError::Host(e)) => Err(e),
        }
    }

    pub(crate) fn call_step(&self, entry: u64, args: [u64; 3]) -> Result<u32, InitError> {
        self.call_frame(entry, &args.into())
    }

    fn call_frame(&self, entry: u64, frame: &Win64CallFrame) -> Result<u32, InitError> {
        match self.call_guest(entry, frame).map_err(InitError::Host)? {
            GuestReturn::Returned(v) => Ok(IntegerReturn(v).u32()),
            GuestReturn::Exited(code) => Err(InitError::Exit(code)),
            GuestReturn::ThreadExited(code) => Err(InitError::ThreadExit(code)),
        }
    }

    /// A module's `DllMain(DLL_THREAD_ATTACH)`, `entry(args)`: through
    /// `ntdll!minwine_call_init_routine` when ntdll exports it (D687),
    /// otherwise directly.
    pub(crate) fn call_thread_attach(&self, entry: u64, args: [u64; 3]) -> Result<u32, InitError> {
        let (at, frame) = init_call(self.init_routine.load(Ordering::Relaxed), entry, args);
        self.call_frame(at, &frame)
    }

    /// Initialize modules: for each, its TLS callbacks (with a NULL
    /// reserved argument, as on Windows), then its `DllMain` with
    /// `DLL_PROCESS_ATTACH`. A `DllMain` that returns FALSE gets
    /// `DLL_PROCESS_DETACH` at once, as Windows documents, and stops the
    /// initialization.
    pub(crate) fn run_init(&self, steps: Vec<InitStep>, reserved: u64) -> Result<(), InitError> {
        for s in steps {
            self.with_modules(|m, env| m.begin_init(env, &s.name));
            let attached = self.in_its_context(s.base, || {
                self.call_tls_callbacks(&s, DLL_PROCESS_ATTACH)?;
                if let Some(entry) = s.entry
                    && self.call_step(entry, [s.base, DLL_PROCESS_ATTACH, reserved])? == 0
                {
                    self.call_step(entry, [s.base, DLL_PROCESS_DETACH, reserved])?;
                    return Ok(false);
                }
                Ok(true)
            })?;
            if !attached {
                return Err(InitError::Failed(s.name));
            }
            self.with_modules(|m, env| m.end_init(env, &s.name));
        }
        Ok(())
    }

    /// `f`, which calls the entry points of the module at `base`, with the
    /// context of the manifest the module was loaded with active, if that is
    /// a DLL's own (D1625). A call that ends the thread takes its activations
    /// along.
    fn in_its_context<R>(&self, base: u64, f: impl FnOnce() -> Result<R, InitError>) -> Result<R, InitError> {
        const ENTER: u64 = 1;
        const LEAVE: u64 = 0;
        let via = self.module_context.load(Ordering::Relaxed);
        let context = self.with_modules(|m, _| m.entry_context(base)).filter(|_| via != 0);
        let Some(at) = context else { return f() };
        self.call_step(via, [at, ENTER, 0])?;
        let r = f()?;
        self.call_step(via, [at, LEAVE, 0])?;
        Ok(r)
    }

    /// Tell the process's DLL notification functions of the modules at
    /// `bases` (D1277), if ntdll has the export for it.
    fn notify(&self, bases: impl IntoIterator<Item = u64>, reason: u64) -> Result<(), InitError> {
        let entry = self.notification.load(Ordering::Relaxed);
        if entry != 0 {
            for base in bases {
                self.call_step(entry, [base, reason, 0])?;
            }
        }
        Ok(())
    }

    /// [`Runtime::run_init`] for modules a call of the program loaded: they
    /// are all there, bound, when the first notice of them goes out.
    fn run_dynamic_init(&self, steps: Vec<InitStep>) -> Result<(), InitError> {
        self.debug_modules();
        self.notify(steps.iter().map(|s| s.base), DLL_NOTIFICATION_LOADED)?;
        self.run_init(steps, 0)
    }

    /// Detach modules: their TLS callbacks, then `DllMain` with
    /// `DLL_PROCESS_DETACH`. One whose detach began before is passed over
    /// (D1078).
    pub(crate) fn run_detach(&self, steps: Vec<InitStep>, reserved: u64) -> Result<(), InitError> {
        for s in steps {
            if !self.with_modules(|m, _| m.begin_detach(s.base)) {
                continue;
            }
            self.in_its_context(s.base, || {
                self.call_tls_callbacks(&s, DLL_PROCESS_DETACH)?;
                if let Some(entry) = s.entry {
                    self.call_step(entry, [s.base, DLL_PROCESS_DETACH, reserved])?;
                }
                Ok(())
            })?;
        }
        Ok(())
    }

    /// A module's TLS callbacks with `reason` (and a NULL reserved
    /// argument), as Windows' loader calls them (D968): the array is read
    /// from the process's memory entry by entry, each just before its call,
    /// so an array in the IAT holds the bound imports and an entry an
    /// earlier callback wrote is called too. The walk ends at a NULL entry,
    /// at an unreadable one, or after [`pe::MAX_TLS_CALLBACKS`] calls.
    /// With `DLL_THREAD_ATTACH` each goes through
    /// `ntdll!minwine_call_tls_callback` when ntdll exports it: an exception
    /// the callback does not handle ends that callback, and the walk goes
    /// on (D981).
    pub(crate) fn call_tls_callbacks(&self, s: &InitStep, reason: u64) -> Result<(), InitError> {
        let Some(array) = s.callbacks else { return Ok(()) };
        let via = if reason == DLL_THREAD_ATTACH { self.tls_routine.load(Ordering::Relaxed) } else { 0 };
        // A 32-bit image's array holds 4-byte pointers (D1126).
        let width = if self.is_wow64() { 4 } else { 8 };
        let entry_at = |at: u64| {
            let mut b = [0u8; 8];
            self.mem.read(at, &mut b[..width as usize]).ok().map(|()| u64::from_le_bytes(b))
        };
        for i in 0..u64::from(pe::MAX_TLS_CALLBACKS) {
            let Some(cb) = array.checked_add(width * i).and_then(entry_at) else {
                self.log(&format!(
                    "{}: TLS callback array entry {i} at {array:#x} is unreadable; the walk ends",
                    s.name
                ));
                return Ok(());
            };
            if cb == 0 {
                return Ok(());
            }
            let (at, frame) = init_call(via, cb, [s.base, reason, 0]);
            self.call_frame(at, &frame)?;
        }
        self.log(&format!("{}: more than {} TLS callbacks; the walk ends", s.name, pe::MAX_TLS_CALLBACKS));
        Ok(())
    }

    /// The process's exe is i386 (D1125): set before any guest code runs.
    pub fn set_wow64(&self) {
        self.wow64.store(true, Ordering::Relaxed);
        lock(&self.modules).set_wow64();
        lock(&self.windows).set_wow64();
    }

    pub(crate) fn is_wow64(&self) -> bool {
        self.wow64.load(Ordering::Relaxed)
    }

    /// The WoW64 process is built: its PEB32 and limit, for the thunks.
    pub fn set_wow64_process(&self, w: Wow64Process) {
        let _ = self.wow64_process.set(w);
    }

    /// Is a WoW64 thread's file system redirection on? The flag of
    /// Wow64DisableWow64FsRedirection, `TlsSlots[WOW64_TLS_FILESYSREDIR]` of
    /// the TEB64 at `teb`, is nonzero while it is off (D1128).
    pub(crate) fn fs_redirect(&self, teb: u64) -> bool {
        const WOW64_TLS_FILESYSREDIR: u64 = 8;
        let at = teb + std::mem::offset_of!(nt_types::abi::Teb, tls_slots) as u64 + WOW64_TLS_FILESYSREDIR * 8;
        let mut slot = [0u8; 8];
        self.mem.read(at, &mut slot).is_ok() && slot == [0; 8]
    }

    /// A call from 32-bit code (D1125 option 2, D1130, D1132): translated by
    /// `nt_abi::wow64` into the thread's thunk area, handled as a 64-bit
    /// call, its outputs converted back.
    fn dispatch32(&self, nr: Sysno, call: &RawCall) -> GateResult {
        use loader::process::x86 as lp32;
        let w = self.wow64_process.get().copied().unwrap_or_default();
        let teb = threads::current().map_or(0, |c| c.info.teb);
        let ctx = nt_abi::wow64::Ctx {
            scratch: teb + u64::from(lp32::THUNK_OFFSET),
            scratch_len: u64::from(lp32::THUNK_SIZE),
            peb64: w.peb64,
            peb32: w.peb32,
            teb32_delta: u64::from(lp32::TEB32_OFFSET),
            user_max: w.user_max,
            fs_redirect: self.fs_redirect(teb),
        };
        let t = match nt_abi::wow64::translate(nr, call, &ctx, &*self.mem) {
            Ok(t) => t,
            Err(s) => {
                if s == NtStatus::NOT_IMPLEMENTED {
                    self.log(&format!("{nr:?} from 32-bit code is not converted yet (D1132)"));
                }
                return status(s);
            }
        };
        let r = match t.answer {
            Some(s) => GateResult::Return(s.0),
            None => self.dispatch_nr(nr, &t.call),
        };
        match r {
            GateResult::Return(raw) if !t.fixups.is_empty() => {
                let s = NtStatus(raw);
                status(nt_abi::wow64::finish(&t.fixups, s, &ctx, &*self.mem))
            }
            r => r,
        }
    }

    /// Handle the call whose `RawCall` is at guest address `call`.
    pub fn dispatch(&self, call: u64) -> GateResult {
        let mut raw = [0u8; RawCall::SIZE];
        // The header and the first arguments in one copy below 128 bytes,
        // where a short copy costs a quarter of a full record's (D312); the
        // last slots only for a call that has that many arguments.
        const HEAD: usize = 120;
        if self.mem.read(call, &mut raw[..HEAD]).is_err() {
            return status(NtStatus::ACCESS_VIOLATION);
        }
        let argc = u32::read_from(&raw[offset_of!(RawCall, argc)..]).expect("in the header") as usize;
        let end = offset_of!(RawCall, args) + u64::SIZE * argc.min(nt_types::MAX_ARGS);
        if end > HEAD && self.mem.read(call + HEAD as u64, &mut raw[HEAD..]).is_err() {
            return status(NtStatus::ACCESS_VIOLATION);
        }
        // Copied once; nothing below reads the guest's record again.
        let call = RawCall::from_bytes(&raw);
        // The NT call trace (D999), when `MINWINE_TRACE_CALLS` names a file.
        if let Some(trace) = crate::call_trace::get() {
            return self.dispatch_call_traced(trace, &call);
        }
        let Some(nr) = Sysno::from_raw(call.nr) else {
            return status(NtStatus::NOT_IMPLEMENTED);
        };
        self.dispatch_wait_or_nr(nr, &call)
    }

    /// [`Runtime::dispatch`] of a copied record under the call trace (D999).
    fn dispatch_call_traced(&self, trace: &crate::call_trace::CallTrace, call: &RawCall) -> GateResult {
        let entry = trace.enter();
        let Some(nr) = Sysno::from_raw(call.nr) else {
            let r = status(NtStatus::NOT_IMPLEMENTED);
            trace.record(entry, call.nr, None, self.tid(), r);
            return r;
        };
        if nr == Sysno::MinwineLog {
            let mut text = vec![0u8; (call.args[1] as usize).min(1024)];
            if self.mem.read(call.args[0], &mut text).is_ok() {
                trace.log(entry.0, String::from_utf8_lossy(&text).trim_end());
            }
        }
        let class = crate::call_trace::class_slot(nr).map(|i| call.args[i] as u32);
        let r = self.dispatch_wait_or_nr(nr, call);
        trace.record(entry, call.nr, class, self.tid(), r);
        r
    }

    /// Handle `nr`, and name in the log, once, each information class that
    /// Windows answers and minwine does not (D1645).
    fn dispatch_wait_or_nr(&self, nr: Sysno, call: &RawCall) -> GateResult {
        use nt_types::classes::{Call, lacks};
        static NAMED: std::sync::Mutex<std::collections::BTreeSet<(Call, u32)>> =
            std::sync::Mutex::new(std::collections::BTreeSet::new());
        let r = self.dispatch_width(nr, call);
        if r == status(NtStatus::NOT_IMPLEMENTED)
            && let Some((query, i)) = Call::of(nr)
        {
            let class = call.args[i] as u32;
            if lacks(query, class, self.is_wow64())
                && NAMED.lock().unwrap_or_else(|p| p.into_inner()).insert((query, class))
            {
                self.log(&format!("{nr:?} class {class}: Windows answers it, minwine does not yet (D1645)"));
            }
        }
        r
    }

    /// Call `nr` as the program's width needs, through the wait trace when it
    /// is on, else directly.
    fn dispatch_width(&self, nr: Sysno, call: &RawCall) -> GateResult {
        if self.is_wow64() {
            return self.dispatch32(nr, call);
        }
        // The wait trace (D820), when `MINWINE_TRACE_WAITS` names a file.
        if let Some(trace) = crate::wait_trace::get()
            && let Some(kind) = crate::wait_trace::Kind::of(nr)
        {
            return self.dispatch_traced(trace, kind, nr, call);
        }
        self.dispatch_nr(nr, call)
    }

    /// Handle call `nr`, its record copied out.
    pub(crate) fn dispatch_nr(&self, nr: Sysno, call: &RawCall) -> GateResult {
        match nr.desc().class {
            Class::Broker => {
                // The APC routine of a read or write (D255) follows
                // NtQueueApcThread's rule (D250): it must lie in a loaded
                // image, which stays mapped from now on.
                if matches!(nr, Sysno::NtReadFile | Sysno::NtWriteFile)
                    && call.args[2] != 0
                    && let Err(s) = self.pin_routine(call.args[2])
                {
                    return status(s);
                }
                // A registry notification's APC routine too (D306).
                let notify_apc = match nr {
                    Sysno::NtNotifyChangeKey => call.args[2],
                    Sysno::NtNotifyChangeMultipleKeys => call.args[4],
                    _ => 0,
                };
                if notify_apc != 0
                    && let Err(s) = self.pin_routine(notify_apc)
                {
                    return status(s);
                }
                // kernelbase's CtrlRoutine (D654 item 4) stays mapped too.
                if nr == Sysno::MinwineConsole
                    && let Err(s) = self.pin_ctrl_routine(call)
                {
                    return status(s);
                }
                // The process ends: the Vulkan gate counts, when asked for.
                if nr == Sysno::NtTerminateProcess && call.args[0] == Handle::CURRENT_PROCESS.0 {
                    crate::vulkan::report_gate_counts(&|m: &str| self.log(m));
                }
                let c = self.gw_call(call);
                // The console changed (D655 item 3).
                if nr == Sysno::MinwineConsole
                    && matches!(
                        call.args[1] as u32,
                        nt_types::console::alloc_op::ALLOC
                            | nt_types::console::alloc_op::ATTACH
                            | nt_types::console::alloc_op::FREE
                    )
                    && c == Completion::Return(NtStatus::SUCCESS)
                {
                    self.console_changed();
                }
                if matches!(nr, Sysno::NtReadFile | Sysno::NtWriteFile)
                    && let Some(why) = self.io.as_ref().and_then(crate::io::Reactor::take_unreported_failure)
                {
                    // Once, on the thread whose request it refused (D257).
                    self.log(&why);
                }
                // A family member opened by id: its pidfd is watched like a
                // child's, so waits on it end when it does (D534).
                if matches!(nr, Sysno::NtOpenProcess | Sysno::NtWaitForDebugEvent)
                    && c == Completion::Return(NtStatus::SUCCESS)
                    && let Some(g) = self.in_process.clone()
                {
                    for m in g.with_nt_layer(|nt| nt.take_member_watches()) {
                        self.watch_child(m);
                    }
                }
                // SetThreadDescription: the host thread takes the name too,
                // for host tools (D827).
                if nr == Sysno::NtSetInformationThread
                    && call.args[1] as u32 == nt_types::sync::thread::NAME_INFORMATION
                    && c == Completion::Return(NtStatus::SUCCESS)
                {
                    self.name_host_thread(call.args[0], call.args[2]);
                }
                if nr == Sysno::NtTerminateProcess && call.args[0] == 0 && c == Completion::Return(NtStatus::SUCCESS) {
                    // The broker ended the other threads: park them (D72).
                    self.threads.park_others(self.tid());
                    self.debug_others_ended(call.args[1] as u32);
                }
                // Only an alertable wait is alerted: it returns
                // STATUS_USER_APC, and ntdll calls the APCs on this thread
                // before its stub returns (D245, D249).
                if c == Completion::Return(NtStatus::ALERTED)
                    && matches!(
                        nr,
                        Sysno::NtWaitForSingleObject
                            | Sysno::NtWaitForMultipleObjects
                            | Sysno::NtSignalAndWaitForSingleObject
                            | Sysno::NtRemoveIoCompletionEx
                            | Sysno::NtWaitForDebugEvent
                    )
                {
                    return self.alerted();
                }
                completion(c)
            }
            Class::Local => self.local(call),
        }
    }

    /// The guest thread behind `h` got the name at `info`: its host thread
    /// is named after it, as `ps` and `/proc` show (D827).
    fn name_host_thread(&self, h: u64, info: u64) {
        let Some(g) = self.in_process.as_ref() else { return };
        let (_, ctx) = self.gateway();
        let Some(tid) = g.with_nt_layer(|nt| nt.thread_id_of(&ctx, Handle(h))) else { return };
        if let Some(host) = self.threads.get(tid).map(|t| t.host_tid()).filter(|t| *t != 0) {
            sys::thread::set_host_name(host, &crate::wait_trace::thread_name(&*self.mem, info));
        }
    }

    fn local(&self, call: &RawCall) -> GateResult {
        let req = match nt_abi::local::decode(call, &*self.mem) {
            Ok(r) => r,
            Err(s) => return status(s),
        };
        let mem = &*self.mem;
        if let Some(r) = self.debugger_call(&req) {
            return r;
        }
        match req {
            LocalRequest::DebugReport { record, context, how } => self.debug_report(record, context, how),
            LocalRequest::Window(request) => self.window_request(request),
            LocalRequest::Platform(request) => self.platform_request(request),
            LocalRequest::Callback(request) => self.callback_request(request),
            LocalRequest::LoadDll { search_flags, dll_path, characteristics, name, handle_out } => {
                self.load_dll(search_flags, dll_path.as_deref(), characteristics, &name, handle_out)
            }
            LocalRequest::GetDllHandle { name, handle_out } => {
                let name = String::from_utf16(&name).map_err(|_| NtStatus::DLL_NOT_FOUND);
                reply(pointer_reply(name.and_then(|n| lock(&self.modules).dll_handle(&n)), handle_out), mem)
            }
            LocalRequest::GetProcedureAddress { module, name, ordinal, address_out } => {
                self.procedure(module, name, ordinal, address_out)
            }
            LocalRequest::UnloadDll { base } => self.unload_dll(base),
            LocalRequest::CreateThread(ct) => self.create_thread(ct),
            LocalRequest::ShutdownThread => self.shutdown_thread(),
            LocalRequest::Delay { alertable: true, interval } if self.in_process.is_some() => {
                self.alertable_delay(interval)
            }
            LocalRequest::QueueApc { thread, routine, arguments } => self.queue_apc(thread, routine, arguments),
            LocalRequest::QueueApcEx { thread, reserve, routine, arguments } => {
                self.queue_apc_ex(thread, reserve, routine, arguments)
            }
            LocalRequest::TestAlert => self.test_alert(),
            LocalRequest::NextUserApc { apc } => self.next_user_apc(apc),
            LocalRequest::UserApcFrame { action } => self.user_apc_frame(action),
            LocalRequest::SetTimer { timer, due, routine, context, resume, period, previous } => {
                self.set_timer(timer, due, routine, context, resume, period, previous)
            }
            LocalRequest::CancelTimer { timer, current } => self.cancel_timer(timer, current),
            // M9 Task 08 follow-up (D345).
            LocalRequest::QueryTimer { timer, buffer, return_length } => self.query_timer(timer, buffer, return_length),
            LocalRequest::SetTimerEx { timer, due, routine, context, wake, period, previous } => {
                self.set_timer(timer, due, routine, context, wake, period, previous)
            }
            LocalRequest::SetTimer2 { timer, due, period } => self.set_timer2(timer, due, period),
            LocalRequest::CancelTimer2 { timer } => self.cancel_timer2(timer),
            LocalRequest::SetTimerResolution { desired, set, current } => {
                self.set_timer_resolution(desired, set, current)
            }
            LocalRequest::Delay { alertable: _, interval } => {
                if interval == 0 {
                    std::thread::yield_now();
                } else {
                    let until = deadline(interval, self.time.system_time());
                    // A thread associated with a completion port stops
                    // counting as active while it sleeps (D267 item 7).
                    let port = self.in_process.as_ref().map(|g| {
                        let (_, ctx) = self.gateway();
                        g.with_nt_layer(|nt| {
                            let e = nt.engine().clone();
                            let b = e.begin_blocking(ctx.tid);
                            (e, b)
                        })
                    });
                    let left = until.saturating_duration_since(Instant::now());
                    // True if another thread ends this one meanwhile
                    // (D1106): it does as it leaves the gate.
                    blocked(|| sys::park::sleep_unless_killed(Some(left)));
                    if let Some((e, b)) = port {
                        e.end_blocking(b);
                    }
                }
                status(NtStatus::SUCCESS)
            }
            LocalRequest::Yield => {
                std::thread::yield_now();
                status(NtStatus::SUCCESS)
            }
            LocalRequest::FlushProcessWriteBuffers => {
                sys::thread::flush_process_write_buffers();
                status(NtStatus::SUCCESS)
            }
            LocalRequest::WaitForAlert { address: _, timeout } => {
                let Some(cur) = threads::current() else { return status(NtStatus::INTERNAL_ERROR) };
                let until = timeout.map(|t| deadline(t, self.time.system_time()));
                status(if blocked(|| cur.info.wait_for_alert(until)) { NtStatus::ALERTED } else { NtStatus::TIMEOUT })
            }
            LocalRequest::AlertThread { thread_id } => {
                match u32::try_from(thread_id).ok().and_then(|t| self.threads.get(t)) {
                    Some(t) => {
                        t.alert();
                        status(NtStatus::SUCCESS)
                    }
                    None => status(NtStatus::INVALID_CID),
                }
            }
            LocalRequest::LockLoaderLock { flags, disposition, cookie } => {
                let tid = self.tid();
                let count = if flags & LOCK_TRY_ONLY != 0 {
                    self.loader.try_acquire(tid)
                } else {
                    Some(self.loader.acquire(tid))
                };
                let mut outputs = vec![Output::u64(cookie, count.map_or(0, |c| loader_cookie(tid, c)))];
                if let Some(d) = disposition {
                    let v = if count.is_some() { threads::LOCK_ACQUIRED } else { threads::LOCK_NOT_ACQUIRED };
                    outputs.push(Output::u32(d, v));
                }
                let done = nt_abi::complete(&NtReply::Out { status: NtStatus::SUCCESS, outputs }, mem);
                if !done.status.is_success() && count.is_some() {
                    // The caller never learned it holds the lock.
                    self.loader.release(tid);
                }
                status(done.status)
            }
            LocalRequest::UnlockLoaderLock { flags: _, cookie } => {
                if cookie == 0 {
                    return status(NtStatus::SUCCESS);
                }
                let tid = self.tid();
                let count = cookie as u32 & 0xFFFF;
                if cookie != loader_cookie(tid, count) || !self.loader.held_at(tid, count) || !self.loader.release(tid)
                {
                    return status(NtStatus::INVALID_PARAMETER_2);
                }
                status(NtStatus::SUCCESS)
            }
            LocalRequest::ShutdownProcess => match self.end_process() {
                Ok(None) => status(NtStatus::SUCCESS),
                Ok(Some(code)) => GateResult::Exit(code),
                Err(e) => {
                    self.log(&format!("process shutdown: {e}"));
                    status(NtStatus::INTERNAL_ERROR)
                }
            },
            LocalRequest::AddRefDll { flags, base } => {
                // A module that another thread is unloading is there no longer, once that thread is
                // done (native run A36); the detach itself may take a reference (D1078).
                let _loader;
                let mut modules = lock(&self.modules);
                if modules.leaving(base) {
                    drop(modules);
                    _loader = self.loader.guard(self.tid());
                    modules = lock(&self.modules);
                }
                status(modules.add_ref(flags, base).err().unwrap_or(NtStatus::SUCCESS))
            }
            LocalRequest::DisableThreadCallouts { base } => {
                status(self.with_modules(|m, env| m.disable_thread_calls(env, base)).err().unwrap_or(NtStatus::SUCCESS))
            }
            LocalRequest::FailClosedThunk { id } => {
                let name = lock(&self.modules).thunk_name(id).map(str::to_string);
                let name = name.unwrap_or_else(|| format!("unknown import thunk {id}"));
                self.log(&format!("{name} is not implemented: terminating with STATUS_NOT_IMPLEMENTED"));
                self.terminate(NtStatus::NOT_IMPLEMENTED)
            }
            LocalRequest::QuerySystemTime { time_out } => {
                let t = self.time.system_time();
                reply(NtReply::Out { status: NtStatus::SUCCESS, outputs: vec![Output::u64(time_out, t)] }, mem)
            }
            LocalRequest::QueryPerformanceCounter { counter_out, frequency_out } => {
                let mut outputs = vec![Output::u64(counter_out, self.time.interrupt_time())];
                if let Some(f) = frequency_out {
                    outputs.push(Output::u64(f, nt_types::abi::KuserSharedData::QPC_FREQUENCY));
                }
                reply(NtReply::Out { status: NtStatus::SUCCESS, outputs }, mem)
            }
            LocalRequest::FlushInstructionCache { process } => {
                // x86-64 keeps instruction fetch coherent with stores, as
                // Windows relies on: nothing to flush, and the range is
                // neither checked nor touched. Code another thread may be
                // executing still needs the program's own synchronization
                // (D98).
                status(if process == Handle::CURRENT_PROCESS { NtStatus::SUCCESS } else { NtStatus::INVALID_HANDLE })
            }
            LocalRequest::MapViewOfSection(v) => self.map_view(v),
            LocalRequest::UnmapViewOfSection { process, base } => {
                // The removed view, and maybe the last reference to its
                // backing, drops after the VM lock is released.
                let r = local::unmap_view(&mut self.lock_vm(), process, base);
                match r {
                    Ok(view) => {
                        drop(view);
                        status(NtStatus::SUCCESS)
                    }
                    Err(s) => {
                        if s == NtStatus::NO_MEMORY {
                            self.log(&format!("unmapping the view at {base:#x} failed; its range stays reserved"));
                        }
                        status(s)
                    }
                }
            }
            LocalRequest::CreateProcess(req) => {
                // The launch blocks (exec, the acknowledgement): counted as
                // parked so a process exit can go on (D72).
                match blocked(|| self.launch(&req)) {
                    Ok(c) => {
                        use guest_mem::field;
                        use nt_types::create_process::CreateProcessRequest as R;
                        // In this order, and nothing else of the block (D701).
                        let b = req.block;
                        let outputs = vec![
                            Output::u64(field!(b, R.process_handle), c.process.0),
                            Output::u64(field!(b, R.thread_handle), c.thread.0),
                            Output::u32(field!(b, R.process_id), c.pid),
                            Output::u32(field!(b, R.thread_id), c.tid),
                        ];
                        reply(NtReply::Out { status: NtStatus::SUCCESS, outputs }, mem)
                    }
                    Err(s) => status(s),
                }
            }
            // D991: `MinwineCreateProcess`'s launch, the image a DLL or an
            // exe; then the handles, the client id and the create info's
            // success state.
            LocalRequest::CreateUserProcess(req) => match blocked(|| self.launch_image(&req.request, true)) {
                Ok(c) => {
                    use guest_mem::GuestPtr;
                    use nt_types::create_process::user;
                    let info = req.create_info;
                    // The success state's members are all 0: no file or
                    // section handle, no PEB address reported (D991).
                    let success = vec![0u8; (user::CREATE_INFO_SIZE - user::UNION_OFFSET) as usize];
                    let mut outputs = vec![
                        Output::u64(req.process_out, c.process.0),
                        Output::u64(req.thread_out, c.thread.0),
                        Output::u32(GuestPtr::new(info + user::STATE_OFFSET), user::STATE_SUCCESS),
                        Output::new(info + user::UNION_OFFSET, success),
                    ];
                    if let Some(cid) = req.client_id {
                        outputs.push(Output::u64(GuestPtr::new(cid), u64::from(c.pid)));
                        outputs.push(Output::u64(GuestPtr::new(cid + 8), u64::from(c.tid)));
                    }
                    reply(NtReply::Out { status: NtStatus::SUCCESS, outputs }, mem)
                }
                Err(s) => status(s),
            },
            // D988: the handle through the NT layer, the copy on the VA
            // manager's view, outside its lock.
            LocalRequest::ReadVirtualMemory { process, address, buffer, length, bytes_read } => {
                let own = self.own_process(process, nt_types::sync::process::VM_READ);
                status(local::read_virtual_memory(&self.vm, mem, own, (address, buffer, length, bytes_read)))
            }
            // D1111: the memory calls of `VirtualLock`, `WriteProcessMemory`,
            // `DiscardVirtualMemory` and `PrefetchVirtualMemory`.
            LocalRequest::WriteVirtualMemory { process, address, buffer, length, bytes_written } => {
                use nt_types::sync::process::{VM_OPERATION, VM_WRITE};
                let own = self.own_process(process, VM_WRITE | VM_OPERATION);
                status(local::write_virtual_memory(&self.vm, mem, own, (address, buffer, length, bytes_written)))
            }
            LocalRequest::LockVirtualMemory { lock, process, base_ptr, base, size_ptr, size, map_type } => {
                let minimum = match &self.in_process {
                    Some(g) => g.with_nt_layer(|nt| nt.working_set_minimum()),
                    None => nt_types::procinfo::DEFAULT_WORKING_SET_MIN,
                };
                let how = (lock, map_type, local::lock_limit(minimum));
                let r = local::lock(&mut self.lock_vm(), how, process, (base_ptr, base), (size_ptr, size));
                reply(r, mem)
            }
            LocalRequest::PrefetchVirtualMemory { process, ranges } => {
                let own = self.own_process(process, nt_types::sync::process::VM_OPERATION);
                status(local::prefetch(&mut self.lock_vm(), own, &ranges))
            }
            LocalRequest::AdviseVirtualMemory { operation, base, size } => {
                status(local::advise(&mut self.lock_vm(), operation, base, size))
            }
            LocalRequest::FlushVirtualMemory { process, base_ptr, base, size_ptr, size, io_status } => {
                let plan = local::flush_plan(&self.lock_vm(), process, base, size);
                let f = match plan {
                    Ok(f) => f,
                    // Invalid process/parameter failures retain their
                    // existing handling; range outcomes below carry a base.
                    Err(s) => {
                        return reply(
                            NtReply::Out { status: s, outputs: vec![Output::io_status(io_status, s, 0)] },
                            mem,
                        );
                    }
                };
                // The data work runs outside every lock, counted as parked
                // so process exit can proceed (D72, D95, D170).
                let mut result = f.status;
                if let Some((source, offset, len)) = &f.sync
                    && blocked(|| H::sync_view(source, *offset, *len)).is_err()
                {
                    result = NtStatus::IN_PAGE_ERROR;
                }
                let outputs = vec![
                    Output::u64(base_ptr, f.base),
                    Output::u64(size_ptr, f.size),
                    Output::io_status(io_status, result, 0),
                ];
                reply(NtReply::Out { status: result, outputs }, mem)
            }
            // D1118: these need the page map, the module list or the name
            // space, and copy in and out around the VA manager's lock.
            LocalRequest::QueryVirtualMemory { process, address, class, buffer, length, return_length }
                if matches!(
                    class & !MEMORY_WORKING_SET_X86,
                    MEMORY_WORKING_SET_INFORMATION | MEMORY_WORKING_SET_EX_INFORMATION
                ) || class == MEMORY_MAPPED_FILENAME_INFORMATION =>
            {
                use crate::working_set::{self as ws, Width};
                let answer = ws::Answer { buffer: buffer.addr(), length, return_length };
                let width = if class & MEMORY_WORKING_SET_X86 == 0 { Width::X64 } else { Width::X86 };
                status(match class & !MEMORY_WORKING_SET_X86 {
                    MEMORY_WORKING_SET_INFORMATION => ws::query(&self.vm, mem, process, width, answer),
                    MEMORY_WORKING_SET_EX_INFORMATION => ws::query_ex(&self.vm, mem, process, width, answer),
                    _ => ws::file_name(&self.vm, mem, (process, address), |what| self.mapped_name(what), answer),
                })
            }
            // D730: the outputs are probed and written outside the VA
            // manager's lock.
            LocalRequest::GetWriteWatch { process, flags, base, size, addresses, count, granularity } => status(
                local::get_write_watch(&self.vm, mem, (process, flags, base, size), (addresses, count, granularity)),
            ),
            // D754: vulkan-1.dll's call, outside every runtime lock.
            LocalRequest::Vulkan { command, block, result } => status(crate::vulkan::call(
                (self, self.in_process.as_deref()),
                self.is_wow64().then_some(&crate::vulkan::x86::ProcessSpace(self)),
                &|m| self.log(m),
                mem,
                command,
                &block,
                result,
            )),
            // D837: a host extension's call, outside every runtime lock.
            LocalRequest::Extension { extension, operation, block, result } => status(crate::extension::call(
                self.extensions.get(),
                &|m| self.log(m),
                mem,
                &crate::extension::VfsPaths::new(self.in_process.as_deref()),
                (extension, operation, &block),
                result,
            )),
            // D838: a NUMA node the processor records do not name.
            LocalRequest::AllocateVirtualMemoryEx { extended, .. }
                if extended.numa_node.is_some_and(|n| !self.numa_node_exists(n)) =>
            {
                status(NtStatus::INVALID_PARAMETER)
            }
            // The VA manager is unlocked again before copy-out, which
            // consults it.
            other => {
                let watch = matches!(other, LocalRequest::AllocateVirtualMemory { allocation_type, .. }
                    if allocation_type & nt_types::memory::MEM_WRITE_WATCH != 0);
                let (r, why) = {
                    let mut vm = self.lock_vm();
                    let r = local::handle(&mut vm, other);
                    // A host without write watches refuses MEM_WRITE_WATCH
                    // with STATUS_NOT_SUPPORTED; say why (D730).
                    let why = if watch && r == NtReply::Status(NtStatus::NOT_SUPPORTED) {
                        vm.write_watch_ready().err()
                    } else {
                        None
                    };
                    (r, why)
                };
                if let Some(why) = why {
                    self.log(&format!(
                        "MEM_WRITE_WATCH refused with STATUS_NOT_SUPPORTED: this host gives no write watches ({why})"
                    ));
                }
                reply(r, mem)
            }
        }
    }

    /// The device path of what a query found mapped, UTF-16.
    pub(crate) fn mapped_name(&self, what: crate::working_set::Mapped) -> Result<Vec<u16>, NtStatus> {
        use crate::working_set::Mapped;
        let dos = match what {
            Mapped::Module(base) => {
                lock(&self.modules).path_of(base).map(str::to_string).ok_or(NtStatus::INVALID_ADDRESS)?
            }
            Mapped::File(host) => {
                let g = self.in_process.as_ref().ok_or(NtStatus::NOT_SUPPORTED)?;
                g.with_nt_layer(|nt| nt.vfs()).dos_path(&host)
            }
        };
        let path = nt_layer::vfs::Root::device_path(&dos).ok_or(NtStatus::NOT_SUPPORTED)?;
        Ok(path.encode_utf16().collect())
    }

    /// Whether `process` is this one, with `rights` when it is a real
    /// handle (`nt_layer`'s `own_process`).
    fn own_process(&self, process: Handle, rights: u32) -> Result<(), NtStatus> {
        match (process, &self.in_process) {
            (Handle::CURRENT_PROCESS, _) => Ok(()),
            (h, Some(g)) => g.with_nt_layer(|nt| nt.own_process(h, rights)),
            (_, None) => Err(NtStatus::INVALID_HANDLE),
        }
    }

    /// Whether `node` is a NUMA node of the processor records the NT layer
    /// reports (D777): `NtAllocateVirtualMemoryEx`'s node parameter (D838;
    /// run 48995863837 refuses node 63 on a one-node machine).
    fn numa_node_exists(&self, node: u32) -> bool {
        match &self.in_process {
            Some(g) => g.with_nt_layer(|nt| nt.topology().lps.iter().any(|lp| lp.node == node)),
            None => node == 0,
        }
    }

    /// An alertable `NtDelayExecution` (D245): an engine wait for nothing,
    /// which a user APC ends early (`STATUS_USER_APC`; ntdll then calls the
    /// APCs, D249).
    fn alertable_delay(&self, interval: i64) -> GateResult {
        let Some(gateway) = &self.in_process else { return status(NtStatus::NOT_SUPPORTED) };
        let (_, ctx) = self.gateway();
        let Some(op) = gateway.with_nt_layer(|nt| nt.serves(ctx.tid).then(|| nt.alertable_delay(&ctx, interval)))
        else {
            return completion(Completion::Park);
        };
        match blocked(|| op.run()) {
            None => completion(Completion::Park),
            Some(NtReply::Status(NtStatus::ALERTED)) => self.alerted(),
            Some(_) => {
                if interval == 0 {
                    std::thread::yield_now();
                }
                status(NtStatus::SUCCESS)
            }
        }
    }

    /// `NtMapViewOfSection` (D170): the section checks under the NT-layer
    /// lock, the output probe, the mapping under the VM lock, then the
    /// copy-out; the two locks are never held together. A late copy-out
    /// failure unmaps exactly this view again, so a view never survives
    /// without the guest having its address.
    fn map_view(&self, v: MapView) -> GateResult {
        if v.process != Handle::CURRENT_PROCESS {
            return status(NtStatus::INVALID_HANDLE);
        }
        let Some(gateway) = &self.in_process else { return status(NtStatus::NOT_SUPPORTED) };
        let tid = self.tid();
        let grant = gateway.with_nt_layer(|nt| {
            nt.serves(tid).then(|| nt.view_grant(v.section, v.inherit, v.allocation_type, v.protect))
        });
        let grant = match grant {
            None => return completion(Completion::Park),
            Some(Err(s)) => return status(s),
            Some(Ok(g)) => g,
        };
        // An image view is always the whole image from offset 0; the size
        // asked is not used (D445).
        let image = grant.image.as_ref().map(|i| local::ImageViewPlan {
            pages: i.pages.clone(),
            preferred_base: i.preferred_base,
            relocs_stripped: i.relocs_stripped,
            machine: i.machine,
            different_base_ok: grant.different_base_ok,
        });
        let size = if image.is_some() { 0 } else { v.size };
        let plan = match local::plan_view(v.base, v.zero_bits, v.offset, size, grant.size) {
            Ok(p) => p,
            Err(s) => return status(s),
        };
        if image.is_some() && plan.offset != 0 {
            return status(NtStatus::INVALID_PARAMETER);
        }
        if v.commit_size > plan.size {
            return status(NtStatus::INVALID_PARAMETER);
        }
        // Probe the in/out values by writing back what was read: a fault
        // fails the call before anything is mapped, as Windows probes first.
        let outputs = |base: u64, size: u64, offset: u64| {
            let mut o = vec![Output::u64(v.base_ptr, base), Output::u64(v.size_ptr, size)];
            if let Some(p) = v.offset_ptr {
                o.push(Output::u64(p, offset));
            }
            NtReply::Out { status: NtStatus::SUCCESS, outputs: o }
        };
        let mem = &*self.mem;
        let probed = nt_abi::complete(&outputs(v.base, v.size, v.offset), mem).status;
        if !probed.is_success() {
            return status(probed);
        }
        // Held across the VM lock, so no last reference drops under it.
        let keep = grant.backing.clone();
        let mapped = match &image {
            Some(i) => local::map_image_view(&mut self.lock_vm(), &plan, i, H::source(grant.backing)),
            None => {
                local::map_view(&mut self.lock_vm(), &plan, grant.protection, H::source(grant.backing), grant.shared)
                    .map(|(b, id)| (b, id, NtStatus::SUCCESS))
            }
        };
        let (base, id, success) = match mapped {
            Ok(m) => m,
            Err((s, removed)) => {
                drop(removed);
                return status(s);
            }
        };
        let done = nt_abi::complete(&outputs(base, plan.size, plan.offset), mem).status;
        if !done.is_success() {
            // Another thread unmapped an output page meanwhile.
            let removed = self.lock_vm().unmap_view(base, Some(id));
            drop(removed);
            drop(keep);
            return status(NtStatus::ACCESS_VIOLATION);
        }
        drop(keep);
        status(success)
    }

    /// End the process with `code`, recorded by the broker as
    /// `NtTerminateProcess(-1, code)` would.
    fn terminate(&self, code: NtStatus) -> GateResult {
        let call = RawCall::new(Sysno::NtTerminateProcess, &[Handle::CURRENT_PROCESS.0, code.to_raw() as u64]);
        match self.gw_call(&call) {
            Completion::ExitProcess(c) => GateResult::Exit(c),
            Completion::Park => GateResult::ExitThread(sys::park::killed_or_park()),
            _ => GateResult::Exit(code.to_raw()),
        }
    }

    /// `LdrLoadDll`: load, then initialize what was added. A failed
    /// `DllMain` unloads the whole load again.
    fn load_dll(
        &self,
        search_flags: Option<u32>,
        dll_path: Option<&[u16]>,
        characteristics: u32,
        name: &[u16],
        handle_out: guest_mem::GuestPtr<u64>,
    ) -> GateResult {
        // IMAGE_FILE_EXECUTABLE_IMAGE: DONT_RESOLVE_DLL_REFERENCES, a load
        // without imports or DllMain, is not supported.
        if characteristics & 2 != 0 {
            return status(NtStatus::NOT_SUPPORTED);
        }
        let Ok(name) = String::from_utf16(name) else { return status(NtStatus::DLL_NOT_FOUND) };
        let req = match modules::parse_request(&name) {
            Ok(r) => r,
            Err(e) => return status(modules::status_of(&RunError::Load(e))),
        };
        let search = search_flags.map_or(Search::DEFAULT, Search::from_flags);
        // A search path string (D908, D912): its directories join the
        // standard order around System32.
        let dirs = dll_path.map_or_else(DllPath::default, |p| DllPath::parse(&String::from_utf16_lossy(p)));
        let _loader = self.loader.guard(self.tid());
        let loaded = match self.with_modules(|m, env| m.load_dynamic_in(env, &req, search, &dirs)) {
            Ok(l) => l,
            Err(e) => return status(modules::status_of(&e)),
        };
        match self.run_dynamic_init(loaded.steps) {
            Ok(()) => reply(pointer_reply(Ok(loaded.base), handle_out), &*self.mem),
            Err(InitError::Exit(code)) => GateResult::Exit(code),
            Err(InitError::ThreadExit(code)) => GateResult::ExitThread(code),
            Err(InitError::Failed(_)) => match self.unload(loaded.base) {
                Ok(()) => status(NtStatus::DLL_INIT_FAILED),
                Err(r) => r,
            },
            Err(InitError::Host(e)) => {
                self.log(&e.to_string());
                status(NtStatus::INTERNAL_ERROR)
            }
        }
    }

    /// Drop a reference and unload what that frees, after its detach calls.
    /// `Err` carries the gate result if the guest exited or the call
    /// failed.
    fn unload(&self, base: u64) -> Result<(), GateResult> {
        let _loader = self.loader.guard(self.tid());
        let (steps, names) = lock(&self.modules).release(base).map_err(status)?;
        let r = self.run_detach(steps, 0).and_then(|()| {
            let bases: Vec<u64> = names.iter().filter_map(|n| lock(&self.modules).get(n).map(|m| m.base)).collect();
            self.notify(bases, DLL_NOTIFICATION_UNLOADED)
        });
        self.with_modules(|m, env| m.finish_unload(env, &names));
        self.debug_modules();
        match r {
            Ok(()) | Err(InitError::Failed(_)) => Ok(()),
            Err(InitError::Exit(code)) => Err(GateResult::Exit(code)),
            Err(InitError::ThreadExit(code)) => Err(GateResult::ExitThread(code)),
            Err(InitError::Host(e)) => {
                self.log(&e.to_string());
                Err(status(NtStatus::INTERNAL_ERROR))
            }
        }
    }

    fn unload_dll(&self, base: u64) -> GateResult {
        match self.unload(base) {
            Ok(()) => status(NtStatus::SUCCESS),
            Err(r) => r,
        }
    }

    /// `LdrGetProcedureAddress`, initializing a forwarder's target it had
    /// to load.
    fn procedure(
        &self,
        module: u64,
        name: Option<Vec<u8>>,
        ordinal: u32,
        address_out: guest_mem::GuestPtr<u64>,
    ) -> GateResult {
        let symbol = match name {
            Some(n) => String::from_utf8(n).map(Symbol::Name).map_err(|_| NtStatus::ENTRYPOINT_NOT_FOUND),
            None => u16::try_from(ordinal).map(Symbol::Ordinal).map_err(|_| NtStatus::ORDINAL_NOT_FOUND),
        };
        let _loader = self.loader.guard(self.tid());
        let r = symbol.and_then(|s| self.with_modules(|m, env| m.procedure(env, module, &s)));
        let (addr, steps) = match r {
            Ok(v) => v,
            Err(s) => return status(s),
        };
        match self.run_dynamic_init(steps) {
            Ok(()) => reply(pointer_reply(Ok(addr), address_out), &*self.mem),
            Err(InitError::Exit(code)) => GateResult::Exit(code),
            Err(InitError::ThreadExit(code)) => GateResult::ExitThread(code),
            Err(InitError::Failed(_)) => status(NtStatus::DLL_INIT_FAILED),
            Err(InitError::Host(e)) => {
                self.log(&e.to_string());
                status(NtStatus::INTERNAL_ERROR)
            }
        }
    }
}

/// Run `f`, a wait that holds no runtime lock, with the calling thread
/// counted as parked: if the process exits meanwhile, the thread parks as
/// it leaves the gate (D75).
pub(crate) fn blocked<R>(f: impl FnOnce() -> R) -> R {
    let cur = threads::current();
    if let Some(c) = &cur {
        c.info.park.set_in_broker(true);
        // A guest thread's wait sleeps with the process's timer slack (D391).
        sys::thread::apply_timer_slack();
    }
    let r = f();
    if let Some(c) = &cur {
        c.info.park.set_in_broker(false);
    }
    r
}

/// `LDR_DLL_NOTIFICATION_REASON_LOADED`, `_UNLOADED`.
const DLL_NOTIFICATION_LOADED: u64 = 1;
const DLL_NOTIFICATION_UNLOADED: u64 = 2;

/// The cookie `LdrLockLoaderLock` returns: the owner's thread id and the
/// recursion level the call took, the low 16 bits of each: a `ULONG_PTR`,
/// which has 32 bits in 32-bit code (D1143). The lock itself knows its owner.
fn loader_cookie(tid: u32, count: u32) -> u64 {
    u64::from(tid << 16 | count & 0xFFFF)
}

fn pointer_reply(r: Result<u64, NtStatus>, out: guest_mem::GuestPtr<u64>) -> NtReply {
    match r {
        Ok(v) => NtReply::Out { status: NtStatus::SUCCESS, outputs: vec![Output::u64(out, v)] },
        Err(s) => NtReply::Status(s),
    }
}

#[cfg(test)]
mod tests;
