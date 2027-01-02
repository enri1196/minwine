//! Decoder tests against mock memory, including malicious arguments
//! (plan §6: null, huge length, buffer past the mapping, wrapping address,
//! misalignment, wrong argc, unknown numbers).

mod base;
mod debug;
mod token;

use super::*;
use guest_mem::{VecMemory, field};
use nt_types::abi::{AnsiString, BuffPtr, IoStatusBlock as Iosb, ObjectAttributes as Oa};

const BUF: u64 = 0x10_000;
const IOSB: u64 = 0x20_000;
const OFF: u64 = 0x30_000;
const OA: u64 = 0x40_000;
const NAME: u64 = 0x50_000;
const OUT: u64 = 0x60_000;

fn mem() -> VecMemory {
    let m = VecMemory::new();
    m.map_bytes(BUF, b"hello, world");
    m.map(IOSB, 16);
    m.map_bytes(OFF, &(-1i64).to_le_bytes());
    m.map(OA, 0x100);
    m.map(NAME, 0x1000);
    m.map(OUT, 0x100);
    m
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

/// Write a UNICODE_STRING for `text` at `at` with its buffer at `buf`.
fn put_unicode(m: &VecMemory, at: u64, buf: u64, text: &str) {
    let bytes: Vec<u8> = wide(text).iter().flat_map(|u| u.to_le_bytes()).collect();
    m.write(buf, &bytes).unwrap();
    let n = bytes.len() as u16;
    m.write_pod(GuestPtr::new(at), &UnicodeString { length: n, maximum_length: n, buffer: BuffPtr::new(buf) }).unwrap();
}

/// The OBJECT_ATTRIBUTES at OA.
fn oa() -> GuestPtr<Oa> {
    GuestPtr::new(OA)
}

/// The `Buffer` of the UNICODE_STRING at `at`.
fn us_buffer(at: u64) -> GuestPtr<BuffPtr<u16>> {
    field!(GuestPtr::<UnicodeString>::new(at), UnicodeString.buffer)
}

/// `IO_STATUS_BLOCK.Information` at IOSB.
fn information() -> GuestPtr<u64> {
    field!(GuestPtr::<Iosb>::new(IOSB), Iosb.information)
}

/// An OBJECT_ATTRIBUTES at OA naming `text` (string header at NAME, text
/// right after it).
fn put_oa(m: &VecMemory, root: u64, text: &str) {
    m.write_pod(oa(), &Oa { root_directory: root, ..Oa::new(NAME, 0x40) }).unwrap();
    put_unicode(m, NAME, NAME + 16, text);
}

fn write_call(buf: u64, len: u64, iosb: u64) -> RawCall {
    RawCall::new(Sysno::NtWriteFile, &[0x10, 0, 0, 0, iosb, buf, len, 0, 0])
}

fn read_call(buf: u64, len: u64, iosb: u64) -> RawCall {
    RawCall::new(Sysno::NtReadFile, &[0x10, 0, 0, 0, iosb, buf, len, 0, 0])
}

fn create_call(out: u64, oa: u64, iosb: u64) -> RawCall {
    RawCall::new(Sysno::NtCreateFile, &[out, 0x8010_0000, oa, iosb, 0, 0x80, 1, 1, 0x60, 0, 0])
}

fn d(c: RawCall, m: &VecMemory) -> Result<NtRequest, NtStatus> {
    decode(&c, m, &Limits { max_io_len: 1024, max_info_len: 64 })
}

#[test]
fn write_file_copies_data_in() {
    let m = mem();
    let req = decode(&write_call(BUF, 5, IOSB), &m, &Limits::default()).unwrap();
    assert_eq!(
        req,
        NtRequest::WriteFile {
            file: Handle(0x10),
            notify: IoNotify::NONE,
            io_status: GuestPtr::new(IOSB),
            data: b"hello".to_vec(),
            buffer: GuestPtr::new(BUF),
            length: 5,
            byte_offset: None,
            key: None,
        }
    );
}

#[test]
fn a_write_longer_than_a_round_stages_its_first_round_only() {
    // D985: the whole length is kept; only the first round is copied in.
    let m = mem();
    let big = 0x80_000;
    m.map(big, 2048);
    match d(write_call(big, u32::MAX as u64, IOSB), &m).unwrap() {
        NtRequest::WriteFile { data, buffer, length, .. } => {
            assert_eq!((data.len(), buffer.addr(), length), (1024, big, u32::MAX as usize));
        }
        other => panic!("{other:?}"),
    }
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
fn write_file_malicious_arguments() {
    let m = mem();

    // Null buffer with a length.
    assert_eq!(d(write_call(0, 4, IOSB), &m), Err(NtStatus::ACCESS_VIOLATION));
    // Buffer runs past the mapping.
    assert_eq!(d(write_call(BUF, 13, IOSB), &m), Err(NtStatus::ACCESS_VIOLATION));
    // Unmapped buffer.
    assert_eq!(d(write_call(0xdead_0000, 4, IOSB), &m), Err(NtStatus::ACCESS_VIOLATION));
    // Wrapping buffer.
    assert_eq!(d(write_call(u64::MAX - 1, 4, IOSB), &m), Err(NtStatus::ACCESS_VIOLATION));
    // A huge length is not refused (D985): its first round, past the
    // mapping here, faults.
    assert_eq!(d(write_call(BUF, 1025, IOSB), &m), Err(NtStatus::ACCESS_VIOLATION));
    assert_eq!(d(write_call(BUF, u32::MAX as u64, IOSB), &m), Err(NtStatus::ACCESS_VIOLATION));
    // Null or misaligned IO_STATUS_BLOCK.
    assert_eq!(d(write_call(BUF, 4, 0), &m), Err(NtStatus::ACCESS_VIOLATION));
    assert_eq!(d(write_call(BUF, 4, IOSB + 4), &m), Err(NtStatus::DATATYPE_MISALIGNMENT));
    // Unmapped byte-offset and key pointers.
    let mut c = write_call(BUF, 4, IOSB);
    c.args[7] = 0x1;
    assert_eq!(d(c, &m), Err(NtStatus::ACCESS_VIOLATION));
    let mut c = write_call(BUF, 4, IOSB);
    c.args[8] = u64::MAX;
    assert_eq!(d(c, &m), Err(NtStatus::ACCESS_VIOLATION));
}

#[test]
fn write_file_with_overlapping_buffer_and_io_status() {
    // The data is copied in before anything is written back, so an
    // IO_STATUS_BLOCK inside the buffer cannot change what is written.
    let m = mem();
    let req = d(write_call(BUF, 12, BUF), &m).unwrap();
    match req {
        NtRequest::WriteFile { data, io_status, .. } => {
            assert_eq!(data, b"hello, world");
            assert_eq!(io_status.addr(), BUF);
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn read_file_decodes_and_bounds_the_length() {
    let m = mem();
    match d(read_call(BUF, 12, IOSB), &m).unwrap() {
        NtRequest::ReadFile { buffer, length, .. } => assert_eq!((buffer.addr(), length), (BUF, 12)),
        other => panic!("{other:?}"),
    }
    // A huge read keeps its whole length (D985: the NT layer stages it in
    // rounds), and nothing is read from the output buffer.
    match d(read_call(0x7000_0000, u32::MAX as u64, IOSB), &m).unwrap() {
        NtRequest::ReadFile { length, .. } => assert_eq!(length, u32::MAX as usize),
        other => panic!("{other:?}"),
    }
}

#[test]
fn read_file_malicious_arguments() {
    let m = mem();
    assert_eq!(d(read_call(0, 4, IOSB), &m), Err(NtStatus::ACCESS_VIOLATION));
    assert_eq!(d(read_call(u64::MAX - 1, 4, IOSB), &m), Err(NtStatus::ACCESS_VIOLATION));
    assert_eq!(d(read_call(BUF, 4, 0), &m), Err(NtStatus::ACCESS_VIOLATION));
    assert_eq!(d(read_call(BUF, 4, IOSB + 1), &m), Err(NtStatus::DATATYPE_MISALIGNMENT));
    let mut c = read_call(BUF, 4, IOSB);
    c.args[7] = 0xdead_0000;
    assert_eq!(d(c, &m), Err(NtStatus::ACCESS_VIOLATION));
}

#[test]
fn read_and_write_carry_their_event_and_apc_arguments() {
    // D255: an event or APC is no longer refused at decode; the arguments
    // are carried as given, for the NT layer (event) and the runtime
    // (routine) to check.
    let m = mem();
    let notify = IoNotify { event: Handle(0x44), apc_routine: 0x1234, apc_context: 0x5678 };
    for (c, read) in [(read_call(BUF, 4, IOSB), true), (write_call(BUF, 4, IOSB), false)] {
        let mut c = c;
        (c.args[1], c.args[2], c.args[3]) = (0x44, 0x1234, 0x5678);
        match d(c, &m).unwrap() {
            NtRequest::ReadFile { notify: n, .. } if read => assert_eq!(n, notify),
            NtRequest::WriteFile { notify: n, .. } if !read => assert_eq!(n, notify),
            other => panic!("{other:?}"),
        }
    }
    // The context alone (a completion-port key's per-request value) is kept.
    let mut c = read_call(BUF, 4, IOSB);
    c.args[3] = 7;
    match d(c, &m).unwrap() {
        NtRequest::ReadFile { notify, .. } => assert_eq!(notify.apc_context, 7),
        other => panic!("{other:?}"),
    }
    // The other checks still come first: a bad IO_STATUS_BLOCK is refused
    // whatever the completion arguments.
    let mut c = read_call(BUF, 4, IOSB + 4);
    c.args[1] = 0x44;
    assert_eq!(d(c, &m), Err(NtStatus::DATATYPE_MISALIGNMENT));
}

#[test]
fn create_file_copies_object_attributes() {
    let m = mem();
    put_oa(&m, 0x18, r"\??\C:\work\a.txt");
    let req = d(create_call(OUT, OA, IOSB), &m).unwrap();
    assert_eq!(
        req,
        NtRequest::CreateFile(CreateFile {
            handle_out: GuestPtr::new(OUT),
            access: 0x8010_0000,
            object: ObjectAttributes { root: Handle(0x18), name: Some(wide(r"\??\C:\work\a.txt")), attributes: 0x40 },
            io_status: GuestPtr::new(IOSB),
            allocation_size: None,
            file_attributes: 0x80,
            share_access: 1,
            disposition: 1,
            options: 0x60,
            ea: Vec::new(),
        })
    );
    // NtOpenFile is FILE_OPEN with no attributes.
    let c = RawCall::new(Sysno::NtOpenFile, &[OUT, 0x8010_0000, OA, IOSB, 7, 0x20]);
    match d(c, &m).unwrap() {
        NtRequest::CreateFile(cf) => {
            assert_eq!((cf.disposition, cf.share_access, cf.options, cf.file_attributes), (1, 7, 0x20, 0));
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn create_file_malicious_arguments() {
    let m = mem();
    put_oa(&m, 0, r"\??\C:\work\a.txt");
    // Null, misaligned or unmapped handle output.
    assert_eq!(d(create_call(0, OA, IOSB), &m), Err(NtStatus::ACCESS_VIOLATION));
    assert_eq!(d(create_call(OUT + 2, OA, IOSB), &m), Err(NtStatus::DATATYPE_MISALIGNMENT));
    // Null object attributes, unmapped object attributes.
    assert_eq!(d(create_call(OUT, 0, IOSB), &m), Err(NtStatus::INVALID_PARAMETER));
    assert_eq!(d(create_call(OUT, 0xdead_0000, IOSB), &m), Err(NtStatus::ACCESS_VIOLATION));
    // Object attributes running past the mapping, or wrapping.
    assert_eq!(d(create_call(OUT, OA + 0x100 - 8, IOSB), &m), Err(NtStatus::ACCESS_VIOLATION));
    assert_eq!(d(create_call(OUT, u64::MAX - 8, IOSB), &m), Err(NtStatus::ACCESS_VIOLATION));
    // Null IO_STATUS_BLOCK.
    assert_eq!(d(create_call(OUT, OA, 0), &m), Err(NtStatus::ACCESS_VIOLATION));
    // Extended attributes (D1301): misaligned, unmapped, and longer than any
    // list; an address without a length, or a length without one, gives none.
    let ea = |at: u64, length: u64| {
        let mut c = create_call(OUT, OA, IOSB);
        c.args[9] = at;
        c.args[10] = length;
        d(c, &m).map(|r| match r {
            NtRequest::CreateFile(cf) => cf.ea.len(),
            other => panic!("{other:?}"),
        })
    };
    assert_eq!(ea(BUF + 2, 4), Err(NtStatus::DATATYPE_MISALIGNMENT));
    assert_eq!(ea(0xdead_0000, 4), Err(NtStatus::ACCESS_VIOLATION));
    assert_eq!(ea(BUF, u32::MAX.into()), Err(NtStatus::EA_TOO_LARGE));
    assert_eq!([ea(BUF, 4), ea(BUF, 0), ea(0, 4)], [Ok(4), Ok(0), Ok(0)]);
    // Unmapped allocation size.
    let mut c = create_call(OUT, OA, IOSB);
    c.args[4] = 8;
    assert_eq!(d(c, &m), Err(NtStatus::ACCESS_VIOLATION));
}

#[test]
fn object_attributes_and_unicode_string_validation() {
    let m = mem();
    put_oa(&m, 0, "x");
    let r = |m: &VecMemory| read_object_attributes(m, OA);
    // Wrong Length field.
    m.write_u32(OA, 47).unwrap();
    assert_eq!(r(&m), Err(NtStatus::INVALID_PARAMETER));
    m.write_u32(OA, 48).unwrap();
    // No name at all.
    m.write_pod(field!(oa(), Oa.object_name), &0).unwrap();
    assert_eq!(r(&m).unwrap().name, None);
    m.write_pod(field!(oa(), Oa.object_name), &NAME).unwrap();
    // Odd length, length above the maximum.
    m.write(NAME, &[3, 0, 4, 0]).unwrap();
    assert_eq!(r(&m), Err(NtStatus::OBJECT_NAME_INVALID));
    m.write(NAME, &[4, 0, 2, 0]).unwrap();
    assert_eq!(r(&m), Err(NtStatus::OBJECT_NAME_INVALID));
    // Misaligned buffer.
    m.write(NAME, &[2, 0, 2, 0]).unwrap();
    m.write_pod(us_buffer(NAME), &BuffPtr::new(NAME + 17)).unwrap();
    assert_eq!(r(&m), Err(NtStatus::DATATYPE_MISALIGNMENT));
    // Null buffer with a length; a buffer past the mapping; a wrapping one.
    m.write_pod(us_buffer(NAME), &BuffPtr::new(0)).unwrap();
    assert_eq!(r(&m), Err(NtStatus::ACCESS_VIOLATION));
    m.write(NAME, &[0xFE, 0xFF, 0xFE, 0xFF]).unwrap();
    m.write_pod(us_buffer(NAME), &BuffPtr::new(NAME + 0x1000 - 2)).unwrap();
    assert_eq!(r(&m), Err(NtStatus::ACCESS_VIOLATION));
    m.write_pod(us_buffer(NAME), &BuffPtr::new(u64::MAX - 1)).unwrap();
    assert_eq!(r(&m), Err(NtStatus::ACCESS_VIOLATION));
    // The largest legal name is copied whole.
    m.write_pod(us_buffer(NAME), &BuffPtr::new(NAME + 16)).unwrap();
    m.write(NAME, &[0xF0, 0x0F, 0xF0, 0x0F]).unwrap();
    assert_eq!(r(&m).unwrap().name.unwrap().len(), 0xFF0 / 2);
}

#[test]
fn information_calls_decode() {
    let m = mem();
    let c = RawCall::new(Sysno::NtQueryInformationFile, &[8, IOSB, BUF, 24, 5]);
    assert_eq!(
        d(c, &m),
        Ok(NtRequest::QueryInformationFile {
            file: Handle(8),
            io_status: GuestPtr::new(IOSB),
            buffer: GuestPtr::new(BUF),
            length: 24,
            class: 5
        })
    );
    let c = RawCall::new(Sysno::NtSetInformationFile, &[8, IOSB, OFF, 8, 14]);
    match d(c, &m).unwrap() {
        NtRequest::SetInformationFile { data, class, .. } => {
            assert_eq!((data, class), ((-1i64).to_le_bytes().to_vec(), 14))
        }
        other => panic!("{other:?}"),
    }
    let c = RawCall::new(Sysno::NtQueryInformationProcess, &[u64::MAX, 0, BUF, 48, OUT]);
    match d(c, &m).unwrap() {
        NtRequest::QueryInformationProcess { return_length, .. } => assert_eq!(return_length, Some(GuestPtr::new(OUT))),
        other => panic!("{other:?}"),
    }
    let c = RawCall::new(Sysno::NtQuerySystemInformation, &[0, BUF, 64, 0]);
    match d(c, &m).unwrap() {
        NtRequest::QuerySystemInformation { return_length, length, .. } => {
            assert_eq!((return_length, length), (None, 64))
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn information_calls_malicious_arguments() {
    let m = mem();
    // Set: huge length, null buffer, unmapped buffer, wrapping buffer.
    let set = |buf, len| RawCall::new(Sysno::NtSetInformationFile, &[8, IOSB, buf, len, 14]);
    assert_eq!(d(set(OFF, 65), &m), Err(NtStatus::INVALID_PARAMETER));
    assert_eq!(d(set(0, 8), &m), Err(NtStatus::ACCESS_VIOLATION));
    assert_eq!(d(set(OFF + 4, 8), &m), Err(NtStatus::ACCESS_VIOLATION));
    assert_eq!(d(set(u64::MAX - 3, 8), &m), Err(NtStatus::ACCESS_VIOLATION));
    // Query file: IO_STATUS_BLOCK null or misaligned.
    let q = |iosb| RawCall::new(Sysno::NtQueryInformationFile, &[8, iosb, BUF, 24, 5]);
    assert_eq!(d(q(0), &m), Err(NtStatus::ACCESS_VIOLATION));
    assert_eq!(d(q(IOSB + 2), &m), Err(NtStatus::DATATYPE_MISALIGNMENT));
    // Misaligned return-length pointers.
    let c = RawCall::new(Sysno::NtQueryInformationProcess, &[u64::MAX, 0, BUF, 48, OUT + 1]);
    assert_eq!(d(c, &m), Err(NtStatus::DATATYPE_MISALIGNMENT));
    let c = RawCall::new(Sysno::NtQuerySystemInformation, &[0, BUF, 64, OUT + 2]);
    assert_eq!(d(c, &m), Err(NtStatus::DATATYPE_MISALIGNMENT));
}

#[test]
fn cancel_io_file_ex_decodes() {
    let m = mem();
    let c = |req, iosb| RawCall::new(Sysno::NtCancelIoFileEx, &[8, req, iosb]);
    // The request pointer is only an address: it is never read.
    assert_eq!(
        d(c(0xDEAD_0000, IOSB), &m),
        Ok(NtRequest::CancelIoFileEx { file: Handle(8), request: 0xDEAD_0000, io_status: GuestPtr::new(IOSB) })
    );
    assert_eq!(
        d(c(0, IOSB), &m),
        Ok(NtRequest::CancelIoFileEx { file: Handle(8), request: 0, io_status: GuestPtr::new(IOSB) })
    );
    // IO_STATUS_BLOCK null or misaligned; wrong argument count.
    assert_eq!(d(c(0, 0), &m), Err(NtStatus::ACCESS_VIOLATION));
    assert_eq!(d(c(0, IOSB + 4), &m), Err(NtStatus::DATATYPE_MISALIGNMENT));
    assert_eq!(d(RawCall::new(Sysno::NtCancelIoFileEx, &[8, 0]), &m), Err(NtStatus::INVALID_PARAMETER));
}

#[test]
fn cancel_io_file_decodes() {
    // D261: (FileHandle, IoStatusBlock).
    let m = mem();
    let c = |iosb| RawCall::new(Sysno::NtCancelIoFile, &[8, iosb]);
    assert_eq!(d(c(IOSB), &m), Ok(NtRequest::CancelIoFile { file: Handle(8), io_status: GuestPtr::new(IOSB) }));
    assert_eq!(d(c(0), &m), Err(NtStatus::ACCESS_VIOLATION));
    assert_eq!(d(c(IOSB + 4), &m), Err(NtStatus::DATATYPE_MISALIGNMENT));
    assert_eq!(d(RawCall::new(Sysno::NtCancelIoFile, &[8, IOSB, 0]), &m), Err(NtStatus::INVALID_PARAMETER));
}

#[test]
fn completion_port_calls_decode() {
    // D267: the create, set, remove and query calls.
    let m = mem();
    let c = RawCall::new(Sysno::NtCreateIoCompletion, &[OUT, 0x1F_0003, 0, 2]);
    assert_eq!(
        d(c, &m),
        Ok(NtRequest::CreateIoCompletion {
            handle_out: GuestPtr::new(OUT),
            access: 0x1F_0003,
            object: None,
            concurrency: 2
        })
    );
    assert_eq!(d(RawCall::new(Sysno::NtCreateIoCompletion, &[0, 0, 0, 0]), &m), Err(NtStatus::ACCESS_VIOLATION));
    let full = u64::MAX - 7;
    let c = RawCall::new(Sysno::NtSetIoCompletionEx, &[8, 0, full, full - 1, 0xC000_0011, full - 2]);
    assert_eq!(
        d(c, &m),
        Ok(NtRequest::SetIoCompletion {
            port: Handle(8),
            reserve: Handle::NULL,
            key: full,
            context: full - 1,
            status: NtStatus::END_OF_FILE,
            information: full - 2,
        })
    );
    let c = RawCall::new(Sysno::NtRemoveIoCompletion, &[8, OUT, OUT + 8, IOSB, 0]);
    assert_eq!(
        d(c, &m),
        Ok(NtRequest::RemoveIoCompletion {
            port: Handle(8),
            outputs: RemoveOutputs::One {
                key: GuestPtr::new(OUT),
                context: GuestPtr::new(OUT + 8),
                io_status: GuestPtr::new(IOSB)
            },
            max: 1,
            timeout: None,
            alertable: false,
        })
    );
    assert_eq!(
        d(RawCall::new(Sysno::NtRemoveIoCompletion, &[8, 0, OUT, IOSB, 0]), &m),
        Err(NtStatus::ACCESS_VIOLATION)
    );
    let ex = |count: u64| RawCall::new(Sysno::NtRemoveIoCompletionEx, &[8, OUT, count, OUT + 0x80, OFF, 0x101]);
    assert_eq!(
        d(ex(5000), &m),
        Ok(NtRequest::RemoveIoCompletion {
            port: Handle(8),
            outputs: RemoveOutputs::Many { entries: GuestPtr::new(OUT), removed: GuestPtr::new(OUT + 0x80) },
            max: nt_types::sync::io_completion::MAX_REMOVE,
            timeout: Some(-1),
            alertable: true,
        }),
        "Count bounded, the BOOLEAN's low byte"
    );
    assert_eq!(d(ex(0), &m), Err(NtStatus::INVALID_PARAMETER));
    let c = RawCall::new(Sysno::NtQueryIoCompletion, &[8, 0, BUF, 4, OUT + 2]);
    assert_eq!(d(c, &m), Err(NtStatus::DATATYPE_MISALIGNMENT));
}

#[test]
fn call_shape_errors() {
    let m = mem();
    let l = Limits::default();
    // Unknown number.
    let c = RawCall { nr: 9999, argc: 0, args: [0; 16] };
    assert_eq!(decode(&c, &m, &l).unwrap_err(), NtStatus::NOT_IMPLEMENTED);
    let c = RawCall { nr: 0, argc: 0, args: [0; 16] };
    assert_eq!(decode(&c, &m, &l).unwrap_err(), NtStatus::NOT_IMPLEMENTED);
    // Wrong argc, for every broker call.
    for desc in nt_types::SYSCALLS.iter().filter(|s| s.class == Class::Broker) {
        for argc in [0, desc.argc - 1, desc.argc + 1, u32::MAX] {
            let c = RawCall { nr: desc.nr as u32, argc, args: [0; 16] };
            assert_eq!(decode(&c, &m, &l).unwrap_err(), NtStatus::INVALID_PARAMETER, "{} argc {argc}", desc.name);
        }
    }
    // Local calls never reach the broker.
    let c = RawCall::new(Sysno::NtAllocateVirtualMemory, &[0; 6]);
    assert_eq!(decode(&c, &m, &l).unwrap_err(), NtStatus::NOT_IMPLEMENTED);
    let c = RawCall::new(Sysno::LdrLoadDll, &[0; 4]);
    assert_eq!(decode(&c, &m, &l).unwrap_err(), NtStatus::NOT_IMPLEMENTED);
}

#[test]
fn close_and_terminate() {
    let m = mem();
    let l = Limits::default();
    let c = RawCall::new(Sysno::NtClose, &[u64::MAX - 1]);
    assert_eq!(decode(&c, &m, &l).unwrap(), NtRequest::Close { handle: Handle::CURRENT_THREAD });
    let c = RawCall::new(Sysno::NtTerminateProcess, &[u64::MAX, 0xFFFF_FFFF_0000_0007]);
    assert_eq!(
        decode(&c, &m, &l).unwrap(),
        NtRequest::TerminateProcess { process: Handle::CURRENT_PROCESS, exit_status: 7 }
    );
}

#[test]
fn complete_writes_outputs_in_order() {
    let m = mem();
    let r = NtReply::io_data(NtStatus::SUCCESS, GuestPtr::new(BUF), b"HEL".to_vec(), GuestPtr::new(IOSB));
    assert_eq!(complete(&r, &m), Completion { status: NtStatus::SUCCESS, orphan: None });
    assert_eq!(m.read_vec(BUF, 5).unwrap(), b"HELlo");
    assert_eq!(m.read_u32(IOSB).unwrap(), 0);
    assert_eq!(m.read_pod(information()).unwrap(), 3);
    // A failure status is still returned after the outputs are written.
    let r = NtReply::io(NtStatus::END_OF_FILE, 0, GuestPtr::new(IOSB));
    assert_eq!(complete(&r, &m).status, NtStatus::END_OF_FILE);
    assert_eq!(m.read_u32(IOSB).unwrap(), NtStatus::END_OF_FILE.to_raw());
}

#[test]
fn io_status_bytes_are_the_status_a_zero_half_and_the_information() {
    let o = Output::io_status(GuestPtr::new(IOSB), NtStatus::ACCESS_VIOLATION, 0x1122_3344_5566_7788);
    assert_eq!(o.addr, IOSB);
    // The failure status's top bit is not sign-extended into bytes 4..8.
    assert_eq!(o.data, [0x05, 0, 0, 0xC0, 0, 0, 0, 0, 0x88, 0x77, 0x66, 0x55, 0x44, 0x33, 0x22, 0x11]);
    let v = Iosb { status: 0x103, information: 9 };
    assert_eq!(Output::of(GuestPtr::new(BUF), &v), Output::new(BUF, guest_mem::to_bytes(&v)));
    assert_eq!(Output::of(GuestPtr::<u16>::new(BUF), &0x0102).data, [2, 1]);
}

#[test]
fn complete_reports_unwritable_outputs() {
    let m = mem();
    let r = NtReply::io(NtStatus::SUCCESS, 5, GuestPtr::new(0x99_0000));
    assert_eq!(complete(&r, &m).status, NtStatus::ACCESS_VIOLATION);
    let r = NtReply::io_data(NtStatus::SUCCESS, GuestPtr::new(0x99_0000), b"x".to_vec(), GuestPtr::new(IOSB));
    assert_eq!(complete(&r, &m).status, NtStatus::ACCESS_VIOLATION);
    m.write_pod(information(), &77).unwrap();
    assert_eq!(m.read_pod(information()).unwrap(), 77, "IO_STATUS_BLOCK not written after the data failed");
}

#[test]
fn complete_stops_a_multi_output_reply_at_the_first_fault() {
    // Up to the inline batch's four parts and past it (a heap batch): the
    // outputs before the bad one are written, the ones after it are not,
    // and the status is ACCESS_VIOLATION whatever the reply's own.
    for (count, bad) in [(2, 1), (3, 1), (4, 3), (6, 1), (6, 4)] {
        let m = mem();
        let mut outputs: Vec<Output> =
            (0..count).map(|i| Output::new(OUT + 8 * i as u64, vec![0xA0 + i as u8; 4])).collect();
        outputs[bad].addr = 0x99_0000;
        let r = NtReply::Out { status: NtStatus::BUFFER_OVERFLOW, outputs };
        assert_eq!(complete(&r, &m), Completion { status: NtStatus::ACCESS_VIOLATION, orphan: None }, "{count}/{bad}");
        for i in 0..count {
            let want = if i < bad { [0xA0 + i as u8; 4] } else { [0; 4] };
            assert_eq!(m.read_vec(OUT + 8 * i as u64, 4).unwrap(), want, "{count}/{bad}: output {i}");
        }
    }
    // A wrapping address faults too; an empty output is written anywhere.
    let m = mem();
    let r = NtReply::Out {
        status: NtStatus::SUCCESS,
        outputs: vec![
            Output::new(OUT, vec![1; 4]),
            Output::new(u64::MAX - 1, vec![2; 4]),
            Output::new(OUT + 8, vec![3; 4]),
        ],
    };
    assert_eq!(complete(&r, &m).status, NtStatus::ACCESS_VIOLATION);
    assert_eq!(m.read_vec(OUT, 12).unwrap(), [1, 1, 1, 1, 0, 0, 0, 0, 0, 0, 0, 0]);
    let r = NtReply::Out {
        status: NtStatus::SUCCESS,
        outputs: vec![Output::new(0, Vec::new()), Output::new(OUT, vec![4; 4]), Output::new(u64::MAX, Vec::new())],
    };
    assert_eq!(complete(&r, &m).status, NtStatus::SUCCESS);
    assert_eq!(m.read_vec(OUT, 4).unwrap(), [4; 4]);
}

#[test]
fn complete_created_handle() {
    let m = mem();
    let r = NtReply::Created {
        handle: Handle(0x20),
        handle_out: GuestPtr::new(OUT),
        io_status: GuestPtr::new(IOSB),
        information: 2,
    };
    assert_eq!(complete(&r, &m), Completion { status: NtStatus::SUCCESS, orphan: None });
    assert_eq!(m.read_u64(OUT).unwrap(), 0x20);
    assert_eq!(m.read_pod(information()).unwrap(), 2);
    // The handle cannot be delivered: it is returned for closing.
    let r = NtReply::Created {
        handle: Handle(0x24),
        handle_out: GuestPtr::new(0x99_0000),
        io_status: GuestPtr::new(IOSB),
        information: 2,
    };
    assert_eq!(complete(&r, &m), Completion { status: NtStatus::ACCESS_VIOLATION, orphan: Some(Handle(0x24)) });
}

mod local_calls {
    use super::*;
    use crate::local::{self, ApcFrame, LocalRequest};

    const BASE: u64 = 0x70_000;

    nt_types::abi_struct! {
        #[layout(size = 24, no_padding)]
        /// The slots at `BASE` (the tests' own layout): a `BaseAddress` and
        /// a `RegionSize`, in and out, then one more argument (an old
        /// protection, `DllCharacteristics`, a due time).
        #[repr(C)]
        struct Slots {
            base: u64 = 0,
            size: u64 = 8,
            arg: u64 = 16,
        }
    }

    const SLOTS: GuestPtr<Slots> = GuestPtr::new(BASE);

    fn lmem() -> VecMemory {
        let m = mem();
        m.map(BASE, 0x100);
        m.write_pod(field!(SLOTS, Slots.base), &0x1234_0000).unwrap();
        m.write_pod(field!(SLOTS, Slots.size), &0x2000).unwrap();
        m
    }

    #[test]
    fn virtual_memory_calls_copy_in_the_in_out_values() {
        let m = lmem();
        let c = RawCall::new(Sysno::NtAllocateVirtualMemory, &[u64::MAX, BASE, 0, BASE + 8, 0x3000, 4]);
        assert_eq!(
            local::decode(&c, &m),
            Ok(LocalRequest::AllocateVirtualMemory {
                process: Handle::CURRENT_PROCESS,
                base_ptr: GuestPtr::new(BASE),
                base: 0x1234_0000,
                zero_bits: 0,
                size_ptr: GuestPtr::new(BASE + 8),
                size: 0x2000,
                allocation_type: 0x3000,
                protect: 4,
            })
        );
        let c = RawCall::new(Sysno::NtProtectVirtualMemory, &[u64::MAX, BASE, BASE + 8, 2, BASE + 16]);
        assert!(matches!(local::decode(&c, &m), Ok(LocalRequest::ProtectVirtualMemory { new_protect: 2, .. })));
        let c = RawCall::new(Sysno::NtFreeVirtualMemory, &[u64::MAX, BASE, BASE + 8, 0x8000]);
        assert!(matches!(local::decode(&c, &m), Ok(LocalRequest::FreeVirtualMemory { free_type: 0x8000, .. })));
        let c = RawCall::new(Sysno::NtQueryVirtualMemory, &[u64::MAX, 0x1234, 0, BUF, 48, 0]);
        assert!(matches!(local::decode(&c, &m), Ok(LocalRequest::QueryVirtualMemory { return_length: None, .. })));
    }

    #[test]
    fn write_watch_calls_take_the_guest_values_only() {
        // D730: nothing is read or checked by the decoder, not even a NULL
        // or unmapped pointer; the flags are a ULONG (upper half dropped).
        let m = mem();
        let c = RawCall::new(Sysno::NtGetWriteWatch, &[u64::MAX, 0xFFFF_FFFF_0000_0001, 0x1234, 0, 0, 0xdead_0000, 0]);
        assert_eq!(
            local::decode(&c, &m),
            Ok(LocalRequest::GetWriteWatch {
                process: Handle::CURRENT_PROCESS,
                flags: 1,
                base: 0x1234,
                size: 0,
                addresses: 0,
                count: 0xdead_0000,
                granularity: 0,
            })
        );
        let c = RawCall::new(Sysno::NtResetWriteWatch, &[0, 0, u64::MAX]);
        assert_eq!(
            local::decode(&c, &m),
            Ok(LocalRequest::ResetWriteWatch { process: Handle::NULL, base: 0, size: u64::MAX })
        );
    }

    #[test]
    fn read_virtual_memory_takes_the_guest_values_only() {
        // D988: the runtime checks the range, the handle and the output.
        let m = mem();
        let c = RawCall::new(Sysno::NtReadVirtualMemory, &[u64::MAX, 0x1000, 0, 0xFFFF_FFFF_FFFF, 0xdead]);
        assert_eq!(
            local::decode(&c, &m),
            Ok(LocalRequest::ReadVirtualMemory {
                process: Handle::CURRENT_PROCESS,
                address: 0x1000,
                buffer: 0,
                length: 0xFFFF_FFFF_FFFF,
                bytes_read: 0xdead,
            })
        );
    }

    #[test]
    fn the_memory_calls_of_d1111() {
        let m = mem();
        let c = RawCall::new(Sysno::NtWriteVirtualMemory, &[u64::MAX, 0x1000, 0, u64::MAX, 0xdead]);
        assert_eq!(
            local::decode(&c, &m),
            Ok(LocalRequest::WriteVirtualMemory {
                process: Handle::CURRENT_PROCESS,
                address: 0x1000,
                buffer: 0,
                length: u64::MAX,
                bytes_written: 0xdead,
            })
        );
        // Lock and unlock: both in-out pointers aligned and readable.
        m.write_pod(GuestPtr::new(OUT), &[0x5000u64, 1]).unwrap();
        let lock = |nr, base, size| local::decode(&RawCall::new(nr, &[u64::MAX, base, size, 1]), &m);
        let Ok(LocalRequest::LockVirtualMemory { lock: true, base: 0x5000, size: 1, map_type: 1, .. }) =
            lock(Sysno::NtLockVirtualMemory, OUT, OUT + 8)
        else {
            panic!()
        };
        let Ok(LocalRequest::LockVirtualMemory { lock: false, .. }) = lock(Sysno::NtUnlockVirtualMemory, OUT, OUT + 8)
        else {
            panic!()
        };
        assert_eq!(lock(Sysno::NtLockVirtualMemory, 0, OUT), Err(NtStatus::ACCESS_VIOLATION));
        assert_eq!(lock(Sysno::NtLockVirtualMemory, OUT, OUT + 4), Err(NtStatus::DATATYPE_MISALIGNMENT));
        assert_eq!(lock(Sysno::NtUnlockVirtualMemory, OUT, 0xdead_0000), Err(NtStatus::ACCESS_VIOLATION));
        // The prefetch: class, count, ranges, flags, length.
        let set = |class: u64, count: u64, list: u64, info: u64, len: u64| {
            local::decode(&RawCall::new(Sysno::NtSetInformationVirtualMemory, &[4, class, count, list, info, len]), &m)
        };
        m.write_pod(GuestPtr::new(OUT + 0x20), &[0u32, 1]).unwrap();
        let ranges = vec![nt_types::procinfo::MemoryRange { address: 0x5000, size: 1 }];
        assert_eq!(
            set(0, 1, OUT, OUT + 0x20, 4),
            Ok(LocalRequest::PrefetchVirtualMemory { process: Handle(4), ranges })
        );
        assert_eq!(set(1, 1, OUT, OUT + 0x20, 4), Err(NtStatus::NOT_SUPPORTED));
        assert_eq!(set(99, 1, OUT, OUT + 0x20, 4), Err(NtStatus::INVALID_PARAMETER_2));
        assert_eq!(set(0, 0, OUT, OUT + 0x20, 4), Err(NtStatus::INVALID_PARAMETER_3));
        assert_eq!(set(0, u64::MAX, OUT, OUT + 0x20, 4), Err(NtStatus::INVALID_PARAMETER_3));
        assert_eq!(set(0, 1, 0, OUT + 0x20, 4), Err(NtStatus::ACCESS_VIOLATION));
        assert_eq!(set(0, 100, OUT, OUT + 0x20, 4), Err(NtStatus::ACCESS_VIOLATION), "past the mapping");
        assert_eq!(set(0, 1, OUT, OUT + 0x24, 4), Err(NtStatus::INVALID_PARAMETER_5), "flags");
        assert_eq!(set(0, 1, OUT, OUT + 0x20, 8), Err(NtStatus::INVALID_PARAMETER_6));
    }

    // NtCreateUserProcess (D991): the guest layout of the tests.
    const CUP: u64 = 0x80_000; // PS_CREATE_INFO
    const LIST: u64 = 0x80_100; // PS_ATTRIBUTE_LIST: TotalLength, then the attributes
    const ATTRS: GuestPtr<nt_types::create_process::user::PsAttribute> = GuestPtr::new(LIST + 8);
    const PARAMS: u64 = 0x90_000; // RTL_USER_PROCESS_PARAMETERS
    const TEXT: u64 = 0xA0_000; // the strings

    /// `RTL_USER_PROCESS_PARAMETERS.Flags` at `PARAMS`.
    fn params_flags() -> GuestPtr<u32> {
        use nt_types::abi::RtlUserProcessParameters;
        field!(GuestPtr::<RtlUserProcessParameters>::new(PARAMS), RtlUserProcessParameters.flags)
    }

    /// Memory with a create info, an attribute list of the image name (and
    /// a client id, `cid`), and normalized parameters.
    fn cup_mem(image: &str, cid: bool) -> VecMemory {
        use nt_types::abi::{RtlUserProcessParameters, UnicodeString};
        use nt_types::create_process::user::{self, PsAttribute};
        let m = mem();
        m.map(CUP, 0x100).map(LIST, 0xF00).map(PARAMS, 0x1000).map(TEXT, 0x1000);
        m.write_u64(CUP, user::CREATE_INFO_SIZE).unwrap();
        let n = 1 + u64::from(cid);
        m.write_u64(LIST, user::ATTRIBUTE_LIST_HEADER + n * user::ATTRIBUTE_SIZE).unwrap();
        let image_units = wide(image);
        let image_bytes: Vec<u8> = image_units.iter().flat_map(|u| u.to_le_bytes()).collect();
        m.write(TEXT, &image_bytes).unwrap();
        let attribute = |attribute, size, value| PsAttribute { attribute, size, value, return_length: 0 };
        m.write_pod(ATTRS, &attribute(user::ATTRIBUTE_IMAGE_NAME, image_bytes.len() as u64, TEXT)).unwrap();
        if cid {
            m.write_pod(ATTRS.add(1), &attribute(user::ATTRIBUTE_CLIENT_ID, 16, OUT + 0x20)).unwrap();
        }
        let text = |off: u64, s: &str| {
            let b: Vec<u8> = wide(s).iter().flat_map(|u| u.to_le_bytes()).collect();
            m.write(TEXT + off, &b).unwrap();
            UnicodeString { length: b.len() as u16, maximum_length: b.len() as u16, buffer: BuffPtr::new(TEXT + off) }
        };
        let mut p = RtlUserProcessParameters {
            flags: RtlUserProcessParameters::FLAG_NORMALIZED,
            command_line: text(0x200, "child.exe arg"),
            standard_output: 0x44,
            window_flags: 0x100,
            ..Default::default()
        };
        p.current_directory.dos_path = text(0x400, r"C:\work\");
        m.write_pod(GuestPtr::new(PARAMS), &p).unwrap();
        m
    }

    /// `NtCreateUserProcess`'s arguments with the thread flags `tf`.
    fn cup_call(info: u64, params: u64, pf: u32, tf: u32) -> RawCall {
        RawCall::new(Sysno::NtCreateUserProcess, &[OUT, OUT + 8, 0, 0, 0, 0, pf as u64, tf as u64, params, info, LIST])
    }

    #[test]
    fn create_user_process_decodes_into_a_launch() {
        use nt_types::create_process as cp;
        let m = cup_mem(r"\??\C:\work\child.exe", true);
        let Ok(LocalRequest::CreateUserProcess(r)) = local::decode(&cup_call(CUP, PARAMS, 0, 1), &m) else {
            panic!("decodes")
        };
        assert_eq!(r.request.image, wide(r"C:\work\child.exe"), "the DOS path after the prefix");
        assert_eq!(r.request.command_line, wide("child.exe arg"));
        assert_eq!(r.request.current_directory, wide(r"C:\work\"));
        assert_eq!(r.request.environment, [0, 0], "no block: an empty one");
        assert_eq!(r.request.creation_flags, cp::CREATE_UNICODE_ENVIRONMENT | cp::CREATE_SUSPENDED);
        assert_eq!(r.request.startup_flags, 0x100);
        assert_eq!(r.request.std_handles, [Handle(0), Handle(0x44), Handle(0)]);
        assert_eq!(r.request.flags, 0);
        assert_eq!((r.process_out.addr(), r.thread_out.addr(), r.create_info), (OUT, OUT + 8, CUP));
        assert_eq!(r.client_id, Some(OUT + 0x20));
        // PROCESS_CREATE_FLAGS_INHERIT_HANDLES.
        let Ok(LocalRequest::CreateUserProcess(r)) = local::decode(&cup_call(CUP, PARAMS, 4, 0), &m) else {
            panic!("decodes")
        };
        assert_eq!(r.request.flags, cp::FLAG_INHERIT_HANDLES);
        assert_eq!(r.request.creation_flags, cp::CREATE_UNICODE_ENVIRONMENT);
    }

    #[test]
    fn create_user_process_refuses_as_windows_does() {
        use nt_types::create_process::user::{self, PsAttribute};
        let m = cup_mem(r"\??\C:\work\child.exe", false);
        let d = |c: RawCall, m: &VecMemory| local::decode(&c, m).map(|_| ());
        // cup.null_info, cup.info_size (run 50495258775).
        assert_eq!(d(cup_call(0, PARAMS, 0, 0), &m), Err(NtStatus::ACCESS_VIOLATION));
        m.write_u64(CUP, user::CREATE_INFO_SIZE - 8).unwrap();
        assert_eq!(d(cup_call(CUP, PARAMS, 0, 0), &m), Err(NtStatus::INVALID_PARAMETER));
        m.write_u64(CUP, user::CREATE_INFO_SIZE).unwrap();
        // cup.denormalized: the flag cleared.
        m.write_pod(params_flags(), &0).unwrap();
        assert_eq!(d(cup_call(CUP, PARAMS, 0, 0), &m), Err(NtStatus::INVALID_PARAMETER));
        m.write_pod(params_flags(), &1).unwrap();
        assert_eq!(d(cup_call(CUP, 0, 0, 0), &m), Err(NtStatus::INVALID_PARAMETER), "no parameters");
        // Flags: undefined bits, then defined ones minwine does not do.
        assert_eq!(d(cup_call(CUP, PARAMS, 0x8000_0000, 0), &m), Err(NtStatus::INVALID_PARAMETER));
        assert_eq!(d(cup_call(CUP, PARAMS, 0, 0x80), &m), Err(NtStatus::INVALID_PARAMETER));
        assert_eq!(d(cup_call(CUP, PARAMS, 0x200, 0), &m), Err(NtStatus::NOT_SUPPORTED));
        assert_eq!(d(cup_call(CUP, PARAMS, 0, 2), &m), Err(NtStatus::NOT_SUPPORTED));
        // NULL and misaligned outputs.
        let mut c = cup_call(CUP, PARAMS, 0, 0);
        c.args[0] = 0;
        assert_eq!(d(c, &m), Err(NtStatus::ACCESS_VIOLATION));
        c.args[0] = OUT + 4;
        assert_eq!(d(c, &m), Err(NtStatus::DATATYPE_MISALIGNMENT));
        // cup.no_image_attr: an empty attribute list.
        m.write_u64(LIST, user::ATTRIBUTE_LIST_HEADER).unwrap();
        assert_eq!(d(cup_call(CUP, PARAMS, 0, 0), &m), Err(NtStatus::INVALID_PARAMETER));
        // An attribute minwine does not know; a list past the limit.
        m.write_u64(LIST, user::ATTRIBUTE_LIST_HEADER + user::ATTRIBUTE_SIZE).unwrap();
        m.write_pod(field!(ATTRS, PsAttribute.attribute), &0x2_0016).unwrap();
        assert_eq!(d(cup_call(CUP, PARAMS, 0, 0), &m), Err(NtStatus::NOT_SUPPORTED));
        m.write_u64(LIST, u64::MAX).unwrap();
        assert_eq!(d(cup_call(CUP, PARAMS, 0, 0), &m), Err(NtStatus::INVALID_PARAMETER));
        // A Win32 path and an empty NT path.
        let m = cup_mem(r"C:\work\child.exe", false);
        assert_eq!(d(cup_call(CUP, PARAMS, 0, 0), &m), Err(NtStatus::NOT_SUPPORTED));
        let m = cup_mem(r"\??\", false);
        assert_eq!(d(cup_call(CUP, PARAMS, 0, 0), &m), Err(NtStatus::OBJECT_NAME_INVALID));
        // Wrong argument count.
        let mut c = cup_call(CUP, PARAMS, 0, 0);
        c.argc = 10;
        assert_eq!(d(c, &m), Err(NtStatus::INVALID_PARAMETER));
    }

    #[test]
    fn vulkan_call_copies_its_block_in() {
        // D754: the command is checked, the block read once, the result
        // slot probed for alignment only.
        let m = mem();
        let block: Vec<u8> = (1..=16u64).flat_map(|v| v.to_le_bytes()).collect();
        m.write(NAME, &block).unwrap();
        let c = RawCall::new(Sysno::MinwineVulkan, &[5, NAME, OUT]);
        assert_eq!(
            local::decode(&c, &m),
            Ok(LocalRequest::Vulkan {
                command: 5,
                block: core::array::from_fn(|i| i as u64 + 1),
                result: GuestPtr::new(OUT)
            })
        );
        let count = nt_types::vulkan::COMMANDS.len() as u64;
        let call = |a: &[u64]| local::decode(&RawCall::new(Sysno::MinwineVulkan, a), &m);
        assert_eq!(call(&[count, NAME, OUT]), Err(NtStatus::INVALID_PARAMETER_1));
        assert_eq!(call(&[u64::MAX, NAME, OUT]), Err(NtStatus::INVALID_PARAMETER_1));
        assert_eq!(call(&[0, 0, OUT]), Err(NtStatus::ACCESS_VIOLATION));
        assert_eq!(call(&[0, 0xdead_0000, OUT]), Err(NtStatus::ACCESS_VIOLATION));
        assert_eq!(call(&[0, NAME, 0]), Err(NtStatus::ACCESS_VIOLATION));
        assert_eq!(call(&[0, NAME, OUT + 4]), Err(NtStatus::DATATYPE_MISALIGNMENT));
    }

    #[test]
    fn extension_call_copies_its_block_in() {
        // D837: the block is read once, its size bounded; the result slot is
        // probed for alignment only; the id's upper half is ignored.
        let m = mem();
        let block: Vec<u8> = (1..=16u64).flat_map(|v| v.to_le_bytes()).collect();
        m.write(NAME, &block).unwrap();
        let c = RawCall::new(Sysno::MinwineExtension, &[0xdead_0000_0000_0007, 3, NAME, 128, OUT]);
        assert_eq!(
            local::decode(&c, &m),
            Ok(LocalRequest::Extension {
                extension: 7,
                operation: 3,
                block: block.clone(),
                result: GuestPtr::new(OUT)
            })
        );
        let call = |a: &[u64]| local::decode(&RawCall::new(Sysno::MinwineExtension, a), &m);
        // An empty block reads nothing, even at NULL.
        assert_eq!(
            call(&[1, 0, 0, 0, OUT]),
            Ok(LocalRequest::Extension { extension: 1, operation: 0, block: Vec::new(), result: GuestPtr::new(OUT) })
        );
        let max = nt_types::extension::MAX_BLOCK as u64;
        assert_eq!(call(&[1, 0, NAME, max + 1, OUT]), Err(NtStatus::INVALID_PARAMETER_4));
        assert_eq!(call(&[1, 0, NAME, u64::MAX, OUT]), Err(NtStatus::INVALID_PARAMETER_4));
        assert_eq!(call(&[1, 0, 0, 8, OUT]), Err(NtStatus::ACCESS_VIOLATION));
        assert_eq!(call(&[1, 0, 0xdead_0000, 8, OUT]), Err(NtStatus::ACCESS_VIOLATION));
        assert_eq!(call(&[1, 0, NAME, 8, 0]), Err(NtStatus::ACCESS_VIOLATION));
        assert_eq!(call(&[1, 0, NAME, 8, OUT + 4]), Err(NtStatus::DATATYPE_MISALIGNMENT));
    }

    #[test]
    fn virtual_memory_calls_malicious_arguments() {
        let m = lmem();
        let alloc = |b, s| RawCall::new(Sysno::NtAllocateVirtualMemory, &[u64::MAX, b, 0, s, 0x3000, 4]);
        assert_eq!(local::decode(&alloc(0, BASE + 8), &m), Err(NtStatus::ACCESS_VIOLATION));
        assert_eq!(local::decode(&alloc(BASE, 0), &m), Err(NtStatus::ACCESS_VIOLATION));
        assert_eq!(local::decode(&alloc(BASE + 4, BASE + 8), &m), Err(NtStatus::DATATYPE_MISALIGNMENT));
        assert_eq!(local::decode(&alloc(0xdead_0000, BASE + 8), &m), Err(NtStatus::ACCESS_VIOLATION));
        assert_eq!(local::decode(&alloc(u64::MAX - 7, BASE + 8), &m), Err(NtStatus::ACCESS_VIOLATION));
        let prot = |old| RawCall::new(Sysno::NtProtectVirtualMemory, &[u64::MAX, BASE, BASE + 8, 2, old]);
        assert_eq!(local::decode(&prot(0), &m), Err(NtStatus::ACCESS_VIOLATION));
        assert_eq!(local::decode(&prot(BASE + 17), &m), Err(NtStatus::DATATYPE_MISALIGNMENT));
        let q = RawCall::new(Sysno::NtQueryVirtualMemory, &[u64::MAX, 0, 0, BUF, 48, BASE + 4]);
        assert_eq!(local::decode(&q, &m), Err(NtStatus::DATATYPE_MISALIGNMENT));
        // Wrong argc, for every local call.
        for desc in nt_types::SYSCALLS.iter().filter(|s| s.class == Class::Local) {
            let c = RawCall { nr: desc.nr as u32, argc: desc.argc + 1, args: [0; 16] };
            assert_eq!(local::decode(&c, &m), Err(NtStatus::INVALID_PARAMETER), "{}", desc.name);
        }
        // Broker calls never reach the local decoder.
        let c = RawCall::new(Sysno::NtClose, &[4]);
        assert_eq!(local::decode(&c, &m), Err(NtStatus::NOT_IMPLEMENTED));
    }

    #[test]
    fn loader_calls() {
        let m = lmem();
        put_unicode(&m, NAME, NAME + 16, "ntdll.dll");
        let c = RawCall::new(Sysno::LdrLoadDll, &[0, 0, NAME, OUT]);
        assert_eq!(
            local::decode(&c, &m),
            Ok(LocalRequest::LoadDll {
                search_flags: None,
                dll_path: None,
                characteristics: 0,
                name: wide("ntdll.dll"),
                handle_out: GuestPtr::new(OUT)
            })
        );
        // DllPath with bit 0 carries LOAD_LIBRARY_SEARCH_* flags; any other
        // pointer is a NUL-terminated search path (D908). DllCharacteristics
        // is read when given.
        let characteristics = field!(SLOTS, Slots.arg).cast::<u32>();
        m.write_pod(characteristics, &2).unwrap();
        let c = RawCall::new(Sysno::LdrLoadDll, &[0x801, characteristics.addr(), NAME, OUT]);
        assert!(matches!(
            local::decode(&c, &m),
            Ok(LocalRequest::LoadDll { search_flags: Some(0x800), characteristics: 2, .. })
        ));
        let c = RawCall::new(Sysno::LdrLoadDll, &[NAME + 16, 0, NAME, OUT]);
        match local::decode(&c, &m) {
            Ok(LocalRequest::LoadDll { search_flags: None, dll_path: Some(p), .. }) => assert_eq!(p, wide("ntdll.dll")),
            r => panic!("{r:?}"),
        }
        // An unreadable search path faults; one with no NUL within the
        // limit is too long.
        let c = RawCall::new(Sysno::LdrLoadDll, &[0xdead_0000, 0, NAME, OUT]);
        assert_eq!(local::decode(&c, &m), Err(NtStatus::ACCESS_VIOLATION), "unreadable DllPath");
        assert_eq!(local::read_wide_terminated(&m, NAME + 16, 3), Err(NtStatus::NAME_TOO_LONG));
        assert_eq!(local::read_wide_terminated(&m, NAME + 16, 9), Ok(wide("ntdll.dll")));
        let c = RawCall::new(Sysno::LdrLoadDll, &[0, 0xdead_0000, NAME, OUT]);
        assert_eq!(local::decode(&c, &m), Err(NtStatus::ACCESS_VIOLATION), "unreadable DllCharacteristics");
        let c = RawCall::new(Sysno::LdrGetDllHandle, &[1, 0, NAME, OUT]);
        assert!(matches!(local::decode(&c, &m), Ok(LocalRequest::GetDllHandle { .. })));
        // Null name, null or misaligned output.
        let c = RawCall::new(Sysno::LdrLoadDll, &[0, 0, 0, OUT]);
        assert_eq!(local::decode(&c, &m), Err(NtStatus::INVALID_PARAMETER));
        let c = RawCall::new(Sysno::LdrGetDllHandle, &[0, 0, NAME, 0]);
        assert_eq!(local::decode(&c, &m), Err(NtStatus::ACCESS_VIOLATION));
        let c = RawCall::new(Sysno::LdrGetDllHandle, &[0, 0, NAME, OUT + 3]);
        assert_eq!(local::decode(&c, &m), Err(NtStatus::DATATYPE_MISALIGNMENT));

        // ANSI procedure names, or ordinals.
        let ansi_buffer = field!(GuestPtr::<AnsiString>::new(NAME + 0x80), AnsiString.buffer);
        m.write(NAME + 0x100, b"NtClose").unwrap();
        m.write(NAME + 0x80, &[7, 0, 8, 0]).unwrap();
        m.write_pod(ansi_buffer, &BuffPtr::new(NAME + 0x100)).unwrap();
        let c = RawCall::new(Sysno::LdrGetProcedureAddress, &[0x3FF8_0000_0000, NAME + 0x80, 0, OUT]);
        assert_eq!(
            local::decode(&c, &m),
            Ok(LocalRequest::GetProcedureAddress {
                module: 0x3FF8_0000_0000,
                name: Some(b"NtClose".to_vec()),
                ordinal: 0,
                address_out: GuestPtr::new(OUT)
            })
        );
        let c = RawCall::new(Sysno::LdrGetProcedureAddress, &[0x3FF8_0000_0000, 0, 0xFFFF_FFFF_0000_0003, OUT]);
        assert!(matches!(local::decode(&c, &m), Ok(LocalRequest::GetProcedureAddress { name: None, ordinal: 3, .. })));
        // A name whose length exceeds its maximum, or whose buffer is
        // unmapped.
        m.write(NAME + 0x80, &[9, 0, 8, 0]).unwrap();
        let c = RawCall::new(Sysno::LdrGetProcedureAddress, &[0, NAME + 0x80, 0, OUT]);
        assert_eq!(local::decode(&c, &m), Err(NtStatus::INVALID_PARAMETER));
        m.write(NAME + 0x80, &[7, 0, 8, 0]).unwrap();
        m.write_pod(ansi_buffer, &BuffPtr::new(0xdead_0000)).unwrap();
        assert_eq!(local::decode(&c, &m), Err(NtStatus::ACCESS_VIOLATION));
    }

    #[test]
    fn m4_local_calls() {
        let m = lmem();
        let d = |nr, args: &[u64]| local::decode(&RawCall::new(nr, args), &m);
        assert_eq!(d(Sysno::LdrUnloadDll, &[0x1234]), Ok(LocalRequest::UnloadDll { base: 0x1234 }));
        assert_eq!(d(Sysno::LdrShutdownProcess, &[]), Ok(LocalRequest::ShutdownProcess));
        assert_eq!(
            d(Sysno::LdrAddRefDll, &[0xFFFF_FFFF_0000_0001, 8]),
            Ok(LocalRequest::AddRefDll { flags: 1, base: 8 }),
            "ULONG flags are truncated"
        );
        assert_eq!(d(Sysno::LdrDisableThreadCalloutsForDll, &[8]), Ok(LocalRequest::DisableThreadCallouts { base: 8 }));
        assert_eq!(d(Sysno::MinwineFailClosedThunk, &[0x1_0000_0007]), Ok(LocalRequest::FailClosedThunk { id: 7 }));
        assert_eq!(
            d(Sysno::NtQuerySystemTime, &[BASE + 4]),
            Ok(LocalRequest::QuerySystemTime { time_out: GuestPtr::new(BASE + 4) })
        );
        assert_eq!(
            d(Sysno::NtQueryPerformanceCounter, &[BASE, 0]),
            Ok(LocalRequest::QueryPerformanceCounter { counter_out: GuestPtr::new(BASE), frequency_out: None })
        );
        assert_eq!(
            d(Sysno::NtFlushInstructionCache, &[u64::MAX, 0, 0]),
            Ok(LocalRequest::FlushInstructionCache { process: Handle::CURRENT_PROCESS })
        );
        // Null and misaligned outputs.
        assert_eq!(d(Sysno::NtQuerySystemTime, &[0]), Err(NtStatus::ACCESS_VIOLATION));
        assert_eq!(d(Sysno::NtQuerySystemTime, &[BASE + 2]), Err(NtStatus::DATATYPE_MISALIGNMENT));
        assert_eq!(d(Sysno::NtQueryPerformanceCounter, &[0, BASE]), Err(NtStatus::ACCESS_VIOLATION));
        assert_eq!(d(Sysno::NtQueryPerformanceCounter, &[BASE, BASE + 1]), Err(NtStatus::DATATYPE_MISALIGNMENT));
    }

    #[test]
    fn apc_local_calls_carry_alertable_and_guest_values() {
        let m = lmem();
        let d = |nr, args: &[u64]| local::decode(&RawCall::new(nr, args), &m);
        // BOOLEAN: only the low byte counts (D245).
        assert_eq!(
            d(Sysno::NtDelayExecution, &[1, BASE]),
            Ok(LocalRequest::Delay { alertable: true, interval: 0x1234_0000 })
        );
        assert_eq!(
            d(Sysno::NtDelayExecution, &[0xFFFF_FF00, BASE]),
            Ok(LocalRequest::Delay { alertable: false, interval: 0x1234_0000 }),
            "undefined upper bits"
        );
        assert_eq!(d(Sysno::NtDelayExecution, &[1, 0]), Err(NtStatus::ACCESS_VIOLATION));
        assert_eq!(d(Sysno::NtDelayExecution, &[1, BASE + 2]), Err(NtStatus::DATATYPE_MISALIGNMENT));
        // NtQueueApcThread copies values only; nothing is read or checked here.
        assert_eq!(
            d(Sysno::NtQueueApcThread, &[u64::MAX - 1, 0xdead_0000, 1, 2, u64::MAX]),
            Ok(LocalRequest::QueueApc {
                thread: Handle::CURRENT_THREAD,
                routine: 0xdead_0000,
                arguments: [1, 2, u64::MAX]
            })
        );
        // NtTestAlert takes no argument; extra register values are ignored (D246).
        assert_eq!(d(Sysno::NtTestAlert, &[]), Ok(LocalRequest::TestAlert));
        // MinwineNextUserApc: an aligned, non-NULL record pointer (D249);
        // the runtime writes it.
        assert_eq!(d(Sysno::MinwineNextUserApc, &[BASE]), Ok(LocalRequest::NextUserApc { apc: GuestPtr::new(BASE) }));
        assert_eq!(d(Sysno::MinwineNextUserApc, &[0]), Err(NtStatus::ACCESS_VIOLATION));
        assert_eq!(d(Sysno::MinwineNextUserApc, &[BASE + 4]), Err(NtStatus::DATATYPE_MISALIGNMENT));
        // MinwineUserApcFrame (D252): 0 leaves, 1 enters, 2 queries; any other
        // action is refused.
        assert_eq!(d(Sysno::MinwineUserApcFrame, &[0]), Ok(LocalRequest::UserApcFrame { action: ApcFrame::Leave }));
        assert_eq!(d(Sysno::MinwineUserApcFrame, &[1]), Ok(LocalRequest::UserApcFrame { action: ApcFrame::Enter }));
        assert_eq!(d(Sysno::MinwineUserApcFrame, &[2]), Ok(LocalRequest::UserApcFrame { action: ApcFrame::Query }));
        assert_eq!(d(Sysno::MinwineUserApcFrame, &[3]), Err(NtStatus::INVALID_PARAMETER));
        assert_eq!(d(Sysno::MinwineUserApcFrame, &[u64::MAX]), Err(NtStatus::INVALID_PARAMETER));
    }

    #[test]
    fn timer_local_calls_copy_the_due_time_and_check_the_state_pointers() {
        let m = lmem();
        let d = |nr, args: &[u64]| local::decode(&RawCall::new(nr, args), &m);
        // NtSetTimer(Timer, DueTime, Routine, Context, Resume, Period,
        // PreviousState) (D253): the due time is read, the rest copied.
        assert_eq!(
            d(Sysno::NtSetTimer, &[0x40, BASE, 0x1400_1000, 7, 0xFFFF_FF01, 0xFFFF_FFFF_0000_0064, OUT]),
            Ok(LocalRequest::SetTimer {
                timer: Handle(0x40),
                due: 0x1234_0000,
                routine: 0x1400_1000,
                context: 7,
                resume: true,
                period: 100,
                previous: Some(GuestPtr::new(OUT)),
            }),
            "BOOLEAN and LONG take the low bits"
        );
        let due = field!(SLOTS, Slots.arg).cast::<i64>();
        m.write_pod(due, &-10_000).unwrap();
        assert!(matches!(
            d(Sysno::NtSetTimer, &[0x40, due.addr(), 0, 0, 0, 0, 0]),
            Ok(LocalRequest::SetTimer { due: -10_000, resume: false, period: 0, previous: None, .. })
        ));
        // The PreviousState BOOLEAN has no alignment.
        assert!(matches!(
            d(Sysno::NtSetTimer, &[0x40, BASE, 0, 0, 0, 0, OUT + 3]),
            Ok(LocalRequest::SetTimer { previous: Some(_), .. })
        ));
        // A negative period, before any pointer is looked at.
        assert_eq!(d(Sysno::NtSetTimer, &[0x40, 0, 0, 0, 0, 0xFFFF_FFFF, 0]), Err(NtStatus::INVALID_PARAMETER_6));
        assert_eq!(d(Sysno::NtSetTimer, &[0x40, BASE, 0, 0, 0, 0x8000_0000, 0]), Err(NtStatus::INVALID_PARAMETER_6));
        // DueTime: required, ULONG-aligned, readable.
        assert_eq!(d(Sysno::NtSetTimer, &[0x40, 0, 0, 0, 0, 0, 0]), Err(NtStatus::ACCESS_VIOLATION));
        assert_eq!(d(Sysno::NtSetTimer, &[0x40, BASE + 2, 0, 0, 0, 0, 0]), Err(NtStatus::DATATYPE_MISALIGNMENT));
        assert_eq!(d(Sysno::NtSetTimer, &[0x40, 0xdead_0000, 0, 0, 0, 0, 0]), Err(NtStatus::ACCESS_VIOLATION));
        assert_eq!(d(Sysno::NtSetTimer, &[0x40, u64::MAX - 3, 0, 0, 0, 0, 0]), Err(NtStatus::ACCESS_VIOLATION));
        // An unmapped PreviousState.
        assert_eq!(d(Sysno::NtSetTimer, &[0x40, BASE, 0, 0, 0, 0, 0xdead_0000]), Err(NtStatus::ACCESS_VIOLATION));
        assert_eq!(d(Sysno::NtSetTimer, &[0x40, BASE, 0, 0, 0, 0, u64::MAX]), Err(NtStatus::ACCESS_VIOLATION));
        // NtCancelTimer(Timer, CurrentState).
        assert_eq!(
            d(Sysno::NtCancelTimer, &[0x40, OUT + 1]),
            Ok(LocalRequest::CancelTimer { timer: Handle(0x40), current: Some(GuestPtr::new(OUT + 1)) })
        );
        assert_eq!(
            d(Sysno::NtCancelTimer, &[0x40, 0]),
            Ok(LocalRequest::CancelTimer { timer: Handle(0x40), current: None })
        );
        assert_eq!(d(Sysno::NtCancelTimer, &[0x40, 0xdead_0000]), Err(NtStatus::ACCESS_VIOLATION));
        // Wrong argc.
        let c = RawCall { nr: Sysno::NtSetTimer as u32, argc: 6, args: [0; 16] };
        assert_eq!(local::decode(&c, &m), Err(NtStatus::INVALID_PARAMETER));
    }
}

#[test]
fn timer_create_and_open_decode() {
    let m = mem();
    put_oa(&m, 0, "\\BaseNamedObjects\\t");
    // NtCreateTimer(TimerHandle, DesiredAccess, ObjectAttributes, TimerType) (D253).
    let c = |out, oa, ty| RawCall::new(Sysno::NtCreateTimer, &[out, 0x1F_0003, oa, ty]);
    assert!(matches!(
        d(c(OUT, 0, 0), &m),
        Ok(NtRequest::CreateSync {
            kind: SyncKind::Timer,
            access: 0x1F_0003,
            object: None,
            params: SyncParams::Timer { notification: true },
            ..
        })
    ));
    assert!(
        matches!(
            d(c(OUT, OA, 0xFFFF_FFFF_0000_0001), &m),
            Ok(NtRequest::CreateSync { object: Some(_), params: SyncParams::Timer { notification: false }, .. })
        ),
        "TIMER_TYPE is a 32-bit enum"
    );
    // A bad type is refused before the handle pointer is probed.
    assert_eq!(d(c(OUT, 0, 2), &m), Err(NtStatus::INVALID_PARAMETER));
    assert_eq!(d(c(0, 0, 7), &m), Err(NtStatus::INVALID_PARAMETER));
    // Null, misaligned or unmapped handle pointer, unreadable attributes.
    assert_eq!(d(c(0, 0, 0), &m), Err(NtStatus::ACCESS_VIOLATION));
    assert_eq!(d(c(OUT + 4, 0, 0), &m), Err(NtStatus::DATATYPE_MISALIGNMENT));
    assert_eq!(d(c(OUT, 0xdead_0000, 0), &m), Err(NtStatus::ACCESS_VIOLATION));
    // NtOpenTimer(TimerHandle, DesiredAccess, ObjectAttributes).
    let o = |out, oa| RawCall::new(Sysno::NtOpenTimer, &[out, 2, oa]);
    assert!(matches!(d(o(OUT, OA), &m), Ok(NtRequest::OpenSync { kind: SyncKind::Timer, access: 2, .. })));
    assert_eq!(d(o(0, OA), &m), Err(NtStatus::ACCESS_VIOLATION));
    assert_eq!(d(o(OUT, 0), &m), Err(NtStatus::INVALID_PARAMETER), "as NtOpenEvent");
    // Set and cancel are Local calls: never decoded as broker calls.
    assert_eq!(d(RawCall::new(Sysno::NtCancelTimer, &[0x40, 0]), &m), Err(NtStatus::NOT_IMPLEMENTED));
}

#[test]
fn alert_thread_carries_the_handle() {
    let m = mem();
    // Any handle value decodes; the NT layer checks it (D246).
    for h in [Handle::CURRENT_THREAD, Handle::CURRENT_PROCESS, Handle::NULL, Handle(0x7770)] {
        assert_eq!(d(RawCall::new(Sysno::NtAlertThread, &[h.0]), &m), Ok(NtRequest::AlertThread { thread: h }));
    }
}

#[test]
fn waits_carry_the_alertable_boolean() {
    nt_types::abi_struct! {
        #[layout(size = 16, no_padding, plain)]
        /// A one-handle list and a timeout, side by side at `OUT` (the
        /// test's own layout).
        #[repr(C)]
        #[derive(Clone, Copy)]
        struct WaitArgs {
            handle: u64 = 0,
            timeout: i64 = 8,
        }
    }
    let m = mem();
    let args = GuestPtr::<WaitArgs>::new(OUT);
    m.write_pod(args, &WaitArgs { handle: 7, timeout: -10 }).unwrap();
    let timeout = field!(args, WaitArgs.timeout).addr();
    let one = |alertable| d(RawCall::new(Sysno::NtWaitForSingleObject, &[4, alertable, timeout]), &m);
    assert_eq!(
        one(1),
        Ok(NtRequest::Wait { handles: vec![Handle(4)], all: false, alertable: true, timeout: Some(-10) })
    );
    assert!(matches!(one(0x100), Ok(NtRequest::Wait { alertable: false, .. })), "only the low byte");
    let many = |alertable| d(RawCall::new(Sysno::NtWaitForMultipleObjects, &[1, OUT, 1, alertable, 0]), &m);
    assert_eq!(
        many(0xFF),
        Ok(NtRequest::Wait { handles: vec![Handle(7)], all: false, alertable: true, timeout: None })
    );
    assert!(matches!(many(0), Ok(NtRequest::Wait { alertable: false, .. })));
    let saw = |alertable| d(RawCall::new(Sysno::NtSignalAndWaitForSingleObject, &[4, 8, alertable, 0]), &m);
    assert_eq!(
        saw(1),
        Ok(NtRequest::SignalAndWait { signal: Handle(4), wait: Handle(8), alertable: true, timeout: None })
    );
    assert!(matches!(saw(0xAB00), Ok(NtRequest::SignalAndWait { alertable: false, .. })));
}

#[test]
fn minwine_log_copies_a_bounded_message() {
    let m = mem();
    let log = |p: u64, n: u64| d(RawCall::new(Sysno::MinwineLog, &[p, n]), &m);
    assert_eq!(log(BUF, 5), Ok(NtRequest::Log { message: b"hello".to_vec() }));
    assert_eq!(log(0, 0), Ok(NtRequest::Log { message: Vec::new() }), "an empty message reads nothing");
    // The length is a ULONG: the upper half of the register is ignored.
    assert_eq!(log(BUF, 0xFFFF_FFFF_0000_0002), Ok(NtRequest::Log { message: b"he".to_vec() }));
    assert_eq!(log(NAME, MAX_LOG_LEN as u64).map(|_| ()), Ok(()));
    assert_eq!(log(NAME, MAX_LOG_LEN as u64 + 1), Err(NtStatus::INVALID_PARAMETER), "huge length");
    assert_eq!(log(0, 4), Err(NtStatus::ACCESS_VIOLATION), "null");
    assert_eq!(log(BUF + 8, 16), Err(NtStatus::ACCESS_VIOLATION), "past the mapping");
    assert_eq!(log(u64::MAX - 2, 8), Err(NtStatus::ACCESS_VIOLATION), "wrapping");
    assert_eq!(d(RawCall::new(Sysno::MinwineLog, &[BUF]), &m), Err(NtStatus::INVALID_PARAMETER), "wrong argc");
}

#[test]
fn section_calls_decode() {
    use crate::local::{LocalRequest, MapView};
    let m = mem();
    m.write_u64(OFF, 0x2000).unwrap();
    put_oa(&m, 0, r"\BaseNamedObjects\s");
    let create = |out: u64, oa: u64, size: u64| {
        RawCall::new(Sysno::NtCreateSection, &[out, 0xF001F, oa, size, 4, 0x800_0000, 0x44])
    };
    let Ok(NtRequest::CreateSection { handle_out, access, object, max_size, protection, attributes, file }) =
        d(create(OUT, OA, OFF), &m)
    else {
        panic!("decodes")
    };
    assert_eq!(
        (handle_out.addr(), access, max_size, protection, attributes, file),
        (OUT, 0xF001F, Some(0x2000), 4, 0x800_0000, Handle(0x44))
    );
    assert_eq!(object.unwrap().name, Some(wide(r"\BaseNamedObjects\s")));
    let Ok(NtRequest::CreateSection { object: None, max_size: None, .. }) = d(create(OUT, 0, 0), &m) else {
        panic!("NULL attributes and size")
    };
    m.write_u64(OFF, (-5i64) as u64).unwrap();
    let Ok(NtRequest::CreateSection { max_size: Some(u64::MAX), .. }) = d(create(OUT, 0, OFF), &m) else {
        panic!("a negative size reads as too big")
    };
    assert_eq!(d(create(0, 0, 0), &m), Err(NtStatus::ACCESS_VIOLATION));
    assert_eq!(d(create(OUT + 4, 0, 0), &m), Err(NtStatus::DATATYPE_MISALIGNMENT));
    assert_eq!(d(create(OUT, 0, OFF + 4), &m), Err(NtStatus::DATATYPE_MISALIGNMENT));
    assert_eq!(d(create(OUT, 0, 0x7000_0000), &m), Err(NtStatus::ACCESS_VIOLATION));
    assert_eq!(d(create(OUT, 0x7000_0000, 0), &m), Err(NtStatus::ACCESS_VIOLATION));
    let open = |out: u64, oa: u64| RawCall::new(Sysno::NtOpenSection, &[out, 4, oa]);
    assert!(matches!(d(open(OUT, OA), &m), Ok(NtRequest::OpenSection { access: 4, .. })));
    assert_eq!(d(open(OUT, 0), &m), Err(NtStatus::INVALID_PARAMETER));
    assert_eq!(d(open(OUT + 2, OA), &m), Err(NtStatus::DATATYPE_MISALIGNMENT));

    // The Local calls.
    let l = |nr, args: &[u64]| crate::local::decode(&RawCall::new(nr, args), &m);
    let (base, size) = (OUT, OUT + 8);
    m.write_u64(base, 0x5_0000).unwrap();
    m.write_u64(size, 0x3000).unwrap();
    m.write_u64(OFF, 0x1_0000).unwrap();
    let map = |off: u64| [0x48, u64::MAX, base, 0, 77, off, size, 1, 0x10_0000, 0xFFFF_FFFF_0000_0002];
    assert_eq!(
        l(Sysno::NtMapViewOfSection, &map(OFF)),
        Ok(LocalRequest::MapViewOfSection(MapView {
            section: Handle(0x48),
            process: Handle::CURRENT_PROCESS,
            base_ptr: GuestPtr::new(base),
            base: 0x5_0000,
            zero_bits: 0,
            commit_size: 77,
            offset_ptr: Some(GuestPtr::new(OFF)),
            offset: 0x1_0000,
            size_ptr: GuestPtr::new(size),
            size: 0x3000,
            inherit: 1,
            allocation_type: 0x10_0000,
            protect: 2,
        }))
    );
    let Ok(LocalRequest::MapViewOfSection(v)) = l(Sysno::NtMapViewOfSection, &map(0)) else { panic!() };
    assert_eq!((v.offset_ptr, v.offset), (None, 0), "a NULL offset is 0");
    let mut bad = map(OFF);
    bad[2] = 0;
    assert_eq!(l(Sysno::NtMapViewOfSection, &bad), Err(NtStatus::ACCESS_VIOLATION));
    bad[2] = base + 4;
    assert_eq!(l(Sysno::NtMapViewOfSection, &bad), Err(NtStatus::DATATYPE_MISALIGNMENT));
    assert_eq!(l(Sysno::NtMapViewOfSection, &map(OFF + 4)), Err(NtStatus::DATATYPE_MISALIGNMENT));
    assert_eq!(l(Sysno::NtMapViewOfSection, &map(0x7000_0000)), Err(NtStatus::ACCESS_VIOLATION));
    let mut bad = map(OFF);
    bad[6] = 0x7000_0000;
    assert_eq!(l(Sysno::NtMapViewOfSection, &bad), Err(NtStatus::ACCESS_VIOLATION));
    assert_eq!(l(Sysno::NtMapViewOfSection, &map(OFF)[..9]), Err(NtStatus::INVALID_PARAMETER), "argc");
    assert_eq!(
        l(Sysno::NtUnmapViewOfSection, &[u64::MAX, 0x5_0123]),
        Ok(LocalRequest::UnmapViewOfSection { process: Handle::CURRENT_PROCESS, base: 0x5_0123 })
    );
    assert_eq!(
        l(Sysno::NtFlushVirtualMemory, &[u64::MAX, base, size, IOSB]),
        Ok(LocalRequest::FlushVirtualMemory {
            process: Handle::CURRENT_PROCESS,
            base_ptr: GuestPtr::new(base),
            base: 0x5_0000,
            size_ptr: GuestPtr::new(size),
            size: 0x3000,
            io_status: GuestPtr::new(IOSB),
        })
    );
    assert_eq!(l(Sysno::NtFlushVirtualMemory, &[u64::MAX, base, size, 0]), Err(NtStatus::ACCESS_VIOLATION));
    assert_eq!(l(Sysno::NtFlushVirtualMemory, &[u64::MAX, base, size, IOSB + 4]), Err(NtStatus::DATATYPE_MISALIGNMENT));
    assert_eq!(l(Sysno::NtFlushVirtualMemory, &[u64::MAX, 0, size, IOSB]), Err(NtStatus::ACCESS_VIOLATION));
    // Broker and Local numbers do not cross.
    assert_eq!(d(RawCall::new(Sysno::NtMapViewOfSection, &[0; 10]), &m), Err(NtStatus::NOT_IMPLEMENTED));
    assert_eq!(l(Sysno::NtCreateSection, &[0; 7]), Err(NtStatus::NOT_IMPLEMENTED));
}

/// M9 Task 14 (D278): `MinwineCreateProcess`'s request block is copied in
/// once, with every bound and pointer checked; `NtOpenProcess` and
/// `NtGetNextProcess` decode their arguments.
mod create_process {
    use super::*;
    use crate::local::LocalRequest;
    use nt_types::create_process::{self as cp, CreateProcessRequest as R};

    const BLOCK: u64 = 0x80_000;
    const STR: u64 = 0x90_000;

    fn blk() -> GuestPtr<R> {
        GuestPtr::new(BLOCK)
    }

    fn cmem() -> VecMemory {
        let m = mem();
        m.map(BLOCK, 0x200);
        m.map(STR, 0x1000);
        // image "C:\a.exe" at STR, command line "a b" at STR+0x100, the
        // environment "A=1\0\0" at STR+0x200, the directory "C:\" at
        // STR+0x300, two handles at STR+0x400.
        let put =
            |at: u64, s: &[u16]| m.write(at, &s.iter().flat_map(|u| u.to_le_bytes()).collect::<Vec<u8>>()).unwrap();
        put(STR, &wide(r"C:\a.exe"));
        put(STR + 0x100, &wide("a b"));
        put(STR + 0x200, &[b'A' as u16, b'=' as u16, b'1' as u16, 0, 0]);
        put(STR + 0x300, &wide(r"C:\"));
        m.write_pod(GuestPtr::new(STR + 0x400), &[0x10u64, 0x14]).unwrap();
        let r = R {
            image: STR,
            image_len: 8,
            creation_flags: cp::CREATE_SUSPENDED,
            command_line: STR + 0x100,
            command_line_len: 3,
            startup_flags: cp::STARTF_USESTDHANDLES,
            environment: STR + 0x200,
            environment_len: 5,
            flags: cp::FLAG_INHERIT_HANDLES | cp::FLAG_HANDLE_LIST,
            current_directory: STR + 0x300,
            current_directory_len: 3,
            handle_count: 2,
            handle_list: STR + 0x400,
            std_handles: [0x20, 0x24, 0x28],
            ..R::default()
        };
        m.write_pod(blk(), &r).unwrap();
        m
    }

    fn call(block: u64) -> RawCall {
        RawCall::new(Sysno::MinwineCreateProcess, &[block])
    }

    #[test]
    fn the_request_block_is_copied_in() {
        let m = cmem();
        let Ok(LocalRequest::CreateProcess(r)) = local::decode(&call(BLOCK), &m) else { panic!() };
        assert_eq!(r.block, GuestPtr::new(BLOCK));
        assert_eq!(r.image, wide(r"C:\a.exe"));
        assert_eq!(r.command_line, wide("a b"));
        assert_eq!(r.environment, vec![b'A' as u16, b'=' as u16, b'1' as u16, 0, 0]);
        assert_eq!(r.current_directory, wide(r"C:\"));
        assert_eq!(r.creation_flags, cp::CREATE_SUSPENDED);
        assert_eq!(r.startup_flags, cp::STARTF_USESTDHANDLES);
        assert_eq!(r.handle_list, Some(vec![Handle(0x10), Handle(0x14)]));
        assert_eq!(r.std_handles, [Handle(0x20), Handle(0x24), Handle(0x28)]);
        // Without the list flag the list is not read, whatever its pointer.
        m.write_pod(field!(blk(), R.flags), &cp::FLAG_INHERIT_HANDLES).unwrap();
        m.write_pod(field!(blk(), R.handle_list), &0xdead_0000).unwrap();
        let Ok(LocalRequest::CreateProcess(r)) = local::decode(&call(BLOCK), &m) else { panic!() };
        assert_eq!(r.handle_list, None);
        assert_eq!(r.pseudoconsole, None, "no attribute, whatever the field holds");
        // The pseudoconsole attribute's HPCON (D655 item 4).
        m.write_pod(field!(blk(), R.flags), &cp::FLAG_PSEUDOCONSOLE).unwrap();
        m.write_pod(field!(blk(), R.pseudoconsole), &0x5C0_0010).unwrap();
        let Ok(LocalRequest::CreateProcess(r)) = local::decode(&call(BLOCK), &m) else { panic!() };
        assert_eq!(r.pseudoconsole, Some(0x5C0_0010));
        assert_eq!(r.runtime_data, None, "no runtime data, whatever its fields hold");
        // The runtime data, copied in once (D674 item 7): its bytes as given,
        // unaligned and of any length up to 65,535.
        m.write_pod(field!(blk(), R.flags), &cp::FLAG_RUNTIME_DATA).unwrap();
        m.write(STR + 0x501, &[1, 2, 3, 4, 5]).unwrap();
        m.write_pod(field!(blk(), R.runtime_data), &(STR + 0x501)).unwrap();
        m.write_pod(field!(blk(), R.runtime_data_len), &5).unwrap();
        let Ok(LocalRequest::CreateProcess(r)) = local::decode(&call(BLOCK), &m) else { panic!() };
        m.write(STR + 0x501, &[9]).unwrap();
        assert_eq!(r.runtime_data, Some(vec![1, 2, 3, 4, 5]));
        // wShowWindow counts only with STARTF_USESHOWWINDOW (D1138).
        m.write_pod(field!(blk(), R.show_window), &7).unwrap();
        let Ok(LocalRequest::CreateProcess(r)) = local::decode(&call(BLOCK), &m) else { panic!() };
        assert_eq!(r.show_window, None);
        m.write_pod(field!(blk(), R.startup_flags), &cp::STARTF_USESHOWWINDOW).unwrap();
        let Ok(LocalRequest::CreateProcess(r)) = local::decode(&call(BLOCK), &m) else { panic!() };
        assert_eq!(r.show_window, Some(7));
        assert_eq!(r.pseudoconsole, None);
        assert_eq!((r.parent_process, r.job_list), (None, vec![]), "no such attributes");
        // The parent and the job list (D1110).
        m.write_pod(field!(blk(), R.flags), &(cp::FLAG_PARENT_PROCESS | cp::FLAG_JOB_LIST)).unwrap();
        m.write_pod(field!(blk(), R.parent_process), &0x30).unwrap();
        m.write_pod(field!(blk(), R.job_list), &(STR + 0x400)).unwrap();
        m.write_pod(field!(blk(), R.job_count), &2).unwrap();
        let Ok(LocalRequest::CreateProcess(r)) = local::decode(&call(BLOCK), &m) else { panic!() };
        assert_eq!((r.parent_process, r.job_list), (Some(Handle(0x30)), vec![Handle(0x10), Handle(0x14)]));
        // An empty command line is allowed (the runtime gets none).
        m.write_pod(field!(blk(), R.command_line_len), &0).unwrap();
        assert!(local::decode(&call(BLOCK), &m).is_ok());
    }

    #[test]
    fn malicious_request_blocks() {
        let bad = |edit: &dyn Fn(&VecMemory), want: NtStatus| {
            let m = cmem();
            edit(&m);
            assert_eq!(local::decode(&call(BLOCK), &m).err(), Some(want));
        };
        let w32 = |f: GuestPtr<u32>, v: u32| move |m: &VecMemory| m.write_pod(f, &v).unwrap();
        let w64 = |f: GuestPtr<u64>, v: u64| move |m: &VecMemory| m.write_pod(f, &v).unwrap();
        // The block itself.
        assert_eq!(local::decode(&call(0), &cmem()).err(), Some(NtStatus::ACCESS_VIOLATION));
        assert_eq!(local::decode(&call(BLOCK + 4), &cmem()).err(), Some(NtStatus::DATATYPE_MISALIGNMENT));
        assert_eq!(local::decode(&call(0xdead_0000), &cmem()).err(), Some(NtStatus::ACCESS_VIOLATION));
        // Past the mapping: the block's last bytes are not readable.
        assert_eq!(local::decode(&call(BLOCK + 0x200 - 64), &cmem()).err(), Some(NtStatus::ACCESS_VIOLATION));
        // Unknown flags, huge lengths, NULL and unmapped strings.
        bad(&w32(field!(blk(), R.flags), cp::FLAGS_VALID + 1), NtStatus::INVALID_PARAMETER);
        bad(&w32(field!(blk(), R.flags), u32::MAX), NtStatus::INVALID_PARAMETER);
        // wShowWindow is a WORD, with and without the runtime data (D1138).
        bad(&w32(field!(blk(), R.show_window), 0x1_0000), NtStatus::INVALID_PARAMETER);
        let runtime = |len: u32, data: u64| {
            move |m: &VecMemory| {
                m.write_pod(field!(blk(), R.flags), &cp::FLAG_RUNTIME_DATA).unwrap();
                m.write_pod(field!(blk(), R.runtime_data_len), &len).unwrap();
                m.write_pod(field!(blk(), R.runtime_data), &data).unwrap();
            }
        };
        bad(
            &|m: &VecMemory| {
                runtime(4, STR)(m);
                m.write_pod(field!(blk(), R.show_window), &0x8000_0000).unwrap();
            },
            NtStatus::INVALID_PARAMETER,
        );
        // Its length: 1 to 65,535 bytes (cbReserved2 is a WORD).
        bad(&runtime(0, STR), NtStatus::INVALID_PARAMETER);
        bad(&runtime(cp::MAX_RUNTIME_DATA + 1, STR), NtStatus::INVALID_PARAMETER);
        bad(&runtime(u32::MAX, STR), NtStatus::INVALID_PARAMETER);
        // A NULL, unmapped, or partly mapped buffer.
        bad(&runtime(4, 0), NtStatus::ACCESS_VIOLATION);
        bad(&runtime(4, 0xdead_0000), NtStatus::ACCESS_VIOLATION);
        bad(&runtime(4, u64::MAX - 1), NtStatus::ACCESS_VIOLATION);
        bad(&runtime(cp::MAX_RUNTIME_DATA, STR), NtStatus::ACCESS_VIOLATION);
        // A debug object without its flag (D1326).
        bad(&w32(field!(blk(), R.debug_object), 4), NtStatus::INVALID_PARAMETER);
        // The job list (D1110).
        let jobs = |count: u32, list: u64| {
            move |m: &VecMemory| {
                m.write_pod(field!(blk(), R.flags), &cp::FLAG_JOB_LIST).unwrap();
                m.write_pod(field!(blk(), R.job_count), &count).unwrap();
                m.write_pod(field!(blk(), R.job_list), &list).unwrap();
            }
        };
        bad(&jobs(0, STR), NtStatus::INVALID_PARAMETER);
        bad(&jobs(cp::MAX_JOBS + 1, STR), NtStatus::INVALID_PARAMETER);
        bad(&jobs(1, 0), NtStatus::ACCESS_VIOLATION);
        bad(&jobs(2, 0xdead_0000), NtStatus::ACCESS_VIOLATION);
        bad(&w32(field!(blk(), R.image_len), cp::MAX_STRING + 1), NtStatus::INVALID_PARAMETER);
        bad(&w32(field!(blk(), R.command_line_len), u32::MAX), NtStatus::INVALID_PARAMETER);
        bad(&w32(field!(blk(), R.environment_len), cp::MAX_ENVIRONMENT + 1), NtStatus::INVALID_PARAMETER);
        bad(&w32(field!(blk(), R.current_directory_len), cp::MAX_STRING + 1), NtStatus::INVALID_PARAMETER);
        bad(&w64(field!(blk(), R.image), 0), NtStatus::ACCESS_VIOLATION);
        bad(&w64(field!(blk(), R.command_line), 0xdead_0000), NtStatus::ACCESS_VIOLATION);
        bad(&w32(field!(blk(), R.image_len), 0x900), NtStatus::ACCESS_VIOLATION);
        // A path is never empty; the environment ends with its double NUL.
        bad(&w32(field!(blk(), R.image_len), 0), NtStatus::INVALID_PARAMETER);
        bad(&w32(field!(blk(), R.current_directory_len), 0), NtStatus::INVALID_PARAMETER);
        bad(&w32(field!(blk(), R.environment_len), 4), NtStatus::INVALID_PARAMETER);
        bad(&w32(field!(blk(), R.environment_len), 1), NtStatus::INVALID_PARAMETER);
        // The handle list.
        bad(&w32(field!(blk(), R.handle_count), cp::MAX_HANDLES + 1), NtStatus::INVALID_PARAMETER);
        bad(&w64(field!(blk(), R.handle_list), 0), NtStatus::ACCESS_VIOLATION);
        bad(&w32(field!(blk(), R.handle_count), 0x300), NtStatus::ACCESS_VIOLATION);
        // A Local number is not a Broker call, and back.
        assert_eq!(decode(&call(BLOCK), &cmem(), &Limits::default()).err(), Some(NtStatus::NOT_IMPLEMENTED));
    }

    #[test]
    fn open_process_and_get_next_process_decode() {
        let m = mem();
        m.write_pod(field!(oa(), Oa.length), &(Oa::SIZE as u32)).unwrap();
        m.write_pod(GuestPtr::new(OUT + 0x40), &ClientId { unique_process: 0x88, unique_thread: 0 }).unwrap();
        let d = |c: RawCall| decode(&c, &m, &Limits::default());
        let open = |out, oa_ptr, cid| RawCall::new(Sysno::NtOpenProcess, &[out, 0x1000, oa_ptr, cid]);
        assert!(matches!(
            d(open(OUT, OA, OUT + 0x40)),
            Ok(NtRequest::OpenProcess { access: 0x1000, client_id: Some((0x88, 0)), .. })
        ));
        assert!(matches!(d(open(OUT, OA, 0)), Ok(NtRequest::OpenProcess { client_id: None, .. })));
        assert_eq!(d(open(0, OA, OUT + 0x40)).err(), Some(NtStatus::ACCESS_VIOLATION));
        assert_eq!(d(open(OUT + 2, OA, OUT + 0x40)).err(), Some(NtStatus::DATATYPE_MISALIGNMENT));
        assert_eq!(d(open(OUT, 0, OUT + 0x40)).err(), Some(NtStatus::INVALID_PARAMETER));
        // D992: an open by id reads no Length; a named one still checks it.
        let zeroed = OUT + 0x80;
        assert!(matches!(
            d(open(OUT, zeroed, OUT + 0x40)),
            Ok(NtRequest::OpenProcess { client_id: Some((0x88, 0)), .. })
        ));
        let thread = RawCall::new(Sysno::NtOpenThread, &[OUT, 0x40, zeroed, OUT + 0x40]);
        assert!(matches!(d(thread), Ok(NtRequest::OpenThread { client_id: Some((0x88, 0)), .. })));
        m.write_pod(GuestPtr::new(zeroed + 0x10), &(OUT + 0x40)).unwrap();
        assert_eq!(d(open(OUT, zeroed, OUT + 0x40)).err(), Some(NtStatus::INVALID_PARAMETER));
        assert_eq!(d(open(OUT, 0xdead_0000, OUT + 0x40)).err(), Some(NtStatus::ACCESS_VIOLATION));
        assert_eq!(d(open(OUT, OA, 0xdead_0000)).err(), Some(NtStatus::ACCESS_VIOLATION));
        assert_eq!(d(open(OUT, OA, u64::MAX - 3)).err(), Some(NtStatus::ACCESS_VIOLATION));
        let next = |out| RawCall::new(Sysno::NtGetNextProcess, &[0, 0x1000, 2, 1, out]);
        assert!(matches!(
            d(next(OUT)),
            Ok(NtRequest::GetNextProcess { process: Handle::NULL, access: 0x1000, attributes: 2, flags: 1, .. })
        ));
        assert_eq!(d(next(0)).err(), Some(NtStatus::ACCESS_VIOLATION));
        assert_eq!(d(next(OUT + 1)).err(), Some(NtStatus::DATATYPE_MISALIGNMENT));
    }
}

#[test]
fn create_named_pipe_file_decodes() {
    // D282: 14 arguments; the timeout pointer may be NULL.
    let m = mem();
    put_oa(&m, 0x40, "");
    let c = |out, oa, iosb, timeout| {
        RawCall::new(
            Sysno::NtCreateNamedPipeFile,
            &[out, 0x8010_0100, oa, iosb, 3, 2, 0x20, 0, 0, 1, 1, 4096, 8192, timeout],
        )
    };
    let Ok(NtRequest::CreateNamedPipeFile(cp)) = d(c(OUT, OA, IOSB, OFF), &m) else { panic!("decoded") };
    assert_eq!(cp.object.root, Handle(0x40));
    assert_eq!(cp.object.name.as_deref(), Some(&[][..]));
    assert_eq!(
        (cp.access, cp.share_access, cp.disposition, cp.options, cp.completion_mode, cp.max_instances),
        (0x8010_0100, 3, 2, 0x20, 1, 1)
    );
    assert_eq!((cp.inbound_quota, cp.outbound_quota, cp.default_timeout), (4096, 8192, Some(-1)));
    let Ok(NtRequest::CreateNamedPipeFile(cp)) = d(c(OUT, OA, IOSB, 0), &m) else { panic!("decoded") };
    assert_eq!(cp.default_timeout, None);
    // Bad pointers and the argument count.
    assert_eq!(d(c(0, OA, IOSB, 0), &m), Err(NtStatus::ACCESS_VIOLATION));
    assert_eq!(d(c(OUT + 4, OA, IOSB, 0), &m), Err(NtStatus::DATATYPE_MISALIGNMENT));
    assert_eq!(d(c(OUT, OA, 0, 0), &m), Err(NtStatus::ACCESS_VIOLATION));
    assert_eq!(d(c(OUT, OA, IOSB, 0x7000_0000), &m), Err(NtStatus::ACCESS_VIOLATION));
    assert_eq!(d(c(OUT, 0x7000_0000, IOSB, 0), &m), Err(NtStatus::ACCESS_VIOLATION));
    let mut short = c(OUT, OA, IOSB, 0);
    short.argc = 13;
    assert_eq!(d(short, &m), Err(NtStatus::INVALID_PARAMETER));
}

#[test]
fn fs_control_file_decodes() {
    // D282: (FileHandle, Event, ApcRoutine, ApcContext, IoStatusBlock,
    // FsControlCode, InputBuffer, InputBufferLength, OutputBuffer,
    // OutputBufferLength); the input is copied in, the output length bounded.
    let m = mem();
    let c = |input, ilen, output, olen| {
        RawCall::new(Sysno::NtFsControlFile, &[8, 4, 0x1000, 0x55, IOSB, 0x11_400C, input, ilen, output, olen])
    };
    assert_eq!(
        d(c(BUF, 5, OUT, 1000), &m),
        Ok(NtRequest::FsControlFile {
            file: Handle(8),
            notify: IoNotify { event: Handle(4), apc_routine: 0x1000, apc_context: 0x55 },
            io_status: GuestPtr::new(IOSB),
            code: 0x11_400C,
            input: b"hello".to_vec(),
            output: GuestPtr::new(OUT),
            output_length: 64,
        })
    );
    assert_eq!(d(c(0, 4, OUT, 16), &m), Err(NtStatus::ACCESS_VIOLATION));
    assert_eq!(d(c(BUF, 0, 0, 16), &m), Err(NtStatus::ACCESS_VIOLATION));
    assert_eq!(d(c(BUF, 0, u64::MAX - 4, 16), &m), Err(NtStatus::ACCESS_VIOLATION));
    assert_eq!(d(c(BUF, 1 << 20, OUT, 16), &m), Err(NtStatus::INVALID_PARAMETER));
    assert_eq!(d(c(0x7000_0000, 8, OUT, 16), &m), Err(NtStatus::ACCESS_VIOLATION));
    let c0 = RawCall::new(Sysno::NtFsControlFile, &[8, 0, 0, 0, 0, 0x11_400C, 0, 0, OUT, 16]);
    assert_eq!(d(c0, &m), Err(NtStatus::ACCESS_VIOLATION));
}

#[test]
fn device_io_control_file_decodes() {
    // D575: (FileHandle, Event, ApcRoutine, ApcContext, IoStatusBlock,
    // IoControlCode, InputBuffer, InputBufferLength, OutputBuffer,
    // OutputBufferLength); the input is copied in, the output left as given.
    let m = mem();
    let c = |iosb, input, ilen, output, olen| {
        RawCall::new(Sysno::NtDeviceIoControlFile, &[8, 4, 0x1000, 0x55, iosb, 0x39_0004, input, ilen, output, olen])
    };
    let expect = |input: &[u8], input_length, output, output_length| {
        Ok(NtRequest::DeviceIoControlFile {
            file: Handle(8),
            notify: IoNotify { event: Handle(4), apc_routine: 0x1000, apc_context: 0x55 },
            io_status: GuestPtr::new(IOSB),
            code: 0x39_0004,
            input: input.to_vec(),
            input_length,
            output: GuestPtr::new(output),
            output_length,
            output_data: Vec::new(),
        })
    };
    assert_eq!(d(c(IOSB, BUF, 5, OUT, 1000), &m), expect(b"hello", 5, OUT, 1000), "the output length is kept");
    // A NULL input is no input, whatever its length (cng-ioctl-input-len-no-buf).
    assert_eq!(d(c(IOSB, 0, 16, OUT, 16), &m), expect(b"", 16, OUT, 16));
    // A NULL output goes to the device, which answers it (cng-ioctl-null-out16).
    assert_eq!(d(c(IOSB, 0, 0, 0, 16), &m), expect(b"", 0, 0, 16));
    assert_eq!(d(c(IOSB, 0, 0, OUT, u32::MAX as u64), &m), expect(b"", 0, OUT, u32::MAX), "no bound at decode");
    // The upper halves of the ULONG arguments are ignored.
    let hi = RawCall::new(
        Sysno::NtDeviceIoControlFile,
        &[8, 4, 0x1000, 0x55, IOSB, 0xFFFF_FFFF_0039_0004, BUF, 0xAB00_0000_0000_0005, OUT, 0xCD00_0000_0000_0010],
    );
    assert_eq!(d(hi, &m), expect(b"hello", 5, OUT, 16));
    // The IO_STATUS_BLOCK first (cng-ioctl-null-iosb), then its alignment.
    assert_eq!(d(c(0, 0, 0, 0, 16), &m), Err(NtStatus::ACCESS_VIOLATION));
    assert_eq!(d(c(IOSB + 1, BUF, 5, OUT, 16), &m), Err(NtStatus::DATATYPE_MISALIGNMENT));
    // A wrapping output, an unreadable or oversized input.
    assert_eq!(d(c(IOSB, BUF, 0, u64::MAX - 4, 16), &m), Err(NtStatus::ACCESS_VIOLATION));
    assert_eq!(d(c(IOSB, 0x7000_0000, 8, OUT, 16), &m), Err(NtStatus::ACCESS_VIOLATION));
    assert_eq!(d(c(IOSB, BUF, 1 << 20, OUT, 16), &m), Err(NtStatus::INVALID_PARAMETER));
    assert_eq!(d(c(IOSB, BUF, 0, OUT, 16), &m), expect(b"", 0, OUT, 16), "a zero-length input");
}

#[test]
fn a_hid_report_request_copies_its_output_buffer_in() {
    // D943: IOCTL_HID_GET_FEATURE (METHOD_OUT_DIRECT) names its report in
    // the output buffer's first byte; IOCTL_HID_SET_FEATURE (IN_DIRECT)
    // may carry the report there.
    let m = mem();
    let c = |code: u64, output, olen| {
        RawCall::new(Sysno::NtDeviceIoControlFile, &[8, 0, 0, 0, IOSB, code, 0, 0, output, olen])
    };
    for code in [0xB_0192u64, 0xB_0191] {
        let Ok(NtRequest::DeviceIoControlFile { output_data, .. }) = d(c(code, BUF, 5), &m) else { panic!() };
        assert_eq!(output_data, b"hello");
    }
    // Other methods and devices leave it; NULL or empty copies nothing.
    let Ok(NtRequest::DeviceIoControlFile { output_data, .. }) = d(c(0xB_0193, BUF, 5), &m) else { panic!() };
    assert!(output_data.is_empty());
    let Ok(NtRequest::DeviceIoControlFile { output_data, .. }) = d(c(0xB_0192, 0, 5), &m) else { panic!() };
    assert!(output_data.is_empty());
    // An unreadable or oversized output buffer.
    assert_eq!(d(c(0xB_0192, 0x7000_0000, 8), &m), Err(NtStatus::ACCESS_VIOLATION));
    assert_eq!(d(c(0xB_0192, BUF, 0x800_0000), &m), Err(NtStatus::INVALID_PARAMETER));
}

#[test]
fn hid_device_decodes() {
    let m = mem();
    let call = RawCall::new(Sysno::MinwineHidDevice, &[0xFFFF_FFFF_0000_0003, OUT, 0xAB00_0000_0000_0690]);
    assert_eq!(d(call, &m), Ok(NtRequest::HidDevice { index: 3, record: GuestPtr::new(OUT), length: 0x690 }));
}

#[test]
fn gpu_share_decodes() {
    use crate::gpushare::{Kind, Request, Source};
    use nt_types::gpushare::{MAX_INFO, by, kind, op};
    let m = mem();
    let bad = Err(NtStatus::INVALID_PARAMETER);
    let of = |operation: u32, args: &[u64]| {
        for i in 0..8 {
            m.write_pod(GuestPtr::new(OUT).add(i), &args.get(i).copied().unwrap_or_default()).unwrap();
        }
        match d(RawCall::new(Sysno::MinwineGpuShare, &[0xAB00_0000_0000_0000 | u64::from(operation), OUT]), &m) {
            Ok(NtRequest::GpuShare { request, block }) => {
                assert_eq!(block, GuestPtr::new(OUT));
                Ok(request)
            }
            Ok(r) => panic!("{r:?}"),
            Err(e) => Err(e),
        }
    };
    // An object, by handle or by number, of a kind.
    let open = Request::Open { source: Source::Handle(Handle(8)), kind: Kind::Sync };
    assert_eq!(of(op::OPEN, &[by::HANDLE, 8, kind::SYNC]), Ok(open));
    let open = Request::Open { source: Source::Global(0x4000_0004), kind: Kind::KeyedMutex };
    assert_eq!(of(op::OPEN, &[by::GLOBAL, 0x4000_0004, kind::KEYED_MUTEX]), Ok(open));
    assert_eq!(of(op::OPEN, &[2, 8, kind::SYNC]), bad);
    assert_eq!(of(op::OPEN, &[by::HANDLE, 8, 3]), bad);
    assert_eq!(of(op::CLOSE, &[8, 3]), bad);
    assert_eq!(of(99, &[]), bad);
    // A description, copied in and bounded.
    let hello = Request::SetInfo { resource: Handle(8), data: b"hello".to_vec() };
    assert_eq!(of(op::SET_INFO, &[8, BUF, 5]), Ok(hello));
    assert_eq!(of(op::SET_INFO, &[8, 0, 0]), Ok(Request::SetInfo { resource: Handle(8), data: vec![] }));
    assert_eq!(of(op::SET_INFO, &[8, BUF, MAX_INFO as u64 + 1]), bad);
    assert_eq!(of(op::SET_INFO, &[8, BUF, u64::MAX]), bad);
    for (at, len) in [(0, 5), (BUF + 8, 8), (u64::MAX - 1, 8), (0x7000_0000, 1)] {
        assert_eq!(of(op::SET_INFO, &[8, at, len]), Err(NtStatus::ACCESS_VIOLATION));
    }
    // The objects, and OBJECT_ATTRIBUTES' members.
    for (i, h) in [8u64, 12].iter().enumerate() {
        m.write_pod(GuestPtr::new(IOSB).add(i), h).unwrap();
    }
    let text: Vec<u8> = wide("gpu").iter().flat_map(|u| u.to_le_bytes()).collect();
    m.write(NAME, &text).unwrap();
    let object = ObjectAttributes { root: Handle(4), name: Some(wide("gpu")), attributes: 2 };
    let share = Request::Share { objects: vec![Handle(8), Handle(12)], object, access: 1 };
    assert_eq!(of(op::SHARE, &[IOSB, 2, 4, NAME, 6, 2, 1]), Ok(share));
    let object = ObjectAttributes { root: Handle::NULL, name: None, attributes: 0 };
    let share = Request::Share { objects: vec![Handle(8)], object, access: 1 };
    assert_eq!(of(op::SHARE, &[IOSB, 1, 0, 0, 0, 0, 1]), Ok(share));
    assert_eq!(of(op::SHARE, &[IOSB, 0, 0, 0, 0, 0, 1]), bad);
    assert_eq!(of(op::SHARE, &[IOSB, 4, 0, 0, 0, 0, 1]), bad);
    assert_eq!(of(op::SHARE, &[IOSB, 3, 0, 0, 0, 0, 1]), Err(NtStatus::ACCESS_VIOLATION));
    assert_eq!(of(op::SHARE, &[IOSB, 1, 0, NAME, 5, 0, 1]), Err(NtStatus::OBJECT_NAME_INVALID));
    assert_eq!(of(op::SHARE, &[IOSB, 1, 0, NAME, 0x1_0000, 0, 1]), bad);
    assert_eq!(of(op::SHARE, &[IOSB, 1, 0, 0, 6, 0, 1]), Err(NtStatus::ACCESS_VIOLATION));
    // A wait without an event.
    let take = Request::Acquire { mutex: Handle(8), key: u64::MAX, event: None };
    assert_eq!(of(op::ACQUIRE, &[8, u64::MAX, 0]), Ok(take));
    // The block itself.
    for at in [0, 0x7000_0000, OUT + 0xF0, u64::MAX - 7] {
        assert_eq!(d(RawCall::new(Sysno::MinwineGpuShare, &[1, at]), &m), Err(NtStatus::ACCESS_VIOLATION));
    }
}

#[test]
fn console_decodes() {
    // D651: (Handle, Operation, Input, InputLength, Output, OutputLength,
    // ReturnLength); the input copied in, the output a range, both bounded.
    let m = mem();
    let max = nt_types::console::MAX_TRANSFER as u64;
    let c =
        |input, ilen, output, olen, ret| RawCall::new(Sysno::MinwineConsole, &[8, 5, input, ilen, output, olen, ret]);
    let expect = |input: &[u8], output, output_length, return_length: Option<u64>| {
        Ok(NtRequest::Console {
            handle: Handle(8),
            op: 5,
            input: input.to_vec(),
            output: GuestPtr::new(output),
            output_length,
            return_length: return_length.map(GuestPtr::new),
        })
    };
    assert_eq!(d(c(BUF, 5, OUT, 64, OUT + 64), &m), expect(b"hello", OUT, 64, Some(OUT + 64)));
    assert_eq!(d(c(0, 0, 0, 0, 0), &m), expect(b"", 0, 0, None), "no input, no output, no length");
    assert_eq!(d(c(BUF, 0, OUT, max, 0), &m), expect(b"", OUT, max as u32, None), "the largest output");
    // NULL with a length, an unreadable input, a wrapping output.
    assert_eq!(d(c(0, 4, OUT, 4, 0), &m), Err(NtStatus::ACCESS_VIOLATION));
    assert_eq!(d(c(BUF, 4, 0, 4, 0), &m), Err(NtStatus::ACCESS_VIOLATION));
    assert_eq!(d(c(0x7000_0000, 4, OUT, 4, 0), &m), Err(NtStatus::ACCESS_VIOLATION));
    assert_eq!(d(c(BUF + 8, 8, OUT, 4, 0), &m), Err(NtStatus::ACCESS_VIOLATION), "past the mapping");
    assert_eq!(d(c(BUF, 4, u64::MAX - 4, 16, 0), &m), Err(NtStatus::ACCESS_VIOLATION));
    // Huge lengths, and the upper halves of the ULONG lengths ignored.
    assert_eq!(d(c(BUF, max + 1, OUT, 4, 0), &m), Err(NtStatus::INVALID_PARAMETER));
    assert_eq!(d(c(BUF, 4, OUT, max + 1, 0), &m), Err(NtStatus::INVALID_PARAMETER));
    assert_eq!(d(c(BUF, 0xAB00_0000_0000_0005, OUT, 4, 0), &m), expect(b"hello", OUT, 4, None));
    // The return length is a ULONG: aligned.
    assert_eq!(d(c(BUF, 5, OUT, 4, OUT + 2), &m), Err(NtStatus::DATATYPE_MISALIGNMENT));
    // The argument count is the table's.
    let mut short = c(BUF, 5, OUT, 4, 0);
    short.argc = 6;
    assert_eq!(d(short, &m), Err(NtStatus::INVALID_PARAMETER));
}

#[test]
fn notify_change_directory_file_decodes() {
    // D297: (FileHandle, Event, ApcRoutine, ApcContext, IoStatusBlock,
    // Buffer, Length, CompletionFilter, WatchTree[, Class]).
    let m = mem();
    let c = |buf, len, filter, tree| {
        RawCall::new(Sysno::NtNotifyChangeDirectoryFile, &[8, 4, 0x1000, 0x55, IOSB, buf, len, filter, tree])
    };
    let expect = |buffer, length, filter, watch_tree, class| {
        Ok(NtRequest::NotifyChangeDirectoryFile {
            file: Handle(8),
            notify: IoNotify { event: Handle(4), apc_routine: 0x1000, apc_context: 0x55 },
            io_status: GuestPtr::new(IOSB),
            buffer: GuestPtr::new(buffer),
            length,
            filter,
            watch_tree,
            class,
        })
    };
    // The length is the caller's (the NT layer bounds the watch's buffer);
    // WatchTree is a BOOLEAN (its low byte); the upper halves are dropped.
    assert_eq!(d(c(BUF, 0x1_0000_1000, 0x1_0000_0003, 0x100), &m), expect(BUF, 0x1000, 3, false, 1));
    assert_eq!(d(c(BUF, 1 << 30, 3, 1), &m), expect(BUF, 1 << 30, 3, true, 1));
    // A zero-length request may have no buffer.
    assert_eq!(d(c(0, 0, 1, 0), &m), expect(0, 0, 1, false, 1));
    // NULL with a length, misaligned, wrapping.
    assert_eq!(d(c(0, 16, 1, 0), &m), Err(NtStatus::ACCESS_VIOLATION));
    assert_eq!(d(c(BUF + 2, 16, 1, 0), &m), Err(NtStatus::DATATYPE_MISALIGNMENT));
    assert_eq!(d(c(u64::MAX - 7, 16, 1, 0), &m), Err(NtStatus::ACCESS_VIOLATION));
    // No IO_STATUS_BLOCK, or a misaligned one.
    let no_iosb = RawCall::new(Sysno::NtNotifyChangeDirectoryFile, &[8, 0, 0, 0, 0, BUF, 16, 1, 0]);
    assert_eq!(d(no_iosb, &m), Err(NtStatus::ACCESS_VIOLATION));
    let odd_iosb = RawCall::new(Sysno::NtNotifyChangeDirectoryFile, &[8, 0, 0, 0, IOSB + 1, BUF, 16, 1, 0]);
    assert_eq!(d(odd_iosb, &m), Err(NtStatus::DATATYPE_MISALIGNMENT));
    // The Ex form carries its class.
    let ex = RawCall::new(Sysno::NtNotifyChangeDirectoryFileEx, &[8, 4, 0x1000, 0x55, IOSB, BUF, 64, 3, 1, 2]);
    assert_eq!(d(ex, &m), expect(BUF, 64, 3, true, 2));
    // Wrong argument count.
    let short = RawCall::new(Sysno::NtNotifyChangeDirectoryFile, &[8, 0, 0, 0, IOSB, BUF, 16, 1]);
    assert!(d(short, &m).is_err());
}

/// D345 (Task 08 follow-up timer probe run r1): the new timer calls'
/// argument checks, in the order Windows makes them.
#[test]
fn timer_follow_up_calls_check_their_arguments() {
    use crate::local::{LocalRequest, decode};
    let m = VecMemory::new();
    const BASE: u64 = 0x10_0000;
    m.map(BASE, 0x1000);
    let d = |nr: Sysno, a: &[u64]| decode(&RawCall::new(nr, a), &m);
    // NtQueryTimer: class, then length, then the buffer.
    assert_eq!(d(Sysno::NtQueryTimer, &[0x40, 1, BASE, 16, 0]), Err(NtStatus::INVALID_INFO_CLASS));
    for len in [0, 15, 17, 32] {
        assert_eq!(d(Sysno::NtQueryTimer, &[0x40, 0, BASE, len, 0]), Err(NtStatus::INFO_LENGTH_MISMATCH));
    }
    assert_eq!(d(Sysno::NtQueryTimer, &[0x40, 0, BASE + 1, 16, 0]), Err(NtStatus::DATATYPE_MISALIGNMENT));
    assert_eq!(d(Sysno::NtQueryTimer, &[0x40, 0, 0, 16, 0]), Err(NtStatus::ACCESS_VIOLATION));
    assert!(matches!(
        d(Sysno::NtQueryTimer, &[0x40, 0, BASE + 4, 16, 0]),
        Ok(LocalRequest::QueryTimer { return_length: None, .. })
    ));
    // NtSetTimerEx: class, length, the info; a negative period; a WakeContext.
    assert_eq!(d(Sysno::NtSetTimerEx, &[0x40, 1, 0, 0]), Err(NtStatus::INVALID_INFO_CLASS));
    assert_eq!(d(Sysno::NtSetTimerEx, &[0x40, 0, BASE, 47]), Err(NtStatus::INFO_LENGTH_MISMATCH));
    assert_eq!(d(Sysno::NtSetTimerEx, &[0x40, 0, 0, 48]), Err(NtStatus::ACCESS_VIOLATION));
    assert_eq!(d(Sysno::NtSetTimerEx, &[0x40, 0, BASE + 1, 48]), Err(NtStatus::DATATYPE_MISALIGNMENT));
    assert_eq!(d(Sysno::NtSetTimerEx, &[0x40, 0, BASE + 0xFE0, 48]), Err(NtStatus::ACCESS_VIOLATION));
    use nt_types::abi::{CountedReasonContextHead, TimerSetCoalescableTimerInfo};
    let mut info = TimerSetCoalescableTimerInfo { due_time: -10_000, period: 0x8000_0000, ..Default::default() };
    m.write_pod(GuestPtr::new(BASE), &info).unwrap();
    assert_eq!(d(Sysno::NtSetTimerEx, &[0x40, 0, BASE, 48]), Err(NtStatus::INVALID_PARAMETER_3));
    info.period = 50;
    info.wake_context = BASE + 0x100;
    m.write_pod(GuestPtr::new(BASE), &info).unwrap();
    let wake = GuestPtr::<CountedReasonContextHead>::new(BASE + 0x100);
    m.write_pod(wake, &CountedReasonContextHead::default()).unwrap();
    assert_eq!(d(Sysno::NtSetTimerEx, &[0x40, 0, BASE, 48]), Err(NtStatus::INVALID_PARAMETER));
    m.write_pod(field!(wake, CountedReasonContextHead.flags), &1).unwrap();
    assert!(matches!(
        d(Sysno::NtSetTimerEx, &[0x40, 0, BASE, 48]),
        Ok(LocalRequest::SetTimerEx { due: -10_000, wake: true, period: 50, previous: None, .. })
    ));
    // NtSetTimer2: the due time is required; the parameters' version is 0.
    assert_eq!(d(Sysno::NtSetTimer2, &[0x40, 0, 0, 0]), Err(NtStatus::INVALID_PARAMETER_2));
    m.write(BASE + 0x200, &1u32.to_le_bytes()).unwrap();
    assert_eq!(d(Sysno::NtSetTimer2, &[0x40, BASE, 0, BASE + 0x200]), Err(NtStatus::INVALID_PARAMETER_3));
    m.write(BASE + 0x208, &(-5i64).to_le_bytes()).unwrap();
    assert!(matches!(
        d(Sysno::NtSetTimer2, &[0x40, BASE, BASE + 0x208, 0]),
        Ok(LocalRequest::SetTimer2 { due: -10_000, period: 0, .. })
    ));
    // NtSetTimerResolution: the output is required.
    assert_eq!(d(Sysno::NtSetTimerResolution, &[10_000, 1, 0]), Err(NtStatus::ACCESS_VIOLATION));
    // The Broker calls.
    let b = |nr: Sysno, a: &[u64]| crate::decode(&RawCall::new(nr, a), &m, &Limits::default());
    assert_eq!(b(Sysno::NtQueryTimerResolution, &[BASE, 0, BASE + 8]), Err(NtStatus::ACCESS_VIOLATION));
    assert_eq!(b(Sysno::NtCreateTimer2, &[0, 0, 0, 0, 0]), Err(NtStatus::ACCESS_VIOLATION));
    assert_eq!(b(Sysno::NtCreateTimer2, &[BASE, 1, 0, 0, 0]), Err(NtStatus::INVALID_PARAMETER_2));
    assert_eq!(b(Sysno::NtCreateTimer2, &[BASE, 0, 0, 2, 0]), Err(NtStatus::INVALID_PARAMETER));
    for a in [1u64, 0x10, 0x20] {
        assert_eq!(b(Sysno::NtCreateTimer2, &[BASE, 0, 0, a, 0]), Err(NtStatus::INVALID_PARAMETER_4));
    }
    assert!(matches!(
        b(Sysno::NtCreateTimer2, &[BASE, 0, 0, 0x8000_000C, 0]),
        Ok(NtRequest::CreateSync { params: SyncParams::Timer2 { notification: true }, .. })
    ));
}

/// D349: NtQueueApcThreadEx's and NtAlertResumeThread's decoding.
#[test]
fn apc_follow_up_calls_decode() {
    use crate::local::{LocalRequest, decode};
    let m = VecMemory::new();
    const BASE: u64 = 0x10_0000;
    m.map(BASE, 0x1000);
    assert_eq!(
        decode(&RawCall::new(Sysno::NtQueueApcThreadEx, &[0x40, 1, 0x1000, 1, 2, 3]), &m),
        Ok(LocalRequest::QueueApcEx { thread: Handle(0x40), reserve: 1, routine: 0x1000, arguments: [1, 2, 3] })
    );
    let b = |a: &[u64]| crate::decode(&RawCall::new(Sysno::NtAlertResumeThread, a), &m, &Limits::default());
    assert_eq!(b(&[0x40, 0]), Ok(NtRequest::AlertResumeThread { thread: Handle(0x40), previous: None }));
    assert_eq!(b(&[0x40, 0x10]), Err(NtStatus::ACCESS_VIOLATION), "checked before the thread changes");
    assert_eq!(b(&[0x40, BASE + 2]), Err(NtStatus::DATATYPE_MISALIGNMENT));
    assert!(matches!(b(&[0x40, BASE]), Ok(NtRequest::AlertResumeThread { previous: Some(_), .. })));
}

/// `MinwineSetKeySecurity`'s descriptor (D307), read in either form and
/// answered self-relative. The absolute `SECURITY_DESCRIPTOR` (x64,
/// `winnt.h`): Revision 0, Sbz1 1, Control 2, a hole at 4, then the Owner,
/// Group, Sacl and Dacl pointers at 8, 16, 24 and 32 (40 bytes).
#[test]
fn security_descriptors_are_read_absolute_or_self_relative() {
    const BASE: u64 = 0x10_0000;
    let m = VecMemory::new();
    m.map(BASE, 0x1000);
    // S-1-5-18, and an ACL with one entry (Everyone, KEY_READ).
    let sid = [1u8, 1, 0, 0, 0, 0, 0, 5, 18, 0, 0, 0];
    let ace = [0u8, 2, 20, 0, 0x19, 0, 2, 0, 1, 1, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0];
    let mut acl = vec![2u8, 0, 28, 0, 1, 0, 0, 0];
    acl.extend(ace);
    m.write(BASE + 0x100, &sid).unwrap();
    m.write(BASE + 0x200, &acl).unwrap();
    // Absolute: owner and DACL; a SACL pointer without SE_SACL_PRESENT is
    // ignored, and so is the hole.
    let mut abs = vec![1u8, 0, 0x04, 0x00, 0xEE, 0xEE, 0xEE, 0xEE];
    for p in [BASE + 0x100, 0, BASE + 0x200, BASE + 0x200] {
        abs.extend(p.to_le_bytes());
    }
    m.write(BASE, &abs).unwrap();
    let mut want = vec![1u8, 0, 0x04, 0x80, 20, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 32, 0, 0, 0];
    want.extend(sid);
    want.extend(&acl);
    let read = |a: u64| registry::read_security_descriptor(&m, a);
    assert_eq!(read(BASE), Ok(want.clone()));
    // The same descriptor self-relative reads back as itself.
    m.write(BASE + 0x400, &want).unwrap();
    assert_eq!(read(BASE + 0x400), Ok(want.clone()));
    // Absolute with a SACL present and no owner: the SACL comes first.
    m.write(BASE, &[1, 0, 0x10, 0x00]).unwrap();
    m.write(BASE + 8, &0u64.to_le_bytes()).unwrap();
    m.write(BASE + 32, &0u64.to_le_bytes()).unwrap();
    let mut want = vec![1u8, 0, 0x10, 0x80, 0, 0, 0, 0, 0, 0, 0, 0, 20, 0, 0, 0, 0, 0, 0, 0];
    want.extend(&acl);
    assert_eq!(read(BASE), Ok(want));
    // A bad revision, a bad SID behind a pointer, a short ACL, an unmapped
    // part and NULL.
    m.write(BASE, &[2]).unwrap();
    assert_eq!(read(BASE), Err(NtStatus::INVALID_SECURITY_DESCR));
    m.write(BASE, &[1, 0, 0x04, 0x00]).unwrap();
    m.write(BASE + 8, &(BASE + 0x200).to_le_bytes()).unwrap();
    assert_eq!(read(BASE), Err(NtStatus::INVALID_SID), "an ACL's revision 2 as a SID's");
    m.write(BASE + 8, &0u64.to_le_bytes()).unwrap();
    m.write(BASE + 32, &(BASE + 0x100).to_le_bytes()).unwrap();
    assert_eq!(read(BASE), Err(NtStatus::INVALID_ACL), "a SID's bytes as an ACL of size 0");
    m.write(BASE + 32, &0x9000_0000u64.to_le_bytes()).unwrap();
    assert_eq!(read(BASE), Err(NtStatus::ACCESS_VIOLATION));
    assert_eq!(read(0), Err(NtStatus::ACCESS_VIOLATION));
}

fn msi_call(package: u64, input: u64, input_len: u64, output: u64, output_len: u64, ret: u64) -> RawCall {
    RawCall::new(Sysno::MinwineMsi, &[package, 2, input, input_len, output, output_len, ret])
}

#[test]
fn msi_call_copies_its_input_and_names_its_output() {
    let m = mem();
    let req = d(msi_call(7, BUF, 5, OUT, 0x100, OUT + 0xF8), &m).unwrap();
    assert_eq!(
        req,
        NtRequest::Msi {
            package: 7,
            op: 2,
            input: b"hello".to_vec(),
            output: GuestPtr::new(OUT),
            output_length: 0x100,
            return_length: Some(GuestPtr::new(OUT + 0xF8)),
        }
    );
    // No input, no return length.
    let req = d(msi_call(0, 0, 0, OUT, 8, 0), &m).unwrap();
    assert!(matches!(req, NtRequest::Msi { input, return_length: None, .. } if input.is_empty()));
}

#[test]
fn msi_call_refuses_bad_buffers_with_windows_statuses() {
    let m = mem();
    let max = u64::from(nt_types::msi::MAX_TRANSFER);
    assert_eq!(d(msi_call(1, BUF, max + 1, OUT, 8, 0), &m), Err(NtStatus::INVALID_PARAMETER));
    assert_eq!(d(msi_call(1, BUF, 5, OUT, max + 1, 0), &m), Err(NtStatus::INVALID_PARAMETER));
    assert_eq!(d(msi_call(1, 0, 5, OUT, 8, 0), &m), Err(NtStatus::ACCESS_VIOLATION));
    assert_eq!(d(msi_call(1, BUF, 5, 0, 8, 0), &m), Err(NtStatus::ACCESS_VIOLATION));
    assert_eq!(d(msi_call(1, BUF, 5, u64::MAX - 3, 8, 0), &m), Err(NtStatus::ACCESS_VIOLATION));
    // An input past the mapping, and a misaligned return length.
    assert_eq!(d(msi_call(1, 0x7000_0000, 5, OUT, 8, 0), &m), Err(NtStatus::ACCESS_VIOLATION));
    assert!(d(msi_call(1, BUF, 5, OUT, 8, OUT + 1), &m).is_err());
    // The upper halves of the ULONG lengths and operation are ignored.
    let c = RawCall::new(Sysno::MinwineMsi, &[1, 0xFFFF_0000_0000_0002, BUF, 0xFFFF_0000_0000_0005, OUT, 8, 0]);
    assert!(matches!(d(c, &m).unwrap(), NtRequest::Msi { op: 2, input, .. } if input == b"hello"));
}

// ------------------------------------------------------------ \KnownDlls (D984)

/// NtQueryDirectoryObject's Context and ReturnLength (D984).
const DIR_CONTEXT: u64 = OUT + 0x10;
const DIR_RETURN: u64 = OUT + 0x14;

#[test]
fn namespace_object_calls_decode_their_pointers() {
    let m = mem();
    put_oa(&m, 0, r"\KnownDlls");
    for (nr, link) in [(Sysno::NtOpenDirectoryObject, false), (Sysno::NtOpenSymbolicLinkObject, true)] {
        let req = d(RawCall::new(nr, &[OUT, 0xFFFF_FFFF_0000_0003, OA]), &m).unwrap();
        let NtRequest::OpenNamespaceObject { link: l, handle_out, access, object } = req else { panic!() };
        assert_eq!((l, handle_out.addr(), access), (link, OUT, 3), "ULONG access truncated");
        assert_eq!(object.name.as_deref(), Some(&wide(r"\KnownDlls")[..]));
        assert_eq!(d(RawCall::new(nr, &[0, 3, OA]), &m), Err(NtStatus::ACCESS_VIOLATION));
        assert_eq!(d(RawCall::new(nr, &[OUT + 4, 3, OA]), &m), Err(NtStatus::DATATYPE_MISALIGNMENT));
        assert!(d(RawCall::new(nr, &[OUT, 3, 0]), &m).is_err(), "no OBJECT_ATTRIBUTES");
    }
    // NtQueryDirectoryObject: the context is read; the booleans are bytes.
    m.write_u32(DIR_CONTEXT, 7).unwrap();
    let q = |buf: u64, len: u64, ctx: u64, ret: u64| {
        RawCall::new(Sysno::NtQueryDirectoryObject, &[0x40, buf, len, 0x101, 0x100, ctx, ret])
    };
    let req = d(q(BUF, 0xFFFF_0000_0000_0040, DIR_CONTEXT, DIR_RETURN), &m).unwrap();
    let NtRequest::QueryDirectoryObject { length, single, restart, context, return_length, .. } = req else { panic!() };
    assert_eq!((length, single, restart, context), (0x40, true, false, 7));
    assert_eq!(return_length.map(|p| p.addr()), Some(DIR_RETURN));
    assert!(matches!(
        d(q(BUF, 0x40, DIR_CONTEXT, 0), &m).unwrap(),
        NtRequest::QueryDirectoryObject { return_length: None, .. }
    ));
    assert_eq!(d(q(BUF, 0x40, 0, 0), &m), Err(NtStatus::ACCESS_VIOLATION));
    assert_eq!(d(q(BUF, 0x40, DIR_CONTEXT + 1, 0), &m), Err(NtStatus::DATATYPE_MISALIGNMENT));
    assert_eq!(d(q(BUF + 2, 0x40, DIR_CONTEXT, 0), &m), Err(NtStatus::DATATYPE_MISALIGNMENT));
    assert!(d(q(BUF, 0x40, DIR_CONTEXT, DIR_RETURN - 1), &m).is_err());
    // NtQuerySymbolicLinkObject: the UNICODE_STRING is read.
    put_unicode(&m, NAME, NAME + 16, "abc");
    let l = |target: u64, ret: u64| RawCall::new(Sysno::NtQuerySymbolicLinkObject, &[0x44, target, ret]);
    let req = d(l(NAME, OUT), &m).unwrap();
    let NtRequest::QuerySymbolicLinkObject { maximum_length, buffer, return_length, .. } = req else { panic!() };
    assert_eq!((maximum_length, buffer, return_length.map(|p| p.addr())), (6, NAME + 16, Some(OUT)));
    assert_eq!(d(l(0, OUT), &m), Err(NtStatus::ACCESS_VIOLATION));
    assert_eq!(d(l(0x7000_0000, OUT), &m), Err(NtStatus::ACCESS_VIOLATION));
    assert!(d(l(NAME, OUT + 1), &m).is_err());
}
