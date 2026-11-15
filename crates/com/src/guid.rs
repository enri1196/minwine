//! GUID text (D318, native run r2's guid family).
//!
//! A GUID is kept in Windows' memory layout: Data1 (u32), Data2 and Data3
//! (u16), all little-endian, then the eight Data4 bytes.

use crate::hr;

/// `{XXXXXXXX-XXXX-XXXX-XXXX-XXXXXXXXXXXX}` with its NUL: 39 units.
pub const TEXT_UNITS: usize = 39;

const HEX: &[u8; 16] = b"0123456789ABCDEF";

/// The order in which the 16 bytes appear in the text.
const ORDER: [usize; 16] = [3, 2, 1, 0, 5, 4, 7, 6, 8, 9, 10, 11, 12, 13, 14, 15];

/// `StringFromGUID2`'s text, upper case, with the NUL.
pub fn format(g: &[u8; 16]) -> [u16; TEXT_UNITS] {
    let mut d = [0u16; TEXT_UNITS];
    let mut n = 0;
    d[n] = u16::from(b'{');
    n += 1;
    for (i, &b) in ORDER.iter().enumerate() {
        if matches!(i, 4 | 6 | 8 | 10) {
            d[n] = u16::from(b'-');
            n += 1;
        }
        d[n] = u16::from(HEX[usize::from(g[b] >> 4)]);
        d[n + 1] = u16::from(HEX[usize::from(g[b] & 15)]);
        n += 2;
    }
    d[n] = u16::from(b'}');
    d
}

fn hex(c: u16) -> Option<u8> {
    match c {
        0x30..=0x39 => Some((c - 0x30) as u8),
        0x41..=0x46 => Some((c - 0x41 + 10) as u8),
        0x61..=0x66 => Some((c - 0x61 + 10) as u8),
        _ => None,
    }
}

/// Parse `{...}` GUID text the way Windows' `CLSIDFromString` does, writing
/// into `g` as it goes: Data1 is zeroed and accumulated in place; Data2,
/// Data3 and each Data4 byte are stored when complete; the first bad
/// character stops the parse and leaves the rest of `g` as it was. `at(i)`
/// is the i-th unit, 0 past the end. True if the text is a whole GUID that
/// ends right after its closing brace.
pub fn parse_braced(at: impl Fn(usize) -> u16, g: &mut [u8; 16]) -> bool {
    if at(0) != u16::from(b'{') {
        return false;
    }
    // Data1, in place.
    g[0..4].copy_from_slice(&[0; 4]);
    let mut d1: u32 = 0;
    for i in 1..9 {
        let Some(v) = hex(at(i)) else { return false };
        d1 = d1 << 4 | u32::from(v);
        g[0..4].copy_from_slice(&d1.to_le_bytes());
    }
    let dash = |i: usize| at(i) == u16::from(b'-');
    if !dash(9) {
        return false;
    }
    // Data2 and Data3: four digits each, stored whole.
    for (start, off) in [(10usize, 4usize), (15, 6)] {
        let mut v: u16 = 0;
        for i in start..start + 4 {
            let Some(h) = hex(at(i)) else { return false };
            v = v << 4 | u16::from(h);
        }
        g[off..off + 2].copy_from_slice(&v.to_le_bytes());
        if !dash(start + 4) {
            return false;
        }
    }
    // Data4: two bytes, a dash, six bytes.
    let mut pos = 20;
    for k in 0..8 {
        if k == 2 {
            if !dash(pos) {
                return false;
            }
            pos += 1;
        }
        let (Some(a), Some(b)) = (hex(at(pos)), hex(at(pos + 1))) else { return false };
        g[8 + k] = a << 4 | b;
        pos += 2;
    }
    at(37) == u16::from(b'}') && at(38) == 0
}

/// What `CLSIDFromString` does with its text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Clsid {
    /// The GUID was parsed (`S_OK`).
    Parsed,
    /// Braced text that is not a GUID: `CO_E_CLASSSTRING`, `g` partly
    /// written.
    Bad,
    /// Not braced: a ProgID to look up (on failure the GUID is zeroed).
    ProgId,
    /// The empty string: `CO_E_CLASSSTRING`, nothing written.
    Empty,
}

pub fn clsid_from_string(at: impl Fn(usize) -> u16, g: &mut [u8; 16]) -> Clsid {
    match at(0) {
        0 => Clsid::Empty,
        0x7B => {
            if parse_braced(at, g) {
                Clsid::Parsed
            } else {
                Clsid::Bad
            }
        }
        _ => Clsid::ProgId,
    }
}

/// `IIDFromString` on a non-NULL string of `len` units: the HRESULT, `g`
/// written as [`parse_braced`] writes it (untouched for a wrong length or
/// a missing brace).
pub fn iid_from_string(at: impl Fn(usize) -> u16, len: usize, g: &mut [u8; 16]) -> u32 {
    if len != 38 {
        return hr::E_INVALIDARG;
    }
    if at(0) != u16::from(b'{') {
        return hr::CO_E_IIDSTRING;
    }
    if parse_braced(at, g) { hr::S_OK } else { hr::CO_E_IIDSTRING }
}

/// Bytes of a GUID given as fields.
pub const fn of(d1: u32, d2: u16, d3: u16, d4: [u8; 8]) -> [u8; 16] {
    let a = d1.to_le_bytes();
    let b = d2.to_le_bytes();
    let c = d3.to_le_bytes();
    [a[0], a[1], a[2], a[3], b[0], b[1], c[0], c[1], d4[0], d4[1], d4[2], d4[3], d4[4], d4[5], d4[6], d4[7]]
}

/// `{xxxxxxxx-0000-0000-C000-000000000046}`: the OLE base GUIDs.
pub const fn ole(d1: u32) -> [u8; 16] {
    of(d1, 0, 0, [0xC0, 0, 0, 0, 0, 0, 0, 0x46])
}

pub const IID_IUNKNOWN: [u8; 16] = ole(0x0000_0000);
pub const IID_ICLASSFACTORY: [u8; 16] = ole(0x0000_0001);
pub const IID_IMALLOC: [u8; 16] = ole(0x0000_0002);
pub const IID_IMARSHAL: [u8; 16] = ole(0x0000_0003);
pub const IID_ISEQUENTIALSTREAM: [u8; 16] =
    of(0x0c73_3a30, 0x2a1c, 0x11ce, [0xad, 0xe5, 0x00, 0xaa, 0x00, 0x44, 0x77, 0x3d]);
pub const IID_ISTREAM: [u8; 16] = ole(0x0000_000c);
pub const IID_IRUNNABLEOBJECT: [u8; 16] = ole(0x0000_0126);
pub const IID_ICLIENTSECURITY: [u8; 16] = ole(0x0000_013D);
pub const IID_ISTDMARSHALINFO: [u8; 16] = ole(0x0000_0018);
pub const IID_INOMARSHAL: [u8; 16] = of(0xecc8_691b, 0xc1db, 0x4dc0, [0x85, 0x5e, 0x65, 0xf6, 0xc5, 0x51, 0xaf, 0x49]);
pub const IID_IAGILEOBJECT: [u8; 16] =
    of(0x94ea_2b94, 0xe9cc, 0x49e0, [0xc0, 0xff, 0xee, 0x64, 0xca, 0x8f, 0x5b, 0x90]);
pub const IID_ICANCELMETHODCALLS: [u8; 16] = ole(0x0000_0029);
pub const IID_IERRORINFO: [u8; 16] = of(0x1cf2_b120, 0x547d, 0x101b, [0x8e, 0x65, 0x08, 0x00, 0x2b, 0x2b, 0xd1, 0x19]);
pub const IID_ICREATEERRORINFO: [u8; 16] =
    of(0x22f0_3340, 0x547d, 0x101b, [0x8e, 0x65, 0x08, 0x00, 0x2b, 0x2b, 0xd1, 0x19]);
pub const IID_IDROPTARGET: [u8; 16] = ole(0x0000_0122);
/// `CLSID_StdMarshal`, the class of standard marshaling.
pub const CLSID_STDMARSHAL: [u8; 16] = ole(0x0000_0017);
/// `CLSID_InProcFreeMarshaler`, the free-threaded marshaler's class.
pub const CLSID_FREEMARSHALER: [u8; 16] = of(0x0000_033a, 0, 0, [0xC0, 0, 0, 0, 0, 0, 0, 0x46]);
