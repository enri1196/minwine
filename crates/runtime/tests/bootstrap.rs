//! The application-child bootstrap across real processes (M9 Task 13, D271
//! to D273). This test binary re-executes itself as the child members: a
//! parent NT layer exports its inheritable handles, sends the bootstrap over
//! a socketpair, and the child builds its own NT layer from it. Each process
//! then makes ordinary NT calls on its own layer; nothing is proxied. These
//! are host-level children: launching a Windows image is Task 14's.
//!
//! Roles are test functions that do nothing unless `MINWINE_BOOT_ROLE` names
//! them.

use std::os::fd::{AsFd, AsRawFd, BorrowedFd, OwnedFd};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::FileExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use guest_mem::{GuestMemory, GuestMemoryExt, GuestPtr, VecMemory, field};
use nt_abi::Limits;
use nt_layer::{CallCtx, NtLayer, Object, Roots, Streams, SystemInfo, Vfs};
use nt_types::abi::{BuffPtr, FilePipeInformation, IoStatusBlock, ObjectAttributes, UnicodeString};
use nt_types::console::AllocReply;
use nt_types::file::{OBJ_CASE_INSENSITIVE, OBJ_INHERIT, access as acc, disposition as disp, options as opt};
use nt_types::memory::PAGE_READWRITE;
use nt_types::section::{self as s, sec};
use nt_types::sync::{event, mutant, semaphore};
use nt_types::{Handle, NtStatus, RawCall, Sysno};
use runtime::children::{self, Bootstrap, Prefix};

const ROLE: &str = "MINWINE_BOOT_ROLE";
const SOCK: &str = "MINWINE_BOOT_SOCK";
const DIR: &str = "MINWINE_BOOT_DIR";
const SYSTEM: SystemInfo = SystemInfo { number_of_processors: 2, physical_pages: 0x1_0000 };

// Mock guest memory for the NT calls' arguments.
const BUF: u64 = 0x10_0000;
const IOSB: u64 = 0x20_0000;
const OUT: u64 = 0x21_0000;
const OA: u64 = 0x22_0000;
const NAME: u64 = 0x23_0000;
const TIME: u64 = 0x24_0000;

nt_types::abi_struct! {
    #[layout(size = 0x1_0000, no_padding)]
    /// The `BUF` page (the tests' own layout): data or a call's input from
    /// the start, a console call's output at 0x100, a read's `ByteOffset`,
    /// a handle list or `NtSetInformationFile`'s input, and a section's
    /// `MaximumSize`.
    #[repr(C)]
    struct Buf {
        input: [u8; 0x100] = 0,
        output: [u8; 0x7F00] = 0x100,
        offset: i64 = 0x8000,
        _offset_rest: [u8; 0xFF8] = 0x8008,
        list: [u8; 0x1000] = 0x9000,
        size: i64 = 0xA000,
        _rest: [u8; 0x5FF8] = 0xA008,
    }
}

/// The `BUF` page.
const BUF_PAGE: GuestPtr<Buf> = GuestPtr::new(BUF);
/// A console call's output.
const CONSOLE_OUT: GuestPtr<[u8; 0x7F00]> = field!(BUF_PAGE, Buf.output);

/// The OBJECT_ATTRIBUTES at OA.
fn oa_ptr() -> GuestPtr<ObjectAttributes> {
    GuestPtr::new(OA)
}

/// `IO_STATUS_BLOCK.Information` at IOSB.
fn information() -> GuestPtr<u64> {
    field!(GuestPtr::<IoStatusBlock>::new(IOSB), IoStatusBlock.information)
}

fn role() -> Option<String> {
    std::env::var(ROLE).ok()
}

/// One process's NT layer, called as its main thread.
struct Nt {
    b: NtLayer,
    m: VecMemory,
    ctx: CallCtx,
}

impl Nt {
    fn new(b: NtLayer, ctx: CallCtx) -> Nt {
        let m = VecMemory::new();
        m.map(BUF, 0x1_0000).map(IOSB, 16).map(OUT, 16).map(OA, 0x100).map(NAME, 0x1000).map(TIME, 8);
        Nt { b, m, ctx }
    }

    fn call(&mut self, nr: Sysno, args: &[u64]) -> NtStatus {
        let limits = Limits { max_io_len: 0x1_0000, max_info_len: 64 };
        let req = match nt_abi::decode(&RawCall::new(nr, args), &self.m, &limits) {
            Ok(r) => r,
            Err(s) => return s,
        };
        let reply = self.b.handle(&self.ctx, req);
        nt_abi::complete(&reply, &self.m).status
    }

    fn oa(&self, name: Option<&str>, attributes: u32) -> u64 {
        let object_name = match name {
            Some(n) => {
                let units: Vec<u8> = n.encode_utf16().flat_map(u16::to_le_bytes).collect();
                let (len, text) = (units.len() as u16, NAME + 16);
                let us = UnicodeString { length: len, maximum_length: len, buffer: BuffPtr::new(text) };
                self.m.write_pod(GuestPtr::new(NAME), &us).unwrap();
                self.m.write(text, &units).unwrap();
                NAME
            }
            None => 0,
        };
        self.m.write_pod(oa_ptr(), &ObjectAttributes::new(object_name, attributes)).unwrap();
        OA
    }

    fn handle_out(&mut self, nr: Sysno, args: &[u64]) -> Handle {
        self.m.write_u64(OUT, 0).unwrap();
        let st = self.call(nr, args);
        assert_eq!(st, NtStatus::SUCCESS, "{nr:?}");
        Handle(self.m.read_u64(OUT).unwrap())
    }

    fn create_file(&mut self, path: &str) -> Handle {
        let oa = self.oa(Some(path), OBJ_CASE_INSENSITIVE | OBJ_INHERIT);
        let access = acc::GENERIC_READ | acc::GENERIC_WRITE | acc::SYNCHRONIZE;
        let args = [
            OUT,
            access as u64,
            oa,
            IOSB,
            0,
            0x80,
            7,
            disp::FILE_OVERWRITE_IF as u64,
            opt::FILE_SYNCHRONOUS_IO_NONALERT as u64,
            0,
            0,
        ];
        self.handle_out(Sysno::NtCreateFile, &args)
    }

    fn write(&mut self, h: Handle, data: &[u8]) {
        self.m.write(BUF, data).unwrap();
        let st = self.call(Sysno::NtWriteFile, &[h.0, 0, 0, 0, IOSB, BUF, data.len() as u64, 0, 0]);
        assert_eq!(st, NtStatus::SUCCESS);
    }

    fn read_at(&mut self, h: Handle, offset: u64, len: u64) -> Vec<u8> {
        let at = field!(BUF_PAGE, Buf.offset);
        self.m.write_pod(at, &(offset as i64)).unwrap();
        let st = self.call(Sysno::NtReadFile, &[h.0, 0, 0, 0, IOSB, BUF, len, at.addr(), 0]);
        assert_eq!(st, NtStatus::SUCCESS);
        let n = self.m.read_pod(information()).unwrap() as usize;
        self.m.read_vec(BUF, n).unwrap()
    }

    fn position(&mut self, h: Handle) -> u64 {
        assert_eq!(self.call(Sysno::NtQueryInformationFile, &[h.0, IOSB, BUF, 8, 14]), NtStatus::SUCCESS);
        self.m.read_u64(BUF).unwrap()
    }

    fn event(&mut self, name: Option<&str>) -> Handle {
        let oa = self.oa(name, OBJ_INHERIT);
        let args = [OUT, event::ALL_ACCESS as u64, oa, event::SYNCHRONIZATION as u64, 0];
        self.handle_out(Sysno::NtCreateEvent, &args)
    }

    fn wait(&mut self, hs: &[Handle], all: bool, ms: i64) -> NtStatus {
        let list = field!(BUF_PAGE, Buf.list).cast::<u64>();
        for (i, h) in hs.iter().enumerate() {
            self.m.write_pod(list.add(i), &h.0).unwrap();
        }
        self.m.write_u64(TIME, (-ms * 10_000) as u64).unwrap();
        self.call(Sysno::NtWaitForMultipleObjects, &[hs.len() as u64, list.addr(), !all as u64, 0, TIME])
    }

    fn section_backing(&self, h: Handle) -> std::fs::File {
        let Object::Section(sec) = &self.b.handles().get(h).unwrap().object else { panic!("not a section") };
        std::fs::File::from(sec.core.backing.descriptor().try_clone_to_owned().unwrap())
    }
}

/// A prefix with the directories `Vfs` needs.
fn prefix(dir: &Path) -> Prefix {
    for d in ["drive_c/app", "system32"] {
        std::fs::create_dir_all(dir.join(d)).unwrap();
    }
    Prefix {
        drive_c: Some(dir.join("drive_c").as_os_str().as_bytes().to_vec()),
        system32: Some(dir.join("system32").as_os_str().as_bytes().to_vec()),
        work: None,
    }
}

fn root_layer(dir: &Path) -> NtLayer {
    let p = prefix(dir);
    let (c, s) = (PathBuf::from(std::ffi::OsStr::from_bytes(p.drive_c.as_ref().unwrap())), dir.join("system32"));
    let vfs = Vfs::new(&Roots { drive_c: &c, system32: Some(&s), work: None }).unwrap();
    NtLayer::new(
        Streams::new(Box::new(std::io::empty()), Box::new(std::io::sink()), Box::new(std::io::sink())),
        vfs,
        SYSTEM,
    )
}

fn units(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

/// Bootstrap a child of `nt` running `test` as `role`: export every
/// inheritable handle, send, wait for the ack, commit.
fn spawn_child(nt: &mut Nt, dir: &Path, role: &str, test: &str) -> Child {
    spawn_child_in(nt, dir, role, test, false).0
}

/// [`spawn_child`], as a `CREATE_NEW_PROCESS_GROUP` child with
/// `new_group` (D654 item 3); the child's Windows id too.
fn spawn_child_in(nt: &mut Nt, dir: &Path, role: &str, test: &str, new_group: bool) -> (Child, u32) {
    let fam = nt.b.family().unwrap();
    let pid = fam.allocate_id().unwrap() as u32;
    let tid = fam.allocate_id().unwrap() as u32;
    let export = nt.b.export_inheritable(None, pid, &[]).unwrap();
    let mut env = units("PATH=C:\\Windows");
    env.extend([0, 0]);
    let boot = Bootstrap {
        process_id: pid,
        thread_id: tid,
        parent_process_id: nt.ctx.pid,
        member: export.member,
        creation_flags: if new_group { CREATE_NEW_PROCESS_GROUP } else { 0 },
        thread_flags: 0,
        console_flags: 0,
        show_window: None,
        image: units(r"C:\app\child.exe"),
        command_line: units("child.exe"),
        environment: env,
        current_directory: units(r"C:\app\"),
        prefix: prefix(dir),
        std_handles: [nt_layer::inherit::StdSource::Host; 3],
        family_fd: 1,
        family_version: nt_layer::family::VERSION,
        handles: export.records.clone(),
        // The parent's console, when it has one (D651 item 1).
        console: nt.b.console().map(|c| {
            let next = export.fds.len() as u32 + 1;
            let group = if new_group { pid } else { c.group() };
            children::ConsoleSource { record_fd: next, tty_fd: Some(next + 1), group, fresh: false }
        }),
        runtime_data: None,
        host: Default::default(),
        debugger: None,
    };
    let console_fds: Vec<OwnedFd> = match nt.b.console() {
        Some(c) => vec![c.record_fd().try_clone_to_owned().unwrap(), c.tty().unwrap().try_clone_to_owned().unwrap()],
        None => Vec::new(),
    };
    let (ours, theirs) = sys::fd::socketpair().unwrap();
    sys::fd::set_cloexec(theirs.as_fd(), false).unwrap();
    let child = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", test, "--nocapture", "--test-threads=1"])
        .env(ROLE, role)
        .env(SOCK, theirs.as_raw_fd().to_string())
        .env(DIR, dir)
        .stdin(Stdio::null())
        .spawn()
        .unwrap();
    drop(theirs);
    let fds: Vec<BorrowedFd<'_>> = export.fds.iter().chain(&console_fds).map(|f| f.as_fd()).collect();
    children::send(ours.as_fd(), &boot, &fds).unwrap();
    children::wait_ack(ours.as_fd()).unwrap();
    export.commit();
    (child, pid)
}

const CREATE_NEW_PROCESS_GROUP: u32 = nt_types::create_process::CREATE_NEW_PROCESS_GROUP;

/// The child side: its NT layer from the bootstrap on the inherited socket.
fn receive() -> Nt {
    let raw: i32 = std::env::var(SOCK).unwrap().parse().unwrap();
    let sock: OwnedFd = sys::shm::adopt_fd(raw).expect("the inherited socket");
    let (boot, mut fds) = children::receive(sock.as_fd()).unwrap();
    let streams = Streams::new(Box::new(std::io::empty()), Box::new(std::io::sink()), Box::new(std::io::sink()));
    let b = children::nt_layer(&boot, &mut fds, streams, SYSTEM).unwrap();
    children::ack(sock.as_fd(), 0).unwrap();
    assert_eq!(boot.command_line, units("child.exe"));
    Nt::new(b, CallCtx { pid: boot.process_id, tid: boot.thread_id })
}

fn dir() -> PathBuf {
    PathBuf::from(std::env::var(DIR).unwrap())
}

fn finish(mut child: Child, limit: Duration) {
    let start = Instant::now();
    loop {
        if let Some(status) = child.try_wait().unwrap() {
            assert!(status.success(), "a member failed: {status:?}");
            return;
        }
        if start.elapsed() > limit {
            child.kill().unwrap();
            let _ = child.wait();
            panic!("a member timed out");
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn scratch(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("minwine-boot-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

// Handle values the parent creates in a fresh layer (after 4, 8, 12).
const FILE: Handle = Handle(16);
const EVENT: Handle = Handle(20);
const SEM: Handle = Handle(24);
const MUTEX: Handle = Handle(28);
const SECTION: Handle = Handle(32);

/// The objects every scenario inherits, at fixed values.
fn make_objects(nt: &mut Nt, mutex_owned: bool) {
    assert_eq!(nt.create_file(r"\??\C:\app\shared.txt"), FILE);
    assert_eq!(nt.event(None), EVENT);
    let oa = nt.oa(None, OBJ_INHERIT);
    let sem = nt.handle_out(Sysno::NtCreateSemaphore, &[OUT, semaphore::ALL_ACCESS as u64, oa, 0, 8]);
    assert_eq!(sem, SEM);
    let oa = nt.oa(Some(r"\BaseNamedObjects\boot-mutex"), OBJ_INHERIT);
    let m = nt.handle_out(Sysno::NtCreateMutant, &[OUT, mutant::ALL_ACCESS as u64, oa, mutex_owned as u64]);
    assert_eq!(m, MUTEX);
    let size = field!(BUF_PAGE, Buf.size);
    nt.m.write_pod(size, &0x2000).unwrap();
    let oa = nt.oa(None, OBJ_INHERIT);
    let args = [OUT, s::ALL_ACCESS as u64, oa, size.addr(), PAGE_READWRITE as u64, sec::COMMIT as u64, 0];
    assert_eq!(nt.handle_out(Sysno::NtCreateSection, &args), SECTION);
}

/// A parent and a child bootstrapped over the socketpair act independently
/// on the inherited file (one position), event, semaphore, mutex (a mixed
/// wait-all in the child) and section (one backing).
#[test]
fn a_bootstrapped_child_shares_file_position_sync_and_section_effects() {
    if role().is_some() {
        return;
    }
    let d = scratch("pair");
    let mut p = Nt::new(root_layer(&d), CallCtx { pid: 8, tid: 12 });
    make_objects(&mut p, true);
    p.write(FILE, b"parent;");
    p.section_backing(SECTION).write_all_at(b"parent-section", 0x200).unwrap();
    let child = spawn_child(&mut p, &d, "pair", "role_pair_child");

    // The child wrote at the shared position, then set the event.
    assert_eq!(p.wait(&[EVENT], false, 10_000), NtStatus::SUCCESS);
    assert_eq!(p.position(FILE), 13, "the child's write moved the parent's position");
    assert_eq!(p.read_at(FILE, 0, 64), b"parent;child;");
    let mut got = [0u8; 13];
    p.section_backing(SECTION).read_exact_at(&mut got, 0x100).unwrap();
    assert_eq!(&got, b"child-section");
    // Release the child's mixed wait-all: semaphore and mutex.
    assert_eq!(p.call(Sysno::NtReleaseSemaphore, &[SEM.0, 1, 0]), NtStatus::SUCCESS);
    assert_eq!(p.call(Sysno::NtReleaseMutant, &[MUTEX.0, 0]), NtStatus::SUCCESS);
    // The child takes both, says so through the event, and exits holding
    // the mutex.
    assert_eq!(p.wait(&[EVENT], false, 10_000), NtStatus::SUCCESS);
    assert_eq!(p.wait(&[MUTEX], false, 10_000), NtStatus(0x80), "STATUS_ABANDONED_WAIT_0");
    finish(child, Duration::from_secs(10));
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn role_pair_child() {
    if role().as_deref() != Some("pair") {
        return;
    }
    let mut c = receive();
    assert_eq!(c.position(FILE), 7, "the parent's position");
    c.write(FILE, b"child;");
    let mut got = [0u8; 14];
    c.section_backing(SECTION).read_exact_at(&mut got, 0x200).unwrap();
    assert_eq!(&got, b"parent-section");
    c.section_backing(SECTION).write_all_at(b"child-section", 0x100).unwrap();
    assert_eq!(c.call(Sysno::NtSetEvent, &[EVENT.0, 0]), NtStatus::SUCCESS);
    // A mixed wait-all: a local signalled event, the family semaphore and
    // the family mutex the parent still owns.
    let local = c.event(None);
    assert_eq!(c.call(Sysno::NtSetEvent, &[local.0, 0]), NtStatus::SUCCESS);
    assert_eq!(c.wait(&[local, SEM, MUTEX], true, 10_000), NtStatus::SUCCESS);
    // The name finds the same mutex: owned by this thread now.
    let oa = c.oa(Some(r"\BaseNamedObjects\boot-mutex"), 0);
    let m2 = c.handle_out(Sysno::NtOpenMutant, &[OUT, mutant::ALL_ACCESS as u64, oa]);
    assert_eq!(c.wait(&[m2], false, 0), NtStatus::SUCCESS, "recursive for its owner");
    assert_eq!(c.call(Sysno::NtSetEvent, &[EVENT.0, 0]), NtStatus::SUCCESS);
    std::process::exit(0);
}

/// Three generations through the real bootstrap, the first exiting first
/// while it holds the mutex: the second re-exports what it inherited to the
/// third; each appends to the one file position; the second gets the mutex
/// abandoned, the third gets it normally after the second releases it.
#[test]
fn three_bootstrapped_generations_survive_the_first_exiting_first() {
    if role().is_some() {
        return;
    }
    let d = scratch("tree");
    let mut g1 = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "role_tree_1", "--nocapture", "--test-threads=1"])
        .env(ROLE, "tree1")
        .env(DIR, &d)
        .stdin(Stdio::null())
        .spawn()
        .unwrap();
    assert!(g1.wait().unwrap().success(), "generation 1");
    let ok = |n: &str| d.join(n).exists();
    let start = Instant::now();
    while !(ok("g3-ok") && ok("g2-ok")) && start.elapsed() < Duration::from_secs(20) {
        std::thread::sleep(Duration::from_millis(5));
    }
    if !(ok("g3-ok") && ok("g2-ok")) {
        for f in ["g2-pid", "g3-pid"] {
            if let Ok(pid) = std::fs::read_to_string(d.join(f)) {
                let _ = Command::new("kill").args(["-9", pid.trim()]).status();
            }
        }
        panic!(
            "g2: {:?}, g3: {:?}",
            std::fs::read_to_string(d.join("g2-ok")),
            std::fs::read_to_string(d.join("g3-ok"))
        );
    }
    assert_eq!(std::fs::read_to_string(d.join("g3-ok")).unwrap(), "ok");
    assert_eq!(std::fs::read(d.join("drive_c/app/shared.txt")).unwrap(), b"g1;g2;g3;");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn role_tree_1() {
    if role().as_deref() != Some("tree1") {
        return;
    }
    let d = dir();
    let mut g1 = Nt::new(root_layer(&d), CallCtx { pid: 8, tid: 12 });
    make_objects(&mut g1, true);
    g1.write(FILE, b"g1;");
    g1.section_backing(SECTION).write_all_at(b"g1", 0).unwrap();
    let child = spawn_child(&mut g1, &d, "tree2", "role_tree_2");
    // Both descendants are up when the semaphore holds 2.
    let start = Instant::now();
    loop {
        assert!(start.elapsed() < Duration::from_secs(10), "descendants not up");
        g1.m.write(BUF, &[0; 8]).unwrap();
        assert_eq!(g1.call(Sysno::NtQuerySemaphore, &[SEM.0, 0, BUF, 8, 0]), NtStatus::SUCCESS);
        if g1.m.read_u32(BUF).unwrap() == 2 {
            break;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    std::mem::forget(child);
    // Exit first, holding the mutex.
    std::process::exit(0);
}

#[test]
fn role_tree_2() {
    if role().as_deref() != Some("tree2") {
        return;
    }
    let d = dir();
    std::fs::write(d.join("g2-pid"), std::process::id().to_string()).unwrap();
    let mut g2 = receive();
    let g3 = spawn_child(&mut g2, &d, "tree3", "role_tree_3");
    assert_eq!(g2.call(Sysno::NtReleaseSemaphore, &[SEM.0, 1, 0]), NtStatus::SUCCESS);
    assert_eq!(g2.wait(&[MUTEX], false, 15_000), NtStatus(0x80), "generation 1 died holding it");
    g2.write(FILE, b"g2;");
    g2.section_backing(SECTION).write_all_at(b"g2", 2).unwrap();
    assert_eq!(g2.call(Sysno::NtReleaseMutant, &[MUTEX.0, 0]), NtStatus::SUCCESS);
    assert_eq!(g2.call(Sysno::NtSetEvent, &[EVENT.0, 0]), NtStatus::SUCCESS);
    std::fs::write(d.join("g2-ok"), "ok").unwrap();
    std::mem::forget(g3);
}

#[test]
fn role_tree_3() {
    if role().as_deref() != Some("tree3") {
        return;
    }
    let d = dir();
    std::fs::write(d.join("g3-pid"), std::process::id().to_string()).unwrap();
    let mut g3 = receive();
    assert_eq!(g3.call(Sysno::NtReleaseSemaphore, &[SEM.0, 1, 0]), NtStatus::SUCCESS);
    let r = (|| {
        if g3.wait(&[EVENT], false, 15_000) != NtStatus::SUCCESS {
            return "the event";
        }
        if g3.wait(&[MUTEX], false, 15_000) != NtStatus::SUCCESS {
            return "the mutex (not abandoned)";
        }
        if g3.position(FILE) != 6 {
            return "the position";
        }
        g3.write(FILE, b"g3;");
        let mut got = [0u8; 4];
        g3.section_backing(SECTION).read_exact_at(&mut got, 0).unwrap();
        if &got != b"g1g2" {
            return "the section";
        }
        "ok"
    })();
    std::fs::write(d.join("g3-ok"), r).unwrap();
}

// ----- family timers and ports across processes (D277) -----

const TIMER: Handle = Handle(16);
const PORT: Handle = Handle(20);
const TP_EVENT: Handle = Handle(24);

fn mono() -> u64 {
    sys::timer::monotonic_ns() / 100
}

fn real() -> u64 {
    nt_types::sync::UNIX_EPOCH_AS_NT as u64 + sys::timer::realtime_ns() / 100
}

impl Nt {
    fn set_timer(&mut self, due_ms: i64) {
        let req =
            nt_layer::timers::SetTimer { due: -due_ms * 10_000, routine: 0, context: 0, resume: false, period: 0 };
        let ctx = self.ctx;
        assert_eq!(self.b.set_timer(&ctx, TIMER, req, mono()).map(|r| r.1), Ok(NtStatus::SUCCESS));
    }

    /// Run the timer pass by hand until `done`, at most `ms`.
    fn drive_until(&mut self, ms: u64, mut done: impl FnMut(&mut Nt) -> bool) -> bool {
        let start = Instant::now();
        while start.elapsed() < Duration::from_millis(ms) {
            self.b.fire_due(mono(), real());
            if done(self) {
                return true;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        false
    }

    fn post(&mut self, key: u64) -> NtStatus {
        self.call(Sysno::NtSetIoCompletion, &[PORT.0, key, key << 4, 0, key + 1])
    }

    fn remove(&mut self, ms: i64) -> (NtStatus, u64) {
        self.m.write_u64(TIME, (-ms * 10_000) as u64).unwrap();
        let st = self.call(Sysno::NtRemoveIoCompletion, &[PORT.0, BUF, BUF + 8, IOSB, TIME]);
        (st, self.m.read_u64(BUF).unwrap())
    }
}

/// An inherited timer and port: the child's posts reach the parent's
/// blocked removal and back; a timer the child drives wakes the parent; a
/// timer the child set and left behind when it exited is adopted and fired
/// by the parent; the child's handle closing leaves the parent's port open.
#[test]
fn an_inherited_timer_and_port_are_one_timer_and_one_port() {
    if role().is_some() {
        return;
    }
    let d = scratch("tp");
    let mut p = Nt::new(root_layer(&d), CallCtx { pid: 8, tid: 12 });
    let oa = p.oa(None, OBJ_INHERIT);
    assert_eq!(p.handle_out(Sysno::NtCreateTimer, &[OUT, 0x1F_0003, oa, 1]), TIMER);
    let oa = p.oa(None, OBJ_INHERIT);
    assert_eq!(p.handle_out(Sysno::NtCreateIoCompletion, &[OUT, 0x1F_0003, oa, 2]), PORT);
    assert_eq!(p.event(None), TP_EVENT);
    let child = spawn_child(&mut p, &d, "tp", "role_tp_child");
    // 1. Packets from the child reach this blocked removal, in order.
    for key in [1, 2, 3] {
        assert_eq!(p.remove(10_000), (NtStatus::SUCCESS, key), "packet {key}");
    }
    // 2. Two packets back to the child, once it may remove.
    assert_eq!(p.call(Sysno::NtSetEvent, &[TP_EVENT.0, 0]), NtStatus::SUCCESS);
    assert_eq!(p.post(10), NtStatus::SUCCESS);
    assert_eq!(p.post(11), NtStatus::SUCCESS);
    // 3. The child drives a timer: its expiry wakes this wait.
    assert_eq!(p.wait(&[TIMER], false, 10_000), NtStatus::SUCCESS, "the child's timer");
    // A set resets the signal: let the child set it again only now.
    assert_eq!(p.call(Sysno::NtSetEvent, &[TP_EVENT.0, 0]), NtStatus::SUCCESS);
    // 4. The child set the timer again and exited: adopt and fire it.
    finish(child, Duration::from_secs(10));
    let adopted = p.drive_until(5_000, |n| n.wait(&[TIMER], false, 0) == NtStatus::SUCCESS);
    assert!(adopted, "the orphaned timer fired here");
    // 5. The child's handle went with it; this one keeps the port open.
    assert_eq!(p.post(20), NtStatus::SUCCESS);
    assert_eq!(p.remove(0), (NtStatus::SUCCESS, 20));
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn role_tp_child() {
    if role().as_deref() != Some("tp") {
        return;
    }
    let mut c = receive();
    std::thread::sleep(Duration::from_millis(50));
    for key in [1, 2, 3] {
        assert_eq!(c.post(key), NtStatus::SUCCESS);
    }
    // Let the parent take all three before this thread removes anything.
    assert_eq!(c.wait(&[TP_EVENT], false, 10_000), NtStatus::SUCCESS);
    assert_eq!(c.remove(10_000), (NtStatus::SUCCESS, 10));
    assert_eq!(c.remove(10_000), (NtStatus::SUCCESS, 11));
    c.set_timer(50);
    let start = Instant::now();
    while c.b.fire_due(mono(), real()).signalled == 0 {
        assert!(start.elapsed() < Duration::from_secs(5), "the timer did not fire here");
        std::thread::sleep(Duration::from_millis(5));
    }
    // Set it again once the parent saw the expiry, far enough ahead, and
    // exit without firing it.
    assert_eq!(c.wait(&[TP_EVENT], false, 10_000), NtStatus::SUCCESS);
    c.set_timer(300);
    std::process::exit(0);
}

// ----- M9 Task 15 step 1 (D282): an inherited anonymous pipe end -----

const PIPE_READ: Handle = Handle(20);
const PIPE_WRITE: Handle = Handle(24);

/// `CreatePipe`'s sequence with both ends inheritable: (read, write).
fn make_pipe(nt: &mut Nt) {
    let oa = nt.oa(Some(r"\Device\NamedPipe\"), OBJ_CASE_INSENSITIVE);
    let root = nt.handle_out(Sysno::NtOpenFile, &[OUT, (acc::GENERIC_READ | acc::SYNCHRONIZE) as u64, oa, IOSB, 3, 0]);
    assert_eq!(root, Handle(16));
    let oa = nt.oa(Some(""), OBJ_CASE_INSENSITIVE | OBJ_INHERIT);
    nt.m.write_pod(field!(oa_ptr(), ObjectAttributes.root_directory), &root.0).unwrap();
    let read_access = acc::GENERIC_READ | acc::FILE_WRITE_ATTRIBUTES | acc::SYNCHRONIZE;
    let sync = opt::FILE_SYNCHRONOUS_IO_NONALERT as u64;
    nt.m.write_u64(TIME, (-1_200_000_000i64) as u64).unwrap();
    let args = [OUT, read_access as u64, oa, IOSB, 3, disp::FILE_CREATE as u64, sync, 0, 0, 0, 1, 4096, 4096, TIME];
    assert_eq!(nt.handle_out(Sysno::NtCreateNamedPipeFile, &args), PIPE_READ);
    nt.m.write_pod(field!(oa_ptr(), ObjectAttributes.root_directory), &PIPE_READ.0).unwrap();
    let write_access = acc::GENERIC_WRITE | acc::FILE_READ_ATTRIBUTES | acc::SYNCHRONIZE;
    let args = [OUT, write_access as u64, oa, IOSB, 3, sync | opt::FILE_NON_DIRECTORY_FILE as u64];
    assert_eq!(nt.handle_out(Sysno::NtOpenFile, &args), PIPE_WRITE);
    assert_eq!(nt.call(Sysno::NtClose, &[root.0]), NtStatus::SUCCESS);
}

/// How many of this process's descriptors name the pipe with inode `ino`.
fn pipe_fds(ino: u64) -> usize {
    let want = format!("pipe:[{ino}]");
    std::fs::read_dir("/proc/self/fd")
        .unwrap()
        .filter_map(|e| std::fs::read_link(e.ok()?.path()).ok())
        .filter(|l| l.as_os_str().as_bytes() == want.as_bytes())
        .count()
}

/// A child writes into an inherited pipe end and exits; the parent reads its
/// bytes, then the end of file once it has closed its own write end: the
/// export left no copy of the end in the parent (D273 custody, D282).
#[test]
fn an_inherited_pipe_end_carries_bytes_and_the_parent_keeps_no_copy() {
    if role().is_some() {
        return;
    }
    let d = scratch("pipe");
    let mut p = Nt::new(root_layer(&d), CallCtx { pid: 8, tid: 12 });
    make_pipe(&mut p);
    let ino = {
        let Object::File(f) = &p.b.handles().get(PIPE_READ).unwrap().object else { panic!("a pipe end") };
        std::os::unix::fs::MetadataExt::ino(&f.file.metadata().unwrap())
    };
    assert_eq!(pipe_fds(ino), 2, "the parent's two ends");
    let child = spawn_child(&mut p, &d, "pipe", "role_pipe_child");
    assert_eq!(pipe_fds(ino), 2, "the export's copies went with its commit");
    assert_eq!(p.call(Sysno::NtClose, &[PIPE_WRITE.0]), NtStatus::SUCCESS);
    assert_eq!(pipe_fds(ino), 1, "only the read end is left in the parent");
    // Nonblocking, so a surviving copy shows as STATUS_PIPE_EMPTY forever
    // rather than a hang.
    let info = field!(BUF_PAGE, Buf.list).cast::<FilePipeInformation>();
    p.m.write_pod(info, &FilePipeInformation { read_mode: 0, completion_mode: 1 }).unwrap();
    assert_eq!(p.call(Sysno::NtSetInformationFile, &[PIPE_READ.0, IOSB, info.addr(), 8, 23]), NtStatus::SUCCESS);
    let mut got = Vec::new();
    let start = Instant::now();
    loop {
        let st = p.call(Sysno::NtReadFile, &[PIPE_READ.0, 0, 0, 0, IOSB, BUF, 4096, 0, 0]);
        match st {
            NtStatus::SUCCESS => {
                let n = p.m.read_pod(information()).unwrap() as usize;
                got.extend(p.m.read_vec(BUF, n).unwrap());
            }
            NtStatus::PIPE_EMPTY => {
                assert!(start.elapsed() < Duration::from_secs(20), "no end of file: a copy of the write end survived");
                std::thread::sleep(Duration::from_millis(5));
            }
            NtStatus::PIPE_BROKEN => break,
            s => panic!("unexpected {s:?}"),
        }
    }
    assert_eq!(got, b"from the child".repeat(1000));
    finish(child, Duration::from_secs(10));
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn role_pipe_child() {
    if role().as_deref() != Some("pipe") {
        return;
    }
    let mut c = receive();
    // The read end was inherited too: the child closes it, as a well-behaved
    // child closes the end it does not use.
    assert_eq!(c.call(Sysno::NtClose, &[PIPE_READ.0]), NtStatus::SUCCESS);
    let data = b"from the child".repeat(1000);
    for chunk in data.chunks(1000) {
        c.write(PIPE_WRITE, chunk);
    }
}

// ------------------------------------------------------------ console (D651)

/// `MinwineConsole(handle, op, input, output 64 bytes at BUF + 0x100)`:
/// the status and the output's first word.
fn console_call(nt: &mut Nt, h: Handle, op: u32, input: &[u8]) -> (NtStatus, u32) {
    let out = CONSOLE_OUT.addr();
    nt.m.write(BUF, input).unwrap();
    nt.m.write(out, &[0; 8]).unwrap();
    let st = nt.call(Sysno::MinwineConsole, &[h.0, op as u64, BUF, input.len() as u64, out, 64, 0]);
    (st, nt.m.read_pod(CONSOLE_OUT.cast::<u32>()).unwrap())
}

/// A child started without console flags attaches to its creator's console
/// through the bootstrap (D651 item 1): the console std handles cross as
/// console handles of the same buffers, a mode set in the parent shows in
/// the child, the child's title reaches the terminal as `OSC 0`, and the
/// record counts both processes until the child exits.
#[test]
fn a_bootstrapped_child_attaches_to_its_creators_console() {
    use nt_types::console::op;
    use std::io::Read;
    if role().is_some() {
        return;
    }
    let d = scratch("console");
    let pty = sys::tty::open_pty().unwrap();
    sys::tty::set_window_size(pty.master.as_fd(), sys::tty::WinSize { cols: 90, rows: 30 }).unwrap();
    let mut p = Nt::new(root_layer(&d), CallCtx { pid: 8, tid: 12 });
    let title: Vec<u16> = r"C:\app\parent.exe".encode_utf16().collect();
    p.b.create_console(pty.slave.try_clone().unwrap(), &title, [true; 3]).unwrap();
    assert_eq!(console_call(&mut p, Handle::STD_INPUT, op::SET_MODE, &0x1F7u32.to_le_bytes()).0, NtStatus::SUCCESS);
    assert_eq!(console_call(&mut p, Handle::STD_INPUT, op::SET_MODE, &0x3u32.to_le_bytes()).0, NtStatus::SUCCESS);
    let child = spawn_child(&mut p, &d, "console", "role_console_child");
    finish(child, Duration::from_secs(10));
    // What the child wrote to the terminal: DECAWM off for its output mode
    // 0x5 (D653 item 2), its title's OSC 0, then "hi" (a write never asks
    // for the cursor, D653 item 3).
    let mut master = std::fs::File::from(pty.master.try_clone().unwrap());
    let mut got = Vec::new();
    let mut buf = [0u8; 64];
    while !got.ends_with(b"hi") {
        let n = master.read(&mut buf).unwrap();
        assert!(n > 0);
        got.extend(&buf[..n]);
    }
    assert_eq!(got, b"\x1b[?7l\x1b]0;child title\x07hi");
    // The child's output mode shows here; it detached when it exited.
    assert_eq!(console_call(&mut p, Handle::STD_OUTPUT, op::GET_MODE, &[]), (NtStatus::SUCCESS, 0x5));
    assert_eq!(p.b.console().unwrap().processes().0, 1);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn role_console_child() {
    use nt_types::console::op;
    if role().as_deref() != Some("console") {
        return;
    }
    let mut c = receive();
    assert!(c.b.startup_info().console, "the child is attached");
    assert_eq!(c.b.console().unwrap().processes().0, 2, "parent and child");
    // The parent's input mode, through the inherited std handle.
    assert_eq!(console_call(&mut c, Handle::STD_INPUT, op::GET_MODE, &[]), (NtStatus::SUCCESS, 0x3));
    assert!(matches!(
        &c.b.handles().get(Handle::STD_OUTPUT).unwrap().object,
        Object::Console(h) if h.output && h.console.is_some()
    ));
    // The terminal's size, through the shared record.
    assert_eq!(
        console_call(&mut c, Handle::STD_OUTPUT, op::GET_LARGEST_WINDOW, &[]),
        (NtStatus::SUCCESS, 90 | 30 << 16)
    );
    assert_eq!(console_call(&mut c, Handle::STD_OUTPUT, op::SET_MODE, &0x5u32.to_le_bytes()).0, NtStatus::SUCCESS);
    let units: Vec<u8> = "child title".encode_utf16().flat_map(u16::to_le_bytes).collect();
    assert_eq!(console_call(&mut c, Handle::NULL, op::SET_TITLE, &units).0, NtStatus::SUCCESS);
    c.write(Handle::STD_ERROR, b"hi");
}

// ------------------------------------------------------------ control events (D654)

/// `GenerateConsoleCtrlEvent(event, group)` from `nt`.
fn generate(nt: &mut Nt, event: u32, group: u32) -> NtStatus {
    let v = [event.to_le_bytes(), group.to_le_bytes()].concat();
    console_call(nt, Handle::NULL, nt_types::console::ctrl_op::GENERATE, &v).0
}

/// Two processes on one console through the bootstrap (D654 items 3 and
/// 4): a `CREATE_NEW_PROCESS_GROUP` child leads its group (r1
/// `ctrl-grand-group-*`). `CTRL_BREAK_EVENT` to that group reaches the
/// child alone (`grand-group-calls-break n=0` here); `CTRL_C_EVENT` to
/// group 0 reaches both; once the child has gone its group is no group.
#[test]
fn a_new_process_group_child_gets_its_groups_events_across_processes() {
    use nt_types::console::ctrl_event as ev;
    if role().is_some() {
        return;
    }
    let d = scratch("ctrl");
    let pty = sys::tty::open_pty().unwrap();
    let mut p = Nt::new(root_layer(&d), CallCtx { pid: 8, tid: 12 });
    p.b.create_console(pty.slave.try_clone().unwrap(), &[], [true; 3]).unwrap();
    let (child, gpid) = spawn_child_in(&mut p, &d, "ctrl", "role_ctrl_child", true);
    let console = p.b.console().unwrap().clone();
    // The child attached before it acknowledged its bootstrap.
    assert_eq!(console.processes().0, 2);
    // Not this process's own id: it leads no group (`gen-break-self` 87).
    assert_eq!(generate(&mut p, ev::BREAK, 8), NtStatus::INVALID_PARAMETER);
    assert_eq!(generate(&mut p, ev::BREAK, gpid), NtStatus::SUCCESS);
    assert_eq!(console.take_events(Duration::from_millis(200)) & 0x7F, 0, "the caller's chain does not run");
    assert_eq!(generate(&mut p, ev::C, 0), NtStatus::SUCCESS);
    assert_eq!(console.take_events(Duration::from_millis(200)) & 0x7F, 1 << ev::C);
    finish(child, Duration::from_secs(20));
    assert_eq!(console.processes().0, 1);
    assert_eq!(generate(&mut p, ev::BREAK, gpid), NtStatus::INVALID_PARAMETER, "its group went with it");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn role_ctrl_child() {
    use nt_types::console::ctrl_event as ev;
    if role().as_deref() != Some("ctrl") {
        return;
    }
    let mut c = receive();
    let console = c.b.console().unwrap().clone();
    let me = c.ctx.pid;
    assert_eq!(console.group(), me, "it leads its group");
    // Both events, the group's Ctrl-Break and group 0's Ctrl-C.
    let want = 1 << ev::BREAK | 1 << ev::C;
    let mut got = 0;
    let t0 = Instant::now();
    while got & want != want && t0.elapsed() < Duration::from_secs(15) {
        got |= console.take_events(Duration::from_millis(100)) & 0x7F;
    }
    assert_eq!(got, want);
    // Its own group from here.
    assert_eq!(generate(&mut c, ev::BREAK, me), NtStatus::SUCCESS);
    assert_eq!(console.take_events(Duration::from_secs(1)) & 0x7F, 1 << ev::BREAK);
}

// ------------------------------------------------------------ slice 6 (D655)

const NEW_CONSOLE: u32 = nt_types::create_process::CREATE_NEW_CONSOLE;
const NO_WINDOW: u32 = nt_types::create_process::CREATE_NO_WINDOW;
const DETACHED: u32 = nt_types::create_process::DETACHED_PROCESS;

/// Where a test child's console comes from.
enum Cons {
    /// None in the bootstrap: the child has none, or makes its own.
    None,
    /// The creator's, as launch passes it (D651 item 1).
    Parent,
    /// A pseudoconsole the creator holds (D655 item 4).
    Pseudo(u64),
}

/// Bootstrap a child of `nt` created with `flags`, its console from
/// `cons`, its std handles `std`, running `test` as `role`; its Windows id.
fn spawn_with(
    nt: &mut Nt,
    dir: &Path,
    role: &str,
    test: &str,
    flags: u32,
    cons: Cons,
    std: [nt_layer::inherit::StdSource; 3],
) -> (Child, u32) {
    let fam = nt.b.family().unwrap();
    let pid = fam.allocate_id().unwrap() as u32;
    let tid = fam.allocate_id().unwrap() as u32;
    let export = nt.b.export_inheritable(None, pid, &[]).unwrap();
    let mut env = units("PATH=C:\\Windows");
    env.extend([0, 0]);
    let own_group = flags & CREATE_NEW_PROCESS_GROUP != 0;
    // (descriptors, (has a terminal, group, fresh))
    let (console_fds, console): (Vec<OwnedFd>, Option<(bool, u32, bool)>) = match cons {
        Cons::None => (Vec::new(), None),
        Cons::Parent => {
            let c = nt.b.console().unwrap();
            let tty = c.tty().map(|t| t.try_clone_to_owned().unwrap());
            let group = if own_group { pid } else { c.group() };
            let has_tty = tty.is_some();
            let mut v = vec![c.record_fd().try_clone_to_owned().unwrap()];
            v.extend(tty);
            (v, Some((has_tty, group, false)))
        }
        Cons::Pseudo(hpc) => {
            let (record, tty) = nt.b.pseudoconsole_source(hpc).unwrap();
            (vec![record, tty], Some((true, if own_group { pid } else { 0 }, true)))
        }
    };
    let boot = Bootstrap {
        process_id: pid,
        thread_id: tid,
        parent_process_id: nt.ctx.pid,
        member: export.member,
        creation_flags: flags,
        thread_flags: 0,
        console_flags: 0,
        show_window: None,
        image: units(r"C:\app\child.exe"),
        command_line: units("child.exe"),
        environment: env,
        current_directory: units(r"C:\app\"),
        prefix: prefix(dir),
        std_handles: std,
        family_fd: 1,
        family_version: nt_layer::family::VERSION,
        handles: export.records.clone(),
        console: console.map(|(tty, group, fresh)| {
            let next = export.fds.len() as u32 + 1;
            children::ConsoleSource { record_fd: next, tty_fd: tty.then_some(next + 1), group, fresh }
        }),
        runtime_data: None,
        host: Default::default(),
        debugger: None,
    };
    let (ours, theirs) = sys::fd::socketpair().unwrap();
    sys::fd::set_cloexec(theirs.as_fd(), false).unwrap();
    let child = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", test, "--nocapture", "--test-threads=1"])
        .env(ROLE, role)
        .env(SOCK, theirs.as_raw_fd().to_string())
        .env(DIR, dir)
        .stdin(Stdio::null())
        .spawn()
        .unwrap();
    drop(theirs);
    let fds: Vec<BorrowedFd<'_>> = export.fds.iter().chain(&console_fds).map(|f| f.as_fd()).collect();
    children::send(ours.as_fd(), &boot, &fds).unwrap();
    children::wait_ack(ours.as_fd()).unwrap();
    export.commit();
    (child, pid)
}

/// The child side, as `run_child` builds it: the NT layer from the
/// bootstrap, then its console's start (D655 items 1 and 4).
fn receive_started() -> (Nt, Bootstrap) {
    let raw: i32 = std::env::var(SOCK).unwrap().parse().unwrap();
    let sock: OwnedFd = sys::shm::adopt_fd(raw).expect("the inherited socket");
    let (boot, mut fds) = children::receive(sock.as_fd()).unwrap();
    let streams = Streams::new(Box::new(std::io::empty()), Box::new(std::io::sink()), Box::new(std::io::sink()));
    let mut b = children::nt_layer(&boot, &mut fds, streams, SYSTEM).unwrap();
    children::start_console(&boot, &mut b).unwrap();
    children::ack(sock.as_fd(), 0).unwrap();
    let ctx = CallCtx { pid: boot.process_id, tid: boot.thread_id };
    (Nt::new(b, ctx), boot)
}

/// Which console each creation flag gives a child (D655 item 1, r1
/// `inherit-grand-*`): flags 0 and `CREATE_NEW_PROCESS_GROUP` attach to
/// the creator's (its input mode 0x81 shows, two processes);
/// `DETACHED_PROCESS` none, NULL std handles; `CREATE_NEW_CONSOLE` a new
/// headless console with defaults, one process, its NULL std handles
/// filled; `CREATE_NO_WINDOW` the same with output mode 0x3.
#[test]
fn each_creation_flag_gives_its_console() {
    use nt_layer::inherit::StdSource as S;
    use nt_types::console::op;
    if role().is_some() {
        return;
    }
    let d = scratch("cflags");
    let pty = sys::tty::open_pty().unwrap();
    let mut p = Nt::new(root_layer(&d), CallCtx { pid: 8, tid: 12 });
    p.b.create_console(pty.slave.try_clone().unwrap(), &[], [true; 3]).unwrap();
    assert_eq!(console_call(&mut p, Handle::STD_INPUT, op::SET_MODE, &0x81u32.to_le_bytes()).0, NtStatus::SUCCESS);
    let inherited = [S::Value(4), S::Value(8), S::Value(12)];
    for (role, flags, cons, std) in [
        ("cflags-zero", 0, Cons::Parent, inherited),
        ("cflags-group", CREATE_NEW_PROCESS_GROUP, Cons::Parent, inherited),
        ("cflags-detached", DETACHED, Cons::None, [S::Null; 3]),
        ("cflags-new", NEW_CONSOLE, Cons::None, [S::Null; 3]),
        ("cflags-nowindow", NO_WINDOW, Cons::None, [S::Null; 3]),
        ("cflags-newgroup", NEW_CONSOLE | CREATE_NEW_PROCESS_GROUP, Cons::None, [S::Null; 3]),
        // STARTF_USESTDHANDLES with a NULL stdout on the creator's console:
        // NULL stays NULL (D328); the child still attaches.
        ("cflags-stdhandles", 0, Cons::Parent, [S::Value(4), S::Null, S::Value(12)]),
    ] {
        let (child, _) = spawn_with(&mut p, &d, role, "role_console_flags_child", flags, cons, std);
        finish(child, Duration::from_secs(20));
        assert_eq!(p.b.console().unwrap().processes().0, 1, "{role} left");
    }
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn role_console_flags_child() {
    use nt_types::console::op;
    let Some(role) = role().filter(|r| r.starts_with("cflags-")) else { return };
    let (mut c, boot) = receive_started();
    let std = c.b.startup_info().std_handles;
    let me = boot.process_id;
    match role.as_str() {
        "cflags-zero" | "cflags-group" | "cflags-stdhandles" => {
            let console = c.b.console().unwrap().clone();
            assert!(console.tty().is_some(), "the creator's terminal");
            assert_eq!(console.processes().0, 2);
            assert_eq!(console_call(&mut c, std[0], op::GET_MODE, &[]), (NtStatus::SUCCESS, 0x81));
            let group = if role == "cflags-group" { me } else { 0 };
            assert_eq!(console.group(), group);
            if role == "cflags-stdhandles" {
                assert_eq!(std[1], Handle::NULL, "NULL stays NULL on the creator's console");
            }
        }
        "cflags-detached" => {
            assert!(c.b.console().is_none());
            assert!(!c.b.startup_info().console);
            assert_eq!(std, [Handle::NULL; 3]);
            // The creator's console handles name nothing here.
            assert_eq!(console_call(&mut c, Handle(4), op::GET_MODE, &[]).0, NtStatus::INVALID_HANDLE);
        }
        _ => {
            let console = c.b.console().unwrap().clone();
            assert!(c.b.startup_info().console);
            assert!(console.tty().is_none(), "headless (D655 item 2)");
            assert_eq!(console.processes(), (1, vec![me]), "its first process");
            let out = if role == "cflags-nowindow" { 0x3 } else { 0x7 };
            assert_eq!(console_call(&mut c, std[0], op::GET_MODE, &[]), (NtStatus::SUCCESS, 0x1F7));
            assert_eq!(console_call(&mut c, std[1], op::GET_MODE, &[]), (NtStatus::SUCCESS, out));
            assert_eq!(console_call(&mut c, std[2], op::GET_MODE, &[]), (NtStatus::SUCCESS, out));
            assert!(std[1] != std[2]);
            // The creator's console handles, inherited, name nothing.
            assert_eq!(console_call(&mut c, Handle(4), op::GET_MODE, &[]).0, NtStatus::INVALID_HANDLE);
            let group = if role == "cflags-newgroup" { me } else { 0 };
            assert_eq!(console.group(), group);
            // D662 item 2 (r4 `newconsole-group-grand-with-group-gen-break-self
            // 1 0`, `-alone-gen-break-self 0 87`): with a new group the child
            // leads it on its new console; without, its id names no group.
            let v = [1u32.to_le_bytes(), me.to_le_bytes()].concat();
            c.m.write(BUF + 0x200, &v).unwrap();
            let gen_call = [0, nt_types::console::ctrl_op::GENERATE as u64, BUF + 0x200, 8, 0, 0, 0];
            let want = if role == "cflags-newgroup" { NtStatus::SUCCESS } else { NtStatus::INVALID_PARAMETER };
            assert_eq!(c.call(Sysno::MinwineConsole, &gen_call), want, "{role}");
            // The original title is the child's image path (D651 item 6).
            c.m.write(BUF + 0x100, &[0; 64]).unwrap();
            let st = c.call(Sysno::MinwineConsole, &[0, op::GET_TITLE as u64, BUF, 4, BUF + 0x100, 64, 0]);
            assert_eq!(st, NtStatus::SUCCESS);
            let units: Vec<u16> =
                c.m.read_vec(BUF + 0x100, 32).unwrap().chunks(2).map(|x| u16::from_le_bytes([x[0], x[1]])).collect();
            assert_eq!(String::from_utf16_lossy(&units), r"C:\app\child.exe");
        }
    }
}

impl Nt {
    /// `CreatePipe`'s sequence: (read end, write end).
    fn anon_pipe(&mut self) -> (Handle, Handle) {
        use nt_types::file::pipe;
        let oa = self.oa(Some(r"\Device\NamedPipe\"), OBJ_CASE_INSENSITIVE);
        let args = [OUT, (acc::GENERIC_READ | acc::SYNCHRONIZE) as u64, oa, IOSB, 3, 0];
        let root = self.handle_out(Sysno::NtOpenFile, &args);
        let oa = self.oa(Some(""), OBJ_CASE_INSENSITIVE);
        self.m.write_pod(field!(oa_ptr(), ObjectAttributes.root_directory), &root.0).unwrap();
        self.m.write_u64(TIME, (-1_200_000_000i64) as u64).unwrap();
        let access = acc::GENERIC_READ | acc::FILE_WRITE_ATTRIBUTES | acc::SYNCHRONIZE;
        let sync = opt::FILE_SYNCHRONOUS_IO_NONALERT as u64;
        let args = [OUT, access as u64, oa, IOSB, 3, disp::FILE_CREATE as u64, sync, 0, 0, 0, 1, 4096, 4096, TIME];
        let r = self.handle_out(Sysno::NtCreateNamedPipeFile, &args);
        let _ = pipe::BYTE_STREAM_TYPE;
        self.m.write_pod(field!(oa_ptr(), ObjectAttributes.root_directory), &r.0).unwrap();
        let access = acc::GENERIC_WRITE | acc::FILE_READ_ATTRIBUTES | acc::SYNCHRONIZE;
        let args = [OUT, access as u64, oa, IOSB, 3, sync | opt::FILE_NON_DIRECTORY_FILE as u64];
        let w = self.handle_out(Sysno::NtOpenFile, &args);
        assert_eq!(self.call(Sysno::NtClose, &[root.0]), NtStatus::SUCCESS);
        (r, w)
    }

    /// A read of at most `len` bytes of `h` (a pipe): the status and bytes.
    fn read_pipe(&mut self, h: Handle, len: u64) -> (NtStatus, Vec<u8>) {
        let st = self.call(Sysno::NtReadFile, &[h.0, 0, 0, 0, IOSB, BUF, len, 0, 0]);
        let n = if st == NtStatus::SUCCESS { self.m.read_pod(information()).unwrap() as usize } else { 0 };
        (st, self.m.read_vec(BUF, n).unwrap())
    }
}

/// The pseudoconsole end to end (D650 item 2, D655 item 4): a parent with
/// no console makes one over two pipes and starts a child with the
/// attribute and NULL std handles (as the probe does); it types "abc\r"
/// into the input pipe, the child's `ReadConsoleW` returns "abc\r\n", and
/// the parent reads the start sequence and the echo from the output pipe;
/// then `ResizePseudoConsole` and `ClosePseudoConsole`, whose output pipe
/// ends.
#[test]
fn a_pseudoconsole_child_reads_what_its_creator_types() {
    use nt_types::console::alloc_op as ao;
    if role().is_some() {
        return;
    }
    let d = scratch("pseudo");
    let mut p = Nt::new(root_layer(&d), CallCtx { pid: 8, tid: 12 });
    let (in_r, in_w) = p.anon_pipe();
    let (out_r, out_w) = p.anon_pipe();
    let mut req = [80i16.to_le_bytes(), 25i16.to_le_bytes()].concat();
    req.extend(0u32.to_le_bytes());
    req.extend(in_r.0.to_le_bytes());
    req.extend(out_w.0.to_le_bytes());
    let (st, _) = console_call(&mut p, Handle::NULL, ao::CREATE_PSEUDO, &req);
    assert_eq!(st, NtStatus::SUCCESS);
    let hpc = p.m.read_pod(CONSOLE_OUT.cast::<u64>()).unwrap();
    // As the probe: the pipe ends the pseudoconsole uses are closed.
    assert_eq!(p.call(Sysno::NtClose, &[in_r.0]), NtStatus::SUCCESS);
    assert_eq!(p.call(Sysno::NtClose, &[out_w.0]), NtStatus::SUCCESS);
    use nt_layer::inherit::StdSource as S;
    let (child, _) = spawn_with(&mut p, &d, "pseudo", "role_pseudo_child", 0, Cons::Pseudo(hpc), [S::Null; 3]);
    p.write(in_w, b"abc\r");
    let mut got = Vec::new();
    let t0 = Instant::now();
    while !got.windows(5).any(|w| w == b"abc\r\n") {
        assert!(t0.elapsed() < Duration::from_secs(10), "no echo: {got:?}");
        let (st, data) = p.read_pipe(out_r, 256);
        assert_eq!(st, NtStatus::SUCCESS);
        got.extend(data);
    }
    assert!(got.starts_with(b"\x1b[2J\x1b[m\x1b[H"), "{got:?}");
    finish(child, Duration::from_secs(20));
    let mut v = hpc.to_le_bytes().to_vec();
    v.extend([100i16.to_le_bytes(), 30i16.to_le_bytes()].concat());
    assert_eq!(console_call(&mut p, Handle::NULL, ao::RESIZE_PSEUDO, &v).0, NtStatus::SUCCESS);
    let t0 = Instant::now();
    assert_eq!(console_call(&mut p, Handle::NULL, ao::CLOSE_PSEUDO, &hpc.to_le_bytes()).0, NtStatus::SUCCESS);
    assert!(t0.elapsed() < Duration::from_secs(4), "nothing attached: the close does not wait");
    loop {
        let (st, _) = p.read_pipe(out_r, 256);
        if st == NtStatus::PIPE_BROKEN {
            break;
        }
        assert_eq!(st, NtStatus::SUCCESS);
    }
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn role_pseudo_child() {
    use nt_types::abi::Plain;
    use nt_types::console::{ReadHeader, input_op};
    if role().as_deref() != Some("pseudo") {
        return;
    }
    let (mut c, _) = receive_started();
    let std = c.b.startup_info().std_handles;
    let console = c.b.console().unwrap().clone();
    assert_eq!(console.processes().0, 1, "the child alone (r1 `alloc-process-list 1`)");
    assert!(std.iter().all(|h| *h != Handle::NULL), "NULL std handles get the console's (r1 `*-io in=std`)");
    // ReadConsoleW of 64 units.
    let hdr = ReadHeader { io_status: IOSB, ..Default::default() };
    c.m.write(BUF, &guest_mem::to_bytes(&hdr)).unwrap();
    let st = c.call(
        Sysno::MinwineConsole,
        &[std[0].0, input_op::READ as u64, BUF, ReadHeader::SIZE as u64, BUF + 0x100, 128, 0],
    );
    assert_eq!(st, NtStatus::SUCCESS);
    let n = c.m.read_pod(information()).unwrap() as usize;
    let units: Vec<u16> =
        c.m.read_vec(BUF + 0x100, n).unwrap().chunks(2).map(|x| u16::from_le_bytes([x[0], x[1]])).collect();
    assert_eq!(String::from_utf16(&units).unwrap(), "abc\r\n");
}

/// `AttachConsole` of another process's console through `/proc` (D655
/// item 3, r1 `attach-holder`): a holder child attached to its creator's
/// console; a second, detached child attaches to the holder's by id, and
/// lists both and itself newest first.
#[test]
fn a_detached_child_attaches_to_a_holders_console() {
    use nt_layer::inherit::StdSource as S;
    if role().is_some() {
        return;
    }
    let d = scratch("attach");
    let pty = sys::tty::open_pty().unwrap();
    let mut p = Nt::new(root_layer(&d), CallCtx { pid: 8, tid: 12 });
    p.b.create_console(pty.slave.try_clone().unwrap(), &[], [true; 3]).unwrap();
    let (holder, hpid) = spawn_with(
        &mut p,
        &d,
        "holder",
        "role_holder_child",
        0,
        Cons::Parent,
        [S::Value(4), S::Value(8), S::Value(12)],
    );
    let t0 = Instant::now();
    while p.b.console().unwrap().processes().0 < 2 {
        assert!(t0.elapsed() < Duration::from_secs(10));
        std::thread::sleep(Duration::from_millis(5));
    }
    // The creator leaves its console; only the holder is on it.
    p.b.free_console();
    std::fs::write(d.join("holder-pid"), hpid.to_string()).unwrap();
    let (attacher, _) = spawn_with(&mut p, &d, "attacher", "role_attacher_child", DETACHED, Cons::None, [S::Null; 3]);
    finish(attacher, Duration::from_secs(20));
    std::fs::write(d.join("quit"), b"").unwrap();
    finish(holder, Duration::from_secs(20));
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn role_holder_child() {
    if role().as_deref() != Some("holder") {
        return;
    }
    let (_c, _) = receive_started();
    let t0 = Instant::now();
    while !dir().join("quit").exists() {
        assert!(t0.elapsed() < Duration::from_secs(15));
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn role_attacher_child() {
    use nt_types::console::{ATTACH_PARENT_PROCESS, alloc_op as ao, op};
    if role().as_deref() != Some("attacher") {
        return;
    }
    let (mut c, boot) = receive_started();
    assert!(c.b.console().is_none());
    let holder: u32 = std::fs::read_to_string(dir().join("holder-pid")).unwrap().parse().unwrap();
    let attach = |c: &mut Nt, pid: u32, null: u32| {
        let v = [pid.to_le_bytes(), null.to_le_bytes()].concat();
        c.m.write(BUF, &v).unwrap();
        c.call(Sysno::MinwineConsole, &[0, ao::ATTACH as u64, BUF, 8, CONSOLE_OUT.addr(), 32, 0])
    };
    // Its creator left its console: 6. No such id: 87.
    assert_eq!(attach(&mut c, ATTACH_PARENT_PROCESS, 0), NtStatus::INVALID_HANDLE);
    assert_eq!(attach(&mut c, 0x0FFF_FFFC, 0), NtStatus::INVALID_PARAMETER);
    assert_eq!(attach(&mut c, holder, 7), NtStatus::SUCCESS);
    // The stdout slot of the reply.
    let out = c.m.read_pod(field!(CONSOLE_OUT.cast::<AllocReply>(), AllocReply.handles)).unwrap()[1];
    assert_ne!(out, 0);
    // The holder's console: its terminal, both listed, newest first.
    let console = c.b.console().unwrap().clone();
    assert!(console.tty().is_some());
    assert_eq!(console.processes(), (2, vec![boot.process_id, holder]));
    assert_eq!(console_call(&mut c, Handle(out), op::GET_MODE, &[]), (NtStatus::SUCCESS, 0x7));
    assert_eq!(attach(&mut c, holder, 0), NtStatus::ACCESS_DENIED, "while attached");
    c.b.free_console();
    assert_eq!(console.processes().0, 1);
}
