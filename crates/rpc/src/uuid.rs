//! UUIDs and their text form (Learn: `UuidToString`, `UuidFromString`;
//! C706 Appendix A's string representation).

/// A UUID in memory order (`UUID`/`GUID`: three little-endian words, then
/// eight bytes).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Hash)]
pub struct Uuid {
    pub d1: u32,
    pub d2: u16,
    pub d3: u16,
    pub d4: [u8; 8],
}

/// The length of the text form, without the NUL.
pub const TEXT_LEN: usize = 36;

impl Uuid {
    pub const NIL: Uuid = Uuid { d1: 0, d2: 0, d3: 0, d4: [0; 8] };

    pub fn is_nil(&self) -> bool {
        *self == Uuid::NIL
    }

    /// The 16 bytes of a `UUID` in memory (and on the wire in little
    /// endian NDR).
    pub fn to_bytes(self) -> [u8; 16] {
        let mut b = [0u8; 16];
        let fields =
            self.d1.to_le_bytes().into_iter().chain(self.d2.to_le_bytes()).chain(self.d3.to_le_bytes()).chain(self.d4);
        for (d, v) in b.iter_mut().zip(fields) {
            *d = v;
        }
        b
    }

    pub fn from_bytes(b: [u8; 16]) -> Uuid {
        let (d1, rest) = b.split_first_chunk::<4>().unwrap_or((&[0; 4], &[]));
        let (d2, rest) = rest.split_first_chunk::<2>().unwrap_or((&[0; 2], &[]));
        let (d3, rest) = rest.split_first_chunk::<2>().unwrap_or((&[0; 2], &[]));
        let d4 = rest.first_chunk::<8>().copied().unwrap_or_default();
        Uuid { d1: u32::from_le_bytes(*d1), d2: u16::from_le_bytes(*d2), d3: u16::from_le_bytes(*d3), d4 }
    }

    /// `xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx` in lower case, as
    /// `UuidToString` writes it.
    pub fn to_text(self) -> [u8; TEXT_LEN] {
        const HEX: &[u8; 16] = b"0123456789abcdef";
        let mut out = [b'-'; TEXT_LEN];
        let b = self.to_bytes();
        // The text spells d1, d2 and d3 most significant first, then d4 in
        // order.
        let order: [u8; 16] =
            [b[3], b[2], b[1], b[0], b[5], b[4], b[7], b[6], b[8], b[9], b[10], b[11], b[12], b[13], b[14], b[15]];
        let mut at = 0;
        for (i, byte) in order.iter().enumerate() {
            if matches!(i, 4 | 6 | 8 | 10) {
                at += 1;
            }
            out[at] = HEX[usize::from(byte >> 4)];
            out[at + 1] = HEX[usize::from(byte & 0xF)];
            at += 2;
        }
        out
    }

    /// Parse the 36-character text form, hex digits of either case and
    /// nothing around it (no braces). `None` for anything else.
    pub fn parse(text: &[u8]) -> Option<Uuid> {
        if text.len() != TEXT_LEN {
            return None;
        }
        let mut order = [0u8; 16];
        let mut at = 0;
        for (i, slot) in order.iter_mut().enumerate() {
            if matches!(i, 4 | 6 | 8 | 10) {
                if text[at] != b'-' {
                    return None;
                }
                at += 1;
            }
            *slot = (hex(text[at])? << 4) | hex(text[at + 1])?;
            at += 2;
        }
        let o = order;
        Some(Uuid::from_bytes([
            o[3], o[2], o[1], o[0], o[5], o[4], o[7], o[6], o[8], o[9], o[10], o[11], o[12], o[13], o[14], o[15],
        ]))
    }
}

fn hex(c: u8) -> Option<u8> {
    match c {
        b'0'..=b'9' => Some(c - b'0'),
        b'a'..=b'f' => Some(c - b'a' + 10),
        b'A'..=b'F' => Some(c - b'A' + 10),
        _ => None,
    }
}
