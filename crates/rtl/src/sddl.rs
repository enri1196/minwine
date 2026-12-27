//! Security descriptor strings (SDDL) for
//! `ConvertStringSecurityDescriptorToSecurityDescriptorW` (M11, D793): the
//! string's owner, group, DACL and SACL, turned into a self-relative
//! `SECURITY_DESCRIPTOR` (`winnt.h` `SECURITY_DESCRIPTOR_RELATIVE`, `ACL`,
//! `ACE_HEADER` and the ACE bodies).
//!
//! The grammar is Learn's "Security Descriptor String Format" and "ACE
//! Strings": `O:` owner SID, `G:` group SID, `D:` and `S:` each with their
//! flags (`P`, `AI`, `AR`, or `NO_ACCESS_CONTROL` for a NULL ACL) then
//! `(type;flags;rights;object_guid;inherit_object_guid;sid)` ACEs. SIDs
//! are `S-1-…` strings or Learn's two-letter aliases that need no domain.
//!
//! Object ACEs (`OA`, `OD`, `OU`, `OL`) carry their object and inherited
//! object type GUIDs; an ACL holding one has `ACL_REVISION_DS` (4).
//! Conditional ACEs (`XA`, `XD`, `XU`, `ZA`) have their condition as a seventh
//! field ([`condition`], D1331). Resource-attribute ACEs are refused
//! ([`Error::InvalidDatatype`]); so are the aliases of a domain's SIDs (`DA`,
//! `DU`, `LA`, …), which need a domain minwine does not have, as on a machine
//! in no domain ([`Error::InvalidSid`]).
//!
//! Observed (native run 48656215886, D802): the order of the parts after
//! the header (SACL, DACL, owner, group); a space after `D:`; a lowercase
//! SID alias; an object ACE's layout and ACL revision; and the errors of
//! the malformed strings `m11_security_probe` gives (see [`Error`]). Native
//! run 51923981536 shows `XA` and `XD` entries read, written back and with a
//! malformed condition; `XU` and `ZA` are \[MS-DTYP\] 2.5.1.1's.
//! Inferred: spaces elsewhere between tokens (they are skipped wherever a
//! token starts or ends), and the errors of malformed strings the probe
//! does not give.

use nt_types::abi::{AccessAllowedAce, Acl as AclHeader, Plain, SecurityDescriptorRelative};

use crate::{condition, sid};

/// Why a string has no descriptor, as Windows told them apart (D802,
/// observed for the cases named).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// `ERROR_INVALID_PARAMETER` (87): an unknown part tag (`X:`), a part
    /// given twice, an ACE with too few fields; and what minwine does not
    /// take.
    Syntax,
    /// `ERROR_INVALID_ACL` (1336): an ACE without its `)`, an unknown
    /// right (observed); unknown ACE flags, a malformed GUID (inferred).
    InvalidAcl,
    /// `ERROR_INVALID_DATATYPE` (1804): an unknown ACE type.
    InvalidDatatype,
    /// `ERROR_INVALID_SID` (1337): a malformed SID string, an unknown alias,
    /// a domain's alias without a domain.
    InvalidSid,
}

impl Error {
    /// The Win32 error `ConvertStringSecurityDescriptorToSecurityDescriptorW`
    /// sets.
    pub const fn win32(self) -> u32 {
        match self {
            Error::Syntax => 87,
            Error::InvalidAcl => 1336,
            Error::InvalidDatatype => 1804,
            Error::InvalidSid => 1337,
        }
    }
}

/// `SECURITY_DESCRIPTOR_RELATIVE`'s size.
const HEADER: usize = 20;
/// `ACL`'s header size.
const ACL_HEADER: usize = 8;
/// `ACL_REVISION`, and `ACL_REVISION_DS` for an ACL with an object ACE.
const ACL_REVISION: u8 = 2;
const ACL_REVISION_DS: u8 = 4;
/// `ACE_OBJECT_TYPE_PRESENT`, `ACE_INHERITED_OBJECT_TYPE_PRESENT`.
const ACE_OBJECT_TYPE_PRESENT: u32 = 1;
const ACE_INHERITED_OBJECT_TYPE_PRESENT: u32 = 2;
/// `SECURITY_DESCRIPTOR_CONTROL` bits.
const SE_DACL_PRESENT: u16 = 0x0004;
const SE_SACL_PRESENT: u16 = 0x0010;
const SE_DACL_AUTO_INHERIT_REQ: u16 = 0x0100;
const SE_SACL_AUTO_INHERIT_REQ: u16 = 0x0200;
const SE_DACL_AUTO_INHERITED: u16 = 0x0400;
const SE_SACL_AUTO_INHERITED: u16 = 0x0800;
const SE_DACL_PROTECTED: u16 = 0x1000;
const SE_SACL_PROTECTED: u16 = 0x2000;
const SE_SELF_RELATIVE: u16 = 0x8000;

/// ACE types by SDDL name (`winnt.h` `*_ACE_TYPE`).
const ACE_TYPES: [(&str, u8); 13] = [
    ("A", 0x00),  // ACCESS_ALLOWED
    ("D", 0x01),  // ACCESS_DENIED
    ("AU", 0x02), // SYSTEM_AUDIT
    ("AL", 0x03), // SYSTEM_ALARM
    ("OA", 0x05), // ACCESS_ALLOWED_OBJECT
    ("OD", 0x06), // ACCESS_DENIED_OBJECT
    ("OU", 0x07), // SYSTEM_AUDIT_OBJECT
    ("OL", 0x08), // SYSTEM_ALARM_OBJECT
    ("XA", 0x09), // ACCESS_ALLOWED_CALLBACK
    ("XD", 0x0A), // ACCESS_DENIED_CALLBACK
    ("ZA", 0x0B), // ACCESS_ALLOWED_CALLBACK_OBJECT
    ("XU", 0x0D), // SYSTEM_AUDIT_CALLBACK
    ("ML", 0x11), // SYSTEM_MANDATORY_LABEL
];

/// Is an ACE type one of the object ACEs (with a flags word and GUIDs)?
const fn is_object_ace(ty: u8) -> bool {
    matches!(ty, 0x05..=0x08 | 0x0B)
}

/// Is an ACE type one of those with a condition after the SID?
const fn is_conditional(ty: u8) -> bool {
    matches!(ty, 0x09..=0x0B | 0x0D)
}

/// ACE flags by SDDL name.
const ACE_FLAGS: [(&str, u8); 7] = [
    ("OI", 0x01), // OBJECT_INHERIT_ACE
    ("CI", 0x02), // CONTAINER_INHERIT_ACE
    ("NP", 0x04), // NO_PROPAGATE_INHERIT_ACE
    ("IO", 0x08), // INHERIT_ONLY_ACE
    ("ID", 0x10), // INHERITED_ACE
    ("SA", 0x40), // SUCCESSFUL_ACCESS_ACE_FLAG
    ("FA", 0x80), // FAILED_ACCESS_ACE_FLAG
];

/// Access rights by SDDL name (Learn, "ACE Strings").
const RIGHTS: [(&str, u32); 28] = [
    ("GA", 0x1000_0000),
    ("GR", 0x8000_0000),
    ("GW", 0x4000_0000),
    ("GX", 0x2000_0000),
    ("RC", 0x0002_0000),
    ("SD", 0x0001_0000),
    ("WD", 0x0004_0000),
    ("WO", 0x0008_0000),
    ("RP", 0x0000_0010),
    ("WP", 0x0000_0020),
    ("CC", 0x0000_0001),
    ("DC", 0x0000_0002),
    ("LC", 0x0000_0004),
    ("SW", 0x0000_0008),
    ("LO", 0x0000_0080),
    ("DT", 0x0000_0040),
    ("CR", 0x0000_0100),
    ("FA", 0x001F_01FF),
    ("FR", 0x0012_0089),
    ("FW", 0x0012_0116),
    ("FX", 0x0012_00A0),
    ("KA", 0x000F_003F),
    ("KR", 0x0002_0019),
    ("KW", 0x0002_0006),
    ("KX", 0x0002_0019),
    ("NR", 0x0000_0002), // SYSTEM_MANDATORY_LABEL_NO_READ_UP
    ("NW", 0x0000_0001), // SYSTEM_MANDATORY_LABEL_NO_WRITE_UP
    ("NX", 0x0000_0004), // SYSTEM_MANDATORY_LABEL_NO_EXECUTE_UP
];

/// SID aliases that need no domain (Learn, "SID Strings"), as
/// `(alias, authority, sub-authorities)`. The SD-to-string direction
/// ([`format`]) writes each of these SIDs as its alias: native run
/// 50122810967 showed every one but `WR` so (D951); `ER` to `SS` were added
/// then, from its `sddl` lines.
const ALIASES: [(&str, u8, &[u32]); 49] = [
    ("WD", 1, &[0]),
    ("CO", 3, &[0]),
    ("CG", 3, &[1]),
    ("OW", 3, &[4]),
    ("NU", 5, &[2]),
    ("IU", 5, &[4]),
    ("SU", 5, &[6]),
    ("AN", 5, &[7]),
    ("ED", 5, &[9]),
    ("PS", 5, &[10]),
    ("AU", 5, &[11]),
    ("RC", 5, &[12]),
    ("SY", 5, &[18]),
    ("LS", 5, &[19]),
    ("NS", 5, &[20]),
    ("WR", 5, &[33]),
    ("BA", 5, &[32, 544]),
    ("BU", 5, &[32, 545]),
    ("BG", 5, &[32, 546]),
    ("PU", 5, &[32, 547]),
    ("AO", 5, &[32, 548]),
    ("SO", 5, &[32, 549]),
    ("PO", 5, &[32, 550]),
    ("BO", 5, &[32, 551]),
    ("RE", 5, &[32, 552]),
    ("RU", 5, &[32, 554]),
    ("RD", 5, &[32, 555]),
    ("NO", 5, &[32, 556]),
    ("MU", 5, &[32, 558]),
    ("LU", 5, &[32, 559]),
    ("IS", 5, &[32, 568]),
    ("CY", 5, &[32, 569]),
    ("ER", 5, &[32, 573]),
    ("CD", 5, &[32, 574]),
    ("RA", 5, &[32, 575]),
    ("ES", 5, &[32, 576]),
    ("MS", 5, &[32, 577]),
    ("HA", 5, &[32, 578]),
    ("AA", 5, &[32, 579]),
    ("RM", 5, &[32, 580]),
    ("UD", 5, &[84, 0, 0, 0, 0, 0]),
    ("AC", 15, &[2, 1]),
    ("LW", 16, &[4096]),
    ("ME", 16, &[8192]),
    ("MP", 16, &[8448]),
    ("HI", 16, &[12288]),
    ("SI", 16, &[16384]),
    ("AS", 18, &[1]),
    ("SS", 18, &[2]),
];

/// Aliases of a domain's SIDs: known, but not mapped without a domain.
const DOMAIN_ALIASES: [&str; 12] = ["DA", "DG", "DU", "DC", "DD", "CA", "SA", "EA", "PA", "RS", "LA", "LG"];

/// A run of UTF-16 units of the string: `[start, end)` of `src`.
#[derive(Clone, Copy)]
struct Span {
    start: usize,
    end: usize,
}

struct Src<'a> {
    at: &'a dyn Fn(usize) -> u16,
}

impl Src<'_> {
    fn unit(&self, i: usize) -> u16 {
        (self.at)(i)
    }

    fn is(&self, s: Span, text: &str) -> bool {
        s.end - s.start == text.len() && text.bytes().enumerate().all(|(i, b)| self.unit(s.start + i) == u16::from(b))
    }

    /// `is`, ASCII letters in either case (a SID alias, D802).
    fn is_ignore_case(&self, s: Span, text: &str) -> bool {
        s.end - s.start == text.len()
            && text.bytes().enumerate().all(|(i, b)| {
                let u = self.unit(s.start + i);
                u == u16::from(b) || u == u16::from(b.to_ascii_lowercase())
            })
    }

    fn is_space(&self, i: usize) -> bool {
        matches!(self.unit(i), 0x20 | 0x09 | 0x0A | 0x0D)
    }

    /// `s` without the spaces at its ends.
    fn trim(&self, mut s: Span) -> Span {
        while s.start < s.end && self.is_space(s.start) {
            s.start += 1;
        }
        while s.start < s.end && self.is_space(s.end - 1) {
            s.end -= 1;
        }
        s
    }

    /// The first `c` in `s`, or `s.end`.
    fn find(&self, s: Span, c: u8) -> usize {
        (s.start..s.end).find(|&i| self.unit(i) == u16::from(c)).unwrap_or(s.end)
    }

    /// `s` split at the first `N` of its `c`, and what is after them; without
    /// so many the last field ends `s`.
    fn fields<const N: usize>(&self, s: Span, c: u8) -> Option<([Span; N], Option<Span>)> {
        let mut out = [Span { start: s.end, end: s.end }; N];
        let mut at = s.start;
        for (n, f) in out.iter_mut().enumerate() {
            let end = self.find(Span { start: at, end: s.end }, c);
            *f = self.trim(Span { start: at, end });
            if end == s.end {
                return (n == N - 1).then_some((out, None));
            }
            at = end + 1;
        }
        Some((out, Some(self.trim(Span { start: at, end: s.end }))))
    }

    /// One past the `)` that closes the `(` at `s.start`, for the strings of a
    /// condition do not count.
    fn closed(&self, s: Span) -> Option<usize> {
        let (mut depth, mut text) = (0u32, false);
        for i in s.start..s.end {
            match self.unit(i) {
                0x22 => text = !text,
                0x28 if !text => depth += 1,
                0x29 if !text => depth -= 1,
                _ => {}
            }
            if depth == 0 {
                return Some(i + 1);
            }
        }
        None
    }

    fn number(&self, s: Span) -> Option<u64> {
        let (digits, radix) = if s.end - s.start > 2
            && self.unit(s.start) == u16::from(b'0')
            && matches!(self.unit(s.start + 1), 0x78 | 0x58)
        {
            (Span { start: s.start + 2, end: s.end }, 16)
        } else {
            (s, 10)
        };
        if digits.start == digits.end {
            return None;
        }
        (digits.start..digits.end).try_fold(0u64, |v, i| {
            let d = char::from_u32(u32::from(self.unit(i)))?.to_digit(radix)?;
            v.checked_mul(u64::from(radix))?.checked_add(u64::from(d))
        })
    }

    /// Two-letter tokens of `s`, each looked up in `table` and or-ed.
    fn tokens<T: Copy + core::ops::BitOr<Output = T> + Default>(&self, s: Span, table: &[(&str, T)]) -> Option<T> {
        if !(s.end - s.start).is_multiple_of(2) {
            return None;
        }
        (s.start..s.end).step_by(2).try_fold(T::default(), |v, i| {
            let t = Span { start: i, end: i + 2 };
            table.iter().find(|(name, _)| self.is(t, name)).map(|&(_, bit)| v | bit)
        })
    }
}

/// A SID's bytes and length.
type Sid = ([u8; sid::length(sid::MAX_SUB_AUTHORITIES)], usize);

fn parse_sid(src: &Src, s: Span) -> Result<Sid, Error> {
    let s = src.trim(s);
    if let Some(&(_, authority, subs)) = ALIASES.iter().find(|(name, ..)| src.is_ignore_case(s, name)) {
        return Ok(sid::encode([0, 0, 0, 0, 0, authority], subs));
    }
    if DOMAIN_ALIASES.iter().any(|name| src.is_ignore_case(s, name)) {
        return Err(Error::InvalidSid);
    }
    // S-1-<authority>-<sub>…
    let mut parts = [Span { start: 0, end: 0 }; 2 + sid::MAX_SUB_AUTHORITIES as usize + 1];
    let mut n = 0;
    let mut at = s.start;
    loop {
        let end = src.find(Span { start: at, end: s.end }, b'-');
        *parts.get_mut(n).ok_or(Error::InvalidSid)? = Span { start: at, end };
        n += 1;
        if end == s.end {
            break;
        }
        at = end + 1;
    }
    let prefix = src.is(parts[0], "S") || src.is(parts[0], "s");
    if n < 3 || !prefix || src.number(parts[1]) != Some(1) {
        return Err(Error::InvalidSid);
    }
    let authority = src.number(parts[2]).filter(|&a| a < 1 << 48).ok_or(Error::InvalidSid)?;
    let mut subs = [0u32; sid::MAX_SUB_AUTHORITIES as usize];
    for (d, p) in subs.iter_mut().zip(&parts[3..n]) {
        *d = src.number(*p).and_then(|v| u32::try_from(v).ok()).ok_or(Error::InvalidSid)?;
    }
    let bytes = authority.to_be_bytes();
    Ok(sid::encode([bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7]], &subs[..n - 3]))
}

/// The bytes go to `put(offset, bytes)`; the writer keeps the offset.
struct Out<'a> {
    put: &'a mut dyn FnMut(usize, &[u8]),
    at: usize,
}

impl Out<'_> {
    fn bytes(&mut self, b: &[u8]) {
        (self.put)(self.at, b);
        self.at += b.len();
    }
}

/// One ACL part: its flags (control bits) and whether it is NULL.
struct AclPart {
    span: Span,
    control: u16,
    null: bool,
}

/// `D:` or `S:`'s body: flags up to the first `(`, then ACEs.
fn acl_part(src: &Src, s: Span, sacl: bool) -> Result<AclPart, Error> {
    let s = src.trim(s);
    let aces = src.find(s, b'(');
    let mut flags = src.trim(Span { start: s.start, end: aces });
    let mut control = 0;
    let mut null = false;
    let (p, ai, ar) = if sacl {
        (SE_SACL_PROTECTED, SE_SACL_AUTO_INHERITED, SE_SACL_AUTO_INHERIT_REQ)
    } else {
        (SE_DACL_PROTECTED, SE_DACL_AUTO_INHERITED, SE_DACL_AUTO_INHERIT_REQ)
    };
    while flags.start < flags.end {
        let take = |n: usize| Span { start: flags.start, end: (flags.start + n).min(flags.end) };
        if src.is(take(17), "NO_ACCESS_CONTROL") {
            null = true;
            flags.start += 17;
        } else if src.is(take(2), "AI") {
            control |= ai;
            flags.start += 2;
        } else if src.is(take(2), "AR") {
            control |= ar;
            flags.start += 2;
        } else if src.is(take(1), "P") {
            control |= p;
            flags.start += 1;
        } else {
            return Err(Error::Syntax);
        }
    }
    let span = Span { start: aces, end: s.end };
    if null && span.start != span.end {
        return Err(Error::Syntax);
    }
    Ok(AclPart { span, control, null })
}

/// The ACL of `(…)(…)` ACEs at `out`, or only its size when `out` writes
/// nowhere. Returns the ACL's size.
fn acl(src: &Src, s: Span, out: &mut Out) -> Result<usize, Error> {
    let start = out.at;
    out.at += ACL_HEADER;
    let mut count: u16 = 0;
    let mut revision = ACL_REVISION;
    let mut at = s.start;
    while at < s.end {
        if src.is_space(at) {
            at += 1;
            continue;
        }
        if src.unit(at) != u16::from(b'(') {
            return Err(Error::InvalidAcl);
        }
        let close = src.closed(Span { start: at, end: s.end }).ok_or(Error::InvalidAcl)? - 1;
        let ([ty, flags, rights, object, inherit, sid_s], rest) =
            src.fields::<6>(Span { start: at + 1, end: close }, b';').ok_or(Error::Syntax)?;
        let ty = ACE_TYPES.iter().find(|(n, _)| src.is(ty, n)).ok_or(Error::InvalidDatatype)?.1;
        if rest.is_some() && !is_conditional(ty) {
            return Err(Error::Syntax);
        }
        let object_ace = is_object_ace(ty);
        if !object_ace && (object.start != object.end || inherit.start != inherit.end) {
            return Err(Error::InvalidAcl);
        }
        let flags = src.tokens(flags, &ACE_FLAGS).ok_or(Error::InvalidAcl)?;
        let mask = match src.tokens(rights, &RIGHTS) {
            Some(m) => m,
            None => src.number(rights).and_then(|v| u32::try_from(v).ok()).ok_or(Error::InvalidAcl)?,
        };
        let guids = [object, inherit].map(|g| (g.start != g.end).then(|| parse_guid(src, g)).transpose());
        let [object, inherit] = [guids[0]?, guids[1]?];
        let (sid, len) = parse_sid(src, sid_s)?;
        let body =
            if object_ace { 4 + 16 * (usize::from(object.is_some()) + usize::from(inherit.is_some())) } else { 0 };
        // A conditional type without a condition is refused (inferred).
        let when = if is_conditional(ty) { Some(rest.ok_or(Error::InvalidAcl)?) } else { None };
        let mut tail = 0;
        if let Some(w) = when {
            tail = condition::parse_at(src.at, w.start..w.end, &mut |_, _| {})?.next_multiple_of(4);
        }
        let size = u16::try_from(8 + body + len + tail).map_err(|_| Error::InvalidAcl)?;
        out.bytes(&[ty, flags]);
        out.bytes(&size.to_le_bytes());
        out.bytes(&mask.to_le_bytes());
        if object_ace {
            if ty <= 0x08 {
                revision = ACL_REVISION_DS;
            }
            let present = if object.is_some() { ACE_OBJECT_TYPE_PRESENT } else { 0 }
                | if inherit.is_some() { ACE_INHERITED_OBJECT_TYPE_PRESENT } else { 0 };
            out.bytes(&present.to_le_bytes());
            for g in [object, inherit].into_iter().flatten() {
                out.bytes(&g);
            }
        }
        out.bytes(&sid[..len]);
        if let Some(w) = when {
            let start = out.at;
            let n = condition::parse_at(src.at, w.start..w.end, &mut |o, b| (out.put)(start + o, b))?;
            out.at += n;
            out.bytes(&[0; 3][..tail - n]);
        }
        count = count.checked_add(1).ok_or(Error::InvalidAcl)?;
        at = close + 1;
    }
    let size = u16::try_from(out.at - start).map_err(|_| Error::InvalidAcl)?;
    let end = out.at;
    out.at = start;
    out.bytes(&[revision, 0]);
    out.bytes(&size.to_le_bytes());
    out.bytes(&count.to_le_bytes());
    out.bytes(&[0, 0]);
    out.at = end;
    Ok(usize::from(size))
}

/// A GUID string `xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx` as a `GUID`'s
/// bytes (the first three fields little-endian).
fn parse_guid(src: &Src, s: Span) -> Result<[u8; 16], Error> {
    let s = src.trim(s);
    if s.end - s.start != 36 {
        return Err(Error::InvalidAcl);
    }
    let mut hex = [0u8; 32];
    let mut n = 0;
    for i in 0..36 {
        let u = src.unit(s.start + i);
        if matches!(i, 8 | 13 | 18 | 23) {
            if u != u16::from(b'-') {
                return Err(Error::InvalidAcl);
            }
            continue;
        }
        hex[n] = char::from_u32(u32::from(u)).and_then(|c| c.to_digit(16)).ok_or(Error::InvalidAcl)? as u8;
        n += 1;
    }
    let byte = |k: usize| hex[2 * k] << 4 | hex[2 * k + 1];
    let mut g = [0u8; 16];
    // Data1 (bytes 0-3), Data2 (4-5), Data3 (6-7) little-endian; Data4 as written.
    for (o, k) in [3, 2, 1, 0, 5, 4, 7, 6].into_iter().enumerate() {
        g[o] = byte(k);
    }
    for (k, b) in g.iter_mut().enumerate().skip(8) {
        *b = byte(k);
    }
    Ok(g)
}

/// The self-relative security descriptor of the `len` units `at(0)` to
/// `at(len - 1)`, written through `put(offset, bytes)`. Returns its size.
/// With a `put` that keeps nothing, it measures the descriptor.
pub fn convert(at: &dyn Fn(usize) -> u16, len: usize, put: &mut dyn FnMut(usize, &[u8])) -> Result<usize, Error> {
    let src = Src { at };
    // The parts: a tag letter and ':' outside parentheses starts one.
    let mut parts: [Option<Span>; 4] = [None; 4]; // O, G, D, S
    let mut current: Option<usize> = None;
    let mut depth = 0u32;
    // In a string of a condition.
    let mut text = false;
    let mut i = 0;
    while i < len {
        let c = src.unit(i);
        match c {
            0x22 if depth != 0 => text = !text,
            _ if text => {}
            0x28 => depth += 1,
            0x29 => depth = depth.checked_sub(1).ok_or(Error::InvalidAcl)?,
            _ => {}
        }
        let tag = b"OGDS".iter().position(|&t| u16::from(t) == c);
        if let Some(t) = tag
            && depth == 0
            && i + 1 < len
            && src.unit(i + 1) == u16::from(b':')
        {
            if parts[t].is_some() {
                return Err(Error::Syntax);
            }
            if let Some(p) = current {
                parts[p].as_mut().ok_or(Error::Syntax)?.end = i;
            }
            parts[t] = Some(Span { start: i + 2, end: len });
            current = Some(t);
            i += 2;
            continue;
        }
        if current.is_none() && !src.is_space(i) {
            return Err(Error::Syntax);
        }
        i += 1;
    }
    if depth != 0 || text {
        return Err(Error::InvalidAcl);
    }
    let owner = parts[0].map(|s| parse_sid(&src, s)).transpose()?;
    let group = parts[1].map(|s| parse_sid(&src, s)).transpose()?;
    let dacl = parts[2].map(|s| acl_part(&src, s, false)).transpose()?;
    let sacl = parts[3].map(|s| acl_part(&src, s, true)).transpose()?;

    let mut out = Out { put, at: HEADER };
    let mut control = SE_SELF_RELATIVE;
    let mut offsets = [0u32; 4]; // owner, group, sacl, dacl
    for (part, present, slot) in [(&sacl, SE_SACL_PRESENT, 2), (&dacl, SE_DACL_PRESENT, 3)] {
        if let Some(p) = part {
            control |= present | p.control;
            if !p.null {
                offsets[slot] = out.at as u32;
                acl(&src, p.span, &mut out)?;
            }
        }
    }
    for (s, slot) in [(&owner, 0), (&group, 1)] {
        if let Some((bytes, n)) = s {
            offsets[slot] = out.at as u32;
            out.bytes(&bytes[..*n]);
        }
    }
    let size = out.at;
    out.at = 0;
    out.bytes(&[1, 0]);
    out.bytes(&control.to_le_bytes());
    for o in offsets {
        out.bytes(&o.to_le_bytes());
    }
    Ok(size)
}

/// The SID of a two-letter alias that needs no domain (either case), for
/// `ConvertStringSidToSidW` (D951).
pub fn alias(units: &[u16]) -> Option<Sid> {
    let src = Src { at: &|i| units[i] };
    let s = Span { start: 0, end: units.len() };
    ALIASES
        .iter()
        .find(|(name, ..)| src.is_ignore_case(s, name))
        .map(|&(_, authority, subs)| sid::encode([0, 0, 0, 0, 0, authority], subs))
}

// ---------------------------------------------------------------------------
// Descriptor to string: `ConvertSecurityDescriptorToStringSecurityDescriptorW`
// (M11, D951).

/// `SECURITY_INFORMATION` bits the string direction reads.
pub const OWNER: u32 = 0x1;
pub const GROUP: u32 = 0x2;
pub const DACL: u32 = 0x4;
pub const SACL: u32 = 0x8;
pub const LABEL: u32 = 0x10;

/// `SYSTEM_MANDATORY_LABEL_ACE_TYPE`.
const ML: u8 = 0x11;

/// The rights written as one token when the mask is exactly theirs, in the
/// order they are tried (run 50122810967: `0x20019` is `KR`, not `KX`).
const WHOLE_RIGHTS: [(&str, u32); 7] = [
    ("FA", 0x001F_01FF),
    ("FR", 0x0012_0089),
    ("FW", 0x0012_0116),
    ("FX", 0x0012_00A0),
    ("KA", 0x000F_003F),
    ("KR", 0x0002_0019),
    ("KW", 0x0002_0006),
];

/// The one-bit rights, written in this (ascending bit) order when a mask
/// is made of them alone.
const BIT_RIGHTS: [(&str, u32); 17] = [
    ("CC", 0x1),
    ("DC", 0x2),
    ("LC", 0x4),
    ("SW", 0x8),
    ("RP", 0x10),
    ("WP", 0x20),
    ("DT", 0x40),
    ("LO", 0x80),
    ("CR", 0x100),
    ("SD", 0x1_0000),
    ("RC", 0x2_0000),
    ("WD", 0x4_0000),
    ("WO", 0x8_0000),
    ("GA", 0x1000_0000),
    ("GX", 0x2000_0000),
    ("GW", 0x4000_0000),
    ("GR", 0x8000_0000),
];

/// A label ACE's policy bits.
const LABEL_RIGHTS: [(&str, u32); 3] = [("NW", 0x1), ("NR", 0x2), ("NX", 0x4)];

/// The ACE flags in the order they are written (`OICINPIOID`).
const FLAGS_OUT: [(&str, u8); 7] =
    [("OI", 0x01), ("CI", 0x02), ("NP", 0x04), ("IO", 0x08), ("ID", 0x10), ("SA", 0x40), ("FA", 0x80)];

/// Writes a string a unit at a time and counts what
/// `ConvertSecurityDescriptorToStringSecurityDescriptorW` reports as its
/// length.
struct Text<'a> {
    out: &'a mut dyn FnMut(u16),
    units: usize,
    /// The units Windows counts beyond the string (see [`format`]).
    extra: usize,
}

impl Text<'_> {
    fn str(&mut self, s: &str) {
        for b in s.bytes() {
            (self.out)(u16::from(b));
            self.units += 1;
        }
    }
}

/// A part of a self-relative descriptor, by its offset field.
fn sd_part(sd: &[u8], field: usize) -> Option<&[u8]> {
    let o = u32::from_le_bytes(sd.get(field..field + 4)?.try_into().ok()?) as usize;
    (o != 0).then(|| sd.get(o..)).flatten()
}

/// SID `s` as the string direction writes it, its alias where it has one
/// without a domain's help: for the SIDs of a condition (D1281).
pub(crate) fn put_sid(s: &[u8], out: &mut dyn FnMut(u16)) -> Result<(), Error> {
    write_sid(&mut Text { out, units: 0, extra: 0 }, s, None)
}

fn write_sid(t: &mut Text, s: &[u8], domain: Option<&[u8]>) -> Result<(), Error> {
    let header: &[u8; 8] = s.first_chunk().ok_or(Error::InvalidSid)?;
    let n = sid::length(header[1]).min(s.len());
    let s = &s[..n];
    for &(name, authority, subs) in &ALIASES {
        let (b, len) = sid::encode([0, 0, 0, 0, 0, authority], subs);
        if b[..len] == *s {
            t.str(name);
            return Ok(());
        }
    }
    if let Some(d) = domain {
        for (name, rid) in [("LA", 500), ("LG", 501)] {
            if crate::sidstr::with_rid(d, rid).is_some_and(|(b, len)| b[..len] == *s) {
                t.str(name);
                return Ok(());
            }
        }
    }
    let mut out = |u: u16| {
        (t.out)(u);
        t.units += 1;
    };
    crate::sidstr::format(s, &mut out).map_err(|_| Error::InvalidSid)
}

fn write_rights(t: &mut Text, ty: u8, mask: u32) {
    if mask == 0 {
        return;
    }
    let table: &[(&str, u32)] = if ty == ML { &LABEL_RIGHTS } else { &BIT_RIGHTS };
    if ty != ML
        && let Some((name, _)) = WHOLE_RIGHTS.iter().find(|(_, m)| *m == mask)
    {
        t.str(name);
        return;
    }
    let known = table.iter().fold(0, |a, (_, m)| a | m);
    if mask & !known == 0 {
        for (name, m) in table {
            if mask & m != 0 {
                t.str(name);
            }
        }
        return;
    }
    // `0x` and lower-case hex; Windows counts it as ten units.
    let mut buf = [0u8; 10];
    let mut at = buf.len();
    let mut v = mask;
    loop {
        at -= 1;
        buf[at] = b"0123456789abcdef"[(v & 0xF) as usize];
        v >>= 4;
        if v == 0 {
            break;
        }
    }
    t.str("0x");
    t.str(core::str::from_utf8(&buf[at..]).unwrap_or(""));
    t.extra += 10 - (2 + buf.len() - at);
}

fn write_guid(t: &mut Text, g: &[u8]) {
    let hex = |t: &mut Text, b: u8| {
        let d = b"0123456789abcdef";
        let pair = [d[usize::from(b >> 4)], d[usize::from(b & 0xF)]];
        t.str(core::str::from_utf8(&pair).unwrap_or(""));
    };
    for &i in &[3, 2, 1, 0] {
        hex(t, g[i]);
    }
    t.str("-");
    for &i in &[5, 4] {
        hex(t, g[i]);
    }
    t.str("-");
    for &i in &[7, 6] {
        hex(t, g[i]);
    }
    t.str("-");
    for &b in &g[8..10] {
        hex(t, b);
    }
    t.str("-");
    for &b in &g[10..16] {
        hex(t, b);
    }
}

/// One ACL part (`D:` or `S:`): its control flags, then its ACEs, or
/// `NO_ACCESS_CONTROL` for a NULL ACL. `labels_only` keeps the label ACEs
/// of a SACL (`LABEL_SECURITY_INFORMATION` without `SACL_…`).
fn write_acl(
    t: &mut Text,
    tag: &str,
    flags: [bool; 3],
    acl: Option<&[u8]>,
    labels_only: bool,
    domain: Option<&[u8]>,
    words: &mut dyn condition::Scratch,
) -> Result<(), Error> {
    t.str(tag);
    for (on, name) in flags.into_iter().zip(["P", "AR", "AI"]) {
        if on {
            t.str(name);
        }
    }
    let Some(acl) = acl else {
        t.str("NO_ACCESS_CONTROL");
        t.extra += 1;
        return Ok(());
    };
    let head = AclHeader::read_from(acl).ok_or(Error::InvalidAcl)?;
    let size = usize::from(head.acl_size).min(acl.len());
    let mut at = ACL_HEADER;
    for _ in 0..head.ace_count {
        let ace = acl.get(at..size).ok_or(Error::InvalidAcl)?;
        let fixed = AccessAllowedAce::read_from(ace).ok_or(Error::InvalidAcl)?;
        let (ty, ace_flags) = (fixed.header.ace_type, fixed.header.ace_flags);
        let ace_size = usize::from(fixed.header.ace_size);
        let ace = ace.get(..ace_size).filter(|_| ace_size >= 12).ok_or(Error::InvalidAcl)?;
        at += ace_size;
        if labels_only && ty != ML {
            continue;
        }
        let name = ACE_TYPES.iter().find(|(_, v)| *v == ty).ok_or(Error::InvalidAcl)?.0;
        let mask = fixed.mask;
        t.str("(");
        t.str(name);
        t.str(";");
        for (f, bit) in FLAGS_OUT {
            if ace_flags & bit != 0 {
                t.str(f);
            }
        }
        t.str(";");
        write_rights(t, ty, mask);
        t.str(";");
        let mut sid_at = 8;
        if is_object_ace(ty) {
            let present = u32::from_le_bytes(ace.get(8..12).ok_or(Error::InvalidAcl)?.try_into().unwrap_or([0; 4]));
            sid_at = 12;
            for bit in [ACE_OBJECT_TYPE_PRESENT, ACE_INHERITED_OBJECT_TYPE_PRESENT] {
                if present & bit != 0 {
                    let g = ace.get(sid_at..sid_at + 16).ok_or(Error::InvalidAcl)?;
                    write_guid(t, g);
                    sid_at += 16;
                }
                t.str(";");
            }
        } else {
            t.str(";;");
        }
        let who = ace.get(sid_at..).ok_or(Error::InvalidAcl)?;
        write_sid(t, who, domain)?;
        if is_conditional(ty) {
            let when = &who[sid::first(who).ok_or(Error::InvalidSid)?.len()..];
            t.str(";");
            let mut out = |u: u16| {
                (t.out)(u);
                t.units += 1;
            };
            condition::format(when, words, &mut out).map_err(|_| Error::InvalidAcl)?;
        }
        t.str(")");
        t.extra += 1;
    }
    Ok(())
}

/// The string of self-relative descriptor `sd`'s parts `info`, a unit at a
/// time through `out`; returns the length Windows reports for it.
///
/// Observed (native run 50122810967, `sddl` lines, D951): the parts in the
/// order owner, group, DACL, SACL; a part the descriptor lacks is left
/// out, a NULL DACL is `D:NO_ACCESS_CONTROL`; the control flags `P`, `AR`,
/// `AI` in that order; ACE flags in the order `OI CI NP IO ID`; a mask
/// that is exactly `FA`, `FR`, `FW`, `FX`, `KA`, `KR` or `KW` as that
/// token, one made of one-bit rights only as their tokens in ascending bit
/// order, any other as `0x` and lower-case hex; a SID with an alias as the
/// alias (the machine's accounts 500 and 501 as `LA` and `LG`), any other
/// as its `S-1-…` string; a label ACE's policy as `NW`, `NR`, `NX`.
///
/// The reported length (the `StringSecurityDescriptorLen` out value) was
/// the string's length plus one per ACE written, plus one for a NULL ACL,
/// plus, for each mask written in hex, the units that take it to ten. That
/// rule is inferred from the lengths the run reported; with no ACE, the
/// length is the string's alone.
///
/// Inferred: object ACEs' GUIDs in lower case; `SACL_…` writes every ACE
/// of the SACL, `LABEL_…` alone only its label ACEs.
///
/// `words` has room for [`condition::WORDS`] numbers for each byte of `sd`, for
/// the conditions of its entries.
pub fn format(
    sd: &[u8],
    info: u32,
    domain: Option<&[u8]>,
    words: &mut dyn condition::Scratch,
    out: &mut dyn FnMut(u16),
) -> Result<usize, Error> {
    let head = SecurityDescriptorRelative::read_from(sd).ok_or(Error::Syntax)?;
    if head.revision != 1 {
        return Err(Error::Syntax);
    }
    let control = head.control;
    let mut t = Text { out, units: 0, extra: 0 };
    for (bit, field, tag) in [(OWNER, 4, "O:"), (GROUP, 8, "G:")] {
        if info & bit != 0
            && let Some(s) = sd_part(sd, field)
        {
            t.str(tag);
            write_sid(&mut t, s, domain)?;
        }
    }
    if info & DACL != 0 && control & SE_DACL_PRESENT != 0 {
        let flags = [
            control & SE_DACL_PROTECTED != 0,
            control & SE_DACL_AUTO_INHERIT_REQ != 0,
            control & SE_DACL_AUTO_INHERITED != 0,
        ];
        write_acl(&mut t, "D:", flags, sd_part(sd, 16), false, domain, words)?;
    }
    if info & (SACL | LABEL) != 0 && control & SE_SACL_PRESENT != 0 {
        let flags = [
            control & SE_SACL_PROTECTED != 0,
            control & SE_SACL_AUTO_INHERIT_REQ != 0,
            control & SE_SACL_AUTO_INHERITED != 0,
        ];
        write_acl(&mut t, "S:", flags, sd_part(sd, 12), info & SACL == 0, domain, words)?;
    }
    Ok(t.units + t.extra)
}

#[cfg(test)]
mod tests {
    use super::*;

    extern crate std;
    use std::vec::Vec;

    fn sd(s: &str) -> Result<Vec<u8>, Error> {
        let w: Vec<u16> = s.encode_utf16().collect();
        let at = |i: usize| w[i];
        let n = convert(&at, w.len(), &mut |_, _| {})?;
        let mut buf = std::vec![0xAAu8; n];
        let m = convert(&at, w.len(), &mut |o, b| buf[o..o + b.len()].copy_from_slice(b))?;
        assert_eq!(n, m, "measured and written sizes agree");
        Ok(buf)
    }

    fn u16_at(b: &[u8], o: usize) -> u16 {
        u16::from_le_bytes([b[o], b[o + 1]])
    }
    fn u32_at(b: &[u8], o: usize) -> u32 {
        u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
    }

    #[test]
    fn the_crash_clients_string_gives_a_dacl_and_a_label() {
        let b = sd("D:(A;;GA;;;SY)(A;;GWGR;;;S-1-15-2-1)S:(ML;;;;;S-1-16-0)").unwrap();
        assert_eq!(b[0], 1);
        assert_eq!(u16_at(&b, 2), SE_SELF_RELATIVE | SE_DACL_PRESENT | SE_SACL_PRESENT);
        assert_eq!((u32_at(&b, 4), u32_at(&b, 8)), (0, 0), "no owner, no group");
        let (sacl, dacl) = (u32_at(&b, 12) as usize, u32_at(&b, 16) as usize);
        assert_eq!(sacl, HEADER, "SACL first");
        // SACL: one ML ACE, mask 0, S-1-16-0 (12 bytes).
        assert_eq!((b[sacl], u16_at(&b, sacl + 2), u16_at(&b, sacl + 4)), (2, 8 + 20, 1));
        assert_eq!((b[sacl + 8], u16_at(&b, sacl + 10), u32_at(&b, sacl + 12)), (0x11, 20, 0));
        assert_eq!(&b[sacl + 16..sacl + 28], &[1, 1, 0, 0, 0, 0, 0, 16, 0, 0, 0, 0]);
        assert_eq!(dacl, sacl + 28);
        // DACL: SY with GA, then AppContainers with GW|GR.
        assert_eq!((u16_at(&b, dacl + 2), u16_at(&b, dacl + 4)), (8 + 20 + 24, 2));
        assert_eq!((b[dacl + 8], u32_at(&b, dacl + 12)), (0, 0x1000_0000));
        assert_eq!(&b[dacl + 16..dacl + 28], &[1, 1, 0, 0, 0, 0, 0, 5, 18, 0, 0, 0]);
        let second = dacl + 8 + 20;
        assert_eq!((u16_at(&b, second + 2), u32_at(&b, second + 4)), (24, 0xC000_0000));
        assert_eq!(&b[second + 8..second + 24], &[1, 2, 0, 0, 0, 0, 0, 15, 2, 0, 0, 0, 1, 0, 0, 0]);
        assert_eq!(b.len(), dacl + 8 + 20 + 24);
    }

    #[test]
    fn owner_group_flags_and_numbers() {
        let b = sd("O:BAG:SYD:PAI(A;OICI;0x1f01ff;;;WD)").unwrap();
        assert_eq!(u16_at(&b, 2), SE_SELF_RELATIVE | SE_DACL_PRESENT | SE_DACL_PROTECTED | SE_DACL_AUTO_INHERITED);
        let (owner, group, dacl) = (u32_at(&b, 4) as usize, u32_at(&b, 8) as usize, u32_at(&b, 16) as usize);
        assert_eq!(dacl, HEADER);
        assert_eq!((b[dacl + 9], u32_at(&b, dacl + 12)), (0x03, 0x1F01FF));
        assert_eq!(owner, dacl + 8 + 20, "owner after the DACL");
        assert_eq!(&b[owner..owner + 16], &[1, 2, 0, 0, 0, 0, 0, 5, 32, 0, 0, 0, 0x20, 2, 0, 0]);
        assert_eq!(group, owner + 16);
    }

    #[test]
    fn a_null_dacl_and_refusals() {
        let b = sd("D:NO_ACCESS_CONTROL").unwrap();
        assert_eq!((u16_at(&b, 2), u32_at(&b, 16), b.len()), (SE_SELF_RELATIVE | SE_DACL_PRESENT, 0, HEADER));
        assert_eq!(sd("D:").unwrap().len(), HEADER + ACL_HEADER, "an empty DACL");
        // Windows' errors (native run 48656215886, D802).
        assert_eq!(sd("O:DA"), Err(Error::InvalidSid));
        assert_eq!(sd("D:(A;;GA;;;SY"), Err(Error::InvalidAcl));
        assert_eq!(sd("X:"), Err(Error::Syntax));
        assert_eq!(sd("D:(A;;QQ;;;SY)"), Err(Error::InvalidAcl));
        assert_eq!(sd("D:(Z;;GA;;;SY)"), Err(Error::InvalidDatatype));
        assert_eq!(sd("O:S-2-5"), Err(Error::InvalidSid));
        assert_eq!(sd("O:ZZ"), Err(Error::InvalidSid));
        assert_eq!(sd("D:(A;;GA;;;SY)D:(A;;GA;;;SY)"), Err(Error::Syntax));
        assert_eq!(sd("D:(A;;GA;;SY)"), Err(Error::Syntax));
        assert_eq!(Error::InvalidAcl.win32(), 1336);
        assert_eq!(Error::InvalidDatatype.win32(), 1804);
        assert_eq!(Error::InvalidSid.win32(), 1337);
    }

    #[test]
    fn spaces_and_lowercase_aliases_as_windows_takes_them() {
        let plain = sd("D:(A;;GA;;;SY)").unwrap();
        assert_eq!(sd("D: (A;;GA;;;SY)").unwrap(), plain);
        assert_eq!(sd("D:(A;;GA;;;sy)").unwrap(), plain);
        // Windows' bytes (run 48656215886, sddl.spaces.bytes).
        assert_eq!(plain.len(), 48);
        assert_eq!(u16_at(&plain, 2), 0x8004);
        assert_eq!(&plain[20..28], &[2, 0, 0x1c, 0, 1, 0, 0, 0]);
    }

    #[test]
    fn an_object_ace_has_its_guid_and_acl_revision_4() {
        let b = sd("D:(OA;;CR;00000000-0000-0000-0000-000000000000;;WD)").unwrap();
        // Windows: size 68, DACL revision 4, size 48, one ACE of type 5,
        // size 40, mask 0x100.
        assert_eq!(b.len(), 68);
        let dacl = u32_at(&b, 16) as usize;
        assert_eq!((b[dacl], u16_at(&b, dacl + 2), u16_at(&b, dacl + 4)), (4, 48, 1));
        assert_eq!((b[dacl + 8], u16_at(&b, dacl + 10), u32_at(&b, dacl + 12)), (5, 40, 0x100));
        assert_eq!(u32_at(&b, dacl + 16), ACE_OBJECT_TYPE_PRESENT);
        let g = sd("D:(OA;;CR;01020304-0506-0708-090a-0b0c0d0e0f10;;WD)").unwrap();
        assert_eq!(&g[dacl + 20..dacl + 36], &[4, 3, 2, 1, 6, 5, 8, 7, 9, 10, 11, 12, 13, 14, 15, 16]);
        assert_eq!(sd("D:(A;;CR;00000000-0000-0000-0000-000000000000;;WD)"), Err(Error::InvalidAcl));
        assert_eq!(sd("D:(OA;;CR;0000;;WD)"), Err(Error::InvalidAcl));
    }

    /// `s` parsed and written back with `info`: the string and the length
    /// reported.
    fn back(s: &str, info: u32) -> (std::string::String, usize) {
        let b = sd(s).unwrap();
        let domain = sid::encode([0, 0, 0, 0, 0, 5], &[21, 1, 2, 3]);
        let mut out = Vec::new();
        let n =
            format(&b, info, Some(&domain.0[..domain.1]), &mut std::vec![0; condition::WORDS * b.len()], &mut |u| {
                out.push(u)
            })
            .unwrap();
        (std::string::String::from_utf16(&out).unwrap(), n)
    }

    const ALL: u32 = OWNER | GROUP | DACL | SACL;

    #[test]
    fn descriptors_write_back_as_windows_wrote_them() {
        // Native run 50122810967, `sddl` lines: (in, out, reported length).
        let cases = [
            ("D:(A;;0x1f01ff;;;BU)", "D:(A;;FA;;;BU)", 15),
            ("D:(A;;0x1301bf;;;BU)", "D:(A;;0x1301bf;;;BU)", 23),
            ("D:(A;;0x120089;;;BU)", "D:(A;;FR;;;BU)", 15),
            ("D:(A;;0x10000;;;BU)", "D:(A;;SD;;;BU)", 15),
            ("D:(A;;0x100000;;;BU)", "D:(A;;0x100000;;;BU)", 23),
            ("D:(A;;0x1000000;;;BU)", "D:(A;;0x1000000;;;BU)", 23),
            ("D:(A;;0xe0000000;;;BU)", "D:(A;;GXGWGR;;;BU)", 19),
            ("D:(A;;0xf0000000;;;BU)", "D:(A;;GAGXGWGR;;;BU)", 21),
            ("D:(A;;0x116;;;BU)", "D:(A;;DCLCRPCR;;;BU)", 21),
            ("D:(A;;0x1ff;;;BU)", "D:(A;;CCDCLCSWRPWPDTLOCR;;;BU)", 31),
            ("D:(A;;0xd0116;;;BU)", "D:(A;;DCLCRPCRSDWDWO;;;BU)", 27),
            ("D:(A;;0xf003f;;;BU)", "D:(A;;KA;;;BU)", 15),
            ("D:(A;;0x20019;;;BU)", "D:(A;;KR;;;BU)", 15),
            ("D:(A;;0x1200a0;;;BU)", "D:(A;;FX;;;BU)", 15),
            ("D:(A;;0x0;;;BU)", "D:(A;;;;;BU)", 13),
            ("D:(A;;0x200;;;BU)", "D:(A;;0x200;;;BU)", 23),
            ("D:(A;;0x101f01ff;;;BU)", "D:(A;;0x101f01ff;;;BU)", 23),
            ("D:(A;OICIIONPID;FA;;;BU)", "D:(A;OICINPIOID;FA;;;BU)", 25),
            ("D:(A;IDOI;FA;;;BU)", "D:(A;OIID;FA;;;BU)", 19),
            ("D:PARAI(A;;FA;;;BU)", "D:PARAI(A;;FA;;;BU)", 20),
            ("D:NO_ACCESS_CONTROL", "D:NO_ACCESS_CONTROL", 20),
            ("D:", "D:", 2),
            ("D:P", "D:P", 3),
            ("O:BAG:SY", "O:BAG:SY", 8),
            ("O:SYG:SYD:(D;;FA;;;WD)", "O:SYG:SYD:(D;;FA;;;WD)", 23),
            ("D:(D;OICI;0x1301bf;;;WD)(A;;FA;;;BU)", "D:(D;OICI;0x1301bf;;;WD)(A;;FA;;;BU)", 40),
            ("S:(ML;OICI;NWNR;;;LW)", "S:(ML;OICI;NWNR;;;LW)", 22),
            ("S:PAI(ML;;NW;;;HI)", "S:PAI(ML;;NW;;;HI)", 19),
            ("D:(A;;GA;;;BU)(A;;GRGW;;;BU)(A;;GXGR;;;BU)", "D:(A;;GA;;;BU)(A;;GWGR;;;BU)(A;;GXGR;;;BU)", 45),
            ("D:(A;;FAGA;;;BU)", "D:(A;;0x101f01ff;;;BU)", 23),
            ("D:(A;;RPWPCCDCLCSWRCWDWOGA;;;S-1-5-21-1-2-3-500)", "D:(A;;CCDCLCSWRPWPRCWDWOGA;;;LA)", 33),
            ("O:S-1-5-32-545G:S-1-5-32-544", "O:BUG:BA", 8),
            ("D:(A;;FA;;;S-1-0-0)", "D:(A;;FA;;;S-1-0-0)", 20),
            ("D:(A;;FA;;;S-1-5-32-562)", "D:(A;;FA;;;S-1-5-32-562)", 25),
            ("D:(A;;FA;;;S-1-5-84-0-0-0-0-0)", "D:(A;;FA;;;UD)", 15),
            ("D:(A;;FA;;;S-1-16-8448)", "D:(A;;FA;;;MP)", 15),
            ("D:(A;;FA;;;S-1-18-2)", "D:(A;;FA;;;SS)", 15),
            ("D:(A;;FA;;;S-1-5-21-1-2-3-501)", "D:(A;;FA;;;LG)", 15),
            ("D:(A;;FA;;;S-1-5-21-1-2-3-513)", "D:(A;;FA;;;S-1-5-21-1-2-3-513)", 31),
        ];
        for (input, out, len) in cases {
            assert_eq!(back(input, ALL), (out.into(), len), "{input}");
        }
    }

    /// Native run 51923981536, sections `lists` and `conditions`.
    #[test]
    fn conditional_entries_as_windows_reads_and_writes_them() {
        for (s, want) in [
            ("D:(XA;;0x1;;;WD;(Member_of {SID(WD)}))", "D:(XA;;CC;;;WD;(Member_of {SID(WD)}))"),
            ("D:(XA;;0x1;;;WD;(@User.a == \"x\"))", "D:(XA;;CC;;;WD;(@USER.a == \"x\"))"),
            ("D:(XA;;0x1;;;WD;(a == 5 && b != 6))", "D:(XA;;CC;;;WD;((a == 5) && (b != 6)))"),
            ("D:(XA;;0x1;;;WD;(a > 5 || !b))", "D:(XA;;CC;;;WD;((a > 5) || (!(b))))"),
            // Not in the run: what a string holds ends nothing, and the types
            // of MS-DTYP's grammar.
            ("D:(XD;;0x1;;;WD;(a == \")D:;(\"))(A;;0x3;;;WD)", "D:(XD;;CC;;;WD;(a == \")D:;(\"))(A;;CCDC;;;WD)"),
            ("S:(XU;SA;0x1;;;WD;(a))", "S:(XU;SA;CC;;;WD;(a))"),
            (
                "D:(ZA;;0x1;01020304-0506-0708-090a-0b0c0d0e0f10;;WD;(a))",
                "D:(ZA;;CC;01020304-0506-0708-090a-0b0c0d0e0f10;;WD;(a))",
            ),
        ] {
            assert_eq!(back(s, ALL).0, want);
            let b = sd(s).unwrap();
            assert!(b.len().is_multiple_of(4) && b[HEADER] == ACL_REVISION, "{s}");
        }
        // The bytes `AddConditionalAce` wrote in the same run.
        let b = sd("D:(XA;;0x1;;;WD;(Exists a))").unwrap();
        let entry = [9, 0, 32, 0, 1, 0, 0, 0, 1, 1, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0];
        assert_eq!(b[HEADER + ACL_HEADER..], [&entry[..], b"artx\xF8\x02\0\0\0a\0\x87"].concat());
        for bad in ["(a", "", "a == 5", "(5 == a)", "(@Bad.a == 5)", "(%0061 == 1)", "(Exists @User.minwine)"] {
            assert_eq!(sd(&std::format!("D:(XA;;0x1;;;WD;{bad})")), Err(Error::InvalidAcl), "{bad}");
        }
        for bad in ["D:(XA;;0x1;;;WD)", "D:(XA;;0x1;;;WD;(a == \"b))"] {
            assert_eq!(sd(bad), Err(Error::InvalidAcl), "{bad}");
        }
        assert_eq!(sd("D:(A;;0x1;;;WD;(a))"), Err(Error::Syntax));
        assert_eq!(sd("S:(RA;;;;;WD;(\"a\",TI,0,1))"), Err(Error::InvalidDatatype));
    }

    #[test]
    fn the_parts_asked_for() {
        // DACL only: an owner and group alone give nothing; a SACL is left out.
        assert_eq!(back("O:BAG:SY", DACL), ("".into(), 0));
        assert_eq!(back("S:(ML;;NW;;;HI)", DACL), ("".into(), 0));
        assert_eq!(back("O:SYG:SYD:(D;;FA;;;WD)", DACL).0, "D:(D;;FA;;;WD)");
        // The label alone: the SACL's label entries.
        assert_eq!(back("D:(A;;FA;;;BU)S:AI(ML;;NW;;;HI)", DACL | LABEL).0, "D:(A;;FA;;;BU)S:AI(ML;;NW;;;HI)");
        assert_eq!(back("S:(AU;SA;FA;;;WD)(ML;;NW;;;LW)", LABEL).0, "S:(ML;;NW;;;LW)");
        assert_eq!(back("D:(A;;FA;;;BU)", 0), ("".into(), 0));
    }

    #[test]
    fn the_aliases_parse_both_ways() {
        let w: Vec<u16> = "mp".encode_utf16().collect();
        let (b, n) = alias(&w).unwrap();
        assert_eq!(&b[..n], &sid::encode([0, 0, 0, 0, 0, 16], &[8448]).0[..12]);
        assert!(alias(&"DA".encode_utf16().collect::<Vec<_>>()).is_none());
        assert_eq!(back("D:(A;;FA;;;ER)(A;;FA;;;as)", DACL).0, "D:(A;;FA;;;ER)(A;;FA;;;AS)");
    }
}
