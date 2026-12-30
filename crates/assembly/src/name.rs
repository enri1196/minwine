//! An assembly's name, its text and its folder.

use sha1::{Digest, Sha1};

/// Major, minor, build and revision; those a display name leaves out are
/// `None`.
pub type Version = [Option<u16>; 4];
/// The token of a public key.
pub type Token = [u8; 8];

/// The key an assembly is signed with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    /// `PublicKeyToken=null`: not signed.
    None,
    Token(Token),
}

impl Key {
    /// The token of a public key: the last 8 bytes of its SHA-1 in reverse
    /// (ECMA-335 II.6.3). No bytes are no key.
    pub fn of(public_key: &[u8]) -> Key {
        if public_key.is_empty() {
            return Key::None;
        }
        let hash = Sha1::digest(public_key);
        let mut token = Token::default();
        token.iter_mut().zip(hash.iter().rev()).for_each(|(t, &h)| *t = h);
        Key::Token(token)
    }

    /// A display name's `null` or 16 hexadecimal digits.
    pub fn parse(t: &[u16]) -> Option<Key> {
        if is(t, "null") {
            return Some(Key::None);
        }
        if t.len() != 16 {
            return None;
        }
        let mut token = Token::default();
        for (byte, digits) in token.iter_mut().zip(t.as_chunks::<2>().0) {
            for &d in digits {
                let d = char::from_u32(u32::from(d))?.to_digit(16)?;
                *byte = *byte << 4 | d as u8;
            }
        }
        Some(Key::Token(token))
    }
}

/// `processorArchitecture`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Arch {
    Msil,
    X86,
    Amd64,
}

impl Arch {
    pub const fn text(self) -> &'static str {
        match self {
            Arch::Msil => "MSIL",
            Arch::X86 => "x86",
            Arch::Amd64 => "AMD64",
        }
    }
}

/// The folders of the cache and what is in them. `GAC` has the assemblies of
/// .NET 1.0 and 1.1, which know no architecture.
pub const FOLDERS: [(&str, Option<Arch>); 4] =
    [("GAC_32", Some(Arch::X86)), ("GAC_64", Some(Arch::Amd64)), ("GAC_MSIL", Some(Arch::Msil)), ("GAC", None)];

/// Which parts of a name [`Name::write`] writes: `ASM_DISPLAY_FLAGS`
/// (`fusion.h`).
pub mod part {
    pub const VERSION: u32 = 0x1;
    pub const CULTURE: u32 = 0x2;
    pub const PUBLIC_KEY_TOKEN: u32 = 0x4;
    pub const PROCESSOR_ARCHITECTURE: u32 = 0x20;
    pub const ALL: u32 = VERSION | CULTURE | PUBLIC_KEY_TOKEN | PROCESSOR_ARCHITECTURE;
}

/// A name with the parts of it that are said.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Name<'a> {
    pub simple: &'a [u16],
    pub version: Version,
    /// Empty for `neutral`.
    pub culture: Option<&'a [u16]>,
    pub key: Option<Key>,
    pub arch: Option<Arch>,
}

fn is(text: &[u16], ascii: &str) -> bool {
    text.len() == ascii.len()
        && text.iter().zip(ascii.bytes()).all(|(&u, b)| lower(u) == u16::from(b.to_ascii_lowercase()))
}

/// ASCII letters alone: names of more than that are compared as they are.
fn lower(u: u16) -> u16 {
    if (0x41..=0x5A).contains(&u) { u + 0x20 } else { u }
}

fn same(a: &[u16], b: &[u16]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(&a, &b)| lower(a) == lower(b))
}

fn trim(mut t: &[u16]) -> &[u16] {
    let blank = |u: &u16| matches!(u, 0x20 | 0x09);
    while let [first, rest @ ..] = t
        && blank(first)
    {
        t = rest;
    }
    while let [rest @ .., last] = t
        && blank(last)
    {
        t = rest;
    }
    t
}

fn number(t: &[u16]) -> Option<u16> {
    if t.is_empty() {
        return None;
    }
    t.iter().try_fold(0u16, |n, &u| {
        let d = u.checked_sub(0x30).filter(|&d| d < 10)?;
        n.checked_mul(10)?.checked_add(d)
    })
}

fn version(t: &[u16]) -> Option<Version> {
    let mut v = Version::default();
    let mut parts = t.split(|&u| u == 0x2E);
    for (slot, part) in v.iter_mut().zip(&mut parts) {
        *slot = Some(number(part)?);
    }
    parts.next().is_none().then_some(v)
}

fn arch(t: &[u16]) -> Option<Arch> {
    [Arch::Msil, Arch::X86, Arch::Amd64].into_iter().find(|a| is(t, a.text()))
}

impl<'a> Name<'a> {
    /// The name a display name says; `None` for a text that is none. A part it
    /// does not know (`Custom`, `Retargetable`) is passed over. A name with a
    /// quote or a backslash in it is refused: the escapes are not read.
    pub fn parse(text: &'a [u16]) -> Option<Name<'a>> {
        if text.iter().any(|&u| matches!(u, 0x22 | 0x5C)) {
            return None;
        }
        let mut parts = text.split(|&u| u == 0x2C).map(trim);
        let mut name = Name { simple: parts.next().filter(|n| !n.is_empty())?, ..Name::default() };
        for part in parts {
            let at = part.iter().position(|&u| u == 0x3D)?;
            let (what, value) = (trim(&part[..at]), trim(&part[at + 1..]));
            match () {
                () if is(what, "Version") => name.version = version(value)?,
                () if is(what, "Culture") || is(what, "Language") => {
                    name.culture = Some(if is(value, "neutral") { &[] } else { value });
                }
                () if is(what, "PublicKeyToken") => name.key = Some(Key::parse(value)?),
                () if is(what, "processorArchitecture") => name.arch = Some(arch(value)?),
                () => {}
            }
        }
        Some(name)
    }

    /// The display name with the [`part`]s asked for that are said.
    pub fn write<E>(&self, parts: u32, out: &mut impl FnMut(u16) -> Result<(), E>) -> Result<(), E> {
        self.simple.iter().try_for_each(|&u| out(u))?;
        if parts & part::VERSION != 0 && self.version[0].is_some() {
            ascii(", Version=", out)?;
            dotted(&self.version, out)?;
        }
        if let Some(culture) = self.culture.filter(|_| parts & part::CULTURE != 0) {
            ascii(", Culture=", out)?;
            if culture.is_empty() { ascii("neutral", out)? } else { culture.iter().try_for_each(|&u| out(u))? }
        }
        if let Some(key) = self.key.filter(|_| parts & part::PUBLIC_KEY_TOKEN != 0) {
            ascii(", PublicKeyToken=", out)?;
            match key {
                Key::None => ascii("null", out)?,
                Key::Token(t) => hex(&t, out)?,
            }
        }
        if let Some(arch) = self.arch.filter(|_| parts & part::PROCESSOR_ARCHITECTURE != 0) {
            ascii(", processorArchitecture=", out)?;
            ascii(arch.text(), out)?;
        }
        Ok(())
    }

    /// Have both the same simple name?
    pub fn is_named(&self, other: &Name) -> bool {
        same(self.simple, other.simple)
    }

    /// Is `other` an assembly that this name asks for? What is not said here
    /// asks for nothing.
    pub fn asks_for(&self, other: &Name) -> bool {
        self.is_named(other)
            && self.version.iter().zip(&other.version).all(|(a, b)| a.is_none() || a == b)
            && self.culture.is_none_or(|a| other.culture.is_some_and(|b| same(a, b)))
            && self.key.is_none_or(|a| other.key == Some(a))
            && self.arch.is_none_or(|a| other.arch == Some(a))
    }

    /// `<version>_<culture>_<token>`: the folder of an assembly in the folder
    /// of its name, which is in one of [`FOLDERS`]. A name that does not say
    /// all three has none.
    pub fn folder<E>(&self, out: &mut impl FnMut(u16) -> Result<(), E>) -> Result<bool, E> {
        let (Some(Key::Token(token)), Some(culture)) = (self.key, self.culture) else { return Ok(false) };
        if self.version.contains(&None) {
            return Ok(false);
        }
        dotted(&self.version, out)?;
        ascii("_", out)?;
        culture.iter().try_for_each(|&u| out(u))?;
        ascii("_", out)?;
        hex(&token, out)?;
        Ok(true)
    }

    /// The assembly whose folder is `folder`, in that of `simple`.
    pub fn of_folder(simple: &'a [u16], folder: &'a [u16], arch: Option<Arch>) -> Option<Name<'a>> {
        let mut parts = folder.split(|&u| u == 0x5F);
        let (v, culture, token) = (parts.next()?, parts.next()?, parts.next()?);
        let version = version(v).filter(|v| !v.contains(&None))?;
        let key = Key::parse(token).filter(|&k| k != Key::None)?;
        parts.next().is_none().then_some(Name { simple, version, culture: Some(culture), key: Some(key), arch })
    }
}

fn ascii<E>(text: &str, out: &mut impl FnMut(u16) -> Result<(), E>) -> Result<(), E> {
    text.bytes().try_for_each(|b| out(u16::from(b)))
}

fn hex<E>(token: &Token, out: &mut impl FnMut(u16) -> Result<(), E>) -> Result<(), E> {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    token.iter().flat_map(|b| [b >> 4, b & 15]).try_for_each(|d| out(u16::from(DIGITS[usize::from(d)])))
}

fn dotted<E>(version: &Version, out: &mut impl FnMut(u16) -> Result<(), E>) -> Result<(), E> {
    for (i, n) in version.iter().map_while(|n| *n).enumerate() {
        if i != 0 {
            ascii(".", out)?;
        }
        let mut place = 10_000;
        while place > 1 && n / place == 0 {
            place /= 10;
        }
        while place != 0 {
            out(0x30 + n / place % 10)?;
            place /= 10;
        }
    }
    Ok(())
}
