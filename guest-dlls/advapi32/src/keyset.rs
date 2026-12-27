//! The CryptoAPI's key containers (M11, D1309).
//!
//! A container is a registry key of the prefix,
//! `HKCU\Software\Microsoft\Cryptography\UserKeys\<name>`, or
//! `HKLM\SOFTWARE\Microsoft\Cryptography\MachineKeys\<name>` with
//! `CRYPT_MACHINE_KEYSET`, with the values `Signature` and `Exchange`: a
//! DWORD of flags and the `PRIVATEKEYBLOB`, protected by crypt32's
//! `CryptProtectData` (D959). Windows keeps them in files under the profile;
//! no documented function shows where. The protection is only as good as
//! DPAPI's in the prefix: whoever can read the prefix can read the keys
//! (D959, D1309).
//!
//! A verification context's pairs are in memory only and end with it.

use alloc::boxed::Box;
use core::cell::Cell;
use core::ops::Deref;

use cng::capi::{self, Contexts, blob};
use guest_common::sync::SpinLock;

use crate::engine::{self, Secret};
use crate::error::{self, Win32};
use crate::handle::{HCryptProv, HKey};
use crate::imports::ProcessHeap;
use crate::store::{self, Key, Part, REG_BINARY, REG_SZ, Units};
use crate::user;

const USER_KEYS: &str = "Software\\Microsoft\\Cryptography\\UserKeys";
const MACHINE_KEYS: &str = "SOFTWARE\\Microsoft\\Cryptography\\MachineKeys";
/// `MAX_PATH`: the longest container name, NUL included (Learn).
const MAX_NAME: usize = 260;

/// The longest container name, without its NUL.
pub const LONGEST: usize = MAX_NAME - 1;

/// A container's name, by value: it is copied under a lock, where no memory
/// is allocated.
#[derive(Clone, Copy)]
pub struct Name {
    units: [u16; LONGEST],
    len: usize,
}

impl Name {
    fn new(name: &[u16]) -> Result<Name, Win32> {
        let mut n = Name { units: [0; LONGEST], len: name.len() };
        n.units.get_mut(..name.len()).ok_or(error::NTE_BAD_KEYSET_PARAM)?.copy_from_slice(name);
        Ok(n)
    }
}

impl Deref for Name {
    type Target = [u16];

    fn deref(&self) -> &[u16] {
        &self.units[..self.len]
    }
}

/// A context's container and pairs.
pub struct Set {
    /// `None` for a verification context.
    name: Option<Name>,
    machine: bool,
    silent: bool,
    /// The verification context's own pairs, by [`slot`].
    pairs: [Option<Secret>; 2],
    exportable: [bool; 2],
    /// `PP_ENUMCONTAINERS`' position.
    cursor: u32,
}

type Owned = Box<Set, ProcessHeap>;

/// The containers of the live contexts, by context slot. Taken after the
/// contexts' lock when both are held.
static SETS: SpinLock<[Option<Owned>; capi::SLOTS]> = SpinLock::new([const { None }; capi::SLOTS]);

/// The context's place in crates/cng's table.
fn index(ctx: HCryptProv) -> Option<usize> {
    Contexts::slot(ctx.wide()) // raw-address: the key in that table
}

fn with<R>(ctx: HCryptProv, f: impl FnOnce(&mut Set) -> R) -> Result<R, Win32> {
    let i = index(ctx).ok_or(error::NTE_BAD_UID)?;
    SETS.with(|s| s[i].as_deref_mut().map(f)).ok_or(error::NTE_BAD_UID)
}

/// The container a `CryptAcquireContext` call names (its units, no NUL):
/// NULL or an empty name is the user's name (Learn).
pub fn name(container: Option<Units>) -> Result<Units, Win32> {
    match container.filter(|c| !c.is_empty()) {
        Some(c) => Ok(c),
        None => {
            let mut buf = [0u16; user::UNLEN + 1];
            let n = user::name(&mut buf).ok_or(error::NTE_BAD_KEYSET_PARAM)?;
            store::copy_units(&buf[..n]).map_err(no_memory)
        }
    }
}

/// The CryptoAPI's own error for a lack of memory.
fn no_memory(e: Win32) -> Win32 {
    if e == Win32::NOT_ENOUGH_MEMORY { error::NTE_NO_MEMORY } else { e }
}

/// The error for a container whose key is not there.
fn no_keyset(e: Win32) -> Win32 {
    match e {
        Win32::FILE_NOT_FOUND | Win32::PATH_NOT_FOUND => error::NTE_BAD_KEYSET,
        e => no_memory(e),
    }
}

/// Where the containers are: under a root, a path.
fn place(machine: bool) -> (HKey, &'static str) {
    if machine { (HKey::LOCAL_MACHINE, MACHINE_KEYS) } else { (HKey::CURRENT_USER, USER_KEYS) }
}

/// A backslash of a container's name, which Windows allows (native run
/// 52146788941, D1421) and a registry key cannot have: a private use character
/// stands for it in the key's name.
const SLASHES: (u16, u16) = (b'\\' as u16, 0xF05C);

/// The name of the container's key.
fn stored(name: &[u16]) -> Result<Name, Win32> {
    let mut n = Name::new(name)?;
    n.units.iter_mut().filter(|u| **u == SLASHES.0).for_each(|u| *u = SLASHES.1);
    Ok(n)
}

/// A 32-bit program's containers are the 64-bit programs' (Windows' are
/// files, inferred): [`Key`] has the 64-bit view.
fn open(name: &[u16], machine: bool, write: bool) -> Result<Key, Win32> {
    let (root, base) = place(machine);
    Key::open(root, &[Part::Text(base), Part::Text("\\"), Part::Units(&stored(name)?)], write).map_err(no_keyset)
}

/// Does the container exist?
pub fn exists(name: &[u16], machine: bool) -> Result<(), Win32> {
    open(name, machine, false).map(drop)
}

/// `CRYPT_NEWKEYSET`: `NTE_EXISTS` for one that is there.
pub fn create(name: &[u16], machine: bool) -> Result<(), Win32> {
    let (root, base) = place(machine);
    let (_, made) =
        Key::create(root, &[Part::Text(base), Part::Text("\\"), Part::Units(&stored(name)?)]).map_err(no_memory)?;
    if made { Ok(()) } else { Err(error::NTE_EXISTS) }
}

/// `CRYPT_DELETEKEYSET`.
pub fn delete(name: &[u16], machine: bool) -> Result<(), Win32> {
    let (root, base) = place(machine);
    store::delete_key(root, &[Part::Text(base), Part::Text("\\"), Part::Units(&stored(name)?)]).map_err(no_keyset)
}

/// Give new context `ctx` its container (`None`: a verification context).
pub fn attach(ctx: HCryptProv, name: Option<&[u16]>, machine: bool, silent: bool) -> Result<(), Win32> {
    let name = name.map(Name::new).transpose()?;
    let set = Set { name, machine, silent, pairs: [None, None], exportable: [false; 2], cursor: 0 };
    let b = guest_common::try_box!(set, ProcessHeap::new()).map_err(|_| error::NTE_NO_MEMORY)?;
    let i = index(ctx).ok_or(error::NTE_BAD_UID)?;
    let old = SETS.with(|s| s[i].replace(b));
    drop(old);
    Ok(())
}

/// Take the set of a context that goes, under the contexts' lock: the slot
/// may be the next context's as soon as that lock is free. The caller drops
/// the set after it.
pub fn detach(ctx: HCryptProv) -> Option<Owned> {
    index(ctx).and_then(|i| SETS.with(|s| s[i].take()))
}

pub fn silent(ctx: HCryptProv) -> bool {
    with(ctx, |s| s.silent).unwrap_or(false)
}

/// The index and value name of a key spec.
fn slot(spec: u32) -> (usize, &'static str) {
    if spec == capi::AT_SIGNATURE { (1, "Signature") } else { (0, "Exchange") }
}

/// The container's name (`None`: a verification context) and whether it is
/// the machine's.
pub fn named(ctx: HCryptProv) -> Result<(Option<Name>, bool), Win32> {
    with(ctx, |s| (s.name, s.machine))
}

/// The context's pair for `spec` as a `PRIVATEKEYBLOB`, and whether it may
/// be exported: `NTE_NO_KEY` when there is none (Learn).
pub fn pair(ctx: HCryptProv, spec: u32) -> Result<(Secret, bool), Win32> {
    let (i, value) = slot(spec);
    let (name, machine) = named(ctx)?;
    let Some(name) = name else {
        let exportable = Cell::new(false);
        let blob = engine::copy_held(|copy| {
            with(ctx, |s| {
                exportable.set(s.exportable[i]);
                s.pairs[i].as_deref().map(copy)
            })?
            .ok_or(error::NTE_NO_KEY)
        })?;
        return Ok((blob, exportable.get()));
    };
    // Read whole, however long another thread or process has made it
    // meanwhile (D1421).
    let stored = match open(&name, machine, false)?.read(value) {
        Ok((REG_BINARY, v)) => v,
        Ok(_) | Err(Win32::FILE_NOT_FOUND) => return Err(error::NTE_NO_KEY),
        Err(Win32::NOT_ENOUGH_MEMORY) => return Err(error::NTE_NO_MEMORY),
        Err(_) => return Err(error::NTE_BAD_KEYSET),
    };
    // A value nobody can open, or that holds no private key, is a damaged
    // container.
    let open = engine::protect(&stored, machine, true).ok_or(error::NTE_BAD_KEYSET)?;
    let (flags, key) = open.split_first_chunk::<4>().ok_or(error::NTE_BAD_KEYSET)?;
    if !blob::rsa(key).is_ok_and(|r| r.private) {
        return Err(error::NTE_BAD_KEYSET);
    }
    Ok((engine::copy(key).ok_or(error::NTE_NO_MEMORY)?, flags[0] & 1 != 0))
}

/// Make `blob` the context's pair for `spec`, replacing the one there.
pub fn set_pair(ctx: HCryptProv, spec: u32, key: &[u8], exportable: bool) -> Result<(), Win32> {
    let (i, value) = slot(spec);
    let (name, machine) = named(ctx)?;
    let Some(name) = name else {
        let b = engine::copy(key).ok_or(error::NTE_NO_MEMORY)?;
        let old = with(ctx, |s| {
            s.exportable[i] = exportable;
            s.pairs[i].replace(b)
        })?;
        drop(old);
        return Ok(());
    };
    let mut plain = engine::secret(4 + key.len()).ok_or(error::NTE_NO_MEMORY)?;
    plain[0] = u8::from(exportable);
    plain[4..].copy_from_slice(key);
    let stored = engine::protect(&plain, machine, false).ok_or(error::NTE_FAIL)?;
    open(&name, machine, true)?.set(value, REG_BINARY, &stored)
}

/// `PP_DELETEKEY`: the pair of `spec` goes; `NTE_NO_KEY` when there is none.
pub fn delete_pair(ctx: HCryptProv, spec: u32) -> Result<(), Win32> {
    let (i, value) = slot(spec);
    let (name, machine) = named(ctx)?;
    let Some(name) = name else {
        let old = with(ctx, |s| s.pairs[i].take())?;
        return old.map(drop).ok_or(error::NTE_NO_KEY);
    };
    open(&name, machine, true)?
        .delete(value)
        .map_err(|e| if e == Win32::FILE_NOT_FOUND { error::NTE_NO_KEY } else { e })
}

/// Where `PP_ENUMCONTAINERS` is in a list of containers.
pub struct Position {
    ctx: HCryptProv,
    at: u32,
}

impl Position {
    /// The next call answers the next container.
    pub fn advance(self) -> Result<(), Win32> {
        with(self.ctx, |s| s.cursor = self.at + 1)
    }
}

/// `PP_ENUMCONTAINERS`: the name (units, no NUL) at the context's position
/// (the first with `first`), `ERROR_NO_MORE_ITEMS` past the last.
pub fn enumerate(ctx: HCryptProv, machine: bool, first: bool) -> Result<(Units, Position), Win32> {
    let (at, own) = with(ctx, |s| {
        if first {
            s.cursor = 0;
        }
        (s.cursor, s.machine)
    })?;
    let (root, base) = place(machine || own);
    let key = Key::open(root, &[Part::Text(base)], false).map_err(|_| Win32::NO_MORE_ITEMS)?;
    let mut name = key.child(at).map_err(no_memory)?;
    name.iter_mut().filter(|u| **u == SLASHES.1).for_each(|u| *u = SLASHES.0);
    Ok((name, Position { ctx, at }))
}

// ---------------------------------------------------------------------------
// The default providers (Learn, `CryptSetProviderEx`).

const USER_DEFAULTS: &str = "Software\\Microsoft\\Cryptography\\Providers\\Type ";
const MACHINE_DEFAULTS: &str = "SOFTWARE\\Microsoft\\Cryptography\\Defaults\\Provider Types\\Type ";

/// Run `f` on the root and the path of a type's default provider.
fn defaults<R>(ptype: u32, machine: bool, f: impl FnOnce(HKey, &[Part]) -> R) -> R {
    let (root, base) =
        if machine { (HKey::LOCAL_MACHINE, MACHINE_DEFAULTS) } else { (HKey::CURRENT_USER, USER_DEFAULTS) };
    let digits = [ptype / 100 % 10, ptype / 10 % 10, ptype % 10].map(|d| u16::from(b'0') + d as u16);
    f(root, &[Part::Text(base), Part::Units(&digits)])
}

/// The default provider's name set for a type (units, no NUL), if any: the
/// computer's, or with `user` the user's before it.
pub fn default(ptype: u32, user: bool) -> Result<Option<Units>, Win32> {
    let set = |machine| match defaults(ptype, machine, |root, path| Key::open(root, path, false)) {
        Ok(key) => Ok(key.text("Name", &[REG_SZ])?.filter(|n| !n.is_empty() && n.len() < MAX_NAME)),
        Err(Win32::NOT_ENOUGH_MEMORY) => Err(Win32::NOT_ENOUGH_MEMORY),
        Err(_) => Ok(None),
    };
    let own = if user { set(false)? } else { None };
    if own.is_some() { Ok(own) } else { set(true) }
}

/// Set (`Some`) or delete a type's default provider.
pub fn set_default(ptype: u32, machine: bool, name: Option<&[u16]>) -> Result<(), Win32> {
    let Some(name) = name else {
        return match defaults(ptype, machine, store::delete_key) {
            Err(Win32::FILE_NOT_FOUND | Win32::PATH_NOT_FOUND) => Ok(()),
            r => r.map_err(no_memory),
        };
    };
    let (key, _) = defaults(ptype, machine, Key::create).map_err(no_memory)?;
    key.set_text("Name", REG_SZ, name)
}
