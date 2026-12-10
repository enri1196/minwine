//! M9 Task 14 (D278): child process objects through the decoder over mock
//! guest memory. The children are real host processes (`/bin/sh` scripts
//! started through `sys::process::spawn`, the same clone3/exec stub), so
//! waits, reaping, the D94 status record, `SIGKILL` and the resume record are
//! the real ones: exit codes, termination, closing handles, the initial
//! thread's suspend count, `NtOpenProcess`, `NtGetNextProcess`, queries,
//! rights, lengths, stale and wrong-type handles, and the export refusal.

use std::ffi::OsStr;
use std::os::fd::AsFd;
use std::time::{Duration, Instant};

use nt_types::abi::{ClientId, KernelUserTimes, Plain, ProcessBasicInformation, ThreadBasicInformation, UnicodeString};
use nt_types::file::object_class as oc;
use nt_types::sync::process as pr;

use super::*;
use crate::process::{ChildProcess, ChildSpec, RESUME_RECORD, exit_code};

const CID: u64 = BUF + 0x9000;
const INFO: u64 = BUF + 0x9100;
const PREV: u64 = BUF + 0x9200;
const SYNCHRONIZE: u32 = 0x0010_0000;

/// A host child running `script` with the bootstrap socket at 3 and the
/// status pipe at 4, as `minwine-child` gets them.
fn kid(script: &str, pid: u32, suspended: bool) -> ChildSpec {
    let (ours, theirs) = sys::fd::socketpair().unwrap();
    let (r, w) = sys::process::status_pipe().unwrap();
    let argv = [OsStr::new("sh"), OsStr::new("-c"), OsStr::new(script)];
    let env = [(OsStr::new("PATH"), OsStr::new("/usr/bin:/bin"))];
    let plan = sys::process::ExecPlan::new(OsStr::new("/bin/sh"), &argv, env, theirs.as_fd(), w.as_fd()).unwrap();
    let s = sys::process::spawn(&plan).unwrap();
    ChildSpec {
        pid,
        tid: pid + 4,
        host_pid: s.pid,
        pidfd: Arc::new(s.pidfd),
        channel: ours,
        status: r,
        create_time: 1_000,
        suspended,
    }
}

/// Wait for the child to end, then reap it as the runtime's watcher does.
fn reap(c: &ChildProcess) {
    sys::process::wait_exit(c.pidfd.as_fd(), false, true).unwrap();
    assert!(c.reap(2_000));
}

/// A D94 guest record with `status`, as `printf` octal escapes.
fn record(status: u32) -> String {
    let mut b = b"MWST".to_vec();
    b.extend(1u16.to_le_bytes());
    b.extend(16u16.to_le_bytes());
    b.extend(1u32.to_le_bytes());
    b.extend(status.to_le_bytes());
    b.iter().map(|x| format!("\\{x:03o}")).collect()
}

impl T {
    fn insert(&mut self, spec: ChildSpec) -> (Arc<ChildProcess>, Handle, Handle) {
        let all = crate::handles::PROCESS_ALL_ACCESS;
        self.b.insert_child(spec, (all, 0), (crate::handles::THREAD_ALL_ACCESS, 0)).unwrap()
    }

    fn basic(&mut self, h: Handle) -> (NtStatus, ProcessBasicInformation) {
        let size = ProcessBasicInformation::SIZE as u64;
        let st = self.call(RawCall::new(Sysno::NtQueryInformationProcess, &[h.0, 0, INFO, size, 0]));
        (st, self.m.read_pod(GuestPtr::new(INFO)).unwrap())
    }

    fn exit_status(&mut self, h: Handle) -> u32 {
        let (st, b) = self.basic(h);
        assert_eq!(st, NtStatus::SUCCESS);
        b.exit_status
    }

    fn wait0(&mut self, h: Handle) -> NtStatus {
        let timeout = field!(buf(), Buf.slot_a).cast::<i64>();
        self.m.write_pod(timeout, &0).unwrap();
        self.call(RawCall::new(Sysno::NtWaitForSingleObject, &[h.0, 0, timeout.addr()]))
    }

    fn dup_with(&mut self, h: Handle, access: u32) -> Handle {
        let st =
            self.call(RawCall::new(Sysno::NtDuplicateObject, &[u64::MAX, h.0, u64::MAX, OUT, access as u64, 0, 0]));
        assert_eq!(st, NtStatus::SUCCESS);
        Handle(self.m.read_u64(OUT).unwrap())
    }

    fn open_process(&mut self, pid: u64, access: u32) -> (NtStatus, Handle) {
        // No name: Length, ObjectName and Attributes (the root is already 0).
        self.m.write_pod(GuestPtr::new(OA), &ObjectAttributes::new(0, 0)).unwrap();
        self.m.write_pod(GuestPtr::new(CID), &ClientId { unique_process: pid, unique_thread: 0 }).unwrap();
        self.m.write_u64(OUT, 0).unwrap();
        let st = self.call(RawCall::new(Sysno::NtOpenProcess, &[OUT, access as u64, OA, CID]));
        (st, Handle(self.m.read_u64(OUT).unwrap()))
    }

    fn next_process(&mut self, from: Handle, flags: u32) -> (NtStatus, Handle) {
        self.m.write_u64(OUT, 0).unwrap();
        let st =
            self.call(RawCall::new(Sysno::NtGetNextProcess, &[from.0, pr::ALL_ACCESS as u64, 0, flags as u64, OUT]));
        (st, Handle(self.m.read_u64(OUT).unwrap()))
    }

    fn process_id_of(&mut self, h: Handle) -> u64 {
        let (st, b) = self.basic(h);
        assert_eq!(st, NtStatus::SUCCESS);
        b.unique_process_id
    }
}

#[test]
fn exit_codes_follow_d278s_order() {
    use sys::process::Exit;
    let rec = Some((1, 0xC0DE_1234));
    // A TerminateProcess code wins over everything when SIGKILL ended it.
    assert_eq!(exit_code(Some(Exit::Signal(9)), rec, Some(77)), 77);
    // Otherwise the record, whatever the host status.
    assert_eq!(exit_code(Some(Exit::Code(0x34)), rec, None), 0xC0DE_1234);
    assert_eq!(exit_code(Some(Exit::Signal(11)), rec, Some(77)), 0xC0DE_1234);
    // A host panic in the child records kind 3 with STATUS_INTERNAL_ERROR (D280).
    assert_eq!(exit_code(Some(Exit::Signal(6)), Some((3, 0xC000_00E5)), None), 0xC000_00E5);
    // No record: a plain exit's 8 bits, then the signal mapping.
    assert_eq!(exit_code(Some(Exit::Code(3)), None, None), 3);
    assert_eq!(exit_code(Some(Exit::Signal(2)), None, None), NtStatus::CONTROL_C_EXIT.to_raw());
    assert_eq!(exit_code(Some(Exit::Signal(9)), None, None), NtStatus::UNSUCCESSFUL.to_raw());
    assert_eq!(exit_code(None, None, None), NtStatus::UNSUCCESSFUL.to_raw());
}

#[test]
fn a_child_reports_still_active_then_its_full_recorded_code_and_signals_both_handles() {
    let mut t = T::new("p-code");
    let script = format!("printf '{}' >&4; exit 52", record(0x1234_5678));
    let (c, ph, th) = t.insert(kid(&script, 100, false));
    // Not reaped yet: still active, not signalled.
    assert_eq!(t.exit_status(ph), NtStatus::PENDING.to_raw(), "STILL_ACTIVE");
    assert_eq!(t.wait0(ph), NtStatus::TIMEOUT);
    assert_eq!(t.wait0(th), NtStatus::TIMEOUT);
    reap(&c);
    assert_eq!(t.wait0(ph), NtStatus::SUCCESS);
    assert_eq!(t.wait0(th), NtStatus::SUCCESS);
    // The record's 32 bits, not the host's 52.
    assert_eq!(t.exit_status(ph), 0x1234_5678);
    let (_, b) = t.basic(ph);
    assert_eq!(b.unique_process_id, 100);
    assert_eq!(b.inherited_from_unique_process_id, t.b.process_id());
    // ProcessTimes: the creation and exit times given.
    let size = KernelUserTimes::SIZE as u64;
    let st = t.call(RawCall::new(Sysno::NtQueryInformationProcess, &[ph.0, 4, INFO, size, 0]));
    assert_eq!(st, NtStatus::SUCCESS);
    let times = t.m.read_pod(GuestPtr::<KernelUserTimes>::new(INFO)).unwrap();
    assert_eq!((times.create_time, times.exit_time), (1_000, 2_000));
    // The initial thread: its ids and the process's code.
    let st = t.call(RawCall::new(Sysno::NtQueryInformationThread, &[th.0, 0, INFO, 48, 0]));
    assert_eq!(st, NtStatus::SUCCESS);
    let tb = t.m.read_pod(GuestPtr::<ThreadBasicInformation>::new(INFO)).unwrap();
    assert_eq!(tb.exit_status, 0x1234_5678);
    assert_eq!((tb.client_id.unique_process, tb.client_id.unique_thread), (100, 104));
    // Reaped: no zombie is left.
    assert!(sys::process::wait_exit(c.pidfd.as_fd(), true, false).is_err());
}

#[test]
fn a_child_without_a_record_gets_its_host_code() {
    let mut t = T::new("p-host-code");
    let (c, ph, _) = t.insert(kid("exit 201", 108, false));
    reap(&c);
    assert_eq!(t.exit_status(ph), 201);
}

#[test]
fn terminate_needs_the_right_records_its_code_and_refuses_an_ended_child() {
    let mut t = T::new("p-terminate");
    let (c, ph, th) = t.insert(kid("sleep 30", 112, false));
    let weak = t.dup_with(ph, SYNCHRONIZE);
    assert_eq!(t.call(RawCall::new(Sysno::NtTerminateProcess, &[weak.0, 5])), NtStatus::ACCESS_DENIED);
    // A thread handle is not a process.
    assert_eq!(t.call(RawCall::new(Sysno::NtTerminateProcess, &[th.0, 5])), NtStatus::OBJECT_TYPE_MISMATCH);
    assert_eq!(t.call(RawCall::new(Sysno::NtTerminateProcess, &[ph.0, 0xDEAD_0001])), NtStatus::SUCCESS);
    reap(&c);
    assert_eq!(t.exit_status(ph), 0xDEAD_0001, "the code, not SIGKILL's mapping");
    assert_eq!(t.call(RawCall::new(Sysno::NtTerminateProcess, &[ph.0, 5])), NtStatus::PROCESS_IS_TERMINATING);
    // A closed handle is stale.
    assert_eq!(t.call(RawCall::new(Sysno::NtClose, &[ph.0])), NtStatus::SUCCESS);
    assert_eq!(t.call(RawCall::new(Sysno::NtTerminateProcess, &[ph.0, 5])), NtStatus::INVALID_HANDLE);
}

#[test]
fn closing_every_handle_kills_nothing() {
    let mut t = T::new("p-close");
    let spec = kid("sleep 0.3; exit 3", 116, false);
    let pidfd = spec.pidfd.clone();
    let (c, ph, th) = t.insert(spec);
    assert_eq!(t.call(RawCall::new(Sysno::NtClose, &[ph.0])), NtStatus::SUCCESS);
    assert_eq!(t.call(RawCall::new(Sysno::NtClose, &[th.0])), NtStatus::SUCCESS);
    drop(c);
    let started = Instant::now();
    assert_eq!(sys::process::wait_exit(pidfd.as_fd(), false, false).unwrap(), Some(sys::process::Exit::Code(3)));
    assert!(started.elapsed() >= Duration::from_millis(100), "it ran to its own end");
}

#[test]
fn a_suspended_initial_thread_counts_and_gets_one_resume_record() {
    let mut t = T::new("p-suspend");
    let dir = t._dirs.path("resumed");
    let script = format!("head -c 16 <&3 > '{}'", dir.display());
    let (c, ph, th) = t.insert(kid(&script, 120, true));
    let suspend = |t: &mut T, resume: bool| {
        let nr = if resume { Sysno::NtResumeThread } else { Sysno::NtSuspendThread };
        let st = t.call(RawCall::new(nr, &[th.0, PREV]));
        (st, t.m.read_u32(PREV).unwrap())
    };
    assert_eq!(suspend(&mut t, false), (NtStatus::SUCCESS, 1));
    for n in 2..0x7F {
        assert_eq!(suspend(&mut t, false), (NtStatus::SUCCESS, n));
    }
    assert_eq!(suspend(&mut t, false).0, NtStatus::SUSPEND_COUNT_EXCEEDED, "past 0x7F");
    for n in (2..=0x7F).rev() {
        assert_eq!(suspend(&mut t, true), (NtStatus::SUCCESS, n));
    }
    std::thread::sleep(Duration::from_millis(100));
    assert!(std::fs::read(&dir).unwrap_or_default().is_empty(), "nothing before the last resume");
    assert_eq!(suspend(&mut t, true), (NtStatus::SUCCESS, 1));
    reap(&c);
    assert_eq!(std::fs::read(&dir).unwrap(), RESUME_RECORD, "one record, sent once");
    assert_eq!(suspend(&mut t, true), (NtStatus::SUCCESS, 0));
    assert_eq!(suspend(&mut t, false).0, NtStatus::THREAD_IS_TERMINATING);
    // A process handle is not a thread.
    assert_eq!(t.call(RawCall::new(Sysno::NtResumeThread, &[ph.0, PREV])), NtStatus::OBJECT_TYPE_MISMATCH);
}

#[test]
fn a_started_initial_thread_of_another_process_is_not_suspended() {
    let mut t = T::new("p-started");
    let (c, _, th) = t.insert(kid("sleep 30", 124, false));
    assert_eq!(t.call(RawCall::new(Sysno::NtSuspendThread, &[th.0, PREV])), NtStatus::NOT_SUPPORTED);
    assert_eq!(t.call(RawCall::new(Sysno::NtResumeThread, &[th.0, PREV])), NtStatus::SUCCESS);
    assert_eq!(t.m.read_u32(PREV).unwrap(), 0);
    c.terminate(1).unwrap();
    reap(&c);
}

#[test]
fn nt_open_process_finds_itself_and_its_children() {
    let mut t = T::new("p-open");
    let (c, _, _) = t.insert(kid("sleep 30", 128, false));
    let own = t.b.process_id();
    let (st, h) = t.open_process(own, pr::QUERY_LIMITED_INFORMATION | SYNCHRONIZE);
    assert_eq!(st, NtStatus::SUCCESS);
    assert_eq!(t.process_id_of(h), own);
    let (st, h) = t.open_process(128, pr::TERMINATE | pr::QUERY_LIMITED_INFORMATION);
    assert_eq!(st, NtStatus::SUCCESS);
    assert_eq!(t.process_id_of(h), 128);
    // The open handle reaches the same object.
    assert_eq!(t.call(RawCall::new(Sysno::NtTerminateProcess, &[h.0, 9])), NtStatus::SUCCESS);
    reap(&c);
    let (st, _) = t.open_process(0, pr::QUERY_LIMITED_INFORMATION);
    assert_eq!(st, NtStatus::INVALID_PARAMETER, "id 0");
    let (st, _) = t.open_process(0x7777_7770, pr::QUERY_LIMITED_INFORMATION);
    assert_eq!(st, NtStatus::INVALID_PARAMETER, "no such process");
    // A member of the family that is reserved and not up yet (D534).
    let fam = t.b.family().unwrap();
    let other = fam.reserve_member(0x1000).unwrap();
    let (st, _) = t.open_process(0x1000, pr::QUERY_LIMITED_INFORMATION);
    assert_eq!(st, NtStatus::INVALID_PARAMETER);
    fam.abort_member(other);
    // Rights outside the process type.
    let (st, _) = t.open_process(own, 0x0100_0000);
    assert_eq!(st, NtStatus::ACCESS_DENIED);
    // Arguments.
    let args = |_: &T, out: u64, oa_ptr: u64, cid: u64| RawCall::new(Sysno::NtOpenProcess, &[out, 0x1000, oa_ptr, cid]);
    let a = args(&t, OUT, OA, 0);
    assert_eq!(t.call(a), NtStatus::INVALID_PARAMETER_MIX, "no client id");
    let a = args(&t, 0, OA, CID);
    assert_eq!(t.call(a), NtStatus::ACCESS_VIOLATION, "no handle output");
    let a = args(&t, OUT + 4, OA, CID);
    assert_eq!(t.call(a), NtStatus::DATATYPE_MISALIGNMENT);
    let a = args(&t, OUT, 0, CID);
    assert_eq!(t.call(a), NtStatus::INVALID_PARAMETER, "no object attributes");
    let a = args(&t, OUT, OA, RO);
    assert_eq!(t.call(a), NtStatus::ACCESS_VIOLATION, "an unmapped client id");
    t.set_name(0, r"\BaseNamedObjects\x");
    t.m.write_u64(CID, own).unwrap();
    let a = args(&t, OUT, OA, CID);
    assert_eq!(t.call(a), NtStatus::INVALID_PARAMETER_MIX, "a name and an id");
}

#[test]
fn nt_get_next_process_walks_this_process_then_its_children() {
    let mut t = T::new("p-next");
    let (c1, _, th) = t.insert(kid("sleep 30", 132, false));
    let (c2, _, _) = t.insert(kid("sleep 30", 136, false));
    let own = t.b.process_id();
    let (st, h0) = t.next_process(Handle::NULL, 0);
    assert_eq!(st, NtStatus::SUCCESS);
    assert_eq!(t.process_id_of(h0), own);
    let (st, h1) = t.next_process(h0, 0);
    assert_eq!(st, NtStatus::SUCCESS);
    assert_eq!(t.process_id_of(h1), 132);
    let (st, h2) = t.next_process(h1, 0);
    assert_eq!(st, NtStatus::SUCCESS);
    assert_eq!(t.process_id_of(h2), 136);
    assert_eq!(t.next_process(h2, 0).0, NtStatus::NO_MORE_ENTRIES);
    // Backwards.
    let (st, hb) = t.next_process(Handle::NULL, 1);
    assert_eq!(st, NtStatus::SUCCESS);
    assert_eq!(t.process_id_of(hb), 136);
    assert_eq!(t.next_process(Handle::NULL, 2).0, NtStatus::INVALID_PARAMETER, "flags");
    assert_eq!(t.next_process(th, 0).0, NtStatus::OBJECT_TYPE_MISMATCH, "a thread");
    assert_eq!(t.next_process(Handle(0x7FF0), 0).0, NtStatus::INVALID_HANDLE, "stale");
    let st = t.call(RawCall::new(Sysno::NtGetNextProcess, &[0, 0x1000, 0, 0, 0]));
    assert_eq!(st, NtStatus::ACCESS_VIOLATION, "no handle output");
    for c in [c1, c2] {
        c.terminate(1).unwrap();
        reap(&c);
    }
}

#[test]
fn queries_check_rights_lengths_alignment_and_classes() {
    let mut t = T::new("p-query");
    let (c, ph, th) = t.insert(kid("sleep 30", 140, false));
    let weak = t.dup_with(ph, SYNCHRONIZE);
    assert_eq!(t.basic(weak).0, NtStatus::ACCESS_DENIED);
    let q = |h: Handle, class: u64, at: u64, len: u64| {
        RawCall::new(Sysno::NtQueryInformationProcess, &[h.0, class, at, len, 0])
    };
    assert_eq!(t.call(q(ph, 0, INFO, 47)), NtStatus::INFO_LENGTH_MISMATCH);
    assert_eq!(t.call(q(ph, 0, INFO + 2, 48)), NtStatus::DATATYPE_MISALIGNMENT);
    assert_eq!(t.call(q(ph, 4, INFO, 31)), NtStatus::INFO_LENGTH_MISMATCH);
    assert_eq!(t.call(q(ph, 36, INFO, 4)), NtStatus::NOT_SUPPORTED, "the cookie of another process");
    assert_eq!(t.call(q(th, 0, INFO, 48)), NtStatus::OBJECT_TYPE_MISMATCH);
    // The current process's times.
    t.b.set_create_time(4_321);
    assert_eq!(t.call(q(Handle::CURRENT_PROCESS, 4, INFO, 32)), NtStatus::SUCCESS);
    assert_eq!(t.m.read_pod(GuestPtr::<KernelUserTimes>::new(INFO)).unwrap().create_time, 4_321);
    // Object types.
    let ty = |t: &mut T, h: Handle| {
        let st = t.call(RawCall::new(Sysno::NtQueryObject, &[h.0, oc::TYPE as u64, INFO, 0x100, 0]));
        assert_eq!(st, NtStatus::SUCCESS);
        let name = t.m.read_pod(GuestPtr::<UnicodeString>::new(INFO)).unwrap();
        let (len, at) = (name.length as usize, name.buffer.addr());
        let units: Vec<u16> =
            t.m.read_vec(at, len).unwrap().as_chunks::<2>().0.iter().map(|&b| u16::from_le_bytes(b)).collect();
        String::from_utf16(&units).unwrap()
    };
    assert_eq!(ty(&mut t, ph), "Process");
    assert_eq!(ty(&mut t, th), "Thread");
    c.terminate(1).unwrap();
    reap(&c);
}

#[test]
fn an_inheritable_child_handle_refuses_the_export() {
    let mut t = T::new("p-export");
    let (c, ph, _) = t.insert(kid("sleep 30", 144, false));
    t.m.write(INFO, &[1, 0]).unwrap();
    let st = t.call(RawCall::new(Sysno::NtSetInformationObject, &[ph.0, oc::HANDLE_FLAG as u64, INFO, 2]));
    assert_eq!(st, NtStatus::SUCCESS);
    assert_eq!(t.b.export_inheritable(None, 0x2000, &[]).err(), Some(NtStatus::NOT_SUPPORTED));
    c.terminate(1).unwrap();
    reap(&c);
}

/// Another live member of the family, simulated in this process: a second
/// arena mapping that holds its own liveness lock (D272), as another
/// process's would.
fn live_member(t: &mut T, pid: u32) -> crate::family::Family {
    let fam = t.b.family().unwrap();
    let i = fam.reserve_member(pid).unwrap();
    let other = crate::family::Family::attach(fam.fd().try_clone_to_owned().unwrap(), i).unwrap();
    fam.release_reservation(i);
    other
}

#[test]
fn nt_open_process_opens_another_family_member_and_reads_the_code_it_wrote() {
    let mut t = T::new("p-member");
    let other = live_member(&mut t, 0x1000);
    let (st, h) = t.open_process(0x1000, pr::QUERY_LIMITED_INFORMATION | SYNCHRONIZE | pr::TERMINATE);
    assert_eq!(st, NtStatus::SUCCESS);
    assert_eq!(t.process_id_of(h), 0x1000);
    let (_, b) = t.basic(h);
    let parent = b.inherited_from_unique_process_id;
    assert_eq!(parent, t.b.process_id(), "member 0 is its parent");
    assert_eq!(t.exit_status(h), NtStatus::PENDING.to_raw(), "STILL_ACTIVE while it runs");
    assert_eq!(t.wait0(h), NtStatus::TIMEOUT);
    // Not this process's child: it cannot be terminated from here.
    assert_eq!(t.call(RawCall::new(Sysno::NtTerminateProcess, &[h.0, 9])), NtStatus::NOT_SUPPORTED);
    // The runtime is handed the object to watch, once.
    let watched = t.b.take_member_watches();
    assert_eq!(watched.len(), 1);
    assert!(t.b.take_member_watches().is_empty());
    // A second open reaches the same object, and needs no second watch.
    let (st, h2) = t.open_process(0x1000, SYNCHRONIZE);
    assert_eq!(st, NtStatus::SUCCESS);
    assert!(t.b.take_member_watches().is_empty());
    // It ends with a code it wrote; the pidfd firing is simulated by the reap.
    other.record_exit_code(0x1234_5678);
    assert!(watched[0].reap(5_000));
    assert_eq!(t.wait0(h), NtStatus::SUCCESS);
    assert_eq!(t.wait0(h2), NtStatus::SUCCESS);
    assert_eq!(t.exit_status(h), 0x1234_5678);
}

#[test]
fn a_member_that_ends_without_writing_its_code_has_none() {
    let mut t = T::new("p-member-nocode");
    let other = live_member(&mut t, 0x1004);
    let (st, h) = t.open_process(0x1004, pr::QUERY_LIMITED_INFORMATION | SYNCHRONIZE);
    assert_eq!(st, NtStatus::SUCCESS);
    let watched = t.b.take_member_watches();
    drop(other);
    assert!(watched[0].reap(5_000));
    assert_eq!(t.wait0(h), NtStatus::SUCCESS, "its end is still seen");
    assert_eq!(t.basic(h).0, NtStatus::NOT_SUPPORTED, "no code is invented (D534)");
}

#[test]
fn a_member_slot_that_was_reused_gives_no_code() {
    let mut t = T::new("p-member-reused");
    let other = live_member(&mut t, 0x1008);
    let (st, h) = t.open_process(0x1008, pr::QUERY_LIMITED_INFORMATION | SYNCHRONIZE);
    assert_eq!(st, NtStatus::SUCCESS);
    let watched = t.b.take_member_watches();
    other.record_exit_code(7);
    // The member goes and its slot is reaped (its generation moves on)
    // before the holder reads the code.
    drop(other);
    t.b.family().unwrap().sweep();
    assert!(watched[0].reap(5_000));
    assert_eq!(t.basic(h).0, NtStatus::NOT_SUPPORTED);
}

/// D787: the host's Steam client as a query-only process object, named by
/// `ActiveProcess\pid`. A `sleep` stands in for the client.
#[test]
fn the_steam_client_is_a_query_only_process_named_by_the_registry() {
    use crate::registry::HiveRef;
    let mut t = T::new("p-steam");
    let fake = kid("exec sleep 30", 0, false);
    let pid = t.b.publish_steam_client(fake.host_pid).unwrap();
    assert_eq!(t.b.steam_client().map(|s| s.pid), Some(pid));
    let u = |s: &str| s.encode_utf16().collect::<Vec<u16>>();
    let (dword, dll64, volatile) =
        t.b.registry
            .read(HiveRef::Store(::registry::HiveKind::User), |tree| {
                let path = [u("Software"), u("Valve"), u("Steam"), u("ActiveProcess")];
                let refs: Vec<&[u16]> = path.iter().map(Vec::as_slice).collect();
                let k = tree.key(tree.lookup(::registry::ROOT, &refs).unwrap()).unwrap();
                let steam = tree.key(k.parent()).unwrap();
                assert!(!steam.is_volatile(), "Software\\Valve\\Steam stays a persistent key");
                let v = |n: &str| k.value(&u(n)).map(|v| (v.ty, v.data.clone()));
                assert!(k.value(&u("ActiveUser")).is_none(), "no account value");
                (v("pid").unwrap(), v("SteamClientDll64").unwrap(), k.is_volatile())
            })
            .unwrap();
    assert!(volatile);
    assert_eq!(dword, (4, pid.to_le_bytes().to_vec()));
    let want: Vec<u8> = u(r"C:\Program Files (x86)\Steam\steamclient64.dll")
        .into_iter()
        .chain([0])
        .flat_map(u16::to_le_bytes)
        .collect();
    assert_eq!(dll64, (1, want));
    // The 32-bit view's Steam key names the client's folder (D789).
    let install =
        t.b.registry
            .read(HiveRef::Store(::registry::HiveKind::Machine), |tree| {
                let path = [u("SOFTWARE"), u("Wow6432Node"), u("Valve"), u("Steam")];
                let refs: Vec<&[u16]> = path.iter().map(Vec::as_slice).collect();
                let k = tree.key(tree.lookup(::registry::ROOT, &refs).unwrap()).unwrap();
                k.value(&u("InstallPath")).map(|v| (v.ty, v.data.clone())).unwrap()
            })
            .unwrap();
    let want: Vec<u8> = u(r"C:\Program Files (x86)\Steam").into_iter().chain([0]).flat_map(u16::to_le_bytes).collect();
    assert_eq!(install, (1, want));
    // Query rights only.
    let (st, _) = t.open_process(u64::from(pid), pr::QUERY_INFORMATION | pr::TERMINATE);
    assert_eq!(st, NtStatus::ACCESS_DENIED);
    let (st, _) = t.open_process(u64::from(pid), pr::VM_READ);
    assert_eq!(st, NtStatus::ACCESS_DENIED);
    let (st, h) = t.open_process(u64::from(pid), pr::QUERY_INFORMATION);
    assert_eq!(st, NtStatus::SUCCESS);
    assert_eq!(t.exit_status(h), NtStatus::PENDING.to_raw(), "STILL_ACTIVE while the client runs");
    assert_eq!(t.process_id_of(h), u64::from(pid));
    let watched = t.b.take_member_watches();
    assert_eq!(watched.len(), 1, "the runtime watches its pidfd");
    // The client ends: no exit code is invented, and the id names nothing.
    sys::process::pidfd_kill(fake.pidfd.as_fd()).unwrap();
    sys::process::wait_exit(fake.pidfd.as_fd(), false, false).unwrap();
    assert!(watched[0].reap(5_000));
    assert_eq!(t.basic(h).0, NtStatus::NOT_SUPPORTED);
    let (st, _) = t.open_process(u64::from(pid), pr::QUERY_INFORMATION);
    assert_eq!(st, NtStatus::INVALID_PARAMETER);
}
