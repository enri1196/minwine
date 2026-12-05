//! Byte-range locks across real, independent processes in one prefix (M9
//! Task 15 step 3, D288, D289): this test binary re-executes itself as other
//! processes, each with its own NT layer on the same prefix, as other
//! `minwine run` roots would be. No descriptor or object id crosses: the
//! processes meet only through the file and the prefix's hint file.
//!
//! The roles do nothing unless `MINWINE_LOCKS_ROLE` names them.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use guest_mem::{GuestMemory, GuestMemoryExt, GuestPtr, VecMemory, field};
use nt_abi::Limits;
use nt_layer::{CallCtx, NtLayer, Roots, Streams, SystemInfo, Vfs};
use nt_types::abi::{BuffPtr, IoStatusBlock, ObjectAttributes, UnicodeString};
use nt_types::{Handle, NtStatus, RawCall, Sysno};

const ROLE: &str = "MINWINE_LOCKS_ROLE";
const PREFIX: &str = "MINWINE_LOCKS_PREFIX";

const OUT: u64 = 0x1_0000;
const IOSB: u64 = 0x1_0100;
const OA: u64 = 0x1_0400;
const US: u64 = 0x1_0440;
const NAME: u64 = 0x1_0480;
const BUF: u64 = 0x2_0000;
const RW: u64 = 0xC010_0000; // GENERIC_READ | GENERIC_WRITE | SYNCHRONIZE
const SYNC: u64 = 0x20; // FILE_SYNCHRONOUS_IO_NONALERT

nt_types::abi_struct! {
    #[layout(size = 24, no_padding)]
    /// The `OUT` slot (the tests' own layout): `NtCreateFile`'s handle or
    /// `NtLockFile`'s and `NtUnlockFile`'s `ByteOffset` and `Length` (the
    /// calls take two pointers), then a read's or write's `ByteOffset`.
    #[repr(C)]
    struct Out {
        lock_offset: i64 = 0,
        lock_length: i64 = 8,
        io_offset: i64 = 16,
    }
}

const OUT_SLOT: GuestPtr<Out> = GuestPtr::new(OUT);

/// `IO_STATUS_BLOCK.Information` of the block at `at`.
fn information(at: u64) -> GuestPtr<u64> {
    field!(GuestPtr::<IoStatusBlock>::new(at), IoStatusBlock.information)
}

struct Layer {
    nt: NtLayer,
    m: VecMemory,
    ctx: CallCtx,
}

impl Layer {
    fn new(prefix: &Path) -> Layer {
        let drive_c = prefix.join("drive_c");
        std::fs::create_dir_all(&drive_c).unwrap();
        let vfs = Vfs::new(&Roots { drive_c: &drive_c, system32: None, work: None }).unwrap();
        let streams = Streams::new(Box::new(std::io::empty()), Box::new(std::io::sink()), Box::new(std::io::sink()));
        let nt = NtLayer::new(streams, vfs, SystemInfo { number_of_processors: 1, physical_pages: 1 });
        let ctx = nt.startup_info().main_thread;
        let m = VecMemory::new();
        m.map(OUT, 0x1000).map(BUF, 0x1000);
        Layer { nt, m, ctx }
    }

    fn call(&mut self, nr: Sysno, args: &[u64]) -> NtStatus {
        let req = match nt_abi::decode(&RawCall::new(nr, args), &self.m, &Limits::default()) {
            Ok(r) => r,
            Err(s) => return s,
        };
        let reply = self.nt.handle(&self.ctx, req);
        nt_abi::complete(&reply, &self.m).status
    }

    fn open(&mut self, name: &str) -> Handle {
        let units: Vec<u8> = name.encode_utf16().flat_map(u16::to_le_bytes).collect();
        self.m.write_pod(GuestPtr::new(OA), &ObjectAttributes::new(US, 0x40)).unwrap();
        let n = units.len() as u16;
        let us = UnicodeString { length: n, maximum_length: n, buffer: BuffPtr::new(NAME) };
        self.m.write_pod(GuestPtr::new(US), &us).unwrap();
        self.m.write(NAME, &units).unwrap();
        let s = self.call(Sysno::NtCreateFile, &[OUT, RW, OA, IOSB, 0, 0x80, 7, 1, SYNC | 0x40, 0, 0]);
        assert_eq!(s, NtStatus::SUCCESS, "open {name}");
        Handle(self.m.read_u64(OUT).unwrap())
    }

    fn close(&mut self, h: Handle) {
        assert_eq!(self.call(Sysno::NtClose, &[h.0]), NtStatus::SUCCESS);
    }

    /// `NtLockFile`; without `fail_now` it waits until granted.
    fn lock(&mut self, h: Handle, off: u64, len: u64, fail_now: bool, exclusive: bool) -> NtStatus {
        let (o, l) = self.range(off, len);
        self.call(Sysno::NtLockFile, &[h.0, 0, 0, 0, IOSB, o, l, 0, fail_now as u64, exclusive as u64])
    }

    fn ex(&mut self, h: Handle, off: u64, len: u64) -> NtStatus {
        self.lock(h, off, len, true, true)
    }

    fn sh(&mut self, h: Handle, off: u64, len: u64) -> NtStatus {
        self.lock(h, off, len, true, false)
    }

    fn unlock(&mut self, h: Handle, off: u64, len: u64) -> NtStatus {
        let (o, l) = self.range(off, len);
        self.call(Sysno::NtUnlockFile, &[h.0, IOSB, o, l, 0])
    }

    /// The range `off`, `len` written at `OUT`: the addresses of its
    /// `ByteOffset` and `Length`.
    fn range(&self, off: u64, len: u64) -> (u64, u64) {
        let (o, l) = (field!(OUT_SLOT, Out.lock_offset), field!(OUT_SLOT, Out.lock_length));
        self.m.write_pod(o, &(off as i64)).unwrap();
        self.m.write_pod(l, &(len as i64)).unwrap();
        (o.addr(), l.addr())
    }

    /// A read's or write's `ByteOffset` `off`, written at `OUT`: its
    /// address.
    fn io_offset(&self, off: u64) -> u64 {
        let o = field!(OUT_SLOT, Out.io_offset);
        self.m.write_pod(o, &(off as i64)).unwrap();
        o.addr()
    }

    fn read(&mut self, h: Handle, off: u64, len: u64) -> (NtStatus, Vec<u8>) {
        let o = self.io_offset(off);
        let s = self.call(Sysno::NtReadFile, &[h.0, 0, 0, 0, IOSB, BUF, len, o, 0]);
        let n = if s.is_error() { 0 } else { self.m.read_pod(information(IOSB)).unwrap() as usize };
        (s, self.m.read_vec(BUF, n).unwrap())
    }

    fn write(&mut self, h: Handle, off: u64, data: &[u8]) -> NtStatus {
        self.m.write(BUF, data).unwrap();
        let o = self.io_offset(off);
        self.call(Sysno::NtWriteFile, &[h.0, 0, 0, 0, IOSB, BUF, data.len() as u64, o, 0])
    }
}

fn spawn(role: &str, prefix: &Path) -> std::process::Child {
    Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "role", "--nocapture", "--test-threads=1"])
        .env(ROLE, role)
        .env(PREFIX, prefix)
        .stdin(Stdio::null())
        .spawn()
        .unwrap()
}

fn wait(mut child: std::process::Child, secs: u64) -> bool {
    let end = Instant::now() + Duration::from_secs(secs);
    loop {
        if let Some(s) = child.try_wait().unwrap() {
            return s.success();
        }
        if Instant::now() > end {
            let _ = child.kill();
            let _ = child.wait();
            return false;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// A fresh prefix with `C:\work\db` (100 bytes) and `C:\work\link`, a
/// symbolic link to it.
fn prefix(tag: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!("minwine-locks-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&p);
    let work = p.join("drive_c/work");
    std::fs::create_dir_all(&work).unwrap();
    std::fs::write(work.join("db"), (0..100u8).collect::<Vec<_>>()).unwrap();
    std::os::unix::fs::symlink(work.join("db"), work.join("link")).unwrap();
    p
}

/// The file through Z:, the host root (D97).
fn z_path(prefix: &Path) -> String {
    let host = prefix.join("drive_c/work/db");
    format!(r"\??\Z:{}", host.to_str().unwrap().replace('/', r"\"))
}

/// Wait for a marker file another process makes.
fn await_marker(prefix: &Path, name: &str) {
    let end = Instant::now() + Duration::from_secs(20);
    while !prefix.join(name).exists() {
        assert!(Instant::now() < end, "no {name}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn mark(prefix: &Path, name: &str) {
    std::fs::write(prefix.join(name), b"").unwrap();
}

/// The descriptors this process has open.
fn descriptors() -> usize {
    std::fs::read_dir("/proc/self/fd").unwrap().count()
}

/// The roles a re-executed process plays.
#[test]
fn role() {
    let Ok(role) = std::env::var(ROLE) else { return };
    let p = PathBuf::from(std::env::var(PREFIX).unwrap());
    let mut l = Layer::new(&p);
    match role.as_str() {
        "contend" => contend(&mut l, &p),
        "waiter" => {
            let h = l.open(r"\??\C:\work\db");
            mark(&p, "waiter-ready");
            let started = Instant::now();
            assert_eq!(l.lock(h, 12, 1, false, true), NtStatus::SUCCESS, "granted once the holder lets go");
            assert!(started.elapsed() >= Duration::from_millis(80), "it waited for the other process");
        }
        "holder" => {
            let h = l.open(r"\??\C:\work\db");
            assert_eq!(l.ex(h, 0, 100), NtStatus::SUCCESS);
            mark(&p, "holder-ready");
            std::thread::sleep(Duration::from_secs(30));
        }
        "rounds" => rounds(&mut l, &p, 1000),
        r => panic!("unknown role {r}"),
    }
}

/// The other process of the contest: it opens the file through Z: and the
/// symbolic link, while the parent holds `[10, 20)` exclusive and `[40, 50)`
/// shared through C:.
fn contend(l: &mut Layer, p: &Path) {
    let z = l.open(&z_path(p));
    let link = l.open(r"\??\C:\work\link");
    assert_eq!(l.ex(z, 15, 5), NtStatus::LOCK_NOT_GRANTED, "another process's exclusive range");
    assert_eq!(l.sh(z, 15, 1), NtStatus::LOCK_NOT_GRANTED);
    assert_eq!(l.ex(link, 10, 1), NtStatus::LOCK_NOT_GRANTED, "through the link");
    assert_eq!(l.read(z, 12, 2).0, NtStatus::FILE_LOCK_CONFLICT);
    assert_eq!(l.write(link, 12, b"xx"), NtStatus::FILE_LOCK_CONFLICT);
    assert_eq!(l.read(z, 8, 4).0, NtStatus::FILE_LOCK_CONFLICT, "a read over the start transfers nothing");
    assert_eq!(l.read(z, 0, 5), (NtStatus::SUCCESS, vec![0, 1, 2, 3, 4]), "outside the ranges");
    assert_eq!(l.read(z, 40, 2).0, NtStatus::SUCCESS, "a shared range reads");
    assert_eq!(l.write(z, 41, b"x"), NtStatus::FILE_LOCK_CONFLICT, "but is not written");
    assert_eq!(l.sh(z, 45, 10), NtStatus::SUCCESS, "shared locks share across processes");
    assert_eq!(l.ex(link, 46, 1), NtStatus::LOCK_NOT_GRANTED);
    assert_eq!(l.ex(link, 20, 5), NtStatus::SUCCESS, "adjacent");
    assert_eq!(l.ex(z, 1 << 63, 1), NtStatus::SUCCESS, "past the Linux offsets: not mirrored (D290)");
    mark(p, "contend-ready");
    await_marker(p, "parent-checked");
    // Exit holding [20, 25) and [45, 55): the kernel releases them.
}

/// `count` rounds: open, lock `[0, 8)` (waiting), add one to the counter
/// there, unlock, close. Another process does the same: a lost lock is a
/// lost update. No descriptor may be left behind.
fn rounds(l: &mut Layer, p: &Path, count: u32) {
    // The first open joins the prefix's share catalog, whose two
    // descriptors stay for the process's life (D295).
    let h = l.open(r"\??\C:\work\db");
    l.close(h);
    let before = descriptors();
    for _ in 0..count {
        let h = l.open(r"\??\C:\work\db");
        assert_eq!(l.lock(h, 0, 8, false, true), NtStatus::SUCCESS);
        let (s, v) = l.read(h, 0, 8);
        assert_eq!(s, NtStatus::SUCCESS);
        let n = u64::from_le_bytes(v.try_into().unwrap());
        assert_eq!(l.write(h, 0, &(n + 1).to_le_bytes()), NtStatus::SUCCESS);
        assert_eq!(l.unlock(h, 0, 8), NtStatus::SUCCESS);
        l.close(h);
    }
    assert_eq!(l.nt.byte_range_locks(), 0, "no lock left in the table");
    assert_eq!(descriptors(), before, "no descriptor left behind");
    mark(p, &format!("rounds-done-{}", std::process::id()));
}

#[test]
fn independent_processes_contest_ranges_and_reads_through_aliases() {
    if std::env::var(ROLE).is_ok() {
        return;
    }
    let p = prefix("contest");
    let mut l = Layer::new(&p);
    assert!(l.nt.has_lock_hints(), "the prefix's hint file");
    let c = l.open(r"\??\C:\work\db");
    assert_eq!(l.ex(c, 10, 10), NtStatus::SUCCESS);
    assert_eq!(l.sh(c, 40, 10), NtStatus::SUCCESS);
    let child = spawn("contend", &p);
    await_marker(&p, "contend-ready");
    // The other process's locks, seen from here.
    assert_eq!(l.read(c, 21, 1).0, NtStatus::FILE_LOCK_CONFLICT, "its exclusive [20, 25)");
    assert_eq!(l.ex(c, 47, 1), NtStatus::LOCK_NOT_GRANTED, "its shared [45, 55)");
    assert_eq!(l.ex(c, 1 << 63, 1), NtStatus::SUCCESS, "not mirrored past the Linux offsets (D290)");
    mark(&p, "parent-checked");
    assert!(wait(child, 20), "the contending process");
    // It exited holding its locks: the kernel released them.
    assert_eq!(l.ex(c, 20, 5), NtStatus::SUCCESS);
    assert_eq!(l.ex(c, 50, 5), NtStatus::SUCCESS);
    // A waiting lock in another process is granted when this one lets go.
    let waiter = spawn("waiter", &p);
    await_marker(&p, "waiter-ready");
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(l.unlock(c, 10, 10), NtStatus::SUCCESS);
    assert!(wait(waiter, 20), "the waiting process");
    l.close(c);
    let _ = std::fs::remove_dir_all(&p);
}

#[test]
fn a_killed_holder_leaves_no_lock_and_no_raised_hint_behind() {
    if std::env::var(ROLE).is_ok() {
        return;
    }
    let p = prefix("kill");
    let mut l = Layer::new(&p);
    let h = l.open(r"\??\C:\work\db");
    let mut child = spawn("holder", &p);
    await_marker(&p, "holder-ready");
    assert_eq!(l.ex(h, 50, 1), NtStatus::LOCK_NOT_GRANTED);
    assert_eq!(l.read(h, 0, 1).0, NtStatus::FILE_LOCK_CONFLICT);
    child.kill().unwrap(); // SIGKILL
    child.wait().unwrap();
    assert_eq!(l.read(h, 0, 4), (NtStatus::SUCCESS, vec![0, 1, 2, 3]), "released by the kernel");
    assert_eq!(l.ex(h, 0, 100), NtStatus::SUCCESS, "no orphan lock");
    assert_eq!(l.unlock(h, 0, 100), NtStatus::SUCCESS);
    // The killed process left its bucket raised; a read that finds no lock
    // puts it back (D289), so the hint file is all zero again.
    assert_eq!(l.read(h, 0, 1).0, NtStatus::SUCCESS);
    let hints = std::fs::read(p.join("byte-range-locks")).unwrap();
    assert_eq!(hints.len(), 65_536);
    assert!(hints.iter().all(|&b| b == 0), "no raised bucket left");
    l.close(h);
    let _ = std::fs::remove_dir_all(&p);
}

#[test]
fn a_thousand_rounds_in_two_processes_lose_no_update_and_no_descriptor() {
    if std::env::var(ROLE).is_ok() {
        return;
    }
    let p = prefix("rounds");
    std::fs::write(p.join("drive_c/work/db"), [0u8; 16]).unwrap();
    let a = spawn("rounds", &p);
    let b = spawn("rounds", &p);
    assert!(wait(a, 120), "the first process");
    assert!(wait(b, 120), "the second process");
    let data = std::fs::read(p.join("drive_c/work/db")).unwrap();
    assert_eq!(u64::from_le_bytes(data[..8].try_into().unwrap()), 2000, "every round under the lock");
    let hints = std::fs::read(p.join("byte-range-locks")).unwrap();
    assert!(hints.iter().all(|&b| b == 0), "both processes lowered what they raised");
    let _ = std::fs::remove_dir_all(&p);
}
