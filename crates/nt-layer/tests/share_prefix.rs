//! Share modes, delete pending and crash cleanup across real, independent
//! processes in one prefix (M9 Task 15 step 4; D292, D293, D294, D295): this
//! test binary re-executes itself as other processes, each with its own NT
//! layer on the same prefix, as other `minwine run` roots would be. No
//! descriptor or object id crosses: the processes meet only through the
//! files and the prefix's share catalog.
//!
//! The roles do nothing unless `MINWINE_SHARE_ROLE` names them.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use guest_mem::{GuestMemory, GuestMemoryExt, GuestPtr, VecMemory, field};
use nt_abi::Limits;
use nt_layer::{CallCtx, NtLayer, Roots, Streams, SystemInfo, Vfs};
use nt_types::abi::{BuffPtr, IoStatusBlock, ObjectAttributes, UnicodeString};
use nt_types::{Handle, NtStatus, RawCall, Sysno};

const ROLE: &str = "MINWINE_SHARE_ROLE";
const PREFIX: &str = "MINWINE_SHARE_PREFIX";

const OUT: u64 = 0x1_0000;
const IOSB: u64 = 0x1_0100;
const OA: u64 = 0x1_0400;
const US: u64 = 0x1_0440;
const NAME: u64 = 0x1_0480;
const BUF: u64 = 0x2_0000;

const READ: u64 = 0x8010_0000; // GENERIC_READ | SYNCHRONIZE
const RW: u64 = 0xC010_0000; // GENERIC_READ | GENERIC_WRITE | SYNCHRONIZE
const DELETE: u64 = 0x0011_0000; // DELETE | SYNCHRONIZE
const SYNC: u64 = 0x20; // FILE_SYNCHRONOUS_IO_NONALERT
const NON_DIR: u64 = 0x40;
const DOC: u64 = 0x1000; // FILE_DELETE_ON_CLOSE
const OPEN: u64 = 1;
const CREATE: u64 = 2;
const SH_R: u64 = 1;
const SH_RW: u64 = 3;
const SH_ALL: u64 = 7;

nt_types::abi_struct! {
    #[layout(size = 24, no_padding)]
    /// The `OUT` slot (the tests' own layout): `NtCreateFile`'s handle, then
    /// a read's or write's `ByteOffset`.
    #[repr(C)]
    struct Out {
        handle: u64 = 0,
        _hole: u64 = 8,
        io_offset: i64 = 16,
    }
}

/// A read's or write's `ByteOffset`.
const IO_OFFSET: GuestPtr<i64> = field!(GuestPtr::<Out>::new(OUT), Out.io_offset);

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

    fn name(&mut self, name: &str) {
        let units: Vec<u8> = name.encode_utf16().flat_map(u16::to_le_bytes).collect();
        self.m.write_pod(GuestPtr::new(OA), &ObjectAttributes::new(US, 0x40)).unwrap();
        let n = units.len() as u16;
        let us = UnicodeString { length: n, maximum_length: n, buffer: BuffPtr::new(NAME) };
        self.m.write_pod(GuestPtr::new(US), &us).unwrap();
        self.m.write(NAME, &units).unwrap();
    }

    /// `NtCreateFile`: the status and the handle.
    fn create(&mut self, name: &str, access: u64, share: u64, disposition: u64, options: u64) -> (NtStatus, Handle) {
        self.name(name);
        self.m.write_u64(OUT, 0).unwrap();
        let s = self.call(
            Sysno::NtCreateFile,
            &[OUT, access, OA, IOSB, 0, 0x80, share, disposition, SYNC | NON_DIR | options, 0, 0],
        );
        (s, Handle(self.m.read_pod(field!(GuestPtr::<Out>::new(OUT), Out.handle)).unwrap()))
    }

    fn open(&mut self, name: &str, access: u64, share: u64) -> Handle {
        let (s, h) = self.create(name, access, share, OPEN, 0);
        assert_eq!(s, NtStatus::SUCCESS, "open {name}");
        h
    }

    fn close(&mut self, h: Handle) {
        assert_eq!(self.call(Sysno::NtClose, &[h.0]), NtStatus::SUCCESS);
    }

    fn query(&mut self, name: &str) -> NtStatus {
        self.name(name);
        self.call(Sysno::NtQueryAttributesFile, &[OA, BUF])
    }

    fn dispose(&mut self, h: Handle) -> NtStatus {
        self.m.write(BUF, &[1]).unwrap();
        self.call(Sysno::NtSetInformationFile, &[h.0, IOSB, BUF, 1, 13])
    }

    fn read(&mut self, h: Handle, off: u64, len: u64) -> (NtStatus, Vec<u8>) {
        self.m.write_pod(IO_OFFSET, &(off as i64)).unwrap();
        let s = self.call(Sysno::NtReadFile, &[h.0, 0, 0, 0, IOSB, BUF, len, IO_OFFSET.addr(), 0]);
        let n = if s.is_error() { 0 } else { self.m.read_pod(information(IOSB)).unwrap() as usize };
        (s, self.m.read_vec(BUF, n).unwrap())
    }

    fn write(&mut self, h: Handle, off: u64, data: &[u8]) -> NtStatus {
        self.m.write(BUF, data).unwrap();
        self.m.write_pod(IO_OFFSET, &(off as i64)).unwrap();
        self.call(Sysno::NtWriteFile, &[h.0, 0, 0, 0, IOSB, BUF, data.len() as u64, IO_OFFSET.addr(), 0])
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

/// A fresh prefix with `C:\work\db` (16 zero bytes), `C:\work\hard`, a
/// hard link to it, and `C:\work\soft`, a symbolic link to it.
fn prefix(tag: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!("minwine-share-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&p);
    let work = p.join("drive_c/work");
    std::fs::create_dir_all(&work).unwrap();
    std::fs::write(work.join("db"), [0u8; 16]).unwrap();
    std::fs::hard_link(work.join("db"), work.join("hard")).unwrap();
    std::os::unix::fs::symlink(work.join("db"), work.join("soft")).unwrap();
    p
}

/// A file through Z:, the host root (D97).
fn z_path(prefix: &Path, rel: &str) -> String {
    let host = prefix.join("drive_c").join(rel);
    format!(r"\??\Z:{}", host.to_str().unwrap().replace('/', r"\"))
}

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
        "holder" => {
            // Holds `db` unshared, a delete-on-close file alone, and a file
            // whose delete it made pending while the parent holds it too.
            let _db = l.open(r"\??\C:\work\db", RW, 0);
            let (s, _alone) = l.create(r"\??\C:\work\alone", RW | DELETE, SH_ALL, CREATE, DOC);
            assert_eq!(s, NtStatus::SUCCESS);
            await_marker(&p, "parent-holds");
            let held = l.open(r"\??\C:\work\held", DELETE, SH_ALL);
            assert_eq!(l.dispose(held), NtStatus::SUCCESS);
            mark(&p, "holder-ready");
            std::thread::sleep(Duration::from_secs(30));
        }
        "rounds" => rounds(&mut l, &p, 1000),
        r => panic!("unknown role {r}"),
    }
}

/// The other process of the contest: through Z:, a hard link and a
/// symbolic link, against the parent's write open of `db` that shares
/// read only; then it leaves a delete-on-close file the parent holds.
fn contend(l: &mut Layer, p: &Path) {
    assert_eq!(l.create(&z_path(p, "work/db"), RW, SH_ALL, OPEN, 0).0, NtStatus::SHARING_VIOLATION, "Z:");
    assert_eq!(l.create(r"\??\C:\work\hard", RW, SH_ALL, OPEN, 0).0, NtStatus::SHARING_VIOLATION, "hard link");
    assert_eq!(l.create(r"\??\C:\work\soft", READ, SH_R, OPEN, 0).0, NtStatus::SHARING_VIOLATION, "symlink, share");
    let r = l.open(r"\??\C:\work\soft", READ, SH_RW);
    assert_eq!(l.read(r, 0, 4), (NtStatus::SUCCESS, vec![0; 4]));
    l.close(r);
    assert_eq!(l.create(r"\??\C:\work\db", DELETE, SH_ALL, OPEN, 0).0, NtStatus::SHARING_VIOLATION, "delete");
    let (s, d) = l.create(r"\??\C:\work\tmp", RW | DELETE, SH_ALL, CREATE, DOC);
    assert_eq!(s, NtStatus::SUCCESS);
    mark(p, "contend-ready");
    await_marker(p, "parent-opened-tmp");
    l.close(d);
    mark(p, "contend-closed");
    await_marker(p, "parent-checked");
}

/// `count` rounds: an exclusive open of `db` (retried while another
/// process has it), one more in the counter there, close; and a
/// delete-on-close file of its own, gone at its close. A share check that
/// let both in would lose an update.
fn rounds(l: &mut Layer, p: &Path, count: u32) {
    // A path query joins the share catalog, whose two descriptors stay for
    // the process's life (D295).
    assert_eq!(l.query(r"\??\C:\work\db"), NtStatus::SUCCESS);
    let before = descriptors();
    let me = std::process::id();
    for i in 0..count {
        let h = loop {
            match l.create(r"\??\C:\work\db", RW, 0, OPEN, 0) {
                (NtStatus::SUCCESS, h) => break h,
                (NtStatus::SHARING_VIOLATION, _) => std::thread::yield_now(),
                (s, _) => panic!("round {i}: {s:?}"),
            }
        };
        let (s, v) = l.read(h, 0, 8);
        assert_eq!(s, NtStatus::SUCCESS);
        let n = u64::from_le_bytes(v.try_into().unwrap());
        assert_eq!(l.write(h, 0, &(n + 1).to_le_bytes()), NtStatus::SUCCESS);
        l.close(h);
        let name = format!(r"\??\C:\work\t-{me}-{i}");
        let (s, d) = l.create(&name, RW | DELETE, SH_ALL, CREATE, DOC);
        assert_eq!(s, NtStatus::SUCCESS);
        l.close(d);
        assert_eq!(l.query(&name), NtStatus::OBJECT_NAME_NOT_FOUND, "round {i}");
    }
    assert_eq!(l.nt.share_census().unwrap().0, 0, "no record of this process left");
    assert_eq!(descriptors(), before, "no descriptor left behind");
    mark(p, &format!("rounds-done-{me}"));
}

#[test]
fn independent_processes_contest_share_modes_and_deletes_through_aliases() {
    if std::env::var(ROLE).is_ok() {
        return;
    }
    let p = prefix("contest");
    let mut l = Layer::new(&p);
    let db = l.open(r"\??\C:\work\db", RW, SH_R);
    let child = spawn("contend", &p);
    await_marker(&p, "contend-ready");
    // Its delete-on-close file: nothing pending while it is open.
    let tmp = l.open(r"\??\C:\work\tmp", READ, SH_ALL);
    mark(&p, "parent-opened-tmp");
    await_marker(&p, "contend-closed");
    // Its close made the delete pending (D292 rules 5, 6): new opens and
    // name lookups fail, this handle keeps working.
    assert_eq!(l.create(r"\??\C:\work\tmp", READ, SH_ALL, OPEN, 0).0, NtStatus::DELETE_PENDING);
    assert_eq!(l.query(r"\??\C:\work\tmp"), NtStatus::DELETE_PENDING);
    assert!(p.join("drive_c/work/tmp").exists());
    assert_eq!(l.read(tmp, 0, 1).0, NtStatus::END_OF_FILE);
    mark(&p, "parent-checked");
    assert!(wait(child, 20), "the contending process");
    l.close(tmp);
    assert!(!p.join("drive_c/work/tmp").exists(), "the last open, in another process, deleted it");
    l.close(db);
    assert_eq!(l.nt.share_census().unwrap(), (0, 0), "no record left in the prefix");
    let _ = std::fs::remove_dir_all(&p);
}

#[test]
fn a_killed_holder_is_swept_and_its_deletes_happen() {
    if std::env::var(ROLE).is_ok() {
        return;
    }
    let p = prefix("kill");
    std::fs::write(p.join("drive_c/work/held"), b"held").unwrap();
    let mut l = Layer::new(&p);
    let held = l.open(r"\??\C:\work\held", READ, SH_ALL);
    let mut child = spawn("holder", &p);
    mark(&p, "parent-holds");
    await_marker(&p, "holder-ready");
    assert_eq!(l.create(r"\??\C:\work\db", READ, SH_ALL, OPEN, 0).0, NtStatus::SHARING_VIOLATION);
    assert_eq!(l.query(r"\??\C:\work\held"), NtStatus::DELETE_PENDING);
    child.kill().unwrap(); // SIGKILL
    child.wait().unwrap();
    // The killed holder's records are swept by the first lookup that meets
    // them (D293, D295): the file it held unshared opens.
    let db = l.open(r"\??\C:\work\db", RW, 0);
    l.close(db);
    // Its delete-on-close file, which nobody else held, is gone (D292 rule 9).
    assert!(!p.join("drive_c/work/alone").exists(), "deleted by the sweep");
    assert_eq!(l.query(r"\??\C:\work\alone"), NtStatus::OBJECT_NAME_NOT_FOUND);
    // The delete it made pending on a file this process holds stays
    // pending until this process closes it (rule 9).
    assert_eq!(l.create(r"\??\C:\work\held", READ, SH_ALL, OPEN, 0).0, NtStatus::DELETE_PENDING);
    assert_eq!(l.read(held, 0, 4), (NtStatus::SUCCESS, b"held".to_vec()));
    l.close(held);
    assert!(!p.join("drive_c/work/held").exists());
    assert_eq!(l.nt.share_census().unwrap(), (0, 0), "no orphan record");
    let _ = std::fs::remove_dir_all(&p);
}

#[test]
fn a_thousand_rounds_in_two_processes_lose_no_update_and_leave_no_record() {
    if std::env::var(ROLE).is_ok() {
        return;
    }
    let p = prefix("rounds");
    let a = spawn("rounds", &p);
    let b = spawn("rounds", &p);
    assert!(wait(a, 300), "the first process");
    assert!(wait(b, 300), "the second process");
    let data = std::fs::read(p.join("drive_c/work/db")).unwrap();
    assert_eq!(u64::from_le_bytes(data[..8].try_into().unwrap()), 2000, "every round exclusive");
    let left: Vec<_> = std::fs::read_dir(p.join("drive_c/work"))
        .unwrap()
        .filter_map(|e| e.ok())
        .filter(|e| e.file_name().to_string_lossy().starts_with("t-"))
        .collect();
    assert!(left.is_empty(), "every delete-on-close file went: {left:?}");
    let mut l = Layer::new(&p);
    assert_eq!(l.nt.share_census().unwrap(), (0, 0), "no record left in the prefix");
    let _ = std::fs::remove_dir_all(&p);
}
