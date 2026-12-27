//! M9 Task 12 (D267): completion ports through the decoder over mock guest
//! memory: create, open, query, user packets, removal, waits on a port,
//! file association and its rules, the packet a read or write posts (or
//! does not), the notification modes, and the last close.

use std::thread::sleep;
use std::time::Duration;

use nt_types::abi::{FileCompletionInformation, FileIoCompletionInformation, IoCompletionBasicInformation};
use nt_types::file::{OBJ_CASE_INSENSITIVE, completion_modes as modes, info_class as ic};
use nt_types::sync::{OBJ_OPENIF, event, io_completion as ioc};

use super::*;
use crate::pending::{AsyncJob, CancelTicket, CopyFault, CopyOut, Executor};

// Scratch in the 64 KiB data buffer, past what the read/write helpers use.
const P_TIME: u64 = BUF + 0xA000; // a LARGE_INTEGER timeout
const P_KEY: u64 = BUF + 0xA010;
const P_CTX: u64 = BUF + 0xA018;
const P_IOSB: u64 = BUF + 0xA020;
const P_INFO: u64 = BUF + 0xA040; // NtSetInformationFile / query buffers
const P_ENTRIES: u64 = BUF + 0xB000; // FILE_IO_COMPLETION_INFORMATION array
const P_REMOVED: u64 = BUF + 0xA060;
const P_OFF: u64 = BUF + 0xA070;

const LIMITS: Limits = Limits { max_io_len: 0x1_0000, max_info_len: 64 };

const KEY: u64 = 0xFFEE_DDCC_BBAA_9988;
const OVL: u64 = 0x8765_4321_0FED_CBA8;

impl T {
    /// `NtCreateIoCompletion`, unnamed unless `name` is given.
    fn port_create(&mut self, access: u32, name: Option<(&str, u32)>, count: u32) -> (NtStatus, Handle) {
        let oa = match name {
            Some((n, attributes)) => {
                self.set_name(0, n);
                let oa = GuestPtr::<ObjectAttributes>::new(OA);
                self.m.write_pod(field!(oa, ObjectAttributes.attributes), &attributes).unwrap();
                OA
            }
            None => 0,
        };
        self.m.write_u64(OUT, 0).unwrap();
        let s = self.call(RawCall::new(Sysno::NtCreateIoCompletion, &[OUT, access as u64, oa, count as u64]));
        (s, Handle(self.m.read_u64(OUT).unwrap()))
    }

    fn port(&mut self) -> Handle {
        let (s, h) = self.port_create(ioc::ALL_ACCESS, None, 0);
        assert_eq!(s, NtStatus::SUCCESS);
        h
    }

    fn port_post(&mut self, port: Handle, key: u64, ctx: u64, status: NtStatus, info: u64) -> NtStatus {
        self.call(RawCall::new(Sysno::NtSetIoCompletion, &[port.0, key, ctx, status.to_raw() as u64, info]))
    }

    fn port_timeout(&self, t: Option<i64>) -> u64 {
        match t {
            Some(v) => {
                self.m.write_u64(P_TIME, v as u64).unwrap();
                P_TIME
            }
            None => 0,
        }
    }

    /// `NtRemoveIoCompletion` that must not block: the status and the
    /// packet as written.
    fn port_remove(&mut self, port: Handle) -> (NtStatus, u64, u64, (NtStatus, u64)) {
        self.m.write(P_KEY, &[0xEE; 0x30]).unwrap();
        let t = self.port_timeout(Some(0));
        let s = self.call(RawCall::new(Sysno::NtRemoveIoCompletion, &[port.0, P_KEY, P_CTX, P_IOSB, t]));
        let iosb = (NtStatus(self.m.read_u32(P_IOSB).unwrap()), self.m.read_pod(information(P_IOSB)).unwrap());
        (s, self.m.read_u64(P_KEY).unwrap(), self.m.read_u64(P_CTX).unwrap(), iosb)
    }

    /// `NtRemoveIoCompletionEx` that must not block: the status and the
    /// entries as written.
    fn port_remove_many(&mut self, port: Handle, count: u32) -> (NtStatus, Vec<(u64, u64, u64, u64)>) {
        self.m.write_u32(P_REMOVED, 0xEEEE).unwrap();
        let t = self.port_timeout(Some(0));
        let s =
            self.call(RawCall::new(Sysno::NtRemoveIoCompletionEx, &[port.0, P_ENTRIES, count as u64, P_REMOVED, t, 0]));
        let n = self.m.read_u32(P_REMOVED).unwrap() as u64;
        let entries = (0..n.min(64) as usize)
            .map(|i| {
                let e = self.m.read_pod(GuestPtr::<FileIoCompletionInformation>::new(P_ENTRIES).add(i)).unwrap();
                (e.key_context, e.apc_context, e.io_status_block.status, e.io_status_block.information)
            })
            .collect();
        (s, entries)
    }

    fn port_depth(&mut self, port: Handle) -> (NtStatus, u32) {
        self.m.write_u32(P_INFO, 0xEEEE).unwrap();
        let s = self.call(RawCall::new(Sysno::NtQueryIoCompletion, &[port.0, 0, P_INFO, 4, 0]));
        (s, self.m.read_pod(GuestPtr::<IoCompletionBasicInformation>::new(P_INFO)).unwrap().depth as u32)
    }

    fn port_associate(&mut self, file: Handle, port: Handle, key: u64, len: u64) -> NtStatus {
        self.m.write_pod(GuestPtr::new(P_INFO), &FileCompletionInformation { port: port.0, key }).unwrap();
        self.call(RawCall::new(
            Sysno::NtSetInformationFile,
            &[file.0, IOSB, P_INFO, len, ic::FILE_COMPLETION_INFORMATION as u64],
        ))
    }

    fn port_modes(&mut self, file: Handle, m: u32) -> NtStatus {
        self.m.write_u32(P_INFO, m).unwrap();
        self.call(RawCall::new(
            Sysno::NtSetInformationFile,
            &[file.0, IOSB, P_INFO, 4, ic::FILE_IO_COMPLETION_NOTIFICATION_INFORMATION as u64],
        ))
    }

    /// A write of `data` at `offset` with this `ApcRoutine` and `ApcContext`.
    fn port_write(&mut self, file: Handle, event: Handle, routine: u64, ctx: u64, data: &[u8]) -> NtStatus {
        self.m.write(BUF, data).unwrap();
        self.m.write_u64(P_OFF, 0).unwrap();
        self.call(RawCall::new(
            Sysno::NtWriteFile,
            &[file.0, event.0, routine, ctx, IOSB, BUF, data.len() as u64, P_OFF, 0],
        ))
    }

    /// A host file as a file object with these create options.
    fn port_file(&mut self, rel: &str, options: u32) -> Handle {
        std::fs::write(self._dirs.path(rel), b"").unwrap();
        let f = std::fs::OpenOptions::new().read(true).write(true).open(self._dirs.path(rel)).unwrap();
        let access = acc::FILE_GENERIC_READ | acc::FILE_GENERIC_WRITE;
        self.b.insert_host_file(f, rel, options, access).unwrap()
    }

    fn port_event(&mut self) -> Handle {
        self.m.write_u64(OUT, 0).unwrap();
        let c = RawCall::new(Sysno::NtCreateEvent, &[OUT, event::ALL_ACCESS as u64, 0, 0, 0]);
        assert_eq!(self.call(c), NtStatus::SUCCESS);
        Handle(self.m.read_u64(OUT).unwrap())
    }
}

#[test]
fn ports_are_created_named_opened_queried_and_checked() {
    let mut t = T::new("ports-create");
    let p = t.port();
    assert_eq!(t.port_depth(p), (NtStatus::SUCCESS, 0));
    for n in 0..3 {
        assert_eq!(t.port_post(p, KEY + n, OVL, NtStatus::SUCCESS, n), NtStatus::SUCCESS);
    }
    assert_eq!(t.port_depth(p), (NtStatus::SUCCESS, 3));
    // Query: the class and length are checked.
    assert_eq!(t.call(RawCall::new(Sysno::NtQueryIoCompletion, &[p.0, 1, P_INFO, 4, 0])), NtStatus::INVALID_INFO_CLASS);
    assert_eq!(
        t.call(RawCall::new(Sysno::NtQueryIoCompletion, &[p.0, 0, P_INFO, 8, 0])),
        NtStatus::INFO_LENGTH_MISMATCH
    );
    // Named: the namespace of events and sections.
    let name = r"\BaseNamedObjects\minwine-port";
    let (s, named) = t.port_create(ioc::ALL_ACCESS, Some((name, OBJ_CASE_INSENSITIVE)), 1);
    assert_eq!(s, NtStatus::SUCCESS);
    let (s, _) = t.port_create(ioc::ALL_ACCESS, Some((name, OBJ_CASE_INSENSITIVE)), 1);
    assert_eq!(s, NtStatus::OBJECT_NAME_COLLISION);
    let (s, again) = t.port_create(ioc::ALL_ACCESS, Some((name, OBJ_CASE_INSENSITIVE | OBJ_OPENIF)), 1);
    assert_eq!(s, NtStatus::OBJECT_NAME_EXISTS);
    assert_eq!(t.port_post(named, 1, 2, NtStatus::SUCCESS, 3), NtStatus::SUCCESS);
    assert_eq!(t.port_depth(again), (NtStatus::SUCCESS, 1), "the same port");
    t.set_name(0, name);
    t.m.write_u64(OUT, 0).unwrap();
    let open = RawCall::new(Sysno::NtOpenIoCompletion, &[OUT, ioc::QUERY_STATE as u64, OA]);
    assert_eq!(t.call(open), NtStatus::SUCCESS);
    let reader = Handle(t.m.read_u64(OUT).unwrap());
    assert_eq!(t.port_depth(reader), (NtStatus::SUCCESS, 1));
    // Access: a query-only handle cannot post or remove.
    assert_eq!(t.port_post(reader, 0, 0, NtStatus::SUCCESS, 0), NtStatus::ACCESS_DENIED);
    assert_eq!(t.port_remove(reader).0, NtStatus::ACCESS_DENIED);
    // Another type under the name, another type of handle, no handle.
    let e = t.port_event();
    assert_eq!(t.port_post(e, 0, 0, NtStatus::SUCCESS, 0), NtStatus::OBJECT_TYPE_MISMATCH);
    assert_eq!(t.port_depth(e).0, NtStatus::OBJECT_TYPE_MISMATCH);
    assert_eq!(t.port_post(Handle(0x7FF0), 0, 0, NtStatus::SUCCESS, 0), NtStatus::INVALID_HANDLE);
    assert_eq!(t.port_post(Handle::CURRENT_THREAD, 0, 0, NtStatus::SUCCESS, 0), NtStatus::OBJECT_TYPE_MISMATCH);
    t.set_name(0, r"\BaseNamedObjects\minwine-event");
    t.m.write_u64(OUT, 0).unwrap();
    let c = RawCall::new(Sysno::NtCreateEvent, &[OUT, event::ALL_ACCESS as u64, OA, 0, 0]);
    assert_eq!(t.call(c), NtStatus::SUCCESS);
    let open = RawCall::new(Sysno::NtOpenIoCompletion, &[OUT, ioc::ALL_ACCESS as u64, OA]);
    assert_eq!(t.call(open), NtStatus::OBJECT_TYPE_MISMATCH);
    // NtSetIoCompletionEx: an event is no reserve object (D1301).
    let ex = |r: u64| RawCall::new(Sysno::NtSetIoCompletionEx, &[p.0, r, 1, 2, 0, 3]);
    assert_eq!(t.call(ex(0)), NtStatus::SUCCESS);
    assert_eq!(t.call(ex(e.0)), NtStatus::OBJECT_TYPE_MISMATCH);
    // NtQueryObject names the type.
    assert_eq!(t.b.handles().get(p).map(|e| matches!(e.object, Object::IoCompletion(_))), Ok(true));
}

#[test]
fn removals_take_packets_fifo_with_full_width_fields_and_waits_take_none() {
    let mut t = T::new("ports-remove");
    let p = t.port();
    assert_eq!(t.port_remove(p).0, NtStatus::TIMEOUT);
    assert_eq!(t.m.read_u64(P_KEY).unwrap(), 0xEEEE_EEEE_EEEE_EEEE, "nothing written on a timeout");
    for n in 0..5u64 {
        let status = if n == 1 { NtStatus::END_OF_FILE } else { NtStatus::SUCCESS };
        assert_eq!(t.port_post(p, KEY ^ n, OVL ^ n, status, (1 << 40) | n), NtStatus::SUCCESS);
    }
    // A wait on the port observes it and takes nothing (D267 item 2).
    let poll = t.port_timeout(Some(0));
    assert_eq!(t.call(RawCall::new(Sysno::NtWaitForSingleObject, &[p.0, 0, poll])), NtStatus(0));
    assert_eq!(t.port_depth(p), (NtStatus::SUCCESS, 5));
    assert_eq!(t.port_remove(p), (NtStatus::SUCCESS, KEY, OVL, (NtStatus::SUCCESS, 1 << 40)));
    assert_eq!(t.port_remove(p), (NtStatus::SUCCESS, KEY ^ 1, OVL ^ 1, (NtStatus::END_OF_FILE, (1 << 40) | 1)));
    let (s, entries) = t.port_remove_many(p, 2);
    assert_eq!(s, NtStatus::SUCCESS);
    assert_eq!(entries, vec![(KEY ^ 2, OVL ^ 2, 0, (1 << 40) | 2), (KEY ^ 3, OVL ^ 3, 0, (1 << 40) | 3)]);
    let (s, entries) = t.port_remove_many(p, 64);
    assert_eq!((s, entries.len()), (NtStatus::SUCCESS, 1));
    let (s, entries) = t.port_remove_many(p, 64);
    assert_eq!((s, entries), (NtStatus::TIMEOUT, vec![]), "Removed written as 0");
    assert_eq!(t.m.read_u32(P_REMOVED).unwrap(), 0);
    assert_eq!(t.call(RawCall::new(Sysno::NtWaitForSingleObject, &[p.0, 0, poll])), NtStatus::TIMEOUT);
    // Decoding: Count 0, NULL and misaligned outputs.
    let ex = |entries: u64, count: u64, removed: u64| {
        RawCall::new(Sysno::NtRemoveIoCompletionEx, &[p.0, entries, count, removed, P_TIME, 0])
    };
    assert_eq!(t.call(ex(P_ENTRIES, 0, P_REMOVED)), NtStatus::INVALID_PARAMETER);
    assert_eq!(t.call(ex(0, 1, P_REMOVED)), NtStatus::ACCESS_VIOLATION);
    assert_eq!(t.call(ex(P_ENTRIES + 4, 1, P_REMOVED)), NtStatus::DATATYPE_MISALIGNMENT);
    let one = |key: u64| RawCall::new(Sysno::NtRemoveIoCompletion, &[p.0, key, P_CTX, P_IOSB, P_TIME]);
    assert_eq!(t.call(one(0)), NtStatus::ACCESS_VIOLATION);
    assert_eq!(t.call(one(P_KEY + 4)), NtStatus::DATATYPE_MISALIGNMENT);
}

#[test]
fn closing_the_last_port_handle_abandons_a_blocked_removal() {
    let mut t = T::new("ports-close");
    let p = t.port();
    // A duplicate keeps the port open.
    t.m.write_u64(OUT, 0).unwrap();
    let dup = RawCall::new(Sysno::NtDuplicateObject, &[u64::MAX, p.0, u64::MAX, OUT, 0, 0, 2]);
    assert_eq!(t.call(dup), NtStatus::SUCCESS);
    let p2 = Handle(t.m.read_u64(OUT).unwrap());
    let call = RawCall::new(Sysno::NtRemoveIoCompletion, &[p.0, P_KEY, P_CTX, P_IOSB, 0]);
    let req = nt_abi::decode(&call, &t.m, &LIMITS).unwrap();
    let Handled::Block(b) = t.b.dispatch(&CTX, req) else { panic!("a removal blocks") };
    let j = std::thread::spawn(move || b.run());
    sleep(Duration::from_millis(20));
    assert_eq!(t.call(RawCall::new(Sysno::NtClose, &[p.0])), NtStatus::SUCCESS);
    sleep(Duration::from_millis(20));
    assert!(!j.is_finished(), "the duplicate keeps it open");
    assert_eq!(t.call(RawCall::new(Sysno::NtClose, &[p2.0])), NtStatus::SUCCESS);
    let Unblocked::Reply(r) = j.join().unwrap() else { panic!("a reply") };
    assert_eq!(r, NtReply::Status(NtStatus::ABANDONED_WAIT_0));
}

#[test]
fn a_file_object_is_associated_once_with_a_full_width_key() {
    let mut t = T::new("ports-associate");
    let p = t.port();
    let f = t.port_file("work/a.bin", 0);
    assert_eq!(t.port_associate(f, p, KEY, 8), NtStatus::INFO_LENGTH_MISMATCH);
    let e = t.port_event();
    assert_eq!(t.port_associate(f, e, KEY, 16), NtStatus::OBJECT_TYPE_MISMATCH);
    assert_eq!(t.port_associate(f, Handle(0x7FF0), KEY, 16), NtStatus::INVALID_HANDLE);
    let (_, reader) = t.port_create(ioc::QUERY_STATE, None, 0);
    assert_eq!(t.port_associate(f, reader, KEY, 16), NtStatus::ACCESS_DENIED);
    assert_eq!(t.port_associate(STD_OUTPUT, p, KEY, 16), NtStatus::INVALID_DEVICE_REQUEST);
    assert_eq!(t.port_associate(e, p, KEY, 16), NtStatus::OBJECT_TYPE_MISMATCH);
    assert_eq!(t.port_associate(f, p, KEY, 16), NtStatus::SUCCESS);
    assert_eq!(t.port_associate(f, p, KEY, 16), NtStatus::INVALID_PARAMETER, "once");
    let other = t.port();
    assert_eq!(t.port_associate(f, other, 1, 16), NtStatus::INVALID_PARAMETER);
    // Writes with an ApcContext post one packet each, with the file's key.
    assert_eq!(t.port_write(f, Handle::NULL, 0, OVL, b"abcd"), NtStatus::SUCCESS);
    assert_eq!(t.port_remove(p), (NtStatus::SUCCESS, KEY, OVL, (NtStatus::SUCCESS, 4)));
    assert_eq!(t.port_remove(p).0, NtStatus::TIMEOUT, "exactly one");
    // ApcContext 0 (an event with its low bit set, D260): no packet.
    assert_eq!(t.port_write(f, Handle::NULL, 0, 0, b"ef"), NtStatus::SUCCESS);
    assert_eq!(t.port_remove(p).0, NtStatus::TIMEOUT);
    // An APC routine is refused before anything happens (ReadFileEx on an
    // associated handle, observed natively, D269).
    let e = t.port_event();
    t.call(RawCall::new(Sysno::NtSetEvent, &[e.0, 0]));
    assert_eq!(t.port_write(f, e, 0x7000_1000, OVL, b"gh"), NtStatus::INVALID_PARAMETER);
    assert_eq!(t.port_remove(p).0, NtStatus::TIMEOUT);
    assert!(t.b.next_user_apc(&CTX).is_none());
    let poll = t.port_timeout(Some(0));
    assert_eq!(t.call(RawCall::new(Sysno::NtWaitForSingleObject, &[e.0, 0, poll])), NtStatus(0), "not reset");
    assert_eq!(t.port_write(f, Handle::NULL, 0, OVL, b"gh"), NtStatus::SUCCESS);
    assert_eq!(t.port_remove(p).1, KEY);
    // An immediate failure posts nothing: a read of a directory-free file
    // past its end is STATUS_END_OF_FILE (an error).
    t.m.write_u64(P_OFF, 1 << 30).unwrap();
    let read = RawCall::new(Sysno::NtReadFile, &[f.0, 0, 0, OVL, IOSB, BUF, 4, P_OFF, 0]);
    assert_eq!(t.call(read), NtStatus::END_OF_FILE);
    assert_eq!(t.port_remove(p).0, NtStatus::TIMEOUT);
    // A duplicate handle posts to the same port with the same key.
    t.m.write_u64(OUT, 0).unwrap();
    let dup = RawCall::new(Sysno::NtDuplicateObject, &[u64::MAX, f.0, u64::MAX, OUT, 0, 0, 2]);
    assert_eq!(t.call(dup), NtStatus::SUCCESS);
    let g = Handle(t.m.read_u64(OUT).unwrap());
    assert_eq!(t.port_write(g, Handle::NULL, 0, OVL ^ 1, b"ij"), NtStatus::SUCCESS);
    assert_eq!(t.port_remove(p), (NtStatus::SUCCESS, KEY, OVL ^ 1, (NtStatus::SUCCESS, 2)));
    // After the port's last handle closes, the file's packets are dropped.
    assert_eq!(t.call(RawCall::new(Sysno::NtClose, &[p.0])), NtStatus::SUCCESS);
    assert_eq!(t.port_write(f, Handle::NULL, 0, OVL, b"kl"), NtStatus::SUCCESS);
    // Every write was at offset 0: the last one is there.
    assert_eq!(&std::fs::read(t._dirs.path("work/a.bin")).unwrap()[..2], b"kl");
}

#[test]
fn notification_modes_skip_an_immediate_success_packet_and_the_file_event() {
    let mut t = T::new("ports-modes");
    let p = t.port();
    let f = t.port_file("work/a.bin", 0);
    let sync = t.port_file("work/b.bin", opt::FILE_SYNCHRONOUS_IO_NONALERT);
    assert_eq!(t.port_associate(f, p, 1, 16), NtStatus::SUCCESS);
    // A synchronous file object takes no port (observed natively, D269).
    assert_eq!(t.port_associate(sync, p, 2, 16), NtStatus::INVALID_PARAMETER);
    assert_eq!(t.port_modes(f, 8), NtStatus::INVALID_PARAMETER);
    assert_eq!(t.port_modes(f, modes::SKIP_COMPLETION_PORT_ON_SUCCESS), NtStatus::SUCCESS);
    assert_eq!(t.port_modes(f, modes::SKIP_SET_EVENT_ON_HANDLE), NtStatus::SUCCESS);
    assert_eq!(t.port_modes(f, 0), NtStatus::SUCCESS, "nothing is cleared");
    let q = RawCall::new(
        Sysno::NtQueryInformationFile,
        &[f.0, IOSB, P_INFO, 4, ic::FILE_IO_COMPLETION_NOTIFICATION_INFORMATION as u64],
    );
    assert_eq!(t.call(q), NtStatus::SUCCESS);
    assert_eq!(t.m.read_u32(P_INFO).unwrap(), 3);
    // The asynchronous file completes at once here (no executor): its
    // success posts nothing; its own event is not set, an explicit one is.
    let e = t.port_event();
    assert_eq!(t.port_write(f, e, 0, OVL, b"ab"), NtStatus::SUCCESS);
    assert_eq!(t.port_remove(p).0, NtStatus::TIMEOUT);
    let poll = t.port_timeout(Some(0));
    assert_eq!(t.call(RawCall::new(Sysno::NtWaitForSingleObject, &[e.0, 0, poll])), NtStatus(0));
    assert_eq!(t.call(RawCall::new(Sysno::NtWaitForSingleObject, &[f.0, 0, poll])), NtStatus::TIMEOUT);
    // A synchronous file object still takes the modes; it has no port.
    assert_eq!(t.port_modes(sync, modes::SKIP_COMPLETION_PORT_ON_SUCCESS), NtStatus::SUCCESS);
    assert_eq!(t.port_write(sync, Handle::NULL, 0, OVL, b"cd"), NtStatus::SUCCESS);
    assert_eq!(t.port_remove(p).0, NtStatus::TIMEOUT);
}

/// An executor that holds its jobs: the test completes them.
#[derive(Debug, Default)]
struct Held(std::sync::Mutex<Vec<AsyncJob>>);

impl Executor for Held {
    fn ready(&self) -> Result<(), NtStatus> {
        Ok(())
    }
    fn submit(&self, job: AsyncJob) -> Result<(), (AsyncJob, NtStatus)> {
        self.0.lock().unwrap().push(job);
        Ok(())
    }
    fn cancel(&self, _: CancelTicket) -> bool {
        false
    }
}

struct Guest<'a>(&'a VecMemory);
impl CopyOut for Guest<'_> {
    fn write(&mut self, addr: u64, data: &[u8]) -> Result<(), CopyFault> {
        GuestMemory::write(self.0, addr, data).map_err(|_| CopyFault)
    }
}

#[test]
fn a_pended_request_posts_after_its_iosb_even_with_skip_on_success() {
    let mut t = T::new("ports-pended");
    let held = Arc::new(Held::default());
    t.b.set_executor(held.clone());
    let p = t.port();
    let f = t.port_file("work/a.bin", 0);
    assert_eq!(t.port_associate(f, p, KEY, 16), NtStatus::SUCCESS);
    assert_eq!(t.port_modes(f, modes::SKIP_COMPLETION_PORT_ON_SUCCESS), NtStatus::SUCCESS);
    let mut ids = Vec::new();
    for n in 0..3u64 {
        t.m.write_u64(P_OFF, n * 4).unwrap();
        let read = RawCall::new(Sysno::NtReadFile, &[f.0, 0, 0, OVL + n, IOSB, BUF + 16 * n, 4, P_OFF, 0]);
        assert_eq!(t.call(read), NtStatus::PENDING);
        assert_eq!(t.port_remove(p).0, NtStatus::TIMEOUT, "nothing before the completion");
        ids.push(held.0.lock().unwrap().remove(0));
    }
    // Complete out of order: the packets follow the completions.
    for (n, job) in ids.into_iter().enumerate().rev() {
        let c = pending::Completion { id: job.job.id, result: Ok((NtStatus::SUCCESS, 4)), staging: b"wxyz".to_vec() };
        let r = t.b.complete_request(c, &mut Guest(&t.m)).unwrap();
        assert_eq!(r.port, Some(Ok(())));
        assert_eq!(t.m.read_vec(BUF + 16 * n as u64, 4).unwrap(), b"wxyz");
    }
    for n in [2u64, 1, 0] {
        assert_eq!(t.port_remove(p), (NtStatus::SUCCESS, KEY, OVL + n, (NtStatus::SUCCESS, 4)));
    }
    assert_eq!(t.port_remove(p).0, NtStatus::TIMEOUT);
}

/// D392: an asynchronous read whose bytes the page cache holds completes
/// before its call returns (`STATUS_SUCCESS`, an immediate request): its
/// data, its IO_STATUS_BLOCK, its event and its packet, with no job for the
/// executor. A read the cache cannot answer (here: at the end of the file)
/// still pends on the executor.
#[test]
fn a_cached_asynchronous_read_completes_before_its_call_returns() {
    let mut t = T::new("ports-cached-read");
    let held = Arc::new(Held::default());
    t.b.set_executor(held.clone());
    let p = t.port();
    let f = t.port_file("work/a.bin", 0);
    std::fs::write(t._dirs.path("work/a.bin"), b"0123456789").unwrap();
    assert_eq!(t.port_associate(f, p, KEY, 16), NtStatus::SUCCESS);
    let e = t.port_event();
    let read = |t: &mut T, event: Handle, offset: u64, len: u64| {
        t.m.write(IOSB, &[0xEE; 16]).unwrap();
        t.m.write_u64(P_OFF, offset).unwrap();
        t.call(RawCall::new(Sysno::NtReadFile, &[f.0, event.0, 0, OVL, IOSB, BUF, len, P_OFF, 0]))
    };
    // A filesystem that cannot read without waiting (tmpfs: EOPNOTSUPP,
    // where the temporary directory often is) gives every read to the
    // executor, as before D392.
    let host = std::fs::File::open(t._dirs.path("work/a.bin")).unwrap();
    let nowait = sys::fs::pread_nowait(std::os::fd::AsFd::as_fd(&host), &mut [0u8; 1], 0);
    if nowait.is_err_and(|e| e.kind() == std::io::ErrorKind::Unsupported) {
        assert_eq!(read(&mut t, e, 2, 4), NtStatus::PENDING);
        let job = held.0.lock().unwrap().remove(0);
        assert_eq!(job.job.operation, pending::Operation::Read { offset: Some(2), length: 4 });
        return;
    }
    // Cached: done now, with the packet a pended read would post.
    assert_eq!(read(&mut t, e, 2, 4), NtStatus::SUCCESS);
    assert_eq!(t.m.read_vec(BUF, 4).unwrap(), b"2345");
    assert_eq!(
        (NtStatus(t.m.read_u32(IOSB).unwrap()), t.m.read_pod(information(IOSB)).unwrap()),
        (NtStatus::SUCCESS, 4)
    );
    let poll = t.port_timeout(Some(0));
    assert_eq!(t.call(RawCall::new(Sysno::NtWaitForSingleObject, &[e.0, 0, poll])), NtStatus(0), "its event is set");
    assert_eq!(t.port_remove(p), (NtStatus::SUCCESS, KEY, OVL, (NtStatus::SUCCESS, 4)));
    assert!(held.0.lock().unwrap().is_empty(), "the executor never saw it");
    assert!(t.b.requests().is_empty(), "retired");
    // Across the end of the file: the bytes there are, at once.
    assert_eq!(read(&mut t, Handle::NULL, 6, 8), NtStatus::SUCCESS);
    assert_eq!(t.m.read_vec(BUF, 4).unwrap(), b"6789");
    assert_eq!(t.port_remove(p), (NtStatus::SUCCESS, KEY, OVL, (NtStatus::SUCCESS, 4)));
    // At the end of the file: nothing for the try; it pends as before.
    assert_eq!(read(&mut t, Handle::NULL, 10, 4), NtStatus::PENDING);
    assert_eq!(t.m.read_vec(IOSB, 16).unwrap(), vec![0xEE; 16], "the IOSB is not written at STATUS_PENDING");
    let job = held.0.lock().unwrap().remove(0);
    assert_eq!(job.job.operation, pending::Operation::Read { offset: Some(10), length: 4 });
    assert_eq!(t.port_remove(p).0, NtStatus::TIMEOUT, "nothing before the completion");
    let c = pending::Completion { id: job.job.id, result: Err(NtStatus::END_OF_FILE), staging: Vec::new() };
    t.b.complete_request(c, &mut Guest(&t.m)).unwrap();
    assert_eq!(t.port_remove(p), (NtStatus::SUCCESS, KEY, OVL, (NtStatus::END_OF_FILE, 0)));
    // FILE_SKIP_COMPLETION_PORT_ON_SUCCESS: an immediate success posts
    // nothing, as for any immediate request (D267).
    assert_eq!(t.port_modes(f, modes::SKIP_COMPLETION_PORT_ON_SUCCESS), NtStatus::SUCCESS);
    assert_eq!(read(&mut t, Handle::NULL, 0, 3), NtStatus::SUCCESS);
    assert_eq!(t.m.read_vec(BUF, 3).unwrap(), b"012");
    assert_eq!(t.port_remove(p).0, NtStatus::TIMEOUT);
    assert!(t.b.requests().is_empty());
}
