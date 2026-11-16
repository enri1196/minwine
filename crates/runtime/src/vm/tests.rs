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
