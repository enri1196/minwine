//! M9 Task 09 (D255): `NtReadFile`/`NtWriteFile` with an event and an APC,
//! the pending-request registry under the NT layer, the offset and
//! alignment rules, handle close and process shutdown. Calls go through
//! the real decoder over mock memory, as in the M3/M4 tests.

use nt_types::sync::{event, mutant};

use super::*;
use crate::pending::{CopyFault, CopyOut};
use crate::sync::SyncBackend;

const OFF: u64 = BUF + 0x8000; // a LARGE_INTEGER byte offset
const ROUTINE: u64 = 0x7000_1000;
const CONTEXT: u64 = 0x55;

impl T {
    fn new_event(&mut self, access: u32, signaled: bool) -> Handle {
        let call =
            RawCall::new(Sysno::NtCreateEvent, &[OUT, access as u64, 0, event::NOTIFICATION as u64, signaled as u64]);
        assert_eq!(self.call(call), NtStatus::SUCCESS);
        Handle(self.m.read_u64(OUT).unwrap())
    }

    fn signaled(&self, h: Handle) -> bool {
        let Ok(Object::Sync(s)) = self.b.handles().get(h).map(|e| e.object.clone()) else { panic!("an event") };
        self.b.engine().read_event(&s.obj).unwrap().1
    }

    fn event_object(&self, h: Handle) -> crate::sync::SyncObject {
        let Ok(Object::Sync(s)) = self.b.handles().get(h).map(|e| e.object.clone()) else { panic!("an event") };
        s.obj.clone()
    }

    /// `NtReadFile`/`NtWriteFile` with completion arguments; `len` bytes at
    /// `BUF`, an optional offset.
    fn io(&mut self, nr: Sysno, h: Handle, event: Handle, apc: (u64, u64), len: u64, offset: Option<i64>) -> NtStatus {
        let off = offset.map_or(0, |o| {
            self.m.write_u64(OFF, o as u64).unwrap();
            OFF
        });
        self.call(RawCall::new(nr, &[h.0, event.0, apc.0, apc.1, IOSB, BUF, len, off, 0]))
    }

    fn iosb(&self) -> (NtStatus, u64) {
        (NtStatus(self.m.read_u32(IOSB).unwrap()), self.m.read_pod(information(IOSB)).unwrap())
    }

    fn new_file(&mut self, rel: &str, data: &[u8], options: u32) -> Handle {
        std::fs::write(self._dirs.path(rel), data).unwrap();
        let name = format!(r"\??\C:\{}", rel.replace('/', "\\"));
        let (s, h) = self.create(0, &name, RW, disp::FILE_OPEN, options);
        assert_eq!(s, NtStatus::SUCCESS, "{name}");
        h
    }
}

#[test]
fn a_read_with_an_event_and_an_apc_publishes_then_signals_then_queues() {
    let mut t = T::new("io-event-apc");
    let f = t.new_file("work/data.txt", b"hello, world", SYNC);
    let e = t.new_event(event::ALL_ACCESS, true);
    assert_eq!(t.io(Sysno::NtReadFile, f, e, (ROUTINE, CONTEXT), 5, None), NtStatus::SUCCESS);
    assert_eq!(t.m.read_vec(BUF, 5).unwrap(), b"hello");
    assert_eq!(t.iosb(), (NtStatus::SUCCESS, 5));
    assert!(t.signaled(e), "set after the operation completes");
    // The APC is queued on the initiating thread: ApcRoutine(ApcContext,
    // IoStatusBlock, 0). The synchronous call itself never runs it.
    let apc = t.b.next_user_apc(&CTX).expect("queued");
    assert_eq!(apc, threads::UserApc { routine: ROUTINE, context: CONTEXT, argument1: IOSB, argument2: 0 });
    assert!(t.b.next_user_apc(&CTX).is_none(), "exactly one");
    assert!(t.b.requests().is_empty(), "the request retired");

    // A write: the same.
    assert!(t.b.engine().reset_event(&t.event_object(e)).is_ok());
    t.m.write(BUF, b"HELLO").unwrap();
    assert_eq!(t.io(Sysno::NtWriteFile, f, e, (ROUTINE, 9), 5, Some(0)), NtStatus::SUCCESS);
    assert_eq!(t.iosb(), (NtStatus::SUCCESS, 5));
    assert!(t.signaled(e));
    assert_eq!(t.b.next_user_apc(&CTX).map(|a| a.context), Some(9));
    assert_eq!(std::fs::read(t._dirs.path("work/data.txt")).unwrap(), b"HELLO, world");
}

#[test]
fn the_iosb_is_visible_before_the_event_is_set() {
    // Publication under the NT-layer lock: at the IO_STATUS_BLOCK's copy the
    // event is still reset; after the publication it is set.
    struct Watch {
        engine: crate::sync::Engine,
        event: crate::sync::SyncObject,
        seen: Vec<(u64, bool)>,
    }
    impl CopyOut for Watch {
        fn write(&mut self, addr: u64, _: &[u8]) -> Result<(), CopyFault> {
            self.seen.push((addr, self.engine.read_event(&self.event).unwrap().1));
            Ok(())
        }
    }
    let mut t = T::new("io-order");
    let f = t.new_file("work/data.txt", b"abc", SYNC);
    let e = t.new_event(event::ALL_ACCESS, true);
    let req = NtRequest::ReadFile {
        file: f,
        notify: nt_abi::IoNotify { event: e, apc_routine: 0, apc_context: 0 },
        io_status: GuestPtr::new(IOSB),
        buffer: GuestPtr::new(BUF),
        length: 3,
        byte_offset: None,
        key: None,
    };
    let Handled::Block(op) = t.b.dispatch(&CTX, req) else { panic!("a read runs outside the lock") };
    assert!(!t.signaled(e), "reset at submission");
    assert_eq!(t.b.requests().len(), 1);
    let Unblocked::Io(done) = op.run() else { panic!() };
    let mut watch = Watch { engine: t.b.engine().clone(), event: t.event_object(e), seen: Vec::new() };
    assert_eq!(t.b.complete_io(&CTX, done, &mut watch), Some(NtStatus::SUCCESS));
    // The IOSB's Information, then its Status (D263).
    assert_eq!(
        watch.seen,
        vec![(BUF, false), (IOSB + 8, false), (IOSB, false)],
        "data, then IOSB, both before the event"
    );
    assert!(t.signaled(e));
}

#[test]
fn end_of_file_and_failures_leave_the_event_reset_and_queue_no_apc() {
    let mut t = T::new("io-eof");
    let f = t.new_file("work/empty.txt", b"", SYNC);
    let e = t.new_event(event::ALL_ACCESS, true);
    assert_eq!(t.io(Sysno::NtReadFile, f, e, (ROUTINE, 1), 4, None), NtStatus::END_OF_FILE);
    assert_eq!(t.iosb(), (NtStatus::END_OF_FILE, 0), "the IOSB as D45 writes it");
    assert!(!t.signaled(e), "reset when the read began; an error status signals nothing");
    assert!(t.b.next_user_apc(&CTX).is_none());
    // A failure found while the request runs (a directory): no IOSB.
    let (s, dir) = t.create(0, r"\??\C:\work", acc::GENERIC_READ | acc::SYNCHRONIZE, disp::FILE_OPEN, SYNC);
    assert_eq!(s, NtStatus::SUCCESS);
    t.m.write(IOSB, &[0xCC; 16]).unwrap();
    assert_eq!(t.io(Sysno::NtReadFile, dir, e, (ROUTINE, 1), 4, None), NtStatus::INVALID_DEVICE_REQUEST);
    assert_eq!(t.m.read_vec(IOSB, 16).unwrap(), [0xCC; 16]);
    assert!(t.b.next_user_apc(&CTX).is_none());
    assert!(t.b.requests().is_empty());
}

#[test]
fn the_event_is_checked_before_the_operation_begins() {
    let mut t = T::new("io-event-checks");
    let f = t.new_file("work/data.txt", b"0123456789", SYNC);
    let wait_only = t.new_event(acc::SYNCHRONIZE, true);
    let call = RawCall::new(Sysno::NtCreateMutant, &[OUT, mutant::ALL_ACCESS as u64, 0, 0]);
    assert_eq!(t.call(call), NtStatus::SUCCESS);
    let mutex = Handle(t.m.read_u64(OUT).unwrap());
    for (event, status) in [
        (Handle(0x7FF0), NtStatus::INVALID_HANDLE),
        (mutex, NtStatus::OBJECT_TYPE_MISMATCH),
        (Handle::CURRENT_THREAD, NtStatus::OBJECT_TYPE_MISMATCH),
        (wait_only, NtStatus::ACCESS_DENIED),
        (f, NtStatus::OBJECT_TYPE_MISMATCH),
    ] {
        t.m.write(IOSB, &[0xCC; 16]).unwrap();
        assert_eq!(t.io(Sysno::NtReadFile, f, event, (0, 0), 4, None), status, "{event:?}");
        assert_eq!(t.m.read_vec(IOSB, 16).unwrap(), [0xCC; 16], "nothing written");
    }
    assert!(t.signaled(wait_only), "a refused request resets nothing");
    // Nothing was read: the position is still 0.
    assert_eq!(t.io(Sysno::NtReadFile, f, Handle::NULL, (0, 0), 4, None), NtStatus::SUCCESS);
    assert_eq!(t.m.read_vec(BUF, 4).unwrap(), b"0123");
    // The file handle comes first: a bad file with a bad event is a bad file.
    assert_eq!(t.io(Sysno::NtReadFile, Handle(0x7FF0), mutex, (0, 0), 4, None), NtStatus::INVALID_HANDLE);
    // Access before the event: a read-only handle cannot write.
    let ro = t.open(r"\??\C:\work\data.txt", acc::GENERIC_READ);
    assert_eq!(t.io(Sysno::NtWriteFile, ro, mutex, (0, 0), 1, None), NtStatus::ACCESS_DENIED);
}

#[test]
fn std_streams_take_an_event_and_an_apc_too() {
    let mut t = T::new("io-std");
    let e = t.new_event(event::ALL_ACCESS, false);
    t.m.write(BUF, b"out").unwrap();
    assert_eq!(t.io(Sysno::NtWriteFile, STD_OUTPUT, e, (ROUTINE, 3), 3, None), NtStatus::SUCCESS);
    assert_eq!(&*t.out.0.lock().unwrap(), b"out");
    assert!(t.signaled(e));
    assert_eq!(t.b.next_user_apc(&CTX).map(|a| a.argument1), Some(IOSB));
    assert_eq!(t.io(Sysno::NtReadFile, STD_INPUT, e, (0, 0), 4, None), NtStatus::SUCCESS);
    assert_eq!(t.m.read_vec(BUF, 4).unwrap(), b"line");
}

#[test]
fn no_intermediate_buffering_needs_sector_multiples() {
    let mut t = T::new("io-unbuffered");
    let f = t.new_file("work/raw.bin", &[7u8; 2048], SYNC | opt::FILE_NO_INTERMEDIATE_BUFFERING);
    assert_eq!(t.io(Sysno::NtReadFile, f, Handle::NULL, (0, 0), 100, None), NtStatus::INVALID_PARAMETER);
    assert_eq!(t.io(Sysno::NtReadFile, f, Handle::NULL, (0, 0), 512, Some(100)), NtStatus::INVALID_PARAMETER);
    assert_eq!(t.io(Sysno::NtReadFile, f, Handle::NULL, (0, 0), 512, Some(512)), NtStatus::SUCCESS);
    assert_eq!(t.iosb(), (NtStatus::SUCCESS, 512));
    // The file pointer stands for an omitted offset: it is at 1024 now.
    assert_eq!(t.io(Sysno::NtReadFile, f, Handle::NULL, (0, 0), 1024, None), NtStatus::SUCCESS);
    assert_eq!(t.set_position(f, 3), NtStatus::SUCCESS);
    assert_eq!(t.io(Sysno::NtWriteFile, f, Handle::NULL, (0, 0), 512, None), NtStatus::INVALID_PARAMETER);
    assert_eq!(t.io(Sysno::NtWriteFile, f, Handle::NULL, (0, 0), 512, Some(0)), NtStatus::SUCCESS);
    assert_eq!(t.io(Sysno::NtWriteFile, f, Handle::NULL, (0, 0), 0, Some(0)), NtStatus::SUCCESS, "0 is a multiple");
    // A buffered file takes any length and offset.
    let g = t.new_file("work/cooked.bin", &[7u8; 64], SYNC);
    assert_eq!(t.io(Sysno::NtReadFile, g, Handle::NULL, (0, 0), 3, Some(5)), NtStatus::SUCCESS);
}

#[test]
fn an_asynchronous_file_object_needs_an_explicit_offset() {
    // No asynchronous file object can be opened before Task 11 (NtCreateFile
    // refuses it), so the test makes one directly.
    let mut t = T::new("io-async");
    std::fs::write(t._dirs.path("work/a.bin"), b"async data").unwrap();
    let file = std::fs::File::open(t._dirs.path("work/a.bin")).unwrap();
    let path = vfs::NtPath::File { root: vfs::Root::C, components: vec!["a.bin".into()], trailing_separator: false };
    let object = Object::File(Arc::new(FileObject::new(file, path, false, 0, None)));
    let h = t.b.handles.insert(object, Access(acc::FILE_GENERIC_READ)).unwrap();
    let e = t.new_event(event::ALL_ACCESS, false);
    assert_eq!(t.io(Sysno::NtReadFile, h, e, (0, 0), 5, None), NtStatus::INVALID_PARAMETER);
    let pointer = nt_types::file::FILE_USE_FILE_POINTER_POSITION;
    assert_eq!(t.io(Sysno::NtReadFile, h, e, (0, 0), 5, Some(pointer)), NtStatus::INVALID_PARAMETER);
    assert!(!t.signaled(e));
    // With an offset the blocking executor completes it at once: an
    // immediate success, which still sets the event (documented for
    // SetFileCompletionNotificationModes).
    assert_eq!(t.io(Sysno::NtReadFile, h, e, (0, 0), 4, Some(6)), NtStatus::SUCCESS);
    assert_eq!(t.m.read_vec(BUF, 4).unwrap(), b"data");
    assert!(t.signaled(e));
    assert_eq!(t.io(Sysno::NtReadFile, h, e, (0, 0), 4, Some(-5)), NtStatus::INVALID_PARAMETER);
}

#[test]
fn closing_the_last_handle_mid_request_keeps_its_file_event_and_apc() {
    let mut t = T::new("io-close");
    let f = t.new_file("work/original", b"original", SYNC);
    let e = t.new_event(event::ALL_ACCESS, false);
    let req = NtRequest::ReadFile {
        file: f,
        notify: nt_abi::IoNotify { event: e, apc_routine: ROUTINE, apc_context: CONTEXT },
        io_status: GuestPtr::new(IOSB),
        buffer: GuestPtr::new(BUF),
        length: 8,
        byte_offset: None,
        key: None,
    };
    let Handled::Block(op) = t.b.dispatch(&CTX, req) else { panic!() };
    let event = t.event_object(e);
    // Both handles go and are reused; the request is not retargeted.
    assert_eq!(t.close(f), NtStatus::SUCCESS);
    assert_eq!(t.close(e), NtStatus::SUCCESS);
    let replacement = t.new_file("work/replacement", b"replacement", SYNC);
    assert_eq!(replacement, f, "the numeric handle is reused");
    let Unblocked::Io(done) = op.run() else { panic!() };
    let reply = t.b.complete_io_recorded(&CTX, done);
    assert_eq!(nt_abi::complete(&reply, &t.m).status, NtStatus::SUCCESS);
    assert_eq!(t.m.read_vec(BUF, 8).unwrap(), b"original");
    assert!(t.b.engine().read_event(&event).unwrap().1, "the event object outlived its handle");
    assert_eq!(t.b.next_user_apc(&CTX).map(|a| a.routine), Some(ROUTINE));
    assert!(t.b.requests().is_empty());
}

#[test]
fn after_process_shutdown_commits_a_late_completion_writes_and_signals_nothing() {
    let mut t = T::new("io-shutdown");
    let f = t.new_file("work/data.txt", b"late data", SYNC);
    let e = t.new_event(event::ALL_ACCESS, false);
    let req = NtRequest::ReadFile {
        file: f,
        notify: nt_abi::IoNotify { event: e, apc_routine: ROUTINE, apc_context: CONTEXT },
        io_status: GuestPtr::new(IOSB),
        buffer: GuestPtr::new(BUF),
        length: 4,
        byte_offset: None,
        key: None,
    };
    let Handled::Block(op) = t.b.dispatch(&CTX, req) else { panic!() };
    // The process exits while the read runs.
    let exit = RawCall::new(Sysno::NtTerminateProcess, &[Handle::CURRENT_PROCESS.0, 3]);
    assert_eq!(t.call(exit), NtStatus::SUCCESS);
    assert!(t.b.requests().is_closed());
    let Unblocked::Io(done) = op.run() else { panic!() };
    struct Never;
    impl CopyOut for Never {
        fn write(&mut self, addr: u64, _: &[u8]) -> Result<(), CopyFault> {
            panic!("a guest write at {addr:#x} after shutdown committed")
        }
    }
    assert_eq!(t.b.complete_io(&CTX, done, &mut Never), None, "the thread parks");
    assert!(!t.signaled(e));
    assert!(t.b.next_user_apc(&CTX).is_none());
    assert!(t.b.requests().is_empty(), "the request still retires");
    // No new request after the commit.
    let again = NtRequest::ReadFile {
        file: f,
        notify: nt_abi::IoNotify::NONE,
        io_status: GuestPtr::new(IOSB),
        buffer: GuestPtr::new(BUF),
        length: 4,
        byte_offset: None,
        key: None,
    };
    assert!(matches!(t.b.dispatch(&CTX, again), Handled::Reply(NtReply::Status(NtStatus::PROCESS_IS_TERMINATING))));
}

/// DirectInput's SetEventNotification (M9 Task 30, D463) keeps the event
/// object of a handle with EVENT_MODIFY_STATE.
#[test]
fn an_event_object_is_found_behind_its_handle() {
    let mut t = T::new("dinput-event-object");
    let ev = t.new_event(event::ALL_ACCESS, false);
    let wait_only = t.new_event(acc::SYNCHRONIZE, false);
    let call = RawCall::new(Sysno::NtCreateMutant, &[OUT, mutant::ALL_ACCESS as u64, 0, 0]);
    assert_eq!(t.call(call), NtStatus::SUCCESS);
    let mutex = Handle(t.m.read_u64(OUT).unwrap());
    let obj = t.b.event_object(ev).unwrap();
    t.b.engine().set_event(&obj).unwrap();
    assert!(t.signaled(ev), "the same object");
    for (h, status) in [
        (Handle(0x7FF0), NtStatus::INVALID_HANDLE),
        (Handle(0), NtStatus::INVALID_HANDLE),
        (mutex, NtStatus::OBJECT_TYPE_MISMATCH),
        (Handle::CURRENT_THREAD, NtStatus::OBJECT_TYPE_MISMATCH),
        (wait_only, NtStatus::ACCESS_DENIED),
    ] {
        assert_eq!(t.b.event_object(h).err(), Some(status), "{h:?}");
    }
}
