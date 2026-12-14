//! The certificate table rules of D884 on neutral fixtures: a minimal PE32+
//! (and one PE32) header with a hand-made table after it.

use core::mem::offset_of;

use super::*;
use crate::image::{
    IMAGE_NT_OPTIONAL_HDR32_MAGIC, IMAGE_NT_OPTIONAL_HDR64_MAGIC, ImageDataDirectory, ImageDosHeader, ImageNtHeaders32,
    ImageNtHeaders64, ImageOptionalHeader32, ImageOptionalHeader64,
};

const NT: usize = 0x40;
const TABLE: usize = 0x200;
const PKCS: u16 = 2;
const X509: u16 = 1;

fn put(b: &mut [u8], at: usize, v: &[u8]) {
    b[at..at + v.len()].copy_from_slice(v);
}

/// Headers of a PE32+ (`pe32_plus`) or PE32 image with `rvas` data
/// directory entries, the certificate directory naming `dir` (offset,
/// size), padded to [`TABLE`] bytes.
fn headers(pe32_plus: bool, rvas: u32, dir: (u32, u32)) -> Vec<u8> {
    let mut b = vec![0u8; TABLE];
    put(&mut b, offset_of!(ImageDosHeader, e_magic), &IMAGE_DOS_SIGNATURE.to_le_bytes());
    put(&mut b, offset_of!(ImageDosHeader, e_lfanew), &(NT as u32).to_le_bytes());
    put(&mut b, NT + offset_of!(ImageNtHeaders64, signature), &IMAGE_NT_SIGNATURE.to_le_bytes());
    let (opt, magic, count, dirs) = if pe32_plus {
        (
            NT + offset_of!(ImageNtHeaders64, optional_header),
            IMAGE_NT_OPTIONAL_HDR64_MAGIC,
            offset_of!(ImageOptionalHeader64, number_of_rva_and_sizes),
            offset_of!(ImageOptionalHeader64, data_directory),
        )
    } else {
        (
            NT + offset_of!(ImageNtHeaders32, optional_header),
            IMAGE_NT_OPTIONAL_HDR32_MAGIC,
            offset_of!(ImageOptionalHeader32, number_of_rva_and_sizes),
            offset_of!(ImageOptionalHeader32, data_directory),
        )
    };
    put(&mut b, opt + offset_of!(ImageOptionalHeader64, magic), &magic.to_le_bytes());
    put(&mut b, opt + count, &rvas.to_le_bytes());
    let entry = opt + dirs + IMAGE_DIRECTORY_ENTRY_SECURITY as usize * size_of::<ImageDataDirectory>();
    put(&mut b, entry + offset_of!(ImageDataDirectory, virtual_address), &dir.0.to_le_bytes());
    put(&mut b, entry + offset_of!(ImageDataDirectory, size), &dir.1.to_le_bytes());
    b
}

/// A PE32+ image whose table, `table`, ends the file.
fn image(table: &[u8]) -> Vec<u8> {
    let dir = if table.is_empty() { (0, 0) } else { (TABLE as u32, table.len() as u32) };
    let mut b = headers(true, 16, dir);
    b.extend_from_slice(table);
    b
}

/// One entry of type `ty`: its 8-byte header, `body`, zeros to 8 bytes,
/// `dwLength` counting the padding as the signing tools write it.
fn cert(ty: u16, body: &[u8]) -> Vec<u8> {
    let len = (HEADER as usize + body.len()).next_multiple_of(8);
    let mut c = vec![0u8; len];
    put(&mut c, offset_of!(WinCertificate, dw_length), &(len as u32).to_le_bytes());
    put(&mut c, offset_of!(WinCertificate, w_revision), &0x200u16.to_le_bytes());
    put(&mut c, offset_of!(WinCertificate, w_certificate_type), &ty.to_le_bytes());
    put(&mut c, HEADER as usize, body);
    c
}

/// A PKCS entry (index 0), then an X.509 one (index 1).
fn two() -> Vec<u8> {
    let mut t = cert(PKCS, &[0x30, 0x03, 1, 2, 3]);
    t.extend(cert(X509, &[0x30, 0x80, 9, 9, 9, 9, 9, 9, 9]));
    image(&t)
}

/// The indices `enumerate` reports with room for `room`, and its result.
fn listed(f: &[u8], filter: u16, room: u32) -> (Result<u32, u32>, Vec<(u32, u32)>) {
    let mut got = Vec::new();
    let r = enumerate(f, filter, true, room, |slot, i| got.push((slot, i)));
    (r, got)
}

/// A file whose size cannot be had, or whose reads fail: a closed handle.
struct Unreadable {
    size: Option<u64>,
}

impl File for Unreadable {
    fn size(&self) -> Option<u64> {
        self.size
    }
    fn read_at(&self, _: u64, _: &mut [u8]) -> bool {
        false
    }
}

#[test]
fn the_structure_is_win_certificate() {
    assert_eq!(WIN_CERTIFICATE_SIZE, 12);
    assert_eq!(HEADER, 8);
}

/// No certificate directory: the enumeration succeeds with no entries
/// and writes no index; the header and the data fail with
/// ERROR_INVALID_PARAMETER (observed, `unsigned-*`).
#[test]
fn a_file_without_a_table() {
    for f in [image(&[]), headers(true, 4, (TABLE as u32, 16))] {
        assert_eq!(listed(&f, CERT_SECTION_TYPE_ANY, 8), (Ok(0), vec![]));
        assert_eq!(listed(&f, PKCS, 8), (Ok(0), vec![]));
        assert_eq!(header(&f[..], 0, true), Err(ERROR_INVALID_PARAMETER));
        assert_eq!(data(&f[..], 0, Some(4096), true), Err(DataError::Invalid));
        assert_eq!(DataError::Invalid.code(), ERROR_INVALID_PARAMETER);
    }
    // A NULL count is still ERROR_INVALID_PARAMETER (observed).
    assert_eq!(enumerate(&image(&[])[..], CERT_SECTION_TYPE_ANY, false, 0, |_, _| panic!()), Err(87));
}

/// Two entries and each type filter, with and without room for the
/// indices.
#[test]
fn two_entries_and_a_type_filter() {
    let f = two();
    assert_eq!(listed(&f, CERT_SECTION_TYPE_ANY, 8), (Ok(2), vec![(0, 0), (1, 1)]));
    assert_eq!(listed(&f, PKCS, 8), (Ok(1), vec![(0, 0)]));
    assert_eq!(listed(&f, X509, 8), (Ok(1), vec![(0, 1)]));
    assert_eq!(listed(&f, 4, 8), (Ok(0), vec![]));
    // The count is every match; only `IndexCount` indices are written.
    assert_eq!(listed(&f, CERT_SECTION_TYPE_ANY, 1), (Ok(2), vec![(0, 0)]));
    assert_eq!(listed(&f, CERT_SECTION_TYPE_ANY, 0), (Ok(2), vec![]));

    let (h, n) = header(&f[..], 1, true).unwrap();
    assert_eq!(n, WIN_CERTIFICATE_SIZE);
    assert_eq!(u32::from_le_bytes(h[0..4].try_into().unwrap()), 24);
    assert_eq!(u16::from_le_bytes(h[4..6].try_into().unwrap()), 0x200);
    assert_eq!(u16::from_le_bytes(h[6..8].try_into().unwrap()), X509);
    assert_eq!(&h[8..12], &[0x30, 0x80, 9, 9], "the first certificate bytes follow the header");

    let first = Entry { offset: TABLE as u64, length: 16, revision: 0x200, certificate_type: PKCS };
    let second = Entry { offset: TABLE as u64 + 16, length: 24, revision: 0x200, certificate_type: X509 };
    assert_eq!(data(&f[..], 0, Some(16), true), Ok(first));
    assert_eq!(data(&f[..], 1, Some(4096), true), Ok(second));
    // One short, or a size query: ERROR_INSUFFICIENT_BUFFER and the length
    // needed (observed).
    assert_eq!(data(&f[..], 1, Some(23), true), Err(DataError::Insufficient(24)));
    assert_eq!(data(&f[..], 0, Some(0), false), Err(DataError::Insufficient(16)));
    assert_eq!(DataError::Insufficient(16).code(), ERROR_INSUFFICIENT_BUFFER);
}

/// An index past the table: ERROR_INVALID_PARAMETER (observed).
#[test]
fn an_index_out_of_range() {
    let f = two();
    for i in [2, 3, u32::MAX] {
        assert_eq!(header(&f[..], i, true), Err(ERROR_INVALID_PARAMETER));
        assert_eq!(data(&f[..], i, Some(4096), true), Err(DataError::Invalid));
    }
}

/// NULL out pointers: CertificateCount, CertificateHeader and
/// RequiredLength are ERROR_INVALID_PARAMETER (observed); a NULL
/// Certificate is a size query (inferred, D884).
#[test]
fn null_output_pointers() {
    let f = two();
    assert_eq!(enumerate(&f[..], CERT_SECTION_TYPE_ANY, false, 8, |_, _| panic!("no index")), Err(87));
    assert_eq!(header(&f[..], 0, false), Err(ERROR_INVALID_PARAMETER));
    assert_eq!(data(&f[..], 0, None, true), Err(DataError::Invalid));
    assert_eq!(data(&f[..], 0, Some(4096), false), Err(DataError::Insufficient(16)));
}

/// A truncated or overlong entry, a table too short for a header, or
/// headers cut short: the enumeration fails with ERROR_BAD_EXE_FORMAT, the
/// others with ERROR_INVALID_PARAMETER, and nothing panics.
#[test]
fn a_truncated_record_fails_closed() {
    let mut overlong = cert(PKCS, &[1, 2, 3]);
    put(&mut overlong, offset_of!(WinCertificate, dw_length), &64u32.to_le_bytes());
    let mut zero = cert(PKCS, &[1, 2, 3]);
    put(&mut zero, offset_of!(WinCertificate, dw_length), &0u32.to_le_bytes());
    let mut after_good = cert(PKCS, &[1]);
    after_good.extend_from_slice(&[0x10, 0, 0, 0]);
    let cases = [
        ("dwLength past the table", image(&overlong)),
        ("dwLength 0", image(&zero)),
        ("a table shorter than a header", image(&[8, 0, 0, 0])),
        ("a second entry cut short", image(&after_good)),
        ("headers only", image(&[])[..NT + 8].to_vec()),
        ("not MZ", vec![0x4d; TABLE]),
        ("empty", vec![]),
    ];
    for (what, f) in cases {
        let (r, got) = listed(&f, CERT_SECTION_TYPE_ANY, 8);
        assert_eq!((r, got), (Err(ERROR_BAD_EXE_FORMAT), vec![]), "{what}");
        assert_eq!(header(&f[..], 0, true), Err(ERROR_INVALID_PARAMETER), "{what}");
        assert_eq!(data(&f[..], 0, Some(4096), true), Err(DataError::Invalid), "{what}");
    }
}

/// The table must end the file: 8 bytes after it make the enumeration
/// fail with ERROR_BAD_EXE_FORMAT, before the NULL count is looked at, and
/// the header ERROR_INVALID_PARAMETER (observed, `tail-*`); a directory
/// past the end of the file is the same.
#[test]
fn a_table_that_does_not_end_the_file() {
    let mut f = two();
    f.extend_from_slice(&[0; 8]);
    assert_eq!(listed(&f, CERT_SECTION_TYPE_ANY, 8), (Err(ERROR_BAD_EXE_FORMAT), vec![]));
    assert_eq!(enumerate(&f[..], CERT_SECTION_TYPE_ANY, false, 0, |_, _| {}), Err(ERROR_BAD_EXE_FORMAT));
    assert_eq!(header(&f[..], 0, true), Err(ERROR_INVALID_PARAMETER));
    assert_eq!(data(&f[..], 0, Some(4096), true), Err(DataError::Invalid));

    let past = headers(true, 16, (TABLE as u32, 64));
    assert_eq!(listed(&past, CERT_SECTION_TYPE_ANY, 8), (Err(ERROR_BAD_EXE_FORMAT), vec![]));
    let wraps = headers(true, 16, (u32::MAX, u32::MAX));
    assert_eq!(listed(&wraps, CERT_SECTION_TYPE_ANY, 8), (Err(ERROR_BAD_EXE_FORMAT), vec![]));
}

/// A file that cannot be read (a closed handle): ERROR_INVALID_PARAMETER
/// from all three (observed for the enumeration).
#[test]
fn an_unreadable_file() {
    for f in [Unreadable { size: None }, Unreadable { size: Some(4096) }] {
        assert_eq!(enumerate(&f, CERT_SECTION_TYPE_ANY, true, 0, |_, _| {}), Err(ERROR_INVALID_PARAMETER));
        assert_eq!(header(&f, 0, true), Err(ERROR_INVALID_PARAMETER));
        assert_eq!(data(&f, 0, Some(4096), true), Err(DataError::Invalid));
    }
}

/// A last entry whose padding the directory's size leaves out still ends
/// the table, and its header copy stops at the end of the file.
#[test]
fn an_unpadded_last_entry() {
    let mut t = vec![0u8; 8];
    put(&mut t, offset_of!(WinCertificate, dw_length), &8u32.to_le_bytes());
    put(&mut t, offset_of!(WinCertificate, w_certificate_type), &PKCS.to_le_bytes());
    let f = image(&t);
    assert_eq!(listed(&f, PKCS, 1), (Ok(1), vec![(0, 0)]));
    let (h, n) = header(&f[..], 0, true).unwrap();
    assert_eq!((n, &h[..4]), (8, &8u32.to_le_bytes()[..]));

    let mut odd = cert(PKCS, &[0x30, 0x01, 7]);
    put(&mut odd, offset_of!(WinCertificate, dw_length), &11u32.to_le_bytes());
    odd.truncate(11);
    let f = image(&odd);
    assert_eq!(listed(&f, CERT_SECTION_TYPE_ANY, 1), (Ok(1), vec![(0, 0)]));
    assert_eq!(data(&f[..], 0, Some(11), true).map(|e| e.length), Ok(11));
}

/// A PE32 image's directory is read at its own offset.
#[test]
fn a_pe32_image() {
    let t = cert(PKCS, &[0x30, 0x00]);
    let mut f = headers(false, 16, (TABLE as u32, t.len() as u32));
    f.extend_from_slice(&t);
    assert_eq!(listed(&f, PKCS, 1), (Ok(1), vec![(0, 0)]));
}
