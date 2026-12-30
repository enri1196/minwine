//! M11 (D1107): the thread, process and system classes for CPU sets, the
//! processor group, the memory priority and cycle times, through the decoder
//! over mock guest memory.

use nt_types::memory::{
    PROCESS_AFFINITY_UPDATE_MODE, PROCESS_CYCLE_TIME, PROCESS_DEFAULT_CPU_SETS, PROCESS_GROUP_INFORMATION,
    SYSTEM_PROCESSOR_CYCLE_TIME_INFORMATION, SYSTEM_PROCESSOR_IDLE_CYCLE_TIME_INFORMATION,
};
use nt_types::sync::{process as pr, thread as th};

use super::*;

const INFO: u64 = BUF + 0x800;
const PAST: u64 = BUF + 0x1_0000;
const THREAD: u64 = Handle::CURRENT_THREAD.0;
const PROCESS: u64 = Handle::CURRENT_PROCESS.0;

impl T {
    fn k32_info(&mut self, no: Sysno, h: u64, class: u32, buffer: u64, length: u64) -> NtStatus {
        let a = [h, class as u64, buffer, length, OUT];
        let set = matches!(no, Sysno::NtSetInformationThread | Sysno::NtSetInformationProcess);
        self.call(RawCall::new(no, if set { &a[..4] } else { &a }))
    }

    /// Set `class` of the current thread or process to the `length` low
    /// bytes of `v`.
    fn set_info(&mut self, no: Sysno, class: u32, v: u64, length: u64) -> NtStatus {
        self.m.write_u64(INFO, v).unwrap();
        let h = if no == Sysno::NtSetInformationThread { THREAD } else { PROCESS };
        self.k32_info(no, h, class, INFO, length)
    }

    /// The low `length` bytes a query gives.
    fn get_info(&mut self, no: Sysno, h: u64, class: u32, length: u64) -> u64 {
        self.m.write_u64(INFO, 0).unwrap();
        assert_eq!(self.k32_info(no, h, class, INFO, length), NtStatus::SUCCESS);
        self.m.read_u64(INFO).unwrap()
    }

    /// A thread handle with only `access`.
    fn thread_with(&mut self, access: u32) -> u64 {
        self.b.register_thread(access, 0, th::CREATE_SUSPENDED, 0x1234).unwrap().handle.0
    }
}

use Sysno::{
    NtQueryInformationProcess as QP, NtQueryInformationThread as QT, NtSetInformationProcess as SP,
    NtSetInformationThread as ST,
};

/// Each class's bad length, alignment, buffer and handle.
fn bad_arguments(t: &mut T, no: Sysno, own: u64, wrong: u64, class: u32, length: u64, align: u64) {
    let what = format!("{no:?} {class}");
    assert_eq!(t.k32_info(no, own, class, INFO, length + 1), NtStatus::INFO_LENGTH_MISMATCH, "{what}");
    // The decoder refuses to copy a huge thread buffer.
    let huge = if no == ST { NtStatus::INVALID_PARAMETER } else { NtStatus::INFO_LENGTH_MISMATCH };
    assert_eq!(t.k32_info(no, own, class, INFO, u32::MAX as u64), huge, "{what}");
    if align > 1 {
        assert_eq!(t.k32_info(no, own, class, INFO + align / 2, length), NtStatus::DATATYPE_MISALIGNMENT, "{what}");
    }
    assert_eq!(t.k32_info(no, own, class, 0, length), NtStatus::ACCESS_VIOLATION, "{what}");
    assert_eq!(t.k32_info(no, own, class, PAST, length), NtStatus::ACCESS_VIOLATION, "{what}");
    for (h, s) in [
        (0x1230, NtStatus::INVALID_HANDLE),
        (wrong, NtStatus::OBJECT_TYPE_MISMATCH),
        (STD_OUTPUT.0, NtStatus::OBJECT_TYPE_MISMATCH),
    ] {
        t.m.write_u64(INFO, 1).unwrap();
        assert_eq!(t.k32_info(no, h, class, INFO, length), s, "{what} {h:#x}");
    }
}

#[test]
fn a_threads_cpu_sets_and_memory_priority_are_recorded() {
    let mut t = T::new("k32-thread-info");
    let all = crate::info::affinity_mask(t.b.system.number_of_processors);
    assert_eq!(t.get_info(QT, THREAD, th::SELECTED_CPU_SETS, 8), 0, "none selected");
    assert_eq!(t.set_info(ST, th::SELECTED_CPU_SETS, 1, 8), NtStatus::SUCCESS);
    assert_eq!(t.get_info(QT, THREAD, th::SELECTED_CPU_SETS, 8), 1);
    if all != u64::MAX {
        assert_eq!(t.set_info(ST, th::SELECTED_CPU_SETS, all + 1, 8), NtStatus::INVALID_PARAMETER);
        assert_eq!(t.get_info(QT, THREAD, th::SELECTED_CPU_SETS, 8), 1, "a refused set changes nothing");
    }
    assert_eq!(t.set_info(ST, th::SELECTED_CPU_SETS, 0, 8), NtStatus::SUCCESS);
    assert_eq!(t.get_info(QT, THREAD, th::SELECTED_CPU_SETS, 8), 0, "cleared");

    assert_eq!(t.get_info(QT, THREAD, th::PAGE_PRIORITY, 4), 5, "normal");
    assert_eq!(t.set_info(ST, th::PAGE_PRIORITY, 2, 4), NtStatus::SUCCESS);
    assert_eq!(t.get_info(QT, THREAD, th::PAGE_PRIORITY, 4), 2);
    for bad in [0, 6, u32::MAX as u64] {
        assert_eq!(t.set_info(ST, th::PAGE_PRIORITY, bad, 4), NtStatus::INVALID_PARAMETER);
    }
    assert_eq!(t.get_info(QT, THREAD, th::DYNAMIC_CODE_POLICY, 4), 0);
    assert_eq!(t.set_info(ST, th::DYNAMIC_CODE_POLICY, 0, 4), NtStatus::NOT_IMPLEMENTED);
}

#[test]
fn thread_classes_check_arguments_and_rights() {
    let mut t = T::new("k32-thread-bad");
    for (class, length) in [(th::CYCLE_TIME, 16), (th::SELECTED_CPU_SETS, 8), (th::PAGE_PRIORITY, 4)] {
        bad_arguments(&mut t, QT, THREAD, PROCESS, class, length, 4);
    }
    // NtSetInformationThread copies its buffer without an alignment check.
    bad_arguments(&mut t, ST, THREAD, PROCESS, th::SELECTED_CPU_SETS, 8, 1);
    bad_arguments(&mut t, ST, THREAD, PROCESS, th::PAGE_PRIORITY, 4, 1);

    let limited = t.thread_with(th::QUERY_LIMITED_INFORMATION | th::SET_LIMITED_INFORMATION);
    assert_eq!(t.get_info(QT, limited, th::SELECTED_CPU_SETS, 8), 0);
    assert_eq!(t.get_info(QT, limited, th::CYCLE_TIME, 16), 0, "never ran");
    assert_eq!(t.k32_info(ST, limited, th::SELECTED_CPU_SETS, INFO, 8), NtStatus::SUCCESS);
    assert_eq!(t.k32_info(QT, limited, th::PAGE_PRIORITY, INFO, 4), NtStatus::SUCCESS, "run 52788880156");
    assert_eq!(t.k32_info(ST, limited, th::PAGE_PRIORITY, INFO, 4), NtStatus::ACCESS_DENIED);
    let none = t.thread_with(th::SUSPEND_RESUME);
    assert_eq!(t.k32_info(QT, none, th::CYCLE_TIME, INFO, 16), NtStatus::ACCESS_DENIED);
    assert_eq!(t.k32_info(ST, none, th::SELECTED_CPU_SETS, INFO, 8), NtStatus::ACCESS_DENIED);
}

#[test]
fn the_processs_cpu_sets_group_and_update_mode() {
    let mut t = T::new("k32-process-info");
    assert_eq!(t.get_info(QP, PROCESS, PROCESS_DEFAULT_CPU_SETS, 8), 0);
    assert_eq!(t.set_info(SP, PROCESS_DEFAULT_CPU_SETS, 1, 8), NtStatus::SUCCESS);
    assert_eq!(t.get_info(QP, PROCESS, PROCESS_DEFAULT_CPU_SETS, 8), 1);
    if t.b.system.number_of_processors < 64 {
        assert_eq!(t.set_info(SP, PROCESS_DEFAULT_CPU_SETS, 1 << 63, 8), NtStatus::INVALID_PARAMETER);
    }

    // Off by default; on, then off, then never on again (Learn).
    assert_eq!(t.get_info(QP, PROCESS, PROCESS_AFFINITY_UPDATE_MODE, 4), 0);
    assert_eq!(t.set_info(SP, PROCESS_AFFINITY_UPDATE_MODE, 2, 4), NtStatus::INVALID_PARAMETER);
    assert_eq!(t.set_info(SP, PROCESS_AFFINITY_UPDATE_MODE, 1, 4), NtStatus::SUCCESS);
    assert_eq!(t.get_info(QP, PROCESS, PROCESS_AFFINITY_UPDATE_MODE, 4), 1);
    assert_eq!(t.set_info(SP, PROCESS_AFFINITY_UPDATE_MODE, 0, 4), NtStatus::SUCCESS);
    assert_eq!(t.set_info(SP, PROCESS_AFFINITY_UPDATE_MODE, 1, 4), NtStatus::ACCESS_DENIED);
    assert_eq!(t.get_info(QP, PROCESS, PROCESS_AFFINITY_UPDATE_MODE, 4), 0);

    // One group, 0; a short array gets the length needed.
    let a = [PROCESS, PROCESS_GROUP_INFORMATION as u64, INFO, 0, OUT];
    assert_eq!(t.call(RawCall::new(QP, &a)), NtStatus::BUFFER_TOO_SMALL);
    assert_eq!(t.m.read_u32(OUT).unwrap(), 2);
    let untold = [PROCESS, PROCESS_GROUP_INFORMATION as u64, INFO, 2, 0];
    assert_eq!(t.call(RawCall::new(QP, &untold)), NtStatus::INVALID_PARAMETER, "run 52788880156");
    t.m.write_u64(INFO, u64::MAX).unwrap();
    assert_eq!(t.k32_info(QP, PROCESS, PROCESS_GROUP_INFORMATION, INFO, 8), NtStatus::SUCCESS);
    assert_eq!(t.m.read_u64(INFO).unwrap(), !0xFFFF);
    assert_eq!(t.k32_info(SP, PROCESS, PROCESS_GROUP_INFORMATION, INFO, 2), NtStatus::NOT_IMPLEMENTED);
}

#[test]
fn process_classes_check_arguments_and_rights() {
    let mut t = T::new("k32-process-bad");
    for (class, length, align) in
        [(PROCESS_CYCLE_TIME, 16, 4), (PROCESS_DEFAULT_CPU_SETS, 8, 4), (PROCESS_AFFINITY_UPDATE_MODE, 4, 4)]
    {
        bad_arguments(&mut t, QP, PROCESS, THREAD, class, length, align);
    }
    bad_arguments(&mut t, SP, PROCESS, THREAD, PROCESS_DEFAULT_CPU_SETS, 8, 8);
    bad_arguments(&mut t, SP, PROCESS, THREAD, PROCESS_AFFINITY_UPDATE_MODE, 4, 4);
    assert_eq!(t.k32_info(QP, PROCESS, PROCESS_GROUP_INFORMATION, 0, 2), NtStatus::ACCESS_VIOLATION);
    assert_eq!(t.k32_info(QP, PROCESS, PROCESS_GROUP_INFORMATION, INFO + 1, 2), NtStatus::DATATYPE_MISALIGNMENT);
    assert_eq!(t.k32_info(QP, 0x1230, PROCESS_GROUP_INFORMATION, INFO, 2), NtStatus::INVALID_HANDLE);

    // The rights Learn names, on a handle to this process.
    let mut open = |access| t.b.handles.insert(Object::Process, Access(access)).unwrap().0;
    let (limited, set) = (open(pr::QUERY_LIMITED_INFORMATION), open(pr::SET_INFORMATION));
    let set_limited = open(pr::SET_LIMITED_INFORMATION);
    t.m.write_u64(INFO, 0).unwrap();
    let mut call = |no, h, class, length| t.k32_info(no, h, class, INFO, length);
    assert_eq!(call(QP, limited, PROCESS_CYCLE_TIME, 16), NtStatus::SUCCESS);
    assert_eq!(call(QP, set, PROCESS_CYCLE_TIME, 16), NtStatus::ACCESS_DENIED);
    assert_eq!(call(QP, limited, PROCESS_DEFAULT_CPU_SETS, 8), NtStatus::SUCCESS);
    assert_eq!(call(SP, limited, PROCESS_DEFAULT_CPU_SETS, 8), NtStatus::ACCESS_DENIED);
    assert_eq!(call(SP, set_limited, PROCESS_DEFAULT_CPU_SETS, 8), NtStatus::SUCCESS);
    assert_eq!(call(SP, set, PROCESS_DEFAULT_CPU_SETS, 8), NtStatus::SUCCESS);
    assert_eq!(call(SP, set_limited, PROCESS_AFFINITY_UPDATE_MODE, 4), NtStatus::ACCESS_DENIED);
    assert_eq!(call(SP, set, PROCESS_AFFINITY_UPDATE_MODE, 4), NtStatus::SUCCESS);
}

#[test]
fn cycles_grow_with_cpu_time_and_are_given_per_processor() {
    let mut t = T::new("k32-cycles");
    let (thread, process) =
        (t.get_info(QT, THREAD, th::CYCLE_TIME, 16), t.get_info(QP, PROCESS, PROCESS_CYCLE_TIME, 16));
    let start = sys::cputime::this_thread_ns();
    while sys::cputime::this_thread_ns() < start + 3_000_000 {
        std::hint::spin_loop();
    }
    let after = t.get_info(QT, THREAD, th::CYCLE_TIME, 16);
    // 3 ms of CPU time are millions of cycles on any processor.
    assert!(after - thread > 1_000_000, "{thread} {after}");
    assert!(t.get_info(QP, PROCESS, PROCESS_CYCLE_TIME, 16) > process);
    let count = t.m.read_pod(GuestPtr::<u64>::new(INFO).add(1)).unwrap();
    assert!(count != 0 && count <= sys::tsc::read_ordered());

    // One per processor, of group 0 alone.
    let n = 8 * t.b.topology().lps.len() as u64;
    for class in [SYSTEM_PROCESSOR_IDLE_CYCLE_TIME_INFORMATION, SYSTEM_PROCESSOR_CYCLE_TIME_INFORMATION] {
        let mut call = |group: u16, input_length: u64, buffer, length| {
            t.m.write(BUF, &group.to_le_bytes()).unwrap();
            let a = [class as u64, BUF, input_length, buffer, length, OUT];
            let s = t.call(RawCall::new(Sysno::NtQuerySystemInformationEx, &a));
            (s, t.m.read_u32(OUT).unwrap() as u64)
        };
        assert_eq!(call(0, 2, INFO, n), (NtStatus::SUCCESS, n));
        // No room for one processor, then for all (run 52788880156).
        assert_eq!(call(0, 2, 0, 0), (NtStatus::BUFFER_TOO_SMALL, n));
        assert_eq!(call(0, 2, INFO, n - 1), (NtStatus::INFO_LENGTH_MISMATCH, n));
        assert_eq!(call(1, 2, INFO, n).0, NtStatus::INVALID_PARAMETER);
        // The group is the first two bytes of any input that has them.
        assert_eq!(call(0, 1, INFO, n).0, NtStatus::INVALID_PARAMETER);
        assert_eq!(call(0, 4, INFO, n), (NtStatus::SUCCESS, n));
        assert_eq!(call(0, 2, PAST, n).0, NtStatus::ACCESS_VIOLATION);
    }
}
