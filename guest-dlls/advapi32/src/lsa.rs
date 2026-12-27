//! The LSA's policy functions (M11, D1308): lookups of names, SIDs and
//! privileges, the accounts and their rights, private data and the policy's
//! information. minwine has no LSA process: the functions keep the database
//! themselves, in the prefix's registry under `HKLM\SOFTWARE\minwine\LSA`.
//!
//! It starts without accounts (`limit lsa-accounts`), and a right given to
//! one is stored and read back but changes no token (`limit lsa-rights`).
//! Private data is encrypted by the prefix's own DPAPI, which is no
//! protection from someone who can read the prefix (D959, D1309).
//!
//! What a function gives is one `LocalAlloc` block, for `LsaFreeMemory`.

use alloc::boxed::Box;
use alloc::vec::Vec;

use guest_common::handles::Table;
use guest_common::ptr::{self, GuestPtr, PTR_BYTES};
use nt_types::abi::UnicodeString;
use nt_types::{Ptr, wide};
use rtl::lsa::{self as rules, Rights};
use rtl::privilege;
use rtl::sidstr::Sid;

use crate::old::objsec::{self, Secured};
use crate::old::security;
use crate::old::store::Part;
use crate::old::store::{self, HKLM, Key, Pack, Units};
use crate::old::{self as k, LocalBlock, ProcessHeap};
use crate::{account, engine};

/// What a function returns, or its error: an `NTSTATUS`.
type R<T> = Result<T, u32>;

const SOME_NOT_MAPPED: u32 = 0x107;
const MORE_ENTRIES: u32 = 0x105;
const NO_MORE_ENTRIES: u32 = 0x8000_001A;
const NOT_IMPLEMENTED: u32 = 0xC000_0002;
const INVALID_HANDLE: u32 = 0xC000_0008;
const INVALID_PARAMETER: u32 = 0xC000_000D;
const NO_MEMORY: u32 = 0xC000_0017;
const ACCESS_DENIED: u32 = 0xC000_0022;
const OBJECT_NAME_NOT_FOUND: u32 = 0xC000_0034;
const OBJECT_NAME_COLLISION: u32 = 0xC000_0035;
const NO_SUCH_PRIVILEGE: u32 = 0xC000_0060;
const NONE_MAPPED: u32 = 0xC000_0073;
const INVALID_SID: u32 = 0xC000_0078;
const INSUFFICIENT_RESOURCES: u32 = 0xC000_009A;
const TOO_MANY_NAMES: u32 = 0xC000_00CD;
const INTERNAL_DB_CORRUPTION: u32 = 0xC000_00E4;
const TOO_MANY_SIDS: u32 = 0xC000_017E;
/// `RPC_NT_SERVER_UNAVAILABLE`: another computer's LSA (inferred).
const SERVER_UNAVAILABLE: u32 = 0xC002_0017;

const ROOT: &str = "SOFTWARE\\minwine\\LSA";
/// `SidTypeUnknown`, `SidTypeDomain`.
const UNKNOWN: u32 = 8;
const USE_DOMAIN: u32 = rtl::account::USE_DOMAIN as u32;
const LANG_EN_US: u16 = 0x0409;

/// The `NTSTATUS` of a registry function's error.
fn status(e: u32) -> u32 {
    match e {
        2 | 3 => OBJECT_NAME_NOT_FOUND,
        5 => ACCESS_DENIED,
        8 => NO_MEMORY,
        87 => INVALID_PARAMETER,
        _ => INTERNAL_DB_CORRUPTION,
    }
}

fn done(r: R<()>) -> u32 {
    r.err().unwrap_or(0)
}

/// Store the block `pack` makes at `out`, which is not NULL.
fn give(pack: &Pack, out: Ptr) -> R<()> {
    ptr::write_ptr(wide(out), crate::old::store::give(pack).map_err(status)?.into_raw());
    Ok(())
}

fn not_null(pointers: &[Ptr]) -> R<()> {
    if pointers.contains(&0) { Err(INVALID_PARAMETER) } else { Ok(()) }
}

// ---------------------------------------------------------------------------
// Handles.

struct Object {
    /// An account's SID, `None` for the policy.
    account: Option<Sid>,
    access: u32,
}

/// Handles open at once (`limit lsa-handles`).
static OPEN: Table<Box<Object, ProcessHeap>, 256> = Table::new();

fn open(account: Option<Sid>, access: u32, out: Ptr) -> R<()> {
    let b = guest_common::try_box!(Object { account, access }, ProcessHeap::new()).map_err(|_| NO_MEMORY)?;
    ptr::write_ptr(wide(out), OPEN.insert(b).map_err(|_| INSUFFICIENT_RESOURCES)?);
    Ok(())
}

/// The account `h` names (`None`: the policy) when it has `access`.
fn object(h: Ptr, access: u32) -> R<Option<Sid>> {
    let (o, has) = OPEN.with(wide(h), |o| (o.account, o.access & access == access)).ok_or(INVALID_HANDLE)?;
    if has { Ok(o) } else { Err(ACCESS_DENIED) }
}

fn policy(h: Ptr, access: u32) -> R<()> {
    // The kind before the access: an account's handle is none of these.
    if object(h, 0)?.is_some() { Err(INVALID_HANDLE) } else { object(h, access).map(drop) }
}

fn account(h: Ptr, access: u32) -> R<Sid> {
    object(h, 0)?.ok_or(INVALID_HANDLE)?;
    object(h, access)?.ok_or(INVALID_HANDLE)
}

/// The units a counted string names; an odd length, or NULL with a length,
/// is `STATUS_INVALID_PARAMETER` (inferred).
fn counted(s: UnicodeString) -> R<Units> {
    if !s.length.is_multiple_of(2) || (s.buffer.is_null() && s.length != 0) {
        return Err(INVALID_PARAMETER);
    }
    store::units(s.buffer.addr(), usize::from(s.length / 2)).map_err(status)
}

fn string(p: Ptr) -> R<Units> {
    not_null(&[p])?;
    counted(GuestPtr::<UnicodeString>::new(wide(p)).read())
}

fn sid(p: Ptr) -> R<Sid> {
    not_null(&[p])?;
    security::read_sid(wide(p)).ok_or(INVALID_SID)
}

/// Is `system` this computer (NULL and an empty name are)?
fn local(system: Ptr) -> R<()> {
    if system == 0 {
        return Ok(());
    }
    let mut name = string(system)?;
    name.try_reserve(1).map_err(|_| NO_MEMORY)?;
    name.push(0);
    if crate::old::local(name.as_ptr() as u64) { Ok(()) } else { Err(SERVER_UNAVAILABLE) }
}

/// `NTSTATUS LsaOpenPolicy(PLSA_UNICODE_STRING SystemName,
/// PLSA_OBJECT_ATTRIBUTES ObjectAttributes, ACCESS_MASK DesiredAccess,
/// PLSA_HANDLE PolicyHandle)` (Learn): the attributes are not used. Every
/// access asked for is granted: the user is the prefix's administrator.
#[unsafe(no_mangle)]
pub extern "system" fn LsaOpenPolicy(system: Ptr, _attributes: Ptr, access: u32, out: Ptr) -> u32 {
    done(not_null(&[out]).and_then(|()| {
        local(system)?;
        open(None, rtl::scm::granted(access, &rules::POLICY_MAPPING), out)
    }))
}

/// `NTSTATUS LsaOpenPolicySce(...)` (`ntlsa.h`): `LsaOpenPolicy`'s
/// parameters and, here, its answer (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn LsaOpenPolicySce(system: Ptr, attributes: Ptr, access: u32, out: Ptr) -> u32 {
    LsaOpenPolicy(system, attributes, access, out)
}

/// `NTSTATUS LsaClose(LSA_HANDLE ObjectHandle)` (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn LsaClose(h: Ptr) -> u32 {
    if OPEN.remove(wide(h)).is_some() { 0 } else { INVALID_HANDLE }
}

/// `NTSTATUS LsaFreeMemory(PVOID Buffer)` (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn LsaFreeMemory(p: Ptr) -> u32 {
    if p != 0 {
        drop(LocalBlock::from_raw(wide(p)));
    }
    0
}

/// `ULONG LsaNtStatusToWinError(NTSTATUS Status)` (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn LsaNtStatusToWinError(status: u32) -> u32 {
    k::RtlNtStatusToDosError(status)
}

// ---------------------------------------------------------------------------
// Names and SIDs.

/// The domains a lookup refers to, each once.
struct Domains(Vec<(Sid, Units), ProcessHeap>);

impl Domains {
    fn new() -> Domains {
        Domains(Vec::new_in(ProcessHeap::new()))
    }

    fn index(&mut self, sid: Sid, name: &[u16]) -> R<u32> {
        if let Some(i) = self.0.iter().position(|d| d.0 == sid) {
            return Ok(i as u32);
        }
        self.0.try_reserve(1).map_err(|_| NO_MEMORY)?;
        self.0.push((sid, store::copy_units(name).map_err(status)?));
        Ok(self.0.len() as u32 - 1)
    }

    /// `LSA_REFERENCED_DOMAIN_LIST`.
    fn pack(&self) -> Pack {
        let mut p = Pack::new(false);
        p.u32(self.0.len() as u32);
        let list = p.later();
        if !self.0.is_empty() {
            p.here(list);
        }
        for (sid, name) in &self.0 {
            p.counted(name).data(&sid.0[..sid.1], 4);
        }
        p
    }
}

/// Both answers of a lookup, and the status of `mapped` of `count`. They
/// are given even when nothing was mapped (Learn).
fn translated(domains: &Domains, domains_out: Ptr, list: &Pack, out: Ptr, mapped: u32, count: u32) -> R<u32> {
    let first = crate::old::store::give(&domains.pack()).map_err(status)?;
    let second = crate::old::store::give(list).map_err(status)?;
    ptr::write_ptr(wide(domains_out), first.into_raw());
    ptr::write_ptr(wide(out), second.into_raw());
    Ok(match mapped {
        0 => NONE_MAPPED,
        m if m == count => 0,
        _ => SOME_NOT_MAPPED,
    })
}

fn lookup_names(h: Ptr, count: u32, names: Ptr, domains_out: Ptr, out: Ptr, whole: bool) -> R<u32> {
    /// Learn: at most 1000 names.
    const MAX: u32 = 1000;
    policy(h, rules::LOOKUP_NAMES)?;
    not_null(&[domains_out, out])?;
    if count > MAX {
        return Err(TOO_MANY_NAMES);
    }
    if count != 0 {
        not_null(&[names])?;
    }
    let mut domains = Domains::new();
    let mut p = Pack::new(false);
    let mut mapped = 0;
    for i in 0..count as usize {
        let name = counted(GuestPtr::<UnicodeString>::new(wide(names)).add(i).read())?;
        let found = account::account_of_name(&name);
        let found = found.and_then(|a| {
            let is_domain = u32::from(a.use_) == USE_DOMAIN;
            rules::domain_of(&a.sid.0[..a.sid.1], is_domain).map(|(domain, rid)| (a, domain, rid))
        });
        let (use_, sid, rid, index) = match &found {
            Some((a, domain, rid)) => {
                mapped += 1;
                let index = domains.index(*domain, a.domain.as_slice())?;
                (u32::from(a.use_), Some(&a.sid.0[..a.sid.1]), *rid, index)
            }
            None => (UNKNOWN, None, 0, u32::MAX),
        };
        p.u32(use_);
        if whole {
            // `LSA_TRANSLATED_SID2`; no flags.
            match sid {
                Some(s) => p.data(s, 4),
                None => p.null(),
            };
            p.u32(index).u32(0).align(PTR_BYTES as usize);
        } else {
            p.u32(rid).u32(index);
        }
    }
    translated(&domains, domains_out, &p, out, mapped, count)
}

fn either(r: R<u32>) -> u32 {
    r.unwrap_or_else(|e| e)
}

/// `NTSTATUS LsaLookupNames(LSA_HANDLE PolicyHandle, ULONG Count,
/// PLSA_UNICODE_STRING Names, PLSA_REFERENCED_DOMAIN_LIST
/// *ReferencedDomains, PLSA_TRANSLATED_SID *Sids)` (Learn), over the
/// accounts `LookupAccountNameW` knows.
#[unsafe(no_mangle)]
pub extern "system" fn LsaLookupNames(h: Ptr, count: u32, names: Ptr, domains: Ptr, sids: Ptr) -> u32 {
    either(lookup_names(h, count, names, domains, sids, false))
}

/// `NTSTATUS LsaLookupNames2(LSA_HANDLE PolicyHandle, ULONG Flags, ULONG
/// Count, PLSA_UNICODE_STRING Names, PLSA_REFERENCED_DOMAIN_LIST
/// *ReferencedDomains, PLSA_TRANSLATED_SID2 *Sids)` (Learn). Its flag looks
/// on this computer only, as every lookup here does.
#[unsafe(no_mangle)]
pub extern "system" fn LsaLookupNames2(h: Ptr, flags: u32, count: u32, names: Ptr, domains: Ptr, sids: Ptr) -> u32 {
    /// `LSA_LOOKUP_ISOLATED_AS_LOCAL`.
    const ISOLATED_AS_LOCAL: u32 = 0x8000_0000;
    if flags & !ISOLATED_AS_LOCAL != 0 {
        return INVALID_PARAMETER;
    }
    either(lookup_names(h, count, names, domains, sids, true))
}

fn sid_text(s: &Sid) -> R<Units> {
    let mut v = store::new_units();
    // `S-1-`, an authority in hex, and 15 sub-authorities of 11 units.
    v.try_reserve(4 + 14 + 15 * 11).map_err(|_| NO_MEMORY)?;
    rtl::sidstr::format(&s.0[..s.1], &mut |u| v.push(u)).map_err(|_| INVALID_SID)?;
    Ok(v)
}

/// What the lookup says of a SID with no name (Learn): in a known domain
/// the relative id as text (8 hexadecimal digits, inferred), else the whole
/// SID and no domain.
fn unmapped(s: &Sid, domains: &mut Domains) -> R<(Units, u32)> {
    let machine = account::machine_domain();
    let known = rules::domain_of(&s.0[..s.1], false).filter(|(d, _)| machine.is_some_and(|m| m == *d));
    let Some((domain, rid)) = known else { return Ok((sid_text(s)?, u32::MAX)) };
    let name = account::account_of_sid(&domain).ok_or(INTERNAL_DB_CORRUPTION)?;
    let mut digits = [0u16; 8];
    for (i, d) in digits.iter_mut().enumerate() {
        *d = b"0123456789ABCDEF"[(rid >> (28 - 4 * i) & 0xF) as usize].into();
    }
    Ok((store::copy_units(&digits).map_err(status)?, domains.index(domain, name.name.as_slice())?))
}

fn lookup_sids(h: Ptr, count: u32, sids: Ptr, domains_out: Ptr, out: Ptr) -> R<u32> {
    /// Learn: at most 20480 SIDs.
    const MAX: u32 = 20480;
    policy(h, rules::LOOKUP_NAMES)?;
    not_null(&[domains_out, out])?;
    if count > MAX {
        return Err(TOO_MANY_SIDS);
    }
    if count != 0 {
        not_null(&[sids])?;
    }
    let mut domains = Domains::new();
    let mut p = Pack::new(false);
    let mut mapped = 0;
    for i in 0..count as usize {
        let s = sid(GuestPtr::<Ptr>::new(wide(sids)).add(i).read())?;
        // `LSA_TRANSLATED_NAME`.
        match account::account_of_sid(&s) {
            Some(a) => {
                mapped += 1;
                let is_domain = u32::from(a.use_) == USE_DOMAIN;
                let index = match rules::domain_of(&s.0[..s.1], is_domain) {
                    Some((domain, _)) => domains.index(domain, a.domain.as_slice())?,
                    None => u32::MAX,
                };
                p.u32(a.use_.into()).counted(a.name.as_slice()).u32(index)
            }
            None => {
                let (name, index) = unmapped(&s, &mut domains)?;
                p.u32(UNKNOWN).counted(&name).u32(index)
            }
        }
        .align(PTR_BYTES as usize);
    }
    translated(&domains, domains_out, &p, out, mapped, count)
}

/// `NTSTATUS LsaLookupSids(LSA_HANDLE PolicyHandle, ULONG Count, PSID
/// *Sids, PLSA_REFERENCED_DOMAIN_LIST *ReferencedDomains,
/// PLSA_TRANSLATED_NAME *Names)` (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn LsaLookupSids(h: Ptr, count: u32, sids: Ptr, domains: Ptr, names: Ptr) -> u32 {
    either(lookup_sids(h, count, sids, domains, names))
}

/// `NTSTATUS LsaLookupSids2(LSA_HANDLE PolicyHandle, ULONG LookupOptions,
/// ULONG Count, PSID *Sids, PLSA_REFERENCED_DOMAIN_LIST *ReferencedDomains,
/// PLSA_TRANSLATED_NAME *Names)` (Learn). The options choose between
/// internet and local names; every account here is local. Which bits exist
/// is not checked: the header has no values for them.
#[unsafe(no_mangle)]
pub extern "system" fn LsaLookupSids2(h: Ptr, _options: u32, count: u32, sids: Ptr, domains: Ptr, names: Ptr) -> u32 {
    either(lookup_sids(h, count, sids, domains, names))
}

/// `NTSTATUS LsaGetUserName(PLSA_UNICODE_STRING *UserName,
/// PLSA_UNICODE_STRING *DomainName)` (`ntlsa.h`): the caller's names, the
/// domain's optional.
#[unsafe(no_mangle)]
pub extern "system" fn LsaGetUserName(user: Ptr, domain: Ptr) -> u32 {
    done(not_null(&[user]).and_then(|()| {
        let a = security::current_user().and_then(|s| account::account_of_sid(&s)).ok_or(NONE_MAPPED)?;
        let mut names = [Pack::new(false), Pack::new(false)];
        names[0].counted(a.name.as_slice());
        names[1].counted(a.domain.as_slice());
        if domain != 0 {
            give(&names[1], domain)?;
        }
        give(&names[0], user)
    }))
}

/// `NTSTATUS LsaGetRemoteUserName(PLSA_UNICODE_STRING SystemName,
/// PLSA_UNICODE_STRING *UserName, PLSA_UNICODE_STRING *DomainName)`
/// (`ntlsa.h`): this computer only.
#[unsafe(no_mangle)]
pub extern "system" fn LsaGetRemoteUserName(system: Ptr, user: Ptr, domain: Ptr) -> u32 {
    local(system).map_or_else(|e| e, |()| LsaGetUserName(user, domain))
}

/// `NTSTATUS LsaManageSidNameMapping(LSA_SID_NAME_MAPPING_OPERATION_TYPE
/// OpType, PLSA_SID_NAME_MAPPING_OPERATION_INPUT OpInput,
/// PLSA_SID_NAME_MAPPING_OPERATION_OUTPUT *OpOutput)`: no mapping can be
/// added or removed (`limit lsa-mappings`), which is Learn's
/// `STATUS_INVALID_PARAMETER`.
#[unsafe(no_mangle)]
pub extern "system" fn LsaManageSidNameMapping(_op: u32, _input: Ptr, out: Ptr) -> u32 {
    if out != 0 {
        ptr::write_ptr(wide(out), 0);
    }
    guest_common::log::log(&[b"LsaManageSidNameMapping: minwine keeps no such mappings"]);
    INVALID_PARAMETER
}

// ---------------------------------------------------------------------------
// Privileges.

/// `NTSTATUS LsaLookupPrivilegeValue(LSA_HANDLE PolicyHandle,
/// PLSA_UNICODE_STRING Name, PLUID Value)` (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn LsaLookupPrivilegeValue(h: Ptr, name: Ptr, luid: Ptr) -> u32 {
    done((|| {
        policy(h, rules::LOOKUP_NAMES)?;
        not_null(&[luid])?;
        let low = privilege::lookup(string(name)?.iter().copied()).ok_or(NO_SUCH_PRIVILEGE)?;
        let out = GuestPtr::<u32>::new(wide(luid));
        out.write(low);
        out.add(1).write(0);
        Ok(())
    })())
}

/// `NTSTATUS LsaLookupPrivilegeName(LSA_HANDLE PolicyHandle, PLUID Value,
/// PLSA_UNICODE_STRING *Name)` (`ntlsa.h`).
#[unsafe(no_mangle)]
pub extern "system" fn LsaLookupPrivilegeName(h: Ptr, luid: Ptr, name: Ptr) -> u32 {
    done((|| {
        policy(h, rules::LOOKUP_NAMES)?;
        not_null(&[luid, name])?;
        let v = GuestPtr::<u32>::new(wide(luid));
        let text = privilege::name(v.read(), v.add(1).read() as i32).ok_or(NO_SUCH_PRIVILEGE)?;
        let mut p = Pack::new(false);
        p.counted_text(text);
        give(&p, name)
    })())
}

/// `NTSTATUS LsaLookupPrivilegeDisplayName(LSA_HANDLE PolicyHandle,
/// PLSA_UNICODE_STRING Name, PLSA_UNICODE_STRING *DisplayName, PSHORT
/// LanguageReturned)` (`ntlsa.h`): in English, as
/// `LookupPrivilegeDisplayName`'s.
#[unsafe(no_mangle)]
pub extern "system" fn LsaLookupPrivilegeDisplayName(h: Ptr, name: Ptr, display: Ptr, language: Ptr) -> u32 {
    done((|| {
        policy(h, rules::LOOKUP_NAMES)?;
        not_null(&[display, language])?;
        let text = privilege::display(string(name)?.iter().copied()).ok_or(NO_SUCH_PRIVILEGE)?;
        let mut p = Pack::new(false);
        p.counted_text(text);
        give(&p, display)?;
        ptr::write_u16(wide(language), LANG_EN_US);
        Ok(())
    })())
}

/// The part of an enumeration that `context` and `preferred` ask for, and
/// the status: `STATUS_MORE_ENTRIES` until the last part, and
/// `STATUS_NO_MORE_ENTRIES` after it. The context is an index.
fn part(context: Ptr, sizes: impl Iterator<Item = usize>, len: usize, preferred: u32) -> R<(usize, usize, u32)> {
    let start = GuestPtr::<u32>::new(wide(context)).read() as usize;
    if start >= len {
        return Err(NO_MORE_ENTRIES);
    }
    let end = rules::page(sizes, start, preferred as usize);
    Ok((start, end, if end == len { 0 } else { MORE_ENTRIES }))
}

/// `NTSTATUS LsaEnumeratePrivileges(LSA_HANDLE PolicyHandle,
/// PLSA_ENUMERATION_HANDLE EnumerationContext, PVOID *Buffer, ULONG
/// PreferedMaximumLength, PULONG CountReturned)` (`ntlsa.h`): an array of
/// `POLICY_PRIVILEGE_DEFINITION`.
#[unsafe(no_mangle)]
pub extern "system" fn LsaEnumeratePrivileges(h: Ptr, context: Ptr, out: Ptr, preferred: u32, count: Ptr) -> u32 {
    either((|| {
        policy(h, rules::VIEW_LOCAL_INFORMATION)?;
        not_null(&[context, out, count])?;
        let list = privilege::PRIVILEGES;
        let sizes = list.iter().map(|p| 24 + 2 * p.0.len());
        let (start, end, st) = part(context, sizes, list.len(), preferred)?;
        let mut p = Pack::new(false);
        for &(name, luid) in &list[start..end] {
            p.counted_text(name).u32(luid).u32(0);
        }
        give(&p, out)?;
        ptr::write_u32(wide(context), end as u32);
        ptr::write_u32(wide(count), (end - start) as u32);
        Ok(st)
    })())
}

// ---------------------------------------------------------------------------
// Accounts and their rights.

/// Run `f` with the path of an account's key.
fn at_account<T>(s: &Sid, f: impl FnOnce(&[Part]) -> T) -> R<T> {
    let text = sid_text(s)?;
    Ok(f(&[Part::Text(ROOT), Part::Text("\\Accounts\\"), Part::Units(&text)]))
}

/// `None` for a SID with no account.
fn rights(s: &Sid) -> R<Option<Rights>> {
    match at_account(s, |path| Key::open(HKLM, path, false))?.map_err(status) {
        Ok(k) => Ok(Some(k.binary("Rights").as_deref().and_then(Rights::from_bytes).unwrap_or_default())),
        Err(OBJECT_NAME_NOT_FOUND) => Ok(None),
        Err(e) => Err(e),
    }
}

fn held(s: &Sid) -> R<Rights> {
    rights(s)?.ok_or(OBJECT_NAME_NOT_FOUND)
}

fn set_rights(s: &Sid, r: Rights) -> R<()> {
    at_account(s, |path| {
        let (k, _) = Key::create(HKLM, path)?;
        k.set("Rights", store::REG_BINARY, &r.to_bytes())
    })?
    .map_err(status)
}

fn remove_account(s: &Sid) -> R<()> {
    at_account(s, |path| store::delete_tree(HKLM, path))?.map_err(status)
}

/// The SIDs of the accounts, in the registry's order.
fn accounts() -> R<Vec<Sid, ProcessHeap>> {
    let mut v = Vec::new_in(ProcessHeap::new());
    let root = match Key::open(HKLM, &[Part::Text(ROOT), Part::Text("\\Accounts")], false).map_err(status) {
        Ok(k) => k,
        Err(OBJECT_NAME_NOT_FOUND) => return Ok(v),
        Err(e) => return Err(e),
    };
    for i in 0.. {
        let Some(name) = root.child(i) else { break };
        if let Ok(s) = rtl::sidstr::parse(&name, None) {
            v.try_reserve(1).map_err(|_| NO_MEMORY)?;
            v.push(s);
        }
    }
    Ok(v)
}

/// The rights an array of `count` names gives.
fn named(list: Ptr, count: u32) -> R<Rights> {
    /// More than there are, with room for repeats.
    const MAX: u32 = 1000;
    if count > MAX || (list == 0 && count != 0) {
        return Err(INVALID_PARAMETER);
    }
    let mut all = Rights::default();
    for i in 0..count as usize {
        let name = counted(GuestPtr::<UnicodeString>::new(wide(list)).add(i).read())?;
        all = all.union(Rights::named(&name).ok_or(NO_SUCH_PRIVILEGE)?);
    }
    Ok(all)
}

/// `NTSTATUS LsaAddAccountRights(LSA_HANDLE PolicyHandle, PSID AccountSid,
/// PLSA_UNICODE_STRING UserRights, ULONG CountOfRights)` (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn LsaAddAccountRights(h: Ptr, sid_p: Ptr, list: Ptr, count: u32) -> u32 {
    done((|| {
        policy(h, rules::LOOKUP_NAMES)?;
        let s = sid(sid_p)?;
        let new = named(list, count)?;
        let old = rights(&s)?;
        if old.is_none() {
            policy(h, rules::CREATE_ACCOUNT)?;
        }
        if new.is_empty() { Ok(()) } else { set_rights(&s, old.unwrap_or_default().union(new)) }
    })())
}

/// `NTSTATUS LsaRemoveAccountRights(LSA_HANDLE PolicyHandle, PSID
/// AccountSid, BOOLEAN AllRights, PLSA_UNICODE_STRING UserRights, ULONG
/// CountOfRights)` (Learn): an account left without rights is deleted.
#[unsafe(no_mangle)]
pub extern "system" fn LsaRemoveAccountRights(h: Ptr, sid_p: Ptr, all: u8, list: Ptr, count: u32) -> u32 {
    done((|| {
        policy(h, rules::LOOKUP_NAMES)?;
        let s = sid(sid_p)?;
        if all == 0 && list == 0 {
            return Err(INVALID_PARAMETER);
        }
        let gone = if all == 0 { named(list, count)? } else { Rights::default() };
        let left = held(&s)?.without(gone);
        if all != 0 || left.is_empty() { remove_account(&s) } else { set_rights(&s, left) }
    })())
}

/// `NTSTATUS LsaEnumerateAccountRights(LSA_HANDLE PolicyHandle, PSID
/// AccountSid, PLSA_UNICODE_STRING *UserRights, PULONG CountOfRights)`
/// (Learn): an account without rights is `STATUS_OBJECT_NAME_NOT_FOUND`.
#[unsafe(no_mangle)]
pub extern "system" fn LsaEnumerateAccountRights(h: Ptr, sid_p: Ptr, out: Ptr, count: Ptr) -> u32 {
    done((|| {
        policy(h, rules::LOOKUP_NAMES)?;
        let s = sid(sid_p)?;
        not_null(&[out, count])?;
        let r = held(&s)?;
        if r.is_empty() {
            return Err(OBJECT_NAME_NOT_FOUND);
        }
        let mut p = Pack::new(false);
        r.names().for_each(|n| {
            p.counted_text(n);
        });
        give(&p, out)?;
        ptr::write_u32(wide(count), r.names().count() as u32);
        Ok(())
    })())
}

/// An array of `LSA_ENUMERATION_INFORMATION`.
fn give_sids(list: &[Sid], out: Ptr, count: Ptr) -> R<()> {
    let mut p = Pack::new(false);
    list.iter().for_each(|s| {
        p.data(&s.0[..s.1], 4);
    });
    give(&p, out)?;
    ptr::write_u32(wide(count), list.len() as u32);
    Ok(())
}

/// `NTSTATUS LsaEnumerateAccountsWithUserRight(LSA_HANDLE PolicyHandle,
/// PLSA_UNICODE_STRING UserRight, PVOID *Buffer, PULONG CountReturned)`
/// (Learn): NULL for every account.
#[unsafe(no_mangle)]
pub extern "system" fn LsaEnumerateAccountsWithUserRight(h: Ptr, right: Ptr, out: Ptr, count: Ptr) -> u32 {
    done((|| {
        policy(h, rules::LOOKUP_NAMES | rules::VIEW_LOCAL_INFORMATION)?;
        not_null(&[out, count])?;
        let want =
            if right == 0 { Rights::default() } else { Rights::named(&string(right)?).ok_or(NO_SUCH_PRIVILEGE)? };
        let mut list = accounts()?;
        let mut failed = None;
        list.retain(|s| match rights(s) {
            Ok(r) => r.is_some_and(|r| r.has(want)),
            Err(e) => {
                failed = Some(e);
                false
            }
        });
        match failed {
            Some(e) => Err(e),
            None if list.is_empty() => Err(NO_MORE_ENTRIES),
            None => give_sids(&list, out, count),
        }
    })())
}

/// `NTSTATUS LsaEnumerateAccounts(LSA_HANDLE PolicyHandle,
/// PLSA_ENUMERATION_HANDLE EnumerationContext, PVOID *Buffer, ULONG
/// PreferedMaximumLength, PULONG CountReturned)` (`ntlsa.h`).
#[unsafe(no_mangle)]
pub extern "system" fn LsaEnumerateAccounts(h: Ptr, context: Ptr, out: Ptr, preferred: u32, count: Ptr) -> u32 {
    either((|| {
        policy(h, rules::VIEW_LOCAL_INFORMATION)?;
        not_null(&[context, out, count])?;
        let list = accounts()?;
        let sizes = list.iter().map(|s| 8 + s.1);
        let (start, end, st) = part(context, sizes, list.len(), preferred)?;
        give_sids(&list[start..end], out, count)?;
        ptr::write_u32(wide(context), end as u32);
        Ok(st)
    })())
}

/// `NTSTATUS LsaCreateAccount(LSA_HANDLE PolicyHandle, PSID AccountSid,
/// ACCESS_MASK DesiredAccess, PLSA_HANDLE AccountHandle)` (`ntlsa.h`).
#[unsafe(no_mangle)]
pub extern "system" fn LsaCreateAccount(h: Ptr, sid_p: Ptr, access: u32, out: Ptr) -> u32 {
    done((|| {
        policy(h, rules::CREATE_ACCOUNT)?;
        let s = sid(sid_p)?;
        not_null(&[out])?;
        if rights(&s)?.is_some() {
            return Err(OBJECT_NAME_COLLISION);
        }
        set_rights(&s, Rights::default())?;
        open(Some(s), rtl::scm::granted(access, &rules::ACCOUNT_MAPPING), out)
    })())
}

/// `NTSTATUS LsaOpenAccount(LSA_HANDLE PolicyHandle, PSID AccountSid,
/// ACCESS_MASK DesiredAccess, PLSA_HANDLE AccountHandle)` (`ntlsa.h`).
#[unsafe(no_mangle)]
pub extern "system" fn LsaOpenAccount(h: Ptr, sid_p: Ptr, access: u32, out: Ptr) -> u32 {
    done((|| {
        policy(h, 0)?;
        let s = sid(sid_p)?;
        not_null(&[out])?;
        held(&s)?;
        open(Some(s), rtl::scm::granted(access, &rules::ACCOUNT_MAPPING), out)
    })())
}

/// `NTSTATUS LsaEnumeratePrivilegesOfAccount(LSA_HANDLE AccountHandle,
/// PPRIVILEGE_SET *Privileges)` (`ntlsa.h`). The attributes are 0: they are
/// not stored (`limit lsa-rights`).
#[unsafe(no_mangle)]
pub extern "system" fn LsaEnumeratePrivilegesOfAccount(h: Ptr, out: Ptr) -> u32 {
    done((|| {
        let r = held(&account(h, rules::ACCOUNT_VIEW)?)?;
        not_null(&[out])?;
        let mut p = Pack::new(false);
        p.u32(r.luids().count() as u32).u32(0);
        r.luids().for_each(|l| {
            p.u32(l).u32(0).u32(0);
        });
        give(&p, out)
    })())
}

/// The privileges a program's `PRIVILEGE_SET` names.
fn privilege_set(set: Ptr) -> R<Rights> {
    const MAX: u32 = 64;
    not_null(&[set])?;
    let words = GuestPtr::<u32>::new(wide(set));
    let count = words.read();
    if count > MAX {
        return Err(INVALID_PARAMETER);
    }
    let mut all = Rights::default();
    for i in 0..count as usize {
        // A count, a control word, then 12 bytes each.
        let at = 2 + 3 * i;
        let luid = Rights::luid(words.add(at).read(), words.add(at + 1).read());
        all = all.union(luid.ok_or(NO_SUCH_PRIVILEGE)?);
    }
    Ok(all)
}

/// `NTSTATUS LsaAddPrivilegesToAccount(LSA_HANDLE AccountHandle,
/// PPRIVILEGE_SET Privileges)` (`ntlsa.h`).
#[unsafe(no_mangle)]
pub extern "system" fn LsaAddPrivilegesToAccount(h: Ptr, set: Ptr) -> u32 {
    done((|| {
        let s = account(h, rules::ACCOUNT_ADJUST_PRIVILEGES)?;
        let new = privilege_set(set)?;
        set_rights(&s, held(&s)?.union(new))
    })())
}

/// `NTSTATUS LsaRemovePrivilegesFromAccount(LSA_HANDLE AccountHandle,
/// BOOLEAN AllPrivileges, PPRIVILEGE_SET Privileges)` (`ntlsa.h`). The
/// account stays (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn LsaRemovePrivilegesFromAccount(h: Ptr, all: u8, set: Ptr) -> u32 {
    done((|| {
        let s = account(h, rules::ACCOUNT_ADJUST_PRIVILEGES)?;
        let gone = if all != 0 { Rights { privileges: u64::MAX, access: 0 } } else { privilege_set(set)? };
        set_rights(&s, held(&s)?.without(gone))
    })())
}

/// `NTSTATUS LsaGetSystemAccessAccount(LSA_HANDLE AccountHandle, PULONG
/// SystemAccess)` (`ntlsa.h`).
#[unsafe(no_mangle)]
pub extern "system" fn LsaGetSystemAccessAccount(h: Ptr, out: Ptr) -> u32 {
    done((|| {
        let r = held(&account(h, rules::ACCOUNT_VIEW)?)?;
        not_null(&[out])?;
        ptr::write_u32(wide(out), r.access);
        Ok(())
    })())
}

/// `NTSTATUS LsaSetSystemAccessAccount(LSA_HANDLE AccountHandle, ULONG
/// SystemAccess)` (`ntlsa.h`): an undefined bit is
/// `STATUS_INVALID_PARAMETER` (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn LsaSetSystemAccessAccount(h: Ptr, bits: u32) -> u32 {
    done((|| {
        let s = account(h, rules::ACCOUNT_ADJUST_SYSTEM_ACCESS)?;
        if !rules::valid_system_access(bits) {
            return Err(INVALID_PARAMETER);
        }
        set_rights(&s, Rights { access: bits, ..held(&s)? })
    })())
}

/// `NTSTATUS LsaDelete(LSA_HANDLE ObjectHandle)` (`ntlsa.h`): deletes an
/// account and closes the handle (inferred); the policy cannot be deleted.
#[unsafe(no_mangle)]
pub extern "system" fn LsaDelete(h: Ptr) -> u32 {
    done((|| {
        let s = account(h, rtl::scm::DELETE)?;
        remove_account(&s)?;
        OPEN.remove(wide(h));
        Ok(())
    })())
}

// ---------------------------------------------------------------------------
// Security descriptors.

/// The first descriptors (inferred): everything for administrators, and
/// for everyone what the lookups need.
const POLICY_SDDL: &str = "O:BAG:SYD:(A;;0xf0fff;;;BA)(A;;0x20801;;;WD)";
const ACCOUNT_SDDL: &str = "O:BAG:SYD:(A;;0xf000f;;;BA)(A;;0x20000;;;WD)";

fn secured<T>(s: Option<&Sid>, f: impl FnOnce(&Secured) -> T) -> R<T> {
    match s {
        Some(s) => at_account(s, |key| f(&Secured { key, default: ACCOUNT_SDDL, mapping: &rules::ACCOUNT_MAPPING })),
        None => {
            let key = &[Part::Text(ROOT), Part::Text("\\Policy")];
            Ok(f(&Secured { key, default: POLICY_SDDL, mapping: &rules::POLICY_MAPPING }))
        }
    }
}

/// `NTSTATUS LsaQuerySecurityObject(LSA_HANDLE ObjectHandle,
/// SECURITY_INFORMATION SecurityInformation, PSECURITY_DESCRIPTOR
/// *SecurityDescriptor)` (`ntlsa.h`).
#[unsafe(no_mangle)]
pub extern "system" fn LsaQuerySecurityObject(h: Ptr, info: u32, out: Ptr) -> u32 {
    done((|| {
        let info = info & objsec::PARTS;
        let s = object(h, rtl::descriptor::query_access(info))?;
        not_null(&[out])?;
        if let Some(s) = &s {
            held(s)?;
        }
        let b = secured(s.as_ref(), |o| o.query(info))?.map_err(status)?;
        let mut p = Pack::new(false);
        p.raw(&b);
        give(&p, out)
    })())
}

/// `NTSTATUS LsaSetSecurityObject(LSA_HANDLE ObjectHandle,
/// SECURITY_INFORMATION SecurityInformation, PSECURITY_DESCRIPTOR
/// SecurityDescriptor)` (`ntlsa.h`): stored; nothing is checked against it.
#[unsafe(no_mangle)]
pub extern "system" fn LsaSetSecurityObject(h: Ptr, info: u32, sd: Ptr) -> u32 {
    done((|| {
        let info = info & objsec::PARTS;
        let s = object(h, rtl::descriptor::set_access(info))?;
        not_null(&[sd])?;
        if info == 0 {
            return Err(INVALID_PARAMETER);
        }
        if let Some(s) = &s {
            held(s)?;
        }
        secured(s.as_ref(), |o| o.change(info, wide(sd)))?.map_err(status)
    })())
}

// ---------------------------------------------------------------------------
// Private data.

/// The key of private data: names may be longer than a registry key's and
/// hold any character, so it is the SHA-256 of the name in upper case
/// (inferred: the case is ignored).
fn at_private<T>(name: &[u16], f: impl FnOnce(&[Part]) -> T) -> R<T> {
    let hash = store::hashed(name).ok_or(NO_MEMORY)?;
    Ok(f(&[Part::Text(ROOT), Part::Text("\\Secrets\\"), Part::Units(&hash)]))
}

fn private_name(h: Ptr, access: u32, name: Ptr) -> R<Units> {
    policy(h, access)?;
    let name = string(name)?;
    if name.is_empty() {
        return Err(INVALID_PARAMETER);
    }
    if rules::private_data_is_ours(&name) { Ok(name) } else { Err(ACCESS_DENIED) }
}

/// `NTSTATUS LsaStorePrivateData(LSA_HANDLE PolicyHandle,
/// PLSA_UNICODE_STRING KeyName, PLSA_UNICODE_STRING PrivateData)` (Learn):
/// NULL data deletes the key.
#[unsafe(no_mangle)]
pub extern "system" fn LsaStorePrivateData(h: Ptr, name: Ptr, data: Ptr) -> u32 {
    done((|| {
        let name = private_name(h, rules::CREATE_SECRET, name)?;
        if data == 0 {
            return at_private(&name, |path| store::delete_tree(HKLM, path))?.map_err(status);
        }
        let d = GuestPtr::<UnicodeString>::new(wide(data)).read();
        if d.buffer.is_null() && d.length != 0 {
            return Err(INVALID_PARAMETER);
        }
        // One byte more than the data: DPAPI takes no empty blob.
        let mut plain = engine::secret(usize::from(d.length) + 1).ok_or(NO_MEMORY)?;
        if d.length != 0 {
            ptr::read_bytes_into(GuestPtr::new(d.buffer.addr()), &mut plain[..usize::from(d.length)]);
        }
        let closed = engine::protect(&plain, true, false).ok_or(INSUFFICIENT_RESOURCES)?;
        at_private(&name, |path| Key::create(HKLM, path)?.0.set("Data", store::REG_BINARY, &closed))?.map_err(status)
    })())
}

/// `NTSTATUS LsaRetrievePrivateData(LSA_HANDLE PolicyHandle,
/// PLSA_UNICODE_STRING KeyName, PLSA_UNICODE_STRING *PrivateData)` (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn LsaRetrievePrivateData(h: Ptr, name: Ptr, out: Ptr) -> u32 {
    done((|| {
        let name = private_name(h, rules::GET_PRIVATE_INFORMATION, name)?;
        not_null(&[out])?;
        let k = at_private(&name, |path| Key::open(HKLM, path, false))?.map_err(status)?;
        let closed = k.binary("Data").ok_or(OBJECT_NAME_NOT_FOUND)?;
        let plain = engine::protect(&closed, true, true).ok_or(INTERNAL_DB_CORRUPTION)?;
        let data = plain.split_last().ok_or(INTERNAL_DB_CORRUPTION)?.1;
        let len = u16::try_from(data.len()).map_err(|_| INTERNAL_DB_CORRUPTION)?;
        let mut p = Pack::new(false);
        p.u16(len).u16(len).data(data, 2);
        give(&p, out)
    })())
}

// ---------------------------------------------------------------------------
// The policy's information.

/// `POLICY_INFORMATION_CLASS`.
mod class {
    pub const AUDIT_EVENTS: u32 = 2;
    pub const PRIMARY_DOMAIN: u32 = 3;
    pub const PD_ACCOUNT: u32 = 4;
    pub const ACCOUNT_DOMAIN: u32 = 5;
    pub const SERVER_ROLE: u32 = 6;
    pub const REPLICA_SOURCE: u32 = 7;
    pub const DNS_DOMAIN: u32 = 12;
    pub const DNS_DOMAIN_INT: u32 = 13;
    pub const LOCAL_ACCOUNT_DOMAIN: u32 = 14;
    pub const LAST: u32 = 16;
}

/// The computer is in no domain: the workgroup every installation starts in.
const WORKGROUP: &str = "WORKGROUP";
/// `PolicyServerRolePrimary`, the role of a computer in no domain.
const PRIMARY: u32 = 3;

fn query_information(h: Ptr, what: u32, out: Ptr) -> R<()> {
    /// The audit categories of `POLICY_AUDIT_EVENT_TYPE`.
    const CATEGORIES: usize = 9;
    policy(h, if what == class::AUDIT_EVENTS { rules::VIEW_AUDIT_INFORMATION } else { rules::VIEW_LOCAL_INFORMATION })?;
    not_null(&[out])?;
    let mut p = Pack::new(false);
    match what {
        // No auditing: `POLICY_AUDIT_EVENT_UNCHANGED` for each category.
        class::AUDIT_EVENTS => p.u8(0).data(&[0; 4 * CATEGORIES], 4).u32(CATEGORIES as u32),
        class::PRIMARY_DOMAIN => p.counted_text(WORKGROUP).null(),
        class::PD_ACCOUNT => p.counted_text(""),
        class::ACCOUNT_DOMAIN | class::LOCAL_ACCOUNT_DOMAIN => {
            let s = account::machine_domain().ok_or(INTERNAL_DB_CORRUPTION)?;
            let a = account::account_of_sid(&s).ok_or(INTERNAL_DB_CORRUPTION)?;
            p.counted(a.name.as_slice()).data(&s.0[..s.1], 4)
        }
        class::SERVER_ROLE => p.u32(PRIMARY),
        class::REPLICA_SOURCE => p.counted_text("").counted_text(""),
        class::DNS_DOMAIN | class::DNS_DOMAIN_INT => {
            p.counted_text(WORKGROUP).counted_text("").counted_text("").raw(&[0; 16]).null()
        }
        1..=class::LAST => return Err(NOT_IMPLEMENTED),
        _ => return Err(INVALID_PARAMETER),
    };
    give(&p, out)
}

/// `NTSTATUS LsaQueryInformationPolicy(LSA_HANDLE PolicyHandle,
/// POLICY_INFORMATION_CLASS InformationClass, PVOID *Buffer)` (Learn). The
/// classes Learn calls obsolete, and the modification times, are
/// `STATUS_NOT_IMPLEMENTED` (`limit lsa-classes`).
#[unsafe(no_mangle)]
pub extern "system" fn LsaQueryInformationPolicy(h: Ptr, class: u32, out: Ptr) -> u32 {
    done(query_information(h, class, out))
}

/// `NTSTATUS LsaSetInformationPolicy(LSA_HANDLE PolicyHandle,
/// POLICY_INFORMATION_CLASS InformationClass, PVOID Buffer)` (Learn): the
/// server role of a computer that is primary does not change, which Learn
/// says succeeds; nothing else can be set (`limit lsa-classes`).
#[unsafe(no_mangle)]
pub extern "system" fn LsaSetInformationPolicy(h: Ptr, what: u32, buffer: Ptr) -> u32 {
    done((|| {
        let access = match what {
            class::AUDIT_EVENTS => rules::SET_AUDIT_REQUIREMENTS,
            class::SERVER_ROLE => rules::SERVER_ADMIN,
            1..=class::LAST => rules::TRUST_ADMIN,
            _ => return policy(h, 0).and(Err(INVALID_PARAMETER)),
        };
        policy(h, access)?;
        not_null(&[buffer])?;
        if what == class::SERVER_ROLE {
            // `PolicyServerRoleBackup` is 2.
            return if matches!(ptr::read_u32(wide(buffer)), 2 | PRIMARY) { Ok(()) } else { Err(INVALID_PARAMETER) };
        }
        guest_common::log::log(&[b"LsaSetInformationPolicy: the policy cannot be changed"]);
        Err(NOT_IMPLEMENTED)
    })())
}

/// `PolicyDomainEfsInformation`, `PolicyDomainKerberosTicketInformation`.
fn domain_class(h: Ptr, class: u32, buffer: Ptr, access: u32) -> R<()> {
    policy(h, access)?;
    not_null(&[buffer])?;
    if matches!(class, 2 | 3) { Ok(()) } else { Err(INVALID_PARAMETER) }
}

/// `NTSTATUS LsaQueryDomainInformationPolicy(LSA_HANDLE PolicyHandle,
/// POLICY_DOMAIN_INFORMATION_CLASS InformationClass, PVOID *Buffer)`: a
/// computer in no domain has neither policy (inferred:
/// `STATUS_OBJECT_NAME_NOT_FOUND`).
#[unsafe(no_mangle)]
pub extern "system" fn LsaQueryDomainInformationPolicy(h: Ptr, class: u32, out: Ptr) -> u32 {
    done(domain_class(h, class, out, rules::VIEW_LOCAL_INFORMATION).and(Err(OBJECT_NAME_NOT_FOUND)))
}

/// `NTSTATUS LsaSetDomainInformationPolicy(LSA_HANDLE PolicyHandle,
/// POLICY_DOMAIN_INFORMATION_CLASS InformationClass, PVOID Buffer)`: there
/// is no domain to set it for (`limit lsa-classes`).
#[unsafe(no_mangle)]
pub extern "system" fn LsaSetDomainInformationPolicy(h: Ptr, class: u32, buffer: Ptr) -> u32 {
    done(domain_class(h, class, buffer, rules::SERVER_ADMIN).and(Err(NOT_IMPLEMENTED)))
}

/// `NTSTATUS LsaClearAuditLog(LSA_HANDLE PolicyHandle)` (`ntlsa.h`): the
/// LSA keeps no log (`limit lsa-classes`).
#[unsafe(no_mangle)]
pub extern "system" fn LsaClearAuditLog(h: Ptr) -> u32 {
    done(policy(h, rules::AUDIT_LOG_ADMIN).and(Err(NOT_IMPLEMENTED)))
}
