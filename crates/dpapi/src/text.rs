//! GUIDs (their 16 bytes in Windows' order and their text) and SIDs as
//! text.

use crate::Error;
use crate::cursor::{Reader, Writer};

/// A GUID: `Data1`, `Data2` and `Data3` little-endian, then `Data4`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Guid {
    pub data1: u32,
    pub data2: u16,
    pub data3: u16,
    pub data4: [u8; 8],
}

/// The units of a GUID's text without braces.
pub const GUID_TEXT_UNITS: usize = 36;

const HEX: &[u8; 16] = b"0123456789abcdef";

impl Guid {
    /// A random (version 4) GUID from 16 random bytes, as Windows makes a
    /// master key's.
    pub fn random(r: [u8; 16]) -> Guid {
        let mut g = Guid::from_bytes(&r).expect("16 bytes");
        g.data3 = (g.data3 & 0x0FFF) | 0x4000;
        g.data4[0] = (g.data4[0] & 0x3F) | 0x80;
        g
    }

    pub(crate) fn read(r: &mut Reader<'_>) -> Result<Guid, Error> {
        Ok(Guid { data1: r.u32()?, data2: r.u16()?, data3: r.u16()?, data4: r.array()? })
    }

    pub(crate) fn write(&self, w: &mut Writer<'_>) {
        w.u32(self.data1);
        w.u16(self.data2);
        w.u16(self.data3);
        w.put(&self.data4);
    }

    pub fn from_bytes(b: &[u8]) -> Result<Guid, Error> {
        let mut r = Reader::new(b);
        let g = Guid::read(&mut r)?;
        if r.pos() != b.len() {
            return Err(Error::Malformed);
        }
        Ok(g)
    }

    pub fn to_bytes(&self) -> [u8; 16] {
        let mut b = [0u8; 16];
        self.write(&mut Writer::new(&mut b));
        b
    }

    /// The lowercase text without braces, `xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx`:
    /// a master key file's name and the GUID in its header.
    pub fn text(&self) -> [u16; GUID_TEXT_UNITS] {
        let mut out = [0u16; GUID_TEXT_UNITS];
        let mut n = 0;
        let groups: [&[u8]; 5] = [
            &self.data1.to_be_bytes(),
            &self.data2.to_be_bytes(),
            &self.data3.to_be_bytes(),
            &self.data4[..2],
            &self.data4[2..],
        ];
        for (i, g) in groups.iter().enumerate() {
            if i > 0 {
                out[n] = u16::from(b'-');
                n += 1;
            }
            for &b in g.iter() {
                out[n] = u16::from(HEX[usize::from(b >> 4)]);
                out[n + 1] = u16::from(HEX[usize::from(b & 15)]);
                n += 2;
            }
        }
        out
    }

    /// The GUID of its text (either case, no braces).
    pub fn parse_text(t: &[u16]) -> Option<Guid> {
        if t.len() != GUID_TEXT_UNITS {
            return None;
        }
        let mut bytes = [0u8; 16];
        let mut n = 0;
        let mut i = 0;
        while i < t.len() {
            if matches!(i, 8 | 13 | 18 | 23) {
                if t[i] != u16::from(b'-') {
                    return None;
                }
                i += 1;
                continue;
            }
            bytes[n] = (nibble(t[i])? << 4) | nibble(t[i + 1])?;
            n += 1;
            i += 2;
        }
        let mut d1 = [0u8; 4];
        d1.copy_from_slice(&bytes[..4]);
        let mut d2 = [0u8; 2];
        d2.copy_from_slice(&bytes[4..6]);
        let mut d3 = [0u8; 2];
        d3.copy_from_slice(&bytes[6..8]);
        let mut d4 = [0u8; 8];
        d4.copy_from_slice(&bytes[8..]);
        Some(Guid {
            data1: u32::from_be_bytes(d1),
            data2: u16::from_be_bytes(d2),
            data3: u16::from_be_bytes(d3),
            data4: d4,
        })
    }
}

fn nibble(c: u16) -> Option<u8> {
    let c = u8::try_from(c).ok()?;
    match c {
        b'0'..=b'9' => Some(c - b'0'),
        b'a'..=b'f' => Some(c - b'a' + 10),
        b'A'..=b'F' => Some(c - b'A' + 10),
        _ => None,
    }
}

/// The units of the longest SID text: `S-1-` and a 48-bit authority, then
/// 15 sub-authorities of up to 10 digits, each after a dash.
pub const SID_TEXT_UNITS: usize = 4 + 15 + 15 * 11;

/// A binary SID's text, `S-1-5-21-...`, as `ConvertSidToStringSid` writes
/// it: the authority in decimal below 2^32, else `0x` and 12 hex digits.
/// `None` for bytes that are not one SID.
pub fn sid_text(sid: &[u8], out: &mut [u16; SID_TEXT_UNITS]) -> Option<usize> {
    let mut r = Reader::new(sid);
    let revision = r.array::<1>().ok()?[0];
    let count = usize::from(r.array::<1>().ok()?[0]);
    let authority: [u8; 6] = r.array().ok()?;
    if revision != 1 || count > 15 || sid.len() != 8 + 4 * count {
        return None;
    }
    let mut n = 0;
    let mut push = |c: u8, out: &mut [u16; SID_TEXT_UNITS]| {
        out[n] = u16::from(c);
        n += 1;
    };
    for &c in b"S-1-" {
        push(c, out);
    }
    let mut a = [0u8; 8];
    a[2..].copy_from_slice(&authority);
    let value = u64::from_be_bytes(a);
    if value >> 32 == 0 {
        decimal(value, |c| push(c, out));
    } else {
        push(b'0', out);
        push(b'x', out);
        for &b in authority.iter() {
            push(HEX[usize::from(b >> 4)].to_ascii_uppercase(), out);
            push(HEX[usize::from(b & 15)].to_ascii_uppercase(), out);
        }
    }
    for _ in 0..count {
        push(b'-', out);
        decimal(u64::from(r.u32().ok()?), |c| push(c, out));
    }
    Some(n)
}

fn decimal(v: u64, mut push: impl FnMut(u8)) {
    let mut d = [0u8; 20];
    let mut n = 0;
    let mut v = v;
    loop {
        d[n] = b'0' + (v % 10) as u8;
        n += 1;
        v /= 10;
        if v == 0 {
            break;
        }
    }
    for i in (0..n).rev() {
        push(d[i]);
    }
}
