//! M11 installer slice 3a (D887): msi.dll's package reads through
//! `MinwineMsi`. The operations themselves are `msi_package::service`'s
//! and tested there; these tests cover the NT side: the decoder over mock
//! memory, the file handles the guest passes for a package or a cabinet,
//! and the copy-out with `ReturnLength`.

use std::io::Cursor;

use ::msi::{Column, Insert, PackageType, Value};
use nt_types::abi::Plain;
use nt_types::msi::{self as nm, Chunk, FileRequest, Outcome, RowsHeader, RowsRequest, op, reason};

use super::*;

const IN: u64 = BUF;
const OUTB: u64 = BUF + 0x8000;
const RET: u64 = OUT + 8;
const PACKAGE: &str = r"\??\C:\work\test.msi";

/// One `MinwineMsi` call: the status, the output bytes up to the return
/// length (or `out_len` when the call sets none), and the return length.
fn call(t: &mut T, package: u64, operation: u32, input: &[u8], out_len: u32) -> (NtStatus, Vec<u8>, u32) {
    t.m.write(IN, input).unwrap();
    t.m.write(OUTB, &vec![0xEE; out_len as usize]).unwrap();
    t.m.write_u32(RET, u32::MAX).unwrap();
    let a = [package, u64::from(operation), IN, input.len() as u64, OUTB, u64::from(out_len), RET];
    let s = t.call(RawCall::new(Sysno::MinwineMsi, &a));
    let ret = t.m.read_u32(RET).unwrap();
    let n = if ret == u32::MAX { out_len } else { ret.min(out_len) };
    let mut out = vec![0u8; n as usize];
    t.m.read(OUTB, &mut out).unwrap();
    (s, out, ret)
}

/// A string as the wire carries it: its `u32` length, then its bytes.
fn push_str(out: &mut Vec<u8>, s: &str) {
    out.extend_from_slice(&(s.len() as u32).to_le_bytes());
    out.extend_from_slice(s.as_bytes());
}

fn outcome(out: &[u8]) -> u32 {
    Outcome::read_from(out).unwrap().reason
}

/// A package with one table, `Property`, holding `ProductName`.
fn package() -> Vec<u8> {
    let mut db = ::msi::Package::create(PackageType::Installer, Cursor::new(Vec::new())).unwrap();
    db.create_table(
        "Property",
        vec![Column::build("Property").primary_key().id_string(72), Column::build("Value").nullable().text_string(0)],
    )
    .unwrap();
    db.insert_rows(Insert::into("Property").row(vec![Value::from("ProductName"), Value::from("Test")])).unwrap();
    db.into_inner().unwrap().into_inner()
}

/// `OPEN` of the file behind `file`: the status, the outcome's reason and
/// the id.
fn open(t: &mut T, file: Handle) -> (NtStatus, u32, u64) {
    let (s, out, _) = call(t, 0, op::OPEN, &file.0.to_le_bytes(), 16);
    if s != NtStatus::SUCCESS {
        return (s, 0, 0);
    }
    let id = if out.len() >= 16 { u64::from_le_bytes(out[8..16].try_into().unwrap()) } else { 0 };
    (s, outcome(&out), id)
}

/// A `FILE` request for `key` of the external cabinet behind `cabinet`.
fn file_request(cabinet: Handle, key: &str) -> Vec<u8> {
    let name = "data1.cab";
    let mut input = vec![0u8; FileRequest::SIZE];
    FileRequest { offset: 0, cabinet_file: cabinet.0, cabinet_len: name.len() as u32, key_len: key.len() as u32 }
        .write_to(&mut input);
    input.extend_from_slice(name.as_bytes());
    input.extend_from_slice(key.as_bytes());
    input
}

#[test]
fn a_package_opened_through_a_file_handle() {
    let mut t = T::new("msi-open");
    std::fs::write(t._dirs.path("work/test.msi"), package()).unwrap();
    let f = t.open(PACKAGE, acc::GENERIC_READ);
    let (s, why, id) = open(&mut t, f);
    assert_eq!((s, why, id), (NtStatus::SUCCESS, reason::OK, 1));
    // The guest may close its handle: the package was read whole.
    assert_eq!(t.close(f), NtStatus::SUCCESS);
    let (s, out, ret) = call(&mut t, id, op::TABLES, &[], 256);
    assert_eq!((s, outcome(&out)), (NtStatus::SUCCESS, reason::OK));
    assert_eq!(ret as usize, out.len());
    let mut at = Outcome::SIZE + 4;
    let mut names = Vec::new();
    while let Some((name, next)) = nm::read_str(&out, at) {
        names.push(name.to_owned());
        at = next;
    }
    assert!(names.iter().any(|n| n == "Property"), "{names:?}");
    // One row, read through the decoder and copied out.
    let mut input = vec![0u8; RowsRequest::SIZE];
    RowsRequest { first: 0, max: 0 }.write_to(&mut input);
    push_str(&mut input, "Property");
    let (s, out, _) = call(&mut t, id, op::ROWS, &input, 256);
    assert_eq!((s, outcome(&out)), (NtStatus::SUCCESS, reason::OK));
    let header = RowsHeader::read_from(&out[Outcome::SIZE..]).unwrap();
    assert_eq!((header.total, header.count), (1, 1));
    assert!(out.windows(11).any(|w| w == b"ProductName"));
    // No such stream is an outcome, not a status.
    let mut input = vec![0u8; Chunk::SIZE];
    Chunk { offset: 0 }.write_to(&mut input);
    push_str(&mut input, "Binary.None");
    let (s, out, _) = call(&mut t, id, op::STREAM, &input, 64);
    assert_eq!((s, outcome(&out)), (NtStatus::SUCCESS, reason::NO_STREAM));
    assert_eq!(call(&mut t, id, op::CLOSE, &[], 8).0, NtStatus::SUCCESS);
    assert_eq!(call(&mut t, id, op::TABLES, &[], 64).0, NtStatus::INVALID_HANDLE);
}

#[test]
fn a_short_output_reports_the_length_it_needs() {
    let mut t = T::new("msi-short");
    std::fs::write(t._dirs.path("work/test.msi"), package()).unwrap();
    let f = t.open(PACKAGE, acc::GENERIC_READ);
    // OPEN answers 16 bytes; with room for 8 the call fails, says 16, and
    // takes no id.
    let (s, out, ret) = call(&mut t, 0, op::OPEN, &f.0.to_le_bytes(), 8);
    assert_eq!((s, ret), (NtStatus::BUFFER_TOO_SMALL, 16));
    assert_eq!(out, [0xEE; 8], "nothing else is written");
    assert_eq!(open(&mut t, f), (NtStatus::SUCCESS, reason::OK, 1));
    // Without a ReturnLength the status alone.
    t.m.write(IN, &f.0.to_le_bytes()).unwrap();
    let a = [0, u64::from(op::OPEN), IN, 8, OUTB, 8, 0];
    assert_eq!(t.call(RawCall::new(Sysno::MinwineMsi, &a)), NtStatus::BUFFER_TOO_SMALL);
}

#[test]
fn file_handles_are_checked_as_nt_read_file_checks_them() {
    let mut t = T::new("msi-handles");
    std::fs::write(t._dirs.path("work/test.msi"), package()).unwrap();
    std::fs::write(t._dirs.path("work/junk.msi"), b"not a compound file").unwrap();
    // NULL, a pseudo-handle, a stream, a directory, no read access.
    assert_eq!(open(&mut t, Handle(0)).0, NtStatus::INVALID_HANDLE);
    assert_eq!(open(&mut t, Handle(u64::MAX)).0, NtStatus::OBJECT_TYPE_MISMATCH);
    assert_eq!(open(&mut t, STD_OUTPUT).0, NtStatus::INVALID_DEVICE_REQUEST);
    let dir_opts = SYNC | opt::FILE_DIRECTORY_FILE;
    let (s, dir) = t.create(0, r"\??\C:\work\", acc::FILE_LIST_DIRECTORY | acc::SYNCHRONIZE, disp::FILE_OPEN, dir_opts);
    assert_eq!(s, NtStatus::SUCCESS);
    assert_eq!(open(&mut t, dir).0, NtStatus::FILE_IS_A_DIRECTORY);
    let w = t.open(PACKAGE, acc::GENERIC_WRITE);
    assert_eq!(open(&mut t, w).0, NtStatus::ACCESS_DENIED);
    // A stale handle.
    let f = t.open(PACKAGE, acc::GENERIC_READ);
    assert_eq!(t.close(f), NtStatus::SUCCESS);
    assert_eq!(open(&mut t, f).0, NtStatus::INVALID_HANDLE);
    // A file that is not a package is read, and is an outcome.
    let j = t.open(r"\??\C:\work\junk.msi", acc::GENERIC_READ);
    assert_eq!(open(&mut t, j), (NtStatus::SUCCESS, reason::NOT_PACKAGE, 0));
    // No id was taken by any of these.
    let f = t.open(PACKAGE, acc::GENERIC_READ);
    let (_, _, id) = open(&mut t, f);
    assert_eq!(id, 1);
    // An external cabinet's handle gets the same checks; a file that is
    // not a cabinet is read, and is an outcome.
    assert_eq!(call(&mut t, id, op::FILE, &file_request(Handle(u64::MAX), "a"), 64).0, NtStatus::OBJECT_TYPE_MISMATCH);
    assert_eq!(call(&mut t, id, op::FILE, &file_request(w, "a"), 64).0, NtStatus::ACCESS_DENIED);
    let (s, out, _) = call(&mut t, id, op::FILE, &file_request(j, "a"), 64);
    assert_eq!((s, outcome(&out)), (NtStatus::SUCCESS, reason::CORRUPT));
}

#[test]
fn bad_arguments() {
    let mut t = T::new("msi-bad");
    // OPEN names no package and takes exactly a handle; other operations
    // need an open id; an unknown operation.
    assert_eq!(call(&mut t, 3, op::OPEN, &[0; 8], 16).0, NtStatus::INVALID_PARAMETER);
    assert_eq!(call(&mut t, 0, op::OPEN, &[0; 4], 16).0, NtStatus::INVALID_PARAMETER);
    assert_eq!(call(&mut t, 9, op::SUMMARY, &[], 64).0, NtStatus::INVALID_HANDLE);
    assert_eq!(call(&mut t, 9, op::CLOSE, &[], 8).0, NtStatus::INVALID_HANDLE);
    assert_eq!(call(&mut t, 9, 77, &[], 8).0, NtStatus::INVALID_PARAMETER);
    // The decoder: a huge length, NULL with a length.
    let a = [0, u64::from(op::OPEN), IN, u64::from(nm::MAX_TRANSFER) + 1, OUTB, 16, RET];
    assert_eq!(t.call(RawCall::new(Sysno::MinwineMsi, &a)), NtStatus::INVALID_PARAMETER);
    let a = [0, u64::from(op::OPEN), 0, 8, OUTB, 16, RET];
    assert_eq!(t.call(RawCall::new(Sysno::MinwineMsi, &a)), NtStatus::ACCESS_VIOLATION);
    // An answer whose output is past the mapping is an access violation.
    std::fs::write(t._dirs.path("work/test.msi"), package()).unwrap();
    let f = t.open(PACKAGE, acc::GENERIC_READ);
    t.m.write(IN, &f.0.to_le_bytes()).unwrap();
    let a = [0, u64::from(op::OPEN), IN, 8, RO, 16, RET];
    assert_eq!(t.call(RawCall::new(Sysno::MinwineMsi, &a)), NtStatus::ACCESS_VIOLATION);
}
