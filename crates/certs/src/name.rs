//! Names as strings: `CertNameToStr` and `CertGetNameString` (D739 §3).
//! Output is UTF-16, pushed one unit at a time to a sink, so the caller
//! counts first and writes second without allocating.

use crate::asn1::{self, Children, Malformed, Result, Tlv, tag};
use crate::cert::{Cert, GeneralName, general_names};
use crate::oid;

pub const CERT_SIMPLE_NAME_STR: u32 = 1;
pub const CERT_OID_NAME_STR: u32 = 2;
pub const CERT_X500_NAME_STR: u32 = 3;
pub const CERT_NAME_STR_SEMICOLON_FLAG: u32 = 0x4000_0000;
pub const CERT_NAME_STR_NO_PLUS_FLAG: u32 = 0x2000_0000;
pub const CERT_NAME_STR_NO_QUOTING_FLAG: u32 = 0x1000_0000;
pub const CERT_NAME_STR_CRLF_FLAG: u32 = 0x0800_0000;
pub const CERT_NAME_STR_COMMA_FLAG: u32 = 0x0400_0000;
pub const CERT_NAME_STR_REVERSE_FLAG: u32 = 0x0200_0000;
pub const CERT_NAME_STR_DISABLE_IE4_UTF8_FLAG: u32 = 0x0001_0000;

pub const CERT_NAME_EMAIL_TYPE: u32 = 1;
pub const CERT_NAME_RDN_TYPE: u32 = 2;
pub const CERT_NAME_ATTR_TYPE: u32 = 3;
pub const CERT_NAME_SIMPLE_DISPLAY_TYPE: u32 = 4;
pub const CERT_NAME_FRIENDLY_DISPLAY_TYPE: u32 = 5;
pub const CERT_NAME_DNS_TYPE: u32 = 6;
pub const CERT_NAME_URL_TYPE: u32 = 7;
pub const CERT_NAME_UPN_TYPE: u32 = 8;
pub const CERT_NAME_ISSUER_FLAG: u32 = 0x1;
pub const CERT_NAME_SEARCH_ALL_NAMES_FLAG: u32 = 0x2;
pub const CERT_NAME_DISABLE_IE4_UTF8_FLAG: u32 = 0x0001_0000;

/// One attribute of a name: its type and its value element.
#[derive(Clone, Copy, Debug)]
pub struct Attr<'a> {
    pub oid: &'a [u8],
    pub value: Tlv<'a>,
}

/// The RDNs of the `Name` encoded in `name`, in encoded order: each an
/// iterator over its attributes.
pub fn rdns(name: &[u8]) -> Result<impl DoubleEndedIterator<Item = Rdn<'_>> + Clone> {
    let seq = Tlv::whole(name)?.expect(tag::SEQUENCE)?;
    let mut n = 0;
    for rdn in seq.children() {
        let rdn = rdn?.expect(tag::SET)?;
        let mut any = false;
        for a in rdn.children() {
            attr(a?)?;
            any = true;
        }
        if !any {
            return Err(Malformed);
        }
        n += 1;
    }
    Ok(Rdns { all: seq.value, front: 0, back: n })
}

fn attr(t: Tlv<'_>) -> Result<Attr<'_>> {
    let mut c = t.expect(tag::SEQUENCE)?.children();
    let oid = asn1::oid(c.next_tlv()?)?;
    let value = c.next_tlv()?;
    c.end()?;
    Ok(Attr { oid, value })
}

/// The RDNs of a checked name, from either end.
#[derive(Clone, Debug)]
struct Rdns<'a> {
    all: &'a [u8],
    front: usize,
    back: usize,
}

impl<'a> Rdns<'a> {
    fn nth_rdn(&self, i: usize) -> Rdn<'a> {
        let t = Children::new(self.all).nth(i).and_then(|t| t.ok()).expect("the name was checked");
        Rdn { set: t.value }
    }
}

impl<'a> Iterator for Rdns<'a> {
    type Item = Rdn<'a>;
    fn next(&mut self) -> Option<Rdn<'a>> {
        (self.front < self.back).then(|| {
            self.front += 1;
            self.nth_rdn(self.front - 1)
        })
    }
}

impl DoubleEndedIterator for Rdns<'_> {
    fn next_back(&mut self) -> Option<Self::Item> {
        (self.front < self.back).then(|| {
            self.back -= 1;
            self.nth_rdn(self.back)
        })
    }
}

/// One RDN of a checked name.
#[derive(Clone, Copy, Debug)]
pub struct Rdn<'a> {
    set: &'a [u8],
}

impl<'a> Rdn<'a> {
    pub fn attrs(self) -> impl Iterator<Item = Attr<'a>> {
        Children::new(self.set).filter_map(|t| t.ok()).filter_map(|t| attr(t).ok())
    }
}

/// The X.500 key of an attribute type (Learn's `CertStrToName` table).
fn x500_key(oid: &[u8]) -> Option<&'static str> {
    Some(match oid {
        oid::CN => "CN",
        oid::L => "L",
        oid::O => "O",
        oid::OU => "OU",
        oid::E => "E",
        oid::C => "C",
        oid::S => "S",
        oid::STREET => "STREET",
        oid::T => "T",
        oid::G => "G",
        oid::I => "I",
        oid::SN => "SN",
        oid::DC => "DC",
        _ => return None,
    })
}

/// Push `s`'s units.
fn push_str(out: &mut impl FnMut(u16), s: &str) {
    s.encode_utf16().for_each(&mut *out);
}

/// Push `c`.
fn push_char(out: &mut impl FnMut(u16), c: char) {
    let mut b = [0u16; 2];
    c.encode_utf16(&mut b).iter().copied().for_each(&mut *out);
}

/// A writer of `fmt` output to the sink (for dotted OIDs).
struct Fmt<'o, F: FnMut(u16)>(&'o mut F);

impl<F: FnMut(u16)> core::fmt::Write for Fmt<'_, F> {
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        push_str(self.0, s);
        Ok(())
    }
}

/// The units of a directory string value (D739 §3): Latin-1 for the
/// 8-bit types, UTF-8, UTF-16BE and UTF-32BE decoded, Teletex as UTF-8
/// first unless `ie4_utf8` is off; anything else `#` and the uppercase
/// hex of the encoding.
pub fn value_units(v: Tlv<'_>, ie4_utf8: bool, out: &mut impl FnMut(u16)) {
    let latin1 = |out: &mut dyn FnMut(u16), b: &[u8]| b.iter().for_each(|&c| out(u16::from(c)));
    let utf8 = |out: &mut dyn FnMut(u16), b: &[u8]| {
        for chunk in b.utf8_chunks() {
            chunk.valid().encode_utf16().for_each(&mut *out);
            if !chunk.invalid().is_empty() {
                out(0xFFFD);
            }
        }
    };
    match v.tag {
        tag::PRINTABLE_STRING | tag::IA5_STRING | tag::NUMERIC_STRING | tag::VISIBLE_STRING => latin1(out, v.value),
        tag::UTF8_STRING => utf8(out, v.value),
        tag::TELETEX_STRING => {
            if ie4_utf8 && core::str::from_utf8(v.value).is_ok() {
                utf8(out, v.value)
            } else {
                latin1(out, v.value)
            }
        }
        tag::BMP_STRING => v.value.as_chunks::<2>().0.iter().for_each(|c| out(u16::from_be_bytes(*c))),
        tag::UNIVERSAL_STRING => v.value.as_chunks::<4>().0.iter().for_each(|c| {
            let cp = u32::from_be_bytes(*c);
            push_char(out, char::from_u32(cp).unwrap_or('\u{FFFD}'));
        }),
        _ => {
            out(u16::from(b'#'));
            for &b in v.raw {
                for n in [b >> 4, b & 0xF] {
                    out(u16::from(b"0123456789ABCDEF"[usize::from(n)]));
                }
            }
        }
    }
}

/// Whether `value_units` decodes the tag as text.
fn is_string(t: u8) -> bool {
    matches!(
        t,
        tag::PRINTABLE_STRING
            | tag::IA5_STRING
            | tag::NUMERIC_STRING
            | tag::VISIBLE_STRING
            | tag::UTF8_STRING
            | tag::TELETEX_STRING
            | tag::BMP_STRING
            | tag::UNIVERSAL_STRING
    )
}

/// Whether a value needs quotes (Learn's list for `CertNameToStr`).
fn needs_quotes(units: &[u16]) -> bool {
    let ws = |u: u16| matches!(u, 0x20 | 0x09 | 0x0A | 0x0D);
    units.is_empty()
        || units.first().is_some_and(|&u| ws(u))
        || units.last().is_some_and(|&u| ws(u))
        || units.iter().any(|&u| matches!(u, 0x2C | 0x2B | 0x3D | 0x22 | 0x0A | 0x5C | 0x3C | 0x3E | 0x23 | 0x3B))
}

/// Up to this many units of one value are examined for quoting; longer
/// values are quoted when any unit in that prefix asks for it or the
/// value is long (a bounded stack buffer, no allocation).
const VALUE_MAX: usize = 1024;

/// `CertNameToStr`'s string for the `Name` encoded in `name`, pushed to
/// `out` without the terminating NUL. A malformed name pushes nothing.
pub fn name_to_str(name: &[u8], str_type: u32, out: &mut impl FnMut(u16)) {
    let Ok(rdns) = rdns(name) else { return };
    let style = str_type & 0xFFFF;
    let rdn_sep: &str = if str_type & CERT_NAME_STR_SEMICOLON_FLAG != 0 {
        "; "
    } else if str_type & CERT_NAME_STR_CRLF_FLAG != 0 {
        "\r\n"
    } else {
        ", "
    };
    let plus_sep: &str = if str_type & CERT_NAME_STR_NO_PLUS_FLAG != 0 { " " } else { " + " };
    let quoting = str_type & CERT_NAME_STR_NO_QUOTING_FLAG == 0;
    let ie4 = str_type & CERT_NAME_STR_DISABLE_IE4_UTF8_FLAG == 0;
    let write_rdn = |rdn: Rdn<'_>, first_rdn: bool, out: &mut dyn FnMut(u16)| {
        let mut out = out;
        if !first_rdn {
            push_str(&mut out, rdn_sep);
        }
        for (i, a) in rdn.attrs().enumerate() {
            if i > 0 {
                push_str(&mut out, plus_sep);
            }
            match style {
                CERT_X500_NAME_STR => match x500_key(a.oid) {
                    Some(k) => push_str(&mut out, k),
                    None => {
                        push_str(&mut out, "OID.");
                        let _ = asn1::write_dotted(a.oid, &mut Fmt(&mut out));
                    }
                },
                CERT_OID_NAME_STR => {
                    let _ = asn1::write_dotted(a.oid, &mut Fmt(&mut out));
                }
                _ => {}
            }
            if style == CERT_X500_NAME_STR || style == CERT_OID_NAME_STR {
                out(u16::from(b'='));
            }
            let mut buf = [0u16; VALUE_MAX];
            let mut n = 0usize;
            value_units(a.value, ie4, &mut |u| {
                if n < VALUE_MAX {
                    buf[n] = u;
                }
                n += 1;
            });
            // A value shown as `#` and hex is an encoding, never quoted.
            let quote = quoting && is_string(a.value.tag) && (n > VALUE_MAX || needs_quotes(&buf[..n.min(VALUE_MAX)]));
            if quote {
                out(u16::from(b'"'));
            }
            if n <= VALUE_MAX {
                for &u in &buf[..n] {
                    if quote && u == u16::from(b'"') {
                        out(u);
                    }
                    out(u);
                }
            } else {
                value_units(a.value, ie4, &mut |u| {
                    if quote && u == u16::from(b'"') {
                        out(u);
                    }
                    out(u);
                });
            }
            if quote {
                out(u16::from(b'"'));
            }
        }
    };
    if str_type & CERT_NAME_STR_REVERSE_FLAG != 0 {
        for (i, rdn) in rdns.rev().enumerate() {
            write_rdn(rdn, i == 0, out);
        }
    } else {
        for (i, rdn) in rdns.enumerate() {
            write_rdn(rdn, i == 0, out);
        }
    }
}

/// The first attribute of type `oid` in the name, in encoded order.
pub fn find_attr<'a>(name: &'a [u8], oid: &[u8]) -> Option<Attr<'a>> {
    rdns(name).ok()?.flat_map(Rdn::attrs).find(|a| a.oid == oid)
}

fn is_empty_name(name: &[u8]) -> bool {
    Tlv::whole(name).map(|t| t.value.is_empty()).unwrap_or(true)
}

/// The alternative name extension's value (subject or issuer).
fn alt_name<'a>(cert: &Cert<'a>, issuer: bool) -> Option<&'a [u8]> {
    let (new, old) = if issuer {
        (oid::ISSUER_ALT_NAME, oid::ISSUER_ALT_NAME_OLD)
    } else {
        (oid::SUBJECT_ALT_NAME, oid::SUBJECT_ALT_NAME_OLD)
    };
    cert.extension(new).or_else(|| cert.extension(old))
}

/// `CertGetNameString`'s string, pushed to `out` without the final NUL
/// (with `CERT_NAME_SEARCH_ALL_NAMES_FLAG` and the DNS type, each name is
/// followed by a NUL, and the caller adds the last). `para` is the
/// `pvTypePara` read by the caller: the `dwStrType` for the RDN type, the
/// attribute OID's content octets for the attribute type.
pub fn get_name_string(cert: &Cert<'_>, ty: u32, flags: u32, para: Para<'_>, out: &mut impl FnMut(u16)) {
    let issuer = flags & CERT_NAME_ISSUER_FLAG != 0;
    let ie4 = flags & CERT_NAME_DISABLE_IE4_UTF8_FLAG == 0;
    let all = flags & CERT_NAME_SEARCH_ALL_NAMES_FLAG != 0;
    if all && ty != CERT_NAME_DNS_TYPE {
        return;
    }
    let name = if issuer { cert.issuer } else { cert.subject };
    let alt = alt_name(cert, issuer);
    let alt_names = || alt.into_iter().flat_map(general_names);
    // The name to read attributes from: the certificate's, or the first
    // directory name of the alternative name when it is empty.
    let dir_name = || {
        if is_empty_name(name) {
            alt_names().find_map(|g| if let GeneralName::Directory(d) = g { Some(d) } else { None }).unwrap_or(name)
        } else {
            name
        }
    };
    let ascii = |out: &mut dyn FnMut(u16), b: &[u8]| b.iter().for_each(|&c| out(u16::from(c)));
    match ty {
        CERT_NAME_EMAIL_TYPE => {
            if let Some(GeneralName::Rfc822(e)) = alt_names().find(|g| matches!(g, GeneralName::Rfc822(_))) {
                ascii(out, e);
            } else if let Some(a) = find_attr(name, oid::E) {
                value_units(a.value, ie4, out);
            }
        }
        CERT_NAME_RDN_TYPE => {
            let st = if let Para::StrType(t) = para { t } else { 0 };
            name_to_str(dir_name(), st, out);
        }
        CERT_NAME_ATTR_TYPE => {
            if let Para::Oid(o) = para
                && let Some(a) = find_attr(dir_name(), o)
            {
                value_units(a.value, ie4, out);
            }
        }
        CERT_NAME_SIMPLE_DISPLAY_TYPE | CERT_NAME_FRIENDLY_DISPLAY_TYPE => {
            let n = dir_name();
            if let Some(a) = [oid::CN, oid::OU, oid::O, oid::E].iter().find_map(|o| find_attr(n, o)) {
                value_units(a.value, ie4, out);
            } else if let Some(GeneralName::Rfc822(e)) = alt_names().find(|g| matches!(g, GeneralName::Rfc822(_))) {
                ascii(out, e);
            } else if let Some(a) = rdns(n).ok().and_then(|mut r| r.next()).and_then(|r| r.attrs().next()) {
                value_units(a.value, ie4, out);
            }
        }
        CERT_NAME_DNS_TYPE => {
            let mut dns = alt_names().filter_map(|g| if let GeneralName::Dns(d) = g { Some(d) } else { None });
            if all {
                let mut any = false;
                for d in dns {
                    ascii(out, d);
                    out(0);
                    any = true;
                }
                if !any && let Some(a) = find_attr(name, oid::CN) {
                    value_units(a.value, ie4, out);
                    out(0);
                }
            } else if let Some(d) = dns.next() {
                ascii(out, d);
            } else if let Some(a) = find_attr(name, oid::CN) {
                value_units(a.value, ie4, out);
            }
        }
        CERT_NAME_URL_TYPE => {
            if let Some(GeneralName::Uri(u)) = alt_names().find(|g| matches!(g, GeneralName::Uri(_))) {
                ascii(out, u);
            }
        }
        CERT_NAME_UPN_TYPE => {
            let upn = alt_names().find_map(|g| match g {
                GeneralName::Other(o, v) if o == oid::UPN => Tlv::whole(v).ok(),
                _ => None,
            });
            if let Some(v) = upn {
                value_units(v, true, out);
            }
        }
        _ => {}
    }
}

/// `CertGetNameString`'s `pvTypePara`, as the caller read it.
#[derive(Clone, Copy, Debug)]
pub enum Para<'a> {
    None,
    StrType(u32),
    Oid(&'a [u8]),
}

/// The content octets of the dotted OID string `s` (`"2.5.4.3"`) in `buf`,
/// for `CERT_NAME_ATTR_TYPE`'s `pvTypePara`; `None` when malformed.
pub fn encode_dotted<'b>(s: &[u8], buf: &'b mut [u8; 64]) -> Option<&'b [u8]> {
    let mut arcs = [0u64; 32];
    let mut n = 0;
    for part in s.split(|&c| c == b'.') {
        if part.is_empty() || n == arcs.len() || !part.iter().all(u8::is_ascii_digit) {
            return None;
        }
        arcs[n] = part.iter().try_fold(0u64, |a, &c| a.checked_mul(10)?.checked_add(u64::from(c - b'0')))?;
        n += 1;
    }
    if n < 2 || arcs[0] > 2 || (arcs[0] < 2 && arcs[1] > 39) {
        return None;
    }
    let mut len = 0;
    let first = arcs[0].checked_mul(40)?.checked_add(arcs[1])?;
    for &a in core::iter::once(&first).chain(&arcs[2..n]) {
        let mut tmp = [0u8; 10];
        let mut k = 0;
        let mut v = a;
        loop {
            tmp[k] = (v & 0x7F) as u8;
            k += 1;
            v >>= 7;
            if v == 0 {
                break;
            }
        }
        for j in (0..k).rev() {
            if len == buf.len() {
                return None;
            }
            buf[len] = tmp[j] | if j > 0 { 0x80 } else { 0 };
            len += 1;
        }
    }
    Some(&buf[..len])
}
