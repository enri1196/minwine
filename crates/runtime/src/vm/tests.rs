use super::*;
use crate::testing::MockHost;

const START: u64 = 0x1_0000;
const END: u64 = 0x1_0000_0000;

fn vm() -> Vm<MockHost> {
    Vm::new(MockHost::default(), START, END)
}

#[test]
fn protect_values_round_trip_and_refuse_write_execute() {
    for p in [
        Protect::NoAccess,
        Protect::ReadOnly,
        Protect::ReadWrite,
        Protect::WriteCopy,
        Protect::Execute,
        Protect::ExecuteRead,
    ] {
        assert_eq!(Protect::from_win32(p.to_win32()), Ok(p));
        assert!(!(p.writable() && p.executable()));
    }
    assert_eq!(Protect::from_win32(PAGE_EXECUTE_READWRITE), Err(VmError::WriteExecute));
    assert_eq!(Protect::from_win32(PAGE_EXECUTE_WRITECOPY), Err(VmError::WriteExecute));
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
fn nothing_is_ever_mapped_write_execute() {
    let mut vm = vm();
    let a = vm.reserve(None, 0x2000, MemType::Image, Protect::ReadOnly).unwrap();
    vm.commit(a, 0x2000, Protect::ReadWrite).unwrap();
    vm.protect(a, 0x1000, Protect::ExecuteRead).unwrap();
    assert!(vm.host.protects.iter().all(|(_, _, p)| !(p.writable() && p.executable())));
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
