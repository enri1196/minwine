//! The `STGM_*` flags of shcore's streams (M11, D1324, D1466): what they let a
//! stream do, `CreateFile`'s arguments for them, and the arithmetic of
//! `IStream::Seek`. Native runs C37 (52335025985) and C38 (52336642996) say what
//! Learn does not.

const READ: u32 = 0;
const WRITE: u32 = 1;
const ACCESS: u32 = 3;
const SHARE: u32 = 0x70;
const CREATE: u32 = 0x1000;
const TRANSACTED: u32 = 0x1_0000;

/// Whether a stream is read, and with it what was there at the start. Both bits
/// together, which Learn does not define, are for reading and writing.
pub fn reads(mode: u32) -> bool {
    mode & ACCESS != WRITE
}

pub fn writes(mode: u32) -> bool {
    mode & ACCESS != READ
}

/// Why a file has no stream for its flags.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refused {
    /// `E_INVALIDARG`.
    Invalid,
    /// Changes that `Commit` makes at once, which minwine does not have.
    Transacted,
}

/// Does `SHCreateStreamOnFileEx` take `mode`? What it does not know it does not
/// look at.
pub fn accepted(mode: u32) -> Result<(), Refused> {
    let (access, transacted) = (mode & ACCESS, mode & TRANSACTED != 0);
    if access == ACCESS || (transacted && access == READ) {
        Err(Refused::Invalid)
    } else if transacted {
        Err(Refused::Transacted)
    } else {
        Ok(())
    }
}

/// Does `SHCreateStreamOnFile` take `mode`? Nothing but the access, who else may
/// open the file, and `STGM_CREATE`.
pub fn accepted_by_old(mode: u32) -> Result<(), Refused> {
    if mode & !(ACCESS | SHARE | CREATE) == 0 { Ok(()) } else { Err(Refused::Invalid) }
}

/// `CreateFile`'s arguments.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Open {
    pub access: u32,
    pub share: u32,
    pub disposition: u32,
    pub flags: u32,
}

/// The arguments for an accepted `mode`, `create` (fCreate) and `attributes`.
pub fn open(mode: u32, create: bool, attributes: u32) -> Open {
    const GENERIC_READ: u32 = 0x8000_0000;
    const GENERIC_WRITE: u32 = 0x4000_0000;
    const FILE_SHARE_READ: u32 = 1;
    const FILE_SHARE_WRITE: u32 = 2;
    const FILE_SHARE_DELETE: u32 = 4;
    const CREATE_NEW: u32 = 1;
    const CREATE_ALWAYS: u32 = 2;
    const OPEN_EXISTING: u32 = 3;
    const ATTRIBUTE_NORMAL: u32 = 0x80;
    /// The stream waits for its file: a transfer that goes on after `ReadFile`
    /// has returned would write to a place that is gone.
    const FLAG_OVERLAPPED: u32 = 0x4000_0000;
    let access = if reads(mode) { GENERIC_READ } else { 0 } | if writes(mode) { GENERIC_WRITE } else { 0 };
    let share = match mode & SHARE {
        0x10 => 0,
        0x20 => FILE_SHARE_READ | FILE_SHARE_DELETE,
        0x30 => FILE_SHARE_WRITE | FILE_SHARE_DELETE,
        _ => FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
    };
    let disposition = match (mode & CREATE != 0, create) {
        (true, _) => CREATE_ALWAYS,
        (false, true) => CREATE_NEW,
        (false, false) => OPEN_EXISTING,
    };
    let attributes = if attributes == 0 { ATTRIBUTE_NORMAL } else { attributes };
    Open { access, share, disposition, flags: attributes & !FLAG_OVERLAPPED }
}

/// Why `IStream::Seek` leaves the position where it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoSeek {
    /// The origin is none of `STREAM_SEEK_*`.
    Origin,
    /// The place is before the start, or past the last one there can be.
    Place,
}

fn from(position: u64, size: u64, origin: u32) -> Result<u64, NoSeek> {
    match origin {
        0 => Ok(0),
        1 => Ok(position),
        2 => Ok(size),
        _ => Err(NoSeek::Origin),
    }
}

/// The new position in a file, which may be after its end.
pub fn seek_file(position: u64, size: u64, by: i64, origin: u32) -> Result<u64, NoSeek> {
    let to = from(position, size, origin)?.checked_add_signed(by);
    to.filter(|&p| p <= i64::MAX as u64).ok_or(NoSeek::Place)
}

/// The new position in memory: below 2 GB, and only the low half of the distance
/// counts.
pub fn seek_memory(position: u64, size: u64, by: i64, origin: u32) -> Result<u64, NoSeek> {
    let to = from(position, size, origin)?.checked_add_signed(i64::from(by as i32));
    to.filter(|&p| p <= i32::MAX as u64).ok_or(NoSeek::Place)
}

#[cfg(test)]
mod tests {
    use super::*;

    const READWRITE: u32 = 2;

    #[test]
    fn modes_become_create_file_arguments() {
        assert_eq!(open(0, false, 0), Open { access: 0x8000_0000, share: 7, disposition: 3, flags: 0x80 });
        // Learn's table of grfMode and fCreate.
        assert_eq!(open(CREATE | WRITE, true, 0).disposition, 2);
        assert_eq!(open(CREATE | WRITE, false, 0).disposition, 2);
        assert_eq!(open(READWRITE, true, 2), Open { access: 0xC000_0000, share: 7, disposition: 1, flags: 2 });
        assert_eq!([open(WRITE, false, 0).access, open(ACCESS, false, 0).access], [0x4000_0000, 0xC000_0000]);
        assert_eq!(open(0, false, 0x4000_0002).flags, 2);
    }

    #[test]
    fn who_else_may_open_the_file() {
        // Run C38: who may read, write and delete it.
        let share = |s| open(s | READWRITE, false, 0).share;
        assert_eq!([0x10, 0x20, 0x30].map(share), [0, 5, 6]);
        assert_eq!([0, 0x40, 0x50, 0x60, 0x70].map(share), [7; 5]);
    }

    #[test]
    fn modes_that_have_no_file() {
        // Runs C37 and C38.
        assert_eq!([accepted(3), accepted(TRANSACTED), accepted(TRANSACTED | 3)], [Err(Refused::Invalid); 3]);
        assert_eq!(accepted(TRANSACTED | CREATE | READWRITE), Err(Refused::Transacted));
        assert_eq!(accepted(TRANSACTED | WRITE), Err(Refused::Transacted));
        for m in [0, 0x1000, 0x2_0000, 0x50, 0x70, 0x0800_0000, 0x0400_0002, 0x4_0000, 0x100, 0x80, 0x8000_0000] {
            assert_eq!(accepted(m), Ok(()), "{m:x}");
        }
        for m in [0, 3, 0x1000, 0x50, 0x70, 0x1042] {
            assert_eq!(accepted_by_old(m), Ok(()), "{m:x}");
        }
        for m in [0x1_0000, 0x2_0000, 0x0800_0000, 0x4_0000, 0x10_0000, 0x100, 0x80, 0x8000_0000] {
            assert_eq!(accepted_by_old(m), Err(Refused::Invalid), "{m:x}");
        }
        assert_eq!([0, 1, 2, 3].map(reads), [true, false, true, true]);
        assert_eq!([0, 1, 2, 3].map(writes), [false, true, true, true]);
    }

    #[test]
    fn seeking_in_a_file() {
        let seek = |by, origin| seek_file(5, 9, by, origin);
        assert_eq!([seek(2, 0), seek(-2, 1), seek(30, 2)], [Ok(2), Ok(3), Ok(39)]);
        assert_eq!([seek(-6, 1), seek(-1, 0), seek(i64::MIN, 2), seek(i64::MAX, 1)], [Err(NoSeek::Place); 4]);
        assert_eq!([seek(0, 3), seek(i64::MAX, 0)], [Err(NoSeek::Origin), Ok(i64::MAX as u64)]);
    }

    #[test]
    fn seeking_in_memory() {
        // Run C38, one after the other in a stream of 51 bytes.
        let mut at = 0;
        for (by, origin, to) in [
            (5u64, 0, Some(5)),
            (0x7FFF_FFFF, 1, None),
            (0x7FFF_FFFF, 0, Some(0x7FFF_FFFF)),
            (1, 1, None),
            (u64::MAX, 1, Some(0x7FFF_FFFE)),
            (0x7FFF_FFFF, 2, None),
            (0xFFFF_FFFF_FFFF_FFCD, 2, Some(0)),
            (0xFFFF_FFFF_FFFF_FFCC, 2, None),
            (0x8000_0000, 0, None),
            (0xFFFF_FFFF, 0, None),
            (0x1_FFFF_FFFF, 0, None),
            (0x1_0000_0001, 0, Some(1)),
            (0x1_0000_0001, 1, Some(2)),
            (0xFFFF_FFFF_0000_0000, 0, Some(0)),
            (0xFFFF_FFFE_0000_0001, 0, Some(1)),
            (0x7FFF_FFFF_FFFF_FFFF, 0, None),
        ] {
            assert_eq!(seek_memory(at, 51, by as i64, origin).ok(), to, "{by:x} by {origin}");
            at = to.unwrap_or(at);
        }
        assert_eq!(seek_memory(1, 51, 0, 3), Err(NoSeek::Origin));
    }
}
