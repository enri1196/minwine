use super::*;
use crate::testing::MockHost;

const START: u64 = 0x1_0000;
const END: u64 = 0x1_0000_0000;

fn vm() -> Vm<MockHost> {
    Vm::new(MockHost::default(), START, END)
}

#[test]
fn protect_values_round_trip() {
    // (protection, PAGE_*, readable, writable, executable, write-copy)
    for (p, v, r, w, x, wc) in [
        (Protect::NoAccess, PAGE_NOACCESS, false, false, false, false),
        (Protect::ReadOnly, PAGE_READONLY, true, false, false, false),
        (Protect::ReadWrite, PAGE_READWRITE, true, true, false, false),
        (Protect::WriteCopy, PAGE_WRITECOPY, true, true, false, true),
        (Protect::Execute, PAGE_EXECUTE, false, false, true, false),
        (Protect::ExecuteRead, PAGE_EXECUTE_READ, true, false, true, false),
        (Protect::ExecuteReadWrite, PAGE_EXECUTE_READWRITE, true, true, true, false),
        (Protect::ExecuteWriteCopy, PAGE_EXECUTE_WRITECOPY, true, true, true, true),
    ] {
        assert_eq!((Protect::from_win32(v), p.to_win32()), (Ok(p), v));
        assert_eq!((p.readable(), p.writable(), p.executable(), p.write_copy()), (r, w, x, wc), "{p:?}");
    }
    for bad in [0, 0x03, 0x104, 0x200 | PAGE_READWRITE, 0x400 | PAGE_READONLY, 0x8000_0000] {
        assert_eq!(Protect::from_win32(bad), Err(VmError::InvalidProtection(bad)));
    }
}

#[test]
fn reserve_is_64k_granular_and_bottom_up() {
    let mut vm = vm();
    let a = vm.reserve(None, 0x1000, MemType::Private, Protect::ReadWrite).unwrap();
    assert_eq!(a, START);
    // The rest of the first granule is unusable, as on Windows.
    let b = vm.reserve(None, 0x1_8000, MemType::Private, Protect::ReadWrite).unwrap();
    assert_eq!(b, START + 0x1_0000);
    let c = vm.reserve(None, 1, MemType::Private, Protect::ReadWrite).unwrap();
    assert_eq!(c, START + 0x3_0000);
    // Freed space is reused.
    vm.release(b).unwrap();
    assert_eq!(vm.reserve(None, 0x2_0000, MemType::Private, Protect::ReadWrite).unwrap(), b);
}

#[test]
fn reserve_at_an_address_rounds_down_and_detects_conflicts() {
    let mut vm = vm();
    assert_eq!(vm.reserve(Some(0x5_1234), 0x1000, MemType::Private, Protect::ReadWrite).unwrap(), 0x5_0000);
    let q = vm.query(0x5_0000).unwrap();
    assert_eq!(q.region_size, 0x3000, "from the rounded base to the end of the requested range");
    // Anything in the same granule conflicts.
    assert_eq!(
        vm.reserve(Some(0x5_f000), 0x1000, MemType::Private, Protect::ReadWrite),
        Err(VmError::Conflict { addr: 0x5_f000 })
    );
    assert_eq!(
        vm.reserve(Some(0x4_0000), 0x1_0001, MemType::Private, Protect::ReadWrite),
        Err(VmError::Conflict { addr: 0x4_0000 })
    );
    assert!(vm.reserve(Some(0x4_0000), 0x1_0000, MemType::Private, Protect::ReadWrite).is_ok());
    assert!(vm.reserve(Some(0x6_0000), 0x1_0000, MemType::Private, Protect::ReadWrite).is_ok());
}

#[test]
fn reserve_refuses_out_of_range_and_bad_sizes() {
    let mut vm = vm();
    let r = |vm: &mut Vm<MockHost>, a, s| vm.reserve(a, s, MemType::Private, Protect::ReadWrite);
    assert_eq!(r(&mut vm, Some(0), 0x1000), Err(VmError::OutOfRange { addr: 0 }));
    assert_eq!(r(&mut vm, Some(0x8000), 0x1000), Err(VmError::OutOfRange { addr: 0x8000 }));
    assert_eq!(r(&mut vm, Some(END - 0x1000), 0x2000), Err(VmError::OutOfRange { addr: END - 0x1000 }));
    assert_eq!(r(&mut vm, Some(START), 0), Err(VmError::InvalidParameter));
    assert_eq!(r(&mut vm, Some(START), u64::MAX), Err(VmError::InvalidParameter));
    assert_eq!(r(&mut vm, None, 0), Err(VmError::InvalidParameter));
    assert_eq!(r(&mut vm, None, END), Err(VmError::NoMemory { size: END }));
    assert_eq!(r(&mut vm, None, u64::MAX), Err(VmError::InvalidParameter));
}

#[test]
fn host_mappings_are_never_replaced() {
    let mut vm = vm();
    vm.host.occupied.push(0x1_0000..0x3_0000);
    assert_eq!(
        vm.reserve(Some(0x2_0000), 0x1000, MemType::Private, Protect::ReadWrite),
        Err(VmError::Conflict { addr: 0x2_0000 })
    );
    // Placement skips the host's range.
    assert_eq!(vm.reserve(None, 0x1000, MemType::Private, Protect::ReadWrite).unwrap(), 0x3_0000);
    assert!(vm.query(0x2_0000).unwrap().state == State::Free, "bookkeeping unchanged by the failure");
}

#[test]
fn commit_protect_decommit_and_query() {
    let mut vm = vm();
    let base = vm.reserve(None, 0x4000, MemType::Private, Protect::ReadWrite).unwrap();
    let q = vm.query(base + 0x10).unwrap();
    assert_eq!(
        q,
        MemoryInfo {
            base,
            allocation_base: base,
            allocation_protect: PAGE_READWRITE,
            region_size: 0x4000,
            state: State::Reserved,
            kind: Some(MemType::Private),
        }
    );
    assert_eq!(vm.host.prot(base), Some(None), "reserved is PROT_NONE on the host");

    vm.commit(base + 0x1000, 0x2000, Protect::ReadWrite).unwrap();
    assert_eq!(vm.query(base).unwrap().region_size, 0x1000);
    let q = vm.query(base + 0x1fff).unwrap();
    assert_eq!((q.base, q.region_size, q.state), (base + 0x1000, 0x2000, State::Committed(Protect::ReadWrite)));

    assert_eq!(vm.protect(base + 0x2000, 1, Protect::ReadOnly), Ok(Protect::ReadWrite));
    assert_eq!(vm.query(base + 0x1000).unwrap().region_size, 0x1000);
    assert_eq!(vm.query(base + 0x2000).unwrap().state, State::Committed(Protect::ReadOnly));
    assert_eq!(vm.host.prot(base + 0x2000), Some(Some(Protect::ReadOnly)));

    assert_eq!(vm.protect(base, 0x2000, Protect::ReadOnly), Err(VmError::NotCommitted { addr: base }));
    assert_eq!(
        vm.protect(base + 0x3000, 0x1000, Protect::ReadOnly),
        Err(VmError::NotCommitted { addr: base + 0x3000 })
    );

    vm.write(base + 0x1ffe, &[1, 2]).unwrap();
    vm.decommit(base + 0x1000, 0x1000).unwrap();
    assert_eq!(vm.query(base + 0x1000).unwrap().state, State::Reserved);
    vm.commit(base + 0x1000, 0x1000, Protect::ReadWrite).unwrap();
    let mut b = [9; 2];
    vm.read(base + 0x1ffe, &mut b).unwrap();
    assert_eq!(b, [0, 0], "decommitted pages come back zeroed");
}

#[test]
fn reserve_committed_matches_a_reserve_then_a_whole_commit() {
    let mut one = vm();
    let mut two = vm();
    for (at, size) in [(None, 0x4000), (Some(0x10_2345), 0x1800), (None, 0x1_0000)] {
        let a = one.reserve_committed(at, size, MemType::Private, Protect::ReadWrite).unwrap();
        let b = two.reserve(at, size, MemType::Private, Protect::ReadWrite).unwrap();
        let len = two.query(b).unwrap().region_size;
        two.commit(b, len, Protect::ReadWrite).unwrap();
        assert_eq!(a, b);
        assert_eq!(one.query(a), two.query(b));
        assert_eq!(one.host.prot(a), Some(Some(Protect::ReadWrite)));
        let mut buf = [9; 2];
        one.read(a + len - 2, &mut buf).unwrap();
        assert_eq!(buf, [0, 0], "committed pages read as zero");
    }
    // A conflict leaves nothing behind.
    assert!(matches!(
        one.reserve_committed(Some(0x10_0000), 0x1000, MemType::Private, Protect::ReadWrite),
        Err(VmError::Conflict { .. })
    ));
}

#[test]
fn operations_must_stay_inside_one_reservation() {
    let mut vm = vm();
    let a = vm.reserve(Some(0x10_0000), 0x2000, MemType::Private, Protect::ReadWrite).unwrap();
    vm.reserve(Some(0x11_0000), 0x2000, MemType::Private, Protect::ReadWrite).unwrap();
    assert_eq!(vm.commit(a + 0x1000, 0x2000, Protect::ReadWrite), Err(VmError::NotReserved { addr: a + 0x1000 }));
    assert_eq!(vm.commit(0x20_0000, 0x1000, Protect::ReadWrite), Err(VmError::NotReserved { addr: 0x20_0000 }));
    assert_eq!(vm.commit(a, 0, Protect::ReadWrite), Err(VmError::InvalidParameter));
    assert_eq!(vm.release(a + 0x1000), Err(VmError::NotAtBase { addr: a + 0x1000 }));
    vm.release(a).unwrap();
    assert_eq!(vm.query(a).unwrap().state, State::Free);
    assert_eq!(vm.host.prot(a), None, "released memory is unmapped");
}

#[test]
fn query_free_memory_and_out_of_range() {
    let mut vm = vm();
    vm.reserve(Some(0x10_0000), 0x1000, MemType::Image, Protect::ReadOnly).unwrap();
    let q = vm.query(0x8_0123).unwrap();
    assert_eq!(
        q,
        MemoryInfo {
            base: 0x8_0000,
            allocation_base: 0,
            allocation_protect: 0,
            region_size: 0x8_0000,
            state: State::Free,
            kind: None,
        }
    );
    let q = vm.query(0x10_0000).unwrap();
    assert_eq!((q.allocation_protect, q.kind), (PAGE_EXECUTE_WRITECOPY, Some(MemType::Image)));
    assert_eq!(vm.query(0x10_1000).unwrap().region_size, END - 0x10_1000);
    assert_eq!(vm.query(END), Err(VmError::OutOfRange { addr: END }));
    assert_eq!(vm.query(0), Err(VmError::OutOfRange { addr: 0 }));
}

#[test]
fn write_and_read_check_commit_and_protection() {
    let mut vm = vm();
    let a = vm.reserve(None, 0x3000, MemType::Private, Protect::ReadWrite).unwrap();
    assert_eq!(vm.write(a, &[1]), Err(VmError::NotCommitted { addr: a }));
    vm.commit(a, 0x1000, Protect::ExecuteRead).unwrap();
    assert_eq!(vm.write(a, &[1]), Err(VmError::AccessDenied { addr: a }));
    vm.commit(a + 0x1000, 0x1000, Protect::Execute).unwrap();
    let mut b = [0u8; 1];
    assert_eq!(vm.read(a + 0x1000, &mut b), Err(VmError::AccessDenied { addr: a + 0x1000 }));
    assert!(vm.read(a, &mut b).is_ok());
    assert_eq!(vm.write(a + 0x2fff, &[1, 2]), Err(VmError::NotReserved { addr: a + 0x2000 }));
}

#[test]
fn write_execute_pages_are_ordinary_protections() {
    let mut vm = vm();
    let a = vm.reserve(None, 0x3000, MemType::Private, Protect::ExecuteReadWrite).unwrap();
    assert_eq!(vm.query(a).unwrap().allocation_protect, PAGE_EXECUTE_READWRITE);
    vm.commit(a, 0x2000, Protect::ExecuteReadWrite).unwrap();
    vm.write(a, &[0xC3]).unwrap();
    let mut b = [0u8; 1];
    vm.read(a, &mut b).unwrap();
    assert_eq!(b, [0xC3]);
    assert_eq!(vm.protect(a, 0x1000, Protect::ExecuteRead), Ok(Protect::ExecuteReadWrite));
    assert_eq!(vm.write(a, &[0x90]), Err(VmError::AccessDenied { addr: a }), "read-execute is not writable");
    assert_eq!(vm.protect(a, 0x1000, Protect::ExecuteReadWrite), Ok(Protect::ExecuteRead));
    let q = vm.query(a).unwrap();
    assert_eq!((q.state, q.region_size), (State::Committed(Protect::ExecuteReadWrite), 0x2000));
    assert_eq!(vm.host.prot(a), Some(Some(Protect::ExecuteReadWrite)));
    assert_eq!(vm.host.protects.last(), Some(&(a, 0x1000, Protect::ExecuteReadWrite)));
}

#[test]
fn partial_release_splits_the_reservation() {
    let mut vm = vm();
    let a = vm.reserve(None, 0x4_0000, MemType::Private, Protect::ReadWrite).unwrap();
    vm.commit(a, 0x4_0000, Protect::ReadWrite).unwrap();
    vm.release_range(a + 0x1_0000, 0x1_0000).unwrap();
    assert_eq!(vm.query(a).unwrap().region_size, 0x1_0000, "the lower piece keeps its base");
    let q = vm.query(a + 0x1_0000).unwrap();
    assert_eq!((q.state, q.region_size), (State::Free, 0x1_0000));
    let q = vm.query(a + 0x2_8000).unwrap();
    assert_eq!((q.allocation_base, q.state), (a + 0x2_0000, State::Committed(Protect::ReadWrite)));
    assert_eq!(vm.host.prot(a + 0x1_0000), None, "the hole is unmapped");
    assert!(vm.contains_range(a, a + 0x1_0000));
    assert!(!vm.contains_range(a, a + 0x1_0001), "the hole is not guest memory any more");
    // The hole is a free granule again.
    assert_eq!(vm.reserve(Some(a + 0x1_0000), 0x1_0000, MemType::Private, Protect::ReadWrite).unwrap(), a + 0x1_0000);
    assert!(vm.contains_range(a, a + 0x4_0000), "adjacent reservations");
    assert_eq!(vm.release_range(a, 0x2_0000), Err(VmError::NotReserved { addr: a }));
    vm.release_range(a + 0x2_0000, 0x2_0000).unwrap();
    assert_eq!(vm.region_at(a + 0x2_0000), None);
    assert_eq!(vm.region_at(a + 0x1_0010), Some((a + 0x1_0000, 0x1_0000, MemType::Private)));
}

// ---- write watches (D730), on the mock host's written bits

/// The written pages of a watched reservation, as page indices.
fn written(vm: &mut Vm<MockHost>, a: u64, pages: u64, max: u64, reset: bool) -> Vec<u64> {
    let mut out = Vec::new();
    vm.written_pages(a, a + pages * 0x1000, max, reset, &mut out).unwrap();
    out.iter().map(|p| (p - a) / 0x1000).collect()
}

#[test]
fn a_watched_reservation_records_writes_through_commit_protect_and_decommit() {
    let mut vm = vm();
    let a = vm.reserve_watched(None, 0x1_0000, Protect::ReadWrite, false).unwrap();
    assert_eq!(vm.watched_region(a, a + 0x1_0000), Some((a, 0x1_0000)));
    assert_eq!(vm.watched_region(a + 0x1000, a + 0x2000), Some((a, 0x1_0000)), "a window of it");
    assert_eq!(vm.watched_region(a, a + 0x1_1000), None, "past its end");
    assert_eq!(written(&mut vm, a, 16, 0, false), Vec::<u64>::new(), "reserved pages are never written");
    // A plain commit inside it is watched (r1 `gw-va-after-ww-reserve-commit`).
    vm.commit(a, 0x8000, Protect::ReadWrite).unwrap();
    assert_eq!(written(&mut vm, a, 16, 0, false), Vec::<u64>::new(), "a commit writes nothing");
    for p in [5, 0, 3, 1] {
        vm.write(a + p * 0x1000 + 7, &[1]).unwrap();
    }
    assert_eq!(written(&mut vm, a, 16, 0, false), [0, 1, 3, 5]);
    // Protection changes keep the bits and report nothing.
    vm.protect(a + 0x1000, 0x2000, Protect::ReadOnly).unwrap();
    vm.protect(a + 0x6000, 0x1000, Protect::NoAccess).unwrap();
    assert_eq!(written(&mut vm, a, 16, 0, false), [0, 1, 3, 5]);
    // Decommit clears a page's bit (r1 `after-decommit-3`): the host's
    // decommit leaves it reading as written, so the VA manager protects it
    // again.
    vm.decommit(a + 0x3000, 0x1000).unwrap();
    assert_eq!(written(&mut vm, a, 16, 0, false), [0, 1, 5]);
    vm.commit(a + 0x3000, 0x1000, Protect::ReadWrite).unwrap();
    assert_eq!(written(&mut vm, a, 16, 0, false), [0, 1, 5], "a recommit reports nothing");
    // `max` and reset: only the pages returned.
    assert_eq!(written(&mut vm, a, 16, 2, true), [0, 1]);
    assert_eq!(written(&mut vm, a, 16, 0, true), [5]);
    assert_eq!(written(&mut vm, a, 16, 0, false), Vec::<u64>::new());
    // Out of a watched region: refused, and the host is not asked.
    let plain = vm.reserve(None, 0x1000, MemType::Private, Protect::ReadWrite).unwrap();
    let scans = vm.host.scans.len();
    let mut out = Vec::new();
    assert_eq!(vm.written_pages(plain, plain + 0x1000, 0, false, &mut out), Err(VmError::NotReserved { addr: plain }));
    assert_eq!(vm.written_pages(a, a + 0x1_1000, 0, false, &mut out), Err(VmError::NotReserved { addr: a }));
    assert_eq!(vm.host.scans.len(), scans);
    assert_eq!(vm.watched_region(plain, plain + 0x1000), None);
}

#[test]
fn reserve_and_commit_with_a_watch_and_release_ends_it() {
    let mut vm = vm();
    let a = vm.reserve_watched(None, 0x4_0000, Protect::ReadWrite, true).unwrap();
    assert_eq!(vm.query(a).unwrap().state, State::Committed(Protect::ReadWrite));
    assert_eq!(vm.host.watched.len(), 0x40, "every page of the reservation");
    vm.write(a + 0x1_0000, &[1]).unwrap();
    vm.write(a + 0x3_0000, &[1]).unwrap();
    // A partial release splits the region; both pieces stay watched.
    vm.release_range(a + 0x1_0000, 0x1_0000).unwrap();
    assert_eq!(vm.host.watched.len(), 0x30);
    assert_eq!(vm.watched_region(a, a + 0x1_0000), Some((a, 0x1_0000)));
    assert_eq!(vm.watched_region(a + 0x2_0000, a + 0x4_0000), Some((a + 0x2_0000, 0x2_0000)));
    assert_eq!(written(&mut vm, a + 0x2_0000, 0x20, 0, false), [0x10]);
    vm.release(a).unwrap();
    vm.release(a + 0x2_0000).unwrap();
    assert!(vm.host.watched.is_empty() && vm.host.written.is_empty());
    // The same range placed again later is not watched.
    let b = vm.reserve(Some(a), 0x1_0000, MemType::Private, Protect::ReadWrite).unwrap();
    assert_eq!(vm.watched_region(b, b + 0x1000), None);
    assert!(vm.host.watched.is_empty());
}

#[test]
fn reset_written_crosses_regions_and_skips_unwatched_ones() {
    let mut vm = vm();
    let a = vm.reserve_watched(Some(0x10_0000), 0x1_0000, Protect::ReadWrite, true).unwrap();
    let b = vm.reserve(Some(0x11_0000), 0x1_0000, MemType::Private, Protect::ReadWrite).unwrap();
    let c = vm.reserve_watched(Some(0x12_0000), 0x1_0000, Protect::ReadWrite, true).unwrap();
    vm.commit(b, 0x1_0000, Protect::ReadWrite).unwrap();
    for p in [a + 0xF000, b, c, c + 0x1000] {
        vm.write(p, &[1]).unwrap();
    }
    vm.reset_written(a + 0xF000, c + 0x1000).unwrap();
    assert_eq!(written(&mut vm, a, 16, 0, false), Vec::<u64>::new());
    assert_eq!(written(&mut vm, c, 16, 0, false), [1], "only the range given");
    assert!(vm.host.scans.iter().all(|&(s, _, _, _)| s != b), "the plain region is not scanned");
}

#[test]
fn a_failed_watch_maps_nothing() {
    let mut vm = vm();
    vm.host.no_write_watch = Some("no userfaultfd".into());
    assert_eq!(vm.write_watch_ready(), Err("no userfaultfd".into()));
    vm.host.no_write_watch = None;
    assert_eq!(vm.write_watch_ready(), Ok(()));
    // A registration that fails takes the new mapping with it: no region,
    // no host pages, and (an occupied range included) no retry elsewhere.
    for e in [HostError::Other("register".into()), HostError::Occupied] {
        vm.host.fail_watch = Some(e);
        assert!(matches!(vm.reserve_watched(None, 0x1_0000, Protect::ReadWrite, true), Err(VmError::Host(_))));
        assert_eq!(vm.regions().count(), 0);
        assert!(vm.host.pages.is_empty());
    }
}

// ---- page state as runs: queries see maximal runs of equal pages

/// `(base offset, size, state)` of each query from `a`'s first page to the
/// end of its reservation.
fn walk(vm: &Vm<MockHost>, a: u64) -> Vec<(u64, u64, State)> {
    let end = a + vm.region_at(a).unwrap().1;
    let mut out = Vec::new();
    let mut at = a;
    while at < end {
        let q = vm.query(at).unwrap();
        assert_eq!(q.allocation_base, a);
        out.push((q.base - a, q.region_size, q.state));
        at = q.base + q.region_size;
    }
    out
}

#[test]
fn runs_split_and_merge_through_commit_protect_and_decommit() {
    use State::{Committed as C, Reserved as R};
    let (rw, ro) = (Protect::ReadWrite, Protect::ReadOnly);
    let mut vm = vm();
    let a = vm.reserve(None, 0x10_000, MemType::Private, rw).unwrap();
    assert_eq!(walk(&vm, a), [(0, 0x10_000, R)]);
    // A commit in the middle splits the reservation in three.
    vm.commit(a + 0x4000, 0x4000, rw).unwrap();
    assert_eq!(walk(&vm, a), [(0, 0x4000, R), (0x4000, 0x4000, C(rw)), (0x8000, 0x8000, R)]);
    // A query inside a run reports from its page to the run's end.
    let q = vm.query(a + 0x5123).unwrap();
    assert_eq!((q.base, q.region_size), (a + 0x5000, 0x3000));
    // A protect in the middle of the committed run splits it again.
    assert_eq!(vm.protect(a + 0x5000, 0x2000, ro), Ok(rw));
    assert_eq!(
        walk(&vm, a),
        [
            (0, 0x4000, R),
            (0x4000, 0x1000, C(rw)),
            (0x5000, 0x2000, C(ro)),
            (0x7000, 0x1000, C(rw)),
            (0x8000, 0x8000, R)
        ]
    );
    // Protecting the middle run back makes it equal to both neighbours:
    // the three merge into one.
    assert_eq!(vm.protect(a + 0x5000, 0x2000, rw), Ok(ro));
    assert_eq!(walk(&vm, a), [(0, 0x4000, R), (0x4000, 0x4000, C(rw)), (0x8000, 0x8000, R)]);
    // Committing the gaps with the same protection merges everything.
    vm.commit(a, 0x4000, rw).unwrap();
    vm.commit(a + 0x8000, 0x8000, rw).unwrap();
    assert_eq!(walk(&vm, a), [(0, 0x10_000, C(rw))]);
    // A decommit across a run edge, then one that re-joins two reserved runs.
    vm.protect(a + 0x2000, 0x2000, ro).unwrap();
    vm.decommit(a + 0x3000, 0x2000).unwrap();
    assert_eq!(
        walk(&vm, a),
        [(0, 0x2000, C(rw)), (0x2000, 0x1000, C(ro)), (0x3000, 0x2000, R), (0x5000, 0xB000, C(rw))]
    );
    vm.decommit(a + 0x1000, 0x2000).unwrap();
    assert_eq!(walk(&vm, a), [(0, 0x1000, C(rw)), (0x1000, 0x4000, R), (0x5000, 0xB000, C(rw))]);
    // The first and the last page alone.
    vm.protect(a, 0x1000, ro).unwrap();
    vm.decommit(a + 0xF000, 0x1000).unwrap();
    assert_eq!(walk(&vm, a), [(0, 0x1000, C(ro)), (0x1000, 0x4000, R), (0x5000, 0xA000, C(rw)), (0xF000, 0x1000, R)]);
    // A protect over a reserved page names the first one, inside a run.
    assert_eq!(vm.protect(a, 0x3000, rw), Err(VmError::NotCommitted { addr: a + 0x1000 }));
    assert_eq!(vm.protect(a + 0x6000, 0xA000, rw), Err(VmError::NotCommitted { addr: a + 0xF000 }));
    // The failures changed nothing.
    assert_eq!(walk(&vm, a).len(), 4);
}

#[test]
fn region_info_counts_committed_runs() {
    let mut vm = vm();
    let a = vm.reserve(None, 0x20_000, MemType::Private, Protect::ReadWrite).unwrap();
    assert_eq!(vm.region_info(a + 0x1234).unwrap().committed, 0);
    vm.commit(a + 0x1000, 0x3000, Protect::ReadWrite).unwrap();
    vm.commit(a + 0x8000, 0x2000, Protect::ReadOnly).unwrap();
    vm.commit(a + 0xA000, 0x1000, Protect::ReadWrite).unwrap();
    let info = vm.region_info(a + 0x1F000).unwrap();
    assert_eq!((info.base, info.size, info.committed), (a, 0x20_000, 0x6000));
    vm.decommit(a + 0x2000, 0x7000).unwrap();
    assert_eq!(vm.region_info(a).unwrap().committed, 0x1000 + 0x1000 + 0x1000);
    vm.commit(a, 0x20_000, Protect::NoAccess).unwrap();
    assert_eq!(vm.region_info(a).unwrap().committed, 0x20_000);
}

#[test]
fn check_access_walks_runs_and_names_the_first_bad_page() {
    let mut vm = vm();
    let a = vm.reserve(None, 0x8000, MemType::Private, Protect::ReadWrite).unwrap();
    vm.commit(a, 0x3000, Protect::ReadWrite).unwrap();
    vm.commit(a + 0x3000, 0x2000, Protect::ReadOnly).unwrap();
    vm.commit(a + 0x6000, 0x2000, Protect::ReadWrite).unwrap();
    // A read across the read-write and read-only runs passes.
    let mut buf = vec![0u8; 0x3000];
    vm.read(a + 0x1800, &mut buf).unwrap();
    // A write across them stops at the first read-only page.
    assert_eq!(vm.write(a + 0x2ff0, &[1; 0x20]), Err(VmError::AccessDenied { addr: a + 0x3000 }));
    assert_eq!(vm.write(a + 0x4ff0, &[1; 0x20]), Err(VmError::AccessDenied { addr: a + 0x4000 }));
    // The reserved page between two committed runs.
    assert_eq!(vm.read(a + 0x4ff0, &mut buf[..0x1020]), Err(VmError::NotCommitted { addr: a + 0x5000 }));
    vm.write(a + 0x6ff0, &[7; 0x20]).unwrap();
    assert_eq!(vm.host.peek(a + 0x6ff0, 0x20), [7; 0x20]);
}

#[test]
fn partial_release_splits_the_runs() {
    use State::{Committed as C, Reserved as R};
    let (rw, ro) = (Protect::ReadWrite, Protect::ReadOnly);
    let mut vm = vm();
    let a = vm.reserve(None, 0x10_0000, MemType::Private, rw).unwrap();
    vm.commit(a + 0x1_0000, 0x4_0000, rw).unwrap();
    vm.protect(a + 0x2_0000, 0x1_0000, ro).unwrap();
    // The hole cuts the read-only run in two and starts the upper piece
    // inside a read-write run.
    vm.release_range(a + 0x2_8000, 0x1_0000).unwrap();
    assert_eq!(walk(&vm, a), [(0, 0x1_0000, R), (0x1_0000, 0x1_0000, C(rw)), (0x2_0000, 0x8000, C(ro))]);
    let up = a + 0x3_8000;
    assert_eq!(walk(&vm, up), [(0, 0x1_8000, C(rw)), (0x1_8000, 0xB_0000, R)]);
    assert_eq!(vm.region_info(a).unwrap().committed, 0x1_8000);
    assert_eq!(vm.region_info(up).unwrap().committed, 0x1_8000);
    // The pieces keep working as reservations of their own.
    vm.commit(up + 0x1_8000, 0xB_0000, rw).unwrap();
    assert_eq!(walk(&vm, up), [(0, 0xC_8000, C(rw))]);
    vm.release_range(a, 0x1_0000).unwrap();
    assert_eq!(walk(&vm, a + 0x1_0000), [(0, 0x1_0000, C(rw)), (0x1_0000, 0x8000, C(ro))]);
}

/// A host that only keeps no books, for reservations too large for the
/// mock's per-page store.
#[derive(Debug)]
struct NullHost;

impl Host for NullHost {
    type Source = ();
    fn source(_: std::sync::Arc<sys::mm::Backing>) {}
    fn source_is_anonymous(_: &()) -> bool {
        true
    }
    fn reserve(&mut self, _: u64, _: u64) -> Result<(), HostError> {
        Ok(())
    }
    fn map_view(&mut self, _: u64, _: u64, _: Protect, _: &(), _: u64, _: bool) -> Result<(), HostError> {
        Ok(())
    }
    fn sync_view(_: &(), _: u64, _: u64) -> Result<(), HostError> {
        Ok(())
    }
    fn protect(&mut self, _: u64, _: u64, _: Protect) -> Result<(), HostError> {
        Ok(())
    }
    fn decommit(&mut self, _: u64, _: u64) -> Result<(), HostError> {
        Ok(())
    }
    fn release(&mut self, _: u64, _: u64) -> Result<(), HostError> {
        Ok(())
    }
    fn write(&mut self, _: u64, _: &[u8]) -> Result<(), HostError> {
        Ok(())
    }
    fn read(&self, _: u64, _: &mut [u8]) -> Result<(), HostError> {
        Ok(())
    }
    fn write_watch_ready(&mut self) -> Result<(), String> {
        Ok(())
    }
    fn watch(&mut self, _: u64, _: u64) -> Result<(), HostError> {
        Ok(())
    }
    fn rewatch(&mut self, _: u64, _: u64) -> Result<(), HostError> {
        Ok(())
    }
    fn unwatch(&mut self, _: u64, _: u64) -> Result<(), HostError> {
        Ok(())
    }
    fn written(&mut self, _: u64, _: u64, _: u64, _: bool, _: &mut Vec<u64>) -> Result<(), HostError> {
        Ok(())
    }
}

#[test]
fn a_64_gib_reservation_is_runs_not_pages() {
    const GIB: u64 = 1 << 30;
    let mut vm = Vm::new(NullHost, START, 1 << 40);
    let a = vm.reserve(None, 64 * GIB, MemType::Private, Protect::ReadWrite).unwrap();
    let r = vm.regions.get(&a).unwrap();
    assert_eq!((r.pages.len, r.pages.runs.len()), (64 * GIB / PAGE_SIZE, 1));
    let q = vm.query(a + 40 * GIB).unwrap();
    assert_eq!((q.base, q.region_size, q.state), (a + 40 * GIB, 24 * GIB, State::Reserved));
    // A few committed pages deep inside.
    vm.commit(a + 32 * GIB, 0x3000, Protect::ReadWrite).unwrap();
    vm.commit(a + 48 * GIB + 0x1000, 0x1000, Protect::ReadOnly).unwrap();
    assert_eq!(vm.regions.get(&a).unwrap().pages.runs.len(), 5);
    let q = vm.query(a).unwrap();
    assert_eq!((q.region_size, q.state), (32 * GIB, State::Reserved));
    let q = vm.query(a + 32 * GIB + 0x1abc).unwrap();
    assert_eq!((q.base, q.region_size, q.state), (a + 32 * GIB + 0x1000, 0x2000, State::Committed(Protect::ReadWrite)));
    let q = vm.query(a + 32 * GIB + 0x3000).unwrap();
    assert_eq!((q.region_size, q.state), (16 * GIB - 0x2000, State::Reserved));
    let q = vm.query(a + 48 * GIB + 0x1000).unwrap();
    assert_eq!((q.region_size, q.state), (0x1000, State::Committed(Protect::ReadOnly)));
    let q = vm.query(a + 48 * GIB + 0x2000).unwrap();
    assert_eq!((q.region_size, q.state), (16 * GIB - 0x2000, State::Reserved));
    assert_eq!(vm.region_info(a).unwrap().committed, 0x4000);
    let mut b = [0u8; 2];
    assert_eq!(vm.read(a + 32 * GIB + 0x2fff, &mut b), Err(VmError::NotCommitted { addr: a + 32 * GIB + 0x3000 }));
    // Releasing a middle granule splits it into two run lists.
    vm.release_range(a + 32 * GIB + 0x1_0000, 0x1_0000).unwrap();
    let q = vm.query(a + 32 * GIB + 0x2_0000).unwrap();
    assert_eq!((q.allocation_base, q.region_size), (a + 32 * GIB + 0x2_0000, 16 * GIB + 0x1000 - 0x2_0000));
    assert_eq!(vm.region_info(a).unwrap().committed, 0x3000);
    assert_eq!(vm.region_info(a + 40 * GIB).unwrap().committed, 0x1000);
    // Decommitting everything leaves one run again.
    vm.decommit(a, 32 * GIB + 0x1_0000).unwrap();
    assert_eq!(vm.regions.get(&a).unwrap().pages.runs.len(), 1);
}

/// `Pages` against a plain per-page model, over deterministic pseudo-random
/// fills: the runs stay maximal and every answer matches the model.
#[test]
fn pages_match_a_per_page_model() {
    let states = [None, Some(Protect::ReadWrite), Some(Protect::ReadOnly), Some(Protect::NoAccess)];
    let mut seed = 0x9E37_79B9_7F4A_7C15u64;
    let mut next = move |n: u64| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed % n
    };
    let check = |pages: &Pages, model: &[Option<Protect>]| {
        assert_eq!(pages.len, model.len() as u64);
        assert_eq!(pages.runs[0].0, 0);
        assert!(pages.runs.windows(2).all(|w| w[0].0 < w[1].0 && w[0].1 != w[1].1), "{:?}", pages.runs);
        for i in 0..model.len() {
            let run = model[i..].iter().take_while(|&&p| p == model[i]).count() as u64;
            assert_eq!(pages.run_from(i as u64), (model[i], run), "page {i}");
        }
        assert_eq!(pages.committed(), model.iter().filter(|p| p.is_some()).count() as u64);
    };
    for len in [1u64, 2, 7, 40] {
        let mut pages = Pages::new(len, None);
        let mut model = vec![None; len as usize];
        for _ in 0..400 {
            let a = next(len);
            let b = a + 1 + next(len - a);
            let s = states[next(4) as usize];
            pages.fill(a, b, s);
            model[a as usize..b as usize].fill(s);
            check(&pages, &model);
            let (x, y) = (next(len), next(len));
            let (x, y) = (x.min(y), x.max(y) + 1);
            check(&pages.slice(x, y), &model[x as usize..y as usize]);
            let runs: Vec<_> = pages.runs_in(x, y).collect();
            assert_eq!(runs.first().map(|r| r.0), Some(x));
            assert_eq!(runs.last().map(|r| r.1), Some(y));
            for (f, e, s) in runs {
                assert!(model[f as usize..e as usize].iter().all(|&p| p == s));
            }
        }
        let from = Pages::from_states(model.iter().copied());
        assert_eq!(from.runs, pages.runs);
    }
}

/// Three pages of a file, page `i` filled with `i + 1`.
fn three_pages() -> crate::testing::MockSource {
    let b = sys::mm::Backing::anonymous(0x3000).unwrap();
    for i in 0..3u8 {
        b.write_at(i as u64 * PAGE_SIZE, &[i + 1; PAGE_SIZE as usize]).unwrap();
    }
    MockHost::source(std::sync::Arc::new(b))
}

/// D1064: the pieces, the patches and the zero pages, each with its final
/// protection, as committing and writing the image gives.
#[test]
fn an_image_mapped_from_its_file_has_its_pages_protections_and_patches() {
    use Protect::{ExecuteRead, ReadOnly, WriteCopy};
    let (mut vm, source) = (vm(), three_pages());
    let base = vm.reserve(None, 0x5000, MemType::Image, ReadOnly).unwrap();
    let pages = [ReadOnly, ExecuteRead, ReadOnly, WriteCopy, WriteCopy];
    let pieces = [(0, 0, 0x1000), (0x1000, 0x1000, 0x1000), (0x2000, 0x2000, 0x1000)];
    let patches = [(0x2008, vec![0xAA; 8]), (0x3FFC, vec![0xBB; 8])];
    vm.map_image_file(base, &pages, &pieces, &patches, &source).unwrap();
    for (i, p) in pages.iter().enumerate() {
        let at = base + i as u64 * PAGE_SIZE;
        assert_eq!(vm.host.prot(at), Some(Some(*p)), "page {i}");
        assert_eq!(vm.query(at).unwrap().state, State::Committed(*p), "page {i}");
    }
    assert_eq!(vm.query(base).unwrap().kind, Some(MemType::Image));
    assert_eq!((vm.host.peek(base, 1), vm.host.peek(base + 0x1000, 1)), (vec![1], vec![2]));
    assert_eq!(vm.host.peek(base + 0x2007, 10), [&[3][..], &[0xAA; 8], &[3]].concat());
    assert_eq!(vm.host.peek(base + 0x3FFB, 10), [&[0][..], &[0xBB; 8], &[0]].concat());
    assert_eq!(vm.host.views[0].2, ExecuteRead, "the executable part is mapped first");
    vm.release(base).unwrap();
}

#[test]
fn an_image_the_host_does_not_map_can_still_be_committed() {
    use Protect::{ExecuteRead, ReadOnly};
    let (mut vm, source) = (vm(), three_pages());
    let base = vm.reserve(None, 0x2000, MemType::Image, ReadOnly).unwrap();
    let (pages, pieces) = ([ReadOnly, ExecuteRead], [(0, 0, 0x2000)]);
    let refused = Err(VmError::AccessDenied { addr: base });
    vm.host.fail_map = Some(HostError::Denied);
    assert_eq!(vm.map_image_file(base, &pages, &pieces, &[], &source), refused);
    // No page is made writable and executable to patch it.
    assert_eq!(vm.map_image_file(base, &pages, &pieces, &[(0x1000, vec![1])], &source), refused);
    // Pieces and patches outside the image, or off the pages.
    for (pieces, patches) in [
        (vec![(0x1000, 0, 0x2000)], vec![]),
        (vec![(0, 0x200, 0x1000)], vec![]),
        (vec![(0, 0, 0x800)], vec![]),
        (vec![(0, 0, 0)], vec![]),
        (vec![], vec![(0x1FFF, vec![0; 2])]),
        (vec![], vec![(u64::MAX, vec![0; 2])]),
    ] {
        let r = vm.map_image_file(base, &pages, &pieces, &patches, &source);
        assert_eq!(r, Err(VmError::InvalidParameter), "{pieces:x?} {patches:x?}");
    }
    assert_eq!(vm.query(base).unwrap().state, State::Reserved);
    vm.commit(base, 0x2000, ReadOnly).unwrap();
}

/// Lightweight host double for huge reservations (e.g. 4 GiB) without
/// allocating per-page backing vectors.
#[derive(Default)]
struct RangeHost {
    occupied: Vec<Range<u64>>,
    attempts: usize,
    /// How often a search asked what is in the way.
    asked: std::cell::Cell<usize>,
}

impl Host for RangeHost {
    type Source = ();
    fn source(_: std::sync::Arc<sys::mm::Backing>) {}
    fn source_is_anonymous(_: &()) -> bool {
        true
    }
    fn reserve(&mut self, addr: u64, len: u64) -> Result<(), HostError> {
        self.attempts += 1;
        let end = addr + len;
        if self.occupied.iter().any(|r| r.start < end && addr < r.end) {
            return Err(HostError::Occupied);
        }
        Ok(())
    }
    fn conflict_end(&self, addr: u64, len: u64) -> Option<u64> {
        self.asked.set(self.asked.get() + 1);
        let end = addr.saturating_add(len);
        self.occupied.iter().filter(|r| r.start < end && addr < r.end).map(|r| r.end).max()
    }
    fn map_view(&mut self, addr: u64, len: u64, _: Protect, _: &(), _: u64, _: bool) -> Result<(), HostError> {
        self.reserve(addr, len)
    }
    fn sync_view(_: &(), _: u64, _: u64) -> Result<(), HostError> {
        Ok(())
    }
    fn protect(&mut self, _: u64, _: u64, _: Protect) -> Result<(), HostError> {
        Ok(())
    }
    fn decommit(&mut self, _: u64, _: u64) -> Result<(), HostError> {
        Ok(())
    }
    fn release(&mut self, _: u64, _: u64) -> Result<(), HostError> {
        Ok(())
    }
    fn write(&mut self, _: u64, _: &[u8]) -> Result<(), HostError> {
        Ok(())
    }
    fn read(&self, _: u64, _: &mut [u8]) -> Result<(), HostError> {
        Ok(())
    }
    fn write_watch_ready(&mut self) -> Result<(), String> {
        Ok(())
    }
    fn watch(&mut self, _: u64, _: u64) -> Result<(), HostError> {
        Ok(())
    }
    fn rewatch(&mut self, _: u64, _: u64) -> Result<(), HostError> {
        Ok(())
    }
    fn unwatch(&mut self, _: u64, _: u64) -> Result<(), HostError> {
        Ok(())
    }
    fn written(&mut self, _: u64, _: u64, _: u64, _: bool, _: &mut Vec<u64>) -> Result<(), HostError> {
        Ok(())
    }
}

#[test]
fn large_allocation_jumps_past_distant_host_mapping() {
    let mut host = RangeHost::default();
    // A host mapping 512 MiB into the guest range (well beyond 1024 * 64 KiB
    // = 64 MiB of granule-by-granule retries) and another at 2 GiB + 4 KiB.
    host.occupied.push(0x2000_0000..0x2010_0000);
    host.occupied.push(0x8000_0000..0x8000_1000);
    let mut vm = Vm::new(host, 0x1_0000, 0x10_0000_0000);
    let gib4 = 0x1_0000_0000;
    let base = vm.reserve(None, gib4, MemType::Private, Protect::ReadWrite).unwrap();
    // Straight past the highest overlapping mapping (rounded up to 64 KiB).
    assert_eq!(base, 0x8001_0000);
    assert_eq!((vm.host().attempts, vm.host().asked.get()), (2, 1));

    // Same for reserve_in with an explicit 2 MiB alignment, the host mapping
    // 3 GiB past the first candidate.
    let align = 0x20_0000;
    vm.host_mut_for_tests().occupied.push(0x2_4020_0000..0x2_4020_1000);
    let base2 = vm.reserve_in((0x10_0000, 0x10_0000_0000, align), gib4, Protect::ReadWrite, None).unwrap();
    assert_eq!(base2, 0x2_4040_0000);
    assert_eq!(vm.host().asked.get(), 2);

    // And for map_view when a host mapping sits far inside the window.
    let mut host = RangeHost::default();
    host.occupied.push(0x3000_0000..0x3000_2000);
    let mut vm = Vm::new(host, 0x1_0000, 0x10_0000_0000);
    let (vbase, _) = vm.map_view(None, gib4, Protect::ReadOnly, (), 0, false).unwrap();
    assert_eq!(vbase, 0x3001_0000);
    assert_eq!((vm.host().attempts, vm.host().asked.get()), (2, 1));
}

/// Every search starts from the bottom, so a small host mapping there is met
/// by each of them: one refused candidate and one question pass it.
#[test]
fn every_search_passes_a_low_host_mapping_in_one_jump() {
    let mut host = RangeHost::default();
    host.occupied.push(0x10_0000..0x20_0000);
    let mut vm = Vm::new(host, 0x10_0000, 0x10_0000_0000);
    for i in 0..100 {
        let base = vm.reserve(None, 0x1_0000, MemType::Private, Protect::ReadWrite).unwrap();
        assert_eq!(base, 0x20_0000 + i * 0x1_0000);
    }
    assert_eq!((vm.host().attempts, vm.host().asked.get()), (100 * 2, 100));
}

#[test]
fn an_i386_process_places_below_its_32_bit_limit() {
    let mut vm = vm();
    vm.set_limit32(0x40_0000);
    assert_eq!(vm.limit32(), Some(0x40_0000));
    let a = vm.reserve(None, 0x20_0000, MemType::Private, Protect::ReadWrite).unwrap();
    assert!(a + 0x20_0000 <= 0x40_0000);
    // Only what is left below the limit can be placed; an explicit address
    // above it is the caller's (D1106).
    assert_eq!(
        vm.reserve(None, 0x40_0000, MemType::Private, Protect::ReadWrite),
        Err(VmError::NoMemory { size: 0x40_0000 })
    );
    assert_eq!(vm.reserve(Some(0x80_0000), 0x1_0000, MemType::Private, Protect::ReadWrite), Ok(0x80_0000));
}
