//! The stored credentials: one registry value each.

use alloc::vec::Vec;

use rtl::credential::{self as rules, Credential, Server, Text};

use super::{Given, INVALID_FLAGS, NOT_FOUND, copy, record};
use crate::engine;
use crate::error::Win32;
use crate::exclusive::Exclusive;
use crate::handle::HKey;
use crate::imports::{self as k, ProcessHeap};
use crate::ptr::GuestPtr;
use crate::store::{self, Bytes, Key, Part, REG_BINARY};

const HKCU: HKey = HKey::CURRENT_USER;
const ROOT: &str = "Software\\minwine\\Credentials";
const VALUE: &str = "Data";

/// Where a record is, below [`ROOT`].
#[derive(Clone, Copy, PartialEq, Eq)]
enum Place {
    /// The credentials that stay.
    Stored,
    /// Those of the session, in volatile keys.
    Session,
    /// The servers' names that `CredReadDomainCredentials` caches, in volatile
    /// keys too.
    Targets,
}

impl Place {
    fn below(self) -> &'static str {
        match self {
            Place::Stored => "\\Stored",
            Place::Session => "\\Session",
            Place::Targets => "\\Targets",
        }
    }

    /// Run `f` with the key of the credential `ty`, `target`: names may be
    /// longer than a registry key's and hold any character, so the key's name is
    /// a hash.
    fn at<T>(self, ty: u32, target: Text, f: impl FnOnce(&[Part]) -> T) -> Result<T, Win32> {
        let mut name = store::new_units();
        name.try_reserve_exact(1 + target.units().len()).map_err(|_| Win32::NOT_ENOUGH_MEMORY)?;
        name.push(ty as u16);
        name.extend(target.units());
        let hash = store::hashed(&name).ok_or(Win32::NOT_ENOUGH_MEMORY)?;
        Ok(f(&[Part::Text(ROOT), Part::Text(self.below()), Part::Text("\\"), Part::Units(&hash)]))
    }

    /// The key's value, `None` for one that is not there.
    fn read(self, ty: u32, target: Text) -> Result<Option<Bytes>, Win32> {
        match self.at(ty, target, |path| Key::open(HKCU, path, false))? {
            Ok(k) => k.binary(VALUE)?.ok_or(Win32::INVALID_DATA).map(Some),
            Err(Win32::FILE_NOT_FOUND | Win32::PATH_NOT_FOUND) => Ok(None),
            Err(e) => Err(e),
        }
    }

    fn write(self, ty: u32, target: Text, b: &[u8]) -> Result<(), Win32> {
        // The key above a volatile one must not be volatile itself.
        Key::create(HKCU, &[Part::Text(ROOT)])?;
        let key = self.at(ty, target, |path| match self {
            Place::Stored => Key::create(HKCU, path).map(|k| k.0),
            Place::Session | Place::Targets => Key::create_volatile(HKCU, path),
        })??;
        key.set(VALUE, REG_BINARY, b)
    }

    /// Was there one?
    fn delete(self, ty: u32, target: Text) -> Result<bool, Win32> {
        match self.at(ty, target, |path| store::delete_tree(HKCU, path))? {
            Ok(()) => Ok(true),
            Err(Win32::FILE_NOT_FOUND | Win32::PATH_NOT_FOUND) => Ok(false),
            Err(e) => Err(e),
        }
    }
}

/// The type of a cached server's key: no credential has it.
const NO_TYPE: u32 = 0;

/// Records of credentials, each one that [`Credential::parse`] takes.
pub type Records = Vec<Bytes, ProcessHeap>;

/// The credentials of `records`.
pub fn all(records: &Records) -> impl Iterator<Item = Credential<'_>> + Clone {
    records.iter().filter_map(|b| Credential::parse(b))
}

/// The credentials, locked: see [`Exclusive`] for what must not happen
/// meanwhile.
pub struct Vault(#[expect(dead_code, reason = "held until it drops")] Exclusive);

impl Vault {
    pub fn lock() -> Result<Vault, Win32> {
        Exclusive::lock().map(Vault)
    }

    /// The record of a credential.
    pub fn load(&self, ty: u32, target: Text) -> Result<Bytes, Win32> {
        for place in [Place::Session, Place::Stored] {
            if let Some(b) = place.read(ty, target)? {
                let is_it = Credential::parse(&b).is_some_and(|c| c.ty == ty && c.target.is(target));
                return if is_it { Ok(b) } else { Err(Win32::INVALID_DATA) };
            }
        }
        Err(NOT_FOUND)
    }

    pub fn delete(&self, ty: u32, target: Text) -> Result<(), Win32> {
        let gone = [Place::Session.delete(ty, target)?, Place::Stored.delete(ty, target)?];
        if gone.contains(&true) { Ok(()) } else { Err(NOT_FOUND) }
    }

    /// The records of all credentials. One that nobody can read is logged and
    /// left out.
    pub fn records(&self) -> Result<Records, Win32> {
        let mut v = Vec::new_in(ProcessHeap::new());
        for place in [Place::Session, Place::Stored] {
            let root = match Key::open(HKCU, &[Part::Text(ROOT), Part::Text(place.below())], false) {
                Ok(k) => k,
                Err(Win32::FILE_NOT_FOUND | Win32::PATH_NOT_FOUND) => continue,
                Err(e) => return Err(e),
            };
            for i in 0.. {
                let name = match root.child(i) {
                    Err(Win32::NO_MORE_ITEMS) => break,
                    name => name?,
                };
                let path = [Part::Text(ROOT), Part::Text(place.below()), Part::Text("\\"), Part::Units(&name)];
                let b = match Key::open(HKCU, &path, false) {
                    Ok(k) => k.binary(VALUE)?,
                    Err(Win32::NOT_ENOUGH_MEMORY) => return Err(Win32::NOT_ENOUGH_MEMORY),
                    Err(_) => None,
                };
                match b.filter(|b| Credential::parse(b).is_some()) {
                    Some(b) => {
                        v.try_reserve(1).map_err(|_| Win32::NOT_ENOUGH_MEMORY)?;
                        v.push(b);
                    }
                    None => guest_common::log::log(&[b"a stored credential cannot be read and is left out"]),
                }
            }
        }
        Ok(v)
    }

    /// Keep a server's names for `CredGetTargetInfo`, under each name a program
    /// may ask with.
    pub fn cache(&self, b: &[u8], s: &Server) -> Result<(), Win32> {
        for name in [s.target, s.dns_server, s.netbios_server].into_iter().flatten().filter(|n| !n.0.is_empty()) {
            Place::Targets.write(NO_TYPE, name, b)?;
        }
        Ok(())
    }

    /// The names that were kept for `target`.
    pub fn cached(&self, target: Text) -> Result<Bytes, Win32> {
        Place::Targets.read(NO_TYPE, target)?.ok_or(NOT_FOUND)
    }
}

/// Write a credential over the one of its name and type.
pub fn save(g: &Given, flags: u32) -> Result<(), Win32> {
    /// `CRED_PRESERVE_CREDENTIAL_BLOB`.
    const PRESERVE_BLOB: u32 = 1;
    if flags & !PRESERVE_BLOB != 0 {
        return Err(INVALID_FLAGS);
    }
    let mut c = g.view();
    c.check().map_err(Win32)?;
    let keep = flags & PRESERVE_BLOB != 0;
    if keep && !c.blob.is_empty() {
        return Err(Win32::INVALID_PARAMETER);
    }
    let mut sealed = if c.blob.is_empty() || c.ty == rules::ty::DOMAIN_CERTIFICATE {
        store::new_bytes()
    } else {
        copy(&engine::protect(c.blob, false, false).ok_or(Win32::INVALID_DATA)?)?
    };
    let vault = Vault::lock()?;
    if keep {
        let old = vault.load(c.ty, c.target)?;
        sealed = copy(Credential::parse(&old).ok_or(Win32::INVALID_DATA)?.blob)?;
    }
    c.blob = &sealed;
    c.flags &= !rules::PROMPT_NOW;
    k::GetSystemTimeAsFileTime(GuestPtr::of(&mut c.written).cast());
    let b = record(|out| c.put(out))?;
    let session = c.persist == rules::PERSIST_SESSION;
    let (here, there) = if session { (Place::Session, Place::Stored) } else { (Place::Stored, Place::Session) };
    here.write(c.ty, c.target, &b)?;
    there.delete(c.ty, c.target).map(drop)
}
