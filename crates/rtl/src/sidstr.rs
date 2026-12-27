//! SID strings for `ConvertStringSidToSidW` and `ConvertSidToStringSidW`
//! (M11, D951), as native run 50122810967 showed them (`sidstr.*` lines of
//! `docs/m11-evidence/icacls/run-50122810967`).
//!
//! Observed:
//! - `S-` in either case, then the revision, the identifier authority and
//!   at least one sub-authority, each a decimal number or `0x`/`0X` and hex
//!   digits; leading zeros are taken (`S-01-5-032`);
//! - the revision is stored as given (`S-2-5-32` gives a SID of revision
//!   2, which `ConvertSidToStringSidW` then refuses);
//! - an authority of 2^48 or more is refused; a sub-authority past 2^32-1
//!   becomes 2^32-1;
//! - a space before or after, an empty field and `S-1-5` (no
//!   sub-authority) are refused (`ERROR_INVALID_SID`);
//! - the two-letter SDDL aliases in either case (`BU`, `bu`, `SY`, `WD`),
//!   `LA` as the machine's account 500; `DA` refused on a machine in no
//!   domain;
//! - an authority of 2^32 or more is written `0x` and upper-case hex digits
//!   without padding (`S-1-0x100000000-1`), a smaller one in decimal.
//!
//! Inferred: `LG` as the machine's account 501 (the SDDL output side shows
//! it); the other domain aliases refused as `DA` is. Limit `sid-strings`:
//! Windows took a string of 16 sub-authorities (a 72-byte SID); minwine's
//! SIDs hold at most 15, so more are refused.

use crate::sid;

/// A SID's bytes and length.
pub type Sid = ([u8; sid::length(sid::MAX_SUB_AUTHORITIES)], usize);

/// `ERROR_INVALID_SID`: what both directions answer for what they refuse.
pub const ERROR_INVALID_SID: u32 = 1337;

/// The RIDs `LA` and `LG` name in the machine's domain.
const DOMAIN_ALIASES: [(&str, u32); 2] = [("LA", 500), ("LG", 501)];

/// A field's number: decimal, or `0x`/`0X` and hex digits. Digits past
/// `u64`'s range saturate (the callers clamp or refuse).
fn number(f: &[u16]) -> Option<u64> {
    let (digits, radix) = match f {
        [z, x, rest @ ..] if *z == u16::from(b'0') && (*x == u16::from(b'x') || *x == u16::from(b'X')) => (rest, 16),
        _ => (f, 10),
    };
    if digits.is_empty() {
        return None;
    }
    digits.iter().try_fold(0u64, |v, &u| {
        let d = char::from_u32(u32::from(u))?.to_digit(radix)?;
        Some(v.saturating_mul(u64::from(radix)).saturating_add(u64::from(d)))
    })
}

/// The SID of string `s` (UTF-16 units, no terminator). `domain` is the
/// machine's domain SID (`S-1-5-21-a-b-c`), for `LA` and `LG`.
pub fn parse(s: &[u16], domain: Option<&[u8]>) -> Result<Sid, u32> {
    if s.len() == 2 {
        if let Some(alias) = crate::sddl::alias(s) {
            return Ok(alias);
        }
        let up = |u: u16| if (u16::from(b'a')..=u16::from(b'z')).contains(&u) { u - 32 } else { u };
        if let Some(&(_, rid)) =
            DOMAIN_ALIASES.iter().find(|(name, _)| name.bytes().zip(s).all(|(b, &u)| up(u) == u16::from(b)))
        {
            let d = domain.ok_or(ERROR_INVALID_SID)?;
            return with_rid(d, rid).ok_or(ERROR_INVALID_SID);
        }
        return Err(ERROR_INVALID_SID);
    }
    let mut fields = s.split(|&u| u == u16::from(b'-'));
    let prefix = fields.next().ok_or(ERROR_INVALID_SID)?;
    if prefix != [u16::from(b'S')] && prefix != [u16::from(b's')] {
        return Err(ERROR_INVALID_SID);
    }
    let revision = fields.next().and_then(number).filter(|&r| r <= 0xFF).ok_or(ERROR_INVALID_SID)?;
    let authority = fields.next().and_then(number).filter(|&a| a < 1 << 48).ok_or(ERROR_INVALID_SID)?;
    let mut subs = [0u32; sid::MAX_SUB_AUTHORITIES as usize];
    let mut n = 0;
    for f in fields {
        let v = number(f).ok_or(ERROR_INVALID_SID)?;
        *subs.get_mut(n).ok_or(ERROR_INVALID_SID)? = u32::try_from(v).unwrap_or(u32::MAX);
        n += 1;
    }
    if n == 0 {
        return Err(ERROR_INVALID_SID);
    }
    let a = authority.to_be_bytes();
    let mut out = sid::encode([a[2], a[3], a[4], a[5], a[6], a[7]], &subs[..n]);
    out.0[0] = revision as u8;
    Ok(out)
}

/// `domain` with `rid` appended, if it has room.
pub fn with_rid(domain: &[u8], rid: u32) -> Option<Sid> {
    let (authority, subs, n) = sid::decode(domain)?;
    let mut all = [0u32; sid::MAX_SUB_AUTHORITIES as usize];
    all[..n].copy_from_slice(&subs[..n]);
    *all.get_mut(n)? = rid;
    Some(sid::encode(authority, &all[..=n]))
}

/// Write SID `s`'s string through `out`, a unit at a time. A SID whose
/// revision is not 1, with more than 15 sub-authorities or shorter than
/// its count says is refused.
pub fn format(s: &[u8], out: &mut dyn FnMut(u16)) -> Result<(), u32> {
    let header: &[u8; 8] = s.first_chunk().ok_or(ERROR_INVALID_SID)?;
    if header[0] != sid::REVISION || !sid::valid_header(header) || s.len() < sid::length(header[1]) {
        return Err(ERROR_INVALID_SID);
    }
    let mut text = |t: &str| t.bytes().for_each(|b| out(u16::from(b)));
    text("S-1-");
    let mut a = [0u8; 8];
    a[2..].copy_from_slice(&header[2..8]);
    let authority = u64::from_be_bytes(a);
    let mut buf = [0u8; 24];
    if authority >= 1 << 32 {
        text("0x");
        text(hex_upper(authority, &mut buf));
    } else {
        text(decimal(authority, &mut buf));
    }
    for i in 0..usize::from(header[1]) {
        let at = 8 + 4 * i;
        let v = u32::from_le_bytes([s[at], s[at + 1], s[at + 2], s[at + 3]]);
        text("-");
        text(decimal(u64::from(v), &mut buf));
    }
    Ok(())
}

/// `v` in decimal, in `buf`.
pub fn decimal(mut v: u64, buf: &mut [u8; 24]) -> &str {
    let mut at = buf.len();
    loop {
        at -= 1;
        buf[at] = b'0' + (v % 10) as u8;
        v /= 10;
        if v == 0 {
            break;
        }
    }
    core::str::from_utf8(&buf[at..]).unwrap_or("")
}

/// `v` in upper-case hex without padding, in `buf`.
fn hex_upper(mut v: u64, buf: &mut [u8; 24]) -> &str {
    let mut at = buf.len();
    loop {
        at -= 1;
        buf[at] = b"0123456789ABCDEF"[(v & 0xF) as usize];
        v >>= 4;
        if v == 0 {
            break;
        }
    }
    core::str::from_utf8(&buf[at..]).unwrap_or("")
}

#[cfg(test)]
mod tests {
    use super::*;

    extern crate std;
    use std::string::String;
    use std::vec::Vec;

    fn w(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }

    fn text(s: &[u8]) -> Result<String, u32> {
        let mut out = Vec::new();
        format(s, &mut |u| out.push(u))?;
        Ok(String::from_utf16(&out).unwrap())
    }

    fn round(s: &str) -> Result<String, u32> {
        let (b, n) = parse(&w(s), Some(&sid::encode([0, 0, 0, 0, 0, 5], &[21, 1, 2, 3]).0[..24]))?;
        text(&b[..n])
    }

    #[test]
    fn the_strings_windows_took() {
        // Run 50122810967, `sidstr.parse` lines.
        assert_eq!(round("S-1-5-32-545").as_deref(), Ok("S-1-5-32-545"));
        assert_eq!(round("s-1-5-32-545").as_deref(), Ok("S-1-5-32-545"));
        assert_eq!(round("BU").as_deref(), Ok("S-1-5-32-545"));
        assert_eq!(round("bu").as_deref(), Ok("S-1-5-32-545"));
        assert_eq!(round("SY").as_deref(), Ok("S-1-5-18"));
        assert_eq!(round("WD").as_deref(), Ok("S-1-1-0"));
        assert_eq!(round("LA").as_deref(), Ok("S-1-5-21-1-2-3-500"));
        assert_eq!(round("S-1-0x10-1").as_deref(), Ok("S-1-16-1"));
        assert_eq!(round("S-1-0X10-1").as_deref(), Ok("S-1-16-1"));
        assert_eq!(round("S-1-281474976710655-1").as_deref(), Ok("S-1-0xFFFFFFFFFFFF-1"));
        assert_eq!(round("S-1-4294967296-1").as_deref(), Ok("S-1-0x100000000-1"));
        assert_eq!(round("S-1-5-4294967295").as_deref(), Ok("S-1-5-4294967295"));
        assert_eq!(round("S-1-5-4294967296").as_deref(), Ok("S-1-5-4294967295"));
        assert_eq!(round("S-1-5-0x20").as_deref(), Ok("S-1-5-32"));
        assert_eq!(round("S-01-5-32").as_deref(), Ok("S-1-5-32"));
        assert_eq!(round("S-1-05-32").as_deref(), Ok("S-1-5-32"));
        assert_eq!(round("S-1-5-032").as_deref(), Ok("S-1-5-32"));
        let fifteen = "S-1-5-1-2-3-4-5-6-7-8-9-10-11-12-13-14-15";
        assert_eq!(round(fifteen).as_deref(), Ok(fifteen));
        assert_eq!(parse(&w(fifteen), None).unwrap().1, 68);
    }

    #[test]
    fn the_strings_windows_refused() {
        for s in ["DA", "S-1-5", "S-1-5-", "S-1", "", "S-1-281474976710656-1", "S-1-5-32-545 ", " S-1-5-32-545"] {
            assert_eq!(parse(&w(s), None), Err(ERROR_INVALID_SID), "{s:?}");
        }
        assert_eq!(parse(&w("S-1-5-99x"), None), Err(ERROR_INVALID_SID));
        assert_eq!(parse(&w("LA"), None), Err(ERROR_INVALID_SID), "no domain known");
        // `limit sid-strings`: 16 sub-authorities.
        assert_eq!(parse(&w("S-1-5-1-2-3-4-5-6-7-8-9-10-11-12-13-14-15-16"), None), Err(ERROR_INVALID_SID));
    }

    #[test]
    fn a_revision_other_than_1_parses_and_does_not_format() {
        let (b, n) = parse(&w("S-2-5-32"), None).unwrap();
        assert_eq!((b[0], n), (2, 12));
        assert_eq!(text(&b[..n]), Err(ERROR_INVALID_SID));
        assert_eq!(text(&[1, 2, 0, 0, 0, 0, 0, 5, 32, 0, 0, 0]), Err(ERROR_INVALID_SID), "shorter than its count");
        assert_eq!(
            text(&sid::encode([0x12, 0x34, 0x56, 0x78, 0x9A, 0xBC], &[7]).0[..12]).as_deref(),
            Ok("S-1-0x123456789ABC-7")
        );
    }
}
