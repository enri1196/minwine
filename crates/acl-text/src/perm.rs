//! icacls's permission notation (D951): `Sid:perm` specs read, and masks
//! written, as native run 50122810967 showed them.
//!
//! Read: inheritance flags `(OI)(CI)(IO)(NP)` first (any order and case,
//! repeats allowed; `(I)` and unknown ones refused), then either a sequence
//! of simple rights (`F M RX R W D`, case ignored, longest first: `RD` is
//! `R` and `D`) or a parenthesised, comma-separated list of specific rights
//! and simple ones, without spaces. `N` is refused here: `/deny` takes it
//! as full access (inferred). Specific rights add no `SYNCHRONIZE`;
//! generic ones are mapped to the file rights (`GR` is `FR`).
//!
//! Written: generic bits mapped, `ACCESS_SYSTEM_SECURITY`,
//! `MAXIMUM_ALLOWED` and the bits 0x200 to 0x800 dropped; `F` for the
//! whole mask; else each simple right the mask holds that adds a bit the
//! ones before did not cover, then the specific rights for the bits left.

/// A permission the notation does not take.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bad;

/// `OBJECT_INHERIT_ACE` and the other ACE flags.
pub const OI: u8 = 0x01;
pub const CI: u8 = 0x02;
pub const NP: u8 = 0x04;
pub const IO: u8 = 0x08;
pub const ID: u8 = 0x10;

pub const SYNCHRONIZE: u32 = 0x0010_0000;
pub const FULL: u32 = 0x001F_01FF;

/// The simple rights, in the order they are tried.
pub const SIMPLE: [(&str, u32); 6] =
    [("F", FULL), ("M", 0x0013_01BF), ("RX", 0x0012_00A9), ("R", 0x0012_0089), ("W", 0x0010_0116), ("D", 0x0011_0000)];

/// The specific rights, in the order they are written.
const SPECIFIC_OUT: [(&str, u32); 14] = [
    ("DE", 0x1_0000),
    ("Rc", 0x2_0000),
    ("WDAC", 0x4_0000),
    ("WO", 0x8_0000),
    ("S", SYNCHRONIZE),
    ("RD", 0x1),
    ("WD", 0x2),
    ("AD", 0x4),
    ("REA", 0x8),
    ("WEA", 0x10),
    ("X", 0x20),
    ("DC", 0x40),
    ("RA", 0x80),
    ("WA", 0x100),
];

/// The specific rights a list takes (the generic ones mapped).
const SPECIFIC_IN: [(&str, u32); 20] = [
    ("DE", 0x1_0000),
    ("RC", 0x2_0000),
    ("WDAC", 0x4_0000),
    ("WO", 0x8_0000),
    ("S", SYNCHRONIZE),
    ("AS", 0x100_0000),
    ("MA", 0x200_0000),
    ("GR", 0x0012_0089),
    ("GW", 0x0012_0116),
    ("GE", 0x0012_00A0),
    ("GA", FULL),
    ("RD", 0x1),
    ("WD", 0x2),
    ("AD", 0x4),
    ("REA", 0x8),
    ("WEA", 0x10),
    ("X", 0x20),
    ("DC", 0x40),
    ("RA", 0x80),
    ("WA", 0x100),
];

/// `GENERIC_READ` and the others, and the file rights they stand for.
const GENERIC: [(u32, u32); 4] =
    [(0x8000_0000, 0x0012_0089), (0x4000_0000, 0x0012_0116), (0x2000_0000, 0x0012_00A0), (0x1000_0000, FULL)];

/// The bits a written mask leaves out.
const DROPPED: u32 = 0x0100_0000 | 0x0200_0000 | 0x200 | 0x400 | 0x800;

fn upper(u: u16) -> u16 {
    if (u16::from(b'a')..=u16::from(b'z')).contains(&u) { u - 32 } else { u }
}

/// `text` (ASCII) equals `units`, case ignored.
pub fn eq_ignore_case(units: &[u16], text: &str) -> bool {
    units.len() == text.len() && units.iter().zip(text.bytes()).all(|(&u, b)| upper(u) == upper(u16::from(b)))
}

/// The inheritance flags at the start of `s` and what follows them.
/// `Err` for an unknown or `(I)` flag. A `(` that does not start a flag is
/// left in place (a specific-rights list).
pub fn flags(mut s: &[u16]) -> Result<(u8, &[u16]), Bad> {
    let mut f = 0;
    while s.first() == Some(&u16::from(b'(')) {
        let Some(end) = s.iter().position(|&u| u == u16::from(b')')) else { break };
        let inner = &s[1..end];
        let bit = [("OI", OI), ("CI", CI), ("IO", IO), ("NP", NP)]
            .iter()
            .find(|(n, _)| eq_ignore_case(inner, n))
            .map(|&(_, b)| b);
        match bit {
            Some(b) => {
                f |= b;
                s = &s[end + 1..];
            }
            // `(I)`, or a two-letter group that names no flag: refused
            // when what follows is more flags or a right (`(XX)R`).
            None if inner.len() <= 2 && !is_list(inner) => return Err(Bad),
            None => break,
        }
    }
    Ok((f, s))
}

/// Is `inner` a rights list rather than a flag (`(R)`, `(DE)`, `(F,S)`)?
fn is_list(inner: &[u16]) -> bool {
    inner.split(|&u| u == u16::from(b',')).all(|item| right(item).is_some())
}

/// One item of a rights list: a specific right or a simple one.
fn right(item: &[u16]) -> Option<u32> {
    SPECIFIC_IN.iter().chain(SIMPLE.iter()).find(|(n, _)| eq_ignore_case(item, n)).map(|&(_, m)| m)
}

/// The mask of `s`: simple rights, or a list of rights in parentheses.
/// `Err` for anything else, an empty `s` included.
pub fn mask(s: &[u16]) -> Result<u32, Bad> {
    if s.is_empty() {
        return Err(Bad);
    }
    if s[0] == u16::from(b'(') {
        let inner = s.strip_suffix(&[u16::from(b')')]).ok_or(Bad)?.get(1..).ok_or(Bad)?;
        let mut m = 0;
        for item in inner.split(|&u| u == u16::from(b',')) {
            m |= right(item).ok_or(Bad)?;
        }
        return Ok(m);
    }
    let mut m = 0;
    let mut rest = s;
    while !rest.is_empty() {
        let (n, bits) = SIMPLE
            .iter()
            .filter(|(n, _)| rest.len() >= n.len() && eq_ignore_case(&rest[..n.len()], n))
            .max_by_key(|(n, _)| n.len())
            .ok_or(Bad)?;
        m |= bits;
        rest = &rest[n.len()..];
    }
    Ok(m)
}

/// A `Sid:perm` spec's parts: the trustee and the permission.
pub fn split_spec(spec: &[u16]) -> Option<(&[u16], &[u16])> {
    let at = spec.iter().rposition(|&u| u == u16::from(b':'))?;
    Some((&spec[..at], &spec[at + 1..]))
}

/// `perm`'s flags and mask; `deny` takes `N` (full access, inferred).
/// Flags without rights are a mask of 0, which adds no entry.
pub fn parse(perm: &[u16], deny: bool) -> Result<(u8, u32), Bad> {
    let (f, rest) = flags(perm)?;
    if deny && eq_ignore_case(rest, "N") {
        return Ok((f, FULL));
    }
    // Flags alone grant nothing, and are taken (`grant-combo-(OI)(CI)`).
    if rest.is_empty() && f != 0 {
        return Ok((f, 0));
    }
    Ok((f, mask(rest)?))
}

/// `mask` with its generic bits mapped to the file rights.
pub fn map_generic(mask: u32) -> u32 {
    GENERIC.iter().fold(mask & 0x0FFF_FFFF, |m, &(g, to)| if mask & g != 0 { m | to } else { m })
}

/// Write `mask`'s notation (without parentheses) through `out`; nothing
/// for an empty one.
pub fn format(mask: u32, out: &mut dyn FnMut(&str)) {
    let m = map_generic(mask) & !DROPPED;
    if m == FULL {
        out("F");
        return;
    }
    let mut covered = 0u32;
    let mut first = true;
    let mut put = |s: &str, out: &mut dyn FnMut(&str)| {
        if !first {
            out(",");
        }
        first = false;
        out(s);
    };
    for &(n, bits) in &SIMPLE[1..] {
        if m & bits == bits && bits & !covered != 0 {
            put(n, out);
            covered |= bits;
        }
    }
    for &(n, bit) in &SPECIFIC_OUT {
        if m & bit != 0 && covered & bit == 0 {
            put(n, out);
        }
    }
}
