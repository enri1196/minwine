//! M11 (D1645): the information classes of the query calls. The checks are
//! compared with native run 52788880156 in nt-types (`tests/ntclasses.rs`);
//! here, that the calls make them and in which order, and what the classes
//! answer.

use nt_types::classes::{Call, Fit, Order, Then, all_lacking, row};
use nt_types::procinfo::{BasicPerformance, MemoryUsage, ProcessExtendedBasicInformation, SystemTimeOfDay};
use nt_types::sync::process as pr;

use super::*;

const ME: u64 = Handle::CURRENT_PROCESS.0;
const THIS: u64 = Handle::CURRENT_THREAD.0;
const INFO: u64 = BUF + 0x800;
const PAST: u64 = BUF + 0x1_0000;

impl T {
    /// The class of `call` with a buffer; the return length starts as !0.
    fn class(&mut self, call: Call, h: u64, class: u32, buffer: u64, length: u32) -> (NtStatus, u32) {
        let (class, length) = (u64::from(class), u64::from(length));
        self.m.write_u32(OUT, !0).unwrap();
        let c = match call {
            Call::System => RawCall::new(Sysno::NtQuerySystemInformation, &[class, buffer, length, OUT]),
            Call::SystemEx => {
                self.m.write_u64(BUF, 0).unwrap();
                RawCall::new(Sysno::NtQuerySystemInformationEx, &[class, BUF, 8, buffer, length, OUT])
            }
            Call::Process => RawCall::new(Sysno::NtQueryInformationProcess, &[h, class, buffer, length, OUT]),
            Call::Thread => RawCall::new(Sysno::NtQueryInformationThread, &[h, class, buffer, length, OUT]),
        };
        let status = self.call(c);
        (status, self.m.read_u32(OUT).unwrap())
    }

    fn sys(&mut self, class: u32, length: u32) -> (NtStatus, u32) {
        self.class(Call::System, 0, class, INFO, length)
    }

    fn u32s<const N: usize>(&self) -> [u32; N] {
        std::array::from_fn(|i| self.m.read_pod(GuestPtr::<u32>::new(INFO).add(i as _)).unwrap())
    }

    fn u64s<const N: usize>(&self) -> [u64; N] {
        std::array::from_fn(|i| self.m.read_pod(GuestPtr::<u64>::new(INFO).add(i as _)).unwrap())
    }
}

fn own(call: Call) -> u64 {
    if call == Call::Thread { THIS } else { ME }
}

/// The length a class takes, for one whose row says it.
fn takes(fit: Fit) -> Option<u32> {
    match fit {
        Fit::Exact(sizes) => sizes.first().copied(),
        Fit::Least(sizes) => sizes.last().copied(),
        Fit::UpTo(most) => Some(most),
        Fit::Multiples { of, least, .. } => Some(least.max(of)),
        Fit::Any | Fit::PerProcessor(_) | Fit::Own => None,
    }
}

/// Every class with a row that an answer is given for succeeds with the
/// length Windows takes, writes no further, and checks its buffer; every
/// other gives the row's status.
#[test]
fn every_class_answers_or_says_that_it_does_not() {
    let mut t = T::new("classes-all");
    t.b.set_image_path(r"C:\app\Prog.exe");
    t.b.set_image_information(Default::default(), "Prog.exe one");
    for call in [Call::System, Call::SystemEx, Call::Process, Call::Thread] {
        for class in 0..=300 {
            let what = format!("{call:?} {class}");
            // The firmware tables are their own request (D797).
            if call == Call::System && class == 76 {
                assert_eq!(t.class(call, 0, class, INFO, 15), (NtStatus::INFO_LENGTH_MISMATCH, 16));
                assert_eq!(t.class(call, 0, class, INFO + 2, 16).0, NtStatus::DATATYPE_MISALIGNMENT);
                continue;
            }
            let Some(r) = row(call, class, false) else {
                assert_eq!(t.class(call, own(call), class, INFO, 64).0, NtStatus::INVALID_INFO_CLASS, "{what}");
                assert_eq!(t.class(call, 0x1230, class, 0, 0).0, NtStatus::INVALID_INFO_CLASS, "{what}, no handle");
                continue;
            };
            let Some(n) = takes(r.fit).filter(|&n| n <= 0x1000) else { continue };
            if call == Call::SystemEx && !(r.input.0..=r.input.1).contains(&8) {
                assert_eq!(t.class(call, 0, class, INFO, n).0, r.bad_input, "{what}");
                continue;
            }
            t.m.write(INFO, &vec![0xCC; n as usize + 16]).unwrap();
            let (status, told) = t.class(call, own(call), class, INFO, n);
            let expected = match r.then {
                // A process no debugger is on has no debug object.
                Then::Answers if call == Call::Process && class == 30 => NtStatus::PORT_NOT_SET,
                Then::Answers => NtStatus::SUCCESS,
                Then::Lacks => NtStatus::NOT_IMPLEMENTED,
                Then::Refuses(status, _) => status,
            };
            assert_eq!(status, expected, "{what}, {n} bytes");
            assert_eq!(t.m.read_vec(INFO + u64::from(n), 16).unwrap(), [0xCC; 16], "{what}: past the length");
            if r.then != Then::Answers {
                continue;
            }
            assert!(told == !0 || told <= n, "{what}: {told} of {n}");
            if r.align > 1 && r.loose != n {
                let s = t.class(call, own(call), class, INFO + 1, n).0;
                assert_eq!(s, NtStatus::DATATYPE_MISALIGNMENT, "{what}");
            }
            // A buffer that is not there: none is refused even where nothing
            // is written.
            assert_eq!(t.class(call, own(call), class, 0, n).0, NtStatus::ACCESS_VIOLATION, "{what}");
            if told != 0 {
                for bad in [PAST, u64::MAX - 0xFFF] {
                    assert_eq!(
                        t.class(call, own(call), class, bad, n).0,
                        NtStatus::ACCESS_VIOLATION,
                        "{what} {bad:#x}"
                    );
                }
            }
            if matches!(r.order, Order::Length | Order::Handle) && matches!(call, Call::Process | Call::Thread) {
                let other = if call == Call::Thread { ME } else { THIS };
                for (h, s) in [
                    (0, NtStatus::INVALID_HANDLE),
                    (0x1230, NtStatus::INVALID_HANDLE),
                    (other, NtStatus::OBJECT_TYPE_MISMATCH),
                    (STD_OUTPUT.0, NtStatus::OBJECT_TYPE_MISMATCH),
                ] {
                    assert_eq!(t.class(call, h, class, INFO, n).0, s, "{what} {h:#x}");
                    // Which of a bad handle and a bad length is seen first.
                    if let Fit::Exact(_) = r.fit {
                        let s = if r.order == Order::Handle { s } else { r.short };
                        assert_eq!(t.class(call, h, class, INFO, n + 1).0, s, "{what} {h:#x}, a bad length");
                    }
                }
            }
        }
    }
    // What the log names is what the rows say.
    assert!(all_lacking(Call::System, false).any(|c| c == 2));
}

#[test]
fn a_class_asks_for_its_rights() {
    let mut t = T::new("classes-rights");
    let mut open = |access| t.b.handles.insert(Object::Process, Access(access)).unwrap().0;
    let (limited, full, none) =
        (open(pr::QUERY_LIMITED_INFORMATION), open(pr::QUERY_INFORMATION), open(pr::SET_INFORMATION));
    let mut q = |h, class, n| t.class(Call::Process, h, class, INFO, n).0;
    for (class, n) in [(0, 48), (24, 4), (33, 4), (20, 8), (110, 4)] {
        assert_eq!(q(limited, class, n), NtStatus::SUCCESS, "{class}");
        assert_eq!(q(full, class, n), NtStatus::SUCCESS, "{class}: the full right has the limited one");
        assert_eq!(q(none, class, n), NtStatus::ACCESS_DENIED, "{class}");
    }
    for (class, n) in [(19, 4), (31, 4)] {
        assert_eq!(q(limited, class, n), NtStatus::ACCESS_DENIED, "{class}");
        assert_eq!(q(full, class, n), NtStatus::SUCCESS, "{class}");
    }
}

/// Two calls never contradict each other.
#[test]
fn the_machine_is_the_same_in_every_class() {
    let mut t = T::new("classes-machine");
    assert_eq!(t.sys(0, 64), (NtStatus::SUCCESS, 64));
    let basic = t.m.read_vec(INFO, 64).unwrap();
    let sbi = t.m.read_pod(GuestPtr::<SystemBasicInformation>::new(INFO)).unwrap();
    assert_eq!(t.sys(114, 64), (NtStatus::SUCCESS, 64));
    assert_eq!(t.m.read_vec(INFO, 64).unwrap(), basic, "the native basic information");
    let pages = u64::from(sbi.number_of_physical_pages);

    assert_eq!(t.sys(123, 32), (NtStatus::SUCCESS, 32));
    let p = t.m.read_pod(GuestPtr::<BasicPerformance>::new(INFO)).unwrap();
    assert_eq!((p.available, p.commit_limit, p.committed), (pages, pages, 0));
    assert_eq!(t.sys(182, 56), (NtStatus::SUCCESS, 56));
    let m = t.m.read_pod(GuestPtr::<MemoryUsage>::new(INFO)).unwrap();
    assert_eq!((m.total_physical, m.available, m.commit_limit), (pages << 12, pages << 12, pages << 12));
    assert_eq!(t.sys(184, 24), (NtStatus::SUCCESS, 24));
    assert_eq!(t.u64s(), [pages << 12, 0x1000, u64::from(sbi.highest_physical_page_number) << 12]);

    // The clock's rate, and the time.
    assert_eq!(t.sys(28, 12), (NtStatus::SUCCESS, 12));
    assert_eq!(t.u32s(), [sbi.timer_resolution, sbi.timer_resolution, 1]);
    assert_eq!(t.sys(28, 24), (NtStatus::SUCCESS, 24));
    assert_eq!(t.u64s(), [u64::from(sbi.timer_resolution), u64::from(sbi.timer_resolution), 1]);
    assert_eq!(t.sys(3, 48), (NtStatus::SUCCESS, 48));
    let time = t.m.read_pod(GuestPtr::<SystemTimeOfDay>::new(INFO)).unwrap();
    assert!(time.boot_time <= time.current_time && time.time_zone_bias == 0, "{time:?}");
    t.m.write(INFO, &[0xCC; 48]).unwrap();
    assert_eq!(t.sys(3, 20), (NtStatus::SUCCESS, 20), "as much as is asked for");
    assert_eq!(t.m.read_vec(INFO + 20, 4).unwrap(), [0xCC; 4]);
    assert_eq!(t.sys(3, 49).0, NtStatus::INFO_LENGTH_MISMATCH);

    // No debugger in the kernel, in each of the classes that say so.
    assert_eq!(t.sys(35, 2), (NtStatus::SUCCESS, 2));
    assert_eq!(t.m.read_vec(INFO, 2).unwrap(), [0, 1], "not enabled, not present");
    assert_eq!(t.sys(149, 3), (NtStatus::SUCCESS, 3));
    assert_eq!(t.m.read_vec(INFO, 3).unwrap(), [0; 3]);

    // The processors, as records of each kind.
    let legacy = t.b.topology().legacy();
    assert_eq!(t.sys(73, 0), (NtStatus::INFO_LENGTH_MISMATCH, legacy.len() as u32));
    assert_eq!(t.sys(73, legacy.len() as u32), (NtStatus::SUCCESS, legacy.len() as u32));
    assert_eq!(t.m.read_vec(INFO, legacy.len()).unwrap(), legacy);
    let nodes = legacy.as_chunks::<32>().0.iter().filter(|r| r[8..12] == 1u32.to_le_bytes()).count() as u32;
    assert_eq!(t.sys(60, 0x100), (NtStatus::SUCCESS, 8 + 8 * nodes));
    assert_eq!(t.u32s::<1>(), [nodes - 1], "the highest node");
    assert_eq!(t.sys(55, 0x200), (NtStatus::SUCCESS, 8 + 16 * nodes));
    assert_eq!(t.sys(60, 8), (NtStatus::SUCCESS, 4), "no node's memory fits");
}

#[test]
fn the_process_list_counts_what_the_count_class_does() {
    let mut t = T::new("classes-counts");
    assert_eq!(t.sys(253, 12), (NtStatus::SUCCESS, 12));
    let [processes, threads, handles] = t.u32s();
    assert!(processes >= 1 && threads >= 1);
    let of_mine = t.class(Call::Process, ME, 20, INFO, 4);
    assert_eq!(of_mine, (NtStatus::SUCCESS, 4));
    assert!(handles >= t.u32s::<1>()[0]);
}

#[test]
fn a_processs_basic_information_has_a_long_form() {
    let mut t = T::new("classes-extended");
    assert_eq!(t.b.register_process(0x7_0000), Ok(()));
    assert_eq!(t.class(Call::Process, ME, 0, INFO, 48), (NtStatus::SUCCESS, 48));
    let basic = t.m.read_pod(GuestPtr::<ProcessBasicInformation>::new(INFO)).unwrap();
    assert_eq!(t.class(Call::Process, ME, 0, INFO, 64), (NtStatus::SUCCESS, 64));
    let long = t.m.read_pod(GuestPtr::<ProcessExtendedBasicInformation>::new(INFO)).unwrap();
    assert_eq!((long.size, long.flags), (64, 0));
    assert_eq!(long.basic, basic);
}

#[test]
fn the_command_line_and_the_image_are_what_the_runtime_gave() {
    let mut t = T::new("classes-image");
    let image = nt_types::abi::SectionImageInformation { transfer_address: 0x1_4000_1000, ..Default::default() };
    assert_eq!(t.class(Call::Process, ME, 37, INFO, 64).0, NtStatus::NOT_IMPLEMENTED, "not given yet");
    t.b.set_image_information(image, "Prog.exe \"a b\"");
    assert_eq!(t.class(Call::Process, ME, 37, INFO, 64), (NtStatus::SUCCESS, 64));
    assert_eq!(t.u64s(), [0x1_4000_1000]);
    let need = 16 + 2 * 14 + 2;
    assert_eq!(t.class(Call::Process, ME, 60, INFO, 0), (NtStatus::INFO_LENGTH_MISMATCH, need));
    assert_eq!(t.class(Call::Process, ME, 60, INFO, need - 1), (NtStatus::INFO_LENGTH_MISMATCH, need));
    assert_eq!(t.class(Call::Process, ME, 60, INFO, u32::MAX), (NtStatus::SUCCESS, need));
    let s = t.m.read_pod(GuestPtr::<UnicodeString>::new(INFO)).unwrap();
    assert_eq!((s.length, s.maximum_length, s.buffer.addr()), (28, 30, INFO + 16));
}

/// The `Ex` call: no input, then the class, then the input's length, then the
/// output's.
#[test]
fn the_ex_call_looks_at_its_input_first() {
    let mut t = T::new("classes-ex");
    let mut ex = |class: u64, input: u64, input_length: u64, length: u64| {
        t.m.write_u32(OUT, !0).unwrap();
        let a = [class, input, input_length, INFO, length, OUT];
        let s = t.call(RawCall::new(Sysno::NtQuerySystemInformationEx, &a));
        (s, t.m.read_u32(OUT).unwrap())
    };
    assert_eq!(ex(4000, 0, 0, 0).0, NtStatus::INVALID_PARAMETER);
    assert_eq!(ex(4000, BUF, 8, 0).0, NtStatus::INVALID_INFO_CLASS);
    assert_eq!(ex(175, BUF, 4, 0).0, NtStatus::INVALID_PARAMETER);
    assert_eq!(ex(175, 0, 8, 0).0, NtStatus::ACCESS_VIOLATION);
    let (s, all) = ex(175, BUF, 8, 0);
    assert!(s == NtStatus::BUFFER_TOO_SMALL && all != !0 && all % 32 == 0);
    assert_eq!(ex(175, BUF, 8, all.into()), (NtStatus::SUCCESS, all));
    // AMD64 and, for 32-bit programs, i386, then nothing.
    for class in [181, 230] {
        assert_eq!(ex(class, BUF, 8, 11).0, NtStatus::BUFFER_TOO_SMALL);
        assert_eq!(ex(class, BUF, 8, 12), (NtStatus::SUCCESS, 12));
    }
    let list = t.u32s::<3>();
    assert_eq!((list[0] as u16, list[1] as u16, list[2]), (0x8664, 0x14C, 0));
    // A handle that is none.
    t.m.write_u64(BUF, 0x1230).unwrap();
    let a = [181, BUF, 8, INFO, 12, OUT];
    assert_eq!(t.call(RawCall::new(Sysno::NtQuerySystemInformationEx, &a)), NtStatus::INVALID_HANDLE);
}
