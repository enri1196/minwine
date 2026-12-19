//! Transfers of a regular file longer than one round (D985) through the
//! gateway, the NT layer and a real ring, with 8-byte rounds: an overlapped
//! read or write moves the caller's whole length and completes once (one
//! event, one APC, one completion packet); a round the kernel cancels ends
//! it `STATUS_CANCELLED` with the bytes before it; a guest buffer that
//! faults in a later round ends it with `STATUS_ACCESS_VIOLATION`; the
//! blocking executor (a synchronous file object with an event, an
//! asynchronous one the reactor cannot take) runs the same rounds; a pipe's
//! read stays one round and a longer pipe write is refused, as before.

use nt_types::abi::FileCompletionInformation;
use nt_types::file::info_class as ic;
use nt_types::sync::io_completion as ioc;

use super::*;

const ROUND: usize = 8;
/// Scratch in the `OUT` page, past what the other helpers use.
const PORT_INFO: u64 = OUT + 0x800;
const PORT_KEY: u64 = OUT + 0x820;
const PORT_CTX: u64 = OUT + 0x828;
const PORT_IOSB: u64 = OUT + 0x830;
const PORT_TIME: u64 = OUT + 0x840;
const KEY_ARG: u64 = OUT + 0x850;
/// Guest buffers of 8 mapped bytes: a later round's copy faults.
const SHORT_READ: u64 = 0x300_0000;
const SHORT_WRITE: u64 = 0x300_1000;
const ROUTINE: u64 = 0x7000_1000;
const FILE_SYNCHRONOUS_IO_NONALERT: u32 = 0x20;

fn text() -> Vec<u8> {
    (0..50u8).map(|i| b'A' + i % 26).collect()
}

/// [`P::built`] with 8-byte rounds, for decode and the NT layer's staging.
fn small(name: &str) -> P {
    let dir = std::env::temp_dir().join(format!("minwine-io-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let vfs = Vfs::new(&Roots { drive_c: &dir, system32: Some(&dir), work: Some(&dir) }).unwrap();
    std::fs::create_dir_all(dir.join(".pipes")).unwrap();
    assert!(vfs.set_pipe_root(&dir.join(".pipes")));
    let streams = Streams::new(Box::new(std::io::empty()), Box::new(std::io::sink()), Box::new(std::io::sink()));
    let mut nt = NtLayer::new(streams, vfs, SystemInfo { number_of_processors: 1, physical_pages: 1 });
    nt.set_try_cached_reads(false);
    let ctx = nt.startup_info().main_thread;
    let mem = Arc::new(VecMemory::new());
    mem.map(OUT, 0x1000).map(IOSBS, (16 * N) as usize).map(BUFS, (64 * N) as usize);
    mem.map(SHORT_READ, ROUND).map(SHORT_WRITE, ROUND);
    let limits = Limits { max_io_len: ROUND, ..Limits::default() };
    let gw = Arc::new(InProcessGateway::new(nt, mem.clone(), limits));
    let faults = Arc::new(Faults::default());
    let config = Config { disabled: None, entries: RING_ENTRIES, faults: Some(faults.clone()), hold: None };
    let sink: Arc<dyn Sink> = Arc::new(Arc::downgrade(&gw));
    let reactor = Reactor::new(sink, config).unwrap();
    let executor = reactor.executor();
    gw.with_nt_layer(|nt| nt.set_executor(executor));
    P { gw, mem, ctx, dir, reactor: Some(reactor), faults }
}

impl P {
    fn file_with(&self, name: &str, data: &[u8], options: u32, access: u32) -> Handle {
        let path = self.dir.join(name);
        std::fs::write(&path, data).unwrap();
        let f = std::fs::OpenOptions::new().read(true).write(true).open(&path).unwrap();
        self.gw.with_nt_layer(|nt| nt.insert_host_file(f, name, options, access)).unwrap()
    }

    fn contents(&self, name: &str) -> Vec<u8> {
        std::fs::read(self.dir.join(name)).unwrap()
    }

    fn apcs(&self) -> Vec<(u64, u64)> {
        let mut v = Vec::new();
        while let Some(a) = self.gw.with_nt_layer(|nt| nt.next_user_apc(&self.ctx)) {
            v.push((a.routine, a.argument1));
        }
        v
    }

    /// `NtRemoveIoCompletion` that does not wait: its status, key, context
    /// and status block.
    fn remove(&self, port: Handle) -> (NtStatus, u64, u64, (NtStatus, u64)) {
        self.mem.write_u64(PORT_TIME, 0).unwrap();
        let s = self.call(Sysno::NtRemoveIoCompletion, &[port.0, PORT_KEY, PORT_CTX, PORT_IOSB, PORT_TIME]);
        let b = self.mem.read_pod(GuestPtr::<IoStatusBlock>::new(PORT_IOSB)).unwrap();
        let (key, ctx) = (self.mem.read_u64(PORT_KEY).unwrap(), self.mem.read_u64(PORT_CTX).unwrap());
        (s, key, ctx, (NtStatus(b.status as u32), b.information))
    }
}

#[test]
fn an_overlapped_read_longer_than_a_round_moves_every_byte_and_completes_once() {
    if !ring_available() {
        return;
    }
    let p = small("rounds-read");
    let data = text();
    let f = p.file("data.bin", &data);
    // With an event: 40 bytes from 3, five rounds.
    let e = p.event();
    assert_eq!(p.io(Sysno::NtReadFile, f, e, 0, 40, 3), NtStatus::PENDING);
    assert_eq!(p.wait(e), NtStatus::SUCCESS);
    assert_eq!(p.iosb(0), (NtStatus::SUCCESS, 40));
    assert_eq!(p.mem.read_vec(buf(0), 40).unwrap(), &data[3..43]);
    // Past the end: what the file holds, the last round short.
    let e = p.event();
    assert_eq!(p.io(Sysno::NtReadFile, f, e, 1, 64, 0), NtStatus::PENDING);
    assert_eq!(p.wait(e), NtStatus::SUCCESS);
    assert_eq!(p.iosb(1), (NtStatus::SUCCESS, 50));
    assert_eq!(p.mem.read_vec(buf(1), 50).unwrap(), data);
    // Exactly two rounds, ending at the end of the file.
    let e = p.event();
    assert_eq!(p.io(Sysno::NtReadFile, f, e, 2, 16, 34), NtStatus::PENDING);
    assert_eq!(p.wait(e), NtStatus::SUCCESS);
    assert_eq!(p.iosb(2), (NtStatus::SUCCESS, 16));
    assert_eq!(p.mem.read_vec(buf(2), 16).unwrap(), &data[34..]);
    // With an APC routine: one APC for all the rounds.
    p.mem.write_u64(OFF, 5).unwrap();
    let s = p.call(Sysno::NtReadFile, &[f.0, 0, ROUTINE, 0x55, iosb(3), buf(3), 30, OFF, 0]);
    assert_eq!(s, NtStatus::PENDING);
    p.until("retirement", || p.idle());
    assert_eq!(p.iosb(3), (NtStatus::SUCCESS, 30));
    assert_eq!(p.mem.read_vec(buf(3), 30).unwrap(), &data[5..35]);
    assert_eq!(p.apcs(), [(ROUTINE, iosb(3))]);
    // With a completion port: one packet for all the rounds.
    let g = p.file("port.bin", &data);
    assert_eq!(p.call(Sysno::NtCreateIoCompletion, &[OUT, ioc::ALL_ACCESS as u64, 0, 0]), NtStatus::SUCCESS);
    let port = Handle(p.mem.read_u64(OUT).unwrap());
    p.mem.write_pod(GuestPtr::new(PORT_INFO), &FileCompletionInformation { port: port.0, key: 0x4B }).unwrap();
    let s =
        p.call(Sysno::NtSetInformationFile, &[g.0, iosb(N - 1), PORT_INFO, 16, ic::FILE_COMPLETION_INFORMATION as u64]);
    assert_eq!(s, NtStatus::SUCCESS);
    p.mem.write_u64(OFF, 1).unwrap();
    let s = p.call(Sysno::NtReadFile, &[g.0, 0, 0, 0x77, iosb(4), buf(4), 45, OFF, 0]);
    assert_eq!(s, NtStatus::PENDING);
    p.until("retirement", || p.idle());
    assert_eq!(p.mem.read_vec(buf(4), 45).unwrap(), &data[1..46]);
    assert_eq!(p.remove(port), (NtStatus::SUCCESS, 0x4B, 0x77, (NtStatus::SUCCESS, 45)));
    assert_eq!(p.remove(port).0, NtStatus(0x102), "one packet only: STATUS_TIMEOUT");
}

#[test]
fn an_overlapped_write_longer_than_a_round_writes_every_byte_and_completes_once() {
    if !ring_available() {
        return;
    }
    let p = small("rounds-write");
    let data = text();
    let f = p.file("data.bin", b"head");
    let e = p.event();
    p.mem.write(buf(0), &data[..30]).unwrap();
    assert_eq!(p.io(Sysno::NtWriteFile, f, e, 0, 30, 10), NtStatus::PENDING);
    assert_eq!(p.wait(e), NtStatus::SUCCESS);
    assert_eq!(p.iosb(0), (NtStatus::SUCCESS, 30));
    let mut want = b"head".to_vec();
    want.resize(10, 0);
    want.extend_from_slice(&data[..30]);
    assert_eq!(p.contents("data.bin"), want);
    // With an APC routine: one APC.
    p.mem.write(buf(1), &data[20..43]).unwrap();
    p.mem.write_u64(OFF, 0).unwrap();
    let s = p.call(Sysno::NtWriteFile, &[f.0, 0, ROUTINE, 0x55, iosb(1), buf(1), 23, OFF, 0]);
    assert_eq!(s, NtStatus::PENDING);
    p.until("retirement", || p.idle());
    assert_eq!(p.iosb(1), (NtStatus::SUCCESS, 23));
    assert_eq!(&p.contents("data.bin")[..23], &data[20..43]);
    assert_eq!(p.apcs(), [(ROUTINE, iosb(1))]);
}

#[test]
fn a_round_the_kernel_cancels_ends_the_transfer_cancelled_with_the_bytes_before_it() {
    if !ring_available() {
        return;
    }
    let p = small("rounds-cancel");
    let data = text();
    let f = p.file("data.bin", &data);
    // The first round completes whole, the second is cancelled.
    lock(&p.faults.cqe).extend([ROUND as i32, -codes::ECANCELED]);
    let e = p.event();
    p.mem.write(buf(0), &[0xEE; 24]).unwrap();
    assert_eq!(p.io(Sysno::NtReadFile, f, e, 0, 24, 0), NtStatus::PENDING);
    assert_eq!(p.wait(e), NtStatus::SUCCESS);
    assert_eq!(p.iosb(0), (NtStatus::CANCELLED, 8));
    assert_eq!(p.mem.read_vec(buf(0), 8).unwrap(), &data[..8]);
    p.until("retirement", || p.idle());
    // A write likewise: the first round stays written.
    let g = p.file("out.bin", b"");
    lock(&p.faults.cqe).extend([ROUND as i32, -codes::ECANCELED]);
    let e = p.event();
    p.mem.write(buf(1), &data[..24]).unwrap();
    assert_eq!(p.io(Sysno::NtWriteFile, g, e, 1, 24, 0), NtStatus::PENDING);
    assert_eq!(p.wait(e), NtStatus::SUCCESS);
    assert_eq!(p.iosb(1), (NtStatus::CANCELLED, 8));
    assert_eq!(&p.contents("out.bin")[..8], &data[..8]);
    p.until("retirement", || p.idle());
}

#[test]
fn a_guest_buffer_that_faults_in_a_later_round_ends_the_transfer_with_an_access_violation() {
    if !ring_available() {
        return;
    }
    let p = small("rounds-fault");
    let data = text();
    let f = p.file("data.bin", &data);
    // A read into 8 mapped bytes: the second round's copy faults.
    let e = p.event();
    p.mem.write_u64(OFF, 0).unwrap();
    let s = p.call(Sysno::NtReadFile, &[f.0, e.0, 0, 0, iosb(0), SHORT_READ, 24, OFF, 0]);
    assert_eq!(s, NtStatus::PENDING);
    assert_eq!(p.wait(e), NtStatus::SUCCESS);
    assert_eq!(p.iosb(0), (NtStatus::ACCESS_VIOLATION, 0));
    assert_eq!(p.mem.read_vec(SHORT_READ, 8).unwrap(), &data[..8]);
    p.until("retirement", || p.idle());
    // A write from 8 mapped bytes: the second round's copy faults, the
    // first stays written.
    let g = p.file("out.bin", b"");
    p.mem.write(SHORT_WRITE, &data[..8]).unwrap();
    let e = p.event();
    let s = p.call(Sysno::NtWriteFile, &[g.0, e.0, 0, 0, iosb(1), SHORT_WRITE, 24, OFF, 0]);
    assert_eq!(s, NtStatus::PENDING);
    assert_eq!(p.wait(e), NtStatus::SUCCESS);
    assert_eq!(p.iosb(1), (NtStatus::ACCESS_VIOLATION, 0));
    assert_eq!(p.contents("out.bin"), &data[..8]);
    p.until("retirement", || p.idle());
}

#[test]
fn the_blocking_executor_runs_the_same_rounds() {
    if !ring_available() {
        return;
    }
    let p = small("rounds-blocking");
    let data = text();
    // A synchronous file object with an event: a request on the calling
    // thread; and with a `Key`, the ordinary decode's transfer.
    let s = p.file_with("sync.bin", &data, FILE_SYNCHRONOUS_IO_NONALERT, RW);
    let e = p.event();
    assert_eq!(p.io(Sysno::NtReadFile, s, e, 0, 40, 3), NtStatus::SUCCESS);
    assert_eq!(p.wait(e), NtStatus::SUCCESS);
    assert_eq!(p.iosb(0), (NtStatus::SUCCESS, 40));
    assert_eq!(p.mem.read_vec(buf(0), 40).unwrap(), &data[3..43]);
    p.mem.write_u64(OFF, 0).unwrap();
    let r = p.call(Sysno::NtReadFile, &[s.0, 0, 0, 0, iosb(1), buf(1), 64, OFF, KEY_ARG]);
    assert_eq!((r, p.iosb(1)), (NtStatus::SUCCESS, (NtStatus::SUCCESS, 50)));
    assert_eq!(p.mem.read_vec(buf(1), 50).unwrap(), data);
    p.mem.write(buf(2), &data[..30]).unwrap();
    let e = p.event();
    assert_eq!(p.io(Sysno::NtWriteFile, s, e, 2, 30, 50), NtStatus::SUCCESS);
    assert_eq!(p.iosb(2), (NtStatus::SUCCESS, 30));
    let r = p.call(Sysno::NtWriteFile, &[s.0, 0, 0, 0, iosb(3), buf(2), 30, OFF, KEY_ARG]);
    assert_eq!((r, p.iosb(3)), (NtStatus::SUCCESS, (NtStatus::SUCCESS, 30)));
    let mut want = data[..30].to_vec();
    want.extend_from_slice(&data[30..50]);
    want.extend_from_slice(&data[..30]);
    assert_eq!(p.contents("sync.bin"), want);
    // An asynchronous file object that appends: the reactor cannot take it,
    // so the call completes on the blocking executor.
    let a = p.file_with("append.bin", b"0123", 0, acc::FILE_APPEND_DATA | acc::FILE_GENERIC_READ);
    let e = p.event();
    p.mem.write(buf(4), &data[..30]).unwrap();
    assert_eq!(p.io(Sysno::NtWriteFile, a, e, 4, 30, 0), NtStatus::SUCCESS);
    assert_eq!(p.iosb(4), (NtStatus::SUCCESS, 30));
    let mut want = b"0123".to_vec();
    want.extend_from_slice(&data[..30]);
    assert_eq!(p.contents("append.bin"), want);
    p.until("retirement", || p.idle());
}

#[test]
fn a_pipe_read_stays_one_round_and_a_longer_pipe_write_is_refused() {
    if !ring_available() {
        return;
    }
    let p = small("rounds-pipe");
    let (h, mut w) = p.pipe_reader();
    w.write_all(&text()[..20]).unwrap();
    let e = p.event();
    assert_eq!(p.io(Sysno::NtReadFile, h, e, 0, 16, 0), NtStatus::PENDING);
    assert_eq!(p.wait(e), NtStatus::SUCCESS);
    assert_eq!(p.iosb(0), (NtStatus::SUCCESS, ROUND as u64), "what one read of one round got");
    let (hw, _r) = p.pipe_writer();
    let e = p.event();
    p.mem.write(iosb(1), &[0xEE; 16]).unwrap();
    assert_eq!(p.io(Sysno::NtWriteFile, hw, e, 1, 16, 0), NtStatus::INVALID_PARAMETER);
    assert_eq!(p.mem.read_vec(iosb(1), 16).unwrap(), [0xEE; 16]);
    p.until("retirement", || p.idle());
}
