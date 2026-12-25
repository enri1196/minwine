//! Shared assemblies that installers put into the side-by-side store
//! (D1195): the names of their files, and the resolution of a request to
//! one of them through its publisher policy.
//!
//! An entry is `<arch>_<name>_<token>_<a.b.c.d>_none_<16 hex digits>`, in
//! lower case. Its manifest is `Manifests\<entry>.manifest` in [`ROOT`]
//! and its files are in the directory `<entry>`; a publisher policy is an
//! entry whose name starts with `policy.<a>.<b>.`, with a manifest alone.
//! The last field is Windows' own hash of the identity, whose definition is
//! not documented: [`entry_name`] writes a value of minwine's, and
//! [`resolve`] accepts any.

use crate::Error;
use crate::compile::Ident;
use crate::schema::{self, Identity, Visitor};
use crate::xml;

/// The store. Its manifests are in [`crate::store::DIR`].
pub const ROOT: &str = r"C:\Windows\WinSxS";

const SUFFIX: &str = ".manifest";

/// The longest entry name with its suffix: a file name's 255 characters.
const NAME_MAX: usize = 255;

/// A name being built, lower-cased.
#[derive(Clone, Copy, Debug)]
pub struct Name {
    b: [u8; NAME_MAX],
    n: usize,
}

impl Name {
    const fn new() -> Name {
        Name { b: [0; NAME_MAX], n: 0 }
    }

    pub fn as_str(&self) -> &str {
        core::str::from_utf8(&self.b[..self.n]).unwrap_or("")
    }

    fn push(&mut self, s: &str) -> Option<()> {
        self.b.get_mut(self.n..self.n + s.len())?.copy_from_slice(s.as_bytes());
        self.b[self.n..self.n + s.len()].make_ascii_lowercase();
        self.n += s.len();
        Some(())
    }

    fn push_number(&mut self, mut x: u16) -> Option<()> {
        let mut t = [0u8; 5];
        let mut at = t.len();
        loop {
            at -= 1;
            t[at] = b'0' + (x % 10) as u8;
            x /= 10;
            if x == 0 {
                break;
            }
        }
        self.push(core::str::from_utf8(&t[at..]).ok()?)
    }

    /// The parts of `v`, joined with dots.
    fn push_version(&mut self, v: &[u16]) -> Option<()> {
        for (i, &x) in v.iter().enumerate() {
            if i > 0 {
                self.push(".")?;
            }
            self.push_number(x)?;
        }
        Some(())
    }

    /// The hash field of what is in the name so far: FNV-1a, minwine's own
    /// choice.
    fn push_hash(&mut self) -> Option<()> {
        let hash = self.b[..self.n]
            .iter()
            .fold(0xcbf2_9ce4_8422_2325u64, |h, &c| (h ^ u64::from(c)).wrapping_mul(0x100_0000_01b3));
        let mut t = [0u8; 16];
        for (i, d) in t.iter_mut().enumerate() {
            *d = b"0123456789abcdef"[(hash >> (60 - 4 * i)) as usize & 15];
        }
        self.push(core::str::from_utf8(&t).ok()?)
    }
}

/// Whether `s` can be a part of an entry's name.
fn is_part(s: &str) -> bool {
    !s.is_empty() && !s.bytes().any(|c| c < b' ' || br#"\/:*?"<>|"#.contains(&c))
}

/// `<arch>_[policy.<a>.<b>.]<name>_<token>_`.
fn prefix(arch: &str, policy: Option<[u16; 2]>, name: &str, token: &str) -> Option<Name> {
    let mut p = Name::new();
    p.push(arch)?;
    p.push("_")?;
    if let Some(v) = policy {
        p.push("policy.")?;
        p.push_version(&v)?;
        p.push(".")?;
    }
    p.push(name)?;
    p.push("_")?;
    p.push(token)?;
    p.push("_")?;
    Some(p)
}

/// The entry an installer writes for a shared assembly or a publisher
/// policy; `None` when its identity cannot name one.
pub fn entry_name(arch: &str, name: &str, token: &str, version: [u16; 4]) -> Option<Name> {
    if ![arch, name, token].into_iter().all(is_part) {
        return None;
    }
    let mut p = prefix(arch, None, name, token)?;
    p.push_version(&version)?;
    p.push("_none_")?;
    p.push_hash()?;
    // Room for the manifest's suffix.
    (p.n + SUFFIX.len() <= NAME_MAX).then_some(p)
}

/// The version of the manifest file `file` when it is an entry with
/// `prefix`.
fn version_of(file: &str, prefix: &str) -> Option<[u16; 4]> {
    let rest = |s: &str, p: &str| -> Option<usize> { s.get(..p.len())?.eq_ignore_ascii_case(p).then_some(p.len()) };
    let tail = &file[rest(file, prefix)?..];
    let (version, tail) = tail.split_once('_')?;
    let hash = &tail[rest(tail, "none_")?..];
    let hash =
        hash.get(..16).filter(|h| h.bytes().all(|c| c.is_ascii_hexdigit()) && hash[16..].eq_ignore_ascii_case(SUFFIX));
    hash.and_then(|_| schema::parse_version(version))
}

/// The files of [`crate::store::DIR`].
pub trait Store {
    /// Call `f` with the name of each file whose name starts with `prefix`,
    /// in any letter case (others may be passed too).
    fn list(&mut self, prefix: &str, f: &mut dyn FnMut(&str));
    /// Call `f` with the decoded text of the file `name`; an error when it
    /// cannot be read.
    fn text(&mut self, name: &str, f: &mut dyn FnMut(&str) -> Result<(), Error>) -> Result<(), Error>;
}

/// The newest entry with `prefix`, or the one of `exact`.
fn find(s: &mut dyn Store, prefix: &Name, exact: Option<[u16; 4]>) -> Option<Name> {
    let mut best: Option<([u16; 4], Name)> = None;
    s.list(prefix.as_str(), &mut |file| {
        let Some(v) = version_of(file, prefix.as_str()) else { return };
        if exact.is_some_and(|e| e != v) || best.is_some_and(|(b, _)| b >= v) {
            return;
        }
        let mut name = Name::new();
        if name.push(file).is_some() {
            best = Some((v, name));
        }
    });
    best.map(|(_, n)| n)
}

/// The version a policy's `bindingRedirect`s give a request.
struct Redirect<'i> {
    id: &'i Ident,
    asked: [u16; 4],
    to: Option<[u16; 4]>,
}

impl<'a> Visitor<'a> for Redirect<'_> {
    fn binding_redirect(&mut self, id: &Identity<'a>, old: &'a str, new: &'a str) -> Result<(), Error> {
        let (low, high) = old.split_once('-').unwrap_or((old, old));
        let (Some(low), Some(high), Some(new)) =
            (schema::parse_version(low), schema::parse_version(high), schema::parse_version(new))
        else {
            return Ok(());
        };
        if self.to.is_none()
            && xml::value_is(id.name, self.id.name.as_str(), true)
            && xml::value_is(id.token, self.id.token.as_str(), true)
            && (low..=high).contains(&self.asked)
        {
            self.to = Some(new);
        }
        Ok(())
    }
}

/// The manifest file of the installed assembly that a process of
/// architecture `arch` gets for `id`: the version its newest publisher
/// policy redirects to, or else exactly the one asked for.
pub fn resolve(s: &mut dyn Store, id: &Ident, arch: &str) -> Result<Option<Name>, Error> {
    let (name, token) = (id.name.as_str(), id.token.as_str());
    let Some(asked) = id.version.filter(|_| id.is_neutral_for(arch) && is_part(name) && is_part(token)) else {
        return Ok(None);
    };
    let mut version = asked;
    if let Some(policy) = prefix(arch, Some([asked[0], asked[1]]), name, token)
        && let Some(file) = find(s, &policy, None)
    {
        let mut r = Redirect { id, asked, to: None };
        s.text(file.as_str(), &mut |t| schema::parse(t, &mut r))?;
        version = r.to.unwrap_or(asked);
    }
    Ok(prefix(arch, None, name, token).and_then(|p| find(s, &p, Some(version))))
}

/// The entry of a manifest file [`resolve`] found: the directory in
/// [`ROOT`] of its files.
pub fn entry_of(manifest: &str) -> &str {
    let n = manifest.len().saturating_sub(SUFFIX.len());
    match manifest.get(n..) {
        Some(s) if s.eq_ignore_ascii_case(SUFFIX) => &manifest[..n],
        _ => manifest,
    }
}
