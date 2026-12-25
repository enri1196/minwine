//! Reserve objects, sections made larger, the session and activity references
//! (D1301).

use super::super::m9_process::{kid, reap};
use super::*;
use crate::threads::UserApc;
use nt_types::section as s;

const APC: u64 = 0;
const PACKET: u64 = 1;
const PORT: u64 = 0x001F_0003;
const APC_OF_ONE: UserApc = UserApc { routine: 0x1000, context: 1, argument1: 2, argument2: 3 };

impl T {
    fn reserve(&mut self, kind: u64) -> u64 {
        self.new_handle(Sysno::NtAllocateReserveObject, &[OUT, 0, kind])
    }

    fn a_port(&mut self) -> u64 {
        self.new_handle(Sysno::NtCreateIoCompletion, &[OUT, PORT, 0, 0])
    }

    fn post_with(&mut self, port: u64, reserve: u64, key: u64) -> NtStatus {
        self.nt(Sysno::NtSetIoCompletionEx, &[port, reserve, key, 2, 0, 3])
    }

    /// The key of the oldest packet of `port`.
    fn take_packet(&mut self, port: u64) -> u64 {
        self.m.write_u64(LEN, 0).unwrap();
        let s = self.nt(Sysno::NtRemoveIoCompletion, &[port, INFO, INFO + 8, IOSB, LEN]);
        assert_eq!(s, NtStatus::SUCCESS);
        self.m.read_u64(INFO).unwrap()
    }

    /// `NtExtendSection` to `size`: the status and the size it gave.
    fn extend(&mut self, h: u64, size: i64) -> (NtStatus, i64) {
        self.poke(LEN, &size.to_le_bytes());
        let s = self.nt(Sysno::NtExtendSection, &[h, LEN]);
        (s, self.m.read_u64(LEN).unwrap() as i64)
    }

    fn open_session(&mut self, name: &str, access: u64) -> (NtStatus, u64) {
        self.m.write_u64(OUT, 0).unwrap();
        let oa = self.oa_under(0, name, 0);
        let s = self.nt(Sysno::NtOpenSession, &[OUT, access, oa]);
        (s, self.m.read_u64(OUT).unwrap())
    }
}

#[test]
fn a_reserve_backs_one_packet_at_a_time() {
    let mut t = T::new("p05-reserve");
    let (r, p) = (t.reserve(PACKET), t.a_port());
    assert_eq!(t.post_with(p, r, 7), NtStatus::SUCCESS);
    assert_eq!(t.post_with(p, r, 8), NtStatus::INVALID_PARAMETER_2);
    // Another packet before it does not free it, its own does.
    let q = t.a_port();
    assert_eq!(t.nt(Sysno::NtSetIoCompletion, &[q, 1, 0, 0, 0]), NtStatus::SUCCESS);
    assert_eq!(t.post_with(q, r, 8), NtStatus::INVALID_PARAMETER_2);
    assert_eq!(t.take_packet(p), 7);
    assert_eq!(t.post_with(q, r, 8), NtStatus::SUCCESS);
    assert_eq!(t.take_packet(q), 1);
    assert_eq!(t.post_with(p, r, 9), NtStatus::INVALID_PARAMETER_2);
    assert_eq!(t.take_packet(q), 8);
    assert_eq!(t.post_with(p, r, 9), NtStatus::SUCCESS);
    // The packets of a closed port are gone.
    t.nt(Sysno::NtClose, &[p]);
    assert_eq!(t.post_with(q, r, 10), NtStatus::SUCCESS);
    // The packet outlives the reserve's handle.
    t.nt(Sysno::NtClose, &[r]);
    assert_eq!(t.take_packet(q), 10);
}

#[test]
fn a_reserve_backs_one_apc_at_a_time() {
    let mut t = T::new("p05-reserve-apc");
    let r = t.reserve(APC);
    let me = Handle(MY_THREAD);
    let source = t.b.check_apc_reserve(&CTX, me, r).unwrap().unwrap();
    let again = t.reserve(APC);
    assert_ne!(t.b.check_apc_reserve(&CTX, me, again), Ok(Some(source)));
    assert_eq!(t.b.queue_reserved_apc(&CTX, me, source, APC_OF_ONE), Ok(()));
    assert_eq!(t.b.queue_reserved_apc(&CTX, me, source, APC_OF_ONE), Err(NtStatus::INVALID_PARAMETER_2));
    assert_eq!(t.b.queue_user_apc(&CTX, me, APC_OF_ONE), Ok(()));
    assert_eq!(crate::threads::next_apc(&mut t.b, &CTX), Some(APC_OF_ONE));
    assert_eq!(t.b.queue_reserved_apc(&CTX, me, source, APC_OF_ONE), Ok(()));
}

#[test]
fn reserve_malicious_arguments() {
    let mut t = T::new("p05-reserve-bad");
    let nr = Sysno::NtAllocateReserveObject;
    for (out, oa, kind, want) in [
        (0, 0, APC, NtStatus::ACCESS_VIOLATION),
        (OUT + 4, 0, APC, NtStatus::DATATYPE_MISALIGNMENT),
        (OUT, UNMAPPED, APC, NtStatus::ACCESS_VIOLATION),
        (OUT, 0, 2, NtStatus::INVALID_PARAMETER),
        (UNMAPPED, 0, APC, NtStatus::ACCESS_VIOLATION),
    ] {
        assert_eq!(t.nt(nr, &[out, oa, kind]), want);
    }
    // A reserve has no name.
    for name in [r"\BaseNamedObjects\r", "r"] {
        let oa = t.oa_under(0, name, 0);
        assert_eq!(t.nt(nr, &[OUT, oa, PACKET]), NtStatus::OBJECT_NAME_INVALID);
    }
    let oa = t.oa_under(0, "", 0x8000_0000);
    assert_eq!(t.nt(nr, &[OUT, oa, PACKET]), NtStatus::INVALID_PARAMETER);
    let oa = t.oa_under(0, "", 2);
    t.new_handle(nr, &[OUT, oa, PACKET]);
    // Not one, the other kind, and one without the right.
    let (a, r, p, e) = (t.reserve(APC), t.reserve(PACKET), t.a_port(), t.an_event());
    let weak = t.dup_with(Handle(r), 1).0;
    for (h, want) in [
        (a, NtStatus::OBJECT_TYPE_MISMATCH),
        (e, NtStatus::OBJECT_TYPE_MISMATCH),
        (ME, NtStatus::OBJECT_TYPE_MISMATCH),
        (STALE, NtStatus::INVALID_HANDLE),
        (weak, NtStatus::ACCESS_DENIED),
    ] {
        assert_eq!(t.post_with(p, h, 1), want, "{h:x}");
        let want = if h == a {
            Ok(())
        } else if h == weak {
            Err(NtStatus::ACCESS_DENIED)
        } else {
            Err(want)
        };
        assert_eq!(t.b.check_apc_reserve(&CTX, Handle(MY_THREAD), h).map(|_| ()), want, "{h:x}");
    }
    assert_eq!(t.b.check_apc_reserve(&CTX, Handle(MY_THREAD), r), Err(NtStatus::OBJECT_TYPE_MISMATCH));
}

#[test]
fn a_section_of_a_file_grows() {
    let mut t = T::new("p05-extend");
    std::fs::write(t._dirs.path("work/f"), [1; 0x1800]).unwrap();
    let f = t.open(r"\??\C:\work\f", RW);
    let all = u64::from(s::ALL_ACCESS);
    let section = |t: &mut T, file: u64, protect: u64, size: i64| {
        let at = t.poke(RESULT, &size.to_le_bytes());
        t.new_handle(Sysno::NtCreateSection, &[OUT, all, 0, at, protect, 0x0800_0000, file])
    };
    let rw = section(&mut t, f.0, 4, 0x1000);
    assert_eq!(t.extend(rw, 0x1000), (NtStatus::SUCCESS, 0x1000));
    assert_eq!(t.extend(rw, 1), (NtStatus::SUCCESS, 0x1000));
    assert_eq!(t.extend(rw, -1), (NtStatus::SUCCESS, 0x1000));
    // Inside the file, then past its end.
    let len = |t: &T| std::fs::metadata(t._dirs.path("work/f")).unwrap().len();
    assert_eq!((t.extend(rw, 0x1400), len(&t)), ((NtStatus::SUCCESS, 0x1400), 0x1800));
    assert_eq!((t.extend(rw, 0x5000), len(&t)), ((NtStatus::SUCCESS, 0x5000), 0x5000));
    assert_eq!(t.nt(Sysno::NtQuerySection, &[rw, 0, INFO, 24, 0]), NtStatus::SUCCESS);
    let basic = t.m.read_pod(GuestPtr::<nt_types::abi::SectionBasicInformation>::new(INFO)).unwrap();
    assert_eq!(basic.maximum_size, 0x5000);
    // More than the disk has: nothing changes.
    for huge in [i64::MAX, 1 << 62, 1 << 60] {
        assert_eq!((t.extend(rw, huge).0, len(&t)), (NtStatus::DISK_FULL, 0x5000), "{huge:x}");
    }
    assert_eq!(t.extend(rw, 1), (NtStatus::SUCCESS, 0x5000));
    // One that does not write to the file grows inside it only.
    let ro = section(&mut t, f.0, 2, 0x1000);
    assert_eq!(t.extend(ro, 0x4000), (NtStatus::SUCCESS, 0x4000));
    assert_eq!((t.extend(ro, 0x6000).0, len(&t)), (NtStatus::SECTION_NOT_EXTENDED, 0x5000));
    // Memory does not grow.
    let pagefile = section(&mut t, 0, 4, 0x1000);
    assert_eq!(t.extend(pagefile, 0x2000).0, NtStatus::SECTION_NOT_EXTENDED);
    // Bad handles and pointers.
    let weak = t.dup_with(Handle(rw), s::QUERY).0;
    let e = t.an_event();
    for (h, want) in [
        (weak, NtStatus::ACCESS_DENIED),
        (e, NtStatus::OBJECT_TYPE_MISMATCH),
        (ME, NtStatus::OBJECT_TYPE_MISMATCH),
        (STALE, NtStatus::INVALID_HANDLE),
        (0, NtStatus::INVALID_HANDLE),
    ] {
        assert_eq!(t.extend(h, 0x6000).0, want, "{h:x}");
    }
    for (at, want) in [
        (0, NtStatus::ACCESS_VIOLATION),
        (LEN + 2, NtStatus::DATATYPE_MISALIGNMENT),
        (UNMAPPED, NtStatus::ACCESS_VIOLATION),
        (BUF + 0xFFFC, NtStatus::ACCESS_VIOLATION),
    ] {
        assert_eq!(t.nt(Sysno::NtExtendSection, &[rw, at]), want, "{at:x}");
    }
}

#[test]
fn the_session_is_looked_at_only() {
    let mut t = T::new("p05-session");
    let name = r"\KernelObjects\Session1";
    let (status, h) = t.open_session(name, 1);
    assert_eq!(status, NtStatus::SUCCESS);
    assert_eq!(t.open_session(&name.to_lowercase(), 0x0200_0000).0, NtStatus::SUCCESS);
    for (name, access, want) in [
        (name, 2, NtStatus::ACCESS_DENIED),
        (name, 0x1000_0000, NtStatus::ACCESS_DENIED),
        (r"\KernelObjects\Session2", 1, NtStatus::OBJECT_NAME_NOT_FOUND),
        (r"\KernelObjects\Ünï", 1, NtStatus::OBJECT_NAME_NOT_FOUND),
        (r"\KernelÖbjects\Session1", 1, NtStatus::OBJECT_PATH_NOT_FOUND),
        (r"\BaseNamedObjects\Session1", 1, NtStatus::OBJECT_NAME_NOT_FOUND),
        (r"\BaseNamedObjects", 1, NtStatus::OBJECT_TYPE_MISMATCH),
        ("Session1", 1, NtStatus::OBJECT_PATH_SYNTAX_BAD),
        ("", 1, NtStatus::OBJECT_PATH_SYNTAX_BAD),
    ] {
        assert_eq!(t.open_session(name, access).0, want, "{name}");
    }
    let nr = Sysno::NtOpenSession;
    assert_eq!(t.nt(nr, &[0, 1, OA]), NtStatus::ACCESS_VIOLATION);
    assert_eq!(t.nt(nr, &[OUT, 1, UNMAPPED]), NtStatus::ACCESS_VIOLATION);
    let e = t.an_event();
    for (h, payload, want) in [
        (h, 0, NtStatus::ACCESS_DENIED),
        (h, 0x100, NtStatus::ACCESS_DENIED),
        (STALE, 0x101, NtStatus::INVALID_PARAMETER),
        (STALE, 0, NtStatus::INVALID_HANDLE),
        (e, 0, NtStatus::OBJECT_TYPE_MISMATCH),
        (ME, 0, NtStatus::OBJECT_TYPE_MISMATCH),
    ] {
        assert_eq!(t.nt(Sysno::NtNotifyChangeSession, &[h, 1, 0, 3, 3, 4, 0, payload]), want, "{h:x}");
    }
}

#[test]
fn an_activity_reference_needs_its_process() {
    let mut t = T::new("p05-activity");
    let nr = Sysno::NtAcquireProcessActivityReference;
    t.new_handle(nr, &[OUT, ME, 0]);
    let (c, ph, th) = t.insert(kid("exit 0", 132, true));
    let h = t.new_handle(nr, &[OUT, ph.0, 0]);
    assert_eq!(t.nt(Sysno::NtClose, &[h]), NtStatus::SUCCESS);
    let weak = t.dup_with(ph, 0x1000);
    for (h, kind, want) in [
        (ME, 1, NtStatus::INVALID_PARAMETER),
        (weak.0, 0, NtStatus::ACCESS_DENIED),
        (th.0, 0, NtStatus::OBJECT_TYPE_MISMATCH),
        (MY_THREAD, 0, NtStatus::OBJECT_TYPE_MISMATCH),
        (STALE, 0, NtStatus::INVALID_HANDLE),
    ] {
        assert_eq!(t.nt(nr, &[OUT, h, kind]), want, "{h:x}");
    }
    assert_eq!(t.nt(nr, &[0, ME, 0]), NtStatus::ACCESS_VIOLATION);
    c.terminate(1).unwrap();
    reap(&c);
}
