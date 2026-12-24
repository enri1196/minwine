//! Our imagehlp.dll (M11, D884): the attribute certificate table
//! functions `ImageEnumerateCertificates`, `ImageGetCertificateHeader` and
//! `ImageGetCertificateData`, from Microsoft's documentation and what
//! Windows answered in native runs 48995863837 and 49113584341. The table
//! rules and the errors are `pe_core::certificates`', tested on the host;
//! this DLL reads the caller's file handle and copies the results out.
//!
//! The handle is read through kernelbase's `SetFilePointerEx` and
//! `ReadFile`, and its file pointer is put back where it was before each
//! call returns (inferred: no run observes Windows' pointer afterwards).
//! Every other imagehlp function is absent (D54).

#![no_std]
#![allow(non_snake_case)]

mod imports;

use guest_common::ptr::{self, GuestPtr, addr_of, set_last_error};
use nt_types::{Ptr, SPtr};
use pe_core::certificates::{self as certs, DataError};

use imports as k;

#[cfg(windows)]
core::arch::global_asm!(include_str!(concat!(env!("OUT_DIR"), "/forwarders.s")));

guest_common::dll_entry!();

const FILE_BEGIN: u32 = 0;
const FILE_CURRENT: u32 = 1;
/// The most one `ReadFile` asks for.
const READ_CHUNK: u64 = 1 << 26;

/// The caller's file, its pointer put back when dropped.
struct Handle {
    h: u64,
    saved: i64,
}

impl Handle {
    /// `h`, its file pointer remembered; `None` when it has none (a closed
    /// or bad handle), which the functions answer as a file that cannot be
    /// read.
    fn new(h: u64) -> Option<Handle> {
        let mut saved = 0i64;
        (k::SetFilePointerEx(h, 0, addr_of(&mut saved), FILE_CURRENT) != 0).then_some(Handle { h, saved })
    }

    /// Fill the `len` bytes at guest address `dst` from offset `at`; false
    /// on any failure or short read.
    fn read_to(&self, at: u64, dst: u64, len: u64) -> bool {
        let Ok(start) = i64::try_from(at) else { return false };
        if k::SetFilePointerEx(self.h, start, 0, FILE_BEGIN) == 0 {
            return false;
        }
        let mut done = 0u64;
        while done < len {
            let want = (len - done).min(READ_CHUNK) as u32;
            let mut got = 0u32;
            if k::ReadFile(self.h, dst + done, want, addr_of(&mut got), 0) == 0 || got == 0 {
                return false;
            }
            done += u64::from(got);
        }
        true
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        k::SetFilePointerEx(self.h, self.saved, 0, FILE_BEGIN);
    }
}

impl certs::File for Handle {
    fn size(&self) -> Option<u64> {
        let mut size = 0u64;
        (k::GetFileSizeEx(self.h, addr_of(&mut size)) != 0).then_some(size)
    }

    fn read_at(&self, at: u64, buf: &mut [u8]) -> bool {
        self.read_to(at, buf.as_mut_ptr() as u64, buf.len() as u64)
    }
}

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
    file: SPtr,
    type_filter: u16,
    count: Ptr,
    indices: Ptr,
    index_count: u32,
) -> u32 {
    let file = nt_types::wide_s(file);
    let count = nt_types::wide(count);
    let indices = nt_types::wide(indices);
    let Some(f) = Handle::new(file) else { return fail(certs::ERROR_INVALID_PARAMETER) };
    let room = if indices == 0 { 0 } else { index_count };
    let r = certs::enumerate(&f, type_filter, count != 0, room, |slot, i| {
        GuestPtr::<u32>::new(indices).add(slot as usize).write(i)
    });
    match r {
        Ok(n) => {
            GuestPtr::<u32>::new(count).write(n);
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
pub extern "system" fn ImageGetCertificateHeader(file: SPtr, index: u32, out: Ptr) -> u32 {
    let file = nt_types::wide_s(file);
    let out = nt_types::wide(out);
    let Some(f) = Handle::new(file) else { return fail(certs::ERROR_INVALID_PARAMETER) };
    match certs::header(&f, index, out != 0) {
        Ok((bytes, n)) => {
            ptr::write_bytes(GuestPtr::new(out), &bytes[..n]);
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
pub extern "system" fn ImageGetCertificateData(file: SPtr, index: u32, out: Ptr, length: Ptr) -> u32 {
    let file = nt_types::wide_s(file);
    let out = nt_types::wide(out);
    let length = nt_types::wide(length);
    let Some(f) = Handle::new(file) else { return fail(certs::ERROR_INVALID_PARAMETER) };
    let len = GuestPtr::<u32>::new(length);
    let have = (length != 0).then(|| len.read());
    match certs::data(&f, index, have, out != 0) {
        Ok(e) => {
            if !f.read_to(e.offset, out, u64::from(e.length)) {
                return fail(certs::ERROR_INVALID_PARAMETER);
            }
            len.write(e.length);
            1
        }
        Err(e) => {
            if let DataError::Insufficient(need) = e {
                len.write(need);
            }
            fail(e.code())
        }
    }
}
