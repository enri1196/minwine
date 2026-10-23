//! The ring protocol between a [`RingGateway`] and a [`RingServer`] in one
//! process: the guest side runs on a test thread over its own mapping of
//! the ring, and a `sleep` process stands in for the child the server
//! supervises and kills.

use super::*;
use broker::{Broker, Policy, Request, Roots, STD_OUTPUT, Streams, SystemInfo, Vfs};
use guest_mem::VecMemory;
use nt_abi::{Limits, NtRequest};
use nt_types::{Handle, Sysno};
use std::io::Write;
use std::path::PathBuf;
use sys::ring::exit_kind;

#[derive(Clone, Default)]
struct Capture(Arc<Mutex<Vec<u8>>>);
impl Write for Capture {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(b);
        Ok(b.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// Records each caller's identity; panics on `NtClose(0x666)`.
#[derive(Debug, Default)]
struct Spy(Arc<Mutex<Vec<CallCtx>>>);
impl Policy for Spy {
    fn check(&self, ctx: &CallCtx, req: &Request<'_>) -> Result<(), NtStatus> {
        self.0.lock().unwrap().push(*ctx);
        if let Request::Call(NtRequest::Close { handle: Handle(0x666) }) = req {
            panic!("deliberate panic in a broker handler");
        }
        Ok(())
    }
}

const BUF: u64 = 0x40_0000;
const IOSB: u64 = 0x50_0000;

struct Setup {
    server: RingServer,
    guest: RingGateway,
    broker_ring: Arc<Ring>,
    out: Capture,
    seen: Arc<Mutex<Vec<CallCtx>>>,
    dir: PathBuf,
}

fn setup(name: &str) -> Setup {
    let dir = std::env::temp_dir().join(format!("minwine-ring-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let vfs = Vfs::new(&Roots { system32: &dir, app: &dir, work: &dir }).unwrap();
    let out = Capture::default();
    let spy = Spy::default();
    let seen = spy.0.clone();
    let streams = Streams::new(Box::new(std::io::empty()), Box::new(out.clone()), Box::new(std::io::sink()));
    let broker = Broker::new(Box::new(spy), streams, vfs, SystemInfo { number_of_processors: 1, physical_pages: 1 });
    let mem = Arc::new(VecMemory::new());
    mem.map_bytes(BUF, b"through the ring\n");
    mem.map(IOSB, 16);
    let core = Arc::new(InProcessGateway::new(broker, mem, Limits::default()));
    let broker_ring = Arc::new(Ring::create(&[]).unwrap());
    let guest_ring = Arc::new(Ring::from_fd(broker_ring.fd().try_clone_to_owned().unwrap()).unwrap());
    Setup {
        server: RingServer::new(broker_ring.clone(), core, 8, 12),
        guest: RingGateway::new(guest_ring, MAIN_SLOT),
        broker_ring,
        out,
        seen,
        dir,
    }
}

/// A process that stands in for the guest child: it never exits by itself.
#[allow(clippy::zombie_processes)] // reaped by the server through its pidfd
fn stand_in() -> Child {
    let c = std::process::Command::new("sleep").arg("60").spawn().unwrap();
    Child::open(c.id()).unwrap()
}

const ANY: CallCtx = CallCtx { pid: 1234, tid: 5678 };

#[test]
fn calls_cross_the_ring_and_an_exit_ends_the_service() {
    let t = setup("calls");
    let server = std::thread::spawn(move || t.server.serve(stand_in()));
    let w = RawCall::new(Sysno::NtWriteFile, &[STD_OUTPUT.0, 0, 0, 0, IOSB, BUF, 17, 0, 0]);
    assert_eq!(t.guest.call(ANY, &w), Completion::Return(NtStatus::SUCCESS));
    assert_eq!(&*t.out.0.lock().unwrap(), b"through the ring\n");
    assert_eq!(t.guest.call(ANY, &RawCall::new(Sysno::NtClose, &[0x44])), Completion::Return(NtStatus::INVALID_HANDLE));
    let exit = RawCall::new(Sysno::NtTerminateProcess, &[Handle::CURRENT_PROCESS.0, 42]);
    assert_eq!(t.guest.call(ANY, &exit), Completion::ExitProcess(42));
    // The stand-in does not exit: the server kills it after the grace.
    let o = server.join().unwrap();
    assert_eq!(o.exit_status, Some(42));
    assert_eq!((o.verdict, o.record, o.child, o.reaped), (None, None, ChildStatus::Signaled(9), true));
    // The identity is the slot's, never the caller's.
    assert!(t.seen.lock().unwrap().iter().all(|c| *c == CallCtx { pid: 8, tid: 12 }));
    std::fs::remove_dir_all(t.dir).unwrap();
}

#[test]
fn a_corrupted_counter_is_a_protocol_violation() {
    let t = setup("violation");
    let server = std::thread::spawn(move || t.server.serve(stand_in()));
    assert_eq!(t.guest.call(ANY, &RawCall::new(Sysno::NtClose, &[0x44])), Completion::Return(NtStatus::INVALID_HANDLE));
    // The guest skips a request number.
    let slot = t.guest.ring.slot(MAIN_SLOT).unwrap();
    slot.store_req_seq(slot.req_seq() + 2);
    let o = server.join().unwrap();
    assert_eq!(o.verdict, Some(Verdict::ProtocolViolation { slot: MAIN_SLOT }));
    assert_eq!((o.exit_status, o.child, o.reaped), (None, ChildStatus::Signaled(9), true));
    std::fs::remove_dir_all(t.dir).unwrap();
}

#[test]
fn a_broker_panic_kills_the_child() {
    let t = setup("panic");
    let server = std::thread::spawn(move || t.server.serve(stand_in()));
    // The guest thread never gets an answer: run it on its own thread.
    let guest = std::thread::spawn(move || t.guest.call(ANY, &RawCall::new(Sysno::NtClose, &[0x666])));
    let o = server.join().unwrap();
    assert!(matches!(&o.verdict, Some(Verdict::BrokerPanic(m)) if m.contains("deliberate")), "{:?}", o.verdict);
    assert_eq!(o.child, ChildStatus::Signaled(9));
    assert!(!guest.is_finished(), "no reply after a panic");
    std::fs::remove_dir_all(t.dir).unwrap();
}

#[test]
fn a_second_call_while_one_is_outstanding_is_an_internal_error() {
    let t = setup("busy");
    let guest = Arc::new(t.guest);
    let g = guest.clone();
    let first = std::thread::spawn(move || g.call(ANY, &RawCall::new(Sysno::NtClose, &[4])));
    // No server: answer the first call by hand once it is posted.
    let slot = t.broker_ring.slot(MAIN_SLOT).unwrap();
    while slot.req_seq() != 1 {
        std::thread::yield_now();
    }
    assert_eq!(guest.call(ANY, &RawCall::new(Sysno::NtClose, &[8])), Completion::Return(NtStatus::INTERNAL_ERROR));
    assert_eq!(slot.req_seq(), 1, "the outstanding request was not overwritten");
    slot.post_reply(REPLY_RETURN, 0, 1);
    assert_eq!(first.join().unwrap(), Completion::Return(NtStatus::SUCCESS));
    std::fs::remove_dir_all(t.dir).unwrap();
}

#[test]
fn the_exit_record_reaches_the_outcome() {
    let t = setup("record");
    let child = stand_in();
    let pid = child.pid();
    let server = std::thread::spawn(move || t.server.serve(child));
    let rec = ExitRecord {
        kind: exit_kind::RUNTIME_ERROR,
        code: 1,
        signal: 0,
        rip: 0,
        addr: 0,
        message: b"app.exe: kernel32.dll not found".to_vec(),
    };
    t.guest.ring.write_exit_record(&rec);
    // The "child" dies of something else meanwhile.
    std::process::Command::new("kill").arg(pid.to_string()).status().unwrap();
    let o = server.join().unwrap();
    assert_eq!((o.record, o.child, o.exit_status), (Some(rec), ChildStatus::Signaled(15), None));
    std::fs::remove_dir_all(t.dir).unwrap();
}

#[test]
fn bootstrap_round_trips_and_refuses_malformed_input() {
    let b = Bootstrap {
        process_id: 8,
        main_thread_id: 12,
        number_of_processors: 16,
        file_name: "app.exe".into(),
        args: vec!["a b".into(), String::new(), "\u{e9}".into()],
        env: vec![("K".into(), "V=1".into())],
    };
    let bytes = b.encode();
    assert_eq!(Bootstrap::decode(&bytes), Ok(b.clone()));
    assert_eq!(Bootstrap::decode(&Bootstrap::default().encode()), Ok(Bootstrap::default()));
    for n in 0..bytes.len() {
        assert!(Bootstrap::decode(&bytes[..n]).is_err(), "truncated at {n}");
    }
    let mut trailing = bytes.clone();
    trailing.push(0);
    assert!(Bootstrap::decode(&trailing).is_err());
    // A huge count or length, and a string that is not UTF-8.
    let mut huge = bytes.clone();
    huge[12..16].copy_from_slice(&u32::MAX.to_le_bytes());
    assert!(Bootstrap::decode(&huge).is_err());
    let mut count = Bootstrap::default().encode();
    count[16..20].copy_from_slice(&0x1000_0000u32.to_le_bytes());
    assert!(Bootstrap::decode(&count).is_err());
    let mut bad = bytes;
    bad[16] = 0xFF;
    assert!(Bootstrap::decode(&bad).is_err());
}
