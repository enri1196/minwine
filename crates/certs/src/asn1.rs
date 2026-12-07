//! DER elements as borrowed spans (D739 item 7): each element keeps its
//! whole encoding (`raw`, what a signature covers or crypt32 hands out) and
//! its value bytes. The header and length are read by RustCrypto's `der`,
//! strictly (definite, minimal lengths); a BER-only encoding is an error.

use der::{Decode, Header, Reader, SliceReader};

/// A malformed or unexpected encoding.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Malformed;

pub type Result<T> = core::result::Result<T, Malformed>;

impl From<der::Error> for Malformed {
    fn from(_: der::Error) -> Malformed {
        Malformed
    }
}

/// Universal tags as their first octet.
pub mod tag {
    pub const BOOLEAN: u8 = 0x01;
    pub const INTEGER: u8 = 0x02;
    pub const BIT_STRING: u8 = 0x03;
    pub const OCTET_STRING: u8 = 0x04;
    pub const NULL: u8 = 0x05;
    pub const OID: u8 = 0x06;
    pub const UTF8_STRING: u8 = 0x0C;
    pub const NUMERIC_STRING: u8 = 0x12;
    pub const PRINTABLE_STRING: u8 = 0x13;
    pub const TELETEX_STRING: u8 = 0x14;
    pub const IA5_STRING: u8 = 0x16;
    pub const UTC_TIME: u8 = 0x17;
    pub const GENERALIZED_TIME: u8 = 0x18;
    pub const VISIBLE_STRING: u8 = 0x1A;
    pub const UNIVERSAL_STRING: u8 = 0x1C;
    pub const BMP_STRING: u8 = 0x1E;
    pub const SEQUENCE: u8 = 0x30;
    pub const SET: u8 = 0x31;

    /// `[n]` constructed (`EXPLICIT`, or `IMPLICIT` of a constructed type).
    pub const fn context(n: u8) -> u8 {
        0xA0 | n
    }

    /// `[n]` primitive (`IMPLICIT` of a primitive type).
    pub const fn context_primitive(n: u8) -> u8 {
        0x80 | n
    }
}

/// One element.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tlv<'a> {
    /// The identifier octet (low-tag-number form; a high tag number reads
    /// as its first octet, which no structure here expects).
    pub tag: u8,
    /// Tag, length and value.
    pub raw: &'a [u8],
    /// The value.
    pub value: &'a [u8],
}

impl<'a> Tlv<'a> {
    /// The element at the start of `bytes` and what follows it.
    pub fn split(bytes: &'a [u8]) -> Result<(Tlv<'a>, &'a [u8])> {
        let mut r = SliceReader::new(bytes)?;
        let raw = r.tlv_bytes()?;
        let mut h = SliceReader::new(raw)?;
        let header = Header::decode(&mut h)?;
        let len = usize::try_from(header.length())?;
        let value = raw.get(raw.len() - len..).ok_or(Malformed)?;
        Ok((Tlv { tag: *raw.first().ok_or(Malformed)?, raw, value }, &bytes[raw.len()..]))
    }

    /// The single element `bytes` holds; trailing bytes are an error.
    pub fn whole(bytes: &'a [u8]) -> Result<Tlv<'a>> {
        let (t, rest) = Tlv::split(bytes)?;
        if rest.is_empty() { Ok(t) } else { Err(Malformed) }
    }

    /// The first element of `bytes`, trailing bytes ignored (a
    /// `WIN_CERTIFICATE`'s padding).
    pub fn first(bytes: &'a [u8]) -> Result<Tlv<'a>> {
        Tlv::split(bytes).map(|(t, _)| t)
    }

    /// This element if its tag is `tag`.
    pub fn expect(self, tag: u8) -> Result<Tlv<'a>> {
        if self.tag == tag { Ok(self) } else { Err(Malformed) }
    }

    /// The elements inside a constructed element.
    pub fn children(self) -> Children<'a> {
        Children { rest: self.value }
    }

    pub fn is_constructed(self) -> bool {
        self.tag & 0x20 != 0
    }
}

/// The elements of a constructed value, in order.
#[derive(Clone, Copy, Debug)]
pub struct Children<'a> {
    rest: &'a [u8],
}

impl<'a> Children<'a> {
    pub fn new(value: &'a [u8]) -> Children<'a> {
        Children { rest: value }
    }

    /// The next element, which must exist.
    pub fn next_tlv(&mut self) -> Result<Tlv<'a>> {
        self.next().ok_or(Malformed)?
    }

    /// The next element if its tag is `tag`, else nothing taken.
    pub fn optional(&mut self, tag: u8) -> Result<Option<Tlv<'a>>> {
        match self.rest.first() {
            Some(&t) if t == tag => self.next_tlv().map(Some),
            _ => Ok(None),
        }
    }

    /// The next element, which must have tag `tag`.
    pub fn expect(&mut self, tag: u8) -> Result<Tlv<'a>> {
        self.next_tlv()?.expect(tag)
    }

    pub fn is_empty(&self) -> bool {
        self.rest.is_empty()
    }

    /// Nothing may follow.
    pub fn end(&self) -> Result<()> {
        if self.rest.is_empty() { Ok(()) } else { Err(Malformed) }
    }
}

impl<'a> Iterator for Children<'a> {
    type Item = Result<Tlv<'a>>;

    fn next(&mut self) -> Option<Result<Tlv<'a>>> {
        if self.rest.is_empty() {
            return None;
        }
        match Tlv::split(self.rest) {
            Ok((t, rest)) => {
                self.rest = rest;
                Some(Ok(t))
            }
            Err(e) => {
                self.rest = &[];
                Some(Err(e))
            }
        }
    }
}

/// An OID's content octets, checked by `const-oid`.
pub fn oid(t: Tlv<'_>) -> Result<&[u8]> {
    let t = t.expect(tag::OID)?;
    const_oid::ObjectIdentifierRef::from_bytes(t.value).map_err(|_| Malformed)?;
    Ok(t.value)
}

/// Write the dotted form of the OID with content octets `oid` to `out`.
pub fn write_dotted(oid: &[u8], out: &mut impl core::fmt::Write) -> Result<()> {
    let o = const_oid::ObjectIdentifierRef::from_bytes(oid).map_err(|_| Malformed)?;
    write!(out, "{o}").map_err(|_| Malformed)
}

/// A `BOOLEAN`'s value (DER: 0 or 0xFF; any nonzero is true).
pub fn boolean(t: Tlv<'_>) -> Result<bool> {
    match t.expect(tag::BOOLEAN)?.value {
        [b] => Ok(*b != 0),
        _ => Err(Malformed),
    }
}

/// A small non-negative `INTEGER`.
pub fn small_uint(t: Tlv<'_>) -> Result<u64> {
    let v = t.expect(tag::INTEGER)?.value;
    if v.is_empty() || v.len() > 9 || v[0] & 0x80 != 0 {
        return Err(Malformed);
    }
    let v = if v.len() == 9 {
        if v[0] != 0 {
            return Err(Malformed);
        }
        &v[1..]
    } else {
        v
    };
    Ok(v.iter().fold(0u64, |a, &b| (a << 8) | u64::from(b)))
}

/// An `INTEGER`'s magnitude without leading zero octets (for keys).
pub fn unsigned_bytes(t: Tlv<'_>) -> Result<&[u8]> {
    let v = t.expect(tag::INTEGER)?.value;
    if v.is_empty() {
        return Err(Malformed);
    }
    let start = v.iter().position(|&b| b != 0).unwrap_or(v.len() - 1);
    Ok(&v[start..])
}

/// A `BIT STRING`'s unused-bit count and its octets.
pub fn bit_string(t: Tlv<'_>) -> Result<(u8, &[u8])> {
    match t.expect(tag::BIT_STRING)?.value.split_first() {
        Some((&unused, bits)) if unused < 8 && (unused == 0 || !bits.is_empty()) => Ok((unused, bits)),
        _ => Err(Malformed),
    }
}

/// Seconds since 1970-01-01 of a `UTCTime` or `GeneralizedTime`
/// (RFC 5280's forms; a `GeneralizedTime` may carry fractional seconds,
/// as RFC 3161's `genTime` does, which are dropped).
pub fn time(t: Tlv<'_>) -> Result<i64> {
    let v = t.value;
    let digits = |s: &[u8]| -> Result<i64> {
        s.iter()
            .try_fold(0i64, |a, &c| if c.is_ascii_digit() { Ok(a * 10 + i64::from(c - b'0')) } else { Err(Malformed) })
    };
    let (year, rest) = match t.tag {
        tag::UTC_TIME => {
            if v.len() != 13 {
                return Err(Malformed);
            }
            let yy = digits(&v[..2])?;
            (if yy < 50 { 2000 + yy } else { 1900 + yy }, &v[2..])
        }
        tag::GENERALIZED_TIME => {
            if v.len() < 15 {
                return Err(Malformed);
            }
            (digits(&v[..4])?, &v[4..])
        }
        _ => return Err(Malformed),
    };
    let (fields, tail) = rest.split_at(10);
    let month = digits(&fields[..2])?;
    let day = digits(&fields[2..4])?;
    let hour = digits(&fields[4..6])?;
    let minute = digits(&fields[6..8])?;
    let second = digits(&fields[8..10])?;
    let tail = match tail.split_first() {
        Some((b'.', frac)) if t.tag == tag::GENERALIZED_TIME => {
            let n = frac.iter().take_while(|c| c.is_ascii_digit()).count();
            if n == 0 {
                return Err(Malformed);
            }
            &frac[n..]
        }
        _ => tail,
    };
    if tail != b"Z" || !(1..=12).contains(&month) || day < 1 || day > days_in(year, month) {
        return Err(Malformed);
    }
    if hour > 23 || minute > 59 || second > 59 {
        return Err(Malformed);
    }
    Ok(days_from_civil(year, month, day) * 86_400 + hour * 3600 + minute * 60 + second)
}

fn days_in(year: i64, month: i64) -> i64 {
    match month {
        2 if (year % 4 == 0 && year % 100 != 0) || year % 400 == 0 => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// Days from 1970-01-01 to the date (proleptic Gregorian).
pub fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// Seconds since 1970 as a `FILETIME` (100 ns units since 1601), clamped
/// to the representable range.
pub fn filetime(unix: i64) -> u64 {
    const EPOCH_DIFF: i64 = 11_644_473_600;
    let t = (i128::from(unix) + i128::from(EPOCH_DIFF)) * 10_000_000;
    t.clamp(0, i128::from(u64::MAX)) as u64
}

/// A `FILETIME` as seconds since 1970.
pub fn unix_of_filetime(ft: u64) -> i64 {
    (ft / 10_000_000) as i64 - 11_644_473_600
}
