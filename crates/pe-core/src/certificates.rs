//! The attribute certificate table of a PE file, for imagehlp.dll's
//! `ImageEnumerateCertificates`, `ImageGetCertificateHeader` and
//! `ImageGetCertificateData` (M11, D884), shared with the guest DLL through
//! this crate (D682 item 5).
//!
//! The table's place is the PE format's (Learn, "The Attribute Certificate
//! Table"): data directory entry 4 (`IMAGE_DIRECTORY_ENTRY_SECURITY`) holds
//! a file offset, not an RVA, and a size; the table is a run of
//! `WIN_CERTIFICATE` entries, each `dwLength` long and the next one at
//! `dwLength` rounded up to 8 bytes from its start. The functions' errors
//! are the ones Windows gave in native runs 48995863837 and 49113584341
//! (`m11_signature_probe`): `ERROR_INVALID_PARAMETER` for a bad argument,
//! an index past the table, a file without a table (header and data) and a
//! handle that cannot be read; `ERROR_INSUFFICIENT_BUFFER` with the length
//! needed for a short data buffer; `ERROR_BAD_EXE_FORMAT` from the
//! enumeration when the table does not end the file. The rules that no run
//! observed are D884's and are named there as inferred.
//!
//! The file is read through [`File`], a byte buffer in tests and the
//! caller's handle in imagehlp; the headers through [`crate::image`]'s view
//! and the entries at the offsets of [`WinCertificate`]. A field past the
//! end of the file is a malformed file, never a panic.

use core::mem::offset_of;

use crate::image::{Format, IMAGE_DOS_SIGNATURE, IMAGE_NT_SIGNATURE, ImageHeaders, Reader};

/// `IMAGE_DIRECTORY_ENTRY_SECURITY`: the certificate table's data directory
/// entry.
pub const IMAGE_DIRECTORY_ENTRY_SECURITY: u32 = 4;
/// `CERT_SECTION_TYPE_ANY` (`imagehlp.h`): a `TypeFilter` that matches
/// every entry.
pub const CERT_SECTION_TYPE_ANY: u16 = 0xFF;
pub const ERROR_INVALID_PARAMETER: u32 = 87;
pub const ERROR_INSUFFICIENT_BUFFER: u32 = 122;
pub const ERROR_BAD_EXE_FORMAT: u32 = 193;

/// `WIN_CERTIFICATE` (`wintrust.h`): an entry's header, then its
/// `bCertificate` bytes (`ANYSIZE_ARRAY`).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WinCertificate {
    pub dw_length: u32,
    pub w_revision: u16,
    pub w_certificate_type: u16,
    pub b_certificate: [u8; 1],
}

/// `sizeof(WIN_CERTIFICATE)`: 12, the bytes `ImageGetCertificateHeader`
/// copies (D884: Windows writes past the 8-byte header, run 49113584341
/// `cert-byte-untouched=no`; the 12 is inferred from the structure's size).
pub const WIN_CERTIFICATE_SIZE: usize = size_of::<WinCertificate>();
/// The fixed part of an entry, the least `dwLength` can be.
const HEADER: u64 = offset_of!(WinCertificate, b_certificate) as u64;
/// Entries are quadword aligned (Learn).
const ENTRY_ALIGN: u64 = 8;

/// The file a table is read from.
pub trait File {
    /// Its size in bytes, `None` when it cannot be had.
    fn size(&self) -> Option<u64>;
    /// Fill `buf` from offset `at`; false on any failure or short read.
    fn read_at(&self, at: u64, buf: &mut [u8]) -> bool;
}

/// A host byte buffer as a file.
impl File for [u8] {
    fn size(&self) -> Option<u64> {
        Some(self.len() as u64)
    }

    fn read_at(&self, at: u64, buf: &mut [u8]) -> bool {
        let Ok(at) = usize::try_from(at) else { return false };
        match at.checked_add(buf.len()).and_then(|end| self.get(at..end)) {
            Some(s) => {
                buf.copy_from_slice(s);
                true
            }
            None => false,
        }
    }
}

/// Why the table could not be read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TableError {
    /// The file could not be read (a closed handle, no read access).
    Io,
    /// The file is not a PE image, its table does not end the file, or an
    /// entry is cut short or runs past the table.
    BadFormat,
}

/// One entry of the table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Entry {
    /// Its file offset.
    pub offset: u64,
    /// `dwLength`, the bytes `ImageGetCertificateData` copies.
    pub length: u32,
    pub revision: u16,
    pub certificate_type: u16,
}

/// The file read through [`Reader`]: a field past its end is
/// [`TableError::BadFormat`], a failed read [`TableError::Io`].
struct At<'f, F: ?Sized> {
    file: &'f F,
    size: u64,
}

impl<F: File + ?Sized> At<'_, F> {
    fn bytes<const N: usize>(&self, at: u64) -> Result<[u8; N], TableError> {
        if at.checked_add(N as u64).is_none_or(|end| end > self.size) {
            return Err(TableError::BadFormat);
        }
        let mut b = [0u8; N];
        if self.file.read_at(at, &mut b) { Ok(b) } else { Err(TableError::Io) }
    }
}

impl<F: File + ?Sized> Reader for At<'_, F> {
    type Error = TableError;

    fn read_u16(&self, at: u64) -> Result<u16, TableError> {
        self.bytes(at).map(u16::from_le_bytes)
    }

    fn read_u32(&self, at: u64) -> Result<u32, TableError> {
        self.bytes(at).map(u32::from_le_bytes)
    }
}

/// The table's file offset and size, `None` when the image has none (a
/// directory entry of zero, or fewer than five entries).
fn table<F: File + ?Sized>(r: &At<'_, F>) -> Result<Option<(u64, u64)>, TableError> {
    if ImageHeaders::dos_magic(r, 0)? != IMAGE_DOS_SIGNATURE {
        return Err(TableError::BadFormat);
    }
    let h = ImageHeaders::new(r, u64::from(ImageHeaders::e_lfanew(r, 0)?));
    if h.signature()? != IMAGE_NT_SIGNATURE {
        return Err(TableError::BadFormat);
    }
    let format = Format::of(h.magic()?).ok_or(TableError::BadFormat)?;
    if h.number_of_rva_and_sizes(format)? <= IMAGE_DIRECTORY_ENTRY_SECURITY {
        return Ok(None);
    }
    let dir = h.data_directory(format, IMAGE_DIRECTORY_ENTRY_SECURITY)?;
    if dir.virtual_address == 0 || dir.size == 0 {
        return Ok(None);
    }
    let (at, len) = (u64::from(dir.virtual_address), u64::from(dir.size));
    // The table ends the file (observed: 8 bytes after it make the
    // enumeration fail with ERROR_BAD_EXE_FORMAT, D884).
    if at + len != r.size {
        return Err(TableError::BadFormat);
    }
    Ok(Some((at, len)))
}

/// Each entry of `f`'s table in order, with its index; the number of
/// entries. Every entry is checked: its header inside the table, a
/// `dwLength` of at least the header and not past the table's end.
fn walk<F: File + ?Sized>(f: &F, mut each: impl FnMut(u32, Entry)) -> Result<u32, TableError> {
    let r = At { file: f, size: f.size().ok_or(TableError::Io)? };
    let Some((start, len)) = table(&r)? else { return Ok(0) };
    let (mut pos, mut index) = (0u64, 0u32);
    while pos < len {
        if len - pos < HEADER {
            return Err(TableError::BadFormat);
        }
        let at = start + pos;
        let entry = Entry {
            offset: at,
            length: r.read_u32(at + offset_of!(WinCertificate, dw_length) as u64)?,
            revision: r.read_u16(at + offset_of!(WinCertificate, w_revision) as u64)?,
            certificate_type: r.read_u16(at + offset_of!(WinCertificate, w_certificate_type) as u64)?,
        };
        let length = u64::from(entry.length);
        if length < HEADER || length > len - pos {
            return Err(TableError::BadFormat);
        }
        each(index, entry);
        index += 1;
        // The next entry at dwLength rounded up to 8; a last entry whose
        // padding the table's size leaves out ends it (inferred, D884).
        pos = (pos + length.next_multiple_of(ENTRY_ALIGN)).min(len);
    }
    Ok(index)
}

/// Entry `index` of a valid table, or `None` past its end. The whole table
/// is checked, as for the enumeration: a malformed entry anywhere fails
/// every function (inferred, D884).
fn entry<F: File + ?Sized>(f: &F, index: u32) -> Result<Option<Entry>, TableError> {
    let mut found = None;
    walk(f, |i, e| {
        if i == index {
            found = Some(e);
        }
    })?;
    Ok(found)
}

/// `ImageEnumerateCertificates`: the number of entries whose type is
/// `type_filter` (every entry for [`CERT_SECTION_TYPE_ANY`]), with
/// `index(slot, i)` called for the first `index_count` of them in table
/// order. `count` says whether `CertificateCount` is non-NULL. The error
/// is the Win32 one: `ERROR_BAD_EXE_FORMAT` for a malformed file,
/// checked before `count` (observed), `ERROR_INVALID_PARAMETER` for a
/// NULL `count` or a file that cannot be read (observed for a closed
/// handle). No `index` call is made when it fails.
pub fn enumerate<F: File + ?Sized>(
    f: &F,
    type_filter: u16,
    count: bool,
    index_count: u32,
    mut index: impl FnMut(u32, u32),
) -> Result<u32, u32> {
    let enum_error = |e| match e {
        TableError::Io => ERROR_INVALID_PARAMETER,
        TableError::BadFormat => ERROR_BAD_EXE_FORMAT,
    };
    // The whole table is checked before anything is written.
    walk(f, |_, _| {}).map_err(enum_error)?;
    if !count {
        return Err(ERROR_INVALID_PARAMETER);
    }
    let mut matched = 0u32;
    walk(f, |i, e| {
        if type_filter == CERT_SECTION_TYPE_ANY || e.certificate_type == type_filter {
            if matched < index_count {
                index(matched, i);
            }
            matched += 1;
        }
    })
    .map_err(enum_error)?;
    Ok(matched)
}

/// `ImageGetCertificateHeader`: the first [`WIN_CERTIFICATE_SIZE`] bytes of
/// entry `index` (fewer when the file ends first) and how many there are.
/// `out` says whether `CertificateHeader` is non-NULL. Every failure is
/// `ERROR_INVALID_PARAMETER` (observed: NULL, past the table, no table, a
/// table that does not end the file).
pub fn header<F: File + ?Sized>(f: &F, index: u32, out: bool) -> Result<([u8; WIN_CERTIFICATE_SIZE], usize), u32> {
    if !out {
        return Err(ERROR_INVALID_PARAMETER);
    }
    let e = entry(f, index).ok().flatten().ok_or(ERROR_INVALID_PARAMETER)?;
    let size = f.size().ok_or(ERROR_INVALID_PARAMETER)?;
    let n = (size - e.offset).min(WIN_CERTIFICATE_SIZE as u64) as usize;
    let mut b = [0u8; WIN_CERTIFICATE_SIZE];
    if !f.read_at(e.offset, &mut b[..n]) {
        return Err(ERROR_INVALID_PARAMETER);
    }
    Ok((b, n))
}

/// Why `ImageGetCertificateData` failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DataError {
    /// `ERROR_INVALID_PARAMETER`: a NULL `RequiredLength`, an index past
    /// the table, no table, or a file that cannot be read (observed).
    Invalid,
    /// `ERROR_INSUFFICIENT_BUFFER`, with the length needed, which goes to
    /// `*RequiredLength`; the buffer is untouched (observed).
    Insufficient(u32),
}

impl DataError {
    /// The Win32 error.
    pub const fn code(self) -> u32 {
        match self {
            DataError::Invalid => ERROR_INVALID_PARAMETER,
            DataError::Insufficient(_) => ERROR_INSUFFICIENT_BUFFER,
        }
    }
}

/// `ImageGetCertificateData`: entry `index`, whose `length` bytes from
/// `offset` the caller copies. `length` is `*RequiredLength` (`None` for
/// NULL) and `buffer` whether `Certificate` is non-NULL: a NULL buffer is
/// a size query whatever the length says (inferred, D884).
pub fn data<F: File + ?Sized>(f: &F, index: u32, length: Option<u32>, buffer: bool) -> Result<Entry, DataError> {
    let have = length.ok_or(DataError::Invalid)?;
    let e = entry(f, index).ok().flatten().ok_or(DataError::Invalid)?;
    if !buffer || have < e.length {
        return Err(DataError::Insufficient(e.length));
    }
    Ok(e)
}

#[cfg(test)]
mod tests;
