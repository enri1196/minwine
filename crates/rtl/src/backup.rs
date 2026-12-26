//! The streams of `BackupRead`, `BackupWrite` and `BackupSeek` (M11, D1304):
//! `WIN32_STREAM_ID` as Learn gives it, and where a transfer stands.
//!
//! A backup is a row of streams: a header of 20 bytes, the stream's name, and
//! its data. A program moves it in pieces of any size, so a transfer may stop
//! anywhere in one.

use nt_types::NtStatus;

/// `WIN32_STREAM_ID` without its name: no padding, `Size` at 8.
pub const HEADER: usize = 20;
/// The most data taken into memory for a stream that is applied whole.
pub const MAX_WHOLE: u64 = 0x2_0000;

/// `dwStreamId` (`winbase.h`).
pub mod id {
    pub const DATA: u32 = 1;
    pub const EA_DATA: u32 = 2;
    pub const SECURITY_DATA: u32 = 3;
    pub const ALTERNATE_DATA: u32 = 4;
    pub const LINK: u32 = 5;
    pub const PROPERTY_DATA: u32 = 6;
    pub const OBJECT_ID: u32 = 7;
    pub const REPARSE_DATA: u32 = 8;
    pub const SPARSE_BLOCK: u32 = 9;
    pub const TXFS_DATA: u32 = 10;
    pub const GHOSTED_FILE_EXTENTS: u32 = 11;
}

/// `dwStreamAttributes`: `STREAM_CONTAINS_SECURITY`, `STREAM_SPARSE_ATTRIBUTE`.
pub const CONTAINS_SECURITY: u32 = 2;
pub const SPARSE: u32 = 8;

/// A stream's header.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Header {
    pub id: u32,
    pub attributes: u32,
    pub size: u64,
    /// The bytes of the name behind the header.
    pub name: u32,
}

/// What restoring a stream does with its data.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Restore {
    /// Written to the file from its beginning.
    Data,
    /// An offset of 8 bytes, then what is written there.
    Sparse,
    /// Gathered, then given to the file system at once.
    Whole,
    /// Passed over.
    Skip,
}

impl Header {
    pub fn to_bytes(self) -> [u8; HEADER] {
        let mut b = [0; HEADER];
        b[..4].copy_from_slice(&self.id.to_le_bytes());
        b[4..8].copy_from_slice(&self.attributes.to_le_bytes());
        b[8..16].copy_from_slice(&self.size.to_le_bytes());
        b[16..].copy_from_slice(&self.name.to_le_bytes());
        b
    }

    pub fn from_bytes(b: &[u8; HEADER]) -> Header {
        let word = |at: usize| u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]]);
        let size = u64::from(word(8)) | u64::from(word(12)) << 32;
        Header { id: word(0), attributes: word(4), size, name: word(16) }
    }

    /// How the stream is restored, with or without its `security`. A stream
    /// minwine's drives cannot hold is `STATUS_NOT_SUPPORTED`, and what is no
    /// stream `STATUS_INVALID_PARAMETER` (both inferred: Learn gives no codes).
    pub fn restore(self, security: bool) -> Result<Restore, NtStatus> {
        let whole = || if self.size <= MAX_WHOLE { Ok(Restore::Whole) } else { Err(NtStatus::INVALID_PARAMETER) };
        if self.size > i64::MAX as u64 || self.name > 0xFFFF {
            return Err(NtStatus::INVALID_PARAMETER);
        }
        match self.id {
            id::DATA => Ok(Restore::Data),
            id::SPARSE_BLOCK if self.size >= 8 => Ok(Restore::Sparse),
            id::SECURITY_DATA if !security => Ok(Restore::Skip),
            id::SECURITY_DATA | id::EA_DATA | id::LINK | id::REPARSE_DATA => whole(),
            id::ALTERNATE_DATA | id::PROPERTY_DATA | id::OBJECT_ID | id::TXFS_DATA | id::GHOSTED_FILE_EXTENTS => {
                Err(NtStatus::NOT_SUPPORTED)
            }
            _ => Err(NtStatus::INVALID_PARAMETER),
        }
    }
}

/// Of `wanted` bytes forward in a stream with `left` to go: how many are gone,
/// and whether that is all of them (`BackupSeek` does not leave a stream).
pub fn seek(left: u64, wanted: u64) -> (u64, bool) {
    (wanted.min(left), wanted <= left)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_header_is_laid_out_as_the_structure() {
        let h = Header { id: id::DATA, attributes: SPARSE, size: 0x1_0000_0002, name: 6 };
        let b = h.to_bytes();
        assert_eq!(b, [1, 0, 0, 0, 8, 0, 0, 0, 2, 0, 0, 0, 1, 0, 0, 0, 6, 0, 0, 0]);
        assert_eq!(Header::from_bytes(&b), h);
    }

    #[test]
    fn a_stream_is_restored_by_its_kind() {
        let of = |id, size, security| Header { id, size, ..Header::default() }.restore(security);
        assert_eq!(of(id::DATA, 1 << 40, false), Ok(Restore::Data));
        assert_eq!(of(id::SPARSE_BLOCK, 8, false), Ok(Restore::Sparse));
        assert_eq!(of(id::SPARSE_BLOCK, 7, false), Err(NtStatus::INVALID_PARAMETER));
        assert_eq!(of(id::SECURITY_DATA, 1 << 40, false), Ok(Restore::Skip));
        assert_eq!(of(id::SECURITY_DATA, 100, true), Ok(Restore::Whole));
        assert_eq!(of(id::LINK, MAX_WHOLE, true), Ok(Restore::Whole));
        assert_eq!(of(id::LINK, MAX_WHOLE + 1, true), Err(NtStatus::INVALID_PARAMETER));
        assert_eq!(of(id::ALTERNATE_DATA, 1, true), Err(NtStatus::NOT_SUPPORTED));
        assert_eq!(of(0, 0, true), Err(NtStatus::INVALID_PARAMETER));
        assert_eq!(of(99, 0, true), Err(NtStatus::INVALID_PARAMETER));
        assert_eq!(of(id::DATA, u64::MAX, true), Err(NtStatus::INVALID_PARAMETER));
        let long = Header { id: id::DATA, name: 0x1_0000, ..Header::default() };
        assert_eq!(long.restore(true), Err(NtStatus::INVALID_PARAMETER));
    }

    #[test]
    fn a_seek_ends_with_the_stream() {
        assert_eq!(seek(10, 4), (4, true));
        assert_eq!(seek(10, 10), (10, true));
        assert_eq!(seek(10, 11), (10, false));
        assert_eq!(seek(0, u64::MAX), (0, false));
    }
}
