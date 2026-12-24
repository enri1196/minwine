//! The descriptor table UCRT hands a child in `STARTUPINFO.lpReserved2`
//! (D674 item 7, D675 item 8), without guest memory.
//!
//! The bytes are a `u32` count, then one flag byte per descriptor, then one
//! handle per descriptor (little-endian, unaligned, as wide as the parent's
//! own: 8 bytes, or 4 from a 32-bit one, D1150). A UCRT parent passes the
//! count of its table's first block, 64, so `cbReserved2` is 580, or 324. A descriptor that is closed, or opened `_O_NOINHERIT`, is passed as
//! flag 0 and handle -1; every other one with its `_osfile` flags as they
//! are (0x89 `FOPEN|FPIPE|FTEXT`, 0x81, 0xA1 with `FAPPEND`, 0x09 in run
//! r2) and its handle.
//!
//! - [`encoded_len`] and [`encode`]: the parent's side (spawn, Task 42
//!   slice 3);
//! - [`Table`]: the child's side (ucrtbase's `lowio::init`).

/// `_osfile`'s open bit.
pub const FOPEN: u8 = 0x01;
/// The `_osfile` bits a child keeps (ucrtbase's `lowio`): `FOPEN`,
/// `FEOFLAG` 0x02, `FPIPE` 0x08, `FAPPEND` 0x20, `FDEV` 0x40 and `FTEXT`
/// 0x80. `FCRLF` 0x04 (a read's state) and `FNOINHERIT` 0x10 are dropped.
pub const KEPT: u8 = 0x01 | 0x02 | 0x08 | 0x20 | 0x40 | 0x80;
/// The count a UCRT parent passes: its table's first block.
pub const NATIVE_COUNT: usize = 64;
/// The bytes of a handle in the table this program passes, its own width.
const HANDLE: usize = size_of::<usize>();
/// Those of a program of the other width.
const OTHER: usize = 12 - HANDLE;
/// The longest table: `cbReserved2` is a WORD.
pub const MAX_BYTES: usize = 65_535;
/// The most descriptors a table of [`MAX_BYTES`] holds.
pub const MAX_COUNT: usize = (MAX_BYTES - 4) / (1 + HANDLE);
/// `INVALID_HANDLE_VALUE`, a passed descriptor's "none".
pub const INVALID: u64 = u64::MAX;

/// One passed descriptor: its `_osfile` flags and its handle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Entry {
    pub flags: u8,
    pub handle: u64,
}

/// The bytes a table of `count` descriptors takes, or `None` past
/// [`MAX_BYTES`].
pub fn encoded_len(count: usize) -> Option<usize> {
    if count > MAX_COUNT { None } else { Some(4 + (1 + HANDLE) * count) }
}

/// Write the table of `count` descriptors to the start of `out`: `entry(i)`
/// is descriptor `i`'s, `None` for one that is not passed (closed or
/// `_O_NOINHERIT`), which goes as flag 0 and handle -1, as does an entry
/// without [`FOPEN`]. Returns the length, or `None` when `out` is too short
/// or the table would pass [`MAX_BYTES`].
pub fn encode(count: usize, entry: impl Fn(usize) -> Option<Entry>, out: &mut [u8]) -> Option<usize> {
    let len = encoded_len(count)?;
    let out = out.get_mut(..len)?;
    out[..4].copy_from_slice(&(count as u32).to_le_bytes());
    for i in 0..count {
        let e = entry(i).filter(|e| e.flags & FOPEN != 0).unwrap_or(Entry { flags: 0, handle: INVALID });
        out[4 + i] = e.flags;
        let at = 4 + count + HANDLE * i;
        out[at..at + HANDLE].copy_from_slice(&e.handle.to_le_bytes()[..HANDLE]);
    }
    Some(len)
}

/// A child's view of the bytes its creator passed.
#[derive(Clone, Copy, Debug)]
pub struct Table<'a> {
    bytes: &'a [u8],
    count: usize,
    /// The bytes of a handle.
    width: usize,
}

impl<'a> Table<'a> {
    /// The table in `bytes` (`cbReserved2` of them), or `None` when they
    /// are not one: fewer than 4 bytes, or a count whose flags and handles
    /// do not fit. A table longer than its count says is accepted (the
    /// rest is not read), but one of exactly the length a program of the
    /// other width passes is read as that (D1150).
    pub fn parse(bytes: &'a [u8]) -> Option<Table<'a>> {
        let count = u32::from_le_bytes(bytes.get(..4)?.try_into().ok()?) as usize;
        let need = |width: usize| count.checked_mul(1 + width)?.checked_add(4);
        let width = if count != 0 && need(OTHER) == Some(bytes.len()) { OTHER } else { HANDLE };
        if need(width)? > bytes.len() {
            return None;
        }
        Some(Table { bytes, count, width })
    }

    /// The descriptors the table describes.
    pub fn count(&self) -> usize {
        self.count
    }

    /// Descriptor `i`'s flags and handle as passed, or `None` past the
    /// count.
    pub fn raw(&self, i: usize) -> Option<Entry> {
        if i >= self.count {
            return None;
        }
        let bytes = &self.bytes[4 + self.count + self.width * i..];
        let handle = if self.width == 8 {
            u64::from_le_bytes(bytes[..8].try_into().ok()?)
        } else {
            // With its sign: -1 stays "none".
            i64::from(i32::from_le_bytes(bytes[..4].try_into().ok()?)) as u64
        };
        Some(Entry { flags: self.bytes[4 + i], handle })
    }

    /// Descriptor `i` as the child installs it: open ([`FOPEN`]) with a
    /// handle that is neither NULL nor -1, its flags reduced to [`KEPT`].
    /// `None` for a descriptor that stays closed (a child's 0 to 2 then
    /// take their standard handles).
    pub fn get(&self, i: usize) -> Option<Entry> {
        let e = self.raw(i)?;
        if e.flags & FOPEN == 0 || e.handle == 0 || e.handle == INVALID {
            return None;
        }
        Some(Entry { flags: e.flags & KEPT, handle: e.handle })
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use std::vec;
    use std::vec::Vec;

    /// Run r2's `fdinherit-spawn` table (D675 item 8): descriptors 0 to 3,
    /// 6 to 9 open, 4 `_O_NOINHERIT`, 5 closed.
    fn r2() -> Vec<Option<Entry>> {
        let flags = [0x89u8, 0x81, 0x81, 0xA1, 0, 0, 0x09, 0x09, 0xA1, 0xA1];
        (0..NATIVE_COUNT)
            .map(|i| match flags.get(i) {
                Some(&f) if f != 0 => Some(Entry { flags: f, handle: 0x40 + 4 * i as u64 }),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn a_native_table_is_580_bytes_and_round_trips() {
        let entries = r2();
        let mut out = vec![0xEEu8; 600];
        let n = encode(NATIVE_COUNT, |i| entries[i], &mut out).unwrap();
        assert_eq!(n, 580, "r2 fdinherit-spawn-si cb2=580");
        assert_eq!(&out[..4], &64u32.to_le_bytes());
        assert_eq!(&out[4..14], &[0x89, 0x81, 0x81, 0xA1, 0, 0, 0x09, 0x09, 0xA1, 0xA1]);
        assert_eq!(&out[580..], &[0xEE; 20], "nothing past the table");
        // Descriptor 4: flag 0, handle -1, unaligned at 4 + 64 + 32.
        assert_eq!(&out[100..108], &[0xFF; 8]);
        let t = Table::parse(&out[..n]).unwrap();
        assert_eq!(t.count(), 64);
        for (i, e) in entries.iter().enumerate() {
            assert_eq!(t.get(i), *e, "descriptor {i}");
            let raw = t.raw(i).unwrap();
            if e.is_none() {
                assert_eq!(raw, Entry { flags: 0, handle: INVALID });
            }
        }
        assert_eq!(t.get(64), None);
        assert_eq!(t.raw(64), None);
    }

    #[test]
    fn an_entry_without_fopen_is_not_passed() {
        let mut out = [0u8; 4 + 2 * 9];
        let e = |i: usize| Some(Entry { flags: if i == 0 { 0x80 } else { 0x81 }, handle: 0x44 });
        assert_eq!(encode(2, e, &mut out), Some(22));
        let t = Table::parse(&out).unwrap();
        assert_eq!(t.raw(0), Some(Entry { flags: 0, handle: INVALID }));
        assert_eq!(t.get(1), Some(Entry { flags: 0x81, handle: 0x44 }));
    }

    #[test]
    fn the_encoder_checks_its_buffer_and_bound() {
        let mut out = [0u8; 580];
        assert_eq!(encode(64, |_| None, &mut out[..579]), None);
        assert_eq!(encode(0, |_| None, &mut out), Some(4));
        assert_eq!(&out[..4], &[0; 4]);
        assert_eq!(encoded_len(MAX_COUNT), Some(4 + 9 * MAX_COUNT));
        assert!(encoded_len(MAX_COUNT).unwrap() <= MAX_BYTES);
        assert_eq!(encoded_len(MAX_COUNT + 1), None);
        let mut big = vec![0u8; MAX_BYTES + 9];
        assert_eq!(encode(MAX_COUNT + 1, |_| None, &mut big), None);
        assert_eq!(encode(MAX_COUNT, |_| None, &mut big), Some(4 + 9 * MAX_COUNT));
    }

    #[test]
    fn the_child_refuses_what_is_not_a_table() {
        assert!(Table::parse(&[]).is_none());
        assert!(Table::parse(&[1, 0, 0]).is_none());
        // A count whose flags and handles do not fit.
        let mut b = vec![0u8; 4 + 9 * 3];
        b[0] = 4;
        assert!(Table::parse(&b).is_none());
        b[..4].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(Table::parse(&b).is_none());
        // Bytes that are not a table at all, as a raw cbReserved2 may be.
        let raw: Vec<u8> = (0..37u32).map(|i| (i * 7 + 3) as u8).collect();
        assert!(Table::parse(&raw).is_none());
        // Exactly fitting, and longer than the count says.
        b[..4].copy_from_slice(&3u32.to_le_bytes());
        assert_eq!(Table::parse(&b).unwrap().count(), 3);
        b.extend([0xAB; 5]);
        let t = Table::parse(&b).unwrap();
        assert_eq!(t.count(), 3);
        assert_eq!(t.get(0), None, "flag 0");
        // An empty table.
        assert_eq!(Table::parse(&[0, 0, 0, 0]).unwrap().count(), 0);
    }

    #[test]
    fn the_child_installs_open_entries_with_a_handle_and_known_flags() {
        let entries = [
            Entry { flags: 0x89, handle: 0x48 },             // kept
            Entry { flags: 0x81, handle: INVALID },          // -1: closed
            Entry { flags: 0x81, handle: 0 },                // NULL: closed
            Entry { flags: 0x08, handle: 0x4C },             // not open
            Entry { flags: 0xFF, handle: 0x50 },             // FCRLF, FNOINHERIT dropped
            Entry { flags: 0x43, handle: 0xFFFF_FFFF_0000 }, // FDEV|FEOFLAG kept
        ];
        let mut b = vec![0u8; 4 + 9 * entries.len()];
        b[..4].copy_from_slice(&(entries.len() as u32).to_le_bytes());
        for (i, e) in entries.iter().enumerate() {
            b[4 + i] = e.flags;
            let at = 4 + entries.len() + 8 * i;
            b[at..at + 8].copy_from_slice(&e.handle.to_le_bytes());
        }
        let t = Table::parse(&b).unwrap();
        assert_eq!(t.get(0), Some(entries[0]));
        assert_eq!(t.get(1), None);
        assert_eq!(t.get(2), None);
        assert_eq!(t.get(3), None);
        assert_eq!(t.get(4), Some(Entry { flags: 0xEB, handle: 0x50 }));
        assert_eq!(t.get(5), Some(entries[5]));
        assert_eq!(t.raw(4), Some(entries[4]));
    }
}
