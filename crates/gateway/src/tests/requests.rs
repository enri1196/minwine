//! Read and write requests through the gateway (M9 Task 09, D255): the
//! publication runs under the NT-layer lock with the gateway's guarded
//! copies, so a copy fault is seen before any notification.
use super::*;
use nt_layer::Object;
use nt_layer::sync::SyncBackend;

const HANDLE_OUT: u64 = OA + 0x180;
const EVENT_OUT: u64 = OA + 0x188;
const ROUTINE: u64 = 0x7000_1000;
/// Not mapped: decode cannot tell, publication faults.
const UNMAPPED: u64 = 0x7000_0000;

fn status(gw: &InProcessGateway, c: RawCall) -> NtStatus {
    match gw.call(CTX, &c) {
        Completion::Return(s) => s,
        other => panic!("{other:?}"),
    }
}

fn open(gw: &InProcessGateway, mem: &VecMemory, name: &str) -> Handle {
    let name: Vec<u8> = name.encode_utf16().flat_map(u16::to_le_bytes).collect();
    mem.write_u32(OA, oa::SIZE as u32).unwrap();
    mem.write_u64(OA + oa::OBJECT_NAME as u64, OA + 0x80).unwrap();
    mem.write(OA + 0x80, &(name.len() as u16).to_le_bytes()).unwrap();
    mem.write(OA + 0x82, &(name.len() as u16).to_le_bytes()).unwrap();
    mem.write_u64(OA + 0x88, OA + 0x100).unwrap();
    mem.write(OA + 0x100, &name).unwrap();
    let c = RawCall::new(Sysno::NtCreateFile, &[HANDLE_OUT, 0xC010_0000, OA, IOSB, 0, 0, 7, 1, 0x20, 0, 0]);
    assert_eq!(status(gw, c), NtStatus::SUCCESS);
    Handle(mem.read_u64(HANDLE_OUT).unwrap())
}

fn event(gw: &InProcessGateway, mem: &VecMemory) -> Handle {
    let c = RawCall::new(Sysno::NtCreateEvent, &[EVENT_OUT, 0x1F_0003, 0, 0, 0]);
    assert_eq!(status(gw, c), NtStatus::SUCCESS);
    Handle(mem.read_u64(EVENT_OUT).unwrap())
}

fn signaled(gw: &InProcessGateway, e: Handle) -> bool {
    gw.with_nt_layer(|nt| match nt.handles().get(e).map(|x| x.object.clone()) {
        Ok(Object::Sync(s)) => nt.engine().read_event(&s.obj).unwrap().1,
        other => panic!("{other:?}"),
    })
}

#[test]
fn a_read_publishes_data_iosb_event_and_apc_through_guest_memory() {
    let (gw, mem, _, dir) = setup("requests");
    std::fs::write(dir.join("f"), b"file data").unwrap();
    let f = open(&gw, &mem, r"\??\C:\work\f");
    let e = event(&gw, &mem);
    let read = RawCall::new(Sysno::NtReadFile, &[f.0, e.0, ROUTINE, 0x55, IOSB, BUF, 4, 0, 0]);
    assert_eq!(status(&gw, read), NtStatus::SUCCESS);
    assert_eq!(mem.read_vec(BUF, 4).unwrap(), b"file");
    assert_eq!((mem.read_u32(IOSB).unwrap(), mem.read_u64(IOSB + 8).unwrap()), (0, 4));
    assert!(signaled(&gw, e));
    let apc = gw.with_nt_layer(|nt| nt.next_user_apc(&CTX)).expect("queued on the caller");
    assert_eq!((apc.routine, apc.context, apc.argument1, apc.argument2), (ROUTINE, 0x55, IOSB, 0));
    assert!(gw.with_nt_layer(|nt| nt.requests().is_empty()));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_copy_fault_at_publication_writes_no_iosb_and_notifies_nothing() {
    let (gw, mem, _, dir) = setup("requests-fault");
    std::fs::write(dir.join("f"), b"file data").unwrap();
    let f = open(&gw, &mem, r"\??\C:\work\f");
    let e = event(&gw, &mem);
    mem.write(IOSB, &[0xCC; 16]).unwrap();
    let read = RawCall::new(Sysno::NtReadFile, &[f.0, e.0, ROUTINE, 0x55, IOSB, UNMAPPED, 4, 0, 0]);
    assert_eq!(status(&gw, read), NtStatus::ACCESS_VIOLATION);
    assert_eq!(mem.read_vec(IOSB, 16).unwrap(), [0xCC; 16], "no IOSB after the data fault (D45)");
    assert!(!signaled(&gw, e), "an access violation signals nothing");
    assert!(gw.with_nt_layer(|nt| nt.next_user_apc(&CTX)).is_none());
    assert!(gw.with_nt_layer(|nt| nt.requests().is_empty()), "the request retired");
    // The data was consumed (D45): the next read starts after it.
    let read = RawCall::new(Sysno::NtReadFile, &[f.0, 0, 0, 0, IOSB, BUF, 5, 0, 0]);
    assert_eq!(status(&gw, read), NtStatus::SUCCESS);
    assert_eq!(mem.read_vec(BUF, 5).unwrap(), b" data");
    std::fs::remove_dir_all(dir).unwrap();
}
