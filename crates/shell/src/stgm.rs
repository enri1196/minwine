//! `SHCreateStreamOnFileEx`'s `STGM_*` flags as `CreateFile`'s arguments, and
//! the arithmetic of `IStream::Seek` (M11, D1324).

const WRITE: u32 = 1;
const READWRITE: u32 = 2;
const ACCESS: u32 = 3;
const SHARE: u32 = 0x70;
const CREATE: u32 = 0x1000;
const TRANSACTED: u32 = 0x1_0000;
const CONVERT: u32 = 0x2_0000;
const DELETEONRELEASE: u32 = 0x0400_0000;

/// What a stream lets its user do.
pub fn reads(mode: u32) -> bool {
    mode & ACCESS != WRITE
}

pub fn writes(mode: u32) -> bool {
    matches!(mode & ACCESS, WRITE | READWRITE)
}

/// `CreateFile`'s arguments.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Open {
    pub access: u32,
    pub share: u32,
    pub disposition: u32,
    pub flags: u32,
}

/// The arguments for `mode`, `create` (fCreate) and `attributes`. `None` for two
/// flags of one group, and for transacted and converting streams, which minwine
/// does not have.
pub fn open(mode: u32, create: bool, attributes: u32) -> Option<Open> {
    const GENERIC_READ: u32 = 0x8000_0000;
    const GENERIC_WRITE: u32 = 0x4000_0000;
    const FILE_SHARE_READ: u32 = 1;
    const FILE_SHARE_WRITE: u32 = 2;
    const CREATE_NEW: u32 = 1;
    const CREATE_ALWAYS: u32 = 2;
    const OPEN_EXISTING: u32 = 3;
    const ATTRIBUTE_NORMAL: u32 = 0x80;
    const DELETE_ON_CLOSE: u32 = 0x0400_0000;
    if mode & (TRANSACTED | CONVERT) != 0 {
        return None;
    }
    let access = match mode & ACCESS {
        0 => GENERIC_READ,
        WRITE => GENERIC_WRITE,
        READWRITE => GENERIC_READ | GENERIC_WRITE,
        _ => return None,
    };
    let share = match mode & SHARE {
        0 | 0x40 => FILE_SHARE_READ | FILE_SHARE_WRITE,
        0x30 => FILE_SHARE_WRITE,
        0x20 => FILE_SHARE_READ,
        0x10 => 0,
        _ => return None,
    };
    let disposition = match (mode & CREATE != 0, create) {
        (true, _) => CREATE_ALWAYS,
        (false, true) => CREATE_NEW,
        (false, false) => OPEN_EXISTING,
    };
    let on_close = if mode & DELETEONRELEASE != 0 { DELETE_ON_CLOSE } else { 0 };
    let attributes = if attributes == 0 { ATTRIBUTE_NORMAL } else { attributes };
    Some(Open { access, share, disposition, flags: attributes | on_close })
}

/// The position after `IStream::Seek`, `None` for one before the start and for
/// an unknown origin. A position after the end is allowed.
pub fn seek(position: u64, size: u64, by: i64, origin: u32) -> Option<u64> {
    let from = match origin {
        0 => 0,
        1 => position,
        2 => size,
        _ => return None,
    };
    from.checked_add_signed(by).filter(|&p| p <= i64::MAX as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modes_become_create_file_arguments() {
        let o = open(0, false, 0).unwrap();
        assert_eq!(o, Open { access: 0x8000_0000, share: 3, disposition: 3, flags: 0x80 });
        // Learn's table of grfMode and fCreate.
        assert_eq!(open(CREATE | WRITE, true, 0).unwrap().disposition, 2);
        assert_eq!(open(CREATE | WRITE, false, 0).unwrap().disposition, 2);
        assert_eq!(open(READWRITE, true, 2).unwrap(), Open { access: 0xC000_0000, share: 3, disposition: 1, flags: 2 });
        // Who else may open the file.
        let share = |s| open(s, false, 0).map(|o| o.share);
        assert_eq!([share(0x10), share(0x20), share(0x30), share(0x40)], [Some(0), Some(1), Some(2), Some(3)]);
        assert_eq!([share(0x50), share(0x70)], [None, None]);
        assert_eq!(open(DELETEONRELEASE | CREATE | WRITE, false, 0).unwrap().flags, 0x0400_0080);
    }

    #[test]
    fn modes_that_have_no_file() {
        assert_eq!([open(3, false, 0), open(TRANSACTED, false, 0), open(CONVERT | CREATE, true, 0)], [None; 3]);
        assert_eq!([reads(0), reads(1), reads(2)], [true, false, true]);
        assert_eq!([writes(0), writes(1), writes(2), writes(3)], [false, true, true, false]);
    }

    #[test]
    fn seeking() {
        assert_eq!([seek(5, 9, 2, 0), seek(5, 9, -2, 1), seek(5, 9, 30, 2)], [Some(2), Some(3), Some(39)]);
        assert_eq!([seek(5, 9, -6, 1), seek(5, 9, -1, 0), seek(5, 9, 0, 3)], [None; 3]);
        assert_eq!([seek(5, 9, i64::MIN, 2), seek(5, 9, i64::MAX, 1)], [None; 2]);
    }
}
