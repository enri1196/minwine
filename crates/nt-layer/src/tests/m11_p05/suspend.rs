//! Processes suspended and resumed, and state change objects (D1301), on
//! children whose first thread has not started.

use super::super::m9_process::{kid, reap};
use super::*;

const ALL: u64 = 0x001F_0001;
const SUSPEND: u64 = 0;
const RESUME: u64 = 1;

impl T {
    /// How often the thread `h` was suspended, by suspending it once more and
    /// undoing that.
    fn suspensions(&mut self, h: Handle) -> u32 {
        assert_eq!(self.nt(Sysno::NtSuspendThread, &[h.0, RESULT]), NtStatus::SUCCESS);
        assert_eq!(self.nt(Sysno::NtResumeThread, &[h.0, 0]), NtStatus::SUCCESS);
        self.word(RESULT)
    }
}

#[test]
fn a_process_is_suspended_with_its_first_thread() {
    let mut t = T::new("p05-suspend");
    let (c, ph, th) = t.insert(kid("sleep 30", 130, true));
    assert_eq!(t.nt(Sysno::NtSuspendProcess, &[ph.0]), NtStatus::SUCCESS);
    assert_eq!(t.suspensions(th), 2);
    assert_eq!(t.nt(Sysno::NtResumeProcess, &[ph.0]), NtStatus::SUCCESS);
    assert_eq!(t.suspensions(th), 1);
    let weak = t.dup_with(ph, 0x1000);
    let e = t.an_event();
    for nr in [Sysno::NtSuspendProcess, Sysno::NtResumeProcess] {
        for (h, want) in [
            (weak.0, NtStatus::ACCESS_DENIED),
            (th.0, NtStatus::OBJECT_TYPE_MISMATCH),
            (e, NtStatus::OBJECT_TYPE_MISMATCH),
            (STALE, NtStatus::INVALID_HANDLE),
            (0, NtStatus::INVALID_HANDLE),
            (MY_THREAD, NtStatus::OBJECT_TYPE_MISMATCH),
        ] {
            assert_eq!(t.nt(nr, &[h]), want, "{nr:?} {h:x}");
        }
    }
    c.terminate(1).unwrap();
    reap(&c);
    assert_eq!(t.nt(Sysno::NtSuspendProcess, &[ph.0]), NtStatus::THREAD_IS_TERMINATING);
}

#[test]
fn a_running_process_of_the_family_is_not_suspended() {
    let mut t = T::new("p05-running");
    let (c, ph, _) = t.insert(kid("sleep 30", 131, false));
    assert_eq!(t.nt(Sysno::NtSuspendProcess, &[ph.0]), NtStatus::NOT_SUPPORTED);
    let s = t.new_handle(Sysno::NtCreateProcessStateChange, &[OUT, ALL, 0, ph.0, 0]);
    assert_eq!(t.nt(Sysno::NtChangeProcessState, &[s, ph.0, SUSPEND, 0, 0, 0]), NtStatus::NOT_SUPPORTED);
    // Nothing was suspended with it.
    assert_eq!(t.nt(Sysno::NtChangeProcessState, &[s, ph.0, RESUME, 0, 0, 0]), NtStatus::INVALID_PARAMETER);
    c.terminate(1).unwrap();
    reap(&c);
}

/// A process it holds is not in the thread's count, and starts when nothing
/// holds it any more (native run 52106714478, D1417).
#[test]
fn a_state_change_object_takes_its_suspensions_back() {
    let mut t = T::new("p05-state");
    let started = t._dirs.path("started");
    let script = format!("head -c 16 <&3 > '{}'", started.display());
    let (c, ph, th) = t.insert(kid(&script, 132, true));
    let (create, change) = (Sysno::NtCreateProcessStateChange, Sysno::NtChangeProcessState);
    let s = t.new_handle(create, &[OUT, ALL, 0, ph.0, 0]);
    let twin = t.dup_with(Handle(s), 0x0010_0000);
    for _ in 0..2 {
        assert_eq!(t.nt(change, &[s, ph.0, SUSPEND, 0, 0, 0]), NtStatus::SUCCESS);
        assert_eq!(t.suspensions(th), 1);
    }
    assert_eq!(t.nt(change, &[s, ph.0, RESUME, 0, 0, 0]), NtStatus::SUCCESS);
    assert_eq!(t.nt(change, &[s, ph.0, 2, 0, 0, 0]), NtStatus::INVALID_INFO_CLASS);
    assert_eq!(t.nt(change, &[twin.0, ph.0, RESUME, 0, 0, 0]), NtStatus::ACCESS_DENIED);
    // The thread is resumed, the process still held.
    assert_eq!(t.nt(Sysno::NtResumeThread, &[th.0, 0]), NtStatus::SUCCESS);
    assert_eq!(t.nt(Sysno::NtClose, &[s]), NtStatus::SUCCESS);
    std::thread::sleep(std::time::Duration::from_millis(100));
    assert!(std::fs::read(&started).unwrap_or_default().is_empty(), "another handle holds it");
    assert_eq!(t.nt(Sysno::NtClose, &[twin.0]), NtStatus::SUCCESS);
    reap(&c);
    assert_eq!(std::fs::read(&started).unwrap().len(), 16, "it started");
}

#[test]
fn a_thread_s_state_change_object_is_of_its_own_kind() {
    let mut t = T::new("p05-state-thread");
    let (c, ph, th) = t.insert(kid("sleep 30", 136, true));
    let change = Sysno::NtChangeProcessState;
    let s = t.new_handle(Sysno::NtCreateThreadStateChange, &[OUT, ALL, 0, th.0, 0]);
    assert_eq!(t.nt(change, &[s, ph.0, SUSPEND, 0, 0, 0]), NtStatus::OBJECT_TYPE_MISMATCH);
    let change = Sysno::NtChangeThreadState;
    assert_eq!(t.nt(change, &[s, th.0, SUSPEND, 0, 0, 0]), NtStatus::SUCCESS);
    assert_eq!(t.suspensions(th), 2);
    let e = t.an_event();
    for (a, want) in [
        ([s, th.0, 2, 0, 0, 0], NtStatus::SUCCESS),
        ([s, th.0, RESUME, INFO, 0, 0], NtStatus::INVALID_PARAMETER),
        ([s, th.0, RESUME, 0, 4, 0], NtStatus::INVALID_PARAMETER),
        ([s, th.0, RESUME, 0, 0, 1], NtStatus::INVALID_PARAMETER),
        ([s, MY_THREAD, RESUME, 0, 0, 0], NtStatus::INVALID_PARAMETER),
        ([s, ph.0, RESUME, 0, 0, 0], NtStatus::OBJECT_TYPE_MISMATCH),
        ([s, STALE, RESUME, 0, 0, 0], NtStatus::INVALID_HANDLE),
        ([e, th.0, RESUME, 0, 0, 0], NtStatus::OBJECT_TYPE_MISMATCH),
        ([STALE, th.0, RESUME, 0, 0, 0], NtStatus::INVALID_HANDLE),
        ([0, th.0, RESUME, 0, 0, 0], NtStatus::INVALID_HANDLE),
    ] {
        assert_eq!(t.nt(change, &a), want, "{a:x?}");
    }
    c.terminate(1).unwrap();
    reap(&c);
    // What it held ends with the process.
    assert_eq!(t.nt(Sysno::NtClose, &[s]), NtStatus::SUCCESS);
}

#[test]
fn a_state_change_object_is_made_for_a_process_or_a_thread() {
    let mut t = T::new("p05-state-new");
    let e = t.an_event();
    let weak = t.dup_with(Handle(ME), 0x1000);
    let named = t.oa_under(0, "x", 0);
    for nr in [Sysno::NtCreateProcessStateChange, Sysno::NtCreateThreadStateChange] {
        let of = if nr == Sysno::NtCreateProcessStateChange { ME } else { MY_THREAD };
        let s = t.new_handle(nr, &[OUT, ALL, 0, of, 0]);
        assert_eq!(t.nt(Sysno::NtClose, &[s]), NtStatus::SUCCESS);
        for (a, want) in [
            ([0, ALL, 0, of, 0], NtStatus::ACCESS_VIOLATION),
            ([UNMAPPED, ALL, 0, of, 0], NtStatus::ACCESS_VIOLATION),
            ([OUT + 1, ALL, 0, of, 0], NtStatus::DATATYPE_MISALIGNMENT),
            ([OUT, ALL, UNMAPPED, of, 0], NtStatus::ACCESS_VIOLATION),
            ([OUT, ALL, named, of, 0], NtStatus::INVALID_PARAMETER),
            ([OUT, ALL, 0, of, 1], NtStatus::INVALID_PARAMETER),
            ([OUT, ALL, 0, e, 0], NtStatus::OBJECT_TYPE_MISMATCH),
            ([OUT, ALL, 0, STALE, 0], NtStatus::INVALID_HANDLE),
            ([OUT, ALL, 0, 0, 0], NtStatus::INVALID_HANDLE),
        ] {
            assert_eq!(t.nt(nr, &a), want, "{nr:?} {a:x?}");
        }
    }
    let nr = Sysno::NtCreateProcessStateChange;
    assert_eq!(t.nt(nr, &[OUT, ALL, 0, weak.0, 0]), NtStatus::ACCESS_DENIED);
}
