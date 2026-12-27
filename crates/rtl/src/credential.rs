//! The credential functions' rules (M11, D1308): what a stored credential is
//! made of, which one a write takes, which ones a filter or a server's names
//! match, and the text forms of `CredMarshalCredential` and `CredProtect`.
//! The rules are Learn's `wincred.h` pages; a rule marked *inferred* is not
//! stated there.
//!
//! A stored credential is one registry value, so that a write replaces it at
//! once. Its lengths are not trusted: [`Credential::parse`] checks them all.

use crate::case::upcase;

pub const ERROR_INVALID_PARAMETER: u32 = 87;
pub const ERROR_NOT_FOUND: u32 = 1168;
pub const ERROR_INVALID_FLAGS: u32 = 1004;
pub const ERROR_BAD_USERNAME: u32 = 2202;
/// What a blob of more than [`MAX_BLOB`] bytes is refused with (inferred,
/// from what programs report).
pub const RPC_X_BAD_STUB_DATA: u32 = 1783;

/// `CRED_MAX_*` of `wincred.h`, in characters or bytes.
pub const MAX_STRING: usize = 256;
pub const MAX_USER: usize = 513;
pub const MAX_GENERIC_TARGET: usize = 32767;
pub const MAX_DOMAIN_TARGET: usize = 337;
pub const MAX_VALUE: usize = 256;
pub const MAX_ATTRIBUTES: usize = 64;
/// The most credential types a program may ask for (inferred: there are
/// seven).
pub const MAX_TYPES: usize = 64;
/// `5 * 512` (Learn's `CREDENTIALW`).
pub const MAX_BLOB: usize = 5 * 512;
/// A blob as it is stored, encrypted: no longer than this.
const MAX_SEALED: usize = 1 << 16;

/// `CRED_TYPE_*`.
pub mod ty {
    pub const GENERIC: u32 = 1;
    pub const DOMAIN_PASSWORD: u32 = 2;
    pub const DOMAIN_CERTIFICATE: u32 = 3;
    pub const GENERIC_CERTIFICATE: u32 = 5;
    pub const DOMAIN_EXTENDED: u32 = 6;
    /// `CRED_TYPE_MAXIMUM`: one more than the last type.
    pub const MAXIMUM: u32 = 7;
    pub const MAXIMUM_EX: u32 = MAXIMUM + 1000;
}

/// `CRED_PERSIST_*`.
pub const PERSIST_SESSION: u32 = 1;
pub const PERSIST_ENTERPRISE: u32 = 3;

/// `CRED_FLAGS_*`.
pub const PROMPT_NOW: u32 = 2;
pub const USERNAME_TARGET: u32 = 4;
const VALID_FLAGS: u32 = 0xF;

/// May a credential have this type? `CRED_TYPE_DOMAIN_VISIBLE_PASSWORD` (4)
/// is no longer supported (Learn).
pub fn valid_type(t: u32) -> bool {
    matches!(t, 1..=3 | 5 | 6)
}

/// What `CredGetSessionTypes` says of a type.
pub fn max_persist(t: u32) -> u32 {
    if valid_type(t) { PERSIST_ENTERPRISE } else { 0 }
}

/// Text as it is stored: UTF-16, least significant byte first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Text<'a>(pub &'a [u8]);

impl<'a> Text<'a> {
    pub fn units(self) -> impl DoubleEndedIterator<Item = u16> + ExactSizeIterator + Clone + 'a {
        self.0.as_chunks::<2>().0.iter().map(|&c| u16::from_le_bytes(c))
    }

    /// Equal without regard to case (Learn: a target name is
    /// case-insensitive).
    pub fn is(self, other: Text) -> bool {
        self.0.len() == other.0.len() && self.starts(other)
    }

    fn starts(self, prefix: Text) -> bool {
        self.0.len() >= prefix.0.len() && self.units().zip(prefix.units()).all(|(a, b)| upcase(a) == upcase(b))
    }

    fn ends(self, suffix: Text) -> bool {
        self.0.len() >= suffix.0.len() && Text(&self.0[self.0.len() - suffix.0.len()..]).is(suffix)
    }

    fn is_ascii(self, s: &str) -> bool {
        self.0.len() == 2 * s.len() && self.units().zip(s.bytes()).all(|(a, b)| upcase(a) == upcase(b.into()))
    }

    /// All but the first or the last `n` units; `None` when there are fewer.
    fn skip(self, n: usize) -> Option<Text<'a>> {
        self.0.get(2 * n..).map(Text)
    }

    fn cut(self, n: usize) -> Option<Text<'a>> {
        self.0.get(..self.0.len().checked_sub(2 * n)?).map(Text)
    }

    fn has(self, c: u8) -> bool {
        self.units().any(|u| u == u16::from(c))
    }

    fn first(self) -> Option<u16> {
        self.units().next()
    }

    fn last(self) -> Option<u16> {
        self.units().next_back()
    }
}

/// Reads a record from its start.
struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn bytes(&mut self, n: usize) -> Option<&'a [u8]> {
        let (head, rest) = self.0.split_at_checked(n)?;
        self.0 = rest;
        Some(head)
    }

    fn u32(&mut self) -> Option<u32> {
        let (head, rest) = self.0.split_first_chunk()?;
        self.0 = rest;
        Some(u32::from_le_bytes(*head))
    }

    /// A length and that many bytes, at most `max`.
    fn counted(&mut self, max: usize) -> Option<&'a [u8]> {
        let n = self.u32()? as usize;
        if n > max { None } else { self.bytes(n) }
    }

    /// A string or, for the length `u32::MAX`, none.
    fn text(&mut self, max: usize) -> Option<Option<Text<'a>>> {
        let n = self.u32()?;
        if n == u32::MAX {
            return Some(None);
        }
        if n as usize > max { None } else { self.bytes(2 * n as usize).map(|b| Some(Text(b))) }
    }
}

/// Write a string as [`Reader::text`] reads it.
pub fn put_text(s: Option<Text>, out: &mut dyn FnMut(&[u8])) {
    match s {
        Some(s) => {
            out(&((s.0.len() / 2) as u32).to_le_bytes());
            out(s.0);
        }
        None => out(&u32::MAX.to_le_bytes()),
    }
}

/// Write bytes as [`Reader::counted`] reads them.
pub fn put_bytes(b: &[u8], out: &mut dyn FnMut(&[u8])) {
    out(&(b.len() as u32).to_le_bytes());
    out(b);
}

/// `CREDENTIAL_ATTRIBUTE`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Attribute<'a> {
    pub keyword: Text<'a>,
    pub flags: u32,
    pub value: &'a [u8],
}

impl Attribute<'_> {
    pub fn put(&self, out: &mut dyn FnMut(&[u8])) {
        put_text(Some(self.keyword), out);
        out(&self.flags.to_le_bytes());
        put_bytes(self.value, out);
    }
}

/// The attributes, checked when the credential was parsed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Attributes<'a> {
    pub count: usize,
    pub bytes: &'a [u8],
}

impl<'a> Attributes<'a> {
    pub fn iter(self) -> impl Iterator<Item = Attribute<'a>> {
        let mut r = Reader(self.bytes);
        (0..self.count).map_while(move |_| Self::next(&mut r))
    }

    fn next(r: &mut Reader<'a>) -> Option<Attribute<'a>> {
        let keyword = r.text(MAX_STRING)??;
        let flags = r.u32()?;
        Some(Attribute { keyword, flags, value: r.counted(MAX_VALUE)? })
    }
}

/// A credential: a program's, or one read from the registry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Credential<'a> {
    pub flags: u32,
    pub ty: u32,
    pub persist: u32,
    /// A `FILETIME`.
    pub written: u64,
    pub target: Text<'a>,
    pub comment: Option<Text<'a>>,
    pub alias: Option<Text<'a>>,
    pub user: Option<Text<'a>>,
    /// Encrypted when it is stored.
    pub blob: &'a [u8],
    pub attributes: Attributes<'a>,
}

/// The first word of a record.
const VERSION: u32 = 1;

impl<'a> Credential<'a> {
    pub fn put(&self, out: &mut dyn FnMut(&[u8])) {
        for v in [VERSION, self.flags, self.ty, self.persist] {
            out(&v.to_le_bytes());
        }
        out(&self.written.to_le_bytes());
        for s in [Some(self.target), self.comment, self.alias, self.user] {
            put_text(s, out);
        }
        put_bytes(self.blob, out);
        out(&(self.attributes.count as u32).to_le_bytes());
        out(self.attributes.bytes);
    }

    /// `None` for a record that is not one: a length that goes past its end
    /// or its limit, or bytes left over.
    pub fn parse(b: &'a [u8]) -> Option<Credential<'a>> {
        let mut r = Reader(b);
        if r.u32()? != VERSION {
            return None;
        }
        let (flags, ty, persist) = (r.u32()?, r.u32()?, r.u32()?);
        let written = u64::from(r.u32()?) | u64::from(r.u32()?) << 32;
        let target = r.text(MAX_GENERIC_TARGET)??;
        let (comment, alias, user) = (r.text(MAX_STRING)?, r.text(MAX_STRING)?, r.text(MAX_USER)?);
        let blob = r.counted(MAX_SEALED)?;
        let count = r.u32()? as usize;
        if count > MAX_ATTRIBUTES {
            return None;
        }
        let attributes = Attributes { count, bytes: r.0 };
        for _ in 0..count {
            Attributes::next(&mut r)?;
        }
        let whole = r.0.is_empty() && valid_type(ty);
        whole.then_some(Credential { flags, ty, persist, written, target, comment, alias, user, blob, attributes })
    }

    /// May a program write this credential? The strings' and attributes'
    /// lengths were checked when it was read from the program.
    pub fn check(&self) -> Result<(), u32> {
        let domain = !matches!(self.ty, ty::GENERIC | ty::GENERIC_CERTIFICATE);
        if !valid_type(self.ty) || !(PERSIST_SESSION..=PERSIST_ENTERPRISE).contains(&self.persist) {
            return Err(ERROR_INVALID_PARAMETER);
        }
        let limit = if domain { MAX_DOMAIN_TARGET } else { MAX_GENERIC_TARGET };
        if self.target.0.is_empty() || self.target.0.len() / 2 > limit {
            return Err(ERROR_INVALID_PARAMETER);
        }
        // An unknown flag, or one of a type that has it (inferred: which error).
        let password_or_certificate = matches!(self.ty, ty::DOMAIN_PASSWORD | ty::DOMAIN_CERTIFICATE);
        if self.flags & !VALID_FLAGS != 0 || self.flags & USERNAME_TARGET != 0 && !password_or_certificate {
            return Err(ERROR_INVALID_FLAGS);
        }
        if self.blob.len() > MAX_BLOB {
            return Err(RPC_X_BAD_STUB_DATA);
        }
        if domain && self.target.is_ascii("*Session") && self.persist != PERSIST_SESSION {
            return Err(ERROR_INVALID_PARAMETER);
        }
        // A namespace, and no wildcard (Learn's `CredWriteW`).
        if self.ty == ty::DOMAIN_EXTENDED && (!self.target.has(b':') || self.target.has(b'*')) {
            return Err(ERROR_INVALID_PARAMETER);
        }
        let user_ok = match self.ty {
            ty::DOMAIN_PASSWORD => self.user.is_some_and(valid_user),
            ty::DOMAIN_CERTIFICATE => self.user.is_some_and(|u| unmarshal(u) == Some(Marshaled::CERTIFICATE)),
            _ => true,
        };
        if user_ok { Ok(()) } else { Err(ERROR_BAD_USERNAME) }
    }

    /// Whether a program may read the blob: only an authentication package
    /// may read a domain credential's (Learn's `CREDENTIALW`).
    pub fn readable(&self) -> bool {
        matches!(self.ty, ty::GENERIC | ty::GENERIC_CERTIFICATE)
    }
}

/// `DomainName\UserName` or `UserName@Domain` (Learn), or a name alone
/// (inferred): no part may be empty.
fn valid_user(u: Text) -> bool {
    let slash = u16::from(b'\\');
    let parts = u.units().filter(|&c| c == slash).count();
    let ends = [u.first(), u.last()];
    let bad = [Some(slash), Some(u16::from(b'@')), None];
    parts <= 1 && !ends.iter().any(|e| bad.contains(e))
}

/// The namespace `CredEnumerate` puts before a name with
/// `CRED_ENUMERATE_ALL_CREDENTIALS` (Learn has the form
/// `namespace:attribute=target`; the words are those Windows' `cmdkey`
/// shows). An extended credential's name has its own.
pub fn namespace(t: u32) -> &'static str {
    match t {
        ty::GENERIC | ty::GENERIC_CERTIFICATE => "LegacyGeneric:target=",
        ty::DOMAIN_PASSWORD | ty::DOMAIN_CERTIFICATE => "Domain:target=",
        _ => "",
    }
}

/// The name without its [`namespace`], if it has it.
pub fn without_namespace(t: u32, name: Text) -> Text {
    let n = namespace(t).len();
    let head = name.0.get(..2 * n).map(Text);
    if n != 0 && head.is_some_and(|h| h.is_ascii(namespace(t))) { name.skip(n).unwrap_or(name) } else { name }
}

/// Does `CredEnumerate`'s filter take this name? A name prefix and an
/// asterisk (Learn); without the asterisk, the name itself (inferred).
pub fn filter(filter: Text, name: Text) -> bool {
    match filter.last() {
        Some(c) if c == u16::from(b'*') => filter.cut(1).is_some_and(|prefix| name.starts(prefix)),
        _ => filter.is(name),
    }
}

/// `CREDENTIAL_TARGET_INFORMATION`: a server's names.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Server<'a> {
    pub target: Option<Text<'a>>,
    pub netbios_server: Option<Text<'a>>,
    pub dns_server: Option<Text<'a>>,
    pub netbios_domain: Option<Text<'a>>,
    pub dns_domain: Option<Text<'a>>,
    pub dns_tree: Option<Text<'a>>,
    pub package: Option<Text<'a>>,
    pub flags: u32,
    /// The credential types it takes, each a `u32`.
    pub types: &'a [u8],
}

impl<'a> Server<'a> {
    pub fn strings(&self) -> [Option<Text<'a>>; 7] {
        let s = self;
        [s.target, s.netbios_server, s.dns_server, s.netbios_domain, s.dns_domain, s.dns_tree, s.package]
    }

    /// The server with the names in the order of [`Server::strings`].
    pub fn new(s: [Option<Text<'a>>; 7], flags: u32, types: &'a [u8]) -> Server<'a> {
        let [target, netbios_server, dns_server, netbios_domain, dns_domain, dns_tree, package] = s;
        Server { target, netbios_server, dns_server, netbios_domain, dns_domain, dns_tree, package, flags, types }
    }

    pub fn types(&self) -> impl Iterator<Item = u32> + Clone + 'a {
        self.types.as_chunks().0.iter().map(|&t| u32::from_le_bytes(t))
    }

    /// Has it one of the members a program must give (Learn)?
    pub fn is_named(&self) -> bool {
        [self.netbios_server, self.dns_server, self.netbios_domain, self.dns_domain, self.dns_tree]
            .iter()
            .flatten()
            .any(|s| !s.0.is_empty())
    }

    pub fn put(&self, out: &mut dyn FnMut(&[u8])) {
        out(&self.flags.to_le_bytes());
        put_bytes(self.types, out);
        self.strings().into_iter().for_each(|s| put_text(s, out));
    }

    pub fn parse(b: &'a [u8]) -> Option<Server<'a>> {
        let mut r = Reader(b);
        let flags = r.u32()?;
        let types = r.counted(4 * MAX_TYPES)?;
        let mut s = [None; 7];
        for s in &mut s {
            *s = r.text(MAX_DOMAIN_TARGET)?;
        }
        (r.0.is_empty() && types.len().is_multiple_of(4)).then(|| Server::new(s, flags, types))
    }

    /// How well the domain credential named `name` fits, the best first, by
    /// the order on `CredReadDomainCredentialsW`'s page; `None` when it does
    /// not.
    pub fn fit(&self, name: Text) -> Option<Fit> {
        let eq = |s: Option<Text>| s.is_some_and(|s| !s.0.is_empty() && s.is(name));
        let domain = |s: Option<Text>| {
            let of = name.cut(2).filter(|_| name.ends(Text(b"\\\0*\0")));
            of.is_some_and(|of| !of.0.is_empty() && s.is_some_and(|s| s.is(of)))
        };
        let wildcard = || {
            // `*.example.com` takes any server whose name ends in the rest.
            let suffix = name.skip(1).filter(|s| name.first() == Some(b'*'.into()) && s.first() == Some(b'.'.into()));
            suffix.is_some_and(|s| self.dns_server.is_some_and(|d| d.0.len() > s.0.len() && d.ends(s)))
        };
        let rank = if name.has(b'\\') && eq(self.target) {
            0
        } else if eq(self.dns_server) {
            1
        } else if eq(self.netbios_server) {
            2
        } else if eq(self.target) {
            3
        } else if wildcard() {
            // The longer name first.
            return Some(Fit(4, usize::MAX - name.0.len()));
        } else if domain(self.dns_domain) {
            5
        } else if domain(self.netbios_domain) {
            6
        } else if name.is_ascii("*Session") {
            7
        } else if name.is_ascii("*") {
            8
        } else {
            return None;
        };
        Some(Fit(rank, 0))
    }
}

/// A credential's place in the order, less is better.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Fit(u8, usize);

// ---------------------------------------------------------------------------
// Text forms.

/// The start of a marshaled or a protected credential, then a letter for
/// what follows, then base64url without padding (RFC 4648). Learn calls the
/// text opaque; this is minwine's own form.
const MARK: [u16; 2] = [b'@' as u16; 2];
const DIGITS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

/// The kind of a text form.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Marshaled(u8);

impl Marshaled {
    /// `CertCredential`: a SHA-1.
    pub const CERTIFICATE: Marshaled = Marshaled(b'B');
    /// `UsernameTargetCredential`: a name in UTF-16.
    pub const USER_TARGET: Marshaled = Marshaled(b'C');
    /// `CredProtect`'s.
    pub const PROTECTED: Marshaled = Marshaled(b'P');
}

/// The bytes of a SHA-1.
pub const CERT_HASH: usize = 20;

/// Write `b` as text.
pub fn to_text(kind: Marshaled, b: &[u8], out: &mut dyn FnMut(u16)) {
    MARK.into_iter().chain([kind.0.into()]).for_each(&mut *out);
    for c in b.chunks(3) {
        let v = c.iter().fold(0u32, |v, &b| v << 8 | u32::from(b)) << (8 * (3 - c.len()));
        (0..=c.len()).for_each(|i| out(DIGITS[(v >> (18 - 6 * i) & 63) as usize].into()));
    }
}

/// The number of units [`to_text`] writes for `n` bytes.
pub fn text_len(n: usize) -> usize {
    3 + (4 * n).div_ceil(3)
}

/// The bytes of a text form, to `out`: `None`, perhaps after some bytes, when
/// it is not one of `kind`.
pub fn from_text(kind: Marshaled, s: Text, out: &mut dyn FnMut(u8)) -> Option<()> {
    let mut u = s.units();
    if [u.next()?, u.next()?, u.next()?] != [MARK[0], MARK[1], kind.0.into()] {
        return None;
    }
    let (mut v, mut bits) = (0u32, 0);
    for c in u {
        let d = DIGITS.iter().position(|&d| u16::from(d) == c)? as u32;
        v = (v << 6 | d) & 0xFFFF;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out((v >> bits) as u8);
        }
    }
    // What is left are fewer than six bits, all 0.
    (bits < 6 && v & ((1 << bits) - 1) == 0).then_some(())
}

/// The kind of a marshaled credential; `None` for any other text.
pub fn unmarshal(s: Text) -> Option<Marshaled> {
    [Marshaled::CERTIFICATE, Marshaled::USER_TARGET].into_iter().find(|&kind| {
        let mut n = 0usize;
        let whole = from_text(kind, s, &mut |_| n += 1).is_some();
        whole
            && match kind {
                Marshaled::CERTIFICATE => n == CERT_HASH,
                _ => n != 0 && n.is_multiple_of(2) && n / 2 <= MAX_USER,
            }
    })
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use std::vec::Vec;

    fn w(s: &str) -> Vec<u8> {
        s.encode_utf16().flat_map(u16::to_le_bytes).collect()
    }

    fn cred<'a>(ty: u32, target: &'a [u8], user: Option<&'a [u8]>) -> Credential<'a> {
        Credential {
            flags: 0,
            ty,
            persist: 2,
            written: 0x1234_5678_9ABC,
            target: Text(target),
            comment: None,
            alias: None,
            user: user.map(Text),
            blob: b"secret",
            attributes: Attributes { count: 0, bytes: &[] },
        }
    }

    #[test]
    fn a_record_round_trips() {
        let (target, user, key) = (w("Acme_App"), w("user"), w("Acme_Key"));
        let mut a = Vec::new();
        for value in [&b"one"[..], b""] {
            Attribute { keyword: Text(&key), flags: 7, value }.put(&mut |b| a.extend_from_slice(b));
        }
        let mut c = cred(1, &target, Some(&user));
        c.attributes = Attributes { count: 2, bytes: &a };
        c.comment = Some(Text(&[]));
        let mut b = Vec::new();
        c.put(&mut |x| b.extend_from_slice(x));
        let back = Credential::parse(&b).unwrap();
        assert_eq!(back, c);
        let list: Vec<_> = back.attributes.iter().map(|a| (a.keyword.0.to_vec(), a.flags, a.value.to_vec())).collect();
        assert_eq!(list, [(key.clone(), 7, b"one".to_vec()), (key, 7, Vec::new())]);
        // Every cut, and a byte too many, is refused.
        for n in 0..b.len() {
            assert_eq!(Credential::parse(&b[..n]), None, "{n}");
        }
        b.push(0);
        assert_eq!(Credential::parse(&b), None);
    }

    #[test]
    fn lengths_of_a_record_are_bounded() {
        let target = w("t");
        let mut b = Vec::new();
        cred(1, &target, None).put(&mut |x| b.extend_from_slice(x));
        // The target's length is the seventh word, the blob's follows three
        // absent strings.
        for (at, v) in [(24, 0x4000_0000u32), (24, 32768), (24, u32::MAX), (42, 0x7FFF_FFFF), (0, 2), (8, 4)] {
            let mut bad = b.clone();
            bad[at..at + 4].copy_from_slice(&v.to_le_bytes());
            assert_eq!(Credential::parse(&bad), None, "{at} {v:#x}");
        }
        // The count of attributes, the last word.
        let n = b.len() - 4;
        b[n..].copy_from_slice(&65u32.to_le_bytes());
        assert_eq!(Credential::parse(&b), None);
    }

    #[test]
    fn what_a_write_takes() {
        let t = w("server");
        assert_eq!(cred(1, &t, None).check(), Ok(()));
        assert_eq!(cred(5, &t, None).check(), Ok(()));
        for bad in [0, 4, 7, 1007, u32::MAX] {
            assert_eq!(cred(bad, &t, None).check(), Err(ERROR_INVALID_PARAMETER));
        }
        for persist in [0, 4] {
            assert_eq!(Credential { persist, ..cred(1, &t, None) }.check(), Err(ERROR_INVALID_PARAMETER));
        }
        assert_eq!(cred(1, &[], None).check(), Err(ERROR_INVALID_PARAMETER));
        assert_eq!(Credential { flags: 0x10, ..cred(1, &t, None) }.check(), Err(ERROR_INVALID_FLAGS));
        assert_eq!(Credential { flags: 4, ..cred(1, &t, None) }.check(), Err(ERROR_INVALID_FLAGS));
        let long = [0u8; MAX_BLOB + 1];
        assert_eq!(Credential { blob: &long, ..cred(1, &t, None) }.check(), Err(RPC_X_BAD_STUB_DATA));
        assert_eq!(Credential { blob: &long[1..], ..cred(1, &t, None) }.check(), Ok(()));
        // A domain target is shorter than a generic one.
        let name = w(&"n".repeat(338));
        let user = w("DOMAIN\\user");
        assert_eq!(cred(1, &name, None).check(), Ok(()));
        assert_eq!(cred(2, &name, Some(&user)).check(), Err(ERROR_INVALID_PARAMETER));
        assert_eq!(cred(2, &name[2..], Some(&user)).check(), Ok(()));
    }

    #[test]
    fn user_names_of_domain_credentials() {
        let t = w("server");
        let check = |ty, user: &str| cred(ty, &t, Some(&w(user))).check();
        for good in ["DOMAIN\\user", "user@example.com", "user"] {
            assert_eq!(check(2, good), Ok(()), "{good}");
        }
        for bad in ["", "\\user", "DOMAIN\\", "a\\b\\c", "@example.com", "user@"] {
            assert_eq!(check(2, bad), Err(ERROR_BAD_USERNAME), "{bad}");
        }
        assert_eq!(cred(2, &t, None).check(), Err(ERROR_BAD_USERNAME));
        // A certificate's is a marshaled one.
        assert_eq!(check(3, "DOMAIN\\user"), Err(ERROR_BAD_USERNAME));
        let mut m = std::string::String::new();
        to_text(Marshaled::CERTIFICATE, &[7; 20], &mut |u| m.push(char::from(u as u8)));
        assert_eq!(check(3, &m), Ok(()));
    }

    #[test]
    fn special_targets() {
        let user = w("user");
        let session = w("*session");
        let c = cred(2, &session, Some(&user));
        assert_eq!(c.check(), Err(ERROR_INVALID_PARAMETER));
        assert_eq!(Credential { persist: 1, ..c }.check(), Ok(()));
        // An extended name needs its namespace, and takes no wildcard.
        for (name, ok) in [("server", false), ("Acme:target=server", true), ("Acme:target=*", false)] {
            assert_eq!(cred(6, &w(name), None).check().is_ok(), ok, "{name}");
        }
    }

    #[test]
    fn filters() {
        let is = |f: &str, n: &str| filter(Text(&w(f)), Text(&w(n)));
        assert!(is("FRED*", "Fred_1") && is("*", "x") && is("fred", "FRED"));
        assert!(!is("FRED*", "FRE") && !is("fred", "fred1") && !is("", "x"));
        let name = w("legacygeneric:target=App");
        assert_eq!(without_namespace(1, Text(&name)), Text(&w("App")));
        assert_eq!(without_namespace(2, Text(&name)), Text(&name));
        assert_eq!(without_namespace(6, Text(&name)), Text(&name));
        assert_eq!(without_namespace(1, Text(&w("App"))), Text(&w("App")));
    }

    #[test]
    fn the_most_specific_credential_of_a_server() {
        let names = ["dfs\\share", "HOST", "host.dev.example.com", "DEV", "dev.example.com"].map(w);
        let s = Server {
            target: Some(Text(&names[0])),
            netbios_server: Some(Text(&names[1])),
            dns_server: Some(Text(&names[2])),
            netbios_domain: Some(Text(&names[3])),
            dns_domain: Some(Text(&names[4])),
            ..Server::default()
        };
        // Learn's list, best first.
        let order = [
            "DFS\\Share",
            "host.dev.example.com",
            "host",
            "*.dev.example.com",
            "*.example.com",
            "dev.example.com\\*",
            "dev\\*",
            "*Session",
            "*",
        ];
        let fits: Vec<_> = order.iter().map(|n| s.fit(Text(&w(n))).unwrap()).collect();
        assert!(fits.is_sorted_by(|a, b| a < b), "{fits:?}");
        for no in ["other", "*.other.com", "*host.dev.example.com", "example.com\\*", "\\*", "", "*x", "ost"] {
            assert_eq!(s.fit(Text(&w(no))), None, "{no}");
        }
        // The dot is part of what must match.
        let near = w("xexample.com");
        let types = [2, 0, 0, 0, 3, 0, 0, 0];
        let s = Server { dns_server: Some(Text(&near)), flags: 1, types: &types, ..Server::default() };
        assert!(s.types().eq([2, 3]));
        assert_eq!(s.fit(Text(&w("*.example.com"))), None);
        assert!(s.is_named() && !Server::default().is_named());
        let mut b = Vec::new();
        s.put(&mut |x| b.extend_from_slice(x));
        assert_eq!(Server::parse(&b), Some(s));
        assert_eq!(Server::parse(&b[..b.len() - 1]), None);
    }

    #[test]
    fn text_forms() {
        let text = |b: &[u8]| {
            let mut v = Vec::new();
            to_text(Marshaled::PROTECTED, b, &mut |u| v.push(u));
            assert_eq!(v.len(), text_len(b.len()));
            v
        };
        let back = |v: &[u16]| {
            let b: Vec<u8> = v.iter().flat_map(|u| u.to_le_bytes()).collect();
            let mut out = Vec::new();
            from_text(Marshaled::PROTECTED, Text(&b), &mut |b| out.push(b)).map(|()| out)
        };
        // RFC 4648 section 10's vectors, without the padding.
        for (plain, coded) in [
            ("", ""),
            ("f", "Zg"),
            ("fo", "Zm8"),
            ("foo", "Zm9v"),
            ("foob", "Zm9vYg"),
            ("fooba", "Zm9vYmE"),
            ("foobar", "Zm9vYmFy"),
        ] {
            let v = text(plain.as_bytes());
            assert_eq!(std::string::String::from_utf16(&v[3..]).unwrap(), coded);
            assert_eq!(back(&v).unwrap(), plain.as_bytes());
        }
        let all: Vec<u8> = (0..=255).collect();
        assert_eq!(back(&text(&all)).unwrap(), all);
        for bad in ["", "@@", "@@B", "@P", "@@PZ", "@@PZh", "@@PZg=", "@@PZ g"] {
            assert_eq!(back(&bad.encode_utf16().collect::<Vec<_>>()), None, "{bad}");
        }
    }

    #[test]
    fn marshaled_credentials() {
        let kind = |k: Marshaled, b: &[u8]| {
            let mut v = Vec::new();
            to_text(k, b, &mut |u| v.extend(u.to_le_bytes()));
            unmarshal(Text(&v))
        };
        assert_eq!(kind(Marshaled::CERTIFICATE, &[1; 20]), Some(Marshaled::CERTIFICATE));
        assert_eq!(kind(Marshaled::CERTIFICATE, &[1; 19]), None);
        assert_eq!(kind(Marshaled::USER_TARGET, &w("user")), Some(Marshaled::USER_TARGET));
        assert_eq!(kind(Marshaled::USER_TARGET, &[]), None);
        assert_eq!(kind(Marshaled::USER_TARGET, &[1; 3]), None);
        assert_eq!(kind(Marshaled::USER_TARGET, &[1; 2 * MAX_USER + 2]), None);
        assert_eq!(kind(Marshaled::PROTECTED, &[1; 20]), None);
        assert_eq!(unmarshal(Text(&w("DOMAIN\\user"))), None);
    }
}
