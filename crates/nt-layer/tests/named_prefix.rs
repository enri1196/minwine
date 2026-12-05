//! Named pipes across real, independent processes in one prefix (M9 Task 15
//! step 2, D284): this test binary re-executes itself as a second process
//! with its own NT layer on the same prefix, as a second `minwine run`
//! root would be, and as a third on another prefix. No descriptor or
//! object id crosses: the processes meet only through the prefix's
//! `named-pipes` directory.
//!
//! The roles do nothing unless `MINWINE_NPIPE_ROLE` names them.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use guest_mem::{GuestMemory, GuestMemoryExt, GuestPtr, VecMemory, field};
use nt_abi::Limits;
use nt_layer::{CallCtx, NtLayer, Roots, Streams, SystemInfo, Vfs};
use nt_types::abi::{BuffPtr, IoStatusBlock, ObjectAttributes, UnicodeString};
use nt_types::{Handle, NtStatus, RawCall, Sysno};

const ROLE: &str = "MINWINE_NPIPE_ROLE";
const PREFIX: &str = "MINWINE_NPIPE_PREFIX";

const OUT: u64 = 0x1_0000;
const IOSB: u64 = 0x1_0100;
const TIMEOUT: u64 = 0x1_0200;
const OA: u64 = 0x1_0400;
const US: u64 = 0x1_0440;
const NAME: u64 = 0x1_0480;
const BUF: u64 = 0x2_0000;
/// A large region for messages above the host's socket buffer (D285).
const BIG: u64 = 0x1000_0000;
const BIG_LEN: usize = 24 << 20;
const RW: u64 = 0xC010_0000; // GENERIC_READ | GENERIC_WRITE | SYNCHRONIZE
const SYNC: u64 = 0x20; // FILE_SYNCHRONOUS_IO_NONALERT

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
    /// An NT layer whose prefix is `prefix` (it holds `drive_c`).
    fn new(prefix: &Path) -> Layer {
        let drive_c = prefix.join("drive_c");
        std::fs::create_dir_all(&drive_c).unwrap();
        let vfs = Vfs::new(&Roots { drive_c: &drive_c, system32: None, work: None }).unwrap();
        let streams = Streams::new(Box::new(std::io::empty()), Box::new(std::io::sink()), Box::new(std::io::sink()));
        let nt = NtLayer::new(streams, vfs, SystemInfo { number_of_processors: 1, physical_pages: 1 });
        let ctx = nt.startup_info().main_thread;
        let m = VecMemory::new();
        m.map(OUT, 0x1000).map(BUF, 0x1000).map(BIG, BIG_LEN);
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

    fn name(&self, name: &str) {
        let units: Vec<u8> = name.encode_utf16().flat_map(u16::to_le_bytes).collect();
        self.m.write_pod(GuestPtr::new(OA), &ObjectAttributes::new(US, 0x40)).unwrap();
        let n = units.len() as u16;
        let us = UnicodeString { length: n, maximum_length: n, buffer: BuffPtr::new(NAME) };
        self.m.write_pod(GuestPtr::new(US), &us).unwrap();
        self.m.write(NAME, &units).unwrap();
    }

    fn server(&mut self, name: &str) -> (NtStatus, Handle) {
        self.name(name);
        self.m.write_u64(TIMEOUT, (-500_000i64) as u64).unwrap();
        let s =
            self.call(Sysno::NtCreateNamedPipeFile, &[OUT, RW, OA, IOSB, 3, 3, SYNC, 0, 0, 0, 1, 4096, 4096, TIMEOUT]);
        (s, Handle(self.m.read_u64(OUT).unwrap()))
    }

    /// A synchronous message-type server end in message read mode with
    /// 4,096-byte quotas.
    fn message_server(&mut self, name: &str) -> (NtStatus, Handle) {
        self.name(name);
        self.m.write_u64(TIMEOUT, (-500_000i64) as u64).unwrap();
        let s =
            self.call(Sysno::NtCreateNamedPipeFile, &[OUT, RW, OA, IOSB, 3, 3, SYNC, 1, 1, 0, 1, 4096, 4096, TIMEOUT]);
        (s, Handle(self.m.read_u64(OUT).unwrap()))
    }

    /// A write of `data` from the large region.
    fn write_big(&mut self, h: Handle, data: &[u8]) -> (NtStatus, u64) {
        self.m.write(BIG, data).unwrap();
        let s = self.call(Sysno::NtWriteFile, &[h.0, 0, 0, 0, IOSB, BIG, data.len() as u64, 0, 0]);
        (s, self.m.read_pod(information(IOSB)).unwrap())
    }

    /// A read of at most `len` bytes into the large region.
    fn read_big(&mut self, h: Handle, len: usize) -> (NtStatus, Vec<u8>) {
        let s = self.call(Sysno::NtReadFile, &[h.0, 0, 0, 0, IOSB, BIG, len as u64, 0, 0]);
        let n = if s.is_error() { 0 } else { self.m.read_pod(information(IOSB)).unwrap() as usize };
        (s, self.m.read_vec(BIG, n).unwrap())
    }

    fn client(&mut self, name: &str) -> (NtStatus, Handle) {
        self.name(name);
        let s = self.call(Sysno::NtCreateFile, &[OUT, RW, OA, IOSB, 0, 0x80, 3, 1, SYNC | 0x40, 0, 0]);
        (s, Handle(self.m.read_u64(OUT).unwrap()))
    }

    fn write(&mut self, h: Handle, data: &[u8]) -> NtStatus {
        self.m.write(BUF, data).unwrap();
        self.call(Sysno::NtWriteFile, &[h.0, 0, 0, 0, IOSB, BUF, data.len() as u64, 0, 0])
    }

    fn read(&mut self, h: Handle) -> (NtStatus, Vec<u8>) {
        let s = self.call(Sysno::NtReadFile, &[h.0, 0, 0, 0, IOSB, BUF, 64, 0, 0]);
        let n = if s == NtStatus::SUCCESS { self.m.read_pod(information(IOSB)).unwrap() as usize } else { 0 };
        (s, self.m.read_vec(BUF, n).unwrap())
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

fn wait(mut child: std::process::Child) -> bool {
    let end = Instant::now() + Duration::from_secs(20);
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

fn base(tag: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!("minwine-npipe-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&p);
    p
}

/// The roles a re-executed process plays.
#[test]
fn role() {
    let Ok(role) = std::env::var(ROLE) else { return };
    let prefix = PathBuf::from(std::env::var(PREFIX).unwrap());
    let mut l = Layer::new(&prefix);
    match role.as_str() {
        "client" => {
            let (s, c) = l.client(r"\??\pipe\minwine-npipe-prefix");
            assert_eq!(s, NtStatus::SUCCESS, "the same prefix, another process");
            assert_eq!(l.write(c, b"ping"), NtStatus::SUCCESS);
            assert_eq!(l.read(c), (NtStatus::SUCCESS, b"pong".to_vec()));
            assert_eq!(l.read(c).0, NtStatus::PIPE_BROKEN, "the server closed");
        }
        "stress" => stress(&mut l),
        "producer" => producer(&mut l),
        "absent" => {
            let (s, _) = l.client(r"\??\pipe\minwine-npipe-prefix");
            assert_eq!(s, NtStatus::OBJECT_NAME_NOT_FOUND, "another prefix does not share the name");
        }
        r => panic!("unknown role {r}"),
    }
}

#[test]
fn independent_processes_in_one_prefix_share_a_pipe_name_and_another_prefix_does_not() {
    if std::env::var(ROLE).is_ok() {
        return;
    }
    let prefix = base("one");
    let other = base("other");
    let mut l = Layer::new(&prefix);
    let (s, srv) = l.server(r"\??\pipe\minwine-npipe-prefix");
    assert_eq!(s, NtStatus::SUCCESS);
    let client = spawn("client", &prefix);
    // ConnectNamedPipe on the synchronous end waits for the other process.
    let listen = l.call(Sysno::NtFsControlFile, &[srv.0, 0, 0, 0, IOSB, 0x0011_0008, 0, 0, 0, 0]);
    assert!(matches!(listen, NtStatus::SUCCESS | NtStatus::PIPE_CONNECTED), "{listen:?}");
    // The client's ping, through the blocking executor in place.
    assert_eq!(l.read(srv), (NtStatus::SUCCESS, b"ping".to_vec()));
    assert_eq!(l.write(srv, b"pong"), NtStatus::SUCCESS);
    let absent = spawn("absent", &other);
    assert!(wait(absent), "the other prefix's process");
    assert_eq!(l.call(Sysno::NtClose, &[srv.0]), NtStatus::SUCCESS);
    assert!(wait(client), "the client process");
    // The instance is gone with its last handle: its slot and socket too.
    let (s, _) = l.client(r"\??\pipe\minwine-npipe-prefix");
    assert_eq!(s, NtStatus::OBJECT_NAME_NOT_FOUND);
    let _ = std::fs::remove_dir_all(&prefix);
    let _ = std::fs::remove_dir_all(&other);
}

#[test]
fn a_crashed_server_leaves_no_instance_behind() {
    if std::env::var(ROLE).is_ok() {
        return;
    }
    // A process that dies holding an instance: its lock goes with it, so the
    // name is free and a new first instance can take the slot.
    let prefix = base("crash");
    let child = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "crash_role", "--nocapture", "--test-threads=1"])
        .env(ROLE, "crash")
        .env(PREFIX, &prefix)
        .stdin(Stdio::null())
        .spawn()
        .unwrap();
    assert!(!wait(child), "the crash role aborts");
    let mut l = Layer::new(&prefix);
    let (s, _) = l.client(r"\??\pipe\minwine-npipe-crash");
    assert_eq!(s, NtStatus::OBJECT_NAME_NOT_FOUND, "a stale socket file is no instance");
    let (s, _) = l.server(r"\??\pipe\minwine-npipe-crash");
    assert_eq!(s, NtStatus::SUCCESS);
    assert_eq!(l.m.read_pod(information(IOSB)).unwrap(), 2, "FILE_CREATED: the first instance again");
    let (s, _) = l.client(r"\??\pipe\minwine-npipe-crash");
    assert_eq!(s, NtStatus::SUCCESS);
    let _ = std::fs::remove_dir_all(&prefix);
}

#[test]
fn crash_role() {
    if std::env::var(ROLE).as_deref() != Ok("crash") {
        return;
    }
    let prefix = PathBuf::from(std::env::var(PREFIX).unwrap());
    let mut l = Layer::new(&prefix);
    let (s, _srv) = l.server(r"\??\pipe\minwine-npipe-crash");
    assert_eq!(s, NtStatus::SUCCESS);
    std::process::abort();
}

/// 1,000 rounds of connect, transact and disconnect, in a process of its
/// own so its descriptor count is its alone: none leaks, every message
/// arrives (D284).
fn stress(l: &mut Layer) {
    let fds = || std::fs::read_dir("/proc/self/fd").unwrap().count();
    let name = r"\??\pipe\minwine-npipe-stress";
    l.name(name);
    l.m.write_u64(TIMEOUT, (-500_000i64) as u64).unwrap();
    // Message type and read mode, nonblocking (listens answer at once).
    let s = l.call(Sysno::NtCreateNamedPipeFile, &[OUT, RW, OA, IOSB, 3, 3, SYNC, 1, 1, 1, 1, 4096, 4096, TIMEOUT]);
    assert_eq!(s, NtStatus::SUCCESS);
    let srv = Handle(l.m.read_u64(OUT).unwrap());
    let fsctl = |l: &mut Layer, code: u64| l.call(Sysno::NtFsControlFile, &[srv.0, 0, 0, 0, IOSB, code, 0, 0, 0, 0]);
    let mut before = None;
    for round in 0..1001u32 {
        if round == 1 {
            before = Some(fds());
        }
        let (st, c) = l.client(name);
        assert_eq!(st, NtStatus::SUCCESS, "round {round}");
        let msg = round.to_le_bytes();
        assert_eq!(l.write(c, &msg), NtStatus::SUCCESS);
        assert_eq!(l.read(srv), (NtStatus::SUCCESS, msg.to_vec()), "round {round}");
        assert_eq!(l.write(srv, &msg), NtStatus::SUCCESS);
        assert_eq!(l.read(c), (NtStatus::SUCCESS, msg.to_vec()));
        assert_eq!(l.call(Sysno::NtClose, &[c.0]), NtStatus::SUCCESS);
        assert_eq!(fsctl(l, 0x0011_0004), NtStatus::SUCCESS, "disconnect");
        assert_eq!(fsctl(l, 0x0011_0008), NtStatus::PIPE_LISTENING, "listen, nonblocking");
    }
    assert_eq!(Some(fds()), before, "no descriptor leaked over 1,000 rounds");
}

#[test]
fn a_thousand_rounds_leak_no_descriptor() {
    if std::env::var(ROLE).is_ok() {
        return;
    }
    let prefix = base("stress");
    assert!(wait(spawn("stress", &prefix)), "the stress process");
    let _ = std::fs::remove_dir_all(&prefix);
}

fn pattern(n: usize, seed: u32) -> Vec<u8> {
    (0..n as u32).map(|i| i.wrapping_mul(31).wrapping_add(seed).wrapping_add(i >> 9) as u8).collect()
}

/// A message larger than this host's socket send buffer takes (D284's old
/// cap): the doubled `net.core.wmem_max`, plus three records more.
fn huge_len() -> usize {
    let (a, _b) = sys::socket::pair(sys::socket::Kind::SeqPacket).unwrap();
    sys::socket::send_buffer(&a).unwrap() + 3 * 65536 + 17
}

/// The producer: a 10,000-byte message into a 4,096-byte quota waits for
/// the slow reader in the other process, then a message above the socket
/// buffer goes whole (D285).
fn producer(l: &mut Layer) {
    let (s, c) = l.client(r"\??\pipe\minwine-npipe-quota");
    assert_eq!(s, NtStatus::SUCCESS);
    let start = Instant::now();
    assert_eq!(l.write_big(c, &pattern(10_000, 1)), (NtStatus::SUCCESS, 10_000));
    let waited = start.elapsed();
    assert!(waited >= Duration::from_millis(200), "it waited for the reader: {waited:?}");
    let n = huge_len();
    assert!(n + 16 < BIG_LEN);
    assert_eq!(l.write_big(c, &pattern(n, 2)), (NtStatus::SUCCESS, n as u64));
    assert_eq!(l.write_big(c, b"end"), (NtStatus::SUCCESS, 3));
}

#[test]
fn a_producer_in_another_process_waits_for_a_slow_reader_and_a_huge_message_reads_whole() {
    if std::env::var(ROLE).is_ok() {
        return;
    }
    let prefix = base("quota");
    let mut l = Layer::new(&prefix);
    let (s, srv) = l.message_server(r"\??\pipe\minwine-npipe-quota");
    assert_eq!(s, NtStatus::SUCCESS);
    let child = spawn("producer", &prefix);
    let listen = l.call(Sysno::NtFsControlFile, &[srv.0, 0, 0, 0, IOSB, 0x0011_0008, 0, 0, 0, 0]);
    assert!(matches!(listen, NtStatus::SUCCESS | NtStatus::PIPE_CONNECTED), "{listen:?}");
    // The slow reader.
    std::thread::sleep(Duration::from_millis(300));
    let (s, first) = l.read_big(srv, 65536);
    assert_eq!(s, NtStatus::SUCCESS);
    assert!(first == pattern(10_000, 1), "one message of 10,000");
    let n = huge_len();
    let (s, huge) = l.read_big(srv, n + 16);
    assert_eq!(s, NtStatus::SUCCESS);
    assert_eq!(huge.len(), n, "one message above the socket buffer");
    assert!(huge == pattern(n, 2));
    assert_eq!(l.read_big(srv, 64), (NtStatus::SUCCESS, b"end".to_vec()));
    assert!(wait(child), "the producer process");
    let _ = std::fs::remove_dir_all(&prefix);
}
