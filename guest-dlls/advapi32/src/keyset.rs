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
use alloc::vec::Vec;

use cng::capi::{self, Contexts, blob};
use guest_common::ptr::{GuestPtr, GuestSlice, addr_of};
use guest_common::sync::SpinLock;

use crate::engine::{self, Secret};
use crate::imports::{self as k, ProcessHeap};
use crate::{Sub, user};

type Units = Vec<u16, ProcessHeap>;

const HKCU: u64 = 0xFFFF_FFFF_8000_0001;
const HKLM: u64 = 0xFFFF_FFFF_8000_0002;
const USER_KEYS: &str = "Software\\Microsoft\\Cryptography\\UserKeys";
const MACHINE_KEYS: &str = "SOFTWARE\\Microsoft\\Cryptography\\MachineKeys";
const REG_BINARY: u32 = 3;
/// `MAX_PATH`: the longest container name, NUL included (Learn).
const MAX_NAME: usize = 260;

/// A context's container and pairs.
pub struct Set {
    /// `None` for a verification context.
    name: Option<Units>,
    machine: bool,
    pub silent: bool,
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

fn with<R>(ctx: u64, f: impl FnOnce(&mut Set) -> R) -> Result<R, u32> {
    let i = Contexts::slot(ctx).ok_or(capi::NTE_BAD_UID)?;
    SETS.with(|s| s[i].as_deref_mut().map(f)).ok_or(capi::NTE_BAD_UID)
}

/// A piece of a registry path.
#[derive(Clone, Copy)]
pub enum Part<'a> {
    Text(&'a str),
    Units(&'a [u16]),
}

use Part::{Text, Units as List};

/// The units of `parts` and a NUL.
pub fn units(parts: &[Part]) -> Option<Units> {
    let len = |p: &Part| match p {
        Text(s) => s.len(),
        List(u) => u.len(),
    };
    let n: usize = parts.iter().map(len).sum();
    let mut v = Vec::new_in(ProcessHeap::new());
    v.try_reserve_exact(n + 1).ok()?;
    for p in parts {
        match p {
            Text(s) => v.extend(s.bytes().map(u16::from)),
            List(u) => v.extend_from_slice(u),
        }
    }
    v.push(0);
    Some(v)
}

/// The container a `CryptAcquireContext` call names (its units, no NUL):
/// NULL is the user's name (Learn). `NTE_BAD_KEYSET_PARAM` for a name longer
/// than Learn allows, or with a `\`, which a registry key cannot have
/// (inferred).
pub fn name(container: u64) -> Result<Units, u32> {
    let mut v = Vec::new_in(ProcessHeap::new());
    v.try_reserve_exact(MAX_NAME).map_err(|_| capi::NTE_NO_MEMORY)?;
    if container == 0 {
        let mut buf = [0u16; user::UNLEN + 1];
        let n = user::name(&mut buf).ok_or(capi::NTE_BAD_KEYSET_PARAM)?;
        v.extend_from_slice(&buf[..n]);
    } else {
        for i in 0.. {
            match GuestPtr::<u16>::new(container).add(i).read() {
                0 => break,
                u if i + 1 >= MAX_NAME || u == b'\\' as u16 => return Err(capi::NTE_BAD_KEYSET_PARAM),
                u => v.push(u),
            }
        }
        if v.is_empty() {
            return name(0);
        }
    }
    Ok(v)
}

fn path(name: &[u16], machine: bool) -> Option<(u64, Units)> {
    let (root, base) = if machine { (HKLM, MACHINE_KEYS) } else { (HKCU, USER_KEYS) };
    Some((root, units(&[Text(base), Text("\\"), List(name)])?))
}

/// `KEY_READ` and `KEY_WRITE` with `KEY_WOW64_64KEY`: a 32-bit program's
/// containers are the 64-bit programs' (Windows' are files, inferred).
const KEY_READ: u32 = 0x20119;
const KEY_WRITE: u32 = 0x20106;
const WOW64_64KEY: u32 = 0x100;

fn open(name: &[u16], machine: bool, access: u32) -> Result<Sub, u32> {
    let (root, p) = path(name, machine).ok_or(capi::NTE_NO_MEMORY)?;
    let mut h = 0u64;
    match k::RegOpenKeyExW(root, p.as_ptr() as u64, 0, access, addr_of(&mut h)) {
        0 => Ok(Sub { h, owned: true }),
        2 | 3 => Err(capi::NTE_BAD_KEYSET),
        e => Err(e),
    }
}

/// Does the container exist?
pub fn exists(name: &[u16], machine: bool) -> Result<(), u32> {
    open(name, machine, KEY_READ).map(drop)
}

/// `CRYPT_NEWKEYSET`: `NTE_EXISTS` for one that is there.
pub fn create(name: &[u16], machine: bool) -> Result<(), u32> {
    let (root, p) = path(name, machine).ok_or(capi::NTE_NO_MEMORY)?;
    let (mut h, mut disposition) = (0u64, 0u32);
    let e =
        k::RegCreateKeyExW(root, p.as_ptr() as u64, 0, 0, 0, KEY_READ, 0, addr_of(&mut h), addr_of(&mut disposition));
    if e != 0 {
        return Err(e);
    }
    drop(Sub { h, owned: true });
    // REG_OPENED_EXISTING_KEY.
    if disposition == 2 { Err(capi::NTE_EXISTS) } else { Ok(()) }
}

/// `CRYPT_DELETEKEYSET`.
pub fn delete(name: &[u16], machine: bool) -> Result<(), u32> {
    let (root, p) = path(name, machine).ok_or(capi::NTE_NO_MEMORY)?;
    match k::RegDeleteKeyExW(root, p.as_ptr() as u64, WOW64_64KEY, 0) {
        0 => Ok(()),
        2 | 3 => Err(capi::NTE_BAD_KEYSET),
        e => Err(e),
    }
}

/// Give new context `ctx` its container (`None`: a verification context).
pub fn attach(ctx: u64, name: Option<Units>, machine: bool, silent: bool) -> Result<(), u32> {
    let set = Set { name, machine, silent, pairs: [None, None], exportable: [false; 2], cursor: 0 };
    let b = guest_common::try_box!(set, ProcessHeap::new()).map_err(|_| capi::NTE_NO_MEMORY)?;
    let i = Contexts::slot(ctx).ok_or(capi::NTE_BAD_UID)?;
    let old = SETS.with(|s| s[i].replace(b));
    drop(old);
    Ok(())
}

/// Take the set of a context that goes, under the contexts' lock: the slot
/// may be the next context's as soon as that lock is free. The caller drops
/// the set after it.
pub fn detach(ctx: u64) -> Option<Owned> {
    Contexts::slot(ctx).and_then(|i| SETS.with(|s| s[i].take()))
}

pub fn silent(ctx: u64) -> bool {
    with(ctx, |s| s.silent).unwrap_or(false)
}

/// The value name and index of a key spec.
fn slot(spec: u32) -> (usize, [u16; 10]) {
    let (i, s) = if spec == capi::AT_SIGNATURE { (1, "Signature") } else { (0, "Exchange") };
    let mut w = [0u16; 10];
    w.iter_mut().zip(s.bytes()).for_each(|(w, b)| *w = u16::from(b));
    (i, w)
}

fn copy_units(v: &[u16]) -> Option<Units> {
    let mut c = Vec::new_in(ProcessHeap::new());
    c.try_reserve_exact(v.len()).ok()?;
    c.extend_from_slice(v);
    Some(c)
}

/// The container's name (`None`: a verification context) and whether it is
/// the machine's.
pub fn named(ctx: u64) -> Result<(Option<Units>, bool), u32> {
    with(ctx, |s| (s.name.as_deref().map(copy_units), s.machine)).and_then(|(n, m)| match n {
        Some(None) => Err(capi::NTE_NO_MEMORY),
        Some(n) => Ok((n, m)),
        None => Ok((None, m)),
    })
}

/// The context's pair for `spec` as a `PRIVATEKEYBLOB`, and whether it may
/// be exported: `NTE_NO_KEY` when there is none (Learn).
pub fn pair(ctx: u64, spec: u32) -> Result<(Secret, bool), u32> {
    let (i, value) = slot(spec);
    let (name, machine) = named(ctx)?;
    let Some(name) = name else {
        let r = with(ctx, |s| s.pairs[i].as_deref().map(|b| (engine::copy(b), s.exportable[i])))?;
        return match r {
            Some((Some(b), e)) => Ok((b, e)),
            Some((None, _)) => Err(capi::NTE_NO_MEMORY),
            None => Err(capi::NTE_NO_KEY),
        };
    };
    let key = open(&name, machine, KEY_READ)?;
    let v = value.as_ptr() as u64;
    let (mut ty, mut size) = (0u32, 0u32);
    if k::RegQueryValueExW(key.h, v, 0, addr_of(&mut ty), 0, addr_of(&mut size)) != 0 || ty != REG_BINARY {
        return Err(capi::NTE_NO_KEY);
    }
    if size as usize > 4 * blob::MAX_BLOB {
        return Err(capi::NTE_BAD_KEYSET);
    }
    let mut stored = engine::secret(size as usize).ok_or(capi::NTE_NO_MEMORY)?;
    if k::RegQueryValueExW(key.h, v, 0, 0, stored.as_mut_ptr() as u64, addr_of(&mut size)) != 0 {
        return Err(capi::NTE_BAD_KEYSET);
    }
    let n = (size as usize).min(stored.len());
    // A value nobody can open, or that holds no private key, is a damaged
    // container.
    let open = engine::protect(&stored[..n], machine, true).ok_or(capi::NTE_BAD_KEYSET)?;
    let (flags, key) = open.split_first_chunk::<4>().ok_or(capi::NTE_BAD_KEYSET)?;
    if !blob::rsa(key).is_ok_and(|r| r.private) {
        return Err(capi::NTE_BAD_KEYSET);
    }
    Ok((engine::copy(key).ok_or(capi::NTE_NO_MEMORY)?, flags[0] & 1 != 0))
}

/// Make `blob` the context's pair for `spec`, replacing the one there.
pub fn set_pair(ctx: u64, spec: u32, key: &[u8], exportable: bool) -> Result<(), u32> {
    let (i, value) = slot(spec);
    let (name, machine) = named(ctx)?;
    let Some(name) = name else {
        let b = engine::copy(key).ok_or(capi::NTE_NO_MEMORY)?;
        let old = with(ctx, |s| {
            s.exportable[i] = exportable;
            s.pairs[i].replace(b)
        })?;
        drop(old);
        return Ok(());
    };
    let mut plain = engine::secret(4 + key.len()).ok_or(capi::NTE_NO_MEMORY)?;
    plain[0] = u8::from(exportable);
    plain[4..].copy_from_slice(key);
    let stored = engine::protect(&plain, machine, false).ok_or(capi::NTE_FAIL)?;
    let k2 = open(&name, machine, KEY_READ | KEY_WRITE)?;
    let e = k::RegSetValueExW(k2.h, value.as_ptr() as u64, 0, REG_BINARY, stored.as_ptr() as u64, stored.len() as u32);
    if e != 0 { Err(e) } else { Ok(()) }
}

/// `PP_DELETEKEY`: the pair of `spec` goes; `NTE_NO_KEY` when there is none.
pub fn delete_pair(ctx: u64, spec: u32) -> Result<(), u32> {
    let (i, value) = slot(spec);
    let (name, machine) = named(ctx)?;
    let Some(name) = name else {
        let old = with(ctx, |s| s.pairs[i].take())?;
        return old.map(drop).ok_or(capi::NTE_NO_KEY);
    };
    let k2 = open(&name, machine, KEY_WRITE)?;
    match k::RegDeleteValueW(k2.h, value.as_ptr() as u64) {
        0 => Ok(()),
        2 => Err(capi::NTE_NO_KEY),
        e => Err(e),
    }
}

/// `PP_ENUMCONTAINERS`: the name (units, no NUL) at the context's position
/// (the first with `first`), `ERROR_NO_MORE_ITEMS` past the last. The
/// position moves only with `advance`.
pub fn enumerate(ctx: u64, machine: bool, first: bool, advance: bool) -> Result<Units, u32> {
    let (at, own) = with(ctx, |s| {
        if first {
            s.cursor = 0;
        }
        (s.cursor, s.machine)
    })?;
    let (root, base) = if machine || own { (HKLM, MACHINE_KEYS) } else { (HKCU, USER_KEYS) };
    let p = units(&[Text(base)]).ok_or(capi::NTE_NO_MEMORY)?;
    let mut h = 0u64;
    if k::RegOpenKeyExW(root, p.as_ptr() as u64, 0, KEY_READ, addr_of(&mut h)) != 0 {
        return Err(capi::ERROR_NO_MORE_ITEMS);
    }
    let key = Sub { h, owned: true };
    let mut buf = [0u16; MAX_NAME];
    let mut n = buf.len() as u32;
    let e = k::RegEnumKeyExW(key.h, at, buf.as_mut_ptr() as u64, addr_of(&mut n), 0, 0, 0, 0);
    if e != 0 {
        return Err(e);
    }
    if advance {
        with(ctx, |s| s.cursor = at + 1)?;
    }
    copy_units(&buf[..(n as usize).min(MAX_NAME)]).ok_or(capi::NTE_NO_MEMORY)
}

// ---------------------------------------------------------------------------
// The default providers (Learn, `CryptSetProviderEx`).

const USER_DEFAULTS: &str = "Software\\Microsoft\\Cryptography\\Providers\\Type ";
const MACHINE_DEFAULTS: &str = "SOFTWARE\\Microsoft\\Cryptography\\Defaults\\Provider Types\\Type ";
const VALUE: [u16; 5] = [b'N' as u16, b'a' as u16, b'm' as u16, b'e' as u16, 0];

fn defaults(ptype: u32, machine: bool) -> Option<(u64, Units)> {
    let (root, base) = if machine { (HKLM, MACHINE_DEFAULTS) } else { (HKCU, USER_DEFAULTS) };
    let digits = [ptype / 100 % 10, ptype / 10 % 10, ptype % 10].map(|d| b'0' as u16 + d as u16);
    Some((root, units(&[Text(base), List(&digits)])?))
}

/// The default provider's name set for a type (units, no NUL), if any.
pub fn default(ptype: u32, machine: bool) -> Option<Units> {
    let (root, p) = defaults(ptype, machine)?;
    let mut h = 0u64;
    if k::RegOpenKeyExW(root, p.as_ptr() as u64, 0, KEY_READ, addr_of(&mut h)) != 0 {
        return None;
    }
    let key = Sub { h, owned: true };
    let mut buf = [0u16; MAX_NAME];
    let (mut ty, mut size) = (0u32, 2 * (MAX_NAME as u32 - 1));
    let e = k::RegQueryValueExW(
        key.h,
        VALUE.as_ptr() as u64,
        0,
        addr_of(&mut ty),
        buf.as_mut_ptr() as u64,
        addr_of(&mut size),
    );
    if e != 0 || ty != 1 {
        return None;
    }
    let n = buf.iter().position(|&u| u == 0)?;
    if n == 0 { None } else { copy_units(&buf[..n]) }
}

/// Set (`Some`) or delete a type's default provider.
pub fn set_default(ptype: u32, machine: bool, name: Option<u64>) -> Result<(), u32> {
    let (root, p) = defaults(ptype, machine).ok_or(capi::NTE_NO_MEMORY)?;
    let e = match name {
        Some(name) => {
            let mut h = 0u64;
            let e = k::RegCreateKeyExW(root, p.as_ptr() as u64, 0, 0, 0, KEY_WRITE, 0, addr_of(&mut h), 0);
            if e != 0 {
                return Err(e);
            }
            let key = Sub { h, owned: true };
            let n = guest_common::ptr::wide_str(GuestPtr::new(name)).len();
            if n >= MAX_NAME {
                return Err(capi::ERROR_INVALID_PARAMETER);
            }
            // Copied first: the size is the copy's.
            let mut buf = [0u16; MAX_NAME];
            GuestSlice::new(GuestPtr::<u16>::new(name), n).read_into(&mut buf[..n]);
            k::RegSetValueExW(key.h, VALUE.as_ptr() as u64, 0, 1, buf.as_ptr() as u64, 2 * (n as u32 + 1))
        }
        None => match k::RegDeleteKeyExW(root, p.as_ptr() as u64, WOW64_64KEY, 0) {
            2 | 3 => 0,
            e => e,
        },
    };
    if e != 0 { Err(e) } else { Ok(()) }
}
