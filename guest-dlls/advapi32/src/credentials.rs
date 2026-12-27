//! The credential functions (M11, D1308), `wincred.h`. minwine has no
//! credential manager process: the functions keep the user's credentials
//! themselves, in the prefix's registry under
//! `HKCU\Software\minwine\Credentials`.
//!
//! **What is stored, and how.** Each credential is one value. Its secret (the
//! credential blob) is encrypted by the prefix's own DPAPI, whose keys lie in
//! the same prefix: that is no protection from someone who can read the
//! prefix. Names, comments and attributes are in clear text. A PIN of a
//! certificate credential is not stored. Nothing here reaches the host's
//! keyring.
//!
//! A credential of `CRED_PERSIST_SESSION` is in a volatile key: it goes when
//! the computer starts again, not when the user logs off (`limit
//! credentials-session`).
//!
//! What a function gives is one `LocalAlloc` block, for `CredFree`. The
//! program's structures are copied before the stored credentials are looked at,
//! and those are read and written under one lock (`vault`, D1421).

use nt_types::abi::{Credential as Raw, CredentialAttribute};
use nt_types::{Ptr, wide};
use rtl::credential::{self as rules, Attribute, Attributes, Credential, Text};

use crate::engine::{self, Secret};
use crate::error::{Win32, done, fail};
use crate::imports::{LocalBlock, ProcessHeap};
use crate::ptr::{self, GuestPtr, GuestSlice};
use crate::store::{self, Bytes, Pack, Units};

mod domain;
mod marshal;
mod vault;

use vault::{Vault, all};

const INVALID_FLAGS: Win32 = Win32(rules::ERROR_INVALID_FLAGS);
const NOT_FOUND: Win32 = Win32(rules::ERROR_NOT_FOUND);

// ---------------------------------------------------------------------------
// The program's structures.

fn not_null<T>(p: GuestPtr<T>) -> Result<(), Win32> {
    if p.is_null() { Err(Win32::INVALID_PARAMETER) } else { Ok(()) }
}

/// What `put` writes.
fn record(put: impl FnOnce(&mut dyn FnMut(&[u8]))) -> Result<Bytes, Win32> {
    let (mut v, mut full) = (store::new_bytes(), false);
    put(&mut |b| {
        full |= v.try_reserve(b.len()).is_err();
        if !full {
            v.extend_from_slice(b);
        }
    });
    if full { Err(Win32::NOT_ENOUGH_MEMORY) } else { Ok(v) }
}

fn copy(b: &[u8]) -> Result<Bytes, Win32> {
    record(|out| out(b))
}

/// The bytes of `s`, as they are stored.
fn stored(s: &[u16]) -> Result<Bytes, Win32> {
    record(|out| s.iter().for_each(|u| out(&u.to_le_bytes())))
}

fn units(s: Text) -> Result<Units, Win32> {
    let mut v = store::new_units();
    v.try_reserve_exact(s.units().len()).map_err(|_| Win32::NOT_ENOUGH_MEMORY)?;
    v.extend(s.units());
    Ok(v)
}

/// The program's string, `None` for NULL; the error `long` for one of more
/// than `max` units.
fn text(p: store::Text, max: usize, long: Win32) -> Result<Option<Bytes>, Win32> {
    p.copy(max, long)?.map(|u| stored(&u)).transpose()
}

fn view(s: &Option<Bytes>) -> Option<Text<'_>> {
    s.as_deref().map(Text)
}

/// The longest name of a credential and the namespace before it.
const MAX_NAME: usize = rules::MAX_GENERIC_TARGET + 32;

/// A credential's name, without the namespace that `CredEnumerate` can give it
/// with.
struct Target {
    name: Bytes,
    /// Was there a namespace?
    whole: bool,
}

impl Target {
    /// `None` for NULL.
    fn read(p: store::Text, ty: u32) -> Result<Option<Target>, Win32> {
        let Some(given) = text(p, MAX_NAME, Win32::INVALID_PARAMETER)? else { return Ok(None) };
        let name = copy(rules::without_namespace(ty, Text(&given)).0)?;
        let whole = name.len() != given.len();
        Ok(Some(Target { name, whole }))
    }
}

/// A credential of the program, copied.
struct Given {
    raw: Raw,
    target: Bytes,
    comment: Option<Bytes>,
    alias: Option<Bytes>,
    user: Option<Bytes>,
    blob: Secret,
    attributes: Bytes,
}

impl Given {
    /// Touches all that [`read`](Self::read) copies: what ends in a fault ends the
    /// call before anything is copied.
    fn touch(p: GuestPtr<Raw>, ansi: bool) {
        if p.is_null() {
            return;
        }
        let raw = p.read();
        let string = |p, max| store::Text::of(ptr::field_at::<u8>(p), ansi).touch(max);
        string(raw.target_name, MAX_NAME);
        [raw.comment, raw.target_alias].into_iter().for_each(|p| string(p, rules::MAX_STRING));
        string(raw.user_name, rules::MAX_USER);
        let bytes = |at, size, max| {
            if size as usize <= max {
                store::touch(GuestSlice::new(ptr::field_at::<u8>(at), size as usize));
            }
        };
        bytes(raw.blob, raw.blob_size, rules::MAX_BLOB);
        let list = GuestSlice::new(ptr::field_at::<CredentialAttribute>(raw.attributes), raw.attribute_count as usize);
        if list.len() <= rules::MAX_ATTRIBUTES && !list.is_null() {
            for a in list.iter() {
                string(a.keyword, rules::MAX_STRING);
                bytes(a.value, a.value_size, rules::MAX_VALUE);
            }
        }
    }

    fn read(p: GuestPtr<Raw>, ansi: bool) -> Result<Given, Win32> {
        const BAD: Win32 = Win32::INVALID_PARAMETER;
        not_null(p)?;
        Given::touch(p, ansi);
        let raw = p.read();
        let string = |p| store::Text::of(ptr::field_at::<u8>(p), ansi);
        let target = Target::read(string(raw.target_name), raw.ty)?.ok_or(BAD)?.name;
        let comment = text(string(raw.comment), rules::MAX_STRING, BAD)?;
        let alias = text(string(raw.target_alias), rules::MAX_STRING, BAD)?;
        let user = text(string(raw.user_name), rules::MAX_USER, Win32(rules::ERROR_BAD_USERNAME))?;
        let from = GuestSlice::new(ptr::field_at::<u8>(raw.blob), raw.blob_size as usize);
        if from.len() > rules::MAX_BLOB {
            return Err(Win32(rules::RPC_X_BAD_STUB_DATA));
        }
        if !from.is_empty() && from.is_null() {
            return Err(BAD);
        }
        let mut blob = engine::secret(from.len()).ok_or(Win32::NOT_ENOUGH_MEMORY)?;
        if !from.is_empty() {
            from.read_into(&mut blob);
        }
        let list = GuestSlice::new(ptr::field_at::<CredentialAttribute>(raw.attributes), raw.attribute_count as usize);
        if list.len() > rules::MAX_ATTRIBUTES || (!list.is_empty() && list.is_null()) {
            return Err(BAD);
        }
        let mut attributes = store::new_bytes();
        for a in list.iter() {
            let keyword = text(string(a.keyword), rules::MAX_STRING, BAD)?.ok_or(BAD)?;
            let value = GuestSlice::new(ptr::field_at::<u8>(a.value), a.value_size as usize);
            if value.len() > rules::MAX_VALUE || (!value.is_empty() && value.is_null()) {
                return Err(BAD);
            }
            let value = store::bytes(value)?;
            let one = record(|out| Attribute { keyword: Text(&keyword), flags: a.flags, value: &value }.put(out))?;
            attributes.try_reserve(one.len()).map_err(|_| Win32::NOT_ENOUGH_MEMORY)?;
            attributes.extend_from_slice(&one);
        }
        Ok(Given { raw, target, comment, alias, user, blob, attributes })
    }

    fn view(&self) -> Credential<'_> {
        Credential {
            flags: self.raw.flags,
            ty: self.raw.ty,
            persist: self.raw.persist,
            written: 0,
            target: Text(&self.target),
            comment: view(&self.comment),
            alias: view(&self.alias),
            user: view(&self.user),
            blob: &self.blob,
            attributes: Attributes { count: self.raw.attribute_count as usize, bytes: &self.attributes },
        }
    }
}

// ---------------------------------------------------------------------------
// Answers.

fn maybe(p: &mut Pack, s: Option<Text>) -> Result<(), Win32> {
    let s = s.map(units).transpose()?;
    p.maybe(s.as_deref());
    Ok(())
}

/// Add a `CREDENTIAL` and what it points to. `namespace`: its name is given
/// with one.
fn add(p: &mut Pack, c: &Credential, namespace: bool) -> Result<(), Win32> {
    let certificate = c.ty == rules::ty::DOMAIN_CERTIFICATE;
    p.align(8).u32(c.flags | if certificate { rules::PROMPT_NOW } else { 0 }).u32(c.ty);
    let mut name = store::new_units();
    let prefix = if namespace { rules::namespace(c.ty) } else { "" };
    name.try_reserve_exact(prefix.len() + c.target.units().len()).map_err(|_| Win32::NOT_ENOUGH_MEMORY)?;
    name.extend(prefix.bytes().map(u16::from).chain(c.target.units()));
    p.string(&name);
    maybe(p, c.comment)?;
    p.u32(c.written as u32).u32((c.written >> 32) as u32);
    let blob = if c.readable() && !c.blob.is_empty() {
        engine::protect(c.blob, false, true).ok_or(Win32::INVALID_DATA)?
    } else {
        engine::secret(0).ok_or(Win32::NOT_ENOUGH_MEMORY)?
    };
    p.u32(blob.len() as u32);
    if blob.is_empty() {
        p.null()
    } else {
        p.data(&blob, 8)
    };
    p.u32(c.persist).u32(c.attributes.count as u32);
    let attributes = p.later();
    maybe(p, c.alias)?;
    maybe(p, c.user)?;
    if c.attributes.count != 0 {
        p.here(attributes);
    }
    for a in c.attributes.iter() {
        p.string(&units(a.keyword)?).u32(a.flags).u32(a.value.len() as u32);
        if a.value.is_empty() {
            p.null()
        } else {
            p.data(a.value, 8)
        };
    }
    Ok(())
}

/// Credentials for a program: an array of pointers to them, in one block.
type List = GuestPtr<GuestPtr<Raw>>;

/// Where such an answer goes.
#[derive(Clone, Copy)]
struct ListOut {
    count: GuestPtr<u32>,
    list: GuestPtr<List>,
}

impl ListOut {
    fn check(self) -> Result<(), Win32> {
        not_null(self.count)?;
        not_null(self.list)
    }

    fn give<'a>(
        self,
        found: impl Iterator<Item = Credential<'a>> + Clone,
        ansi: bool,
        namespace: bool,
    ) -> Result<(), Win32> {
        let n = found.clone().count();
        if n == 0 {
            return Err(NOT_FOUND);
        }
        let mut p = Pack::new(ansi);
        let mut slots = alloc::vec::Vec::new_in(ProcessHeap::new());
        slots.try_reserve_exact(n).map_err(|_| Win32::NOT_ENOUGH_MEMORY)?;
        slots.extend((0..n).map(|_| p.later()));
        for (slot, c) in slots.into_iter().zip(found) {
            p.align(8).here(slot);
            add(&mut p, &c, namespace)?;
        }
        store::hand(self.list, p.give()?);
        self.count.write(n as u32);
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Write, read, enumerate, delete.

fn write(p: GuestPtr<Raw>, flags: u32, ansi: bool) -> Result<(), Win32> {
    vault::save(&Given::read(p, ansi)?, flags)
}

/// `BOOL CredWriteW(PCREDENTIALW Credential, DWORD Flags)` (Learn). A name with
/// its namespace is the one without (native run 52146788941, D1421).
#[unsafe(no_mangle)]
pub extern "system" fn CredWriteW(p: GuestPtr<Raw>, flags: u32) -> u32 {
    done(write(p, flags, false))
}

/// `BOOL CredWriteA(PCREDENTIALA Credential, DWORD Flags)`
#[unsafe(no_mangle)]
pub extern "system" fn CredWriteA(p: GuestPtr<Raw>, flags: u32) -> u32 {
    done(write(p, flags, true))
}

/// The credential a program asks for, by the name it was written with or the
/// one with a namespace.
fn named(target: store::Text, ty: u32, flags: u32) -> Result<Target, Win32> {
    if flags != 0 {
        return Err(INVALID_FLAGS);
    }
    let target = Target::read(target, ty)?.ok_or(Win32::INVALID_PARAMETER)?;
    if (target.name.is_empty() && !target.whole) || !rules::valid_type(ty) {
        return Err(Win32::INVALID_PARAMETER);
    }
    Ok(target)
}

/// The credential comes with the namespace when it was asked for with it
/// (native run 52146788941, D1421).
fn read(target: store::Text, ty: u32, flags: u32, out: GuestPtr<GuestPtr<Raw>>, ansi: bool) -> Result<(), Win32> {
    let target = named(target, ty, flags)?;
    not_null(out)?;
    let b = Vault::lock()?.load(ty, Text(&target.name))?;
    let mut p = Pack::new(ansi);
    add(&mut p, &Credential::parse(&b).ok_or(Win32::INVALID_DATA)?, target.whole)?;
    store::hand(out, p.give()?);
    Ok(())
}

/// `BOOL CredReadW(LPCWSTR TargetName, DWORD Type, DWORD Flags,
/// PCREDENTIALW *Credential)` (Learn). A domain credential comes without
/// its blob, which only an authentication package may read.
#[unsafe(no_mangle)]
pub extern "system" fn CredReadW(target: GuestPtr<u16>, ty: u32, flags: u32, out: GuestPtr<GuestPtr<Raw>>) -> u32 {
    done(read(target.into(), ty, flags, out, false))
}

/// `BOOL CredReadA(LPCSTR TargetName, DWORD Type, DWORD Flags, PCREDENTIALA
/// *Credential)`
#[unsafe(no_mangle)]
pub extern "system" fn CredReadA(target: GuestPtr<u8>, ty: u32, flags: u32, out: GuestPtr<GuestPtr<Raw>>) -> u32 {
    done(read(target.into(), ty, flags, out, true))
}

fn delete(target: store::Text, ty: u32, flags: u32) -> Result<(), Win32> {
    let target = named(target, ty, flags)?;
    Vault::lock()?.delete(ty, Text(&target.name))
}

/// `BOOL CredDeleteW(LPCWSTR TargetName, DWORD Type, DWORD Flags)` (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn CredDeleteW(target: GuestPtr<u16>, ty: u32, flags: u32) -> u32 {
    done(delete(target.into(), ty, flags))
}

/// `BOOL CredDeleteA(LPCSTR TargetName, DWORD Type, DWORD Flags)`
#[unsafe(no_mangle)]
pub extern "system" fn CredDeleteA(target: GuestPtr<u8>, ty: u32, flags: u32) -> u32 {
    done(delete(target.into(), ty, flags))
}

fn enumerate(filter: store::Text, flags: u32, out: ListOut, ansi: bool) -> Result<(), Win32> {
    /// `CRED_ENUMERATE_ALL_CREDENTIALS`.
    const ALL: u32 = 1;
    if flags & !ALL != 0 || (flags & ALL != 0 && !filter.is_null()) {
        return Err(INVALID_FLAGS);
    }
    let filter = text(filter, rules::MAX_GENERIC_TARGET + 1, Win32::INVALID_PARAMETER)?;
    out.check()?;
    let records = Vault::lock()?.records()?;
    let found = all(&records).filter(|c| view(&filter).is_none_or(|f| rules::filter(f, c.target)));
    out.give(found, ansi, flags & ALL != 0)
}

/// `BOOL CredEnumerateW(LPCWSTR Filter, DWORD Flags, DWORD *Count,
/// PCREDENTIALW **Credential)` (Learn), in no particular order.
#[unsafe(no_mangle)]
pub extern "system" fn CredEnumerateW(
    filter: GuestPtr<u16>,
    flags: u32,
    count: GuestPtr<u32>,
    list: GuestPtr<List>,
) -> u32 {
    done(enumerate(filter.into(), flags, ListOut { count, list }, false))
}

/// `BOOL CredEnumerateA(LPCSTR Filter, DWORD Flags, DWORD *Count,
/// PCREDENTIALA **Credential)`
#[unsafe(no_mangle)]
pub extern "system" fn CredEnumerateA(
    filter: GuestPtr<u8>,
    flags: u32,
    count: GuestPtr<u32>,
    list: GuestPtr<List>,
) -> u32 {
    done(enumerate(filter.into(), flags, ListOut { count, list }, true))
}

/// `void CredFree(PVOID Buffer)` (Learn): any of the blocks given here.
#[unsafe(no_mangle)]
pub extern "system" fn CredFree(p: Ptr) {
    drop(LocalBlock::from_raw(wide(p))); // raw-address: the same
}

/// `BOOL CredRenameW(LPCWSTR OldTargetName, LPCWSTR NewTargetName, DWORD
/// Type, DWORD Flags)`: always `ERROR_NOT_SUPPORTED`, as since Windows Vista
/// (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn CredRenameW(_old: GuestPtr<u16>, _new: GuestPtr<u16>, _ty: u32, _flags: u32) -> u32 {
    fail(Win32::NOT_SUPPORTED)
}

/// `BOOL CredRenameA(LPCSTR OldTargetName, LPCSTR NewTargetName, DWORD
/// Type, DWORD Flags)`: as [`CredRenameW`].
#[unsafe(no_mangle)]
pub extern "system" fn CredRenameA(_old: GuestPtr<u8>, _new: GuestPtr<u8>, _ty: u32, _flags: u32) -> u32 {
    fail(Win32::NOT_SUPPORTED)
}

fn find_best(target: store::Text, ty: u32, flags: u32, out: GuestPtr<GuestPtr<Raw>>, ansi: bool) -> Result<(), Win32> {
    if ty != rules::ty::GENERIC {
        return Err(Win32::INVALID_PARAMETER);
    }
    read(target, ty, flags, out, ansi)
}

/// `BOOL CredFindBestCredentialW(LPCWSTR TargetName, DWORD Type, DWORD
/// Flags, PCREDENTIALW *Credential)` (Learn): the generic credential of that
/// very name. How Windows ranks others is not documented (`limit
/// credentials-best`).
#[unsafe(no_mangle)]
pub extern "system" fn CredFindBestCredentialW(
    target: GuestPtr<u16>,
    ty: u32,
    flags: u32,
    out: GuestPtr<GuestPtr<Raw>>,
) -> u32 {
    done(find_best(target.into(), ty, flags, out, false))
}

/// `BOOL CredFindBestCredentialA(LPCSTR TargetName, DWORD Type, DWORD
/// Flags, PCREDENTIALA *Credential)`
#[unsafe(no_mangle)]
pub extern "system" fn CredFindBestCredentialA(
    target: GuestPtr<u8>,
    ty: u32,
    flags: u32,
    out: GuestPtr<GuestPtr<Raw>>,
) -> u32 {
    done(find_best(target.into(), ty, flags, out, true))
}

/// `BOOL CredGetSessionTypes(DWORD MaximumPersistCount, LPDWORD
/// MaximumPersist)` (Learn): the array's index is the credential type.
#[unsafe(no_mangle)]
pub extern "system" fn CredGetSessionTypes(count: u32, out: GuestPtr<u32>) -> u32 {
    if count > rules::ty::MAXIMUM_EX || (out.is_null() && count != 0) {
        return fail(Win32::INVALID_PARAMETER);
    }
    (0..count).for_each(|t| out.add(t as usize).write(rules::max_persist(t)));
    1
}
