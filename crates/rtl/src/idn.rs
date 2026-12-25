//! Internationalized domain names behind `RtlIdnToAscii`,
//! `RtlIdnToNameprepUnicode` and `RtlIdnToUnicode` (D1116): IDNA2003, which
//! Windows documents (RFC 3490), with nameprep (RFC 3491) and Punycode
//! (RFC 3492).
//!
//! Nameprep's tables are RFC 3454's, on Unicode 3.2; its normalization uses
//! `unicode_data.rs`' newer data. A character newer than Unicode 3.2 can so
//! get a form that Unicode 3.2 does not give it, and five ideographs (U+2F868,
//! U+2F874, U+2F91F, U+2F95F, U+2F9BF) have the decompositions that Unicode
//! 4.0 corrected. Windows takes a character newer than Unicode 3.2 for an
//! assigned one (D1159).
//!
//! Learn states the flags and which characters and names are errors. D1159
//! has what a native run shows beyond that, and what is inferred from the RFCs
//! is marked so below.

use crate::normalize::{Form, Wide, encode, first_invalid, in_range, lookup, normalize};
use crate::unicode_data as data;

pub const ALLOW_UNASSIGNED: u32 = 1;
pub const USE_STD3_ASCII_RULES: u32 = 2;
pub const EMAIL_ADDRESS: u32 = 4;
pub const RAW_PUNYCODE: u32 = 8;

/// The longest label and the longest name Windows takes (D1159).
const MAX_LABEL: usize = 63;
const MAX_NAME: usize = 254;

const PREFIX: [u32; 4] = [b'x' as u32, b'n' as u32, b'-' as u32, b'-' as u32];
/// What Windows puts before the local part of an address (D1159).
const LOCAL_PREFIX: [u32; 4] = [b'x' as u32, b'l' as u32, b'-' as u32, b'-' as u32];

/// What to turn the name into.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Ascii,
    Nameprep,
    Unicode,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// A flag that is none of the four, or `RAW_PUNYCODE` for another target
    /// than [`Target::Unicode`].
    Flags,
    /// Not a name: a syntax error of any kind (`ERROR_INVALID_NAME`).
    Name,
    /// A lone surrogate.
    Unicode,
}

/// Up to one label of code points.
struct Label {
    text: [u32; MAX_LABEL + 1],
    len: usize,
}

impl Label {
    const fn new() -> Label {
        Label { text: [0; MAX_LABEL + 1], len: 0 }
    }

    fn of(text: impl Iterator<Item = u32>) -> Result<Label, Error> {
        let mut out = Label::new();
        text.for_each(|c| out.push(c));
        out.checked()
    }

    fn push(&mut self, c: u32) {
        if let Some(slot) = self.text.get_mut(self.len) {
            *slot = c;
        }
        self.len += 1;
    }

    fn checked(self) -> Result<Label, Error> {
        if (1..=MAX_LABEL).contains(&self.len) { Ok(self) } else { Err(Error::Name) }
    }

    fn get(&self) -> &[u32] {
        &self.text[..self.len.min(MAX_LABEL)]
    }

    fn is_ascii(&self) -> bool {
        self.get().iter().all(|&c| c < 0x80)
    }

    /// Does it start with `prefix`, in either case?
    fn has(&self, prefix: [u32; 4]) -> bool {
        self.get().get(..4).is_some_and(|p| p.iter().zip(prefix).all(|(&c, want)| lower(c) == want))
    }
}

fn lower(c: u32) -> u32 {
    if (0x41..=0x5A).contains(&c) { c + 0x20 } else { c }
}

/// RFC 3490's four label separators.
fn is_dot(c: u32) -> bool {
    matches!(c, 0x2E | 0x3002 | 0xFF0E | 0xFF61)
}

fn listed(table: &[(u32, u32)], c: u32) -> bool {
    in_range(table, c, |r| *r).is_some()
}

/// Nameprep's step 1: each character, or what table B.1 or B.2 gives for it.
#[derive(Clone)]
struct Map<I> {
    text: I,
    rest: &'static [u32],
}

impl<I: Iterator<Item = u32>> Iterator for Map<I> {
    type Item = u32;

    fn next(&mut self) -> Option<u32> {
        loop {
            if let [first, rest @ ..] = self.rest {
                self.rest = rest;
                return Some(*first);
            }
            let c = self.text.next()?;
            match lookup(data::MAPPING, c) {
                Some(to) => self.rest = to,
                None => return Some(c),
            }
        }
    }
}

/// RFC 3491: map, normalize, then refuse what is prohibited, unassigned or
/// wrong for a right-to-left label. Table B.2 maps a character of Unicode 3.2
/// once and for all; a newer one can normalize to a capital, which Windows
/// makes small (U+A7F8 gives U+0127, D1262), so both steps are done twice.
/// That this is how the other newer characters go is inferred.
fn nameprep(text: impl Iterator<Item = u32> + Clone, flags: u32) -> Result<Label, Error> {
    let mut out = Label::new();
    normalize(Form::Kc, Map { text, rest: &[] }, |c| out.push(c));
    let once = out.checked()?;
    let mut out = Label::new();
    normalize(Form::Kc, Map { text: once.get().iter().copied(), rest: &[] }, |c| out.push(c));
    let out = out.checked()?;
    let label = out.get();
    let bad = |c: u32| {
        let unassigned = || listed(data::UNASSIGNED, c) && !listed(data::ASSIGNED_SINCE, c);
        listed(data::PROHIBITED, c) || (flags & ALLOW_UNASSIGNED == 0 && unassigned()) || is_dot(c)
    };
    if label.iter().any(|&c| bad(c)) {
        return Err(Error::Name);
    }
    let rand_al = |c: &u32| listed(data::RAND_AL, *c);
    let ends = label.first().is_some_and(rand_al) && label.last().is_some_and(rand_al);
    if label.iter().any(rand_al) && (!ends || label.iter().any(|&c| listed(data::L, c))) {
        return Err(Error::Name);
    }
    Ok(out)
}

/// The rules for a label's ASCII characters: no control character ever
/// (Learn), and with `USE_STD3_ASCII_RULES` only letters, digits and inner
/// hyphens.
fn ascii_rules(label: &[u32], flags: u32) -> Result<(), Error> {
    let hyphen = Some(&u32::from(b'-'));
    let std3 = flags & USE_STD3_ASCII_RULES != 0;
    let bad = |&c: &u32| match u8::try_from(c) {
        Ok(0..=0x20 | 0x7F) => true,
        Ok(b) if b.is_ascii() => std3 && !(b.is_ascii_alphanumeric() || b == b'-'),
        _ => false,
    };
    if label.iter().any(bad) || (std3 && (label.first() == hyphen || label.last() == hyphen)) {
        return Err(Error::Name);
    }
    Ok(())
}

// ------------------------------------------------------------ Punycode

const BASE: u32 = 36;
const T_MIN: u32 = 1;
const T_MAX: u32 = 26;
const INITIAL_BIAS: u32 = 72;
const INITIAL_N: u32 = 0x80;
const DELIMITER: u32 = b'-' as u32;

fn adapt(delta: u32, points: u32, first: bool) -> u32 {
    let mut delta = if first { delta / 700 } else { delta / 2 };
    delta += delta / points;
    let mut k = 0;
    while delta > (BASE - T_MIN) * T_MAX / 2 {
        delta /= BASE - T_MIN;
        k += BASE;
    }
    k + (BASE - T_MIN + 1) * delta / (delta + 38)
}

fn threshold(k: u32, bias: u32) -> u32 {
    k.saturating_sub(bias).clamp(T_MIN, T_MAX)
}

/// RFC 3492 section 6.3, without the prefix.
fn punycode(text: &[u32], out: &mut Label) -> Result<(), Error> {
    let digit = |d: u32| if d < 26 { u32::from(b'a') + d } else { u32::from(b'0') + d - 26 };
    let basic = text.iter().filter(|&&c| c < INITIAL_N);
    let b = basic.clone().count() as u32;
    basic.for_each(|&c| out.push(c));
    if b > 0 {
        out.push(DELIMITER);
    }
    let (mut n, mut delta, mut bias, mut done) = (INITIAL_N, 0u32, INITIAL_BIAS, b);
    while (done as usize) < text.len() {
        let m = text.iter().copied().filter(|&c| c >= n).min().ok_or(Error::Name)?;
        delta = (m - n).checked_mul(done + 1).and_then(|d| delta.checked_add(d)).ok_or(Error::Name)?;
        n = m;
        for &c in text {
            if c < n {
                delta = delta.checked_add(1).ok_or(Error::Name)?;
            }
            if c == n {
                let (mut q, mut k) = (delta, BASE);
                loop {
                    let t = threshold(k, bias);
                    if q < t {
                        break;
                    }
                    out.push(digit(t + (q - t) % (BASE - t)));
                    q = (q - t) / (BASE - t);
                    k += BASE;
                }
                out.push(digit(q));
                bias = adapt(delta, done + 1, done == b);
                delta = 0;
                done += 1;
            }
        }
        delta = delta.checked_add(1).ok_or(Error::Name)?;
        n += 1;
    }
    Ok(())
}

/// RFC 3492 section 6.2, without the prefix.
fn unpunycode(text: &[u32]) -> Result<Label, Error> {
    let (basic, mut digits) = match text.iter().rposition(|&c| c == DELIMITER) {
        Some(at) => (&text[..at], text[at + 1..].iter()),
        None => (&text[..0], text.iter()),
    };
    let mut out = Label::new();
    basic.iter().for_each(|&c| out.push(c));
    let (mut n, mut i, mut bias) = (INITIAL_N, 0u32, INITIAL_BIAS);
    while !digits.as_slice().is_empty() {
        let (old, mut w, mut k) = (i, 1u32, BASE);
        loop {
            let digit = match lower(*digits.next().ok_or(Error::Name)?) {
                c @ 0x61..=0x7A => c - 0x61,
                c @ 0x30..=0x39 => c - 0x30 + 26,
                _ => return Err(Error::Name),
            };
            i = digit.checked_mul(w).and_then(|d| i.checked_add(d)).ok_or(Error::Name)?;
            let t = threshold(k, bias);
            if digit < t {
                break;
            }
            w = w.checked_mul(BASE - t).ok_or(Error::Name)?;
            k += BASE;
        }
        let points = out.len as u32 + 1;
        bias = adapt(i - old, points, old == 0);
        n = n.checked_add(i / points).filter(|&n| char::from_u32(n).is_some()).ok_or(Error::Name)?;
        i %= points;
        if out.len >= MAX_LABEL {
            return Err(Error::Name);
        }
        out.text.copy_within(i as usize..out.len, i as usize + 1);
        out.text[i as usize] = n;
        out.len += 1;
        i += 1;
    }
    out.checked()
}

// ------------------------------------------------------------ names

/// RFC 3490's ToASCII, or its first steps for [`Target::Nameprep`]. A label
/// that is ASCII already is kept as it is, capitals too.
fn to_ascii(text: impl Iterator<Item = u32> + Clone, target: Target, flags: u32) -> Result<Label, Error> {
    let ascii = text.clone().all(|c| c < 0x80);
    let label = if ascii { Label::of(text)? } else { nameprep(text, flags)? };
    ascii_rules(label.get(), flags)?;
    if label.is_ascii() {
        return Ok(label);
    }
    // RFC 3490 step 5, which Windows takes for Nameprep's names too (D1159).
    if label.has(PREFIX) {
        return Err(Error::Name);
    }
    if target == Target::Nameprep { Ok(label) } else { encoded(PREFIX, &label) }
}

/// The punycode of `label` after `prefix`.
fn encoded(prefix: [u32; 4], label: &Label) -> Result<Label, Error> {
    let mut out = Label::new();
    prefix.into_iter().for_each(|c| out.push(c));
    punycode(label.get(), &mut out)?;
    out.checked()
}

/// The part of an address before its "@", dots and all, or a whole name
/// without one (D1159): ASCII and nameprep's names stay as they are, and
/// `Target::Ascii` makes one punycode text of anything else, not nameprepped.
/// A space is kept (D1262). Inferred: that text's longest length, a label's;
/// the way back; and that control characters are refused as in a label.
/// Returns the characters sent.
fn local_part(
    target: Target,
    text: impl Iterator<Item = u32> + Clone,
    emit: &mut impl FnMut(u16),
) -> Result<usize, Error> {
    if text.clone().next().is_none() || text.clone().any(|c| matches!(c, 0..=0x1F | 0x7F)) {
        return Err(Error::Name);
    }
    let coded = match target {
        Target::Ascii if text.clone().any(|c| c >= 0x80) => encoded(LOCAL_PREFIX, &Label::of(text.clone())?)?,
        Target::Unicode if text.clone().take(4).map(lower).eq(LOCAL_PREFIX) => {
            unpunycode(Label::of(text.clone().skip(4))?.get())?
        }
        _ => {
            text.clone().for_each(|c| encode(c, emit));
            return Ok(text.count());
        }
    };
    coded.get().iter().for_each(|&c| encode(c, emit));
    Ok(coded.len)
}

/// RFC 3490's ToUnicode, except that a label it cannot turn back is an error
/// (Learn: `ERROR_INVALID_NAME`) and not kept as it was. The text is ASCII.
fn to_unicode(text: impl Iterator<Item = u32> + Clone, flags: u32) -> Result<Label, Error> {
    let label = Label::of(text)?;
    ascii_rules(label.get(), flags)?;
    if !label.has(PREFIX) {
        return Ok(label);
    }
    let out = unpunycode(&label.get()[4..])?;
    if flags & RAW_PUNYCODE == 0 {
        // Steps 4 to 7: the text must be what ToASCII makes this label of.
        let again = to_ascii(out.get().iter().copied(), Target::Ascii, flags)?;
        let same = again.len == label.len && again.get().iter().zip(label.get()).all(|(&a, &b)| lower(a) == lower(b));
        if !same || nameprep(out.get().iter().copied(), flags)?.get() != out.get() {
            return Err(Error::Name);
        }
    }
    Ok(out)
}

/// Convert the name in the UTF-16 units `unit(0..len)`, sending the units of
/// the result to `emit`. A NUL at the end is kept; one anywhere else is an
/// error (Learn). The result is complete only if this returns `Ok`.
pub fn convert(
    target: Target,
    flags: u32,
    unit: impl Fn(usize) -> u16 + Clone,
    len: usize,
    mut emit: impl FnMut(u16),
) -> Result<(), Error> {
    let raw = if target == Target::Unicode { RAW_PUNYCODE } else { 0 };
    if flags & !(ALLOW_UNASSIGNED | USE_STD3_ASCII_RULES | EMAIL_ADDRESS | raw) != 0 {
        return Err(Error::Flags);
    }
    let terminated = len > 0 && unit(len - 1) == 0;
    let len = len - usize::from(terminated);
    if first_invalid(&unit, len).is_some() {
        return Err(Error::Unicode);
    }
    // Learn: the input "must consist only of ASCII characters", dots included.
    if target == Target::Unicode && (0..len).any(|i| unit(i) >= 0x80) {
        return Err(Error::Name);
    }
    let (mut at, mut written) = (0, 0);
    if flags & EMAIL_ADDRESS != 0 {
        // The last "@", as a local part may have a quoted one (inferred).
        let end = (0..len).rfind(|&i| unit(i) == u16::from(b'@')).unwrap_or(len);
        written = local_part(target, Wide::new(unit.clone(), end), &mut emit)?;
        at = end;
        if at < len {
            emit(u16::from(b'@'));
            (at, written) = (at + 1, written + 1);
        }
    }
    let first = at;
    let mut more = flags & EMAIL_ADDRESS == 0 || (0..len).any(|i| unit(i) == u16::from(b'@'));
    while more {
        let end = (at..len).find(|&i| is_dot(u32::from(unit(i)))).unwrap_or(len);
        // Only the root's label is empty: "name.", not "." or "a..b".
        if at == end && end == len && at > first {
            break;
        }
        let from = unit.clone();
        let text = Wide::new(move |i| from(at + i), end - at);
        let label = match target {
            Target::Unicode => to_unicode(text, flags),
            _ => to_ascii(text, target, flags),
        }?;
        label.get().iter().for_each(|&c| encode(c, &mut emit));
        written += label.len;
        more = end != len;
        if more {
            emit(u16::from(b'.'));
            (at, written) = (end + 1, written + 1);
        }
    }
    if written > MAX_NAME {
        return Err(Error::Name);
    }
    if terminated {
        emit(0);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    extern crate std;

    use std::string::String;
    use std::vec::Vec;

    use super::*;

    fn run(target: Target, flags: u32, name: &str) -> Result<String, Error> {
        let units: Vec<u16> = name.encode_utf16().collect();
        let mut out = Vec::new();
        convert(target, flags, |i| units[i], units.len(), |u| out.push(u))?;
        Ok(String::from_utf16(&out).unwrap())
    }

    fn ascii(name: &str) -> Result<String, Error> {
        run(Target::Ascii, 0, name)
    }

    fn unicode(name: &str) -> Result<String, Error> {
        run(Target::Unicode, 0, name)
    }

    #[test]
    fn names_go_to_ascii_and_back() {
        for (name, coded) in [
            ("b\u{fc}cher.example", "xn--bcher-kva.example"),
            ("\u{4e2d}\u{6587}.com\0", "xn--fiq228c.com\0"),
            ("\u{1f600}x", "xn--x-iv3s"),
            ("plain.example.", "plain.example."),
            // RFC 3492 section 7.1, samples (A) and (L).
            (
                "\u{644}\u{64a}\u{647}\u{645}\u{627}\u{628}\u{62a}\u{643}\u{644}\u{645}\u{648}\u{634}\u{639}\u{631}\u{628}\u{64a}\u{61f}",
                "xn--egbpdaj6bu4bxfgehfvwxn",
            ),
            ("3\u{5e74}b\u{7d44}\u{91d1}\u{516b}\u{5148}\u{751f}", "xn--3b-ww4c5e180e575a65lsy2b"),
        ] {
            assert_eq!(run(Target::Ascii, ALLOW_UNASSIGNED, name).as_deref(), Ok(coded));
            assert_eq!(run(Target::Unicode, ALLOW_UNASSIGNED, coded).as_deref(), Ok(name));
        }
        // IDNA2003's own mappings: sharp s, a final sigma, a full-width label
        // and the ideographic full stop. ASCII labels keep their case.
        assert_eq!(ascii("fu\u{df}ball.DE").as_deref(), Ok("fussball.DE"));
        assert_eq!(ascii("\u{ff21}\u{3002}B\u{dc}").as_deref(), Ok("a.xn--b-eha"));
        assert_eq!(run(Target::Nameprep, 0, "B\u{dc}cher.X").as_deref(), Ok("b\u{fc}cher.X"));
        assert_eq!(unicode("XN--bcher-KVA").as_deref(), Ok("b\u{fc}cher"));
    }

    #[test]
    fn what_is_no_name_is_refused() {
        let long = "a".repeat(64);
        let many = "a.".repeat(127) + "a";
        assert_eq!(ascii(&many[1..]), Err(Error::Name), "it starts with a dot");
        assert!(ascii(&many[2..]).is_ok() && ascii(&"a.".repeat(127)).is_ok());
        for bad in ["", ".", "a..b", ".a", "a b", "a\u{7f}", "a\0b", "\u{fc}\u{2024}a", "xn--\u{fc}", &long, &many] {
            assert_eq!(ascii(bad), Err(Error::Name), "{bad:?}");
        }
        // Prohibited, unassigned, right-to-left and left-to-right mixed.
        for bad in ["a\u{e000}", "\u{378}", "\u{5d0}\u{fc}", "\u{5d0}1"] {
            assert_eq!(ascii(bad), Err(Error::Name), "{bad:?}");
        }
        assert!(run(Target::Ascii, ALLOW_UNASSIGNED, "\u{378}").is_ok());
        // Newer than Unicode 3.2.
        assert_eq!(ascii("\u{221}.example").as_deref(), Ok("xn--6la.example"));
        assert_eq!(ascii("\u{a7f8}.example").as_deref(), Ok("xn--1ea.example"));
        for bad in
            ["xn--", "xn--a", "xn--\u{fc}", "\u{fc}", "xn--bcher-kv!", "xn--99999999", "xn--BCHER-jva", "a\u{3002}b"]
        {
            assert_eq!(unicode(bad), Err(Error::Name), "{bad:?}");
        }
        assert_eq!(run(Target::Nameprep, 0, "xn--\u{fc}"), Err(Error::Name));
        let std3 = |s| run(Target::Ascii, USE_STD3_ASCII_RULES, s);
        assert_eq!((std3("a_b"), std3("-a"), std3("\u{fc}-")), (Err(Error::Name), Err(Error::Name), Err(Error::Name)));
        assert_eq!((std3("a-b").as_deref(), ascii("a_b").as_deref()), (Ok("a-b"), Ok("a_b")));
        assert_eq!(run(Target::Ascii, 0x10, "a"), Err(Error::Flags));
        assert_eq!(convert(Target::Ascii, 0, |_| 0xD800, 1, |_| {}), Err(Error::Unicode));
        // The way back only, and nothing is mapped or checked.
        assert_eq!(run(Target::Ascii, RAW_PUNYCODE, "a"), Err(Error::Flags));
        assert_eq!(run(Target::Nameprep, RAW_PUNYCODE, "a"), Err(Error::Flags));
        assert_eq!(run(Target::Unicode, RAW_PUNYCODE, "xn--B-kfa").as_deref(), Ok("B\u{dc}"));
    }

    /// The names of D1159's run, and the way back.
    #[test]
    fn addresses_have_a_local_part() {
        let mail = |target, name| run(target, EMAIL_ADDRESS, name);
        for (name, coded) in [
            ("stra\u{df}e.de\0", "xl--strae.de-tya\0"),
            ("b\u{fc}cher.example", "xl--bcher.example-wob"),
            ("xn--\u{fc}.example", "xl--xn--.example-glb"),
            ("xn--bcher-kva.example", "xn--bcher-kva.example"),
            ("b\u{fc}cher@b\u{fc}cher.example", "xl--bcher-kva@xn--bcher-kva.example"),
            ("a b@c", "a b@c"),
        ] {
            assert_eq!(mail(Target::Ascii, name).as_deref(), Ok(coded));
            assert_eq!(mail(Target::Nameprep, name).as_deref(), Ok(name));
            assert_eq!(mail(Target::Unicode, coded).as_deref(), Ok(name));
        }
        assert_eq!(mail(Target::Nameprep, "B\u{dc}@B\u{dc}.x").as_deref(), Ok("B\u{dc}@b\u{fc}.x"));
        assert_eq!(run(Target::Unicode, EMAIL_ADDRESS | RAW_PUNYCODE, "xn--a.b").as_deref(), Ok("xn--a.b"));
        for bad in ["", "@a", "a@", "a\tb@c", "a@b c", "a@b..c"] {
            assert_eq!(mail(Target::Ascii, bad), Err(Error::Name), "{bad:?}");
        }
        assert_eq!(mail(Target::Unicode, "\u{fc}"), Err(Error::Name));
    }
}
