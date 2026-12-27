//! Our imagehlp.dll (M11, D884): the attribute certificate table
//! functions `ImageEnumerateCertificates`, `ImageGetCertificateHeader` and
//! `ImageGetCertificateData`, from Microsoft's documentation and what
//! Windows answered in native runs 48995863837 and 49113584341. The table
//! rules and the errors are `pe_core::certificates`', tested on the host;
//! this DLL reads the caller's file handle and copies the results out.
//!
//! The file is read through a mapping, and its file pointer stays where it is
//! (`image`, D1440; inferred: no run observes Windows' pointer).
//! Every other imagehlp function is absent (D54).

#![no_std]
#![allow(non_snake_case)]

mod image;
mod imports;

use guest_common::handle::{self, FileHandle};
use guest_common::ptr::{self, GuestPtr, set_last_error, write_bytes};
use pe_core::certificates::{self as certs, DataError, WinCertificate};

use image::Image;

#[cfg(windows)]
core::arch::global_asm!(include_str!(concat!(env!("OUT_DIR"), "/forwarders.s")));

guest_common::dll_entry!();

/// FALSE with `error` as the last error.
fn fail(error: u32) -> u32 {
    set_last_error(error);
    0
}

/// `BOOL ImageEnumerateCertificates(HANDLE FileHandle, WORD TypeFilter,
/// PDWORD CertificateCount, PDWORD Indices, DWORD IndexCount)`: the number
/// of entries of type `TypeFilter` (all for `CERT_SECTION_TYPE_ANY`), and
/// in `Indices`, when present, the first `IndexCount` of their indices in
/// table order (Learn). A file without a table has none; a table that
/// does not end the file, or a malformed one, is `ERROR_BAD_EXE_FORMAT`;
/// a NULL count or an unreadable handle `ERROR_INVALID_PARAMETER` (D884).
#[unsafe(no_mangle)]
pub extern "system" fn ImageEnumerateCertificates(
    file: FileHandle,
    type_filter: u16,
    count: GuestPtr<u32>,
    indices: GuestPtr<u32>,
    index_count: u32,
) -> u32 {
    let Some(image) = Image::open(file) else { return fail(certs::ERROR_INVALID_PARAMETER) };
    let room = if indices.is_null() { 0 } else { index_count };
    let mut unwritten = None;
    let r = certs::enumerate(&image, type_filter, !count.is_null(), room, |slot, i| {
        let at = indices.add(slot as usize);
        if unwritten.is_none() && !image::put(i, at) {
            unwritten = Some((at, i));
        }
    });
    // Nothing is held any more when the program's memory faults.
    drop(image);
    if let Some((at, i)) = unwritten {
        at.write(i);
        return fail(certs::ERROR_INVALID_PARAMETER);
    }
    match r {
        Ok(n) => {
            count.write(n);
            1
        }
        Err(e) => fail(e),
    }
}

/// `BOOL ImageGetCertificateHeader(HANDLE FileHandle, DWORD
/// CertificateIndex, LPWIN_CERTIFICATE CertificateHeader)`: the entry's
/// first `sizeof(WIN_CERTIFICATE)` bytes. Every failure is
/// `ERROR_INVALID_PARAMETER` (D884).
#[unsafe(no_mangle)]
pub extern "system" fn ImageGetCertificateHeader(file: FileHandle, index: u32, out: GuestPtr<WinCertificate>) -> u32 {
    let Some(image) = Image::open(file) else { return fail(certs::ERROR_INVALID_PARAMETER) };
    let r = certs::header(&image, index, !out.is_null());
    drop(image);
    match r {
        Ok((bytes, n)) => {
            write_bytes(out.cast(), &bytes[..n]);
            1
        }
        Err(e) => fail(e),
    }
}

/// `BOOL ImageGetCertificateData(HANDLE FileHandle, DWORD CertificateIndex,
/// LPWIN_CERTIFICATE Certificate, PDWORD RequiredLength)`: the whole entry,
/// `dwLength` bytes, and its length in `*RequiredLength`. A buffer shorter
/// than the entry, or none, is `ERROR_INSUFFICIENT_BUFFER` with the length
/// needed and the buffer untouched; other failures `ERROR_INVALID_PARAMETER`
/// (D884).
#[unsafe(no_mangle)]
pub extern "system" fn ImageGetCertificateData(
    file: FileHandle,
    index: u32,
    out: GuestPtr<WinCertificate>,
    length: GuestPtr<u32>,
) -> u32 {
    let Some(image) = Image::open(file) else { return fail(certs::ERROR_INVALID_PARAMETER) };
    let room = (!length.is_null()).then(|| length.read());
    let r = certs::data(&image, index, room, !out.is_null())
        .and_then(|e| image.copy_to(e.offset, out.cast(), e.length.into()).then_some(e).ok_or(DataError::Invalid));
    drop(image);
    match r {
        Ok(e) => {
            length.write(e.length);
            1
        }
        Err(e) => {
            if let DataError::Insufficient(needed) = e {
                length.write(needed);
            }
            fail(e.code())
        }
    }
}
