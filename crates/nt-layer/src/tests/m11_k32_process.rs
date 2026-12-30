//! The process and job calls of D1110, D1112 and D1113 through the decoder:
//! settings and their bad arguments, the system classes, `NtTerminateJobObject`
//! on real host children, and the parent and job list of a creation.

use nt_types::procinfo::*;
use nt_types::sync::{job, process as pr};

use super::m9_process::{kid, live_member, reap};
use super::*;

const INFO: u64 = BUF + 0x9100;
const LEN: u64 = BUF + 0x9300;
const ME: u64 = u64::MAX;

impl T {
    fn process_class(&mut self, set: bool, h: u64, class: u32, at: u64, len: usize) -> NtStatus {
        if set {
            self.call(RawCall::new(Sysno::NtSetInformationProcess, &[h, class as u64, at, len as u64]))
        } else {
            self.call(RawCall::new(Sysno::NtQueryInformationProcess, &[h, class as u64, at, len as u64, 0]))
        }
    }

    fn system(&mut self, class: u32, at: u64, len: usize) -> (NtStatus, u32) {
        self.m.write_u32(LEN, 0).unwrap();
        let st = self.call(RawCall::new(Sysno::NtQuerySystemInformation, &[class as u64, at, len as u64, LEN]));
        (st, self.m.read_u32(LEN).unwrap())
    }

    fn job(&mut self) -> Handle {
        let st = self.call(RawCall::new(Sysno::NtCreateJobObject, &[OUT, job::ALL_ACCESS as u64, 0]));
        assert_eq!(st, NtStatus::SUCCESS);
        Handle(self.m.read_u64(OUT).unwrap())
    }
}

#[test]
fn settings_are_checked_and_read_back() {
    let mut t = T::new("k-settings");
    let ok = NtStatus::SUCCESS;
    // Each class: its size, a value it takes, a value it refuses.
    let throttle = |v, c, s| {
        let t = PowerThrottling { version: v, control_mask: c, state_mask: s };
        guest_mem::to_bytes(&t)
    };
    let quota = |min, max, flags| {
        let q = QuotaLimitsEx { min_working_set: min, max_working_set: max, flags, ..QuotaLimitsEx::default() };
        guest_mem::to_bytes(&q)
    };
    let word = |v: u32| v.to_le_bytes().to_vec();
    for (class, good, bad) in [
        (PROCESS_PAGE_PRIORITY, word(2), Some(word(0))),
        (PROCESS_PRIORITY_BOOST, word(1), None),
        (PROCESS_POWER_THROTTLING, throttle(1, 1, 1), Some(throttle(2, 1, 1))),
        (PROCESS_QUOTA_LIMITS, quota(1 << 20, 2 << 20, 9), Some(quota(0, 1, 0))),
    ] {
        let n = good.len();
        if let Some(bad) = bad {
            t.m.write(INFO, &bad).unwrap();
            assert_eq!(t.process_class(true, ME, class, INFO, n), NtStatus::INVALID_PARAMETER, "class {class}");
        }
        t.m.write(INFO, &good).unwrap();
        assert_eq!(t.process_class(true, ME, class, INFO, n), ok, "class {class}");
        t.m.write(INFO, &vec![0xEE; n]).unwrap();
        assert_eq!(t.process_class(false, ME, class, INFO, n), ok, "class {class}");
        let got = t.m.read_vec(INFO, n).unwrap();
        if class == PROCESS_QUOTA_LIMITS {
            assert_eq!((&got[16..32], &got[80..84]), (&good[16..32], &good[80..84]));
        } else {
            assert_eq!(got, good, "class {class}");
        }
        // Lengths, alignment, NULL and the handle.
        for set in [true, false] {
            assert_eq!(t.process_class(set, ME, class, INFO, n - 1), NtStatus::INFO_LENGTH_MISMATCH);
            assert_eq!(t.process_class(set, ME, class, INFO + 1, n), NtStatus::DATATYPE_MISALIGNMENT);
            assert_eq!(t.process_class(set, ME, class, 0, n), NtStatus::ACCESS_VIOLATION);
            t.m.write(INFO, &good).unwrap();
            assert_eq!(t.process_class(set, ME - 1, class, INFO, n), NtStatus::OBJECT_TYPE_MISMATCH);
            assert_eq!(t.process_class(set, 0x7FF0, class, INFO, n), NtStatus::INVALID_HANDLE);
        }
    }
    assert_eq!(t.b.working_set_minimum(), 1 << 20);
    // The rights: limited query only.
    let own = t.b.process_id();
    let (_, h) = t.open_process(own, pr::QUERY_LIMITED_INFORMATION);
    t.m.write(INFO, &word(3)).unwrap();
    assert_eq!(t.process_class(true, h.0, PROCESS_PAGE_PRIORITY, INFO, 4), NtStatus::ACCESS_DENIED);
    assert_eq!(t.process_class(false, h.0, PROCESS_PAGE_PRIORITY, INFO, 4), ok);
    assert_eq!(t.m.read_u32(INFO).unwrap(), 2);
    assert_eq!(t.process_class(false, h.0, PROCESS_DEBUG_PORT, INFO, 8), NtStatus::ACCESS_DENIED);
    assert_eq!(t.process_class(false, ME, PROCESS_DEBUG_PORT, INFO, 8), ok);
    assert_eq!(t.m.read_u64(INFO).unwrap(), 0);
    assert_eq!(t.process_class(false, ME, PROCESS_BREAK_ON_TERMINATION, INFO, 4), ok);
    assert_eq!(t.m.read_u32(INFO).unwrap(), 0);
}

#[test]
fn io_counters_of_this_process_and_of_an_ended_child() {
    let mut t = T::new("k-io");
    let read = |t: &T| t.m.read_pod(GuestPtr::<IoCounters>::new(INFO)).unwrap();
    assert_eq!(t.process_class(false, ME, PROCESS_IO_COUNTERS, INFO, 48), NtStatus::SUCCESS);
    let before = read(&t);
    let file = t._dirs.path("io");
    std::fs::write(&file, vec![0; 100_000]).unwrap();
    assert_eq!(t.process_class(false, ME, PROCESS_IO_COUNTERS, INFO, 48), NtStatus::SUCCESS);
    let after = read(&t);
    assert!(after.write_operations > before.write_operations);
    assert!(after.write_bytes >= before.write_bytes + 100_000);
    // A child's stay readable once it has ended.
    let (c, ph, _) = t.insert(kid("printf 0123456789 > /dev/null; exit 0", 200, false));
    reap(&c);
    assert_eq!(t.process_class(false, ph.0, PROCESS_IO_COUNTERS, INFO, 48), NtStatus::SUCCESS);
    assert!(read(&t).write_bytes >= 10);
}

#[test]
fn processor_times_and_the_registry_quota() {
    let mut t = T::new("k-system");
    let n = t.b.topology().lps.len();
    let class = SYSTEM_PROCESSOR_PERFORMANCE_INFORMATION;
    assert_eq!(t.system(class, INFO, 47), (NtStatus::INFO_LENGTH_MISMATCH, 48 * n as u32));
    assert_eq!(t.system(class, INFO + 2, 48), (NtStatus::DATATYPE_MISALIGNMENT, 0));
    assert_eq!(t.system(class, 0, 48).0, NtStatus::ACCESS_VIOLATION);
    // Whole records only (run 52788880156), and no more than there are.
    assert_eq!(t.system(class, INFO, 49), (NtStatus::INFO_LENGTH_MISMATCH, 48 * n as u32));
    assert_eq!(t.system(class, INFO, 48), (NtStatus::SUCCESS, 48));
    assert_eq!(t.system(class, INFO, 48 * 65), (NtStatus::SUCCESS, 48 * n as u32));
    let r = t.m.read_pod(GuestPtr::<ProcessorPerformance>::new(INFO)).unwrap();
    assert!(r.kernel_time >= r.idle_time && r.idle_time >= 0 && r.user_time >= 0, "{r:?}");
    let class = SYSTEM_REGISTRY_QUOTA_INFORMATION;
    assert_eq!(t.system(class, INFO, 8), (NtStatus::INFO_LENGTH_MISMATCH, 16));
    assert_eq!(t.system(class, INFO, 16), (NtStatus::SUCCESS, 16));
    let q = t.m.read_pod(GuestPtr::<RegistryQuota>::new(INFO)).unwrap();
    assert!(q.used < q.allowed);
}

#[test]
fn a_job_ends_its_processes_with_the_code_and_no_other() {
    let mut t = T::new("k-job");
    let (inside, ph, th) = t.insert(kid("sleep 30", 204, false));
    let (outside, other, _) = t.insert(kid("sleep 30", 208, false));
    let j = t.job();
    assert_eq!(t.call(RawCall::new(Sysno::NtAssignProcessToJobObject, &[j.0, ph.0])), NtStatus::SUCCESS);
    let end = |t: &mut T, h: u64| t.call(RawCall::new(Sysno::NtTerminateJobObject, &[h, 0xDEAD_0002]));
    let weak = t.dup_with(j, job::QUERY);
    assert_eq!(end(&mut t, weak.0), NtStatus::ACCESS_DENIED);
    assert_eq!(end(&mut t, th.0), NtStatus::OBJECT_TYPE_MISMATCH);
    assert_eq!(end(&mut t, ME), NtStatus::OBJECT_TYPE_MISMATCH);
    assert_eq!(end(&mut t, 0), NtStatus::INVALID_HANDLE);
    assert!(inside.running());
    assert_eq!(end(&mut t, j.0), NtStatus::SUCCESS);
    reap(&inside);
    assert_eq!(t.basic(ph).1.exit_status, 0xDEAD_0002);
    assert_eq!(t.basic(other).1.exit_status, NtStatus::PENDING.to_raw(), "not in the job");
    // Empty now: nothing to do, and no error.
    assert_eq!(end(&mut t, j.0), NtStatus::SUCCESS);
    outside.terminate(1).unwrap();
    reap(&outside);
}

#[test]
fn a_creations_parent_and_jobs() {
    let mut t = T::new("k-links");
    let (parent, ph, th) = t.insert(kid("sleep 30", 212, false));
    let j = t.job();
    t.b.family().unwrap();
    let links = |t: &T, parent: Option<Handle>, jobs: &[Handle], inherit| {
        t.b.child_links(parent, jobs, inherit).map(|l| l.parent_pid())
    };
    // This process by any handle is the normal parent.
    assert_eq!(links(&t, Some(Handle(ME)), &[], true), Ok(None));
    assert_eq!(links(&t, None, &[j], true), Ok(None));
    // Errors: the wrong type, no right, not in the family's table (these
    // test children are not minwine's), its handles to inherit.
    assert_eq!(links(&t, Some(th), &[], false), Err(NtStatus::OBJECT_TYPE_MISMATCH));
    assert_eq!(links(&t, Some(Handle::NULL), &[], false), Err(NtStatus::INVALID_HANDLE));
    let weak = t.dup_with(ph, pr::QUERY_INFORMATION);
    assert_eq!(links(&t, Some(weak), &[], false), Err(NtStatus::ACCESS_DENIED));
    assert_eq!(links(&t, Some(ph), &[], true), Err(NtStatus::NOT_SUPPORTED));
    assert_eq!(links(&t, Some(ph), &[], false), Err(NtStatus::PROCESS_IS_TERMINATING));
    assert_eq!(links(&t, None, &[j, ph], false), Err(NtStatus::OBJECT_TYPE_MISMATCH));
    let weak = t.dup_with(j, job::QUERY);
    assert_eq!(links(&t, None, &[weak], false), Err(NtStatus::ACCESS_DENIED));
    // A live member as the parent: the child reports it, joins its job and
    // the listed one.
    let _member = live_member(&mut t, 0x1000);
    let (st, m) = t.open_process(0x1000, pr::CREATE_PROCESS | pr::QUERY_INFORMATION);
    assert_eq!(st, NtStatus::SUCCESS);
    let mut spec = kid("sleep 30", 216, false);
    spec.links = t.b.child_links(Some(m), &[j], false).unwrap();
    assert_eq!(spec.links.parent_pid(), Some(0x1000));
    let fam = t.b.family().unwrap();
    let slot = fam.reserve_member(216).unwrap();
    fam.set_parent(slot, spec.links.parent_member.as_ref().unwrap()).unwrap();
    let other = crate::family::Family::attach(fam.fd().try_clone_to_owned().unwrap(), slot).unwrap();
    assert_eq!(other.parent_pid(), Some(0x1000));
    let gone = crate::family::MemberRef { generation: u32::MAX, ..spec.links.parent_member.unwrap() };
    assert_eq!(fam.set_parent(slot, &gone), Err(NtStatus::PROCESS_IS_TERMINATING), "up already, and a stale parent");
    let (c, h, _) = t.insert(spec);
    assert_eq!(t.basic(h).1.inherited_from_unique_process_id, 0x1000);
    let st = t.call(RawCall::new(Sysno::NtIsProcessInJob, &[h.0, j.0]));
    assert_eq!(st, NtStatus::PROCESS_IN_JOB);
    for c in [c, parent] {
        c.terminate(1).unwrap();
        reap(&c);
    }
}
