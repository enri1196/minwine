//! A PE file's Authenticode signature and digest (Microsoft's "Windows
//! Authenticode Portable Executable Signature Format").

use core::mem::offset_of;

use nt_types::abi::{Plain, WinCertificate};
use pe_core::image::{
    Format, IMAGE_DOS_SIGNATURE, IMAGE_NT_SIGNATURE, ImageDataDirectory, ImageHeaders, ImageOptionalHeader64,
    OPTIONAL_HEADER,
};

use crate::crypto::Hasher;

/// `IMAGE_DIRECTORY_ENTRY_SECURITY`.
const SECURITY: u32 = 4;
/// `WIN_CERT_REVISION_2_0`.
pub const WIN_CERT_REVISION_2_0: u16 = 0x0200;
/// `WIN_CERT_TYPE_PKCS_SIGNED_DATA`.
pub const WIN_CERT_TYPE_PKCS_SIGNED_DATA: u16 = 0x0002;
/// The `CheckSum` field and a data directory entry, left out of the digest.
const CHECKSUM_LEN: usize = size_of::<u32>();
const ENTRY_LEN: usize = size_of::<ImageDataDirectory>();
/// Sections a digest takes (the loader's limit, D33).
const MAX_SECTIONS: usize = 96;

/// Why a file has no signature to check.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PeError {
    /// Not a PE32 or PE32+ image (nor a cabinet, for what reads both).
    NotPe,
    /// A PE with an empty security directory, or none of PKCS type; a cabinet
    /// without a signature.
    Unsigned,
    /// The directory or its entry does not fit the file.
    BadTable,
}

/// The parts of a PE the digest and the signature need.
#[derive(Clone, Copy, Debug)]
pub struct Image<'a> {
    file: &'a [u8],
    size_of_headers: usize,
    checksum_at: usize,
    security_entry_at: usize,
    /// The attribute certificate table (file offset, size).
    table: (usize, usize),
    /// The PKCS #7 blob of the first `WIN_CERT_TYPE_PKCS_SIGNED_DATA` entry.
    pub signature: &'a [u8],
    sections_at: usize,
    sections: usize,
}

impl<'a> Image<'a> {
    pub fn parse(file: &'a [u8]) -> Result<Image<'a>, PeError> {
        let r: &[u8] = file;
        if ImageHeaders::dos_magic(r, 0) != Ok(IMAGE_DOS_SIGNATURE) {
            return Err(PeError::NotPe);
        }
        let nt = ImageHeaders::e_lfanew(r, 0).map_err(|_| PeError::NotPe)? as usize;
        let h = ImageHeaders::new(r, nt as u64);
        if h.signature() != Ok(IMAGE_NT_SIGNATURE) {
            return Err(PeError::NotPe);
        }
        let format = h.magic().ok().and_then(Format::of).ok_or(PeError::NotPe)?;
        let opt = h.optional_header() as usize;
        let opt_size = h.size_of_optional_header().map_err(|_| PeError::NotPe)?;
        let dirs = h.number_of_rva_and_sizes(format).map_err(|_| PeError::NotPe)?;
        let size_of_headers = h.size_of_headers().map_err(|_| PeError::NotPe)? as usize;
        let sections = usize::from(h.number_of_sections().map_err(|_| PeError::NotPe)?);
        let sections_at = h.section_table(opt_size) as usize;
        // CheckSum sits at the same offset in both optional-header formats.
        let checksum_at = opt + offset_of!(ImageOptionalHeader64, check_sum);
        debug_assert_eq!(opt, nt + OPTIONAL_HEADER);
        if dirs <= SECURITY {
            return Err(PeError::Unsigned);
        }
        let security_entry_at = h.data_directory_at(format, SECURITY) as usize;
        let d = h.data_directory(format, SECURITY).map_err(|_| PeError::NotPe)?;
        if security_entry_at + ENTRY_LEN > size_of_headers.min(file.len())
            || checksum_at + CHECKSUM_LEN > security_entry_at
        {
            return Err(PeError::NotPe);
        }
        if d.virtual_address == 0 || d.size == 0 {
            return Err(PeError::Unsigned);
        }
        let (at, size) = (d.virtual_address as usize, d.size as usize);
        let table = file.get(at..at.checked_add(size).ok_or(PeError::BadTable)?).ok_or(PeError::BadTable)?;
        let signature = pkcs_entry(table)?;
        Ok(Image {
            file,
            size_of_headers,
            checksum_at,
            security_entry_at,
            table: (at, size),
            signature,
            sections_at,
            sections: sections.min(MAX_SECTIONS),
        })
    }

    /// Feed the image's Authenticode digest input to `h`: the headers
    /// without the checksum and the security directory entry, the sections
    /// with raw data in file order, then what follows the last section,
    /// without the certificate table. `false` if a section lies outside
    /// the file (the digest then cannot match).
    pub fn digest(&self, h: &mut impl Hasher) -> bool {
        let f = self.file;
        let Some(headers) = f.get(..self.size_of_headers) else { return false };
        h.update(&headers[..self.checksum_at]);
        h.update(&headers[self.checksum_at + CHECKSUM_LEN..self.security_entry_at]);
        h.update(&headers[self.security_entry_at + ENTRY_LEN..]);
        let mut spans = [(0usize, 0usize); MAX_SECTIONS];
        let mut n = 0;
        let r: &[u8] = f;
        let hd = ImageHeaders::new(r, 0);
        for i in 0..self.sections {
            let s = hd.section(self.sections_at as u64, i as u64);
            let (Ok(ptr), Ok(size)) = (s.pointer_to_raw_data(), s.size_of_raw_data()) else { return false };
            if size != 0 {
                spans[n] = (ptr as usize, size as usize);
                n += 1;
            }
        }
        let spans = &mut spans[..n];
        spans.sort_unstable();
        let mut end = self.size_of_headers;
        for &(ptr, size) in spans.iter() {
            let Some(data) = f.get(ptr..ptr + size) else { return false };
            h.update(data);
            end = end.max(ptr + size);
        }
        let (table_at, table_size) = self.table;
        if end < table_at {
            h.update(&f[end..table_at]);
        }
        let after = (table_at + table_size).max(end);
        if after < f.len() {
            h.update(&f[after..]);
        }
        true
    }
}

/// The first PKCS signed-data entry of an attribute certificate table.
fn pkcs_entry(mut table: &[u8]) -> Result<&[u8], PeError> {
    while !table.is_empty() {
        let w = WinCertificate::read_from(table).ok_or(PeError::BadTable)?;
        let len = w.dw_length as usize;
        if len < WinCertificate::SIZE || len > table.len() {
            return Err(PeError::BadTable);
        }
        if w.w_revision == WIN_CERT_REVISION_2_0 && w.w_certificate_type == WIN_CERT_TYPE_PKCS_SIGNED_DATA {
            return Ok(&table[WinCertificate::SIZE..len]);
        }
        let next = len.next_multiple_of(8);
        table = table.get(next..).unwrap_or(&[]);
    }
    Err(PeError::Unsigned)
}
