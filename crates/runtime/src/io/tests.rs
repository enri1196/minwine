//! The reactor with a real ring, real files and pipes, through the gateway
//! and the NT layer's request registry (D255, D257, D258): every check
//! waits "at most 5 s", never for a latency.

use std::io::{Read, Write};
use std::path::PathBuf;
use std::process::{Command, Stdio};

use gateway::NtGateway;
use guest_mem::{DirectMemory, GuestMemory, GuestMemoryExt, GuestPtr, VecMemory};
use nt_abi::Limits;
use nt_layer::{CallCtx, NtLayer, Roots, Streams, SystemInfo, Vfs};
use nt_types::abi::{BuffPtr, FileNotifyInformation, IoStatusBlock, ObjectAttributes, Plain, UnicodeString};
use nt_types::file::access as acc;
use nt_types::sync::event;
use nt_types::{Handle, RawCall, Sysno};

use super::*;

const LIMIT: Duration = Duration::from_secs(5);
const OUT: u64 = 0x1_0000;
const OFF: u64 = 0x1_0100;
const TIMEOUT: u64 = 0x1_0200;
const PIPE_TIMEOUT: u64 = 0x1_0300;
const OA: u64 = 0x1_0400;
const US: u64 = 0x1_0440;
const NAME: u64 = 0x1_0480;
const IOSBS: u64 = 0x10_0000; // 16 bytes per request
const BUFS: u64 = 0x80_0000; // 64 bytes per request
const N: u64 = 10_000;
/// A ring that holds no more than its entries, so that requests come to the
/// backlog.
const ENTRIES: u32 = 128;
const RW: u32 = acc::FILE_GENERIC_READ | acc::FILE_GENERIC_WRITE;

fn iosb(i: u64) -> u64 {
    IOSBS + 16 * i
}

fn buf(i: u64) -> u64 {
    BUFS + 64 * i
}

struct P {
    gw: Arc<InProcessGateway>,
    mem: Arc<VecMemory>,
    ctx: CallCtx,
    dir: PathBuf,
    reactor: Option<Reactor>,
    faults: Arc<Faults>,
}

impl Drop for P {
    fn drop(&mut self) {
        drop(self.reactor.take());
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn ring_available() -> bool {
    match Ring::new(8) {
        Ok(_) => true,
        // A host without io_uring is classified elsewhere (Task 02).
        Err(e) => {
            assert!(matches!(e.raw_os_error(), Some(38 | 1 | 13)), "{e}");
            false
        }
    }
}

impl P {
    fn new(name: &str) -> P {
        Self::with(name, None)
    }

    fn with(name: &str, disabled: Option<&str>) -> P {
        Self::configured(name, disabled, None)
    }

    fn configured(name: &str, disabled: Option<&str>, hold: Option<Duration>) -> P {
        Self::built(name, disabled, hold, |gw| Arc::new(Arc::downgrade(gw)))
    }

    fn built(
        name: &str,
        disabled: Option<&str>,
        hold: Option<Duration>,
        sink: impl FnOnce(&Arc<InProcessGateway>) -> Arc<dyn Sink>,
    ) -> P {
        let dir = std::env::temp_dir().join(format!("minwine-io-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let vfs = Vfs::new(&Roots { drive_c: &dir, system32: Some(&dir), work: Some(&dir) }).unwrap();
        // Named pipes stay in the test's directory (D284).
        std::fs::create_dir_all(dir.join(".pipes")).unwrap();
        assert!(vfs.set_pipe_root(&dir.join(".pipes")));
        let streams = Streams::new(Box::new(std::io::empty()), Box::new(std::io::sink()), Box::new(std::io::sink()));
        let mut nt = NtLayer::new(streams, vfs, SystemInfo { number_of_processors: 1, physical_pages: 1 });
        // These tests drive the reactor: their reads of cached files must
        // reach it, not complete on the calling thread (D392).
        nt.set_try_cached_reads(false);
        let ctx = nt.startup_info().main_thread;
        let mem = Arc::new(VecMemory::new());
        mem.map(OUT, 0x1000).map(IOSBS, (16 * N) as usize).map(BUFS, (64 * N) as usize);
        let gw = Arc::new(InProcessGateway::new(nt, mem.clone(), Limits::default()));
        let faults = Arc::new(Faults::default());
        let config =
            Config { disabled: disabled.map(str::to_string), entries: ENTRIES, faults: Some(faults.clone()), hold };
        let reactor = Reactor::new(sink(&gw), config).unwrap();
        let executor = reactor.executor();
        gw.with_nt_layer(|nt| nt.set_executor(executor));
        P { gw, mem, ctx, dir, reactor: Some(reactor), faults }
    }

    fn reactor(&self) -> &Reactor {
        self.reactor.as_ref().unwrap()
    }

    fn call(&self, nr: Sysno, args: &[u64]) -> NtStatus {
        match self.gw.call(self.ctx, &RawCall::new(nr, args)) {
            gateway::Completion::Return(s) => s,
            c => panic!("{c:?}"),
        }
    }

    fn file(&self, name: &str, data: &[u8]) -> Handle {
        let path = self.dir.join(name);
        std::fs::write(&path, data).unwrap();
        let f = std::fs::OpenOptions::new().read(true).write(true).open(&path).unwrap();
        self.gw.with_nt_layer(|nt| nt.insert_host_file(f, name, 0, RW)).unwrap()
    }

    /// An asynchronous file object on a pipe's read end, and the write end.
    fn pipe_reader(&self) -> (Handle, std::io::PipeWriter) {
        let (r, w) = std::io::pipe().unwrap();
        let f = std::fs::File::from(OwnedFd::from(r));
        (self.gw.with_nt_layer(|nt| nt.insert_host_file(f, "pipe", 0, RW)).unwrap(), w)
    }

    /// An asynchronous file object on a pipe's write end, and the read end.
    fn pipe_writer(&self) -> (Handle, std::io::PipeReader) {
        let (r, w) = std::io::pipe().unwrap();
        let f = std::fs::File::from(OwnedFd::from(w));
        (self.gw.with_nt_layer(|nt| nt.insert_host_file(f, "pipe", 0, RW)).unwrap(), r)
    }

    /// `NtCreateNamedPipeFile` of `name` (absolute; empty with `root` for an
    /// anonymous instance), asynchronous, 4 KiB quotas.
    fn pipe_server(&self, root: Handle, name: &str, access: u32, kind: u32) -> (NtStatus, Handle) {
        self.set_oa(root, name);
        self.mem.write_u64(PIPE_TIMEOUT, (-500_000i64) as u64).unwrap();
        let s = self.call(
            Sysno::NtCreateNamedPipeFile,
            &[OUT, access as u64, OA, iosb(N - 1), 3, 3, 0, kind as u64, kind as u64, 0, 1, 4096, 4096, PIPE_TIMEOUT],
        );
        (s, Handle(self.mem.read_u64(OUT).unwrap()))
    }

    /// `NtCreateFile` of `name` relative to `root`, asynchronous.
    fn pipe_open(&self, root: Handle, name: &str, access: u32) -> (NtStatus, Handle) {
        self.set_oa(root, name);
        let s = self.call(Sysno::NtCreateFile, &[OUT, access as u64, OA, iosb(N - 1), 0, 0x80, 3, 1, 0x40, 0, 0]);
        (s, Handle(self.mem.read_u64(OUT).unwrap()))
    }

    fn set_oa(&self, root: Handle, name: &str) {
        let units: Vec<u8> = name.encode_utf16().flat_map(u16::to_le_bytes).collect();
        let oa = ObjectAttributes { root_directory: root.0, ..ObjectAttributes::new(US, 0x40) };
        self.mem.write_pod(GuestPtr::new(OA), &oa).unwrap();
        let n = units.len() as u16;
        let us = UnicodeString { length: n, maximum_length: n, buffer: BuffPtr::new(NAME) };
        self.mem.write_pod(GuestPtr::new(US), &us).unwrap();
        self.mem.write(NAME, &units).unwrap();
    }

    fn event(&self) -> Handle {
        let s = self.call(Sysno::NtCreateEvent, &[OUT, event::ALL_ACCESS as u64, 0, event::NOTIFICATION as u64, 0]);
        assert_eq!(s, NtStatus::SUCCESS);
        Handle(self.mem.read_u64(OUT).unwrap())
    }

    /// `NtReadFile`/`NtWriteFile` of request slot `i` (its IOSB and buffer).
    fn io(&self, nr: Sysno, h: Handle, e: Handle, i: u64, len: u64, offset: u64) -> NtStatus {
        self.mem.write_u64(OFF, offset).unwrap();
        self.call(nr, &[h.0, e.0, 0, 0, iosb(i), buf(i), len, OFF, 0])
    }

    /// Wait for an event as a guest thread would: outside the NT-layer lock.
    fn wait(&self, e: Handle) -> NtStatus {
        self.mem.write_u64(TIMEOUT, (-(LIMIT.as_nanos() as i64 / 100)) as u64).unwrap();
        self.call(Sysno::NtWaitForSingleObject, &[e.0, 0, TIMEOUT])
    }

    fn iosb(&self, i: u64) -> (NtStatus, u64) {
        let b = self.mem.read_pod(GuestPtr::<IoStatusBlock>::new(iosb(i))).unwrap();
        (NtStatus(b.status as u32), b.information)
    }

    fn cancel(&self, h: Handle, request: u64) -> NtStatus {
        self.call(Sysno::NtCancelIoFileEx, &[h.0, request, OUT])
    }

    fn idle(&self) -> bool {
        self.gw.with_nt_layer(|nt| nt.requests().is_empty() && nt.requests().staged() == 0)
    }

    fn until(&self, what: &str, f: impl Fn() -> bool) {
        let end = Instant::now() + LIMIT;
        while !f() {
            assert!(Instant::now() < end, "timed out waiting for {what}");
            std::thread::sleep(Duration::from_millis(1));
        }
    }
}

#[test]
fn regular_file_reads_and_writes_complete_after_their_call_returned() {
    if !ring_available() {
        return;
    }
    let p = P::new("file");
    let f = p.file("data.bin", b"0123456789abcdef");
    let e = p.event();
    p.mem.write(iosb(0), &[0xEE; 16]).unwrap();
    assert_eq!(p.io(Sysno::NtReadFile, f, e, 0, 8, 4), NtStatus::PENDING);
    assert_eq!(p.wait(e), NtStatus::SUCCESS);
    assert_eq!(p.iosb(0), (NtStatus::SUCCESS, 8));
    assert_eq!(p.mem.read_vec(buf(0), 8).unwrap(), b"456789ab");

    let e2 = p.event();
    p.mem.write(buf(1), b"WXYZ").unwrap();
    assert_eq!(p.io(Sysno::NtWriteFile, f, e2, 1, 4, 14), NtStatus::PENDING);
    assert_eq!(p.wait(e2), NtStatus::SUCCESS);
    assert_eq!(p.iosb(1), (NtStatus::SUCCESS, 4));
    assert_eq!(std::fs::read(p.dir.join("data.bin")).unwrap(), b"0123456789abcdWXYZ", "an independent read");

    // At and past the end of the file.
    let e3 = p.event();
    assert_eq!(p.io(Sysno::NtReadFile, f, e3, 2, 8, 100), NtStatus::PENDING);
    assert_eq!(p.wait(e3), NtStatus::SUCCESS);
    assert_eq!(p.iosb(2), (NtStatus::END_OF_FILE, 0));
    let e4 = p.event();
    assert_eq!(p.io(Sysno::NtReadFile, f, e4, 3, 8, 14), NtStatus::PENDING);
    assert_eq!(p.wait(e4), NtStatus::SUCCESS);
    assert_eq!(p.iosb(3), (NtStatus::SUCCESS, 4), "up to the end of the file");
    p.until("retirement", || p.idle());
}

#[test]
fn pipe_reads_pend_until_data_and_return_what_one_read_got() {
    if !ring_available() {
        return;
    }
    let p = P::new("pipe");
    let (h, mut w) = p.pipe_reader();
    let e = p.event();
    assert_eq!(p.io(Sysno::NtReadFile, h, e, 0, 64, 0), NtStatus::PENDING);
    std::thread::sleep(Duration::from_millis(20));
    assert!(!p.gw.with_nt_layer(|nt| nt.requests().is_empty()), "nothing to read: still pending");
    w.write_all(b"hello").unwrap();
    assert_eq!(p.wait(e), NtStatus::SUCCESS);
    assert_eq!(p.iosb(0), (NtStatus::SUCCESS, 5));
    assert_eq!(p.mem.read_vec(buf(0), 5).unwrap(), b"hello");
    // The writer closes: end of file.
    let e = p.event();
    assert_eq!(p.io(Sysno::NtReadFile, h, e, 1, 64, 0), NtStatus::PENDING);
    drop(w);
    assert_eq!(p.wait(e), NtStatus::SUCCESS);
    assert_eq!(p.iosb(1), (NtStatus::END_OF_FILE, 0));

    // A pipe write, read back independently.
    let (h, mut r) = p.pipe_writer();
    let e = p.event();
    p.mem.write(buf(2), b"through the ring").unwrap();
    assert_eq!(p.io(Sysno::NtWriteFile, h, e, 2, 16, 0), NtStatus::PENDING);
    assert_eq!(p.wait(e), NtStatus::SUCCESS);
    assert_eq!(p.iosb(2), (NtStatus::SUCCESS, 16));
    let mut got = [0u8; 16];
    r.read_exact(&mut got).unwrap();
    assert_eq!(&got, b"through the ring");
    // The reader closes: a broken pipe.
    drop(r);
    let e = p.event();
    assert_eq!(p.io(Sysno::NtWriteFile, h, e, 3, 4, 0), NtStatus::PENDING);
    assert_eq!(p.wait(e), NtStatus::SUCCESS);
    assert_eq!(p.iosb(3).0, NtStatus::PIPE_BROKEN);
    p.until("retirement", || p.idle());
}

#[test]
fn a_zero_length_pipe_read_pends_until_data_and_leaves_it_queued() {
    // D284 (observed natively): the reactor waits for readiness, completes
    // with 0 bytes and consumes nothing; a cancel and the writer's close end
    // it; with data queued it completes before the call returns.
    if !ring_available() {
        return;
    }
    let p = P::new("zero-read");
    let (s, root) = p.pipe_open(Handle::NULL, r"\Device\NamedPipe\", acc::GENERIC_READ | acc::SYNCHRONIZE);
    assert_eq!(s, NtStatus::SUCCESS);
    let (s, r) = p.pipe_server(root, "", acc::GENERIC_READ | acc::FILE_WRITE_ATTRIBUTES | acc::SYNCHRONIZE, 0);
    assert_eq!(s, NtStatus::SUCCESS);
    let (s, w) = p.pipe_open(r, "", acc::GENERIC_WRITE | acc::FILE_READ_ATTRIBUTES | acc::SYNCHRONIZE);
    assert_eq!(s, NtStatus::SUCCESS);
    let e = p.event();
    assert_eq!(p.io(Sysno::NtReadFile, r, e, 0, 0, 0), NtStatus::PENDING);
    std::thread::sleep(Duration::from_millis(300));
    assert!(!p.gw.with_nt_layer(|nt| nt.requests().is_empty()), "nothing queued: still pending");
    p.mem.write(buf(1), b"hello").unwrap();
    let e1 = p.event();
    assert_eq!(p.io(Sysno::NtWriteFile, w, e1, 1, 5, 0), NtStatus::PENDING);
    assert_eq!(p.wait(e1), NtStatus::SUCCESS);
    assert_eq!(p.wait(e), NtStatus::SUCCESS);
    assert_eq!(p.iosb(0), (NtStatus::SUCCESS, 0));
    // With data queued: success before the call returns, nothing consumed.
    let e2 = p.event();
    assert_eq!(p.io(Sysno::NtReadFile, r, e2, 2, 0, 0), NtStatus::SUCCESS);
    let e3 = p.event();
    assert_eq!(p.io(Sysno::NtReadFile, r, e3, 3, 64, 0), NtStatus::PENDING, "a ring read (D257)");
    assert_eq!(p.wait(e3), NtStatus::SUCCESS);
    assert_eq!(p.iosb(3), (NtStatus::SUCCESS, 5), "the five bytes stayed for it");
    // A cancel ends a pending zero read.
    let e4 = p.event();
    assert_eq!(p.io(Sysno::NtReadFile, r, e4, 4, 0, 0), NtStatus::PENDING);
    assert_eq!(p.cancel(r, iosb(4)), NtStatus::SUCCESS);
    assert_eq!(p.wait(e4), NtStatus::SUCCESS);
    assert_eq!(p.iosb(4).0, NtStatus::CANCELLED);
    // The writer's close ends one with STATUS_PIPE_BROKEN.
    let e5 = p.event();
    assert_eq!(p.io(Sysno::NtReadFile, r, e5, 5, 0, 0), NtStatus::PENDING);
    assert_eq!(p.call(Sysno::NtClose, &[w.0]), NtStatus::SUCCESS);
    assert_eq!(p.wait(e5), NtStatus::SUCCESS);
    assert_eq!(p.iosb(5).0, NtStatus::PIPE_BROKEN);
    p.until("retirement", || p.idle());
}

#[test]
fn a_named_pipe_listen_and_message_reads_complete_on_the_reactor() {
    if !ring_available() {
        return;
    }
    let p = P::new("named");
    let duplex = acc::GENERIC_READ | acc::GENERIC_WRITE | acc::SYNCHRONIZE;
    let (s, srv) = p.pipe_server(Handle::NULL, r"\??\pipe\reactor", duplex, 1);
    assert_eq!(s, NtStatus::SUCCESS);
    let e = p.event();
    let listen =
        |e: Handle, i: u64| p.call(Sysno::NtFsControlFile, &[srv.0, e.0, 0, 0, iosb(i), 0x0011_0008, 0, 0, 0, 0]);
    assert_eq!(listen(e, 0), NtStatus::PENDING);
    std::thread::sleep(Duration::from_millis(100));
    assert!(!p.gw.with_nt_layer(|nt| nt.requests().is_empty()), "no client: still pending");
    let (s, cl) = p.pipe_open(Handle::NULL, r"\??\pipe\reactor", duplex);
    assert_eq!(s, NtStatus::SUCCESS);
    assert_eq!(p.wait(e), NtStatus::SUCCESS);
    assert_eq!(p.iosb(0), (NtStatus::SUCCESS, 0));
    // A message read pends until a message, and a short buffer keeps the rest.
    let e1 = p.event();
    assert_eq!(p.io(Sysno::NtReadFile, srv, e1, 1, 4, 0), NtStatus::PENDING);
    p.mem.write(buf(2), b"0123456789").unwrap();
    let e2 = p.event();
    assert_eq!(p.io(Sysno::NtWriteFile, cl, e2, 2, 10, 0), NtStatus::PENDING);
    assert_eq!(p.wait(e2), NtStatus::SUCCESS);
    assert_eq!(p.iosb(2), (NtStatus::SUCCESS, 10));
    assert_eq!(p.wait(e1), NtStatus::SUCCESS);
    assert_eq!(p.iosb(1), (NtStatus::BUFFER_OVERFLOW, 4));
    assert_eq!(p.mem.read_vec(buf(1), 4).unwrap(), b"0123");
    let e3 = p.event();
    assert_eq!(p.io(Sysno::NtReadFile, srv, e3, 3, 64, 0), NtStatus::SUCCESS, "the rest, at once");
    assert_eq!(p.iosb(3), (NtStatus::SUCCESS, 6));
    assert_eq!(p.mem.read_vec(buf(3), 6).unwrap(), b"456789");
    // A disconnect ends the client's pending read with 233's status.
    let e4 = p.event();
    assert_eq!(p.io(Sysno::NtReadFile, cl, e4, 4, 64, 0), NtStatus::PENDING);
    assert_eq!(p.call(Sysno::NtFsControlFile, &[srv.0, 0, 0, 0, iosb(5), 0x0011_0004, 0, 0, 0, 0]), NtStatus::SUCCESS);
    assert_eq!(p.wait(e4), NtStatus::SUCCESS);
    assert_eq!(p.iosb(4).0, NtStatus::PIPE_DISCONNECTED);
    // A pending listen when the server closes ends STATUS_PIPE_BROKEN.
    let e6 = p.event();
    assert_eq!(listen(e6, 6), NtStatus::PENDING);
    assert_eq!(p.call(Sysno::NtClose, &[srv.0]), NtStatus::SUCCESS);
    assert_eq!(p.wait(e6), NtStatus::SUCCESS);
    assert_eq!(p.iosb(6).0, NtStatus::PIPE_BROKEN);
    p.until("retirement", || p.idle());
}

/// The oldest read gets what comes first (inferred for Windows: Learn says it
/// of no pipe), also past one that is cancelled in the middle, and a later
/// call does not take what an older one waits for.
#[test]
fn the_pending_reads_of_a_pipe_end_complete_in_their_order() {
    if !ring_available() {
        return;
    }
    let p = P::new("order");
    let duplex = acc::GENERIC_READ | acc::GENERIC_WRITE | acc::SYNCHRONIZE;
    let (s, srv) = p.pipe_server(Handle::NULL, r"\??\pipe\order", duplex, 1);
    assert_eq!(s, NtStatus::SUCCESS);
    let (s, cl) = p.pipe_open(Handle::NULL, r"\??\pipe\order", duplex);
    assert_eq!(s, NtStatus::SUCCESS);
    for round in 0..50 {
        let e: Vec<Handle> = (0..6).map(|_| p.event()).collect();
        for i in 0..5 {
            assert_eq!(p.io(Sysno::NtReadFile, srv, e[i as usize], i, 8, 0), NtStatus::PENDING);
        }
        // The first, which polls, and one behind it.
        for i in [0, 2] {
            assert_eq!(p.cancel(srv, iosb(i)), NtStatus::SUCCESS);
        }
        // All messages at once, and a read that comes just then.
        for i in [1u64, 3, 4, 5] {
            p.mem.write(buf(100 + i), &[b'0' + i as u8]).unwrap();
            let s = p.io(Sysno::NtWriteFile, cl, Handle::NULL, 100 + i, 1, 0);
            assert!(!s.is_error(), "{s:?}");
        }
        let last = p.io(Sysno::NtReadFile, srv, e[5], 5, 8, 0);
        assert!(!last.is_error(), "{last:?}");
        for (i, &e) in e.iter().enumerate() {
            assert_eq!(p.wait(e), NtStatus::SUCCESS);
            assert_eq!(p.call(Sysno::NtClose, &[e.0]), NtStatus::SUCCESS);
            let i = i as u64;
            if matches!(i, 0 | 2) {
                assert_eq!(p.iosb(i).0, NtStatus::CANCELLED, "{round}: {i}");
            } else {
                assert_eq!(p.iosb(i), (NtStatus::SUCCESS, 1), "{round}: {i}");
                assert_eq!(p.mem.read_vec(buf(i), 1).unwrap(), [b'0' + i as u8], "{round}: {i}");
            }
        }
        p.until("retirement", || p.idle());
    }
    // What ends the pipe ends them all.
    let e: Vec<Handle> = (0..3).map(|_| p.event()).collect();
    for i in 0..3 {
        assert_eq!(p.io(Sysno::NtReadFile, srv, e[i as usize], i, 8, 0), NtStatus::PENDING);
    }
    assert_eq!(p.call(Sysno::NtClose, &[cl.0]), NtStatus::SUCCESS);
    for i in 0..3 {
        assert_eq!(p.wait(e[i as usize]), NtStatus::SUCCESS);
        assert_eq!(p.iosb(i).0, NtStatus::PIPE_BROKEN);
    }
    p.until("retirement", || p.idle());
}

#[test]
fn a_mailslot_read_ends_with_a_message_its_time_or_a_cancel() {
    if !ring_available() {
        return;
    }
    let p = P::new("mailslot");
    p.gw.with_nt_layer(|nt| nt.set_try_cached_reads(true));
    let name = r"\??\mailslot\reactor";
    // 200 ms.
    p.mem.write_u64(PIPE_TIMEOUT, (-2_000_000i64) as u64).unwrap();
    p.set_oa(Handle::NULL, name);
    let read = (acc::GENERIC_READ | acc::SYNCHRONIZE) as u64;
    let a = [OUT, read, OA, iosb(N - 1), 0, 0, 0, PIPE_TIMEOUT];
    assert_eq!(p.call(Sysno::NtCreateMailslotFile, &a), NtStatus::SUCCESS);
    let srv = Handle(p.mem.read_u64(OUT).unwrap());
    let (s, cl) = p.pipe_open(Handle::NULL, name, acc::GENERIC_WRITE | acc::SYNCHRONIZE);
    assert_eq!(s, NtStatus::SUCCESS);
    // Two wait: the message goes to the first, the other's time ends.
    let start = std::time::Instant::now();
    let (e1, e2) = (p.event(), p.event());
    // One without an offset, which a mailslot does not need.
    let read = [srv.0, e1.0, 0, 0, iosb(1), buf(1), 16, 0, 0];
    assert_eq!(p.call(Sysno::NtReadFile, &read), NtStatus::PENDING);
    assert_eq!(p.io(Sysno::NtReadFile, srv, e2, 2, 16, 0), NtStatus::PENDING);
    p.mem.write(buf(3), b"hello").unwrap();
    assert_eq!(p.io(Sysno::NtWriteFile, cl, p.event(), 3, 5, 0), NtStatus::SUCCESS);
    assert_eq!((p.wait(e1), p.wait(e2)), (NtStatus::SUCCESS, NtStatus::SUCCESS));
    assert!(start.elapsed() >= Duration::from_millis(200));
    assert_eq!((p.iosb(1), p.iosb(2).0), ((NtStatus::SUCCESS, 5), NtStatus::IO_TIMEOUT));
    // A cancel comes before the time.
    let e4 = p.event();
    assert_eq!(p.io(Sysno::NtReadFile, srv, e4, 4, 16, 0), NtStatus::PENDING);
    assert_eq!(p.cancel(srv, 0), NtStatus::SUCCESS);
    assert_eq!(p.wait(e4), NtStatus::SUCCESS);
    assert_eq!(p.iosb(4).0, NtStatus::CANCELLED);
    // So does the last close.
    let e5 = p.event();
    assert_eq!(p.io(Sysno::NtReadFile, srv, e5, 5, 16, 0), NtStatus::PENDING);
    assert_eq!(p.call(Sysno::NtClose, &[srv.0]), NtStatus::SUCCESS);
    assert_eq!(p.wait(e5), NtStatus::SUCCESS);
    assert_eq!(p.iosb(5).0, NtStatus::CANCELLED);
    p.until("retirement", || p.idle());
}

/// Read `n` bytes from `h` with overlapped reads into request slot 9000's
/// buffer region, as a guest reader would.
fn drain_reads(p: &P, h: Handle, n: usize, mut after: impl FnMut(usize)) -> Vec<u8> {
    let mut got = Vec::new();
    while got.len() < n {
        let want = (n - got.len()).min(4096) as u64;
        let e = p.event();
        match p.io(Sysno::NtReadFile, h, e, 9000, want, 0) {
            NtStatus::SUCCESS => {}
            NtStatus::PENDING => assert_eq!(p.wait(e), NtStatus::SUCCESS),
            s => panic!("read: {s:?}"),
        }
        let (s, k) = p.iosb(9000);
        assert_eq!(s, NtStatus::SUCCESS);
        got.extend(p.mem.read_vec(buf(9000), k as usize).unwrap());
        assert_eq!(p.call(Sysno::NtClose, &[e.0]), NtStatus::SUCCESS);
        after(got.len());
    }
    got
}

fn open_fds() -> usize {
    std::fs::read_dir("/proc/self/fd").unwrap().count()
}

#[test]
fn a_named_pipe_write_larger_than_the_quota_pends_until_the_reader_drains_it() {
    // D285: it pends with every byte visible, completes whole once what is
    // unread fits the quota; the reader's close and a cancel end it.
    if !ring_available() {
        return;
    }
    let p = P::new("named-quota");
    let duplex = acc::GENERIC_READ | acc::GENERIC_WRITE | acc::SYNCHRONIZE;
    let (s, srv) = p.pipe_server(Handle::NULL, r"\??\pipe\quota", duplex, 0);
    assert_eq!(s, NtStatus::SUCCESS);
    let (s, cl) = p.pipe_open(Handle::NULL, r"\??\pipe\quota", duplex);
    assert_eq!(s, NtStatus::SUCCESS);
    let data: Vec<u8> = (0..10_000u32).map(|i| (i * 13 + 5) as u8).collect();
    p.mem.write(buf(0), &data).unwrap();
    let mut fds = 0;
    for round in 0..1000 {
        if round == 1 {
            // After the ring and its thread exist.
            fds = open_fds();
        }
        let e = p.event();
        p.mem.write_pod(GuestPtr::new(iosb(0)), &IoStatusBlock::default()).unwrap();
        assert_eq!(p.io(Sysno::NtWriteFile, cl, e, 0, 10_000, 0), NtStatus::PENDING);
        if round == 0 {
            std::thread::sleep(Duration::from_millis(100));
            assert_eq!(p.iosb(0), (NtStatus(0), 0), "it waits for the reader");
        }
        let got = drain_reads(&p, srv, 10_000, |n| {
            if round == 0 && n == 4096 {
                std::thread::sleep(Duration::from_millis(50));
                assert_eq!(p.iosb(0), (NtStatus(0), 0), "5,904 unread: more than the quota");
            }
        });
        assert!(got == data, "round {round}: every byte in order");
        assert_eq!(p.wait(e), NtStatus::SUCCESS);
        assert_eq!(p.iosb(0), (NtStatus::SUCCESS, 10_000));
        assert_eq!(p.call(Sysno::NtClose, &[e.0]), NtStatus::SUCCESS);
    }
    p.until("retirement", || p.idle());
    // Other tests of this binary open and close descriptors concurrently, more
    // than a hundred at times: a leak of one a round would be 999.
    assert!(open_fds() < fds + 500, "no descriptor left by 1,000 rounds: {} then {}", fds, open_fds());
    // A cancel of a waiting write: STATUS_CANCELLED.
    let e = p.event();
    assert_eq!(p.io(Sysno::NtWriteFile, cl, e, 0, 10_000, 0), NtStatus::PENDING);
    std::thread::sleep(Duration::from_millis(20));
    assert_eq!(p.cancel(cl, 0), NtStatus::SUCCESS);
    assert_eq!(p.wait(e), NtStatus::SUCCESS);
    assert_eq!(p.iosb(0).0, NtStatus::CANCELLED);
    let _ = drain_reads(&p, srv, 10_000, |_| {});
    // The reader closes with a write waiting: STATUS_PIPE_BROKEN.
    let e = p.event();
    assert_eq!(p.io(Sysno::NtWriteFile, cl, e, 0, 10_000, 0), NtStatus::PENDING);
    assert_eq!(p.call(Sysno::NtClose, &[srv.0]), NtStatus::SUCCESS);
    assert_eq!(p.wait(e), NtStatus::SUCCESS);
    assert_eq!(p.iosb(0).0, NtStatus::PIPE_BROKEN);
    p.until("retirement", || p.idle());
}

#[test]
fn ten_thousand_requests_stay_within_the_bounds_and_move_every_byte() {
    if !ring_available() {
        return;
    }
    let p = P::new("stress");
    let f = p.file("stress.bin", &[]);
    let pattern = |i: u64| -> Vec<u8> { (0..64u64).map(|k| (i * 7 + k) as u8).collect() };
    let mut most_live = 0;
    let mut most_staged = 0;
    let mut refused = 0u64;
    // Writes: each request its own 64 bytes at its own offset.
    for i in 0..N {
        p.mem.write(buf(i), &pattern(i)).unwrap();
        loop {
            match p.io(Sysno::NtWriteFile, f, Handle::NULL, i, 64, i * 64) {
                NtStatus::PENDING => break,
                // The request bound (D255): back off and retry.
                NtStatus::INSUFFICIENT_RESOURCES => {
                    refused += 1;
                    std::thread::sleep(Duration::from_micros(100));
                }
                s => panic!("write {i}: {s:?}"),
            }
        }
        let (live, staged) = p.gw.with_nt_layer(|nt| (nt.requests().len(), nt.requests().staged()));
        most_live = most_live.max(live);
        most_staged = most_staged.max(staged);
    }
    p.until("the writes", || p.idle());
    for i in 0..N {
        assert_eq!(p.iosb(i), (NtStatus::SUCCESS, 64), "write {i}");
    }
    let bytes = std::fs::read(p.dir.join("stress.bin")).unwrap();
    assert_eq!(bytes.len() as u64, 64 * N);
    for i in 0..N {
        assert_eq!(&bytes[(i * 64) as usize..][..64], &pattern(i)[..], "independent check of write {i}");
    }
    // Reads back into fresh buffers.
    for i in 0..N {
        p.mem.write(buf(i), &[0u8; 64]).unwrap();
        loop {
            match p.io(Sysno::NtReadFile, f, Handle::NULL, i, 64, i * 64) {
                NtStatus::PENDING => break,
                NtStatus::INSUFFICIENT_RESOURCES => {
                    refused += 1;
                    std::thread::sleep(Duration::from_micros(100));
                }
                s => panic!("read {i}: {s:?}"),
            }
        }
    }
    p.until("the reads", || p.idle());
    for i in 0..N {
        assert_eq!(p.iosb(i), (NtStatus::SUCCESS, 64));
        assert_eq!(p.mem.read_vec(buf(i), 64).unwrap(), pattern(i), "read {i}");
    }
    let stats = p.reactor().stats();
    let (in_flight, backlog) =
        (stats.most_in_flight.load(Ordering::Relaxed), stats.most_backlog.load(Ordering::Relaxed));
    assert!(in_flight < ENTRIES as usize, "the ring never held more than its entries: {in_flight}");
    assert!(backlog <= QUEUE_CAPACITY, "{backlog}");
    assert!(most_live <= 4096 && most_staged <= 256 << 20, "{most_live} {most_staged}");
    assert_eq!(stats.completed.load(Ordering::Relaxed), 2 * N);
    let report = format!(
        "requests {} completed {} most live {most_live} most staged {most_staged} most in ring {in_flight} most backlog {backlog} refused by the bound {refused} stale {}",
        2 * N,
        stats.completed.load(Ordering::Relaxed),
        stats.stale.load(Ordering::Relaxed)
    );
    println!("stress: {report}");
}

#[test]
fn a_cancelled_pipe_read_completes_cancelled_and_retires_after_both_completions() {
    if !ring_available() {
        return;
    }
    let p = P::new("cancel");
    let (h, mut w) = p.pipe_reader();
    let e = p.event();
    assert_eq!(p.cancel(h, 0), NtStatus::NOT_FOUND, "nothing pending");
    assert_eq!(p.io(Sysno::NtReadFile, h, e, 0, 16, 0), NtStatus::PENDING);
    assert_eq!(p.cancel(h, iosb(1)), NtStatus::NOT_FOUND, "another IO_STATUS_BLOCK");
    assert_eq!(p.cancel(h, iosb(0)), NtStatus::SUCCESS);
    assert_eq!(p.wait(e), NtStatus::SUCCESS, "the waiter is released");
    assert_eq!(p.iosb(0), (NtStatus::CANCELLED, 0));
    p.until("retirement", || p.idle());
    // The buffer stayed with the ring until the original completion: a
    // later write reaches a new read, not the old one.
    let e = p.event();
    assert_eq!(p.io(Sysno::NtReadFile, h, e, 1, 16, 0), NtStatus::PENDING);
    w.write_all(b"after").unwrap();
    assert_eq!(p.wait(e), NtStatus::SUCCESS);
    assert_eq!(p.iosb(1), (NtStatus::SUCCESS, 5));
    assert_eq!(p.mem.read_vec(buf(0), 5).unwrap(), [0u8; 5], "the cancelled read's buffer was never written");
    // Completed first, cancelled after: too late, not found.
    assert_eq!(p.cancel(h, 0), NtStatus::NOT_FOUND);
}

#[test]
fn cancel_and_completion_race_and_exactly_one_outcome_is_published() {
    if !ring_available() {
        return;
    }
    let p = Arc::new(P::new("race"));
    let (h, mut w) = p.pipe_reader();
    let (mut won, mut lost) = (0, 0);
    let mut moved = 0usize;
    for round in 0..300u64 {
        let e = p.event();
        p.mem.write(iosb(0), &[0xEE; 16]).unwrap();
        assert_eq!(p.io(Sysno::NtReadFile, h, e, 0, 4, 0), NtStatus::PENDING);
        let canceller = {
            let p = p.clone();
            std::thread::spawn(move || {
                if round % 2 == 0 {
                    std::thread::yield_now();
                }
                p.cancel(h, 0)
            })
        };
        if round % 3 != 0 {
            w.write_all(b"abcd").unwrap();
        }
        let c = canceller.join().unwrap();
        assert!(matches!(c, NtStatus::SUCCESS | NtStatus::NOT_FOUND), "{c:?}");
        assert_eq!(p.wait(e), NtStatus::SUCCESS, "round {round}: the waiter is released once");
        match p.iosb(0) {
            (NtStatus::SUCCESS, n) => {
                won += 1;
                moved += n as usize;
                assert_eq!(p.mem.read_vec(buf(0), n as usize).unwrap(), &b"abcd"[..n as usize]);
            }
            (NtStatus::CANCELLED, 0) => lost += 1,
            other => panic!("round {round}: {other:?}"),
        }
        p.until("retirement", || p.idle());
        // Whatever the read did not take is still in the pipe: drain it with
        // a read that completes now.
        let written = if round % 3 != 0 { 4 } else { 0 };
        let left = written - moved;
        moved = 0;
        if left > 0 {
            let e = p.event();
            assert_eq!(p.io(Sysno::NtReadFile, h, e, 1, left as u64, 0), NtStatus::PENDING);
            assert_eq!(p.wait(e), NtStatus::SUCCESS);
            assert_eq!(p.iosb(1).0, NtStatus::SUCCESS);
            p.until("retirement", || p.idle());
        }
    }
    assert!(won > 0 && lost > 0, "both outcomes were reached: won {won}, lost {lost}");
    let stale = p.reactor().stats().stale.load(Ordering::Relaxed);
    assert_eq!(stale, 0, "every completion reached the request it was for");
    println!("race: won {won} lost {lost}");
}

#[test]
fn a_cancel_in_the_backlog_ends_the_request_without_the_kernel() {
    if !ring_available() {
        return;
    }
    let p = P::new("backlog");
    let (h, _w) = p.pipe_reader();
    p.faults.full.store(1, Ordering::Release);
    let e = p.event();
    assert_eq!(p.io(Sysno::NtReadFile, h, e, 0, 16, 0), NtStatus::PENDING);
    p.until("the backlog", || p.reactor().stats().most_backlog.load(Ordering::Relaxed) >= 1);
    // The backlog drains into the ring at the next pass unless the cancel
    // takes it first; either way the waiter is released.
    assert_eq!(p.cancel(h, 0), NtStatus::SUCCESS);
    assert_eq!(p.wait(e), NtStatus::SUCCESS);
    assert_eq!(p.iosb(0), (NtStatus::CANCELLED, 0));
    p.until("retirement", || p.idle());
}

#[test]
fn injected_completion_errors_short_counts_and_retries() {
    if !ring_available() {
        return;
    }
    let p = P::new("cqe");
    let f = p.file("data.bin", b"0123456789");
    let run = |faults: &[i32], len: u64, offset: u64| {
        lock(&p.faults.cqe).extend(faults.iter().copied());
        let e = p.event();
        assert_eq!(p.io(Sysno::NtReadFile, f, e, 0, len, offset), NtStatus::PENDING);
        assert_eq!(p.wait(e), NtStatus::SUCCESS);
        p.until("retirement", || p.idle());
        p.iosb(0)
    };
    // A short read of a regular file is resubmitted for the rest.
    assert_eq!(run(&[3], 8, 0), (NtStatus::SUCCESS, 8));
    assert_eq!(p.mem.read_vec(buf(0), 8).unwrap(), b"01234567");
    // EINTR and EAGAIN are retried (EAGAIN after a readiness poll).
    assert_eq!(run(&[-codes::EINTR, -codes::EAGAIN], 4, 2), (NtStatus::SUCCESS, 4));
    assert_eq!(p.mem.read_vec(buf(0), 4).unwrap(), b"2345");
    // A host error maps to its NTSTATUS; the pended request still reports.
    assert_eq!(run(&[-codes::EIO], 4, 0), (NtStatus::IO_DEVICE_ERROR, 0));
    assert_eq!(run(&[-codes::ENOSPC], 4, 0), (NtStatus::DISK_FULL, 0));
    // EINTR without end gives up after its retries.
    let many = vec![-codes::EINTR; MAX_RETRIES as usize + 1];
    assert_eq!(run(&many, 4, 0), (NtStatus::IO_DEVICE_ERROR, 0));
    assert!(p.reactor().stats().resubmitted.load(Ordering::Relaxed) >= 3);
}

#[test]
fn injected_submission_errors_retry_or_fail_the_ring_without_stranding_waiters() {
    if !ring_available() {
        return;
    }
    let p = P::new("sqe");
    let f = p.file("data.bin", b"0123456789");
    // EBUSY: the kernel wants completions reaped first; then it goes on.
    lock(&p.faults.submit).push_back(codes::EBUSY);
    let e = p.event();
    assert_eq!(p.io(Sysno::NtReadFile, f, e, 0, 4, 0), NtStatus::PENDING);
    assert_eq!(p.wait(e), NtStatus::SUCCESS);
    assert_eq!(p.iosb(0), (NtStatus::SUCCESS, 4));

    // A pipe read pending, then a fatal submission error fails the ring.
    let (h, _w) = p.pipe_reader();
    let pending = p.event();
    assert_eq!(p.io(Sysno::NtReadFile, h, pending, 1, 4, 0), NtStatus::PENDING);
    p.until("the read in the ring", || p.reactor().stats().most_in_flight.load(Ordering::Relaxed) >= 2);
    lock(&p.faults.submit).push_back(codes::EBADF);
    // The fault hits the next submission: this file read's, or (if the
    // pipe read's own submission had not happened yet) that one, and then
    // this read is refused before it begins.
    let e = p.event();
    match p.io(Sysno::NtReadFile, f, e, 2, 4, 0) {
        NtStatus::PENDING => {
            assert_eq!(p.wait(e), NtStatus::SUCCESS);
            // Still queued at the failure, it may have completed in the
            // cancelling submission (it won).
            assert!(
                matches!(p.iosb(2), (NtStatus::CANCELLED | NtStatus::IO_DEVICE_ERROR, 0) | (NtStatus::SUCCESS, 4)),
                "{:?}",
                p.iosb(2)
            );
        }
        s => assert_eq!(s, NtStatus::IO_DEVICE_ERROR),
    }
    assert_eq!(p.wait(pending), NtStatus::SUCCESS, "the pending read's waiter is released");
    assert!(matches!(p.iosb(1).0, NtStatus::CANCELLED | NtStatus::IO_DEVICE_ERROR), "{:?}", p.iosb(1));
    p.until("retirement", || p.idle());
    p.until("the thread's end", || p.reactor().finished());
    // Later requests fail before they begin; the reason is reported once.
    let e = p.event();
    p.mem.write(iosb(3), &[0xEE; 16]).unwrap();
    assert_eq!(p.io(Sysno::NtReadFile, f, e, 3, 4, 0), NtStatus::IO_DEVICE_ERROR);
    assert_eq!(p.mem.read_vec(iosb(3), 16).unwrap(), vec![0xEE; 16]);
    let why = p.reactor().take_unreported_failure().expect("a reason");
    assert!(why.contains("io_uring_enter"), "{why}");
    assert!(p.reactor().take_unreported_failure().is_none(), "once");
}

#[test]
fn stopping_the_reactor_releases_pending_waiters_within_its_bound() {
    if !ring_available() {
        return;
    }
    let mut p = P::new("stop");
    let (h, _w) = p.pipe_reader();
    let e = p.event();
    assert_eq!(p.io(Sysno::NtReadFile, h, e, 0, 16, 0), NtStatus::PENDING);
    p.until("the read in the ring", || p.reactor().stats().most_in_flight.load(Ordering::Relaxed) >= 2);
    let started = Instant::now();
    drop(p.reactor.take());
    assert!(started.elapsed() < WIND_DOWN + Duration::from_secs(1), "{:?}", started.elapsed());
    assert_eq!(p.wait(e), NtStatus::SUCCESS);
    assert_eq!(p.iosb(0), (NtStatus::CANCELLED, 0));
    p.until("retirement", || p.idle());
    // With no reactor, the request is refused before it begins.
    let e = p.event();
    assert_eq!(p.io(Sysno::NtReadFile, h, e, 1, 16, 0), NtStatus::IO_DEVICE_ERROR);
}

#[test]
fn a_late_completion_after_the_exit_commits_writes_nothing() {
    if !ring_available() {
        return;
    }
    let p = P::new("exit");
    let (h, mut w) = p.pipe_reader();
    let e = p.event();
    p.mem.write(iosb(0), &[0xEE; 16]).unwrap();
    assert_eq!(p.io(Sysno::NtReadFile, h, e, 0, 16, 0), NtStatus::PENDING);
    let exit = p.gw.call(p.ctx, &RawCall::new(Sysno::NtTerminateProcess, &[Handle::CURRENT_PROCESS.0, 0]));
    assert_eq!(exit, gateway::Completion::ExitProcess(0));
    w.write_all(b"late").unwrap();
    p.until("retirement", || p.idle());
    assert_eq!(p.mem.read_vec(iosb(0), 16).unwrap(), vec![0xEE; 16], "no guest write after the commit");
    assert_eq!(p.mem.read_vec(buf(0), 4).unwrap(), [0u8; 4]);
}

#[test]
fn a_disabled_ring_refuses_asynchronous_requests_visibly() {
    let p = P::with("disabled", Some("MINWINE_IO_URING=off"));
    let f = p.file("data.bin", b"abc");
    let e = p.event();
    assert_eq!(p.io(Sysno::NtReadFile, f, e, 0, 3, 0), NtStatus::NOT_SUPPORTED);
    assert!(p.idle(), "nothing was recorded");
    let why = p.reactor().take_unreported_failure().expect("the reason, for the log");
    assert!(why.contains("MINWINE_IO_URING=off") && why.contains("STATUS_NOT_SUPPORTED"), "{why}");
    assert!(p.reactor().take_unreported_failure().is_none(), "logged once");
    assert_eq!(p.io(Sysno::NtReadFile, f, e, 0, 3, 0), NtStatus::NOT_SUPPORTED, "still refused");
    // A synchronous file object never uses the reactor.
    let path = p.dir.join("sync.bin");
    std::fs::write(&path, b"sync").unwrap();
    let sync = std::fs::File::open(&path).unwrap();
    let options = nt_types::file::options::FILE_SYNCHRONOUS_IO_NONALERT;
    let g = p.gw.with_nt_layer(|nt| nt.insert_host_file(sync, "sync.bin", options, RW)).unwrap();
    assert_eq!(p.io(Sysno::NtReadFile, g, Handle::NULL, 1, 4, 0), NtStatus::SUCCESS);
    assert_eq!(p.mem.read_vec(buf(1), 4).unwrap(), b"sync");
}

#[test]
fn polls_report_eventfd_inotify_and_pidfd_readiness() {
    if !ring_available() {
        return;
    }
    let p = P::new("polls");
    let (send, recv) = std::sync::mpsc::channel::<(&'static str, i32)>();
    let sink = |name: &'static str| {
        let send = send.clone();
        Box::new(move |r: i32| send.send((name, r)).unwrap()) as PollSink
    };
    let r = p.reactor();
    let efd = Arc::new(sys::notify::eventfd().unwrap());
    let ino = Arc::new(sys::notify::inotify().unwrap());
    let watched = p.dir.join("watched");
    std::fs::create_dir(&watched).unwrap();
    sys::notify::add_watch(&ino, watched.to_str().unwrap()).unwrap();
    let mut child = std::process::Command::new("true").spawn().unwrap();
    let pidfd: Holder = Arc::new(sys::process::pidfd_open(child.id() as i32).unwrap());
    r.poll(efd.clone(), codes::POLLIN, sink("eventfd")).unwrap();
    r.poll(ino.clone(), codes::POLLIN, sink("inotify")).unwrap();
    r.poll(pidfd, codes::POLLIN, sink("pidfd")).unwrap();
    // Nothing is ready yet but the child, which may already have exited.
    sys::notify::signal(&efd).unwrap();
    std::fs::write(p.dir.join("file"), b"x").unwrap();
    std::fs::rename(p.dir.join("file"), watched.join("file")).unwrap();
    let mut seen = Vec::new();
    while seen.len() < 3 {
        let (name, r) = recv.recv_timeout(LIMIT).expect("a readiness report");
        assert!(r > 0 && r as u32 & codes::POLLIN != 0, "{name}: {r}");
        seen.push(name);
    }
    seen.sort();
    assert_eq!(seen, ["eventfd", "inotify", "pidfd"]);
    let _ = child.wait();
    // A removed poll reports -ECANCELED, once.
    let quiet = Arc::new(sys::notify::eventfd().unwrap());
    let key = r.poll(quiet, codes::POLLIN, sink("quiet")).unwrap();
    r.remove_poll(key);
    assert_eq!(recv.recv_timeout(LIMIT).unwrap(), ("quiet", -codes::ECANCELED));
    assert!(recv.recv_timeout(Duration::from_millis(20)).is_err());
}

#[test]
fn the_hold_variable_takes_whole_milliseconds_up_to_a_minute() {
    assert_eq!(parse_hold("250"), Some(Duration::from_millis(250)));
    assert_eq!(parse_hold(" 1 "), Some(Duration::from_millis(1)));
    assert_eq!(parse_hold("60000"), Some(Duration::from_secs(60)));
    for bad in ["0", "60001", "-5", "1.5", "", "soon"] {
        assert_eq!(parse_hold(bad), None, "{bad:?}");
    }
}

#[test]
fn a_held_request_stays_pending_and_a_cancel_ends_it_without_the_kernel() {
    if !ring_available() {
        return;
    }
    // D262: every data request waits this long before its first operation.
    let hold = Duration::from_millis(300);
    let p = P::configured("hold", None, Some(hold));
    let f = p.file("data.bin", b"0123456789");
    let e = p.event();
    p.mem.write(iosb(0), &[0xEE; 16]).unwrap();
    let started = Instant::now();
    assert_eq!(p.io(Sysno::NtReadFile, f, e, 0, 4, 2), NtStatus::PENDING);
    // Held: nothing published while the hold lasts (checked before it ends).
    std::thread::sleep(Duration::from_millis(50));
    if started.elapsed() < hold {
        assert_eq!(p.mem.read_vec(iosb(0), 16).unwrap(), vec![0xEE; 16]);
        assert!(!p.idle());
    }
    assert_eq!(p.wait(e), NtStatus::SUCCESS);
    assert!(started.elapsed() >= hold, "not before the hold ended");
    assert_eq!(p.iosb(0), (NtStatus::SUCCESS, 4));
    assert_eq!(p.mem.read_vec(buf(0), 4).unwrap(), b"2345");
    p.until("retirement", || p.idle());

    // A cancel of a held request ends it at once: found, cancelled, nothing
    // moved, and the kernel never saw it.
    let e = p.event();
    p.mem.write(buf(1), b"WXYZ").unwrap();
    assert_eq!(p.io(Sysno::NtWriteFile, f, e, 1, 4, 0), NtStatus::PENDING);
    assert_eq!(p.cancel(f, iosb(1)), NtStatus::SUCCESS);
    assert_eq!(p.wait(e), NtStatus::SUCCESS);
    assert_eq!(p.iosb(1), (NtStatus::CANCELLED, 0));
    p.until("retirement", || p.idle());
    std::thread::sleep(hold + Duration::from_millis(50));
    assert_eq!(std::fs::read(p.dir.join("data.bin")).unwrap(), b"0123456789", "the write never ran");
    assert_eq!(p.reactor().stats().stale.load(Ordering::Relaxed), 0);

    // NtCancelIoFile (D261) from the issuing thread reaches it too.
    let e = p.event();
    assert_eq!(p.io(Sysno::NtReadFile, f, e, 2, 4, 0), NtStatus::PENDING);
    assert_eq!(p.call(Sysno::NtCancelIoFile, &[f.0, OUT]), NtStatus::SUCCESS);
    assert_eq!(p.wait(e), NtStatus::SUCCESS);
    assert_eq!(p.iosb(2), (NtStatus::CANCELLED, 0));
    p.until("retirement", || p.idle());

    // A stop releases a held request's waiter: cancelled once the reactor
    // holds it, STATUS_IO_DEVICE_ERROR if the stop took it from the queue
    // first (D257).
    let e = p.event();
    assert_eq!(p.io(Sysno::NtReadFile, f, e, 3, 4, 0), NtStatus::PENDING);
    let mut p = p;
    let before = Instant::now();
    drop(p.reactor.take());
    assert!(before.elapsed() < hold, "the stop did not wait for the hold");
    assert_eq!(p.wait(e), NtStatus::SUCCESS);
    let (status, n) = p.iosb(3);
    assert!(matches!(status, NtStatus::CANCELLED | NtStatus::IO_DEVICE_ERROR) && n == 0, "{status:?}");
}

const GUARDED_CHILD: &str = "MINWINE_IO_GUARDED_COPY_CHILD";

/// The reactor's publications use the production guarded copies (D255,
/// D257): a copy target that faults fails only its own publication, and the
/// reactor goes on. The child claims the guest range, which is per process,
/// as the other direct-memory tests do.
#[test]
fn a_faulting_copy_target_fails_its_publication_and_the_reactor_goes_on() {
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "io::tests::guarded_copy_child", "--nocapture"])
        .env(GUARDED_CHILD, "1")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let start = Instant::now();
    loop {
        if let Some(status) = child.try_wait().unwrap() {
            let output = child.wait_with_output().unwrap();
            assert!(status.success(), "{output:?}");
            break;
        }
        if start.elapsed() > Duration::from_secs(30) {
            child.kill().unwrap();
            let output = child.wait_with_output().unwrap();
            panic!("guarded-copy child timed out: {output:?}");
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn guarded_copy_child() {
    if std::env::var_os(GUARDED_CHILD).is_none() || !ring_available() {
        return;
    }
    // Host pages in the guest range. The last is read-only, so a copy into
    // it faults on the reactor thread.
    const BASE: u64 = 0x2600_0000_0000;
    const OUT: u64 = BASE; // handles, and the offset and timeout cells
    const OFF: u64 = BASE + 0x100;
    const TIMEOUT: u64 = BASE + 0x200;
    const IOSB_PAGE: u64 = BASE + 0x1000;
    const BUF_PAGE: u64 = BASE + 0x2000;
    const BAD_IOSB: u64 = BASE + 0x3000;
    sys::mm::claim_guest_range(nt_types::layout::GUEST_START, nt_types::layout::GUEST_END).unwrap();
    let _alt = sys::signals::install_fault_handlers().unwrap();
    for page in [OUT, IOSB_PAGE, BUF_PAGE, BAD_IOSB] {
        sys::mm::map_fixed_noreplace(page, 0x1000, sys::mm::Prot::RW).unwrap();
    }
    let mem = Arc::new(DirectMemory::new().unwrap());
    let dir = std::env::temp_dir().join(format!("minwine-io-{}-guarded", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let vfs = Vfs::new(&Roots { drive_c: &dir, system32: Some(&dir), work: Some(&dir) }).unwrap();
    let streams = Streams::new(Box::new(std::io::empty()), Box::new(std::io::sink()), Box::new(std::io::sink()));
    let mut nt = NtLayer::new(streams, vfs, SystemInfo { number_of_processors: 1, physical_pages: 1 });
    // The reactor's guarded copy is what this tests (D392: no try first).
    nt.set_try_cached_reads(false);
    let ctx = nt.startup_info().main_thread;
    let gw = Arc::new(InProcessGateway::new(nt, mem.clone(), Limits::default()));
    let reactor = Reactor::new(
        Arc::new(Arc::downgrade(&gw)),
        Config { disabled: None, entries: RING_ENTRIES, faults: None, hold: None },
    )
    .unwrap();
    gw.with_nt_layer(|nt| nt.set_executor(reactor.executor()));

    let path = dir.join("data.bin");
    std::fs::write(&path, b"0123456789abcdef").unwrap();
    let file = std::fs::OpenOptions::new().read(true).write(true).open(&path).unwrap();
    let h = gw.with_nt_layer(|nt| nt.insert_host_file(file, "data.bin", 0, RW)).unwrap();

    let call = |nr: Sysno, args: &[u64]| match gw.call(ctx, &RawCall::new(nr, args)) {
        gateway::Completion::Return(s) => s,
        c => panic!("{c:?}"),
    };
    let new_event = || {
        let args = [OUT, event::ALL_ACCESS as u64, 0, event::NOTIFICATION as u64, 0];
        assert_eq!(call(Sysno::NtCreateEvent, &args), NtStatus::SUCCESS);
        Handle(mem.read_u64(OUT).unwrap())
    };
    let read = |e: Handle, iosb: u64, buf: u64, len: u64, offset: u64| {
        mem.write_u64(OFF, offset).unwrap();
        call(Sysno::NtReadFile, &[h.0, e.0, 0, 0, iosb, buf, len, OFF, 0])
    };
    let wait = |e: Handle| {
        mem.write_u64(TIMEOUT, (-(LIMIT.as_nanos() as i64 / 100)) as u64).unwrap();
        call(Sysno::NtWaitForSingleObject, &[e.0, 0, TIMEOUT])
    };
    let read_iosb = |at: u64| {
        let b = mem.read_pod(GuestPtr::<IoStatusBlock>::new(at)).unwrap();
        (NtStatus(b.status as u32), b.information)
    };

    // A good target: the reactor thread's guarded copies write the data and
    // then the IOSB. Without the fault handlers on that thread, the IOSB
    // would stay 0xEE here.
    let e1 = new_event();
    mem.write(IOSB_PAGE, &[0xEE; 16]).unwrap();
    assert_eq!(read(e1, IOSB_PAGE, BUF_PAGE, 8, 4), NtStatus::PENDING);
    assert_eq!(wait(e1), NtStatus::SUCCESS);
    assert_eq!(read_iosb(IOSB_PAGE), (NtStatus::SUCCESS, 8), "the reactor's copies reach guest memory");
    assert_eq!(mem.read_vec(BUF_PAGE, 8).unwrap(), b"456789ab");

    // A target that faults: the data reaches its buffer, the IOSB copy
    // faults, and the request still sets its event (D255).
    let e2 = new_event();
    mem.write(BAD_IOSB, &[0xEE; 16]).unwrap();
    sys::mm::protect(BAD_IOSB, 0x1000, sys::mm::Prot::R).unwrap();
    assert_eq!(read(e2, BAD_IOSB, BUF_PAGE + 0x100, 8, 0), NtStatus::PENDING);
    assert_eq!(wait(e2), NtStatus::SUCCESS, "the event is set after a faulted copy");
    assert_eq!(mem.read_vec(BUF_PAGE + 0x100, 8).unwrap(), b"01234567", "the data copy came first");
    assert_eq!(mem.read_vec(BAD_IOSB, 16).unwrap(), [0xEE; 16].to_vec(), "the IOSB was not written");
    assert!(reactor.failure().is_none(), "one faulted copy does not fail the ring");

    // The reactor goes on.
    let e3 = new_event();
    mem.write(IOSB_PAGE + 0x20, &[0xEE; 16]).unwrap();
    assert_eq!(read(e3, IOSB_PAGE + 0x20, BUF_PAGE + 0x200, 4, 8), NtStatus::PENDING);
    assert_eq!(wait(e3), NtStatus::SUCCESS);
    assert_eq!(read_iosb(IOSB_PAGE + 0x20), (NtStatus::SUCCESS, 4));
    assert_eq!(mem.read_vec(BUF_PAGE + 0x200, 4).unwrap(), b"89ab");

    drop(reactor);
    let _ = std::fs::remove_dir_all(&dir);
}

// ---- M9 Task 16 (D297): directory change notifications on the reactor

/// Region for notify records (inside BUFS, past the first 1,000 slots).
const NOTIFY_BUF: u64 = BUFS + 64 * 1000;
const NOTIFY_LEN: u64 = 0x1_0000;

impl P {
    /// `C:\<rel>` opened as an asynchronous directory for listing.
    fn dir_handle(&self, rel: &str) -> Handle {
        std::fs::create_dir_all(self.dir.join(rel)).unwrap();
        self.set_oa(Handle::NULL, &format!(r"\??\C:\{rel}"));
        let access = acc::FILE_LIST_DIRECTORY | acc::SYNCHRONIZE;
        // Share all, FILE_OPEN, FILE_DIRECTORY_FILE, no synchronous option.
        let s = self.call(Sysno::NtCreateFile, &[OUT, access as u64, OA, iosb(N - 1), 0, 0, 7, 1, 1, 0, 0]);
        assert_eq!(s, NtStatus::SUCCESS);
        Handle(self.mem.read_u64(OUT).unwrap())
    }

    fn notify(&self, h: Handle, e: Handle, i: u64, filter: u32, tree: bool) -> NtStatus {
        self.call(
            Sysno::NtNotifyChangeDirectoryFile,
            &[h.0, e.0, 0, 0, iosb(i), NOTIFY_BUF, NOTIFY_LEN, filter as u64, tree as u64],
        )
    }

    /// The records a completed request `i` wrote.
    fn records(&self, i: u64) -> Vec<(u32, String)> {
        let (status, info) = self.iosb(i);
        assert_eq!(status, NtStatus::SUCCESS);
        let mut out = Vec::new();
        let mut off = 0u64;
        while off < info {
            let r = self.mem.read_pod(GuestPtr::<FileNotifyInformation>::new(NOTIFY_BUF + off)).unwrap();
            let (next, len) = (u64::from(r.next_entry_offset), r.file_name_length as usize);
            // The name follows the fixed part.
            let raw = self.mem.read_vec(NOTIFY_BUF + off + FileNotifyInformation::SIZE as u64, len).unwrap();
            let units: Vec<u16> = raw.as_chunks::<2>().0.iter().map(|&c| u16::from_le_bytes(c)).collect();
            out.push((r.action, String::from_utf16(&units).unwrap()));
            if next == 0 {
                break;
            }
            off += next;
        }
        out
    }

    /// Records from repeated requests until `want` of them came, in order.
    fn collect(&self, h: Handle, e: Handle, filter: u32, tree: bool, want: usize) -> Vec<(u32, String)> {
        let mut got = Vec::new();
        while got.len() < want {
            match self.notify(h, e, 0, filter, tree) {
                NtStatus::PENDING => assert_eq!(self.wait(e), NtStatus::SUCCESS),
                s => assert_eq!(s, NtStatus::SUCCESS),
            }
            got.extend(self.records(0));
        }
        got
    }
}

fn names(v: &[(u32, &str)]) -> Vec<(u32, String)> {
    v.iter().map(|&(a, n)| (a, n.to_string())).collect()
}

#[test]
fn another_process_changes_reach_a_pending_directory_request_on_the_reactor() {
    use nt_types::file::notify as n;
    if !ring_available() {
        return;
    }
    let p = P::new("dirnotify");
    let h = p.dir_handle("w");
    let e = p.event();
    let filter = n::CHANGE_FILE_NAME | n::CHANGE_DIR_NAME;
    // The first call makes the watch and pends on the reactor.
    assert_eq!(p.notify(h, e, 0, filter, true), NtStatus::PENDING);
    // Another process creates, renames and deletes (sh is not this one).
    let status = Command::new("sh")
        .args(["-c", "touch a && mv a b && mkdir d && rm b && mkdir -p s/t/u && touch s/t/u/f"])
        .current_dir(p.dir.join("w"))
        .status()
        .unwrap();
    assert!(status.success());
    assert_eq!(p.wait(e), NtStatus::SUCCESS);
    let mut got = p.records(0);
    // The rest is kept by the watch and comes with the next requests. The
    // relations Windows permits: each name once, the pair adjacent, the
    // subtree's new names (made before its watches could exist) all there.
    let want = names(&[
        (n::ACTION_ADDED, "a"),
        (n::ACTION_RENAMED_OLD_NAME, "a"),
        (n::ACTION_RENAMED_NEW_NAME, "b"),
        (n::ACTION_ADDED, "d"),
        (n::ACTION_REMOVED, "b"),
        (n::ACTION_ADDED, "s"),
        (n::ACTION_ADDED, r"s\t"),
        (n::ACTION_ADDED, r"s\t\u"),
        (n::ACTION_ADDED, r"s\t\u\f"),
    ]);
    if got.len() < want.len() {
        got.extend(p.collect(h, e, filter, true, want.len() - got.len()));
    }
    assert_eq!(got, want);
    assert!(p.idle());
    assert_eq!(p.call(Sysno::NtClose, &[h.0]), NtStatus::SUCCESS);
}

#[test]
fn a_thousand_cancels_and_closes_each_end_a_directory_request_once_and_free_its_watch() {
    use nt_types::file::notify as n;
    if !ring_available() {
        return;
    }
    let p = P::new("dirnotify-stress");
    std::fs::create_dir_all(p.dir.join("busy")).unwrap();
    // Changes keep coming while requests are cancelled and closed.
    let stop = Arc::new(AtomicBool::new(false));
    let churn = {
        let (stop, dir) = (stop.clone(), p.dir.join("busy"));
        std::thread::spawn(move || {
            let mut i = 0u64;
            while !stop.load(Ordering::Relaxed) {
                let f = dir.join(format!("f{}", i % 8));
                let _ = std::fs::write(&f, b"x");
                let _ = std::fs::remove_file(&f);
                i += 1;
                std::thread::sleep(Duration::from_micros(200));
            }
        })
    };
    let e = p.event();
    let filter = n::CHANGE_FILE_NAME;
    let mut watches = Vec::new();
    let mut outcomes = std::collections::BTreeMap::<u32, usize>::new();
    for round in 0..1000u32 {
        let h = p.dir_handle("busy");
        p.mem.write(iosb(0), &[0xEE; 16]).unwrap();
        let first = p.notify(h, e, 0, filter, false);
        if first == NtStatus::PENDING {
            let w = p.gw.with_nt_layer(|nt| match nt.handles().get(h).map(|x| x.object.clone()) {
                Ok(nt_layer::Object::File(f)) => f.watch.lock().unwrap().as_ref().map(Arc::downgrade),
                _ => None,
            });
            watches.push(w.expect("a watch"));
            // Even rounds cancel, then close after the outcome; odd rounds
            // close with the request still waiting.
            if round % 2 == 0 {
                let _ = p.cancel(h, 0);
                assert_eq!(p.wait(e), NtStatus::SUCCESS, "round {round}: one outcome");
                assert_eq!(p.call(Sysno::NtClose, &[h.0]), NtStatus::SUCCESS);
            } else {
                assert_eq!(p.call(Sysno::NtClose, &[h.0]), NtStatus::SUCCESS);
                assert_eq!(p.wait(e), NtStatus::SUCCESS, "round {round}: one outcome");
            }
            let (status, info) = p.iosb(0);
            assert!(
                matches!(status, NtStatus::SUCCESS | NtStatus::CANCELLED | NtStatus::NOTIFY_CLEANUP)
                    && (status == NtStatus::SUCCESS || info == 0),
                "round {round}: {status:?} {info}"
            );
            *outcomes.entry(status.0).or_default() += 1;
        } else {
            // Recorded changes completed the call before it returned.
            assert!(matches!(first, NtStatus::SUCCESS | NtStatus::NOTIFY_ENUM_DIR), "round {round}: {first:?}");
            assert_eq!(p.call(Sysno::NtClose, &[h.0]), NtStatus::SUCCESS);
            *outcomes.entry(first.0).or_default() += 1;
        }
        p.until("the request to retire", || p.idle());
    }
    stop.store(true, Ordering::Relaxed);
    churn.join().unwrap();
    p.until("every watch to go", || watches.iter().all(|w| w.upgrade().is_none()));
    assert!(p.idle());
    // Both endings were exercised.
    assert!(outcomes.contains_key(&NtStatus::CANCELLED.0), "{outcomes:?}");
    assert!(outcomes.contains_key(&NtStatus::NOTIFY_CLEANUP.0), "{outcomes:?}");
}

#[test]
fn the_reactor_reads_a_watch_between_requests_so_a_new_subdirectory_keeps_its_history() {
    use nt_types::file::notify as n;
    if !ring_available() {
        return;
    }
    let p = P::new("dirnotify-bg");
    let h = p.dir_handle("bg");
    let e = p.event();
    let filter = n::CHANGE_FILE_NAME | n::CHANGE_DIR_NAME;
    assert_eq!(p.notify(h, e, 0, filter, true), NtStatus::PENDING);
    let background = p.gw.with_nt_layer(|nt| match nt.handles().get(h).map(|x| x.object.clone()) {
        Ok(nt_layer::Object::File(f)) => f.watch.lock().unwrap().as_ref().map(|w| w.in_background()),
        _ => None,
    });
    assert_eq!(background, Some(true), "the reactor reads the watch (D298)");
    std::fs::write(p.dir.join("bg/x"), b"").unwrap();
    assert_eq!(p.wait(e), NtStatus::SUCCESS);
    assert_eq!(p.records(0), names(&[(n::ACTION_ADDED, "x")]));
    // No request waits now. A new subdirectory gets its watch from the
    // background read, so what happens inside it afterwards keeps its
    // history (a rename, not only the name left at the end).
    std::fs::create_dir(p.dir.join("bg/s")).unwrap();
    p.until("the new subdirectory's watch", || {
        p.gw.with_nt_layer(|nt| match nt.handles().get(h).map(|x| x.object.clone()) {
            Ok(nt_layer::Object::File(f)) => f.watch.lock().unwrap().as_ref().is_some_and(|w| w.watched() == 2),
            _ => false,
        })
    });
    std::fs::write(p.dir.join("bg/s/f"), b"").unwrap();
    std::fs::rename(p.dir.join("bg/s/f"), p.dir.join("bg/s/g")).unwrap();
    let got = p.collect(h, e, filter, true, 4);
    assert_eq!(
        got,
        names(&[
            (n::ACTION_ADDED, "s"),
            (n::ACTION_ADDED, r"s\f"),
            (n::ACTION_RENAMED_OLD_NAME, r"s\f"),
            (n::ACTION_RENAMED_NEW_NAME, r"s\g"),
        ])
    );
    // The last close stops the background read and frees the watch.
    let watch = p.gw.with_nt_layer(|nt| match nt.handles().get(h).map(|x| x.object.clone()) {
        Ok(nt_layer::Object::File(f)) => f.watch.lock().unwrap().as_ref().map(Arc::downgrade),
        _ => None,
    });
    assert_eq!(p.call(Sysno::NtClose, &[h.0]), NtStatus::SUCCESS);
    let watch = watch.unwrap();
    p.until("the watch to go", || watch.upgrade().is_none());
    assert!(p.idle());
}

// D361, D362: synchronous waits on the reactor and their cancellation.

const ISB_PATTERN: [u8; 16] = [0xEE; 16];

impl P {
    /// A synchronous anonymous pipe, as `CreatePipe` makes it (D282): the
    /// read end and the write end.
    fn sync_pipe(&self) -> (Handle, Handle) {
        let (s, root) = self.pipe_open(Handle::NULL, r"\Device\NamedPipe\", acc::GENERIC_READ | acc::SYNCHRONIZE);
        assert_eq!(s, NtStatus::SUCCESS);
        self.set_oa(root, "");
        self.mem.write_u64(PIPE_TIMEOUT, (-500_000i64) as u64).unwrap();
        let read = acc::GENERIC_READ | acc::FILE_WRITE_ATTRIBUTES | acc::SYNCHRONIZE;
        let s = self.call(
            Sysno::NtCreateNamedPipeFile,
            &[OUT, read as u64, OA, iosb(N - 1), 3, 2, 0x20, 0, 0, 0, 1, 4096, 4096, PIPE_TIMEOUT],
        );
        assert_eq!(s, NtStatus::SUCCESS);
        let r = Handle(self.mem.read_u64(OUT).unwrap());
        self.set_oa(r, "");
        let write = acc::GENERIC_WRITE | acc::FILE_READ_ATTRIBUTES | acc::SYNCHRONIZE;
        let s = self.call(Sysno::NtCreateFile, &[OUT, write as u64, OA, iosb(N - 1), 0, 0, 3, 1, 0x60, 0, 0]);
        assert_eq!(s, NtStatus::SUCCESS);
        assert_eq!(self.call(Sysno::NtClose, &[root.0]), NtStatus::SUCCESS);
        (r, Handle(self.mem.read_u64(OUT).unwrap()))
    }

    /// A synchronous read or write with no event, from slot `i`.
    fn sync_io(&self, nr: Sysno, h: Handle, i: u64, len: u64) -> NtStatus {
        self.call(nr, &[h.0, 0, 0, 0, iosb(i), buf(i), len, 0, 0])
    }

    fn cancel_sync(&self, thread: Handle, request: u64) -> NtStatus {
        self.call(Sysno::NtCancelSynchronousIoFile, &[thread.0, request, OUT])
    }

    /// Requests on the reactor that a caller waits for.
    fn waiting(&self) -> usize {
        self.gw.with_nt_layer(|nt| nt.requests().len())
    }
}

/// Run `f` on another host thread as the guest thread `p.ctx`: it blocks
/// in a synchronous call while the test thread cancels it.
fn blocked<T: Send + 'static>(p: &Arc<P>, f: impl FnOnce(&P) -> T + Send + 'static) -> std::thread::JoinHandle<T> {
    let p = p.clone();
    std::thread::spawn(move || f(&p))
}

#[test]
fn a_synchronous_pipe_read_with_data_completes_on_its_thread_without_the_reactor() {
    if !ring_available() {
        return;
    }
    let p = P::new("sync-ready");
    let (r, w) = p.sync_pipe();
    p.mem.write(buf(0), b"hello").unwrap();
    assert_eq!(p.sync_io(Sysno::NtWriteFile, w, 0, 5), NtStatus::SUCCESS);
    let before = p.reactor().stats().completed.load(Ordering::Relaxed);
    assert_eq!(p.sync_io(Sysno::NtReadFile, r, 1, 64), NtStatus::SUCCESS);
    assert_eq!(p.iosb(1), (NtStatus::SUCCESS, 5));
    assert_eq!(p.mem.read_vec(buf(1), 5).unwrap(), b"hello");
    assert_eq!(p.reactor().stats().completed.load(Ordering::Relaxed), before, "tried first: no hop");
    assert!(p.idle());
    // Nothing is waiting: there is nothing to cancel.
    assert_eq!(p.cancel_sync(Handle::CURRENT_THREAD, 0), NtStatus::NOT_FOUND);
}

#[test]
fn a_blocked_synchronous_pipe_read_waits_on_the_reactor_and_completes_with_the_data() {
    if !ring_available() {
        return;
    }
    let p = Arc::new(P::new("sync-wait"));
    let (r, w) = p.sync_pipe();
    p.mem.write(iosb(1), &ISB_PATTERN).unwrap();
    let reader = blocked(&p, move |p| p.sync_io(Sysno::NtReadFile, r, 1, 64));
    p.until("the read to wait", || p.waiting() == 1);
    std::thread::sleep(Duration::from_millis(50));
    assert!(!reader.is_finished(), "a synchronous read waits for data");
    p.mem.write(buf(0), b"late data").unwrap();
    assert_eq!(p.sync_io(Sysno::NtWriteFile, w, 0, 9), NtStatus::SUCCESS);
    assert_eq!(reader.join().unwrap(), NtStatus::SUCCESS);
    assert_eq!(p.iosb(1), (NtStatus::SUCCESS, 9));
    assert_eq!(p.mem.read_vec(buf(1), 9).unwrap(), b"late data");
    p.until("retirement", || p.idle());
}

#[test]
fn cancel_synchronous_io_ends_a_blocked_pipe_read_cancelled_with_its_status_block() {
    if !ring_available() {
        return;
    }
    let p = Arc::new(P::new("sync-cancel"));
    let (r, w) = p.sync_pipe();
    for round in 0..50u64 {
        let i = 1 + round;
        p.mem.write(iosb(i), &ISB_PATTERN).unwrap();
        let reader = blocked(&p, move |p| p.sync_io(Sysno::NtReadFile, r, i, 64));
        p.until("the read to wait", || p.waiting() == 1);
        // Early rounds may find the read still trying (held by its thread),
        // later ones on the reactor: both are found and end cancelled.
        if round % 2 == 1 {
            std::thread::sleep(Duration::from_millis(2));
        }
        // A request address that is not the read's finds nothing.
        assert_eq!(p.cancel_sync(Handle::CURRENT_THREAD, iosb(0)), NtStatus::NOT_FOUND);
        assert_eq!(p.mem.read_u32(OUT).unwrap(), NtStatus::NOT_FOUND.to_raw(), "its own IOSB: NOT_FOUND (D363)");
        let by_address = round % 3 == 0;
        let s = p.cancel_sync(Handle::CURRENT_THREAD, if by_address { iosb(i) } else { 0 });
        assert_eq!(s, NtStatus::SUCCESS, "round {round}");
        assert_eq!(p.mem.read_vec(OUT, 16).unwrap()[..12], [0u8; 12], "its own IOSB: (SUCCESS, 0)");
        assert_eq!(reader.join().unwrap(), NtStatus::CANCELLED, "round {round}");
        // The read waited: a pended failure writes its IOSB (observed, D363).
        assert_eq!(p.iosb(i), (NtStatus::CANCELLED, 0), "round {round}");
        p.until("retirement", || p.idle());
    }
    // The pipe still works: nothing was consumed.
    p.mem.write(buf(0), b"after").unwrap();
    assert_eq!(p.sync_io(Sysno::NtWriteFile, w, 0, 5), NtStatus::SUCCESS);
    assert_eq!(p.sync_io(Sysno::NtReadFile, r, 99, 64), NtStatus::SUCCESS);
    assert_eq!(p.iosb(99), (NtStatus::SUCCESS, 5));
    assert_eq!(p.reactor().stats().stale.load(Ordering::Relaxed), 0);
}

#[test]
fn cancel_io_ex_from_another_thread_reaches_a_blocked_synchronous_read() {
    if !ring_available() {
        return;
    }
    let p = Arc::new(P::new("sync-cancel-ex"));
    let (r, _w) = p.sync_pipe();
    let reader = blocked(&p, move |p| p.sync_io(Sysno::NtReadFile, r, 1, 64));
    p.until("the read to wait", || p.waiting() == 1);
    assert_eq!(p.cancel(r, 0), NtStatus::SUCCESS, "found by its file object");
    assert_eq!(reader.join().unwrap(), NtStatus::CANCELLED);
    p.until("retirement", || p.idle());
    assert_eq!(p.cancel(r, 0), NtStatus::NOT_FOUND);
}

#[test]
fn the_last_close_of_the_read_end_waits_for_a_blocked_synchronous_read() {
    if !ring_available() {
        return;
    }
    let p = Arc::new(P::new("sync-close"));
    let (r, w) = p.sync_pipe();
    let reader = blocked(&p, move |p| p.sync_io(Sysno::NtReadFile, r, 1, 64));
    p.until("the read to wait", || p.waiting() == 1);
    // The close neither cancels the read (D361) nor returns before it ends
    // (observed on Windows, D363).
    let closer = blocked(&p, move |p| p.call(Sysno::NtClose, &[r.0]));
    std::thread::sleep(Duration::from_millis(100));
    assert!(!reader.is_finished(), "the close does not cancel it");
    assert!(!closer.is_finished(), "the last close waits for it");
    p.mem.write(buf(0), b"xyz").unwrap();
    assert_eq!(p.sync_io(Sysno::NtWriteFile, w, 0, 3), NtStatus::SUCCESS);
    assert_eq!(reader.join().unwrap(), NtStatus::SUCCESS);
    assert_eq!(closer.join().unwrap(), NtStatus::SUCCESS);
    assert_eq!(p.iosb(1), (NtStatus::SUCCESS, 3));
    p.until("retirement", || p.idle());
    // A close with no call in progress returns at once.
    assert_eq!(p.call(Sysno::NtClose, &[w.0]), NtStatus::SUCCESS);
}

#[test]
fn a_blocked_synchronous_listen_is_cancelled_by_cancel_synchronous_io() {
    if !ring_available() {
        return;
    }
    let p = Arc::new(P::new("sync-listen"));
    let duplex = acc::GENERIC_READ | acc::GENERIC_WRITE | acc::SYNCHRONIZE;
    p.set_oa(Handle::NULL, r"\??\pipe\sync-listen");
    p.mem.write_u64(PIPE_TIMEOUT, (-500_000i64) as u64).unwrap();
    let s = p.call(
        Sysno::NtCreateNamedPipeFile,
        &[OUT, duplex as u64, OA, iosb(N - 1), 3, 3, 0x20, 0, 0, 0, 1, 4096, 4096, PIPE_TIMEOUT],
    );
    assert_eq!(s, NtStatus::SUCCESS);
    let srv = Handle(p.mem.read_u64(OUT).unwrap());
    let listener =
        blocked(&p, move |p| p.call(Sysno::NtFsControlFile, &[srv.0, 0, 0, 0, iosb(1), 0x0011_0008, 0, 0, 0, 0]));
    p.until("the listen to wait", || p.waiting() == 1);
    assert_eq!(p.cancel_sync(Handle::CURRENT_THREAD, 0), NtStatus::SUCCESS);
    assert_eq!(listener.join().unwrap(), NtStatus::CANCELLED);
    p.until("retirement", || p.idle());
    // Listening again, a client completes it.
    let listener =
        blocked(&p, move |p| p.call(Sysno::NtFsControlFile, &[srv.0, 0, 0, 0, iosb(2), 0x0011_0008, 0, 0, 0, 0]));
    p.until("the listen to wait", || p.waiting() == 1);
    let (s, _cl) = p.pipe_open(Handle::NULL, r"\??\pipe\sync-listen", duplex);
    assert_eq!(s, NtStatus::SUCCESS);
    assert_eq!(listener.join().unwrap(), NtStatus::SUCCESS);
    p.until("retirement", || p.idle());
}

#[test]
fn cancel_synchronous_io_checks_its_thread_handle_and_status_block() {
    if !ring_available() {
        return;
    }
    let p = P::new("sync-args");
    // A real handle to this thread without THREAD_TERMINATE.
    let synchronize = nt_types::file::access::SYNCHRONIZE as u64;
    let s = p.call(
        Sysno::NtDuplicateObject,
        &[Handle::CURRENT_PROCESS.0, Handle::CURRENT_THREAD.0, Handle::CURRENT_PROCESS.0, OUT, synchronize, 0, 0],
    );
    assert_eq!(s, NtStatus::SUCCESS);
    let weak = Handle(p.mem.read_u64(OUT).unwrap());
    assert_eq!(p.cancel_sync(weak, 0), NtStatus::ACCESS_DENIED);
    let terminate = synchronize | u64::from(nt_types::sync::thread::TERMINATE);
    let s = p.call(
        Sysno::NtDuplicateObject,
        &[Handle::CURRENT_PROCESS.0, Handle::CURRENT_THREAD.0, Handle::CURRENT_PROCESS.0, OUT, terminate, 0, 0],
    );
    assert_eq!(s, NtStatus::SUCCESS);
    let strong = Handle(p.mem.read_u64(OUT).unwrap());
    p.mem.write(OUT, &ISB_PATTERN).unwrap();
    assert_eq!(p.cancel_sync(strong, 0), NtStatus::NOT_FOUND, "the thread waits in nothing");
    let mut written = NtStatus::NOT_FOUND.to_raw().to_le_bytes().to_vec();
    written.extend_from_slice(&[0; 12]);
    assert_eq!(p.mem.read_vec(OUT, 16).unwrap(), written, "(NOT_FOUND, 0) all the same (D363)");
    assert_eq!(p.cancel_sync(Handle::CURRENT_PROCESS, 0), NtStatus::OBJECT_TYPE_MISMATCH);
    let e = p.event();
    assert_eq!(p.cancel_sync(e, 0), NtStatus::OBJECT_TYPE_MISMATCH);
    assert_eq!(p.cancel_sync(Handle(0x7FFC), 0), NtStatus::INVALID_HANDLE);
    let call = |iosb: u64| p.call(Sysno::NtCancelSynchronousIoFile, &[Handle::CURRENT_THREAD.0, 0, iosb]);
    assert_eq!(call(0), NtStatus::ACCESS_VIOLATION);
    assert_eq!(call(OUT + 4), NtStatus::DATATYPE_MISALIGNMENT);
}

#[test]
fn a_flush_runs_on_the_reactor_and_reports_the_status_block() {
    if !ring_available() {
        return;
    }
    let p = P::new("flush");
    let path = p.dir.join("flush.bin");
    std::fs::write(&path, b"").unwrap();
    let open = |access: u32, options: u32| {
        let f = std::fs::OpenOptions::new().read(true).write(true).open(&path).unwrap();
        p.gw.with_nt_layer(|nt| nt.insert_host_file(f, "flush.bin", options, access)).unwrap()
    };
    let f = open(RW, 0x20);
    p.mem.write(buf(0), b"durable").unwrap();
    assert_eq!(p.sync_io(Sysno::NtWriteFile, f, 0, 7), NtStatus::SUCCESS);
    let before = p.reactor().stats().completed.load(Ordering::Relaxed);
    p.mem.write(iosb(1), &ISB_PATTERN).unwrap();
    assert_eq!(p.call(Sysno::NtFlushBuffersFile, &[f.0, iosb(1)]), NtStatus::SUCCESS);
    assert_eq!(p.iosb(1), (NtStatus::SUCCESS, 0));
    assert_eq!(p.reactor().stats().completed.load(Ordering::Relaxed), before + 1, "an fdatasync in the ring");
    assert!(p.idle());
    // An asynchronous file object's flush waits too, and leaves its event.
    let a = open(RW, 0);
    assert_eq!(p.call(Sysno::NtFlushBuffersFile, &[a.0, iosb(2)]), NtStatus::SUCCESS);
    assert_eq!(p.iosb(2), (NtStatus::SUCCESS, 0));
    assert_eq!(p.call(Sysno::NtWaitForSingleObject, &[a.0, 0, TIMEOUT_ZERO]), NtStatus::TIMEOUT);
    // A handle without write access is refused before anything happens.
    let ro = open(acc::FILE_GENERIC_READ, 0x20);
    p.mem.write(iosb(3), &ISB_PATTERN).unwrap();
    assert_eq!(p.call(Sysno::NtFlushBuffersFile, &[ro.0, iosb(3)]), NtStatus::ACCESS_DENIED);
    assert_eq!(p.mem.read_vec(iosb(3), 16).unwrap(), ISB_PATTERN);
    assert!(p.idle());
}

const TIMEOUT_ZERO: u64 = 0x1_0208;

#[test]
fn with_the_ring_disabled_synchronous_reads_and_flushes_keep_the_blocking_executor() {
    let p = P::with("sync-off", Some("MINWINE_IO_URING=off"));
    p.mem.write_u64(TIMEOUT_ZERO, 0).unwrap();
    let (r, w) = p.sync_pipe();
    p.mem.write(buf(0), b"ok").unwrap();
    assert_eq!(p.sync_io(Sysno::NtWriteFile, w, 0, 2), NtStatus::SUCCESS);
    assert_eq!(p.sync_io(Sysno::NtReadFile, r, 1, 64), NtStatus::SUCCESS);
    assert_eq!(p.iosb(1), (NtStatus::SUCCESS, 2));
    let f = p.file("flush-off.bin", b"x");
    assert_eq!(p.call(Sysno::NtFlushBuffersFile, &[f.0, iosb(2)]), NtStatus::SUCCESS);
    assert_eq!(p.iosb(2), (NtStatus::SUCCESS, 0));
    assert!(p.idle());
}

#[test]
fn a_synchronous_directory_change_wait_is_cancelled_or_ended_by_its_close() {
    if !ring_available() {
        return;
    }
    let p = Arc::new(P::new("sync-notify"));
    std::fs::create_dir_all(p.dir.join("watched")).unwrap();
    // A synchronous directory handle (FILE_SYNCHRONOUS_IO_NONALERT).
    let open = |p: &P| {
        p.set_oa(Handle::NULL, r"\??\C:\watched");
        let access = acc::FILE_LIST_DIRECTORY | acc::SYNCHRONIZE;
        let s = p.call(Sysno::NtOpenFile, &[OUT, access as u64, OA, iosb(N - 1), 7, 0x21]);
        assert_eq!(s, NtStatus::SUCCESS);
        Handle(p.mem.read_u64(OUT).unwrap())
    };
    let d = open(&p);
    let notify =
        move |p: &P, i: u64| p.call(Sysno::NtNotifyChangeDirectoryFile, &[d.0, 0, 0, 0, iosb(i), buf(i), 64, 0x1, 0]);
    let waiter = blocked(&p, move |p| notify(p, 1));
    p.until("the wait", || p.waiting() == 1);
    assert_eq!(p.cancel_sync(Handle::CURRENT_THREAD, 0), NtStatus::SUCCESS);
    assert_eq!(waiter.join().unwrap(), NtStatus::CANCELLED);
    p.until("retirement", || p.idle());
    // A change completes the next one.
    let waiter = blocked(&p, move |p| notify(p, 2));
    p.until("the wait", || p.waiting() == 1);
    std::fs::write(p.dir.join("watched").join("new.txt"), b"x").unwrap();
    assert_eq!(waiter.join().unwrap(), NtStatus::SUCCESS);
    p.until("retirement", || p.idle());
    // The last close ends a waiting one with STATUS_NOTIFY_CLEANUP (D297).
    let waiter = blocked(&p, move |p| notify(p, 3));
    p.until("the wait", || p.waiting() == 1);
    assert_eq!(p.call(Sysno::NtClose, &[d.0]), NtStatus::SUCCESS);
    assert_eq!(waiter.join().unwrap(), NtStatus::NOTIFY_CLEANUP);
    p.until("retirement", || p.idle());
}

/// D392 with the real reactor: a read the page cache holds completes
/// before the call returns; one at the end of the file still pends on the
/// reactor and completes `STATUS_END_OF_FILE` there.
#[test]
fn a_cached_read_completes_at_once_and_one_at_the_end_still_pends() {
    if !ring_available() {
        return;
    }
    let p = P::new("cached");
    p.gw.with_nt_layer(|nt| nt.set_try_cached_reads(true));
    let f = p.file("data.bin", b"0123456789abcdef");
    let e = p.event();
    p.mem.write(iosb(0), &[0xEE; 16]).unwrap();
    // A filesystem that cannot read without waiting (tmpfs: EOPNOTSUPP)
    // gives the read to the reactor, as before D392.
    let host = std::fs::File::open(p.dir.join("data.bin")).unwrap();
    let nowait = sys::fs::pread_nowait(std::os::fd::AsFd::as_fd(&host), &mut [0u8; 1], 0)
        .is_err_and(|e| e.kind() == std::io::ErrorKind::Unsupported);
    let first = if nowait { NtStatus::PENDING } else { NtStatus::SUCCESS };
    assert_eq!(p.io(Sysno::NtReadFile, f, e, 0, 8, 4), first);
    if nowait {
        assert_eq!(p.wait(e), NtStatus::SUCCESS);
    }
    assert_eq!(p.iosb(0), (NtStatus::SUCCESS, 8));
    assert_eq!(p.mem.read_vec(buf(0), 8).unwrap(), b"456789ab");
    assert_eq!(p.wait(e), NtStatus::SUCCESS, "its event is set");
    let e2 = p.event();
    assert_eq!(p.io(Sysno::NtReadFile, f, e2, 1, 8, 16), NtStatus::PENDING);
    assert_eq!(p.wait(e2), NtStatus::SUCCESS);
    assert_eq!(p.iosb(1), (NtStatus::END_OF_FILE, 0));
    p.until("retirement", || p.idle());
}

/// D722: timer operations never wait in the backlog. With more pending pipe
/// reads than the ring holds, a timer set afterwards still arms at once and
/// fires on time.
#[test]
fn a_timer_arms_and_fires_while_pending_pipe_reads_fill_the_ring() {
    if !ring_available() {
        return;
    }
    let p = P::new("timer-full");
    let mut writers = Vec::new();
    let reads = ENTRIES as u64 + 64;
    for i in 0..reads {
        let (h, w) = p.pipe_reader();
        assert_eq!(p.io(Sysno::NtReadFile, h, Handle::NULL, i, 16, 0), NtStatus::PENDING, "read {i}");
        writers.push(w);
    }
    p.until("the backlog", || p.reactor().stats().most_backlog.load(Ordering::Relaxed) >= 1);
    let req = nt_abi::NtRequest::CreateSync {
        kind: nt_abi::SyncKind::Timer,
        handle_out: guest_mem::GuestPtr::new(OUT),
        access: nt_types::sync::timer::ALL_ACCESS,
        object: None,
        params: nt_abi::SyncParams::Timer { notification: true },
    };
    let h = match p.gw.with_nt_layer(|nt| nt.handle(&p.ctx, req)) {
        nt_abi::NtReply::Handle { status, handle, .. } if status == NtStatus::SUCCESS => handle,
        r => panic!("{r:?}"),
    };
    let set = Instant::now();
    let due = nt_layer::timers::SetTimer { due: -20 * 10_000, routine: 0, context: 0, resume: false, period: 0 };
    let now = crate::timers::monotonic_now();
    assert!(p.gw.with_nt_layer(|nt| nt.set_timer(&p.ctx, h, due, now)).is_ok());
    p.reactor().wake_timers().unwrap();
    let signalled = || {
        let (mono, real) = (crate::timers::monotonic_now(), crate::timers::realtime_now());
        p.gw.with_nt_layer(|nt| nt.query_timer(h, mono, real)).unwrap().signalled
    };
    p.until("the timer", signalled);
    let late = set.elapsed();
    assert!(late >= Duration::from_millis(20), "not before its time: {late:?}");
    assert!(late < Duration::from_secs(1), "fired {late:?} after its set, behind {reads} reads");
    assert_eq!(p.reactor().stats().timer_arms[0].load(Ordering::Relaxed), 1);
    assert!(p.reactor().stats().most_backlog.load(Ordering::Relaxed) >= 1, "the reads still waited");
    // The reads end with their pipes.
    drop(writers);
    p.until("the reads", || p.idle());
}

/// D723 item 1: each loop pass makes one `io_uring_enter`, which submits
/// what is queued and waits: no separate submit.
#[test]
fn each_loop_pass_makes_one_io_uring_enter() {
    if !ring_available() {
        return;
    }
    let p = P::new("one-enter");
    let (h, mut w) = p.pipe_reader();
    for i in 0..20 {
        let e = p.event();
        assert_eq!(p.io(Sysno::NtReadFile, h, e, i, 4, 0), NtStatus::PENDING);
        w.write_all(b"data").unwrap();
        assert_eq!(p.wait(e), NtStatus::SUCCESS);
        assert_eq!(p.iosb(i), (NtStatus::SUCCESS, 4));
    }
    let s = p.reactor().stats();
    let (loops, enters) = (s.loops.load(Ordering::SeqCst), s.enters.load(Ordering::SeqCst));
    assert!(loops >= 20, "{loops} passes");
    // The pass in progress may have counted its pass and not yet its enter.
    assert!(enters == loops || enters + 1 == loops, "{enters} enters for {loops} passes");
}

/// The gateway's sink, logging the order of publications ('c') and timer
/// passes ('t'); the first publication after `slow` is set sleeps.
struct Logging {
    inner: Weak<InProcessGateway>,
    log: Mutex<Vec<char>>,
    slow: AtomicBool,
}

impl Sink for Logging {
    fn complete(&self, c: Completion) {
        lock(&self.log).push('c');
        if self.slow.swap(false, Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(300));
        }
        self.inner.complete(c);
    }
    fn cancel_done(&self, ticket: CancelTicket, found: bool) {
        self.inner.cancel_done(ticket, found);
    }
    fn timer_pass(&self) -> Option<Deadlines> {
        lock(&self.log).push('t');
        self.inner.timer_pass()
    }
}

/// D723 item 2: an expiry that arrives while the reactor publishes a batch
/// of pipe completions runs its pass before the rest of the batch.
#[test]
fn a_timer_expiry_runs_its_pass_before_the_rest_of_a_batch() {
    if !ring_available() {
        return;
    }
    let mut logging = None;
    let p = P::built("timers-first", None, None, |gw| {
        let l =
            Arc::new(Logging { inner: Arc::downgrade(gw), log: Mutex::new(Vec::new()), slow: AtomicBool::new(false) });
        logging = Some(l.clone());
        l
    });
    let logging = logging.unwrap();
    const N: u64 = 40;
    let mut writers = Vec::new();
    for i in 0..N {
        let (h, w) = p.pipe_reader();
        assert_eq!(p.io(Sysno::NtReadFile, h, Handle::NULL, i, 4, 0), NtStatus::PENDING);
        writers.push(w);
    }
    p.until("the reads in the ring", || p.reactor().stats().most_in_flight.load(Ordering::Relaxed) as u64 > N);
    let req = nt_abi::NtRequest::CreateSync {
        kind: nt_abi::SyncKind::Timer,
        handle_out: guest_mem::GuestPtr::new(OUT),
        access: nt_types::sync::timer::ALL_ACCESS,
        object: None,
        params: nt_abi::SyncParams::Timer { notification: true },
    };
    let t = match p.gw.with_nt_layer(|nt| nt.handle(&p.ctx, req)) {
        nt_abi::NtReply::Handle { status, handle, .. } if status == NtStatus::SUCCESS => handle,
        r => panic!("{r:?}"),
    };
    // Due in 100 ms: the first publication below sleeps 300 ms, so the
    // expiry arrives while the rest of the batch waits.
    let due = nt_layer::timers::SetTimer { due: -100 * 10_000, routine: 0, context: 0, resume: false, period: 0 };
    let now = crate::timers::monotonic_now();
    assert!(p.gw.with_nt_layer(|nt| nt.set_timer(&p.ctx, t, due, now)).is_ok());
    p.reactor().wake_timers().unwrap();
    p.until("the timeout armed", || p.reactor().stats().timer_arms[0].load(Ordering::SeqCst) == 1);
    lock(&logging.log).clear();
    logging.slow.store(true, Ordering::SeqCst);
    for w in &mut writers {
        w.write_all(b"data").unwrap();
    }
    p.until("the reads", || p.idle());
    let log: String = lock(&logging.log).iter().collect();
    let first_pass = log.find('t').expect("the expiry's pass");
    let after = log[first_pass..].matches('c').count();
    assert!(after as u64 >= N / 2, "the pass ran behind the batch: {log}");
}

/// D723 item 4: the reactor waits on its eventfd with a ring read. A burst
/// of writes while the reactor is held gives one more completion, which
/// reads the whole count, and an idle reactor does not loop.
#[test]
fn a_burst_of_wake_writes_gives_one_read_completion_and_no_busy_loop() {
    if !ring_available() {
        return;
    }
    let p = P::new("wake-read");
    p.reactor().timers_ready().unwrap();
    let s = p.reactor().stats();
    let shared = &p.reactor().shared;
    // Started and idle in its first wait.
    p.until("the first pass", || s.enters.load(Ordering::SeqCst) >= 1);
    std::thread::sleep(Duration::from_millis(50));
    let (reads, count) = (s.wake_reads.load(Ordering::SeqCst), s.wake_count.load(Ordering::SeqCst));
    {
        // The reactor's first completion stops at the queue lock; the other
        // 99 writes land meanwhile.
        let _q = lock(&shared.queue);
        for _ in 0..100 {
            sys::notify::signal(&shared.wake).unwrap();
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    p.until("the count", || s.wake_count.load(Ordering::SeqCst) == count + 100);
    let completions = s.wake_reads.load(Ordering::SeqCst) - reads;
    assert!((1..=2).contains(&completions), "{completions} read completions for 100 writes");
    // Idle: no pass while nothing happens.
    std::thread::sleep(Duration::from_millis(50));
    let loops = s.loops.load(Ordering::SeqCst);
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(s.loops.load(Ordering::SeqCst), loops, "no busy loop");
}

#[test]
fn a_one_shot_sleep_expires_and_a_removed_one_is_cancelled() {
    if !ring_available() {
        return;
    }
    // winhttp's timeouts (D750 item 3): Executor::sleep_once on the poll
    // table, removed with remove_poll.
    let p = P::new("sleep-once");
    let exec = p.reactor().executor();
    let (tx, rx) = std::sync::mpsc::channel();
    let t0 = Instant::now();
    let tx1 = tx.clone();
    exec.sleep_once(Duration::from_millis(30), Box::new(move |r| tx1.send((1, r)).unwrap())).unwrap();
    let tx2 = tx.clone();
    let k = exec.sleep_once(Duration::from_secs(30), Box::new(move |r| tx2.send((2, r)).unwrap())).unwrap();
    let (which, r) = rx.recv_timeout(Duration::from_secs(5)).unwrap();
    assert_eq!((which, r), (1, -sys::uring::codes::ETIME));
    assert!(t0.elapsed() >= Duration::from_millis(30));
    exec.remove_poll(k);
    let (which, r) = rx.recv_timeout(Duration::from_secs(5)).unwrap();
    assert_eq!((which, r), (2, -sys::uring::codes::ECANCELED));
    assert!(t0.elapsed() < Duration::from_secs(5));
}

#[test]
fn a_posted_job_runs_on_the_reactor_thread() {
    if !ring_available() {
        return;
    }
    // winhttp's executor (D751 item 1): Executor::post.
    let p = P::new("post");
    let exec = p.reactor().executor();
    let (tx, rx) = std::sync::mpsc::channel();
    exec.post(Box::new(move || tx.send(std::thread::current().id()).unwrap())).unwrap();
    let id = rx.recv_timeout(LIMIT).unwrap();
    assert_ne!(id, std::thread::current().id());
}

mod http;
mod rounds;
mod serial;
mod sockets;
