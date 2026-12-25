//! The debug object calls of D1326, decoded.

use super::*;
use crate::debug::DebugRequest;
use nt_types::abi::Context32;

fn debug(nr: Sysno, args: &[u64], m: &VecMemory) -> Result<DebugRequest, NtStatus> {
    d(RawCall::new(nr, args), m).map(|r| match r {
        NtRequest::Debug(b) => b,
        r => panic!("{r:?}"),
    })
}

const FAR: u64 = 0x7000_0000;

#[test]
fn a_debug_object_is_made_with_known_flags() {
    let m = mem();
    let create = |out: u64, oa: u64, flags: u64| debug(Sysno::NtCreateDebugObject, &[out, 0x1F_000F, oa, flags], &m);
    for (flags, kill) in [(0, false), (1, true)] {
        let want = DebugRequest::Create {
            handle_out: GuestPtr::new(OUT),
            access: 0x1F_000F,
            object: None,
            kill_on_close: kill,
        };
        assert_eq!(create(OUT, 0, flags), Ok(want));
    }
    for (out, oa, flags, want) in [
        (0, 0, 0, NtStatus::ACCESS_VIOLATION),
        (OUT + 4, 0, 0, NtStatus::DATATYPE_MISALIGNMENT),
        (OUT, 0, 2, NtStatus::INVALID_PARAMETER),
        (OUT, FAR, 0, NtStatus::ACCESS_VIOLATION),
    ] {
        assert_eq!(create(out, oa, flags), Err(want), "{out:x} {oa:x} {flags}");
    }
}

#[test]
fn continuing_and_waiting_read_their_pointers() {
    let m = mem();
    m.write(OUT, &[8u64.to_le_bytes(), 12u64.to_le_bytes()].concat()).unwrap();
    let go_on = |id: u64| debug(Sysno::NtDebugContinue, &[4, id, 0x1_0002], &m);
    let want = DebugRequest::Continue { debug: Handle(4), process_id: 8, thread_id: 12, status: NtStatus(0x1_0002) };
    assert_eq!(go_on(OUT), Ok(want));
    assert_eq!(go_on(0), Err(NtStatus::ACCESS_VIOLATION));
    assert_eq!(go_on(FAR), Err(NtStatus::ACCESS_VIOLATION));
    assert_eq!(go_on(OUT + 2), Err(NtStatus::DATATYPE_MISALIGNMENT));

    let wait = |timeout: u64, out: u64| debug(Sysno::NtWaitForDebugEvent, &[4, 0x101, timeout, out], &m);
    let of = |timeout| DebugRequest::Wait { debug: Handle(4), alertable: true, timeout, out: GuestPtr::new(OUT) };
    assert_eq!(wait(0, OUT), Ok(of(None)));
    assert_eq!(wait(OFF, OUT), Ok(of(Some(-1))));
    assert_eq!(wait(FAR, OUT), Err(NtStatus::ACCESS_VIOLATION));
    assert_eq!(wait(0, 0), Err(NtStatus::ACCESS_VIOLATION));
    assert_eq!(wait(0, OUT + 4), Err(NtStatus::DATATYPE_MISALIGNMENT));
}

#[test]
fn the_kill_flag_is_the_one_class() {
    let m = mem();
    let set = |class: u64, p: u64, length: u64, ret: u64| {
        debug(Sysno::NtSetInformationDebugObject, &[4, class, p, length, ret], &m)
    };
    m.write_u32(OUT, 1).unwrap();
    assert_eq!(set(1, OUT, 4, 0), Ok(DebugRequest::KillOnClose { debug: Handle(4), kill: true }));
    m.write_u32(OUT, 0).unwrap();
    assert_eq!(set(1, OUT, 4, 0), Ok(DebugRequest::KillOnClose { debug: Handle(4), kill: false }));
    m.write_u32(OUT, 2).unwrap();
    assert_eq!(set(1, OUT, 4, 0), Err(NtStatus::INVALID_PARAMETER));
    assert_eq!(set(0, OUT, 4, 0), Err(NtStatus::INVALID_PARAMETER));
    assert_eq!(set(1, 0, 4, 0), Err(NtStatus::ACCESS_VIOLATION));
    assert_eq!(set(1, OUT, 8, OUT + 8), Err(NtStatus::INFO_LENGTH_MISMATCH));
    assert_eq!(m.read_u32(OUT + 8), Ok(4));
    assert_eq!(set(1, OUT, 8, FAR), Err(NtStatus::ACCESS_VIOLATION));
}

#[test]
fn a_wow64_context_has_its_size_and_flags() {
    let m = mem();
    m.map(BUF + 0x1000, 0x1000);
    let at = BUF + 0x1000;
    let class = u64::from(nt_types::sync::thread::WOW64_CONTEXT);
    let size = Context32::SIZE as u64;
    let get = |p: u64, n: u64, ret: u64| debug(Sysno::NtQueryInformationThread, &[4, class, p, n, ret], &m);
    m.write_u32(at, 0x1_0003).unwrap();
    let Ok(DebugRequest::GetContext32 { thread: Handle(4), given, return_length: None, .. }) = get(at, size, 0) else {
        panic!()
    };
    assert_ne!(given.context_flags, 0);
    assert_eq!(get(at, size - 1, 0), Err(NtStatus::INFO_LENGTH_MISMATCH));
    assert_eq!(get(at + 2, size, 0), Err(NtStatus::DATATYPE_MISALIGNMENT));
    assert_eq!(get(0, size, 0), Err(NtStatus::ACCESS_VIOLATION));
    assert_eq!(get(FAR, size, 0), Err(NtStatus::ACCESS_VIOLATION));
    let set = debug(Sysno::NtSetInformationThread, &[4, class, at, size], &m);
    assert!(matches!(set, Ok(DebugRequest::SetContext32 { thread: Handle(4), .. })));
    // The x64 CONTEXT's flags are not this one's.
    m.write_u32(at, 0x10_0003).unwrap();
    assert_eq!(get(at, size, 0), Err(NtStatus::INVALID_PARAMETER));
}

/// The x86 forms: a `CLIENT_ID` of 32-bit words, a 4-byte handle.
#[test]
fn a_32_bit_debugger_has_its_own_pointers() {
    let m = mem();
    m.write(OUT, &[8u32.to_le_bytes(), 12u32.to_le_bytes()].concat()).unwrap();
    let call = RawCall::new(Sysno::NtDebugContinue, &[4, OUT, 0x1_0002]);
    let Ok(NtRequest::Debug(r)) = d32(call, &m) else { panic!() };
    let want = DebugRequest::Continue { debug: Handle(4), process_id: 8, thread_id: 12, status: NtStatus(0x1_0002) };
    assert_eq!(r, want);
}
