//! The NT layer: handles, objects, synchronization, files and NT semantics.
//!
//! It owns the emulated resources named by NT handles and receives decoded,
//! owned [`NtRequest`]s. Guest-memory copy-in/out belongs to the gateway;
//! PE parsing and module loading belong to the loader/runtime. This is a
//! dispatch layer, not a security boundary (D89, D90).
//!
//! M3: the handle table, std streams, the virtual FS ([`vfs`]) with file
//! objects, the null device, `NtCreateFile`/`NtOpenFile`, `NtReadFile`,
//! `NtWriteFile`, `NtClose`, the standard and position information classes,
//! `NtQueryInformationProcess` (basic) and `NtQuerySystemInformation`
//! (basic), and the process's client ids (D37, D40).
//!
//! M4: the file information classes kernelbase needs, for files, std
//! streams and the null device; delete and rename; directory scans;
//! `NtQueryAttributesFile`, `NtDeleteFile`, `NtFlushBuffersFile`,
//! `NtQueryVolumeInformationFile`, byte-range locks; `NtDuplicateObject`,
//! `NtQueryObject` and `NtSetInformationObject` ([`objects`]).
//!
//! M8b (D114): `FileStreamInformation` and `NtCancelIoFileEx`.
//!
//! M8b (D170): file and pagefile sections ([`sections`]): `NtCreateSection`
//! and `NtOpenSection`, and the checks of `NtMapViewOfSection`, whose views
//! the runtime's VA manager owns.
//!
//! Runtime diagnostics use `MinwineLog` ([`diag`], D66); process and thread
//! setup use typed host APIs (D93, D96).
//!
//! M6: the sync engine ([`sync`], D69); events, mutexes, semaphores, waits
//! and named objects ([`waits`]); threads ([`threads`], D71); process exit
//! with threads running (D72). A call that must block comes back from
//! [`NtLayer::dispatch`] as a [`Blocking`] operation, which the gateway runs
//! after releasing the NT-layer lock.

use std::io::{Read, Write};
use std::os::unix::fs::MetadataExt;
use std::sync::{Arc, Mutex};

use classes::Place;
use nt_abi::{CreateFile, NtReply, NtRequest, Output};
use nt_types::file::{access as acc, info_class, options as opt};
use nt_types::{Handle, NtStatus};

mod classes;
pub mod cng;
pub mod console;
mod cpu_sets;
mod cycles;
pub mod debug;
pub mod diag;
pub mod dirnotify;
pub mod family;
pub mod fastsync;
pub mod files;
mod filesec;
mod firmware;
mod fsctl;
pub mod gpushare;
pub mod handles;
pub mod hid;
pub mod http;
mod idhash;
mod info;
pub mod inherit;
pub mod jobs;
pub mod keyed;
mod links;
pub mod locks;
mod marks;
mod msi;
pub mod named;
pub mod objdir;
mod objects;
pub mod pending;
pub mod pipes;
pub mod ports;
pub mod process;
mod procinfo;
pub mod registry;
mod reparse;
pub mod sections;
pub mod serial;
pub mod share;
pub mod sockets;
pub mod sync;
mod sysinfo;
pub mod threads;
pub mod timers;
pub mod tokens;
pub mod topology;
pub mod tpm;
pub mod vfs;
pub mod waits;

pub use diag::Diagnostics;
pub use handles::{Access, FileObject, HandleTable, Object, StdStream};
pub use vfs::{NtPath, Roots, Vfs};

/// Identity of the calling guest thread, supplied by runtime/gateway thread
/// bookkeeping rather than the arguments of a guest call.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CallCtx {
    pub pid: u32,
    pub tid: u32,
}

/// Host-only process identity and handles, allocated by the NT layer (D93).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StartupInfo {
    pub main_thread: CallCtx,
    pub number_of_processors: u32,
    pub std_handles: [Handle; 3],
    /// The process is attached to a console (D651 item 1).
    pub console: bool,
}

/// An unstarted thread registered by the host, with no transport slot (D93).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ThreadRegistration {
    pub handle: Handle,
    pub tid: u32,
}

/// Where the guest's std streams go on the host.
pub struct Streams {
    pub stdin: Arc<Mutex<Box<dyn Read + Send>>>,
    pub stdout: Arc<Mutex<Box<dyn Write + Send>>>,
    pub stderr: Arc<Mutex<Box<dyn Write + Send>>>,
    /// Duplicates of the host fds behind stdin, stdout and stderr, for the
    /// information classes (what kind of file each is, its size and
    /// position). `None` answers as a pipe.
    pub files: [Option<std::fs::File>; 3],
}

impl std::fmt::Debug for Streams {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Streams { .. }")
    }
}

impl Streams {
    /// The host process's own stdin, stdout and stderr.
    pub fn host() -> Self {
        use std::os::fd::AsFd;
        let dup = |fd: std::os::fd::BorrowedFd<'_>| fd.try_clone_to_owned().ok().map(std::fs::File::from);
        let mut streams =
            Self::new(Box::new(std::io::stdin()), Box::new(std::io::stdout()), Box::new(std::io::stderr()));
        streams.files = [dup(std::io::stdin().as_fd()), dup(std::io::stdout().as_fd()), dup(std::io::stderr().as_fd())];
        streams
    }

    /// In-memory streams with no host fds (tests).
    pub fn new(stdin: Box<dyn Read + Send>, stdout: Box<dyn Write + Send>, stderr: Box<dyn Write + Send>) -> Self {
        Self {
            stdin: Arc::new(Mutex::new(stdin)),
            stdout: Arc::new(Mutex::new(stdout)),
            stderr: Arc::new(Mutex::new(stderr)),
            files: [None, None, None],
        }
    }
}

/// Fixed handle values of the std streams, stored in the guest's
/// `RTL_USER_PROCESS_PARAMETERS` (plan §4.4).
pub const STD_INPUT: Handle = Handle::STD_INPUT;
pub const STD_OUTPUT: Handle = Handle::STD_OUTPUT;
pub const STD_ERROR: Handle = Handle::STD_ERROR;

/// What `NtQuerySystemInformation` reports about the machine.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SystemInfo {
    pub number_of_processors: u32,
    /// Physical memory in pages, as the guest sees it (D45).
    pub physical_pages: u32,
}

impl SystemInfo {
    /// The memory the guest is told it has: 8 GiB (D45).
    pub const DEFAULT_PHYSICAL_PAGES: u32 = (8u64 << 30 >> 12) as u32;
}

/// Synthetic client ids (D37): processes and threads share one namespace of
/// multiples of 4, never 0 (Idle) or 4 (System), and never host ids.
#[derive(Debug)]
struct ClientIds {
    next: u64,
    /// Once the process has a family, ids come from its arena (D272).
    family: Option<Arc<family::Family>>,
}

impl ClientIds {
    const FIRST: u64 = 8;
    /// Windows ids are 32-bit values in a pointer-sized field.
    const LAST: u64 = u32::MAX as u64 & !3;

    fn new() -> Self {
        ClientIds { next: Self::FIRST, family: None }
    }

    fn allocate(&mut self) -> Result<u64, NtStatus> {
        if let Some(f) = &self.family {
            return f.allocate_id();
        }
        if self.next > Self::LAST {
            return Err(NtStatus::INSUFFICIENT_RESOURCES);
        }
        let id = self.next;
        self.next += 4;
        Ok(id)
    }
}

/// What [`NtLayer::dispatch`] made of a request.
#[derive(Debug)]
pub enum Handled {
    Reply(NtReply),
    /// The call blocks: run it without the NT-layer lock (D69).
    Block(Blocking),
}

/// A call that blocks: a wait, a thread at its start gate, or a byte-range
/// lock that has to wait for another to go.
#[derive(Debug)]
pub enum Blocking {
    Io(files::IoOp),
    Diagnostic(diag::DiagnosticWrite),
    Wait(waits::WaitOp),
    Start(threads::StartOp),
    /// Another thread's answer to a suspension, an end, or a read or change
    /// of its context (D1106).
    Thread(Box<threads::control::ControlOp>),
    /// `NtLockFile`'s attempt; a conflict waits for a release, then the
    /// call is dispatched again (D289).
    Lock(locks::LockOp),
    /// `NtCreateSection`'s host work (D170, phase 2).
    Section(sections::SectionOp),
    /// `NtRemoveIoCompletion(Ex)` (D267).
    Remove(ports::RemoveOp),
    /// A keyed-event wait or release waiting for its partner (D978).
    Keyed(keyed::KeyedOp),
    /// `FSCTL_PIPE_WAIT` (`WaitNamedPipeW`, D284).
    PipeWait(named::WaitOp),
    /// A waited request already on the executor (a flush, D361): wait for
    /// its completion.
    IoWait(files::IoWait),
    /// The last close of a synchronous file object: wait for the I/O in
    /// progress on it, its I/O mutex (D363).
    Close(Arc<std::sync::Mutex<()>>),
    /// A console operation's write to its terminal (the title's `OSC 0`,
    /// D651 item 6), then its reply.
    Console(console::TerminalWrite),
    /// A Winsock call that waits for readiness, or the resolver (D749).
    Socket(sockets::Wait),
    /// A winhttp request's send, receive, available or read, or a drain of
    /// the completion queue (D750, D751).
    Http(http::Wait),
    /// `NtQueryAttributesFile`'s host lookup (the share catalog's check
    /// follows under the lock).
    Stat(files::StatOp),
    /// A debugger waiting for an event or for a debuggee (D1326).
    Debug(Box<debug::DebugOp>),
}

/// How a blocking call ended.
#[derive(Debug)]
pub enum Unblocked {
    Reply(NtReply),
    /// Dispatch this request again (under the NT-layer lock).
    Retry(NtRequest),
    /// The thread's waits were cancelled (process exit, D72): no reply.
    Cancelled,
    /// Finish under the NT-layer lock again ([`NtLayer::finish`]).
    Finish(Finish),
    /// A read or write request's terminal completion (D255): publish it
    /// under the NT-layer lock ([`NtLayer::complete_io`]).
    Io(pending::Completion),
    /// A synchronous transfer's outcome (D312): publish it under the
    /// NT-layer lock ([`NtLayer::complete_transfer`]).
    Transfer(files::Transfer),
}

/// Work a blocking call leaves for the NT-layer lock.
#[derive(Debug)]
pub enum Finish {
    /// Publish a section made without the lock (D170, phase 3).
    Section(sections::Prepared),
    /// Insert an accepted connection's handle (D749).
    Accept(sockets::Accepted),
    /// A path query's delete-pending check and reply (D292, D295).
    Stat(files::Statted),
    /// The handles of a debug event, or to a debuggee's thread (D1326).
    Debug(debug::DebugFinish),
}

impl Blocking {
    /// Block. Takes no NT-layer lock; a waited request (D361) that must
    /// wait goes to `hand_off`, which takes it ([`NtLayer::hand_off`]).
    /// `mem`: where a regular file's transfer longer than one round moves
    /// its earlier rounds (D985).
    pub fn run_with(
        self,
        hand_off: &mut dyn FnMut(files::HandOff) -> files::IoWait,
        mem: &dyn guest_mem::GuestMemory,
    ) -> Unblocked {
        match self {
            Blocking::Io(op) => op.run_with(hand_off, mem),
            other => other.run(),
        }
    }

    /// Block. Takes no NT-layer lock. A waited request (D361) needs
    /// [`Blocking::run_with`].
    pub fn run(self) -> Unblocked {
        let r = match self {
            Blocking::Io(op) => return op.run(),
            Blocking::IoWait(w) => return Unblocked::Io(w.run()),
            Blocking::Close(io) => {
                drop(io.lock().unwrap_or_else(|p| p.into_inner()));
                return Unblocked::Reply(NtReply::Status(NtStatus::SUCCESS));
            }
            Blocking::Diagnostic(op) => {
                op.run();
                return Unblocked::Reply(NtReply::Status(NtStatus::SUCCESS));
            }
            Blocking::Console(w) => return Unblocked::Reply(w.run()),
            Blocking::Socket(w) => return w.run(),
            Blocking::Http(w) => return w.run(),
            Blocking::Stat(op) => return op.run(),
            Blocking::Debug(op) => return op.run(),
            Blocking::Wait(w) => w.run(),
            Blocking::Remove(r) => r.run(),
            Blocking::Keyed(k) => k.run(),
            Blocking::PipeWait(w) => return Unblocked::Reply(w.run()),
            Blocking::Start(s) => s.run(),
            Blocking::Thread(op) => return Unblocked::Reply(op.run()),
            Blocking::Lock(op) => return op.run(),
            Blocking::Section(op) => {
                return match op.run() {
                    Ok(prepared) => Unblocked::Finish(Finish::Section(prepared)),
                    Err(s) => Unblocked::Reply(NtReply::Status(s)),
                };
            }
        };
        r.map_or(Unblocked::Cancelled, Unblocked::Reply)
    }
}

/// Who the NT layer still serves (D72): [`NtLayer::serves`]'s answer, kept
/// in one word that the gateway reads without the NT-layer lock (D323).
/// Written under that lock, with the fields it copies.
#[derive(Debug, Default)]
pub struct Serving(std::sync::atomic::AtomicU64);

impl Serving {
    /// The process's exit was recorded: nothing is served.
    const EXITED: u64 = 1 << 63;
    /// `NtTerminateProcess(NULL)` ran: only the thread in the low half is.
    const EXITING: u64 = 1 << 32;

    /// [`NtLayer::serves`], read without the lock: sequentially consistent
    /// with the writes, which happen under it.
    pub fn serves(&self, tid: u32) -> bool {
        let v = self.0.load(std::sync::atomic::Ordering::SeqCst);
        v & Self::EXITED == 0 && (v & Self::EXITING == 0 || v as u32 == tid)
    }

    fn exited(&self) {
        self.0.fetch_or(Self::EXITED, std::sync::atomic::Ordering::SeqCst);
    }

    fn exiting(&self, tid: u32) {
        self.0.fetch_or(Self::EXITING | u64::from(tid), std::sync::atomic::Ordering::SeqCst);
    }
}

/// NT state for one guest process.
#[derive(Debug)]
pub struct NtLayer {
    handles: HandleTable,
    std_handles: [Handle; 3],
    streams: Streams,
    /// Shared, so a path query's host work runs without this lock.
    vfs: Arc<Vfs>,
    system: SystemInfo,
    /// The processors' layout (D777): the host's, read at the first
    /// query and kept for the process (D1072).
    topology: topology::Layout,
    /// Cycles per nanosecond of CPU time (D1107).
    cycles: cycles::CycleClock,
    /// The default CPU sets and the affinity update mode (D1107).
    cpu_sets: cpu_sets::ProcessCpuSets,
    exit_status: Option<u32>,
    process_id: u64,
    main_thread_id: u64,
    peb: u64,
    /// Typed host process registration has been accepted once (D93).
    started: bool,
    /// `ProcessCookie`, for `RtlEncodePointer`.
    cookie: u32,
    /// The main image's path as the guest sees it (D543), for
    /// `ProcessImageFileNameWin32`.
    image_path: Vec<u16>,
    /// The main image's `SECTION_IMAGE_INFORMATION` and the command line the
    /// process was started with (D1645), once the runtime gave them.
    image_information: Option<nt_types::abi::SectionImageInformation>,
    command_line: Vec<u16>,
    /// This process's PEB32 (D1152); 0 when it is a 64-bit one.
    wow64_peb: u32,
    diagnostics: Diagnostics,
    /// `\Device\CNG`'s random bytes (D575 item 7), and whether the
    /// process's first failure was reported.
    entropy: Arc<dyn cng::EntropySource>,
    entropy_reported: Arc<std::sync::atomic::AtomicBool>,
    /// The host's HID collections and the XInput twin rule (D942, D943).
    hid: Arc<hid::Hid>,
    /// The global numbers of shared GPU objects (D1661).
    gpu_globals: gpushare::Globals,
    /// The host's TPM behind `\Device\TPM` (D955): none until the runtime
    /// installs the host's.
    tpm: Arc<tpm::Tpm>,
    /// The file-id table, shared with directory watches (D300).
    ids: files::SharedIds,
    io_locks: files::IoLocks,
    locks: Arc<locks::Locks>,
    /// The mapped-file registry (D170).
    pub(crate) sections: sections::Registry,
    client_ids: ClientIds,
    engine: sync::Engine,
    threads: threads::Threads,
    names: waits::Names,
    /// The system's keyed event, which a NULL handle names (D978): one per
    /// process, as Windows pairs only threads of one process.
    keyed_system: Arc<keyed::KeyedEvent>,
    /// `\KnownDlls` (D984): which names it holds and the sections made.
    known_dlls: objdir::KnownDlls,
    /// The waitable timers' deadlines (D253).
    timers: timers::Timers,
    /// The process's `NtSetTimerResolution` request (D345).
    timer_resolution: Option<u32>,
    /// Pending read and write requests (D255).
    pending: pending::Requests,
    /// The executor of asynchronous file objects' requests (Task 10's
    /// reactor, D257), set by the runtime; without one they run on the
    /// blocking executor.
    executor: Option<Arc<dyn pending::Executor>>,
    /// The threads' TLS cells (D1216), set by the runtime.
    pub(crate) tls_cells: Option<Arc<dyn threads::TlsCells>>,
    /// Asynchronous regular-file reads are tried on the calling thread
    /// before the executor (D392); off under D262's diagnostic hold, and
    /// for tests that drive the executor with reads the page cache holds.
    try_cached_reads: bool,
    /// Never set while the process runs: waits on the process.
    process_event: sync::SyncObject,
    /// Always set: waits on file objects.
    always_signaled: sync::SyncObject,
    /// Reset by a lock that has to wait, set when a lock goes.
    lock_event: sync::SyncObject,
    /// The thread that called `NtTerminateProcess(NULL)`: from then on
    /// only it is served (D72).
    exiting: Option<u32>,
    /// `exit_status` and `exiting` for lock-free readers (D323).
    serving: Arc<Serving>,
    /// The children this process created, in creation order (D278).
    children: Vec<std::sync::Weak<process::ChildProcess>>,
    /// The process's token (D798, D1300).
    pub(crate) tokens: tokens::Tokens,
    /// The process token is an elevated one (D1138).
    elevated: bool,
    /// The job this process is in (D798): the children it creates join it.
    pub(crate) own_job: Option<Arc<jobs::JobCore>>,
    /// What the program set on itself (D1112).
    pub(crate) settings: procinfo::Settings,
    /// Family members opened by id that are not children (D534).
    members: Vec<std::sync::Weak<process::ChildProcess>>,
    /// Member objects the runtime has not started watching yet (D534).
    member_watches: Vec<std::sync::Arc<process::ChildProcess>>,
    /// The process's creation time, an NT system time (`ProcessTimes`).
    create_time: u64,
    /// Its membership of the prefix's share catalog (D293, D295), from its
    /// first open of a file of the drives.
    share: Option<Arc<share::Catalog>>,
    /// The registry: keys, loaded hives, notification (D305 to D308).
    pub(crate) registry: registry::Registry,
    /// The console this process is attached to (M9 Task 40, D651); `None`
    /// is D57's process without a console.
    console: Option<Arc<console::Console>>,
    /// winhttp's sessions, requests and completion queue (D750, D751).
    http: http::Objects,
    /// msi.dll's open packages (D921).
    msi: msi_package::service::Service,
    /// The event a wait on the console's input handles waits for (D652
    /// item 4): set while input is there.
    console_ready: Option<sync::SyncObject>,
    /// The pseudoconsoles this process created, by `HPCON` (D655 item 4).
    pub(crate) pseudoconsoles: std::collections::HashMap<u64, Arc<console::pseudo::PseudoConsole>>,
    /// What opens a terminal for a new console, when the user named one
    /// (`--new-console-terminal`, D655 item 2): the runtime's.
    pub(crate) console_terminal: Option<console::TerminalLauncher>,
    /// This process's console process group (D654 item 3), kept across
    /// `FreeConsole` for a later `AllocConsole` or `AttachConsole`.
    pub(crate) console_group: u32,
    /// The debug objects this process made (D1326).
    pub(crate) debug_objects: Vec<std::sync::Weak<debug::DebugObject>>,
}

/// A file reopened through its own handle (D833): its path and its host
/// identity (device, inode).
type Reopen = (NtPath, (u64, u64));

impl NtLayer {
    pub fn new(streams: Streams, vfs: Vfs, system: SystemInfo) -> Self {
        // The prefix's byte-range lock hints (D289).
        let lock_hints = vfs.lock_hints();
        // The registry store is in the prefix, opened at first use (D304).
        let registry = registry::Registry::new(vfs.prefix_dir().ok());
        let mut handles = HandleTable::new(HandleTable::DEFAULT_LIMIT);
        let std = [
            (StdStream::Stdin, acc::FILE_GENERIC_READ, STD_INPUT),
            (StdStream::Stdout, acc::FILE_GENERIC_WRITE, STD_OUTPUT),
            (StdStream::Stderr, acc::FILE_GENERIC_WRITE, STD_ERROR),
        ];
        let mut std_handles = [Handle::NULL; 3];
        // Inheritable, as a process started with its standard handles
        // redirected has them (observed, D328).
        for (i, (s, access, expected)) in std.into_iter().enumerate() {
            let h = handles
                .insert_entry(handles::Entry {
                    object: Object::StdStream(s),
                    access: Access(access),
                    inherit: true,
                    protect: false,
                })
                .expect("fresh table");
            debug_assert_eq!(h, expected);
            std_handles[i] = h;
        }
        let mut client_ids = ClientIds::new();
        let process_id = client_ids.allocate().expect("first id");
        let main_thread_id = client_ids.allocate().expect("second id");
        let engine = sync::Engine::new();
        // The NT layer's own tests run every event and semaphore on the
        // fast-sync arena (D421): the engine side of the protocol under all
        // of them.
        #[cfg(test)]
        {
            let arena = fastsync::Arena::new().expect("a fast-sync arena");
            engine.set_fast_arena(arena.clone()).expect("a fresh engine");
            handles.attach_fast(arena);
        }
        let event = |signaled| sync::SyncBackend::create_event(&engine, true, signaled).expect("a fresh engine");
        let (process_event, always_signaled, lock_event) = (event(false), event(true), event(false));
        let threads = threads::Threads::new(
            &engine,
            main_thread_id as u32,
            threads::process_affinity(system.number_of_processors),
        );
        Self {
            handles,
            std_handles,
            streams,
            vfs: Arc::new(vfs),
            system,
            topology: topology::Layout::default(),
            cycles: cycles::CycleClock::new(),
            cpu_sets: cpu_sets::ProcessCpuSets::default(),
            exit_status: None,
            process_id,
            main_thread_id,
            peb: 0,
            started: false,
            cookie: 0,
            image_path: Vec::new(),
            image_information: None,
            command_line: Vec::new(),
            wow64_peb: 0,
            diagnostics: Diagnostics::stderr(),
            entropy: Arc::new(cng::HostEntropy),
            entropy_reported: Arc::default(),
            hid: Arc::default(),
            gpu_globals: gpushare::Globals::default(),
            tpm: Arc::default(),
            ids: files::SharedIds::default(),
            io_locks: files::IoLocks::default(),
            locks: Arc::new(locks::Locks::new(lock_hints)),
            sections: sections::Registry::default(),
            client_ids,
            engine,
            threads,
            names: waits::Names::default(),
            keyed_system: Arc::default(),
            known_dlls: objdir::KnownDlls::default(),
            timers: timers::Timers::default(),
            timer_resolution: None,
            pending: pending::Requests::new(pending::RequestLimits::default()),

            executor: None,
            tls_cells: None,
            try_cached_reads: true,
            process_event,
            always_signaled,
            lock_event,
            exiting: None,
            serving: Arc::default(),
            children: Vec::new(),
            tokens: tokens::Tokens::default(),
            elevated: false,
            own_job: None,
            settings: procinfo::Settings::default(),
            members: Vec::new(),
            member_watches: Vec::new(),
            create_time: 0,
            share: None,
            registry,
            console: None,
            http: http::Objects::default(),
            msi: msi_package::service::Service::new(),
            console_ready: None,
            pseudoconsoles: std::collections::HashMap::new(),
            console_terminal: None,
            console_group: 0,
            debug_objects: Vec::new(),
        }
    }

    /// The prefix's share catalog, joined at the first need (D295). A
    /// catalog that cannot be made or mapped is `STATUS_DEVICE_NOT_READY`,
    /// a full process table `STATUS_INSUFFICIENT_RESOURCES` (D294); the next
    /// call tries again.
    pub(crate) fn catalog(&mut self) -> Result<Arc<share::Catalog>, NtStatus> {
        if let Some(c) = &self.share {
            return Ok(c.clone());
        }
        let file = self.vfs.share_catalog().map_err(|_| NtStatus::DEVICE_NOT_READY)?;
        let c = share::Catalog::attach(file)?;
        self.share = Some(c.clone());
        Ok(c)
    }

    /// The live records of the prefix's share catalog: this process's and
    /// every process's, after a sweep of the dead (tests, D295).
    pub fn share_census(&mut self) -> Result<(usize, usize), NtStatus> {
        Ok(self.catalog()?.census())
    }

    /// Does this process hold a family timer (D277)? Then its timer
    /// scheduler must run even if it never sets a timer (Task 14's child
    /// entry starts it).
    pub fn has_family_timers(&self) -> bool {
        timers::has_family_timers(self)
    }

    /// The sync engine (the gateway cancels waits through it, D72).
    pub fn engine(&self) -> &sync::Engine {
        &self.engine
    }

    /// winhttp's host objects (D751's tests read its executor).
    pub fn http(&self) -> &http::Objects {
        &self.http
    }

    /// The event behind handle `h`, which must grant EVENT_MODIFY_STATE:
    /// DirectInput's SetEventNotification keeps the object, not the handle
    /// (M9 Task 30, D463).
    pub fn event_object(&self, h: Handle) -> Result<sync::SyncObject, NtStatus> {
        waits::sync_of(self, h, nt_abi::SyncKind::Event, nt_types::sync::event::MODIFY_STATE).map(|s| s.obj.clone())
    }

    /// `NtQueueApcThread` (D245): queue `apc` on the thread behind
    /// `thread`, which needs `THREAD_SET_CONTEXT`, and wake its alertable
    /// wait. The runtime has checked the routine.
    pub fn queue_user_apc(&mut self, ctx: &CallCtx, thread: Handle, apc: threads::UserApc) -> Result<(), NtStatus> {
        threads::queue_apc(self, ctx, thread, apc)
    }

    /// [`Self::queue_user_apc`] with a reserve object, whose APC's source
    /// [`Self::check_apc_reserve`] gave: one still queued is not queued again.
    /// `STATUS_INVALID_PARAMETER_2` for that is inferred from what phnt has
    /// for a completion packet (D1301).
    pub fn queue_reserved_apc(
        &mut self,
        ctx: &CallCtx,
        thread: Handle,
        source: u64,
        apc: threads::UserApc,
    ) -> Result<(), NtStatus> {
        threads::queue_reserved_apc(self, ctx, thread, source, apc)
    }

    /// `NtQueueApcThreadEx`'s `UserApcReserveHandle` (D349, apc-ex probe
    /// run r2), after the thread's own checks: NULL queues as
    /// `NtQueueApcThread` does; `QUEUE_USER_APC_FLAGS_SPECIAL_USER_APC` (1)
    /// asks for an APC that interrupts a running thread, which minwine cannot
    /// do (`STATUS_NOT_SUPPORTED`); anything else must be a reserve object
    /// for an APC (D1301), whose APC's source is given: a handle that names
    /// nothing is `STATUS_INVALID_HANDLE`, any other object or pseudo handle
    /// `STATUS_OBJECT_TYPE_MISMATCH`.
    pub fn check_apc_reserve(&mut self, ctx: &CallCtx, thread: Handle, reserve: u64) -> Result<Option<u64>, NtStatus> {
        threads::check_apc_target(self, ctx, thread)?;
        match reserve {
            0 => Ok(None),
            1 => Err(NtStatus::NOT_SUPPORTED),
            r => base::reserve::apc_source(self, Handle(r)).map(Some),
        }
    }

    /// Take the calling thread's `NtAlertResumeThread` alert (D349).
    pub fn take_kernel_alert(&mut self, ctx: &CallCtx) -> bool {
        threads::take_kernel_alert(self, ctx)
    }

    /// The typed producer API (D245): queue `apc` on thread `tid`, for a
    /// timer or a completion routine. The producer never runs it; thread
    /// `tid` does, at its next delivery point.
    pub fn queue_user_apc_to(&mut self, tid: u32, apc: threads::UserApc) -> Result<(), NtStatus> {
        threads::queue_apc_to(self, tid, apc)
    }

    /// `NtSetTimer` (D253) for the runtime, which has checked the routine:
    /// the signal state before the set and the status to return. `now` is
    /// the monotonic clock in 100 ns units, for a relative due time; the
    /// runtime wakes its scheduler afterwards.
    pub fn set_timer(
        &mut self,
        ctx: &CallCtx,
        timer: Handle,
        req: timers::SetTimer,
        now: u64,
    ) -> Result<(bool, NtStatus), NtStatus> {
        timers::set(self, ctx, timer, req, now)
    }

    /// `NtCancelTimer` (D253): the signal state, which the cancel keeps.
    pub fn cancel_timer(&mut self, timer: Handle) -> Result<bool, NtStatus> {
        timers::cancel(self, timer)
    }

    /// `NtQueryTimer` (D345) at these clock readings.
    pub fn query_timer(&mut self, timer: Handle, now_mono: u64, now_real: u64) -> Result<timers::TimerInfo, NtStatus> {
        timers::query(self, timer, now_mono, now_real)
    }

    /// `NtSetTimerResolution` (D345): this process's request; the status
    /// and the current resolution (100 ns).
    pub fn set_timer_resolution(&mut self, desired: u32, set: bool) -> (NtStatus, u32) {
        timers::set_resolution(self, desired, set)
    }

    /// `NtSetTimer2`'s and `NtCancelTimer2`'s object check (D345): an
    /// `IRTimer` with `TIMER_MODIFY_STATE`.
    pub fn check_timer2(&self, timer: Handle) -> Result<(), NtStatus> {
        timers::check_timer2(self, timer)
    }

    /// The earliest armed timer deadline per clock, in 100 ns units:
    /// (monotonic, realtime as an NT system time). The scheduler arms its
    /// host timers to them (D253).
    pub fn timer_deadlines(&mut self) -> (Option<u64>, Option<u64>) {
        timers::deadlines(self)
    }

    /// Fire every timer due at these clock readings (100 ns units; the
    /// realtime reading is an NT system time and the APCs' time argument).
    /// Deterministic: the NT layer reads no clock (D253).
    pub fn fire_due(&mut self, now_mono: u64, now_real: u64) -> timers::Fired {
        timers::fire_due(self, now_mono, now_real)
    }

    /// Arm a host timer (D254) for a runtime user with no NT timer object
    /// (window timers, winmm): `due` as `NtSetTimer` takes it (negative is
    /// relative to `now`, the monotonic clock in 100 ns units; else an
    /// absolute system time), `period` in milliseconds. `sink` runs at each
    /// expiry on the scheduler's thread; the runtime wakes the scheduler.
    pub fn set_sink_timer(&mut self, due: i64, period: u32, now: u64, sink: timers::Sink) -> timers::SinkKey {
        timers::set_sink(self, due, period, now, sink)
    }

    /// Cancel host timer `key` (D254): its sink never runs again. Whether
    /// it was armed.
    pub fn cancel_sink_timer(&mut self, key: timers::SinkKey) -> bool {
        timers::cancel_sink(self, key)
    }

    /// The calling thread's next user APC, taken off its queue (D245).
    pub fn next_user_apc(&mut self, ctx: &CallCtx) -> Option<threads::UserApc> {
        threads::next_apc(self, ctx)
    }

    /// Take the calling thread's `NtAlertThread` alert (D246): true if it
    /// was set. Its queued APCs stay queued for the next delivery point.
    pub fn take_thread_alert(&mut self, ctx: &CallCtx) -> bool {
        threads::take_alert(self, ctx)
    }

    /// An alertable `NtDelayExecution` (D245): an engine wait for nothing
    /// that a user APC or the timeout ends.
    pub fn alertable_delay(&self, ctx: &CallCtx, interval: i64) -> waits::WaitOp {
        waits::delay(self, ctx, interval)
    }

    /// `MsgWaitForMultipleObjectsEx`'s objects (M9 Task 23): resolved as
    /// `NtWaitForMultipleObjects` resolves them; the runtime appends the
    /// thread's message-queue source (D243) and runs the wait.
    pub fn message_wait(
        &self,
        ctx: &CallCtx,
        handles: &[Handle],
        all: bool,
        alertable: bool,
        timeout: Option<i64>,
    ) -> Result<waits::WaitOp, NtStatus> {
        waits::wait(self, ctx, handles, all, alertable, timeout)
    }

    /// The process thread objects.
    pub fn threads_mut(&mut self) -> &mut threads::Threads {
        &mut self.threads
    }

    /// Is a call from thread `tid` served? Not after the process's exit
    /// was recorded, and during process exit only the exiting thread's
    /// (D67, D72).
    pub fn serves(&self, tid: u32) -> bool {
        self.exit_status.is_none() && self.exiting.is_none_or(|e| e == tid)
    }

    /// The same answer as [`NtLayer::serves`], for a reader that does not
    /// hold the NT-layer lock (D323).
    pub fn serving(&self) -> Arc<Serving> {
        self.serving.clone()
    }

    /// Record the process's exit status: from now on nothing is served.
    pub(crate) fn record_exit(&mut self, code: u32) {
        self.exit_status = Some(code);
        self.serving.exited();
    }

    /// Process setup: the process's pointer-encoding cookie, made by the
    /// NT layer before the guest starts (D65). Not reachable from guest
    /// calls.
    pub fn set_cookie(&mut self, cookie: u32) {
        self.cookie = cookie;
    }

    /// Process setup: whether the process token is an elevated one (D1138).
    /// Not reachable from guest calls.
    pub fn set_elevated(&mut self, elevated: bool) {
        self.elevated = elevated;
        tokens::forget(self);
    }

    /// Whether the process token is an elevated one (D1138).
    pub fn elevated(&self) -> bool {
        self.elevated
    }

    /// Process setup: the main image's path as the guest sees it (D543),
    /// also written to the family's member table for other processes. Not
    /// reachable from guest calls.
    pub fn set_image_path(&mut self, path: &str) {
        self.image_path = path.encode_utf16().collect();
        if let Some(f) = self.engine.family() {
            f.set_image_path(&self.image_path);
        }
    }

    /// Process setup: what the main image says of itself, at its address, and
    /// the command line (D1645). Not reachable from guest calls.
    pub fn set_image_information(&mut self, image: nt_types::abi::SectionImageInformation, command_line: &str) {
        self.image_information = Some(image);
        self.command_line = command_line.encode_utf16().collect();
    }

    /// Process setup of a 32-bit process: its PEB32, for
    /// `ProcessWow64Information` here and in other processes (D1152). Not
    /// reachable from guest calls.
    pub fn set_wow64_peb(&mut self, peb32: u32) {
        self.wow64_peb = peb32;
        if let Some(f) = self.engine.family() {
            f.set_wow64_peb(peb32);
        }
    }

    /// Where `MinwineLog` messages go (the host's stderr by default).
    pub fn set_diagnostics(&mut self, d: Diagnostics) {
        self.diagnostics = d;
    }

    /// Where `\Device\CNG`'s random bytes come from (the host's `getrandom`
    /// by default; tests install failing sources, D575 item 7).
    pub fn set_entropy_source(&mut self, source: Arc<dyn cng::EntropySource>) {
        self.entropy = source;
    }

    /// Where HID collections come from (D942): none by default; the
    /// runtime installs the host's hidraw devices or a test script.
    pub fn set_hid_backend(&mut self, backend: Arc<dyn hid::Backend>) {
        self.hid.set_backend(backend);
    }

    /// Where `\Device\TPM`'s host files are (D955): the host's
    /// ([`sys::tpm::Paths::host`]), a test's, or none (no TPM, the
    /// default).
    pub fn set_tpm_paths(&mut self, paths: Option<sys::tpm::Paths>) {
        self.tpm.set_paths(paths);
    }

    /// The XInput twin rule's state (D943), shared with the pads' model.
    pub fn hid_twins(&self) -> Arc<hid::Twins> {
        self.hid.twins()
    }

    /// The exit status recorded by `NtTerminateProcess`, if any.
    pub fn exit_status(&self) -> Option<u32> {
        self.exit_status
    }

    pub fn handles(&self) -> &HandleTable {
        &self.handles
    }

    /// The guest-visible process id (`ClientId.UniqueProcess`).
    pub fn process_id(&self) -> u64 {
        self.process_id
    }

    /// The guest-visible id of the main thread.
    pub fn main_thread_id(&self) -> u64 {
        self.main_thread_id
    }

    /// Typed setup, without bootstrap serialization or guessed handles.
    /// Where the processors' layout comes from (D777, D1072): the runtime
    /// installs the host's, before the first query.
    pub fn set_topology_source(&mut self, source: topology::Source) {
        self.topology.source = source;
    }

    /// The processors' layout, read at the first call: the source's, else
    /// the processor count alone.
    pub fn topology(&self) -> &topology::Topology {
        self.topology.get(self.system.number_of_processors)
    }

    /// The file namespace, shared: its host work needs no NT-layer lock
    /// (D1043).
    pub fn vfs(&self) -> Arc<Vfs> {
        self.vfs.clone()
    }

    pub fn startup_info(&self) -> StartupInfo {
        StartupInfo {
            main_thread: CallCtx { pid: self.process_id as u32, tid: self.main_thread_id as u32 },
            number_of_processors: self.system.number_of_processors,
            std_handles: self.std_handles,
            console: self.console.is_some(),
        }
    }

    /// Publish the host-built PEB once; shared with the transitional wire call.
    pub fn register_process(&mut self, peb: u64) -> Result<(), NtStatus> {
        if self.started {
            return Err(NtStatus::ACCESS_DENIED);
        }
        self.started = true;
        self.peb = peb;
        Ok(())
    }

    /// How other threads stop thread `tid` (D1106): its park state, with its
    /// start registers, before it starts; and its TEB, which its creator may
    /// ask for as soon as it has the handle.
    pub fn set_thread_park(&mut self, tid: u32, teb: u64, park: Arc<sys::park::ParkState>) {
        threads::set_park(self, tid, teb, park);
    }

    /// Thread `tid`, which another thread ended (D1106), has left guest code
    /// for good; called on its own host thread. `None` if it had exited, or
    /// nobody ended it.
    pub fn finish_killed_thread(&mut self, tid: u32) -> Option<NtReply> {
        threads::control::finish_killed(self, tid)
    }

    /// The registered thread `tid`'s initial context (D792), which
    /// `NtGetContextThread` reports until it starts.
    pub fn set_start_context(&mut self, tid: u32, context: &nt_types::abi::Context) {
        threads::set_start_context(self, tid, context);
    }

    /// The context thread `tid` starts with, if `NtSetContextThread`
    /// changed it before the thread passed its start gate (D792).
    pub fn take_start_context(&mut self, tid: u32) -> Option<nt_types::abi::Context> {
        threads::take_start_context(self, tid)
    }

    /// Register a thread from host setup, without guest-memory outputs.
    pub fn register_thread(
        &mut self,
        access: u32,
        attributes: u32,
        flags: u32,
        start: u64,
    ) -> Result<ThreadRegistration, NtStatus> {
        threads::register(self, access, attributes, flags, start)
    }

    /// Roll back host creation before the new thread starts, regardless of
    /// the access rights of its guest handle.
    pub fn abort_thread(&mut self, thread: ThreadRegistration, code: u32) -> Result<(), NtStatus> {
        threads::abort(self, thread, code)
    }

    /// The PEB registered by host setup (0 before it).
    pub fn peb(&self) -> u64 {
        self.peb
    }

    /// `NtClose` from the host: a handle the host made for itself and no
    /// longer needs (a control event's thread, D654 item 4).
    /// The id of the thread behind `h` (a pseudo handle or a thread
    /// handle of this process), for diagnostics (D820).
    pub fn thread_id_of(&self, ctx: &CallCtx, h: Handle) -> Option<u32> {
        threads::tid_of(self, ctx, h, 0).ok()
    }

    pub fn close_handle(&mut self, h: Handle) -> Result<(), NtStatus> {
        self.close(h).map(drop)
    }

    /// Close a handle the guest never received (see
    /// `nt_abi::Completion::orphan`).
    pub fn close_orphan(&mut self, h: Handle) {
        if let Ok(e) = self.handles.remove(h)
            && let Object::Thread(t) = &e.object
        {
            threads::orphaned(self, t, h);
        }
    }

    /// Run the handler for one request, blocking in place if it
    /// must (tests; the gateways use [`NtLayer::dispatch`]). A transfer
    /// longer than one round (D985) needs [`NtLayer::handle_in`].
    pub fn handle(&mut self, ctx: &CallCtx, req: NtRequest) -> NtReply {
        self.handle_in(ctx, req, &guest_mem::VecMemory::new())
    }

    /// [`NtLayer::handle`] whose blocking transfers move their earlier
    /// rounds through `mem` (D985).
    pub fn handle_in(&mut self, ctx: &CallCtx, req: NtRequest, mem: &dyn guest_mem::GuestMemory) -> NtReply {
        match self.dispatch(ctx, req) {
            Handled::Reply(r) => r,
            Handled::Block(b) => match b.run_with(&mut |h| self.hand_off(ctx, h), mem) {
                Unblocked::Reply(r) => r,
                Unblocked::Retry(req) => self.handle_in(ctx, req, mem),
                Unblocked::Cancelled => NtReply::Status(NtStatus::THREAD_IS_TERMINATING),
                Unblocked::Finish(f) => self.finish(ctx, f),
                Unblocked::Io(c) => self.complete_io_recorded(ctx, c),
                Unblocked::Transfer(t) => {
                    let mut recorder = pending::Recorder::default();
                    match self.complete_transfer(ctx, t, &mut recorder) {
                        Some(status) => NtReply::Out { status, outputs: recorder.outputs },
                        None => NtReply::Status(NtStatus::THREAD_IS_TERMINATING),
                    }
                }
            },
        }
    }

    /// The pending read and write requests (D255).
    pub fn requests(&self) -> &pending::Requests {
        &self.pending
    }

    /// The most one round of a read or write stages (D985); the gateway sets
    /// it to `Limits::max_io_len`.
    pub fn set_io_round(&mut self, round: usize) {
        self.pending.set_round(round);
    }

    /// May an executor move a round of request `id` (D985) between its
    /// staging and guest memory now? Only while it is submitted, the
    /// process's shutdown has not committed and the process serves its
    /// initiator, as a publication would not be suppressed (D72).
    pub fn io_round(&self, id: pending::RequestId) -> Result<(), NtStatus> {
        match self.pending.get(id) {
            Some(r)
                if r.state() == pending::State::Submitted
                    && !self.pending.is_closed()
                    && r.has_memory()
                    && self.serves(r.initiator().tid) =>
            {
                Ok(())
            }
            _ => Err(NtStatus::THREAD_IS_TERMINATING),
        }
    }

    /// Whether asynchronous regular-file reads are tried on the calling
    /// thread first (D392); on by default. Tests of the executor turn it
    /// off so that their cached reads still reach it.
    pub fn set_try_cached_reads(&mut self, on: bool) {
        self.try_cached_reads = on;
    }

    /// Install how `ThreadZeroTlsCell` reaches the threads' TLS cells
    /// (D1216); without it the class is `STATUS_NOT_IMPLEMENTED`.
    pub fn set_tls_cells(&mut self, cells: Arc<dyn threads::TlsCells>) {
        self.tls_cells = Some(cells);
    }

    /// Install the executor of asynchronous requests (D257).
    pub fn set_executor(&mut self, executor: Arc<dyn pending::Executor>) {
        self.executor = Some(executor);
    }

    /// Give process-local events and semaphores created from now on a
    /// guest-side fast path through `arena` (D421), and mirror the handle
    /// table into it. Once only; a second arena is refused.
    pub fn attach_fast_sync(&mut self, arena: Arc<fastsync::Arena>) -> Result<(), NtStatus> {
        self.engine.set_fast_arena(arena.clone()).map_err(|_| NtStatus::INVALID_PARAMETER)?;
        self.handles.attach_fast(arena);
        Ok(())
    }

    /// A pipe end's completion in Windows' terms (D282): an executor's end
    /// of file is `STATUS_PIPE_BROKEN`, a write's broken pipe
    /// `STATUS_PIPE_CLOSING`.
    fn pipe_completion(&self, mut c: pending::Completion) -> pending::Completion {
        if let Some(r) = self.pending.get(c.id)
            && let Some(f) = pipes::end_of(r.file())
        {
            c.result = pipes::completion_result(f, c.result, r.is_read(), r.is_listen());
        }
        // A notify request cancelled by its handle's close (D297).
        if let Some(r) = self.pending.get(c.id)
            && let Object::File(f) = r.file()
            && f.is_dir
        {
            c.result = dirnotify::completion_result(f, c.result);
        }
        c
    }

    /// An executor's terminal completion of a request whose call has
    /// returned (D257): published under this lock through `out` (guarded
    /// guest copies), in D255's order, then retired, unless a cancel of it
    /// is still outstanding. A stale or repeated completion is refused and
    /// changes nothing. A request its calling thread waits for (D361) is
    /// not published here: the completion goes to that thread, which
    /// publishes it ([`NtLayer::complete_io`]); the report then says
    /// nothing was written.
    pub fn complete_request(
        &mut self,
        c: pending::Completion,
        out: &mut dyn pending::CopyOut,
    ) -> Result<pending::Report, pending::IoError> {
        let id = c.id;
        if let Some(waiter) = self.pending.take_waiter(id) {
            let status = match c.result {
                Ok((s, _)) | Err(s) => s,
            };
            waiter.deliver(c);
            return Ok(pending::Report {
                status,
                copy: pending::CopyOutcome::NotWritten,
                suppressed: false,
                event: false,
                apc: None,
                port: None,
            });
        }
        if let Some((s, call, pended)) = sockets::overlapped::of(self, id) {
            // A socket's call (D1657): its socket first, and the next call of
            // its direction once the program knows.
            let mut c = c;
            sockets::overlapped::ended(&s, &call, pended, &mut c.result);
            let report = self.publish_request(c, out)?;
            if pended && let Some(refused) = sockets::overlapped::left(self, id, &s, &call) {
                let _ = self.complete_request(refused, out);
            }
            return Ok(report);
        }
        let c = self.pipe_completion(c);
        self.publish_request(c, out)
    }

    /// Publish and retire.
    fn publish_request(
        &mut self,
        c: pending::Completion,
        out: &mut dyn pending::CopyOut,
    ) -> Result<pending::Report, pending::IoError> {
        let id = c.id;
        self.pending.complete(c)?;
        let initiator = self.pending.get(id).map(pending::Request::initiator);
        let suppress = !initiator.is_some_and(|i| self.serves(i.tid));
        let NtLayer { pending, engine, threads, .. } = self;
        let report = pending.publish(id, suppress, out, &mut LayerNotify { engine, threads })?;
        let _ = pending.retire(id);
        Ok(report)
    }

    /// The host's devices' in-memory registry keys (D825, D845): each
    /// monitor's `Device Parameters` with its `EDID`, and each display
    /// adapter's class key, which only this process's own reads see. `keys`
    /// runs at the first open of a name that can be one (D1062).
    pub fn set_device_keys(
        &mut self,
        keys: impl FnOnce(&mut registry::Registry) -> Vec<registry::DeviceKey> + Send + 'static,
    ) {
        self.registry.set_device_keys(keys);
    }

    /// Hide `C:\Windows\System32` file names from the process (D848): a
    /// vendor's driver DLLs on a host without that vendor's card, among
    /// `candidates` ([`Vfs::hide_system32`]).
    pub fn hide_system32_files(
        &mut self,
        candidates: Vec<String>,
        decide: impl Fn() -> Vec<String> + Send + Sync + 'static,
    ) {
        // At set-up, before any guest thread runs: no path query holds a
        // clone of the namespace yet.
        let vfs = Arc::get_mut(&mut self.vfs).expect("hidden names are set before the guest runs");
        vfs.hide_system32(candidates, decide);
    }

    /// Publish the registry notifications that changes completed (D306),
    /// under this lock, through `out`; the gateway calls it after every
    /// dispatch, so a process's own change has signalled its waiters when
    /// the changing call returns.
    pub fn publish_registry(&mut self, out: &mut dyn pending::CopyOut) {
        for (id, status) in self.registry.take_ready() {
            let c = pending::Completion { id, result: Ok((status, 0)), staging: Vec::new() };
            if self.pending.complete(c).is_err() {
                continue;
            }
            let initiator = self.pending.get(id).map(pending::Request::initiator);
            let suppress = !initiator.is_some_and(|i| self.serves(i.tid));
            let NtLayer { pending, engine, threads, .. } = self;
            if pending.publish(id, suppress, out, &mut LayerNotify { engine, threads }).is_ok() {
                let _ = pending.retire(id);
            }
        }
    }

    /// Another process may have changed the registry: catch up and
    /// complete what it matches (the watcher thread, D306). The sequence
    /// each store hive was delivered up to, `None` for a hive left behind
    /// (D873).
    pub fn poll_registry(&mut self) -> [Option<u64>; 3] {
        self.registry.check()
    }

    /// The store whose change counter the watcher thread sleeps on, once a
    /// notification has been armed (D306).
    pub fn registry_watch(&self) -> Option<Arc<::registry::Store>> {
        if self.registry.watcher_wanted { self.registry.opened_store().cloned() } else { None }
    }

    /// A cancel operation's own completion (D255, D257): `found` if the
    /// executor reached the operation. `Ok(true)` if that retired the
    /// request (it was already published).
    pub fn cancel_completed(&mut self, ticket: pending::CancelTicket, found: bool) -> Result<bool, pending::IoError> {
        self.pending.cancel_done(ticket, found)
    }

    /// A thread's stack, the guest memory of `range`, is about to be freed: no
    /// request writes there from now on (D1415).
    pub fn memory_gone(&mut self, range: std::ops::Range<u64>) {
        let outcomes = self.pending.memory_gone(range);
        self.send_cancels(&outcomes);
    }

    /// Hand cancel tickets to the executor (D258); a ticket it cannot take
    /// completes as not found, so the request can still retire.
    pub(crate) fn send_cancels(&mut self, outcomes: &[(pending::RequestId, pending::CancelOutcome)]) {
        for (id, outcome) in outcomes {
            match outcome {
                pending::CancelOutcome::Requested(ticket) => {
                    // A console read waits on its own thread (D652 item 3):
                    // the ticket reaches it there, and it ends cancelled.
                    let console = match self.pending.get(*id).map(pending::Request::file) {
                        Some(Object::Console(console::ConsoleHandle { console: Some(c), .. })) => Some(c.clone()),
                        _ => None,
                    };
                    if let Some(c) = console {
                        c.cancel_read(*id);
                        let _ = self.pending.cancel_done(*ticket, true);
                        continue;
                    }
                    if sockets::overlapped::cancel_waiting(self, *id) {
                        let _ = self.pending.cancel_done(*ticket, true);
                        continue;
                    }
                    let sent = self.executor.as_ref().is_some_and(|e| e.cancel(*ticket));
                    if !sent {
                        let _ = self.pending.cancel_done(*ticket, false);
                    }
                }
                pending::CancelOutcome::Cancelled => {
                    // Never submitted: it ends now, with no transfer and no
                    // guest write (an immediate failure, D255).
                    let NtLayer { pending, engine, threads, .. } = self;
                    let mut none = pending::Recorder::default();
                    if pending.publish(*id, false, &mut none, &mut LayerNotify { engine, threads }).is_ok() {
                        let _ = pending.retire(*id);
                    }
                }
                _ => {}
            }
        }
    }

    /// Typed host setup (D93): `file`, a host file or pipe the runtime
    /// opened, as a file object with these create `options` and `access`.
    /// Without `FILE_SYNCHRONOUS_IO_*` it is an asynchronous file object
    /// (D260), with its own event; tests of the reactor use this for host
    /// pipes (a guest's anonymous pipes are `pipes`' objects, D282).
    pub fn insert_host_file(
        &mut self,
        file: std::fs::File,
        name: &str,
        options: u32,
        access: u32,
    ) -> Result<Handle, NtStatus> {
        let path = NtPath::File { root: vfs::Root::C, components: vec![name.into()], trailing_separator: false };
        let mut object = FileObject::new(file, path, false, options, None);
        object.opened_access = access;
        if options & (opt::FILE_SYNCHRONOUS_IO_ALERT | opt::FILE_SYNCHRONOUS_IO_NONALERT) == 0 {
            object.signal = Some(self.file_signal()?);
        }
        self.handles.insert(Object::File(Arc::new(object)), Access(access))
    }

    /// A new asynchronous file object's own event (D260): a notification
    /// event, not signalled.
    fn file_signal(&self) -> Result<sync::SyncObject, NtStatus> {
        sync::SyncBackend::create_event(&self.engine, true, false).map_err(|_| NtStatus::INSUFFICIENT_RESOURCES)
    }

    /// Give a waited request (D361) its calling thread could not complete
    /// without waiting to the executor, under this lock. A thread no longer
    /// served gets its request back cancelled.
    pub fn hand_off(&mut self, ctx: &CallCtx, h: files::HandOff) -> files::IoWait {
        if !self.serves(ctx.tid) {
            return h.cancelled();
        }
        files::hand_off(self, h)
    }

    /// Submit a prepared request: its event is reset now (D255).
    pub(crate) fn submit_request(&mut self, id: pending::RequestId) -> pending::Job {
        let NtLayer { pending, engine, threads, .. } = self;
        pending.submit(id, &mut LayerNotify { engine, threads }).expect("a request prepared under this lock")
    }

    /// Publish a read or write request's terminal completion under the
    /// NT-layer lock (D255), copying to the guest through `out`, and retire
    /// it. The status the calling thread returns, or `None` if the process
    /// no longer serves it (nothing was written to the guest, D72).
    pub fn complete_io(
        &mut self,
        ctx: &CallCtx,
        c: pending::Completion,
        out: &mut dyn pending::CopyOut,
    ) -> Option<NtStatus> {
        let id = c.id;
        let initiator = self.pending.get(id).map(pending::Request::initiator);
        let mut c = self.pipe_completion(c);
        if let Some((s, call, pended)) = sockets::overlapped::of(self, id) {
            sockets::overlapped::ended(&s, &call, pended, &mut c.result);
        }
        if self.pending.complete(c).is_err() {
            // Not a live submitted request: nothing to publish.
            return self.serves(ctx.tid).then_some(NtStatus::INTERNAL_ERROR);
        }
        let suppress = !initiator.is_some_and(|i| self.serves(i.tid));
        let NtLayer { pending, engine, threads, .. } = self;
        let report = pending.publish(id, suppress, out, &mut LayerNotify { engine, threads }).ok()?;
        let _ = pending.retire(id);
        (!report.suppressed && self.serves(ctx.tid)).then_some(report.status)
    }

    /// The process's byte-range lock table, for [`files::FastIo::run`] (fixed
    /// for the NT layer's life).
    pub fn locks_table(&self) -> Arc<locks::Locks> {
        self.locks.clone()
    }

    /// A synchronous transfer the gateway can run without a decoded request
    /// (D312), or `None`: the call then takes the ordinary path.
    pub fn fast_io(&mut self, ctx: &CallCtx, t: &nt_abi::Transfer, byte_offset: Option<i64>) -> Option<files::FastIo> {
        if !self.serves(ctx.tid) {
            return None;
        }
        files::fast_io(self, t, byte_offset)
    }

    /// Publish a synchronous transfer's outcome (D312) as
    /// [`NtLayer::complete_io`] publishes a request's: a read's data, then
    /// the `IO_STATUS_BLOCK`, unless the process no longer serves the
    /// thread or its shutdown committed (`None`: nothing is written).
    pub fn complete_transfer(
        &mut self,
        ctx: &CallCtx,
        t: files::Transfer,
        out: &mut dyn pending::CopyOut,
    ) -> Option<NtStatus> {
        if !self.serves(ctx.tid) || self.pending.is_closed() {
            return None;
        }
        Some(t.publish(out))
    }

    /// [`NtLayer::complete_io`] for callers with no guest memory (tests,
    /// [`NtLayer::handle`]): the guest copies are recorded and returned in
    /// order as the reply's outputs, for `nt_abi::complete` to write.
    pub fn complete_io_recorded(&mut self, ctx: &CallCtx, c: pending::Completion) -> NtReply {
        let mut recorder = pending::Recorder::default();
        match self.complete_io(ctx, c, &mut recorder) {
            Some(status) => NtReply::Out { status, outputs: recorder.outputs },
            None => NtReply::Status(NtStatus::THREAD_IS_TERMINATING),
        }
    }

    /// Finish a blocking call under the NT-layer lock (the gateway relocks
    /// and checks [`NtLayer::serves`] first).
    pub fn finish(&mut self, ctx: &CallCtx, f: Finish) -> NtReply {
        match f {
            Finish::Section(prepared) => sections::finish(self, prepared),
            Finish::Accept(a) => sockets::finish_accept(self, a),
            Finish::Stat(s) => files::finish_attributes(self, s).unwrap_or_else(NtReply::Status),
            Finish::Debug(f) => debug::finish(self, ctx, f).unwrap_or_else(NtReply::Status),
        }
    }

    /// `NtMapViewOfSection`'s section checks (D170 steps 2 to 7), for the
    /// runtime, which maps the view without this lock.
    pub fn view_grant(
        &self,
        section: Handle,
        inherit: u32,
        allocation_type: u32,
        protect: u32,
    ) -> Result<sections::ViewGrant, NtStatus> {
        sections::view_grant(self, section, inherit, allocation_type, protect)
    }

    /// Run the handler for one request. A call that must block
    /// comes back as [`Handled::Block`], to run without the NT-layer lock.
    pub fn dispatch(&mut self, ctx: &CallCtx, req: NtRequest) -> Handled {
        if let NtRequest::CreateFile(cf) = req {
            return Handled::Reply(self.create_file(ctx, cf).unwrap_or_else(NtReply::Status));
        }
        // The registry (D305 to D308).
        if let NtRequest::Key(r) = req {
            return Handled::Reply(registry::calls::dispatch(self, ctx, r).unwrap_or_else(NtReply::Status));
        }
        // A thread of a process this one debugs (D1326).
        if !self.debug_objects.is_empty()
            && let Some(h) = debug::intercept(self, &req)
        {
            return h;
        }
        let blocking = match &req {
            NtRequest::Wait { handles, all, alertable, timeout } => {
                if *timeout == Some(0)
                    && let Some(r) = waits::poll(self, ctx, handles, *all, *alertable)
                {
                    return Handled::Reply(r);
                }
                Some(waits::wait(self, ctx, handles, *all, *alertable, *timeout).map(Blocking::Wait))
            }
            NtRequest::SignalAndWait { signal, wait, alertable, timeout } => {
                Some(waits::signal_and_wait(self, ctx, *signal, *wait, *alertable, *timeout).map(Blocking::Wait))
            }
            NtRequest::ThreadStart { teb } => Some(threads::start(self, ctx, *teb).map(Blocking::Start)),
            NtRequest::RemoveIoCompletion { port, outputs, max, timeout, alertable } => {
                Some(ports::remove(self, ctx, *port, *outputs, *max, *timeout, *alertable).map(Blocking::Remove))
            }
            // Acquisition and waiting run without this lock (D95, D289).
            NtRequest::LockFile { .. } => {
                return match locks::prepare(self, ctx, req) {
                    Ok(op) => Handled::Block(Blocking::Lock(op)),
                    Err(s) => Handled::Reply(NtReply::Status(s)),
                };
            }
            _ => None,
        };
        match blocking {
            Some(Ok(b)) => return Handled::Block(b),
            Some(Err(s)) => return Handled::Reply(NtReply::Status(s)),
            None => {}
        }
        let r = match req {
            NtRequest::Key(_) => unreachable!("dispatched above"),
            NtRequest::TerminateProcess { process, exit_status } => self.terminate_process(ctx, process, exit_status),
            req @ (NtRequest::WriteFile { .. } | NtRequest::ReadFile { .. }) => {
                return match files::prepare_data(self, ctx, req) {
                    Ok(files::Prepared::Block(op)) => Handled::Block(Blocking::Io(op)),
                    // The executor has it (D257): the outcome comes by
                    // publication.
                    Ok(files::Prepared::Pending) => Handled::Reply(NtReply::Status(NtStatus::PENDING)),
                    Err(s) => Handled::Reply(NtReply::Status(s)),
                };
            }
            // Directory change notifications (D297): recorded changes now,
            // else a request on the reactor or the calling thread.
            NtRequest::NotifyChangeDirectoryFile {
                file,
                notify,
                io_status,
                buffer,
                length,
                filter,
                watch_tree,
                class,
            } => {
                let prepared = dirnotify::prepare(
                    self,
                    ctx,
                    file,
                    notify,
                    io_status,
                    buffer.addr(),
                    length,
                    filter,
                    watch_tree,
                    class,
                );
                return match prepared {
                    Ok(files::Prepared::Block(op)) => Handled::Block(Blocking::Io(op)),
                    Ok(files::Prepared::Pending) => Handled::Reply(NtReply::Status(NtStatus::PENDING)),
                    Err(s) => Handled::Reply(NtReply::Status(s)),
                };
            }
            // Named pipes (D284): a listen can wait for a client, a wait for
            // an instance; neither waits under this lock.
            NtRequest::FsControlFile {
                file, notify, io_status, code: nt_types::file::pipe::FSCTL_PIPE_LISTEN, ..
            } => {
                return match files::prepare_listen(self, ctx, file, notify, io_status) {
                    Ok(files::Prepared::Block(op)) => Handled::Block(Blocking::Io(op)),
                    Ok(files::Prepared::Pending) => Handled::Reply(NtReply::Status(NtStatus::PENDING)),
                    Err(s) => Handled::Reply(NtReply::Status(s)),
                };
            }
            NtRequest::FsControlFile {
                file,
                notify,
                io_status,
                code: nt_types::file::pipe::FSCTL_PIPE_WAIT,
                input,
                ..
            } => {
                if notify.event != Handle::NULL || notify.apc_routine != 0 {
                    return Handled::Reply(NtReply::Status(NtStatus::NOT_IMPLEMENTED));
                }
                return match named::prepare_wait(self, file, &input, io_status) {
                    Ok(Ok(w)) => Handled::Block(Blocking::PipeWait(w)),
                    Ok(Err(reply)) => Handled::Reply(reply),
                    Err(s) => Handled::Reply(NtReply::Status(s)),
                };
            }
            NtRequest::FsControlFile {
                file, io_status, code: nt_types::file::pipe::FSCTL_PIPE_IMPERSONATE, ..
            } => {
                return Handled::Reply(pipes::impersonate(self, ctx, file, io_status).unwrap_or_else(NtReply::Status));
            }
            // The control codes of a file (D302): checked here, run without
            // this lock.
            req @ NtRequest::FsControlFile { file, .. } if fsctl::serves(self, file) => {
                return match fsctl::prepare(self, ctx, req) {
                    Ok(files::Prepared::Block(op)) => Handled::Block(Blocking::Io(op)),
                    Ok(files::Prepared::Pending) => Handled::Reply(NtReply::Status(NtStatus::PENDING)),
                    Err(s) => Handled::Reply(NtReply::Status(s)),
                };
            }
            // The console's private call (D651): a title's terminal write
            // runs without this lock.
            NtRequest::Console { handle, op, input, output, output_length, return_length } => {
                return match console::request(self, ctx, handle, op, &input, output, output_length, return_length) {
                    Ok(console::Done::Reply(r)) => Handled::Reply(r),
                    Ok(console::Done::Write(w)) => Handled::Block(Blocking::Console(w)),
                    Ok(console::Done::Read(op)) => Handled::Block(Blocking::Io(op)),
                    Err(s) => Handled::Reply(NtReply::Status(s)),
                };
            }
            // ws2_32's private call (D749): a wait for readiness and the
            // resolver run without this lock.
            NtRequest::Socket { handle, op, input, output, output_length, return_length } => {
                return match sockets::request(self, ctx, handle, op, input, output, output_length, return_length) {
                    Ok(sockets::Done::Reply(r)) => Handled::Reply(r),
                    Ok(sockets::Done::Block(w)) => Handled::Block(Blocking::Socket(w)),
                    Err(s) => Handled::Reply(NtReply::Status(s)),
                };
            }
            // winhttp's private call (D750): a request's network work runs
            // without this lock.
            NtRequest::Http { object, op, input, output, output_length, return_length } => {
                return match http::request(self, ctx, object, op, input, output, output_length, return_length) {
                    Ok(http::Done::Reply(r)) => Handled::Reply(r),
                    Ok(http::Done::Block(w)) => Handled::Block(Blocking::Http(w)),
                    Err(s) => Handled::Reply(NtReply::Status(s)),
                };
            }
            // msi.dll's package reads (D921), under this lock.
            NtRequest::Msi { package, op, input, output, output_length, return_length } => {
                return Handled::Reply(
                    msi::request(self, package, op, &input, output, output_length, return_length)
                        .unwrap_or_else(NtReply::Status),
                );
            }
            // `NtDeviceIoControlFile` (D575): `\Device\CNG`'s random bytes
            // run without this lock; every other answer is a refusal.
            // An overlapped call of a socket (D1657).
            NtRequest::DeviceIoControlFile {
                file,
                notify,
                io_status,
                code: nt_types::socket::TRANSFER,
                input,
                output_data,
                ..
            } => {
                let p = sockets::overlapped::prepare(self, ctx, file, notify, io_status.addr(), &input, output_data);
                return match p {
                    Ok(files::Prepared::Block(op)) => Handled::Block(Blocking::Io(op)),
                    Ok(files::Prepared::Pending) => Handled::Reply(NtReply::Status(NtStatus::PENDING)),
                    Err(s) => Handled::Reply(NtReply::Status(s)),
                };
            }
            req @ NtRequest::DeviceIoControlFile { .. } => {
                // A HID collection's codes (D942).
                // The host TPM's codes (D955).
                let prepared = if hid::serves(self, &req) {
                    hid::prepare(self, ctx, req)
                } else if tpm::serves(self, &req) {
                    tpm::prepare(self, ctx, req)
                } else if serial::serves(self, &req) {
                    // A serial port's codes (D1305).
                    serial::prepare_control(self, ctx, req)
                } else {
                    cng::prepare(self, ctx, req)
                };
                return match prepared {
                    Ok(files::Prepared::Block(op)) => Handled::Block(Blocking::Io(op)),
                    Ok(files::Prepared::Pending) => Handled::Reply(NtReply::Status(NtStatus::PENDING)),
                    Err(s) => Handled::Reply(NtReply::Status(s)),
                };
            }
            req @ NtRequest::FlushBuffersFile { file, io_status } => {
                // A file's flush waits on the executor (D361).
                match files::prepare_flush(self, ctx, file, io_status) {
                    Ok(Some(w)) => return Handled::Block(Blocking::IoWait(w)),
                    Ok(None) => {}
                    Err(s) => return Handled::Reply(NtReply::Status(s)),
                }
                return match files::prepare_io(self, req) {
                    Ok(op) => Handled::Block(Blocking::Io(op)),
                    Err(s) => Handled::Reply(NtReply::Status(s)),
                };
            }
            req @ NtRequest::SetInformationFile {
                class:
                    info_class::FILE_POSITION_INFORMATION
                    | info_class::FILE_END_OF_FILE_INFORMATION
                    | info_class::FILE_ALLOCATION_INFORMATION,
                ..
            } => {
                return match files::prepare_io(self, req) {
                    Ok(op) => Handled::Block(Blocking::Io(op)),
                    Err(s) => Handled::Reply(NtReply::Status(s)),
                };
            }
            NtRequest::CreateFile(_) => unreachable!("handled above"),
            NtRequest::Close { handle } => {
                return match self.close(handle) {
                    Ok(Some(io)) => Handled::Block(Blocking::Close(io)),
                    Ok(None) => Handled::Reply(NtReply::Status(NtStatus::SUCCESS)),
                    Err(s) => Handled::Reply(NtReply::Status(s)),
                };
            }
            NtRequest::QueryInformationFile { file, io_status, buffer, length, class } => {
                files::query_information(self, file, class, length, buffer.addr())
                    .map(|(status, data)| NtReply::io_data(status, buffer, data, io_status))
            }
            NtRequest::SetInformationFile { file, io_status, data, class } => {
                files::set_information(self, ctx, file, class, &data)
                    .map(|()| NtReply::io(NtStatus::SUCCESS, 0, io_status))
            }
            // The host lookup runs without this lock.
            NtRequest::QueryAttributesFile { object, info, full } => {
                return match self.query_attributes(ctx, &object, info.addr(), full) {
                    Ok(op) => Handled::Block(Blocking::Stat(op)),
                    Err(s) => Handled::Reply(NtReply::Status(s)),
                };
            }
            NtRequest::QueryDirectoryFile {
                file,
                io_status,
                buffer,
                length,
                class,
                single_entry,
                file_name,
                restart_scan,
            } => files::query_directory(self, file, class, length, single_entry, file_name.as_deref(), restart_scan)
                .map(|(status, data)| NtReply::io_data(status, buffer, data, io_status)),
            NtRequest::DeleteFile { object } => {
                self.delete_file(ctx, &object).map(|()| NtReply::Status(NtStatus::SUCCESS))
            }
            NtRequest::QueryVolumeInformationFile { file, io_status, buffer, length, class } => {
                files::query_volume(self, file, class, length, buffer.addr())
                    .map(|(status, data)| NtReply::io_data(status, buffer, data, io_status))
            }
            NtRequest::DuplicateObject {
                source_process,
                source,
                target_process,
                target_out,
                access,
                attributes,
                options,
            } => objects::duplicate(
                self,
                ctx,
                source_process,
                source,
                target_process,
                target_out,
                access,
                attributes,
                options,
            ),
            NtRequest::QueryObject { handle, class, buffer, length, return_length } => {
                objects::query(self, ctx, handle, class, length, buffer.addr()).map(|(status, data, needed)| {
                    let mut outputs = Vec::new();
                    if !data.is_empty() {
                        outputs.push(Output::new(buffer.addr(), data));
                    }
                    if let Some(rl) = return_length {
                        outputs.push(Output::u32(rl, needed));
                    }
                    NtReply::Out { status, outputs }
                })
            }
            NtRequest::SetInformationObject { handle, class, data } => {
                objects::set(self, handle, class, &data).map(|()| NtReply::Status(NtStatus::SUCCESS))
            }
            NtRequest::LockFile { .. }
            | NtRequest::Wait { .. }
            | NtRequest::SignalAndWait { .. }
            | NtRequest::ThreadStart { .. }
            | NtRequest::RemoveIoCompletion { .. } => unreachable!("dispatched above"),
            NtRequest::CreateIoCompletion { handle_out, access, object, concurrency } => {
                ports::create(self, handle_out, access, object.as_ref(), concurrency)
            }
            // Keyed events (D978): a wait or release that finds no partner
            // blocks without this lock.
            NtRequest::CreateKeyedEvent { handle_out, access, object } => {
                keyed::create(self, handle_out, access, object.as_ref())
            }
            NtRequest::OpenKeyedEvent { handle_out, access, object } => keyed::open(self, handle_out, access, &object),
            NtRequest::KeyedEvent { release, handle, key, alertable, timeout } => {
                return match keyed::prepare(self, ctx, release, handle, key, alertable, timeout) {
                    Ok(keyed::Prepared::Paired) => Handled::Reply(NtReply::Status(NtStatus::SUCCESS)),
                    Ok(keyed::Prepared::Block(op)) => Handled::Block(Blocking::Keyed(op)),
                    Err(s) => Handled::Reply(NtReply::Status(s)),
                };
            }
            NtRequest::OpenIoCompletion { handle_out, access, object } => {
                ports::open(self, handle_out, access, &object)
            }
            NtRequest::SetIoCompletion { port, reserve, key, context, status, information } => {
                let packet = sync::Packet { key, context, status: status.to_raw(), information };
                ports::set(self, port, reserve, packet)
            }
            NtRequest::QueryIoCompletion { port, class, buffer, length, return_length } => {
                ports::query(self, port, class, buffer.addr(), length, return_length)
            }
            NtRequest::UnlockFile { file, io_status, offset, length, key } => {
                locks::unlock(self, file, offset, length, key).map(|()| NtReply::io(NtStatus::SUCCESS, 0, io_status))
            }
            NtRequest::CancelIoFileEx { file, request, io_status } => files::cancel_io(self, file, request, io_status),
            NtRequest::CancelIoFile { file, io_status } => files::cancel_io_thread(self, ctx, file, io_status),
            NtRequest::CancelSynchronousIoFile { thread, request, io_status } => {
                files::cancel_synchronous_io(self, ctx, thread, request, io_status)
            }
            NtRequest::CreateNamedPipeFile(cp) => pipes::create(self, cp),
            NtRequest::FsControlFile { file, notify, io_status, code, input, output, output_length } => {
                pipes::fs_control(self, file, notify, io_status, code, &input, output, output_length)
            }
            NtRequest::QueryInformationProcess { process, class, buffer, length, return_length } => {
                classes::process(self, process, class, Place { buffer: buffer.addr(), length, return_length })
            }
            NtRequest::OpenProcessToken { process, access, attributes, handle_out } => {
                tokens::open(self, process, access, attributes, handle_out)
            }
            NtRequest::QueryInformationToken { token, class, buffer, length, return_length } => {
                tokens::query(self, ctx, token, class, buffer.addr(), length, return_length)
            }
            NtRequest::QuerySystemInformation { class, buffer, length, return_length } => {
                classes::system(self, class, Place { buffer: buffer.addr(), length, return_length })
            }
            NtRequest::QueryFirmwareTable { head, buffer, length, return_length } => {
                firmware::query(self, head, buffer, length, return_length)
            }
            NtRequest::QuerySystemInformationEx { class, input, buffer, length, return_length } => {
                classes::system_ex(self, class, &input, Place { buffer: buffer.addr(), length, return_length })
            }
            NtRequest::PowerInformation { level, output, length } => info::power(self, level, output.addr(), length),
            NtRequest::GpuShare { request, block } => gpushare::call(self, request, block),
            NtRequest::HidDevice { index, record, length } => hid::device_record(self, index, record.addr(), length),
            NtRequest::Log { message } => {
                if let Some(op) = self.diagnostics.prepare(&message) {
                    return Handled::Block(Blocking::Diagnostic(op));
                }
                Ok(NtReply::Status(NtStatus::SUCCESS))
            }
            NtRequest::CreateSync { kind, handle_out, access, object, params } => {
                waits::create(self, ctx, kind, handle_out, access, object.as_ref(), params)
            }
            NtRequest::OpenSync { kind, handle_out, access, object } => {
                waits::open(self, kind, handle_out, access, &object)
            }
            NtRequest::EventOp { op, handle, previous } => waits::event_op(self, op, handle, previous),
            NtRequest::ReleaseMutant { handle, previous } => waits::release_mutant(self, ctx, handle, previous),
            NtRequest::ReleaseSemaphore { handle, count, previous } => {
                waits::release_semaphore(self, handle, count, previous)
            }
            NtRequest::QuerySync { kind, handle, class, buffer, length, return_length } => {
                waits::query(self, ctx, kind, handle, class, length, buffer.addr())
                    .map(|data| query_reply(buffer.addr(), data, return_length))
            }
            NtRequest::TerminateThread { thread, exit_status } => {
                match threads::control::split(threads::terminate(self, ctx, thread, exit_status)) {
                    Ok(r) => r,
                    Err(op) => return Handled::Block(Blocking::Thread(op)),
                }
            }
            NtRequest::AlertThread { thread } => {
                threads::alert(self, ctx, thread).map(|()| NtReply::Status(NtStatus::SUCCESS))
            }
            NtRequest::AlertResumeThread { thread, previous } => {
                match threads::control::split(threads::alert_resume(self, ctx, thread, previous)) {
                    Ok(r) => r,
                    Err(op) => return Handled::Block(Blocking::Thread(op)),
                }
            }
            NtRequest::QueryTimerResolution { minimum, maximum, current } => Ok(NtReply::Out {
                status: NtStatus::SUCCESS,
                outputs: vec![
                    Output::u32(minimum, timers::RESOLUTION_COARSEST),
                    Output::u32(maximum, timers::RESOLUTION_FINEST),
                    Output::u32(current, timers::resolution(self)),
                ],
            }),

            NtRequest::GetContextThread { thread, context, given } => {
                match threads::control::split(threads::get_context(self, ctx, thread, context, &given)) {
                    Ok(r) => r,
                    Err(op) => return Handled::Block(Blocking::Thread(op)),
                }
            }
            NtRequest::SetContextThread { thread, given } => {
                match threads::control::split(threads::set_context(self, ctx, thread, &given)) {
                    Ok(r) => r,
                    Err(op) => return Handled::Block(Blocking::Thread(op)),
                }
            }
            NtRequest::AdjustPrivilegesToken { token, disable_all, new_state, length, previous, return_length } => {
                tokens::adjust(
                    self,
                    token,
                    disable_all,
                    new_state.as_deref().unwrap_or(&[]),
                    length,
                    previous,
                    return_length,
                )
            }
            NtRequest::CreateJobObject { handle_out, access, object } => {
                jobs::create(self, handle_out, access, object.as_ref())
            }
            NtRequest::OpenJobObject { handle_out, access, object } => jobs::open(self, handle_out, access, &object),
            NtRequest::AssignProcessToJobObject { job, process } => jobs::assign(self, job, process),
            NtRequest::TerminateJobObject { job, exit_status } => match jobs::terminate(self, job, exit_status) {
                Ok(true) => self.terminate_process(ctx, Handle::CURRENT_PROCESS, exit_status),
                r => r.map(|_| NtReply::Status(NtStatus::SUCCESS)),
            },
            NtRequest::IsProcessInJob { process, job } => jobs::is_in_job(self, process, job),
            NtRequest::OpenThreadToken { thread, access, open_as_self: _, attributes, handle_out } => {
                tokens::open_thread(self, ctx, thread, access, attributes, handle_out)
            }
            NtRequest::Token(r) => tokens::dispatch(self, ctx, r),
            NtRequest::Debug(r) => {
                return debug::dispatch(self, ctx, r).unwrap_or_else(|s| Handled::Reply(NtReply::Status(s)));
            }
            NtRequest::Base(r) => match threads::control::split(base::dispatch(self, ctx, r)) {
                Ok(r) => r,
                Err(op) => return Handled::Block(Blocking::Thread(op)),
            },
            NtRequest::ImpersonateThread { server, client, level } => {
                tokens::impersonate_thread(self, ctx, server, client, level)
            }
            NtRequest::AccessCheck {
                sd,
                token,
                desired,
                mapping,
                privileges,
                privileges_length,
                given_length,
                granted,
                status,
            } => tokens::access_check(
                self,
                &sd,
                token,
                desired,
                mapping,
                privileges,
                privileges_length,
                given_length,
                granted,
                status,
            ),
            NtRequest::SetInformationJobObject { job, class, data } => jobs::set_information(self, job, class, &data),
            NtRequest::QueryInformationJobObject { job, class, buffer, length, return_length } => {
                jobs::query_information(self, job, class, buffer, length, return_length)
            }
            NtRequest::SuspendResume { thread, resume, previous } => {
                if let Some(r) = process::suspend_resume(self, thread, resume, previous) {
                    r
                } else {
                    match threads::control::split(threads::suspend_resume(self, ctx, thread, resume, previous)) {
                        Ok(r) => r,
                        Err(op) => return Handled::Block(Blocking::Thread(op)),
                    }
                }
            }
            NtRequest::OpenProcess { handle_out, access, object, client_id } => {
                process::open(self, handle_out, access, &object, client_id)
            }
            NtRequest::GetNextProcess { process, access, attributes, flags, handle_out } => {
                process::get_next(self, process, access, attributes, flags, handle_out)
            }
            // The PS PC SDK packer's calls (D989, D990).
            NtRequest::GetNextThread { process, thread, access, attributes, flags, handle_out } => {
                threads::get_next(self, ctx, process, thread, access, attributes, flags, handle_out)
            }
            NtRequest::SetInformationProcess { process, class, data } => procinfo::set(self, process, class, &data)
                .unwrap_or_else(|| info::set_process(self, process, class, &data)),
            NtRequest::OpenThread { handle_out, access, object, client_id } => {
                if let (Some((pid, tid)), None) = (client_id, &object.name)
                    && pid != self.process_id
                    && let Some(h) = debug::open_thread(self, pid, tid, access, object.attributes, handle_out)
                {
                    return h;
                }
                threads::open(self, handle_out, access, &object, client_id)
            }
            NtRequest::QueryInformationThread { thread, class, buffer, length, return_length } => {
                classes::thread(self, ctx, thread, class, Place { buffer: buffer.addr(), length, return_length })
            }
            NtRequest::SetInformationThread { thread, class, data, name } => {
                threads::set(self, ctx, thread, class, &data, name.as_deref()).map(NtReply::Status)
            }
            NtRequest::CreateSection { handle_out, access, object, max_size, protection, attributes, file } => {
                let req = sections::CreateSection {
                    handle_out,
                    access,
                    object: object.as_ref(),
                    max_size,
                    protection,
                    attributes,
                    file,
                };
                return sections::create(self, ctx, req).unwrap_or_else(|s| Handled::Reply(NtReply::Status(s)));
            }
            NtRequest::OpenSection { handle_out, access, object } => {
                return sections::open(self, handle_out, access, &object)
                    .unwrap_or_else(|s| Handled::Reply(NtReply::Status(s)));
            }
            NtRequest::QuerySection { section, class, buffer, length, return_length } => {
                sections::query(self, section, class, length).map(|data| {
                    let mut outputs = vec![];
                    if let Some(rl) = return_length {
                        outputs.push(Output::u64(rl, data.len() as u64));
                    }
                    outputs.insert(0, Output::new(buffer.addr(), data));
                    NtReply::Out { status: NtStatus::SUCCESS, outputs }
                })
            }
            // `\KnownDlls` and its link (D984).
            NtRequest::OpenNamespaceObject { link, handle_out, access, object } => {
                objdir::open(self, link, handle_out, access, &object)
            }
            NtRequest::QueryDirectoryObject {
                directory,
                buffer,
                length,
                single,
                restart,
                context_ptr,
                context,
                return_length,
            } => objdir::query_directory(
                self,
                objdir::QueryDirectory {
                    directory,
                    buffer: buffer.addr(),
                    length,
                    single,
                    restart,
                    context_ptr,
                    context,
                    return_length,
                },
            ),
            NtRequest::QuerySymbolicLinkObject { link, target, maximum_length, buffer, return_length } => {
                objdir::query_link(self, link, target, maximum_length, buffer, return_length)
            }
        };
        Handled::Reply(r.unwrap_or_else(NtReply::Status))
    }

    /// The process ends with `code`, not by a call of one of its threads
    /// (D1326).
    pub fn end_process(&mut self, code: u32) {
        if self.exit_status.is_none() {
            let ctx = CallCtx { pid: self.process_id as u32, tid: 0 };
            let _ = self.terminate_process(&ctx, Handle::CURRENT_PROCESS, code);
        }
    }

    fn terminate_process(&mut self, ctx: &CallCtx, process: Handle, exit_status: u32) -> Result<NtReply, NtStatus> {
        let own = process == Handle::CURRENT_PROCESS
            || !process.is_pseudo() && matches!(self.handles.get(process).map(|e| &e.object), Ok(Object::Process));
        if own {
            let exit_status = sys::terminal::select(sys::terminal::Kind::Guest, exit_status);
            // Other family members read the code from its slot (D534).
            if let Some(f) = self.engine.family() {
                f.record_exit_code(exit_status);
            }
            self.record_exit(exit_status);
            // The process leaves its console; the last one restores the
            // terminal (D652 item 1).
            if let Some(c) = &self.console {
                c.detach();
            }
            // The shutdown commits: no pending request writes to the guest
            // or notifies from now on (D255).
            self.pending.close();
            // Every handle closes at exit: the kill-on-close jobs it holds
            // end their children (D798); the process's share-catalog
            // records go, and the deletes they carry happen (D295).
            jobs::process_exit(self);
            if let Some(c) = self.share.take() {
                c.leave();
            }
            // Loaded hives are written back to their files (D308).
            registry::hivefile::flush_all(&mut self.registry);
            // winhttp's requests in flight end: their futures, sockets and
            // ring polls go (D751 item 5).
            self.http.shutdown();
            return Ok(NtReply::ExitProcess { exit_status });
        }
        if process == Handle::NULL {
            // NtTerminateProcess(NULL, ...) ends every other thread of the
            // process and returns: their waits are cancelled and from now
            // on only this thread is served (D72). The runtime parks them.
            self.exiting = Some(ctx.tid);
            self.serving.exiting(ctx.tid);
            self.engine.cancel_all(Some(ctx.tid));
            // Console reads of the other threads end (D652 item 3).
            if let Some(c) = &self.console {
                c.wake_local();
            }
            threads::end_others(self, ctx, exit_status);
            return Ok(NtReply::Status(NtStatus::SUCCESS));
        }
        if process == Handle::CURRENT_THREAD {
            return Err(NtStatus::OBJECT_TYPE_MISMATCH);
        }
        // A child this process created (D278).
        if let Some(r) = process::terminate(self, process, exit_status) {
            return r;
        }
        // Any other real handle is the wrong object type, and anything else
        // is invalid.
        self.handles.get(process)?;
        Err(NtStatus::OBJECT_TYPE_MISMATCH)
    }

    /// `NtClose`. `Some` is the I/O mutex of a synchronous file object
    /// whose last handle this was, while a thread holds it: the call
    /// returns once that thread's I/O is done (D363).
    fn close(&mut self, handle: Handle) -> Result<Option<Arc<std::sync::Mutex<()>>>, NtStatus> {
        // Closing a pseudo-handle has no effect (checked under the oracle).
        if handle.is_pseudo() {
            return Ok(None);
        }
        let e = self.handles.get(handle)?;
        if e.protect {
            return Err(NtStatus::HANDLE_NOT_CLOSABLE);
        }
        let file = match &e.object {
            Object::File(f) if f.signal.is_none() => Some(f.clone()),
            _ => None,
        };
        self.drop_handle(handle)?;
        // The I/O manager's lock of a synchronous file object: its last close
        // waits for the call in progress on it, which a close does not
        // cancel (observed on Windows, D363). Waited outside this lock.
        Ok(file
            .filter(|f| !self.handles.contains_file(f))
            .filter(|f| matches!(f.io.try_lock(), Err(std::sync::TryLockError::WouldBlock)))
            .map(|f| f.io.clone()))
    }

    /// Remove a handle; the last handle of a file object takes its locks.
    fn drop_handle(&mut self, handle: Handle) -> Result<(), NtStatus> {
        let e = self.handles.remove(handle)?;
        // The last handle of a key object ends its notification (D306) and
        // may unload an application hive (D308).
        if let Object::Key(k) = &e.object
            && !self.handles.contains_key(k)
        {
            self.registry.closing(k);
            registry::hivefile::closed(self, k);
        }
        // The last handle of a base object may undo what was done with it
        // (D1301).
        if let Object::Base(o) = &e.object
            && !self.handles.contains_base(o)
        {
            base::closing(self, o);
        }
        // The last handle of a socket wakes the calls waiting on it with
        // WSAEINTR (D749 item 3).
        if let Object::Socket(s) = &e.object
            && !self.handles.contains_socket(s)
        {
            sockets::closing(s);
            sockets::overlapped::end_calls(self, s);
        }
        // The last handle of a completion port closes it (D267 item 8).
        if let Object::IoCompletion(p) = &e.object
            && !self.handles.contains_port(p)
        {
            ports::closed(self, p);
        }
        if let Object::File(f) = &e.object
            && !self.handles.contains_file(f)
        {
            if self.locks.release(f) {
                self.locks_released();
            }
            // Its share-catalog record goes: a delete it carries becomes
            // pending, or happens if it was the file's last open (D293).
            if let Some(rec) = &f.share {
                rec.close();
            }
            // A named pipe end stops serving at once (D284).
            named::closing(f);
            // And a mailslot (D1301).
            base::mailslot::closing(self, f);
            // A watched directory's waiting requests end with
            // STATUS_NOTIFY_CLEANUP (D297).
            dirnotify::closing(f);
            // The last handle went: its file object's pending requests are
            // asked to cancel (D255, D258). The blocking executor cannot
            // cancel, so its requests end normally; the reactor's get a
            // ticket (D257). The request keeps the object until it retires,
            // and the numeric handle never names it again.
            let outcomes = self.pending.cancel_file(f);
            self.send_cancels(&outcomes);
        }
        Ok(())
    }

    /// How many byte-range locks the process holds (D289).
    pub fn byte_range_locks(&self) -> usize {
        self.locks.len()
    }

    /// Does the prefix's byte-range lock hint file serve this process (D289)?
    pub fn has_lock_hints(&self) -> bool {
        self.locks.has_hints()
    }

    /// A byte-range lock went: wake the locks waiting for one.
    pub(crate) fn locks_released(&self) {
        let _ = sync::SyncBackend::set_event(&self.engine, &self.lock_event);
    }

    /// Normalize an object name: absolute, or relative to a directory
    /// handle.
    /// A relative open with no name whose root is a file (not a directory,
    /// not a pipe end): the reopen of that file (D833). Its current path and
    /// its host identity; `None` for every other open.
    fn reopen_target(&self, object: &nt_abi::ObjectAttributes) -> Result<Option<Reopen>, NtStatus> {
        use std::os::unix::fs::MetadataExt;
        if object.root == Handle::NULL || object.root.is_pseudo() || object.name.as_ref().is_some_and(|n| !n.is_empty())
        {
            return Ok(None);
        }
        let Ok(entry) = self.handles.get(object.root) else { return Ok(None) };
        let Object::File(f) = &entry.object else { return Ok(None) };
        if f.is_dir || f.pipe.is_some() {
            return Ok(None);
        }
        let m = f.file.metadata().map_err(|_| NtStatus::INVALID_HANDLE)?;
        Ok(Some((f.nt_path(), (m.dev(), m.ino()))))
    }

    /// `FILE_OPEN_BY_FILE_ID` (D1120): the path and the identity of the file
    /// whose id is the name's bytes, on the volume of the root handle, or
    /// after the volume's name when there is no root (`\??\C:\<id>`; every
    /// id is of the one volume). 8 bytes are a file id, 16 a 128-bit file
    /// id, or an object id, which no file has. Documented: the two sizes and
    /// that the file must exist. Inferred: `STATUS_INVALID_PARAMETER` for an
    /// id no file has (as programs report NTFS to answer) and for any
    /// disposition but `FILE_OPEN`. minwine's limit: only an id this process
    /// was given is known.
    fn id_target(&self, cf: &CreateFile) -> Result<Reopen, NtStatus> {
        let object = &cf.object;
        let mut name = object.name.as_deref().unwrap_or(&[]);
        if object.root == Handle::NULL {
            name = vfs::after_volume(name).ok_or(NtStatus::OBJECT_PATH_SYNTAX_BAD)?;
        } else if object.root.is_pseudo() {
            return Err(NtStatus::OBJECT_TYPE_MISMATCH);
        } else {
            match &self.handles.get(object.root)?.object {
                Object::File(f) if matches!(f.nt_path(), NtPath::File { .. }) => {}
                Object::File(_) => return Err(NtStatus::INVALID_PARAMETER),
                _ => return Err(NtStatus::OBJECT_TYPE_MISMATCH),
            }
        }
        if cf.disposition != nt_types::file::disposition::FILE_OPEN {
            return Err(NtStatus::INVALID_PARAMETER);
        }
        let name: Vec<u8> = name.iter().flat_map(|u| u.to_le_bytes()).collect();
        let id = match name.as_chunks::<8>() {
            ([id], []) | ([id, [0, 0, 0, 0, 0, 0, 0, 0]], []) => u64::from_le_bytes(*id),
            ([_, _], []) => return Err(NtStatus::OBJECT_NAME_NOT_FOUND),
            _ => return Err(NtStatus::INVALID_PARAMETER),
        };
        self.ids.lock().unwrap_or_else(|p| p.into_inner()).home(id).ok_or(NtStatus::INVALID_PARAMETER)
    }

    pub(crate) fn normalize(&mut self, object: &nt_abi::ObjectAttributes) -> Result<NtPath, NtStatus> {
        let name = object.name.as_deref().map(vfs::utf16_name).transpose()?;
        if object.root == Handle::NULL {
            return match name {
                None => Err(NtStatus::OBJECT_PATH_SYNTAX_BAD),
                Some(n) if n.is_empty() => Err(NtStatus::OBJECT_NAME_INVALID),
                Some(n) => self.normalize_name(&n),
            };
        }
        if object.root.is_pseudo() {
            return Err(NtStatus::OBJECT_TYPE_MISMATCH);
        }
        let base = match &self.handles.get(object.root)?.object {
            Object::File(f) if f.is_dir => f.nt_path(),
            Object::File(_) => return Err(NtStatus::NOT_A_DIRECTORY),
            _ => return Err(NtStatus::OBJECT_TYPE_MISMATCH),
        };
        vfs::normalize_relative(&base, name.as_deref().unwrap_or(""))
    }

    /// `NtQueryAttributesFile` and `NtQueryFullAttributesFile`.
    fn query_attributes(
        &mut self,
        _ctx: &CallCtx,
        object: &nt_abi::ObjectAttributes,
        info: u64,
        full: bool,
    ) -> Result<files::StatOp, NtStatus> {
        let path = self.normalize(object)?;
        files::path_attributes(self, path, info, full)
    }

    /// `NtDeleteFile`: open for delete, mark, close (Windows deletes on
    /// close too), through the share catalog (D292 rule 10, D295).
    fn delete_file(&mut self, _ctx: &CallCtx, object: &nt_abi::ObjectAttributes) -> Result<(), NtStatus> {
        let path = self.normalize(object)?;
        let NtPath::File { .. } = &path else { return Err(NtStatus::OBJECT_TYPE_MISMATCH) };
        let cat = self.catalog()?;
        let mode = vfs::OpenMode {
            disposition: nt_types::file::disposition::FILE_OPEN,
            directory: false,
            non_directory: false,
            read: false,
            write: false,
            keep_name: true,
        };
        let mut retried = false;
        let (opened, rec) = loop {
            let opened = self.vfs.open(&path, &mode)?;
            let meta = &opened.meta;
            match cat.open((meta.dev(), meta.ino()), acc::DELETE, nt_types::file::share::VALID, None) {
                Ok(rec) => break (opened, rec),
                Err(crate::share::Refused::Gone) if !retried => retried = true,
                Err(crate::share::Refused::Gone) => return Err(NtStatus::DELETE_PENDING),
                Err(crate::share::Refused::Status(s)) => return Err(s),
            }
        };
        let mut f = FileObject::new(opened.file, path, opened.is_dir, 0, opened.host);
        f.share = Some(rec);
        files::dispose(&f, nt_types::file::disposition_ex::DELETE)
    }

    /// The open of a name that is no file's: a pipe, a mailslot or a port of
    /// the prefix (D1412) by a DOS device name a program defined (D1304), else
    /// the failure `s`.
    fn create_defined(&mut self, ctx: &CallCtx, mut cf: CreateFile, s: NtStatus) -> Result<NtReply, NtStatus> {
        let name = cf.object.name.as_deref().filter(|_| cf.object.root == Handle::NULL);
        let name = name.and_then(|n| String::from_utf16(n).ok()).and_then(|n| self.defined_name(&n)).ok_or(s)?;
        let name: Vec<u16> = name.encode_utf16().collect();
        if named::absolute_pipe_name(&name).is_none()
            && base::mailslot::absolute_name(&name).is_none()
            && serial::named(&mut self.registry, &name).is_none()
        {
            return Err(s);
        }
        cf.object.name = Some(name);
        self.create_file(ctx, cf)
    }

    fn create_file(&mut self, ctx: &CallCtx, cf: CreateFile) -> Result<NtReply, NtStatus> {
        use nt_types::file::{FILE_ATTRIBUTE_VALID_FLAGS, OBJ_VALID_ATTRIBUTES, share};
        let o = cf.options;
        let sync = o & (opt::FILE_SYNCHRONOUS_IO_ALERT | opt::FILE_SYNCHRONOUS_IO_NONALERT);
        let mut access = acc::map_generic(cf.access);
        if o & !opt::VALID != 0
            || o & opt::FILE_DIRECTORY_FILE != 0 && o & opt::FILE_NON_DIRECTORY_FILE != 0
            || sync == opt::FILE_SYNCHRONOUS_IO_ALERT | opt::FILE_SYNCHRONOUS_IO_NONALERT
            || sync != 0 && access & acc::SYNCHRONIZE == 0
            || cf.disposition > nt_types::file::disposition::FILE_OVERWRITE_IF
            || cf.share_access & !share::VALID != 0
            || cf.file_attributes & !FILE_ATTRIBUTE_VALID_FLAGS != 0
            || cf.object.attributes & !OBJ_VALID_ATTRIBUTES != 0
        {
            return Err(NtStatus::INVALID_PARAMETER);
        }
        // Without either synchronous option the file object is asynchronous
        // (D260): its reads and writes need an explicit offset and may pend.
        // Delete-on-close needs the right to delete (Windows checks this
        // before the open).
        if o & opt::FILE_DELETE_ON_CLOSE != 0 && access & acc::DELETE == 0 {
            return Err(NtStatus::INVALID_PARAMETER);
        }
        if access & acc::ACCESS_SYSTEM_SECURITY != 0 {
            return Err(NtStatus::PRIVILEGE_NOT_HELD);
        }
        if access & acc::MAXIMUM_ALLOWED != 0 {
            access = (access & !acc::MAXIMUM_ALLOWED) | acc::FILE_ALL_ACCESS;
        }
        // Only a file or directory of the drives keeps extended attributes
        // (D1301).
        let ea = if cf.ea.is_empty() { None } else { Some(base::ea::list(&cf.ea).map_err(|(s, _)| s)?) };
        if ea.is_some() {
            let object = &cf.object;
            let name = object.name.as_deref().unwrap_or_default();
            let pipe = named::absolute_pipe_name(name).is_some() || base::mailslot::absolute_name(name).is_some();
            let under = object.root == Handle::NULL
                || matches!(&self.handles.get(object.root)?.object, Object::File(f) if f.is_dir);
            if pipe || !under {
                return Err(NtStatus::EAS_NOT_SUPPORTED);
            }
        }
        let by_id = if o & opt::FILE_OPEN_BY_FILE_ID != 0 { Some(self.id_target(&cf)?) } else { None };
        // Relative to a pipe end or the pipe root (D282): the client end of
        // an anonymous pipe, or a named pipe (D284).
        if by_id.is_none()
            && let Some(r) = pipes::open_relative(self, &cf, access)
        {
            return r;
        }
        // A named pipe by its absolute name (D284).
        if by_id.is_none()
            && cf.object.root == Handle::NULL
            && let Some(name) = cf.object.name.as_deref().and_then(named::absolute_pipe_name)
            && !name.is_empty()
        {
            let name = name.to_vec();
            return named::open_client(self, &cf, &name, access);
        }
        // The client end of a mailslot (D1301).
        if by_id.is_none()
            && cf.object.root == Handle::NULL
            && let Some(name) = cf.object.name.as_deref().and_then(base::mailslot::absolute_name)
        {
            let name = name.to_vec();
            return base::mailslot::open(self, &cf, &name, access);
        }
        // A file reopened through its own handle (ReOpenFile, D833): its
        // current name, and the identity the new open must find there.
        // An open by file id (D1120) finds the file the same way.
        let gone = if by_id.is_some() { NtStatus::INVALID_PARAMETER } else { NtStatus::INVALID_HANDLE };
        let target = match by_id {
            Some(t) => Some(t),
            None => self.reopen_target(&cf.object)?,
        };
        let (path, reopen) = match target {
            Some((path, id)) => (path, Some(id)),
            None => match self.normalize(&cf.object) {
                Ok(path) => (path, None),
                Err(s) => {
                    // A serial port the user gave the prefix (D1412).
                    let name = cf.object.name.as_deref().filter(|_| cf.object.root == Handle::NULL);
                    match name.and_then(|n| serial::named(&mut self.registry, n)) {
                        Some(port) => (port, None),
                        None => return self.create_defined(ctx, cf, s),
                    }
                }
            },
        };

        let (object, information) = match path {
            path if ea.is_some() && !matches!(path, NtPath::File { .. }) => return Err(NtStatus::EAS_NOT_SUPPORTED),
            NtPath::NullDevice => {
                (Object::NullDevice(crate::handles::DeviceFile::new()), nt_types::file::created::FILE_OPENED)
            }
            NtPath::NamedPipeRoot => {
                (Object::NamedPipeRoot(crate::handles::DeviceFile::new()), nt_types::file::created::FILE_OPENED)
            }
            // Every disposition opens it; Information is 0 (D575 item 2).
            NtPath::CngDevice => (cng::open(access, o)?, 0),
            // Any disposition and share mode (D651 item 2); Information 0,
            // so CREATE_ALWAYS leaves error 0 (`handles-open`).
            NtPath::Console(name) => (console::open(self, name, access)?, 0),
            // A HID collection (D942): any disposition opens it.
            NtPath::HidDevice(name) => {
                let (file, end) = hid::open(self, &name, access)?;
                let mode = o & (opt::FILE_SYNCHRONOUS_IO_ALERT | opt::FILE_SYNCHRONOUS_IO_NONALERT);
                let mut object = FileObject::new(file, NtPath::HidDevice(name), false, mode, None);
                object.opened_access = access;
                object.share_access = cf.share_access;
                object.hid = Some(end);
                if sync == 0 {
                    object.signal = Some(self.file_signal()?);
                }
                (Object::File(std::sync::Arc::new(object)), nt_types::file::created::FILE_OPENED)
            }
            // The host's TPM (D955): any disposition opens it.
            NtPath::TpmDevice => {
                let (file, end) = tpm::open(self)?;
                let mode = o & (opt::FILE_SYNCHRONOUS_IO_ALERT | opt::FILE_SYNCHRONOUS_IO_NONALERT);
                let mut object = FileObject::new(file, NtPath::TpmDevice, false, mode, None);
                object.opened_access = access;
                object.share_access = cf.share_access;
                object.tpm = Some(end);
                if sync == 0 {
                    object.signal = Some(self.file_signal()?);
                }
                (Object::File(std::sync::Arc::new(object)), nt_types::file::created::FILE_OPENED)
            }
            path => 'file: {
                let mode = vfs::OpenMode {
                    disposition: cf.disposition,
                    directory: o & opt::FILE_DIRECTORY_FILE != 0,
                    non_directory: o & opt::FILE_NON_DIRECTORY_FILE != 0,
                    read: access & (acc::FILE_READ_DATA | acc::FILE_EXECUTE) != 0,
                    write: access & (acc::FILE_WRITE_DATA | acc::FILE_APPEND_DATA) != 0,
                    // The file made is deleted again when its extended
                    // attributes cannot be stored.
                    keep_name: access & acc::DELETE != 0 || ea.is_some(),
                };
                // Every open of a file of the drives is in the prefix's share
                // catalog, or fails (D293, D294 point 4).
                let cat = self.catalog()?;
                let doc = o & opt::FILE_DELETE_ON_CLOSE != 0;
                let mut retried = false;
                // A symlink reparse point is opened itself (D833).
                let link_only = o & opt::FILE_OPEN_REPARSE_POINT != 0;
                if cf.object.attributes & nt_types::file::OBJ_DONT_REPARSE != 0
                    && self.vfs.meets_reparse(&path, link_only)?
                {
                    return Err(NtStatus::REPARSE_POINT_ENCOUNTERED);
                }
                let (opened, meta, rec) = loop {
                    let linked = if link_only { self.vfs.open_link(&path, &mode)? } else { None };
                    let mut may_open = |rdev| serial::may_open(&mut self.registry, rdev);
                    let mut devices = vfs::Devices { may_open: &mut may_open, found: None };
                    let opened = linked.map_or_else(|| self.vfs.open_or_device(&path, &mode, &mut devices), Ok);
                    let device = devices.found;
                    // A terminal that is nobody's is a serial port (D1305):
                    // no file of the drives, so in no catalog.
                    if let Some(device) = device {
                        let (file, end) = serial::open(self, &device, mode.write)?;
                        let mut object = FileObject::new(file, path, false, sync, None);
                        object.opened_access = access;
                        object.share_access = cf.share_access;
                        object.serial = Some(end);
                        if sync == 0 {
                            object.signal = Some(self.file_signal()?);
                        }
                        let object = Object::File(std::sync::Arc::new(object));
                        break 'file (object, nt_types::file::created::FILE_OPENED);
                    }
                    let opened = match opened {
                        // The name of a file whose delete is pending (D292 rule 5).
                        Err(NtStatus::OBJECT_NAME_COLLISION) => {
                            let Ok(m) = self.vfs.stat(&path) else { return Err(NtStatus::OBJECT_NAME_COLLISION) };
                            match cat.check_name((m.dev(), m.ino())) {
                                Ok(()) => return Err(NtStatus::OBJECT_NAME_COLLISION),
                                Err(crate::share::Refused::Gone) if !retried => {
                                    retried = true;
                                    continue;
                                }
                                Err(crate::share::Refused::Gone) => return Err(NtStatus::DELETE_PENDING),
                                Err(crate::share::Refused::Status(s)) => return Err(s),
                            }
                        }
                        // The name no longer leads to the file (D833).
                        Err(NtStatus::OBJECT_NAME_NOT_FOUND | NtStatus::OBJECT_PATH_NOT_FOUND) if reopen.is_some() => {
                            return Err(gone);
                        }
                        r => r?,
                    };
                    if reopen.is_some_and(|id| id != (opened.meta.dev(), opened.meta.ino())) {
                        return Err(gone);
                    }
                    // Vfs opens without truncating: a sharing failure must leave data intact.
                    // The open's own stat (D390).
                    let meta = opened.meta.clone();
                    // An existing read-only file (no owner-write bit) refuses
                    // write access and an overwrite. Checked here, not left to
                    // the host's open, so a host user that ignores the mode
                    // (root, CAP_DAC_OVERRIDE) gets the same answer.
                    {
                        use std::os::unix::fs::PermissionsExt;
                        if opened.information != nt_types::file::created::FILE_CREATED
                            && !opened.is_dir
                            && meta.permissions().mode() & 0o200 == 0
                            && (mode.write
                                || matches!(
                                    opened.information,
                                    nt_types::file::created::FILE_SUPERSEDED
                                        | nt_types::file::created::FILE_OVERWRITTEN
                                ))
                        {
                            return Err(NtStatus::ACCESS_DENIED);
                        }
                    }
                    // Delete-on-close needs a name to delete and a file that
                    // can be deleted (checked before the open, as Windows).
                    let doc_path = if doc {
                        files::deletable(&opened.file, opened.is_dir, 0)?;
                        let host = opened.host.as_ref().ok_or(NtStatus::ACCESS_DENIED)?;
                        Some(crate::share::host_path(host).ok_or(NtStatus::ACCESS_DENIED)?)
                    } else {
                        None
                    };
                    match cat.open((meta.dev(), meta.ino()), access, cf.share_access, doc_path.as_deref()) {
                        Ok(rec) => break (opened, meta, rec),
                        // A dead process's pending delete was carried out:
                        // the name is gone, open it again (D295).
                        Err(crate::share::Refused::Gone) if !retried => retried = true,
                        Err(crate::share::Refused::Gone) => return Err(NtStatus::DELETE_PENDING),
                        Err(crate::share::Refused::Status(s)) => return Err(s),
                    }
                };
                if matches!(
                    opened.information,
                    nt_types::file::created::FILE_SUPERSEDED | nt_types::file::created::FILE_OVERWRITTEN
                ) {
                    opened.file.set_len(0).map_err(|_| NtStatus::ACCESS_DENIED)?;
                    // An overwrite that may create clears the sparse flag;
                    // FILE_OVERWRITE keeps it (D302, r2).
                    if matches!(
                        cf.disposition,
                        nt_types::file::disposition::FILE_SUPERSEDE | nt_types::file::disposition::FILE_OVERWRITE_IF
                    ) {
                        let _ = sys::fs::set_sparse(std::os::fd::AsFd::as_fd(&opened.file), false);
                    }
                }
                if opened.information == nt_types::file::created::FILE_OPENED {
                    if o & opt::FILE_NO_EA_KNOWLEDGE != 0 && base::ea::needs_knowledge(&opened.file) {
                        return Err(NtStatus::ACCESS_DENIED);
                    }
                } else if let Err(s) = base::ea::made(&opened.file, opened.information, ea.as_deref()) {
                    if opened.information == nt_types::file::created::FILE_CREATED
                        && let Some(path) = opened.host.as_ref().and_then(crate::share::host_path)
                    {
                        let path = std::path::PathBuf::from(
                            <std::ffi::OsString as std::os::unix::ffi::OsStringExt>::from_vec(path),
                        );
                        let _ = if opened.is_dir { std::fs::remove_dir(path) } else { std::fs::remove_file(path) };
                    }
                    return Err(s);
                }
                // A file this call made gets its read-only attribute now;
                // the handle keeps the access it was opened with, as on
                // Windows.
                if opened.information != nt_types::file::created::FILE_OPENED
                    && !opened.is_dir
                    && cf.file_attributes & nt_types::file::attribute::READONLY != 0
                {
                    use std::os::unix::fs::PermissionsExt;
                    let mut p = opened.file.metadata().map_err(|_| NtStatus::ACCESS_DENIED)?.permissions();
                    p.set_mode(p.mode() & !0o222);
                    opened.file.set_permissions(p).map_err(|_| NtStatus::ACCESS_DENIED)?;
                }
                // The options FileModeInformation reports.
                let kept = opt::FILE_WRITE_THROUGH
                    | opt::FILE_SEQUENTIAL_ONLY
                    | opt::FILE_NO_INTERMEDIATE_BUFFERING
                    | opt::FILE_SYNCHRONOUS_IO_ALERT
                    | opt::FILE_SYNCHRONOUS_IO_NONALERT
                    | opt::FILE_DELETE_ON_CLOSE;
                let io = self.io_locks.for_key((meta.dev(), meta.ino()));
                let host = opened.host.filter(|_| ea.is_none() || access & acc::DELETE != 0);
                let mut object = FileObject::new(opened.file, path, opened.is_dir, o & kept, host);
                object.overlay = opened.overlay;
                object.opened_access = access;
                object.share_access = cf.share_access;
                object.io = io;
                object.share = Some(rec);
                // Its identity for the byte-range checks, from this stat (D289).
                object.ranges.know(meta.dev(), meta.ino());
                if sync == 0 {
                    object.signal = Some(self.file_signal()?);
                }
                // Its record carries the delete: pending when it closes (D292
                // rule 6).
                if doc {
                    object.delete_on_close.store(true, std::sync::atomic::Ordering::Relaxed);
                }
                (Object::File(std::sync::Arc::new(object)), opened.information)
            }
        };
        // `OBJ_INHERIT` makes the handle inheritable (CreateFile's
        // `bInheritHandle`), which a child created with inheritance now
        // receives (D271).
        let entry = handles::Entry {
            object,
            access: Access(access),
            inherit: cf.object.attributes & nt_types::file::OBJ_INHERIT != 0,
            protect: false,
        };
        let handle = self.handles.insert_entry(entry)?;
        Ok(NtReply::Created { handle, handle_out: cf.handle_out, io_status: cf.io_status, information })
    }
}

/// The NT layer's side of a request's notifications (D255): its engine and
/// thread APC queues.
struct LayerNotify<'a> {
    engine: &'a sync::Engine,
    threads: &'a threads::Threads,
}

impl pending::Notify for LayerNotify<'_> {
    fn reset_event(&mut self, event: &sync::SyncObject) {
        let _ = sync::SyncBackend::reset_event(self.engine, event);
    }

    fn set_event(&mut self, event: &sync::SyncObject) {
        let _ = sync::SyncBackend::set_event(self.engine, event);
    }

    fn queue_apc(&mut self, tid: u32, apc: threads::UserApc) -> Result<(), NtStatus> {
        threads::queue_apc_in(self.engine, self.threads, tid, apc)
    }

    fn post_port(
        &mut self,
        port: &pending::PortAssociation,
        status: NtStatus,
        information: u64,
    ) -> Result<(), NtStatus> {
        // An I/O packet is never refused for its number (D267 item 6); a
        // closed port drops it.
        let packet = sync::Packet { key: port.key, context: port.context, status: status.to_raw(), information };
        self.engine.post(&port.port, packet, false).map_err(|_| NtStatus::INVALID_HANDLE)
    }
}

/// The reply of a query with a `ReturnLength`: the data, then its length.
fn query_reply(buffer: u64, data: Vec<u8>, return_length: Option<guest_mem::GuestPtr<u32>>) -> NtReply {
    let n = data.len() as u32;
    let mut outputs = vec![Output::new(buffer, data)];
    if let Some(rl) = return_length {
        outputs.push(Output::u32(rl, n));
    }
    NtReply::Out { status: NtStatus::SUCCESS, outputs }
}

/// Is `class` a `FILE_INFORMATION_CLASS` 10.0.26100 takes (D597)? Valid but
/// unimplemented classes fail with `STATUS_NOT_IMPLEMENTED`, others with
/// `STATUS_INVALID_INFO_CLASS`.
fn known_file_class(class: u32) -> bool {
    (1..info_class::FILE_MAXIMUM_INFORMATION).contains(&class)
}

#[cfg(test)]
mod tests;

pub mod accels;
pub mod atoms;
pub mod base;
pub mod clipboard;
pub mod cursors;
pub mod dinput;
pub mod focus;
pub mod gamepad;
pub mod hooks;
pub mod hotkeys;
pub mod imm;
pub mod keys;
pub mod menus;
pub mod messages;
pub mod mouse;
pub mod mouse_trail;
pub mod network;
pub mod power;
pub mod rawinput;
pub mod windows;
