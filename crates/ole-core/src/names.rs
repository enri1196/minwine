//! Element names ([MS-CFB] 2.6.1, 2.6.4) and the names of property sets
//! ([MS-OLEPS] 2.24, Learn's `FmtIdToPropStgName`).

use core::cmp::Ordering;

use com::{guid, hr};

use crate::Result;

/// The most units a name has, without its NUL.
pub const MAX_NAME: usize = 31;

/// An element's name: 1 to 31 UTF-16 units (the root's may be empty).
#[derive(Clone, Copy, Debug)]
pub struct Name {
    units: [u16; MAX_NAME],
    len: u8,
}

impl Name {
    /// The name `s` (without a NUL) for an element: empty, longer than 31
    /// units or with one of the characters `/`, `\`, `:` and `!` it is
    /// `STG_E_INVALIDNAME` ([MS-CFB] 2.6.1).
    pub fn new(s: &[u16]) -> Result<Name> {
        let bad = |c: &u16| b"/\\:!".iter().any(|&b| u16::from(b) == *c) || *c == 0;
        if s.is_empty() || s.iter().any(bad) {
            return Err(hr::STG_E_INVALIDNAME);
        }
        Name::raw(s).ok_or(hr::STG_E_INVALIDNAME)
    }

    /// Any `s` of up to 31 units.
    pub fn raw(s: &[u16]) -> Option<Name> {
        if s.len() > MAX_NAME {
            return None;
        }
        let mut units = [0; MAX_NAME];
        units[..s.len()].copy_from_slice(s);
        Some(Name { units, len: s.len() as u8 })
    }

    /// The name `s` of ASCII characters.
    pub fn ascii(s: &str) -> Name {
        let mut units = [0; MAX_NAME];
        let mut len = 0;
        for (d, b) in units.iter_mut().zip(s.bytes()) {
            *d = u16::from(b);
            len += 1;
        }
        Name { units, len }
    }

    pub fn units(&self) -> &[u16] {
        &self.units[..usize::from(self.len)]
    }
}

/// The upper case ole32 compares names by, from the pairs of native run r1
/// (D1333): `RtlUpcaseUnicodeChar`'s, not Unicode's (U+017F is not an S,
/// U+0131 no I), but the final sigma is a sigma, and a letter whose capital
/// came after Unicode 5.0 has none. Two such pairs were seen (U+A641, U+1D79)
/// and U+2C61, of 5.0, which has its capital; the rest of the list is
/// inferred.
pub(crate) fn upper(c: u16) -> u16 {
    match rtl::case::upcase(c) {
        _ if c == 0x3C2 => 0x3A3,
        0x370..=0x376 | 0x3CF | 0x514..=0x522 | 0x1EFA..=0x1EFE | 0x2C6D..=0x2C72 | 0xA640..=0xA7FF => c,
        up => up,
    }
}

/// The order of the names in a storage ([MS-CFB] 2.6.4): the shorter first,
/// then by upper-cased units. Names that differ in case only are equal.
impl Ord for Name {
    fn cmp(&self, o: &Name) -> Ordering {
        self.len.cmp(&o.len).then_with(|| {
            let (a, b) = (self.units().iter(), o.units().iter());
            a.map(|&c| upper(c)).cmp(b.map(|&c| upper(c)))
        })
    }
}

impl PartialOrd for Name {
    fn partial_cmp(&self, o: &Name) -> Option<Ordering> {
        Some(self.cmp(o))
    }
}

impl PartialEq for Name {
    fn eq(&self, o: &Name) -> bool {
        self.cmp(o) == Ordering::Equal
    }
}

impl Eq for Name {}

/// `FMTID_SummaryInformation`.
pub const FMTID_SUMMARY: [u8; 16] =
    guid::of(0xF29F_85E0, 0x4FF9, 0x1068, [0xAB, 0x91, 0x08, 0x00, 0x2B, 0x27, 0xB3, 0xD9]);
/// `FMTID_DocSummaryInformation`.
pub const FMTID_DOC_SUMMARY: [u8; 16] =
    guid::of(0xD5CD_D502, 0x2E9C, 0x101B, [0x93, 0x97, 0x08, 0x00, 0x2B, 0x2C, 0xF9, 0xAE]);
/// `FMTID_UserDefinedProperties`: the second section of the document
/// summary's stream.
pub const FMTID_USER_DEFINED: [u8; 16] =
    guid::of(0xD5CD_D505, 0x2E9C, 0x101B, [0x93, 0x97, 0x08, 0x00, 0x2B, 0x2C, 0xF9, 0xAE]);
/// `FMTID_GlobalInfo`, `FMTID_ImageContents` and `FMTID_ImageInfo`.
pub const FMTID_GLOBAL_INFO: [u8; 16] =
    guid::of(0x5661_6F00, 0xC154, 0x11CE, [0x85, 0x53, 0x00, 0xAA, 0x00, 0xA1, 0xF9, 0x5B]);
pub const FMTID_IMAGE_CONTENTS: [u8; 16] =
    guid::of(0x5661_6400, 0xC154, 0x11CE, [0x85, 0x53, 0x00, 0xAA, 0x00, 0xA1, 0xF9, 0x5B]);
pub const FMTID_IMAGE_INFO: [u8; 16] =
    guid::of(0x5661_6500, 0xC154, 0x11CE, [0x85, 0x53, 0x00, 0xAA, 0x00, 0xA1, 0xF9, 0x5B]);

/// The format identifiers with a name of their own ([MS-OLEPS] 2.24.1).
const NAMED: [([u8; 16], &str); 5] = [
    (FMTID_SUMMARY, "\u{5}SummaryInformation"),
    (FMTID_DOC_SUMMARY, "\u{5}DocumentSummaryInformation"),
    (FMTID_GLOBAL_INFO, "\u{5}GlobalInfo"),
    (FMTID_IMAGE_CONTENTS, "\u{5}ImageContents"),
    (FMTID_IMAGE_INFO, "\u{5}ImageInfo"),
];

/// The base-32 digits of a property set's name.
const DIGITS: &[u8; 32] = b"abcdefghijklmnopqrstuvwxyz012345";

/// `FmtIdToPropStgName`: the name of the stream or storage that holds the
/// property set `fmtid`: a name of its own, or `\x05` and the identifier's
/// 128 bits, the lowest first, 5 bits a character; a letter whose bits
/// begin with a byte is in upper case.
pub fn from_fmtid(fmtid: &[u8; 16]) -> Name {
    let named = NAMED.iter().find(|(f, _)| f == fmtid);
    // The user-defined properties share the document summary's stream.
    let named = named.or_else(|| (*fmtid == FMTID_USER_DEFINED).then_some(&NAMED[1]));
    if let Some((_, n)) = named {
        return Name::ascii(n);
    }
    let bits = u128::from_le_bytes(*fmtid);
    let mut units = [0u16; MAX_NAME];
    units[0] = 5;
    for (i, u) in units[1..27].iter_mut().enumerate() {
        let d = DIGITS[(bits >> (5 * i)) as usize & 31];
        *u = u16::from(if (5 * i).is_multiple_of(8) { d.to_ascii_uppercase() } else { d });
    }
    Name { units, len: 27 }
}

/// `PropStgNameToFmtId`: the format identifier `name` is the property set
/// name of; `STG_E_INVALIDNAME` when it is not one.
pub fn to_fmtid(name: &[u16]) -> Result<[u8; 16]> {
    let given = Name::raw(name).ok_or(hr::STG_E_INVALIDNAME)?;
    if let Some((f, _)) = NAMED.iter().find(|(_, n)| Name::ascii(n) == given) {
        return Ok(*f);
    }
    if name.len() != 27 || name[0] != 5 {
        return Err(hr::STG_E_INVALIDNAME);
    }
    let mut bits = 0u128;
    for (i, &c) in name[1..].iter().enumerate() {
        let lower = u8::try_from(c).map_err(|_| hr::STG_E_INVALIDNAME)?.to_ascii_lowercase();
        let v = DIGITS.iter().position(|&d| d == lower).ok_or(hr::STG_E_INVALIDNAME)? as u128;
        // The last digit has the three bits left.
        if i == 25 && v > 7 {
            return Err(hr::STG_E_INVALIDNAME);
        }
        bits |= v << (5 * i);
    }
    Ok(bits.to_le_bytes())
}
