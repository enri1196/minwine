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
//! What a function gives is one `LocalAlloc` block, for `CredFree`.

use alloc::vec::Vec;

use guest_common::ptr::{self, GuestPtr};
use nt_types::abi::{Credential as Raw, CredentialAttribute, CredentialTargetInformation};
use nt_types::{Ptr, wide};
use rtl::credential::{
    self as rules, Attribute, Attributes, Credential, ERROR_INVALID_FLAGS, ERROR_INVALID_PARAMETER, ERROR_NOT_FOUND,
    Marshaled, Server, Text,
};

use crate::engine;
use crate::imports::{self as k, LocalBlock, ProcessHeap};
use crate::keyset::Part;
use crate::store::{self, Bytes, HKCU, Key, NO_MEMORY, Pack, Units, done};

type R<T> = Result<T, u32>;

const ERROR_INVALID_DATA: u32 = 13;
const ERROR_NOT_SUPPORTED: u32 = 50;
const ERROR_INSUFFICIENT_BUFFER: u32 = 122;
const ERROR_NOT_CAPABLE: u32 = 775;

const ROOT: &str = "Software\\minwine\\Credentials";
/// Below [`ROOT`]: the credentials that stay, those of the session, and the
/// servers' names `CredReadDomainCredentials` caches.
const STORED: &str = "\\Stored";
const SESSION: &str = "\\Session";
const TARGETS: &str = "\\Targets";
const VALUE: &str = "Data";

// ---------------------------------------------------------------------------
// The program's structures.

fn not_null(pointers: &[Ptr]) -> R<()> {
    if pointers.contains(&0) { Err(ERROR_INVALID_PARAMETER) } else { Ok(()) }
}

fn push(v: &mut Bytes, failed: &mut bool, b: &[u8]) {
    if v.try_reserve(b.len()).is_err() {
        *failed = true;
    } else {
        v.extend_from_slice(b);
    }
}

/// What `put` writes.
fn record(put: impl FnOnce(&mut dyn FnMut(&[u8]))) -> R<Bytes> {
    let (mut v, mut failed) = (store::new_bytes(), false);
    put(&mut |b| push(&mut v, &mut failed, b));
    if failed { Err(NO_MEMORY) } else { Ok(v) }
}

fn copy(b: &[u8]) -> R<Bytes> {
    record(|out| out(b))
}

fn stored(s: &[u16]) -> R<Bytes> {
    let mut v = store::new_bytes();
    v.try_reserve_exact(2 * s.len()).map_err(|_| NO_MEMORY)?;
    v.extend(s.iter().flat_map(|u| u.to_le_bytes()));
    Ok(v)
}

fn units(s: Text) -> R<Units> {
    let mut v = store::new_units();
    v.try_reserve_exact(s.units().len()).map_err(|_| NO_MEMORY)?;
    v.extend(s.units());
    Ok(v)
}

/// The program's string at `p`, `None` for NULL.
fn text(p: Ptr, ansi: bool, max: usize, long: u32) -> R<Option<Bytes>> {
    store::text(wide(p), ansi, max, long)?.map(|u| stored(&u)).transpose()
}

fn view(s: &Option<Bytes>) -> Option<Text<'_>> {
    s.as_deref().map(Text)
}

/// A credential of the program, copied.
struct Given {
    raw: Raw,
    target: Bytes,
    comment: Option<Bytes>,
    alias: Option<Bytes>,
    user: Option<Bytes>,
    blob: engine::Secret,
    attributes: Bytes,
}

impl Given {
    fn read(p: Ptr, ansi: bool) -> R<Given> {
        not_null(&[p])?;
        let bad = ERROR_INVALID_PARAMETER;
        let raw = GuestPtr::<Raw>::new(wide(p)).read();
        let string = |p, max, long| text(p, ansi, max, long);
        let target = string(raw.target_name, rules::MAX_GENERIC_TARGET, bad)?.ok_or(bad)?;
        let comment = string(raw.comment, rules::MAX_STRING, bad)?;
        let alias = string(raw.target_alias, rules::MAX_STRING, bad)?;
        let user = string(raw.user_name, rules::MAX_USER, rules::ERROR_BAD_USERNAME)?;
        let size = raw.blob_size as usize;
        if size > rules::MAX_BLOB {
            return Err(rules::RPC_X_BAD_STUB_DATA);
        }
        if size != 0 && raw.blob == 0 {
            return Err(bad);
        }
        let mut blob = engine::secret(size).ok_or(NO_MEMORY)?;
        if size != 0 {
            ptr::read_bytes_into(GuestPtr::new(wide(raw.blob)), &mut blob);
        }
        let count = raw.attribute_count as usize;
        if count > rules::MAX_ATTRIBUTES || (count != 0 && raw.attributes == 0) {
            return Err(bad);
        }
        let (mut attributes, mut failed) = (store::new_bytes(), false);
        for i in 0..count {
            let a = GuestPtr::<CredentialAttribute>::new(wide(raw.attributes)).add(i).read();
            let keyword = string(a.keyword, rules::MAX_STRING, bad)?.ok_or(bad)?;
            let size = a.value_size as usize;
            if size > rules::MAX_VALUE || (size != 0 && a.value == 0) {
                return Err(bad);
            }
            let value = store::bytes(wide(a.value), size)?;
            let a = Attribute { keyword: Text(&keyword), flags: a.flags, value: &value };
            a.put(&mut |b| push(&mut attributes, &mut failed, b));
        }
        if failed {
            return Err(NO_MEMORY);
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

/// A `CREDENTIAL_TARGET_INFORMATION` of the program, as [`Server::put`]
/// writes it.
fn server(p: Ptr, ansi: bool) -> R<Bytes> {
    let bad = ERROR_INVALID_PARAMETER;
    not_null(&[p])?;
    let raw = GuestPtr::<CredentialTargetInformation>::new(wide(p)).read();
    let names = [
        raw.target_name,
        raw.netbios_server,
        raw.dns_server,
        raw.netbios_domain,
        raw.dns_domain,
        raw.dns_tree,
        raw.package,
    ];
    let mut strings = [const { None }; 7];
    for (s, p) in strings.iter_mut().zip(names) {
        *s = text(p, ansi, rules::MAX_DOMAIN_TARGET, bad)?;
    }
    let count = raw.type_count as usize;
    if count > rules::MAX_TYPES || (count != 0 && raw.types == 0) {
        return Err(bad);
    }
    let types = store::bytes(wide(raw.types), 4 * count)?;
    let s = Server::new(strings.each_ref().map(view), raw.flags, &types);
    if s.is_named() { record(|out| s.put(out)) } else { Err(bad) }
}

// ---------------------------------------------------------------------------
// The registry.

/// Run `f` with the key of the credential `ty`, `target`: names may be
/// longer than a registry key's and hold any character, so the key's name is
/// a hash.
fn at<T>(below: &str, ty: u32, target: Text, f: impl FnOnce(&[Part]) -> T) -> R<T> {
    let mut name = store::new_units();
    name.try_reserve_exact(1 + target.units().len()).map_err(|_| NO_MEMORY)?;
    name.push(ty as u16);
    name.extend(target.units());
    let hash = store::hashed(&name).ok_or(NO_MEMORY)?;
    Ok(f(&[Part::Text(ROOT), Part::Text(below), Part::Text("\\"), Part::Units(&hash)]))
}

/// The record of a credential.
fn load(ty: u32, target: Text) -> R<Bytes> {
    for below in [SESSION, STORED] {
        let k = match at(below, ty, target, |path| Key::open(HKCU, path, false))? {
            Ok(k) => k,
            Err(2 | 3) => continue,
            Err(e) => return Err(e),
        };
        let b = k.binary(VALUE).ok_or(ERROR_INVALID_DATA)?;
        let is_it = Credential::parse(&b).is_some_and(|c| c.ty == ty && c.target.is(target));
        return if is_it { Ok(b) } else { Err(ERROR_INVALID_DATA) };
    }
    Err(ERROR_NOT_FOUND)
}

/// Delete a credential from one place; one that is not there is no error.
fn forget(below: &str, ty: u32, target: Text) -> R<bool> {
    match at(below, ty, target, |path| store::delete_tree(HKCU, path))? {
        Ok(()) => Ok(true),
        Err(2 | 3) => Ok(false),
        Err(e) => Err(e),
    }
}

/// The records of all credentials. One that cannot be read is logged and
/// left out.
fn all() -> R<Vec<Bytes, ProcessHeap>> {
    let mut v = Vec::new_in(ProcessHeap::new());
    for below in [SESSION, STORED] {
        let root = match Key::open(HKCU, &[Part::Text(ROOT), Part::Text(below)], false) {
            Ok(k) => k,
            Err(2 | 3) => continue,
            Err(e) => return Err(e),
        };
        for i in 0.. {
            let Some(name) = root.child(i) else { break };
            let path = [Part::Text(ROOT), Part::Text(below), Part::Text("\\"), Part::Units(&name)];
            let b = Key::open(HKCU, &path, false).ok().and_then(|k| k.binary(VALUE));
            match b.filter(|b| Credential::parse(b).is_some()) {
                Some(b) => {
                    v.try_reserve(1).map_err(|_| NO_MEMORY)?;
                    v.push(b);
                }
                None => {
                    guest_common::log::log(&[b"a stored credential cannot be read and is left out"]);
                }
            }
        }
    }
    Ok(v)
}

/// `CRED_PRESERVE_CREDENTIAL_BLOB`.
const PRESERVE_BLOB: u32 = 1;

fn save(g: &Given, flags: u32) -> R<()> {
    if flags & !PRESERVE_BLOB != 0 {
        return Err(ERROR_INVALID_FLAGS);
    }
    let mut c = g.view();
    c.check()?;
    let sealed = if flags & PRESERVE_BLOB != 0 {
        if !c.blob.is_empty() {
            return Err(ERROR_INVALID_PARAMETER);
        }
        let old = load(c.ty, c.target)?;
        copy(Credential::parse(&old).ok_or(ERROR_INVALID_DATA)?.blob)?
    } else if !c.blob.is_empty() && c.ty != rules::ty::DOMAIN_CERTIFICATE {
        copy(&engine::protect(c.blob, false, false).ok_or(ERROR_INVALID_DATA)?)?
    } else {
        store::new_bytes()
    };
    c.blob = &sealed;
    c.flags &= !rules::PROMPT_NOW;
    k::GetSystemTimeAsFileTime(ptr::addr_of(&mut c.written));
    let b = record(|out| c.put(out))?;
    // The key above a volatile one must not be volatile itself.
    Key::create(HKCU, &[Part::Text(ROOT)])?;
    let session = c.persist == rules::PERSIST_SESSION;
    let (here, there) = if session { (SESSION, STORED) } else { (STORED, SESSION) };
    let key = at(here, c.ty, c.target, |path| {
        if session { Key::create_volatile(HKCU, path) } else { Key::create(HKCU, path).map(|k| k.0) }
    })??;
    key.set(VALUE, store::REG_BINARY, &b)?;
    forget(there, c.ty, c.target).map(drop)
}

// ---------------------------------------------------------------------------
// Answers.

fn maybe(p: &mut Pack, s: Option<Text>) -> R<()> {
    let s = s.map(units).transpose()?;
    p.maybe(s.as_deref());
    Ok(())
}

/// Add a `CREDENTIAL` and what it points to. `namespace`: its name is given
/// with one.
fn add(p: &mut Pack, c: &Credential, namespace: bool) -> R<()> {
    let certificate = c.ty == rules::ty::DOMAIN_CERTIFICATE;
    p.align(8).u32(c.flags | if certificate { rules::PROMPT_NOW } else { 0 }).u32(c.ty);
    let mut name = store::new_units();
    let prefix = if namespace { rules::namespace(c.ty) } else { "" };
    name.try_reserve_exact(prefix.len() + c.target.units().len()).map_err(|_| NO_MEMORY)?;
    name.extend(prefix.bytes().map(u16::from).chain(c.target.units()));
    p.string(&name);
    maybe(p, c.comment)?;
    p.u32(c.written as u32).u32((c.written >> 32) as u32);
    let blob = if c.readable() && !c.blob.is_empty() {
        engine::protect(c.blob, false, true).ok_or(ERROR_INVALID_DATA)?
    } else {
        engine::secret(0).ok_or(NO_MEMORY)?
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

fn give(p: &Pack, out: Ptr) -> R<()> {
    ptr::write_ptr(wide(out), p.give()?.into_raw());
    Ok(())
}

/// An array of pointers to credentials.
fn give_all<'a>(
    list: impl Iterator<Item = Credential<'a>> + Clone,
    ansi: bool,
    namespace: bool,
    count: Ptr,
    out: Ptr,
) -> R<()> {
    let n = list.clone().count();
    if n == 0 {
        return Err(ERROR_NOT_FOUND);
    }
    let mut p = Pack::new(ansi);
    let mut slots = Vec::new_in(ProcessHeap::new());
    slots.try_reserve_exact(n).map_err(|_| NO_MEMORY)?;
    slots.extend((0..n).map(|_| p.later()));
    for (slot, c) in slots.into_iter().zip(list) {
        p.align(8).here(slot);
        add(&mut p, &c, namespace)?;
    }
    give(&p, out)?;
    ptr::write_u32(wide(count), n as u32);
    Ok(())
}

// ---------------------------------------------------------------------------
// Write, read, enumerate, delete.

fn write(p: Ptr, flags: u32, ansi: bool) -> u32 {
    done(Given::read(p, ansi).and_then(|g| save(&g, flags)))
}

/// `BOOL CredWriteW(PCREDENTIALW Credential, DWORD Flags)` (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn CredWriteW(p: Ptr, flags: u32) -> u32 {
    write(p, flags, false)
}

/// `BOOL CredWriteA(PCREDENTIALA Credential, DWORD Flags)`
#[unsafe(no_mangle)]
pub extern "system" fn CredWriteA(p: Ptr, flags: u32) -> u32 {
    write(p, flags, true)
}

/// The name of a credential a program asks for, by the name it was written
/// with or the one `CredEnumerate` gave with a namespace (inferred).
fn named(target: Ptr, ty: u32, flags: u32, ansi: bool) -> R<Bytes> {
    /// The longest name and its namespace.
    const MAX: usize = rules::MAX_GENERIC_TARGET + 32;
    if flags != 0 {
        return Err(ERROR_INVALID_FLAGS);
    }
    let name = text(target, ansi, MAX, ERROR_INVALID_PARAMETER)?.ok_or(ERROR_INVALID_PARAMETER)?;
    if name.is_empty() || !rules::valid_type(ty) {
        return Err(ERROR_INVALID_PARAMETER);
    }
    copy(rules::without_namespace(ty, Text(&name)).0)
}

fn read(target: Ptr, ty: u32, flags: u32, out: Ptr, ansi: bool) -> u32 {
    done((|| {
        let name = named(target, ty, flags, ansi)?;
        not_null(&[out])?;
        let b = load(ty, Text(&name))?;
        let mut p = Pack::new(ansi);
        add(&mut p, &Credential::parse(&b).ok_or(ERROR_INVALID_DATA)?, false)?;
        give(&p, out)
    })())
}

/// `BOOL CredReadW(LPCWSTR TargetName, DWORD Type, DWORD Flags,
/// PCREDENTIALW *Credential)` (Learn). A domain credential comes without
/// its blob, which only an authentication package may read.
#[unsafe(no_mangle)]
pub extern "system" fn CredReadW(target: Ptr, ty: u32, flags: u32, out: Ptr) -> u32 {
    read(target, ty, flags, out, false)
}

/// `BOOL CredReadA(LPCSTR TargetName, DWORD Type, DWORD Flags, PCREDENTIALA
/// *Credential)`
#[unsafe(no_mangle)]
pub extern "system" fn CredReadA(target: Ptr, ty: u32, flags: u32, out: Ptr) -> u32 {
    read(target, ty, flags, out, true)
}

fn delete(target: Ptr, ty: u32, flags: u32, ansi: bool) -> u32 {
    done((|| {
        let name = named(target, ty, flags, ansi)?;
        let gone = [forget(SESSION, ty, Text(&name))?, forget(STORED, ty, Text(&name))?];
        if gone.contains(&true) { Ok(()) } else { Err(ERROR_NOT_FOUND) }
    })())
}

/// `BOOL CredDeleteW(LPCWSTR TargetName, DWORD Type, DWORD Flags)` (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn CredDeleteW(target: Ptr, ty: u32, flags: u32) -> u32 {
    delete(target, ty, flags, false)
}

/// `BOOL CredDeleteA(LPCSTR TargetName, DWORD Type, DWORD Flags)`
#[unsafe(no_mangle)]
pub extern "system" fn CredDeleteA(target: Ptr, ty: u32, flags: u32) -> u32 {
    delete(target, ty, flags, true)
}

fn enumerate(filter: Ptr, flags: u32, count: Ptr, out: Ptr, ansi: bool) -> u32 {
    /// `CRED_ENUMERATE_ALL_CREDENTIALS`.
    const ALL: u32 = 1;
    done((|| {
        if flags & !ALL != 0 || (flags & ALL != 0 && filter != 0) {
            return Err(ERROR_INVALID_FLAGS);
        }
        let filter = text(filter, ansi, rules::MAX_GENERIC_TARGET + 1, ERROR_INVALID_PARAMETER)?;
        not_null(&[count, out])?;
        let records = all()?;
        let list = records.iter().filter_map(|b| Credential::parse(b));
        let list = list.filter(|c| view(&filter).is_none_or(|f| rules::filter(f, c.target)));
        give_all(list, ansi, flags & ALL != 0, count, out)
    })())
}

/// `BOOL CredEnumerateW(LPCWSTR Filter, DWORD Flags, DWORD *Count,
/// PCREDENTIALW **Credential)` (Learn), in no particular order.
#[unsafe(no_mangle)]
pub extern "system" fn CredEnumerateW(filter: Ptr, flags: u32, count: Ptr, out: Ptr) -> u32 {
    enumerate(filter, flags, count, out, false)
}

/// `BOOL CredEnumerateA(LPCSTR Filter, DWORD Flags, DWORD *Count,
/// PCREDENTIALA **Credential)`
#[unsafe(no_mangle)]
pub extern "system" fn CredEnumerateA(filter: Ptr, flags: u32, count: Ptr, out: Ptr) -> u32 {
    enumerate(filter, flags, count, out, true)
}

/// `void CredFree(PVOID Buffer)` (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn CredFree(p: Ptr) {
    if p != 0 {
        drop(LocalBlock::from_raw(wide(p)));
    }
}

/// `BOOL CredRenameW(LPCWSTR OldTargetName, LPCWSTR NewTargetName, DWORD
/// Type, DWORD Flags)`: always `ERROR_NOT_SUPPORTED`, as since Windows Vista
/// (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn CredRenameW(_old: Ptr, _new: Ptr, _ty: u32, _flags: u32) -> u32 {
    store::fail(ERROR_NOT_SUPPORTED)
}

/// `BOOL CredRenameA(LPCSTR OldTargetName, LPCSTR NewTargetName, DWORD
/// Type, DWORD Flags)`: as [`CredRenameW`].
#[unsafe(no_mangle)]
pub extern "system" fn CredRenameA(_old: Ptr, _new: Ptr, _ty: u32, _flags: u32) -> u32 {
    store::fail(ERROR_NOT_SUPPORTED)
}

fn find_best(target: Ptr, ty: u32, flags: u32, out: Ptr, ansi: bool) -> u32 {
    if ty != rules::ty::GENERIC { store::fail(ERROR_INVALID_PARAMETER) } else { read(target, ty, flags, out, ansi) }
}

/// `BOOL CredFindBestCredentialW(LPCWSTR TargetName, DWORD Type, DWORD
/// Flags, PCREDENTIALW *Credential)` (Learn): the generic credential of that
/// very name. How Windows ranks others is not documented (`limit
/// credentials-best`).
#[unsafe(no_mangle)]
pub extern "system" fn CredFindBestCredentialW(target: Ptr, ty: u32, flags: u32, out: Ptr) -> u32 {
    find_best(target, ty, flags, out, false)
}

/// `BOOL CredFindBestCredentialA(LPCSTR TargetName, DWORD Type, DWORD
/// Flags, PCREDENTIALA *Credential)`
#[unsafe(no_mangle)]
pub extern "system" fn CredFindBestCredentialA(target: Ptr, ty: u32, flags: u32, out: Ptr) -> u32 {
    find_best(target, ty, flags, out, true)
}

/// `BOOL CredGetSessionTypes(DWORD MaximumPersistCount, LPDWORD
/// MaximumPersist)` (Learn): the array's index is the credential type.
#[unsafe(no_mangle)]
pub extern "system" fn CredGetSessionTypes(count: u32, out: Ptr) -> u32 {
    if count > rules::ty::MAXIMUM_EX || (out == 0 && count != 0) {
        return store::fail(ERROR_INVALID_PARAMETER);
    }
    let p = GuestPtr::<u32>::new(wide(out));
    (0..count).for_each(|t| p.add(t as usize).write(rules::max_persist(t)));
    1
}

// ---------------------------------------------------------------------------
// Domain credentials.

fn write_domain(info: Ptr, p: Ptr, flags: u32, ansi: bool) -> u32 {
    done((|| {
        let b = server(info, ansi)?;
        let g = Given::read(p, ansi)?;
        let password_or_certificate = matches!(g.raw.ty, rules::ty::DOMAIN_PASSWORD | rules::ty::DOMAIN_CERTIFICATE);
        let fits = Server::parse(&b).is_some_and(|s| s.fit(Text(&g.target)).is_some());
        if password_or_certificate && fits { save(&g, flags) } else { Err(ERROR_INVALID_PARAMETER) }
    })())
}

/// `BOOL CredWriteDomainCredentialsW(PCREDENTIAL_TARGET_INFORMATIONW
/// TargetInfo, PCREDENTIALW Credential, DWORD Flags)` (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn CredWriteDomainCredentialsW(info: Ptr, p: Ptr, flags: u32) -> u32 {
    write_domain(info, p, flags, false)
}

/// `BOOL CredWriteDomainCredentialsA(PCREDENTIAL_TARGET_INFORMATIONA
/// TargetInfo, PCREDENTIALA Credential, DWORD Flags)`
#[unsafe(no_mangle)]
pub extern "system" fn CredWriteDomainCredentialsA(info: Ptr, p: Ptr, flags: u32) -> u32 {
    write_domain(info, p, flags, true)
}

/// The type of a cached server's key: no credential has it.
const NO_TYPE: u32 = 0;

/// Keep a server's names for `CredGetTargetInfo`, under each name a program
/// may ask with.
fn cache(b: &[u8], s: &Server) -> R<()> {
    Key::create(HKCU, &[Part::Text(ROOT)])?;
    for name in [s.target, s.dns_server, s.netbios_server].into_iter().flatten().filter(|n| !n.0.is_empty()) {
        let key = at(TARGETS, NO_TYPE, name, |path| Key::create_volatile(HKCU, path))??;
        key.set(VALUE, store::REG_BINARY, b)?;
    }
    Ok(())
}

fn read_domain(info: Ptr, flags: u32, count: Ptr, out: Ptr, ansi: bool) -> u32 {
    /// `CRED_CACHE_TARGET_INFORMATION`.
    const CACHE: u32 = 1;
    use rules::ty::{DOMAIN_CERTIFICATE, DOMAIN_EXTENDED, DOMAIN_PASSWORD};
    done((|| {
        if flags & !CACHE != 0 {
            return Err(ERROR_INVALID_FLAGS);
        }
        let b = server(info, ansi)?;
        let s = Server::parse(&b).ok_or(ERROR_INVALID_PARAMETER)?;
        not_null(&[count, out])?;
        if s.types().any(|t| t == DOMAIN_EXTENDED) && s.types().any(|t| t != DOMAIN_EXTENDED) {
            return Err(ERROR_INVALID_PARAMETER);
        }
        if flags & CACHE != 0 {
            cache(&b, &s)?;
        }
        let any = [DOMAIN_CERTIFICATE, DOMAIN_PASSWORD];
        let any = any.into_iter().filter(|_| s.types.is_empty());
        let records = all()?;
        let best = s.types().chain(any).filter_map(|t| {
            let of_type = records.iter().filter_map(|b| Credential::parse(b));
            let of_type = of_type.filter(|c| c.ty == t && matches!(t, DOMAIN_CERTIFICATE | DOMAIN_PASSWORD));
            of_type.filter_map(|c| Some((s.fit(c.target)?, c))).min_by_key(|c| c.0).map(|c| c.1)
        });
        give_all(best, ansi, false, count, out)
    })())
}

/// `BOOL CredReadDomainCredentialsW(PCREDENTIAL_TARGET_INFORMATIONW
/// TargetInfo, DWORD Flags, DWORD *Count, PCREDENTIALW **Credential)`
/// (Learn): the best credential of each type for the server. Extended ones
/// are not looked for (`limit credentials-extended`).
#[unsafe(no_mangle)]
pub extern "system" fn CredReadDomainCredentialsW(info: Ptr, flags: u32, count: Ptr, out: Ptr) -> u32 {
    read_domain(info, flags, count, out, false)
}

/// `BOOL CredReadDomainCredentialsA(PCREDENTIAL_TARGET_INFORMATIONA
/// TargetInfo, DWORD Flags, DWORD *Count, PCREDENTIALA **Credential)`
#[unsafe(no_mangle)]
pub extern "system" fn CredReadDomainCredentialsA(info: Ptr, flags: u32, count: Ptr, out: Ptr) -> u32 {
    read_domain(info, flags, count, out, true)
}

fn target_info(target: Ptr, flags: u32, out: Ptr, ansi: bool) -> u32 {
    /// `CRED_ALLOW_NAME_RESOLUTION`.
    const RESOLVE: u32 = 1;
    done((|| {
        if flags & !RESOLVE != 0 {
            return Err(ERROR_INVALID_FLAGS);
        }
        let bad = ERROR_INVALID_PARAMETER;
        let name = text(target, ansi, rules::MAX_DOMAIN_TARGET, bad)?.ok_or(bad)?;
        not_null(&[out])?;
        let key = match at(TARGETS, NO_TYPE, Text(&name), |path| Key::open(HKCU, path, false))? {
            Err(2 | 3) => Err(ERROR_NOT_FOUND),
            r => r,
        }?;
        let b = key.binary(VALUE).ok_or(ERROR_NOT_FOUND)?;
        let s = Server::parse(&b).ok_or(ERROR_INVALID_DATA)?;
        let mut p = Pack::new(ansi);
        for name in s.strings() {
            maybe(&mut p, name)?;
        }
        p.u32(s.flags).u32(s.types().count() as u32);
        if s.types.is_empty() {
            p.null()
        } else {
            p.data(s.types, 4)
        };
        give(&p, out)
    })())
}

/// `BOOL CredGetTargetInfoW(LPCWSTR TargetName, DWORD Flags,
/// PCREDENTIAL_TARGET_INFORMATIONW *TargetInfo)` (Learn): what a
/// `CredReadDomainCredentials` cached. No name is resolved (`limit
/// credentials-resolve`), and no authentication package caches any.
#[unsafe(no_mangle)]
pub extern "system" fn CredGetTargetInfoW(target: Ptr, flags: u32, out: Ptr) -> u32 {
    target_info(target, flags, out, false)
}

/// `BOOL CredGetTargetInfoA(LPCSTR TargetName, DWORD Flags,
/// PCREDENTIAL_TARGET_INFORMATIONA *TargetInfo)`
#[unsafe(no_mangle)]
pub extern "system" fn CredGetTargetInfoA(target: Ptr, flags: u32, out: Ptr) -> u32 {
    target_info(target, flags, out, true)
}

// ---------------------------------------------------------------------------
// Text forms.

/// Write a text form of `len` units and its NUL at `at`.
fn put(kind: Marshaled, b: &[u8], ansi: bool, at: u64) {
    let mut i = 0;
    let mut unit = |u: u16| {
        // The text is ASCII.
        if ansi {
            GuestPtr::<u8>::new(at).add(i).write(u as u8)
        } else {
            GuestPtr::<u16>::new(at).add(i).write(u)
        }
        i += 1;
    };
    rules::to_text(kind, b, &mut unit);
    unit(0);
}

/// `CertCredential`, `UsernameTargetCredential`.
const CERTIFICATE: u32 = 1;
const USER_TARGET: u32 = 2;
/// The size of `CERT_CREDENTIAL_INFO`.
const CERT_SIZE: u32 = 4 + rules::CERT_HASH as u32;

fn marshal(ty: u32, p: Ptr, out: Ptr, ansi: bool) -> u32 {
    done((|| {
        let bad = ERROR_INVALID_PARAMETER;
        not_null(&[p, out])?;
        let (kind, b) = match ty {
            CERTIFICATE => {
                if ptr::read_u32(wide(p)) < CERT_SIZE {
                    return Err(bad);
                }
                let hash = GuestPtr::<u8>::new(wide(p)).add(4).addr();
                (Marshaled::CERTIFICATE, store::bytes(hash, rules::CERT_HASH)?)
            }
            // `USERNAME_TARGET_CREDENTIAL_INFO` has no ANSI form.
            USER_TARGET => {
                let user = GuestPtr::<Ptr>::new(wide(p)).read();
                (Marshaled::USER_TARGET, text(user, false, rules::MAX_USER, bad)?.ok_or(bad)?)
            }
            _ => return Err(bad),
        };
        if b.is_empty() {
            return Err(bad);
        }
        let units = rules::text_len(b.len()) + 1;
        let block = LocalBlock::new(if ansi { units } else { 2 * units } as u64).ok_or(NO_MEMORY)?;
        put(kind, &b, ansi, block.addr());
        ptr::write_ptr(wide(out), block.into_raw());
        Ok(())
    })())
}

/// `BOOL CredMarshalCredentialW(CRED_MARSHAL_TYPE CredType, PVOID
/// Credential, LPWSTR *MarshaledCredential)` (Learn). The text is minwine's
/// own form; Learn does not document Windows'.
#[unsafe(no_mangle)]
pub extern "system" fn CredMarshalCredentialW(ty: u32, p: Ptr, out: Ptr) -> u32 {
    marshal(ty, p, out, false)
}

/// `BOOL CredMarshalCredentialA(CRED_MARSHAL_TYPE CredType, PVOID
/// Credential, LPSTR *MarshaledCredential)`
#[unsafe(no_mangle)]
pub extern "system" fn CredMarshalCredentialA(ty: u32, p: Ptr, out: Ptr) -> u32 {
    marshal(ty, p, out, true)
}

/// The program's marshaled credential at `p`, `None` for any other text.
fn marshaled(p: Ptr, ansi: bool) -> R<Option<(Marshaled, Bytes)>> {
    let max = rules::text_len(2 * rules::MAX_USER);
    let bad = ERROR_INVALID_PARAMETER;
    let s = text(p, ansi, max, bad)?.ok_or(bad)?;
    let Some(kind) = rules::unmarshal(Text(&s)) else { return Ok(None) };
    let mut b = store::new_bytes();
    b.try_reserve_exact(s.len()).map_err(|_| NO_MEMORY)?;
    Ok(rules::from_text(kind, Text(&s), &mut |v| b.push(v)).map(|()| (kind, b)))
}

fn unmarshal(p: Ptr, ty: Ptr, out: Ptr, ansi: bool) -> u32 {
    done((|| {
        not_null(&[ty, out])?;
        let (kind, b) = marshaled(p, ansi)?.ok_or(ERROR_INVALID_PARAMETER)?;
        let mut pack = Pack::new(false);
        let which = if kind == Marshaled::CERTIFICATE {
            pack.u32(CERT_SIZE).raw(&b);
            CERTIFICATE
        } else {
            pack.string(&units(Text(&b))?);
            USER_TARGET
        };
        give(&pack, out)?;
        ptr::write_u32(wide(ty), which);
        Ok(())
    })())
}

/// `BOOL CredUnmarshalCredentialW(LPCWSTR MarshaledCredential,
/// PCRED_MARSHAL_TYPE CredType, PVOID *Credential)` (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn CredUnmarshalCredentialW(p: Ptr, ty: Ptr, out: Ptr) -> u32 {
    unmarshal(p, ty, out, false)
}

/// `BOOL CredUnmarshalCredentialA(LPCSTR MarshaledCredential,
/// PCRED_MARSHAL_TYPE CredType, PVOID *Credential)`
#[unsafe(no_mangle)]
pub extern "system" fn CredUnmarshalCredentialA(p: Ptr, ty: Ptr, out: Ptr) -> u32 {
    unmarshal(p, ty, out, true)
}

fn is_marshaled(p: Ptr, ansi: bool) -> u32 {
    marshaled(p, ansi).is_ok_and(|m| m.is_some()).into()
}

/// `BOOL CredIsMarshaledCredentialW(LPCWSTR MarshaledCredential)` (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn CredIsMarshaledCredentialW(p: Ptr) -> u32 {
    is_marshaled(p, false)
}

/// `BOOL CredIsMarshaledCredentialA(LPCSTR MarshaledCredential)`
#[unsafe(no_mangle)]
pub extern "system" fn CredIsMarshaledCredentialA(p: Ptr) -> u32 {
    is_marshaled(p, true)
}

/// The longest text `CredProtect` takes, in characters, and `CredUnprotect`,
/// which is what the first may become (inferred: Learn names no limit).
const MAX_PLAIN: u32 = 1 << 15;
const MAX_PROTECTED: usize = 1 << 18;
/// `CredUserProtection`.
const USER_PROTECTION: u32 = 1;

/// Does the program's buffer of `*room` characters at `buf` hold `need`?
/// `*room` becomes `need` either way (inferred for a success).
fn fits(buf: Ptr, room: Ptr, need: usize) -> R<()> {
    let has = ptr::read_u32(wide(room)) as usize;
    ptr::write_u32(wide(room), need as u32);
    if buf == 0 || has < need { Err(ERROR_INSUFFICIENT_BUFFER) } else { Ok(()) }
}

fn protect(p: Ptr, count: u32, out: Ptr, room: Ptr, ty: Ptr, ansi: bool) -> u32 {
    done((|| {
        not_null(&[p, room])?;
        if count == 0 || count > MAX_PLAIN {
            return Err(ERROR_INVALID_PARAMETER);
        }
        let s = store::chars(wide(p), ansi, count as usize)?;
        let mut plain = engine::secret(2 * s.len()).ok_or(NO_MEMORY)?;
        plain.as_chunks_mut::<2>().0.iter_mut().zip(&s).for_each(|(b, u)| *b = u.to_le_bytes());
        let closed = engine::protect(&plain, false, false).ok_or(ERROR_INVALID_DATA)?;
        fits(out, room, rules::text_len(closed.len()) + 1)?;
        put(Marshaled::PROTECTED, &closed, ansi, wide(out));
        if ty != 0 {
            ptr::write_u32(wide(ty), USER_PROTECTION);
        }
        Ok(())
    })())
}

/// `BOOL CredProtectW(BOOL fAsSelf, LPWSTR pszCredentials, DWORD
/// cchCredentials, LPWSTR pszProtectedCredentials, DWORD *pcchMaxChars,
/// CRED_PROTECTION_TYPE *ProtectionType)` (Learn): encrypted by the
/// prefix's own DPAPI, for the user either way.
#[unsafe(no_mangle)]
pub extern "system" fn CredProtectW(_self: u32, p: Ptr, count: u32, out: Ptr, room: Ptr, ty: Ptr) -> u32 {
    protect(p, count, out, room, ty, false)
}

/// `BOOL CredProtectA(BOOL fAsSelf, LPSTR pszCredentials, DWORD
/// cchCredentials, LPSTR pszProtectedCredentials, DWORD *pcchMaxChars,
/// CRED_PROTECTION_TYPE *ProtectionType)`
#[unsafe(no_mangle)]
pub extern "system" fn CredProtectA(_self: u32, p: Ptr, count: u32, out: Ptr, room: Ptr, ty: Ptr) -> u32 {
    protect(p, count, out, room, ty, true)
}

/// The bytes a protected text holds, `None` for any other text.
fn protected(mut s: Units) -> R<Option<Bytes>> {
    let n = s.iter().position(|&u| u == 0).unwrap_or(s.len());
    s.truncate(n);
    let s = stored(&s)?;
    let mut b = store::new_bytes();
    b.try_reserve_exact(s.len()).map_err(|_| NO_MEMORY)?;
    let whole = rules::from_text(Marshaled::PROTECTED, Text(&s), &mut |v| b.push(v));
    Ok(whole.filter(|()| !b.is_empty()).map(|()| b))
}

fn unprotect(p: Ptr, count: u32, out: Ptr, room: Ptr, ansi: bool) -> u32 {
    done((|| {
        not_null(&[p, room])?;
        if count as usize > MAX_PROTECTED {
            return Err(ERROR_INVALID_PARAMETER);
        }
        let closed = protected(store::chars(wide(p), ansi, count as usize)?)?.ok_or(ERROR_INVALID_PARAMETER)?;
        let plain = engine::protect(&closed, false, true).ok_or(ERROR_NOT_CAPABLE)?;
        let s = Text(&plain);
        fits(out, room, s.units().len())?;
        let at = wide(out);
        for (i, u) in s.units().enumerate() {
            if ansi {
                let c = rtl::cp1252::from_unicode(u).unwrap_or(rtl::cp1252::DEFAULT_CHAR);
                GuestPtr::<u8>::new(at).add(i).write(c);
            } else {
                GuestPtr::<u16>::new(at).add(i).write(u);
            }
        }
        Ok(())
    })())
}

/// `BOOL CredUnprotectW(BOOL fAsSelf, LPWSTR pszProtectedCredentials, DWORD
/// cchProtectedCredentials, LPWSTR pszCredentials, DWORD *pcchMaxChars)`
/// (Learn). The characters are those that were protected: a NUL only if one
/// was.
#[unsafe(no_mangle)]
pub extern "system" fn CredUnprotectW(_self: u32, p: Ptr, count: u32, out: Ptr, room: Ptr) -> u32 {
    unprotect(p, count, out, room, false)
}

/// `BOOL CredUnprotectA(BOOL fAsSelf, LPSTR pszProtectedCredentials, DWORD
/// cchProtectedCredentials, LPSTR pszCredentials, DWORD *pcchMaxChars)`
#[unsafe(no_mangle)]
pub extern "system" fn CredUnprotectA(_self: u32, p: Ptr, count: u32, out: Ptr, room: Ptr) -> u32 {
    unprotect(p, count, out, room, true)
}

fn is_protected(p: Ptr, ty: Ptr, ansi: bool) -> u32 {
    done((|| {
        not_null(&[p, ty])?;
        let s = store::text(wide(p), ansi, MAX_PROTECTED, ERROR_INVALID_PARAMETER)?;
        let is = protected(s.ok_or(ERROR_INVALID_PARAMETER)?)?.is_some();
        ptr::write_u32(wide(ty), if is { USER_PROTECTION } else { 0 });
        Ok(())
    })())
}

/// `BOOL CredIsProtectedW(LPWSTR pszProtectedCredentials,
/// CRED_PROTECTION_TYPE *pProtectionType)` (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn CredIsProtectedW(p: Ptr, ty: Ptr) -> u32 {
    is_protected(p, ty, false)
}

/// `BOOL CredIsProtectedA(LPSTR pszProtectedCredentials,
/// CRED_PROTECTION_TYPE *pProtectionType)`
#[unsafe(no_mangle)]
pub extern "system" fn CredIsProtectedA(p: Ptr, ty: Ptr) -> u32 {
    is_protected(p, ty, true)
}
