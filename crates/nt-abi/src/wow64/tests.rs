use super::*;
use guest_mem::VecMemory;
use nt_types::Handle;

const SCRATCH: u64 = 0x1_0000;
const IOSB32: u64 = 0x2_0000;
const BUF: u64 = 0x3_0000;

fn mem() -> VecMemory {
    let m = VecMemory::new();
    m.map(SCRATCH, 16);
    m.map(IOSB32, 8);
    m.map_bytes(BUF, b"hello");
    m
}

fn write_call(iosb: u64) -> RawCall {
    RawCall::new(Sysno::NtWriteFile, &[Handle::STD_OUTPUT.0, 0, 0, 0, iosb, BUF, 5, 0, 0])
}

fn rd(m: &VecMemory, at: u64, n: usize) -> Vec<u8> {
    let mut b = vec![0u8; n];
    m.read(at, &mut b).unwrap();
    b
}

#[test]
fn calls_are_same_converted_or_not_implemented() {
    assert_eq!(kind(Sysno::NtTerminateProcess), Kind32::Same);
    assert_eq!(kind(Sysno::MinwineLog), Kind32::Same);
    assert_eq!(kind(Sysno::NtWriteFile), Kind32::Native32);
    assert_eq!(kind(Sysno::NtReadFile), Kind32::Native32);
    // A call with pointer-sized fields in what it points at, not converted.
    assert_eq!(kind(Sysno::NtQueryInformationProcess), Kind32::NoneYet);
    let m = mem();
    let c = RawCall::new(Sysno::NtQueryInformationProcess, &[Handle::CURRENT_PROCESS.0, 0, 0, 0, 0]);
    assert_eq!(translate(Sysno::NtQueryInformationProcess, &c, SCRATCH, &m), Err(NtStatus::NOT_IMPLEMENTED));
    let c = RawCall::new(Sysno::NtTerminateProcess, &[Handle::CURRENT_PROCESS.0, 7]);
    assert_eq!(translate(Sysno::NtTerminateProcess, &c, SCRATCH, &m), Ok(Translated { call: c, fixup: None }));
}

#[test]
fn a_synchronous_write_uses_the_scratch_block_and_copies_out_8_bytes() {
    let m = mem();
    let t = translate(Sysno::NtWriteFile, &write_call(IOSB32), SCRATCH, &m).unwrap();
    assert_eq!(t.call.args[4], SCRATCH);
    assert_eq!(t.call.args[5..7], [BUF, 5]);
    assert_eq!(rd(&m, SCRATCH, 8), u64::MAX.to_le_bytes());
    // The 64-bit handler's IO_STATUS_BLOCK: status zero-extended, then the
    // count.
    m.write(SCRATCH, &0u64.to_le_bytes()).unwrap();
    m.write(SCRATCH + 8, &5u64.to_le_bytes()).unwrap();
    assert_eq!(finish(t.fixup, NtStatus::SUCCESS, &m), NtStatus::SUCCESS);
    assert_eq!(rd(&m, IOSB32, 8), [0, 0, 0, 0, 5, 0, 0, 0]);
}

#[test]
fn an_unwritten_status_block_is_left_alone() {
    let m = mem();
    m.write(IOSB32, &[0xAA; 8]).unwrap();
    let t = translate(Sysno::NtWriteFile, &write_call(IOSB32), SCRATCH, &m).unwrap();
    // The handler refused the call before writing anything.
    assert_eq!(finish(t.fixup, NtStatus::INVALID_HANDLE, &m), NtStatus::INVALID_HANDLE);
    assert_eq!(rd(&m, IOSB32, 8), [0xAA; 8]);
}

#[test]
fn bad_status_block_pointers_get_windows_statuses() {
    let m = mem();
    assert_eq!(translate(Sysno::NtWriteFile, &write_call(0), SCRATCH, &m), Err(NtStatus::ACCESS_VIOLATION));
    assert_eq!(
        translate(Sysno::NtWriteFile, &write_call(IOSB32 + 2), SCRATCH, &m),
        Err(NtStatus::DATATYPE_MISALIGNMENT)
    );
    // A 4-aligned block is enough on x86.
    assert!(translate(Sysno::NtWriteFile, &write_call(IOSB32 + 4), SCRATCH, &m).is_ok());
    // Unmapped: the operation happens, the caller gets an access
    // violation for the block, as a 64-bit caller does.
    let t = translate(Sysno::NtWriteFile, &write_call(0x7000_0000), SCRATCH, &m).unwrap();
    m.write(SCRATCH, &0u64.to_le_bytes()).unwrap();
    assert_eq!(finish(t.fixup, NtStatus::SUCCESS, &m), NtStatus::ACCESS_VIOLATION);
    // No scratch block (a thread without its TEB64 mapped): refused before
    // anything happens.
    assert_eq!(translate(Sysno::NtWriteFile, &write_call(IOSB32), 0x7100_0000, &m), Err(NtStatus::ACCESS_VIOLATION));
}

#[test]
fn asynchronous_transfers_are_not_converted_yet() {
    let m = mem();
    for (i, v) in [(1, 0x44), (2, 0x40_1000), (3, 0x30_0000)] {
        let mut c = write_call(IOSB32);
        c.args[i] = v;
        assert_eq!(translate(Sysno::NtWriteFile, &c, SCRATCH, &m), Err(NtStatus::NOT_IMPLEMENTED), "arg {i}");
    }
}

#[test]
fn a_huge_information_value_keeps_its_low_32_bits() {
    let m = mem();
    let t = translate(Sysno::NtReadFile, &write_call(IOSB32), SCRATCH, &m).unwrap();
    m.write(SCRATCH, &0x8000_0005u64.to_le_bytes()).unwrap();
    m.write(SCRATCH + 8, &0x1_0000_0010u64.to_le_bytes()).unwrap();
    assert_eq!(finish(t.fixup, NtStatus(0x8000_0005), &m), NtStatus(0x8000_0005));
    assert_eq!(rd(&m, IOSB32, 8), [5, 0, 0, 0x80, 0x10, 0, 0, 0]);
}
