//! Decoder tests against mock memory, including malicious arguments
//! (plan §6: null, huge length, faults, wrong argc, unknown numbers).

use super::*;
use guest_mem::VecMemory;

const BUF: u64 = 0x10_000;
const IOSB: u64 = 0x20_000;
const OFF: u64 = 0x30_000;

fn mem() -> VecMemory {
    let m = VecMemory::new();
    m.map_bytes(BUF, b"hello, world");
    m.map(IOSB, 16);
    m.map_bytes(OFF, &(-1i64).to_le_bytes());
    m
}

fn write_call(buf: u64, len: u64, iosb: u64) -> RawCall {
    RawCall::new(Sysno::NtWriteFile, &[0x10, 0, 0, 0, iosb, buf, len, 0, 0])
}

#[test]
fn write_file_copies_data_in() {
    let m = mem();
    let req = decode(&write_call(BUF, 5, IOSB), &m, &Limits::default()).unwrap();
    assert_eq!(
        req,
        NtRequest::WriteFile {
            file: Handle(0x10),
            io_status: GuestPtr::new(IOSB),
            data: b"hello".to_vec(),
            byte_offset: None,
            key: None,
        }
    );
}

#[test]
fn write_file_reads_optional_byte_offset() {
    let m = mem();
    let mut c = write_call(BUF, 1, IOSB);
    c.args[7] = OFF;
    match decode(&c, &m, &Limits::default()).unwrap() {
        NtRequest::WriteFile { byte_offset, .. } => assert_eq!(byte_offset, Some(-1)),
        other => panic!("{other:?}"),
    }
}

#[test]
fn length_upper_bits_are_ignored() {
    // ULONG argument: the upper 32 bits of the register are undefined.
    let m = mem();
    let req = decode(&write_call(BUF, 0xFFFF_FFFF_0000_0002, IOSB), &m, &Limits::default()).unwrap();
    match req {
        NtRequest::WriteFile { data, .. } => assert_eq!(data, b"he"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn malicious_arguments_fail_closed() {
    let m = mem();
    let l = Limits { max_io_len: 1024 };
    let d = |c: RawCall| decode(&c, &m, &l).unwrap_err();

    // Null buffer with a length.
    assert_eq!(d(write_call(0, 4, IOSB)), NtStatus::ACCESS_VIOLATION);
    // Buffer runs past the mapping.
    assert_eq!(d(write_call(BUF, 13, IOSB)), NtStatus::ACCESS_VIOLATION);
    // Unmapped buffer.
    assert_eq!(d(write_call(0xdead_0000, 4, IOSB)), NtStatus::ACCESS_VIOLATION);
    // Wrapping buffer.
    assert_eq!(d(write_call(u64::MAX - 1, 4, IOSB)), NtStatus::ACCESS_VIOLATION);
    // Huge length is bounded before any copy.
    assert_eq!(d(write_call(BUF, 1025, IOSB)), NtStatus::INVALID_PARAMETER);
    // Null IO_STATUS_BLOCK.
    assert_eq!(d(write_call(BUF, 4, 0)), NtStatus::ACCESS_VIOLATION);
    // Unmapped byte-offset pointer.
    let mut c = write_call(BUF, 4, IOSB);
    c.args[7] = 0x1;
    assert_eq!(d(c), NtStatus::ACCESS_VIOLATION);
    // Event and APC are not supported.
    let mut c = write_call(BUF, 4, IOSB);
    c.args[1] = 0x44;
    assert_eq!(d(c), NtStatus::NOT_SUPPORTED);
    let mut c = write_call(BUF, 4, IOSB);
    c.args[2] = 0x1234;
    assert_eq!(d(c), NtStatus::NOT_SUPPORTED);
}

#[test]
fn call_shape_errors() {
    let m = mem();
    let l = Limits::default();
    // Unknown number.
    let c = RawCall { nr: 9999, argc: 0, args: [0; 16] };
    assert_eq!(decode(&c, &m, &l).unwrap_err(), NtStatus::NOT_IMPLEMENTED);
    // Wrong argc.
    let mut c = write_call(BUF, 1, IOSB);
    c.argc = 8;
    assert_eq!(decode(&c, &m, &l).unwrap_err(), NtStatus::INVALID_PARAMETER);
    // Local calls never reach the broker.
    let c = RawCall::new(Sysno::NtAllocateVirtualMemory, &[0; 6]);
    assert_eq!(decode(&c, &m, &l).unwrap_err(), NtStatus::NOT_IMPLEMENTED);
    // Known broker call without a decoder yet.
    let c = RawCall::new(Sysno::NtClose, &[4]);
    assert_eq!(decode(&c, &m, &l).unwrap_err(), NtStatus::NOT_IMPLEMENTED);
}

#[test]
fn terminate_process_truncates_status() {
    let m = mem();
    let c = RawCall::new(Sysno::NtTerminateProcess, &[u64::MAX, 0xFFFF_FFFF_0000_0007]);
    assert_eq!(
        decode(&c, &m, &Limits::default()).unwrap(),
        NtRequest::TerminateProcess { process: Handle::CURRENT_PROCESS, exit_status: 7 }
    );
}

#[test]
fn complete_writes_io_status_block() {
    let m = mem();
    let r = NtReply::Io { status: NtStatus::SUCCESS, information: 5, io_status: GuestPtr::new(IOSB) };
    assert_eq!(complete(&r, &m), NtStatus::SUCCESS);
    assert_eq!(m.read_u32(IOSB).unwrap(), 0);
    assert_eq!(m.read_u64(IOSB + 8).unwrap(), 5);
}

#[test]
fn complete_reports_unwritable_io_status_block() {
    let m = mem();
    let r = NtReply::Io { status: NtStatus::SUCCESS, information: 5, io_status: GuestPtr::new(0x99_0000) };
    assert_eq!(complete(&r, &m), NtStatus::ACCESS_VIOLATION);
}
