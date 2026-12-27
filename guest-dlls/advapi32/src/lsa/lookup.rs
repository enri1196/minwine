//! Names, SIDs and privileges.

use alloc::vec::Vec;

use nt_types::abi::{Luid, UnicodeString};
use nt_types::{NtStatus, Ptr};
use rtl::lsa as rules;
use rtl::privilege;

use super::{INTERNAL_DB_CORRUPTION, counted, done, either, give, local, not_null, sid, status, string};
use crate::descriptor::SidBytes;
use crate::handle::LsaHandle;
use crate::imports::ProcessHeap;
use crate::ptr::{GuestPtr, GuestSlice, PTR_BYTES, Sid};
use crate::store::{self, Pack, Units};
use crate::{account, trustee};

const NONE_MAPPED: NtStatus = NtStatus(0xC000_0073);
const TOO_MANY_NAMES: NtStatus = NtStatus(0xC000_00CD);
const TOO_MANY_SIDS: NtStatus = NtStatus(0xC000_017E);

/// `SidTypeUnknown`, `SidTypeDomain`.
const UNKNOWN: u32 = 8;
const USE_DOMAIN: u32 = rtl::account::USE_DOMAIN as u32;
const LANG_EN_US: u16 = 0x0409;

/// The domains a lookup refers to, each once.
struct Domains(Vec<(SidBytes, Units), ProcessHeap>);

impl Domains {
    fn new() -> Domains {
        Domains(Vec::new_in(ProcessHeap::new()))
    }

    fn index(&mut self, sid: SidBytes, name: &[u16]) -> Result<u32, NtStatus> {
        if let Some(i) = self.0.iter().position(|d| d.0 == sid) {
            return Ok(i as u32);
        }
        self.0.try_reserve(1).map_err(|_| NtStatus::NO_MEMORY)?;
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

/// Where a lookup's two answers go.
struct Out {
    /// `LSA_REFERENCED_DOMAIN_LIST *`.
    domains: GuestPtr<GuestPtr<u8>>,
    /// An array of `LSA_TRANSLATED_NAME`, `LSA_TRANSLATED_SID` or its second
    /// version.
    list: GuestPtr<GuestPtr<u8>>,
}

/// Both answers of a lookup, and the status of `mapped` of `count`. They
/// are given even when nothing was mapped (Learn).
fn translated(domains: &Domains, list: &Pack, out: &Out, mapped: u32, count: u32) -> Result<NtStatus, NtStatus> {
    let blocks = (domains.pack().give().map_err(status)?, list.give().map_err(status)?);
    out.domains.write(GuestPtr::new(blocks.0.into_raw()));
    out.list.write(GuestPtr::new(blocks.1.into_raw()));
    Ok(match mapped {
        0 => NONE_MAPPED,
        m if m == count => NtStatus::SUCCESS,
        _ => NtStatus::SOME_NOT_MAPPED,
    })
}

fn lookup_names(h: LsaHandle, names: GuestSlice<UnicodeString>, out: &Out, whole: bool) -> Result<NtStatus, NtStatus> {
    /// Learn: at most 1000 names.
    const MAX: usize = 1000;
    h.policy(rules::LOOKUP_NAMES)?;
    not_null(out.domains)?;
    not_null(out.list)?;
    if names.len() > MAX {
        return Err(TOO_MANY_NAMES);
    }
    if !names.is_empty() {
        not_null(names.ptr())?;
    }
    let mut domains = Domains::new();
    let mut p = Pack::new(false);
    let mut mapped = 0;
    for name in names.iter() {
        let name = counted(name)?;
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
    translated(&domains, &p, out, mapped, names.len() as u32)
}

/// `NTSTATUS LsaLookupNames(LSA_HANDLE PolicyHandle, ULONG Count,
/// PLSA_UNICODE_STRING Names, PLSA_REFERENCED_DOMAIN_LIST
/// *ReferencedDomains, PLSA_TRANSLATED_SID *Sids)` (Learn), over the
/// accounts `LookupAccountNameW` knows.
#[unsafe(no_mangle)]
pub extern "system" fn LsaLookupNames(
    h: LsaHandle,
    count: u32,
    names: GuestPtr<UnicodeString>,
    domains: GuestPtr<GuestPtr<u8>>,
    sids: GuestPtr<GuestPtr<u8>>,
) -> NtStatus {
    either(lookup_names(h, GuestSlice::new(names, count as usize), &Out { domains, list: sids }, false))
}

/// `NTSTATUS LsaLookupNames2(LSA_HANDLE PolicyHandle, ULONG Flags, ULONG
/// Count, PLSA_UNICODE_STRING Names, PLSA_REFERENCED_DOMAIN_LIST
/// *ReferencedDomains, PLSA_TRANSLATED_SID2 *Sids)` (Learn). Its flag looks
/// on this computer only, as every lookup here does.
#[unsafe(no_mangle)]
pub extern "system" fn LsaLookupNames2(
    h: LsaHandle,
    flags: u32,
    count: u32,
    names: GuestPtr<UnicodeString>,
    domains: GuestPtr<GuestPtr<u8>>,
    sids: GuestPtr<GuestPtr<u8>>,
) -> NtStatus {
    /// `LSA_LOOKUP_ISOLATED_AS_LOCAL`.
    const ISOLATED_AS_LOCAL: u32 = 0x8000_0000;
    if flags & !ISOLATED_AS_LOCAL != 0 {
        return NtStatus::INVALID_PARAMETER;
    }
    either(lookup_names(h, GuestSlice::new(names, count as usize), &Out { domains, list: sids }, true))
}

pub fn sid_text(s: &SidBytes) -> Result<Units, NtStatus> {
    let mut v = store::new_units();
    // `S-1-`, an authority in hex, and 15 sub-authorities of 11 units.
    v.try_reserve(4 + 14 + 15 * 11).map_err(|_| NtStatus::NO_MEMORY)?;
    rtl::sidstr::format(&s.0[..s.1], &mut |u| v.push(u)).map_err(|_| NtStatus::INVALID_SID)?;
    Ok(v)
}

/// What the lookup says of a SID with no name (Learn): in a known domain, this
/// computer or BUILTIN, the relative id as 8 hexadecimal digits, else the whole
/// SID and no domain (native run 52144912557, D1421).
fn unmapped(s: &SidBytes, domains: &mut Domains) -> Result<(Units, u32), NtStatus> {
    /// S-1-5-32.
    const BUILTIN: [u8; 12] = [1, 1, 0, 0, 0, 0, 0, 5, 32, 0, 0, 0];
    let machine = account::machine_domain();
    let is_known = |d: &SidBytes| d.0[..d.1] == BUILTIN || machine.is_some_and(|m| m == *d);
    let known = rules::domain_of(&s.0[..s.1], false).filter(|(d, _)| is_known(d));
    let Some((domain, rid)) = known else { return Ok((sid_text(s)?, u32::MAX)) };
    let name = account::account_of_sid(&domain).ok_or(INTERNAL_DB_CORRUPTION)?;
    let mut digits = [0u16; 8];
    for (i, d) in digits.iter_mut().enumerate() {
        *d = b"0123456789ABCDEF"[(rid >> (28 - 4 * i) & 0xF) as usize].into();
    }
    Ok((store::copy_units(&digits).map_err(status)?, domains.index(domain, name.name.as_slice())?))
}

fn lookup_sids(h: LsaHandle, sids: GuestSlice<GuestPtr<Sid>>, out: &Out) -> Result<NtStatus, NtStatus> {
    /// Learn: at most 20480 SIDs.
    const MAX: usize = 20480;
    h.policy(rules::LOOKUP_NAMES)?;
    not_null(out.domains)?;
    not_null(out.list)?;
    if sids.len() > MAX {
        return Err(TOO_MANY_SIDS);
    }
    if !sids.is_empty() {
        not_null(sids.ptr())?;
    }
    let mut domains = Domains::new();
    let mut p = Pack::new(false);
    let mut mapped = 0;
    for s in sids.iter() {
        let s = sid(s)?;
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
    translated(&domains, &p, out, mapped, sids.len() as u32)
}

/// `NTSTATUS LsaLookupSids(LSA_HANDLE PolicyHandle, ULONG Count, PSID
/// *Sids, PLSA_REFERENCED_DOMAIN_LIST *ReferencedDomains,
/// PLSA_TRANSLATED_NAME *Names)` (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn LsaLookupSids(
    h: LsaHandle,
    count: u32,
    sids: GuestPtr<GuestPtr<Sid>>,
    domains: GuestPtr<GuestPtr<u8>>,
    names: GuestPtr<GuestPtr<u8>>,
) -> NtStatus {
    either(lookup_sids(h, GuestSlice::new(sids, count as usize), &Out { domains, list: names }))
}

/// `NTSTATUS LsaLookupSids2(LSA_HANDLE PolicyHandle, ULONG LookupOptions,
/// ULONG Count, PSID *Sids, PLSA_REFERENCED_DOMAIN_LIST *ReferencedDomains,
/// PLSA_TRANSLATED_NAME *Names)` (Learn). The options choose between
/// internet and local names; every account here is local. Which bits exist
/// is not checked: the header has no values for them.
#[unsafe(no_mangle)]
pub extern "system" fn LsaLookupSids2(
    h: LsaHandle,
    _options: u32,
    count: u32,
    sids: GuestPtr<GuestPtr<Sid>>,
    domains: GuestPtr<GuestPtr<u8>>,
    names: GuestPtr<GuestPtr<u8>>,
) -> NtStatus {
    either(lookup_sids(h, GuestSlice::new(sids, count as usize), &Out { domains, list: names }))
}

/// `NTSTATUS LsaGetUserName(PLSA_UNICODE_STRING *UserName,
/// PLSA_UNICODE_STRING *DomainName)` (`ntlsa.h`): the caller's names, the
/// domain's optional.
#[unsafe(no_mangle)]
pub extern "system" fn LsaGetUserName(
    user: GuestPtr<GuestPtr<UnicodeString>>,
    domain: GuestPtr<GuestPtr<UnicodeString>>,
) -> NtStatus {
    done(not_null(user).and_then(|()| {
        let a = trustee::current_user().and_then(|s| account::account_of_sid(&s)).ok_or(NONE_MAPPED)?;
        let mut names = [Pack::new(false), Pack::new(false)];
        names[0].counted(a.name.as_slice());
        names[1].counted(a.domain.as_slice());
        // Both blocks before the first is given: a failure leaves none behind.
        let blocks = (names[0].give().map_err(status)?, names[1].give().map_err(status)?);
        if !domain.is_null() {
            domain.write(GuestPtr::new(blocks.1.into_raw()));
        }
        user.write(GuestPtr::new(blocks.0.into_raw()));
        Ok(())
    }))
}

/// `NTSTATUS LsaGetRemoteUserName(PLSA_UNICODE_STRING SystemName,
/// PLSA_UNICODE_STRING *UserName, PLSA_UNICODE_STRING *DomainName)`
/// (`ntlsa.h`): this computer only.
#[unsafe(no_mangle)]
pub extern "system" fn LsaGetRemoteUserName(
    system: GuestPtr<UnicodeString>,
    user: GuestPtr<GuestPtr<UnicodeString>>,
    domain: GuestPtr<GuestPtr<UnicodeString>>,
) -> NtStatus {
    local(system).map_or_else(|e| e, |()| LsaGetUserName(user, domain))
}

/// `NTSTATUS LsaManageSidNameMapping(LSA_SID_NAME_MAPPING_OPERATION_TYPE
/// OpType, PLSA_SID_NAME_MAPPING_OPERATION_INPUT OpInput,
/// PLSA_SID_NAME_MAPPING_OPERATION_OUTPUT *OpOutput)`: no mapping can be
/// added or removed (`limit lsa-mappings`), which is Learn's
/// `STATUS_INVALID_PARAMETER`.
#[unsafe(no_mangle)]
pub extern "system" fn LsaManageSidNameMapping(_op: u32, _input: Ptr, out: GuestPtr<Ptr>) -> NtStatus {
    if !out.is_null() {
        out.write(0);
    }
    guest_common::log::log(&[b"LsaManageSidNameMapping: minwine keeps no such mappings"]);
    NtStatus::INVALID_PARAMETER
}

// ---------------------------------------------------------------------------
// Privileges.

/// `NTSTATUS LsaLookupPrivilegeValue(LSA_HANDLE PolicyHandle,
/// PLSA_UNICODE_STRING Name, PLUID Value)` (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn LsaLookupPrivilegeValue(
    h: LsaHandle,
    name: GuestPtr<UnicodeString>,
    luid: GuestPtr<Luid>,
) -> NtStatus {
    done((|| {
        h.policy(rules::LOOKUP_NAMES)?;
        not_null(luid)?;
        let low = privilege::lookup(string(name)?.iter().copied()).ok_or(NtStatus::NO_SUCH_PRIVILEGE)?;
        luid.write(Luid { low_part: low, high_part: 0 });
        Ok(())
    })())
}

/// `NTSTATUS LsaLookupPrivilegeName(LSA_HANDLE PolicyHandle, PLUID Value,
/// PLSA_UNICODE_STRING *Name)` (`ntlsa.h`).
#[unsafe(no_mangle)]
pub extern "system" fn LsaLookupPrivilegeName(
    h: LsaHandle,
    luid: GuestPtr<Luid>,
    name: GuestPtr<GuestPtr<UnicodeString>>,
) -> NtStatus {
    done((|| {
        h.policy(rules::LOOKUP_NAMES)?;
        not_null(luid)?;
        not_null(name)?;
        let v = luid.read();
        let text = privilege::name(v.low_part, v.high_part).ok_or(NtStatus::NO_SUCH_PRIVILEGE)?;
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
pub extern "system" fn LsaLookupPrivilegeDisplayName(
    h: LsaHandle,
    name: GuestPtr<UnicodeString>,
    display: GuestPtr<GuestPtr<UnicodeString>>,
    language: GuestPtr<u16>,
) -> NtStatus {
    done((|| {
        h.policy(rules::LOOKUP_NAMES)?;
        not_null(display)?;
        not_null(language)?;
        let text = privilege::display(string(name)?.iter().copied()).ok_or(NtStatus::NO_SUCH_PRIVILEGE)?;
        let mut p = Pack::new(false);
        p.counted_text(text);
        give(&p, display)?;
        language.write(LANG_EN_US);
        Ok(())
    })())
}

/// The part of an enumeration that `context` and `preferred` ask for, and
/// the status: `STATUS_MORE_ENTRIES` until the last part, and
/// `STATUS_NO_MORE_ENTRIES` after it. The context is an index.
pub fn part(
    context: GuestPtr<u32>,
    sizes: impl Iterator<Item = usize>,
    len: usize,
    preferred: u32,
) -> Result<(usize, usize, NtStatus), NtStatus> {
    let start = context.read() as usize;
    if start >= len {
        return Err(NtStatus::NO_MORE_ENTRIES);
    }
    let end = rules::page(sizes, start, preferred as usize);
    Ok((start, end, if end == len { NtStatus::SUCCESS } else { NtStatus::MORE_ENTRIES }))
}

/// `NTSTATUS LsaEnumeratePrivileges(LSA_HANDLE PolicyHandle,
/// PLSA_ENUMERATION_HANDLE EnumerationContext, PVOID *Buffer, ULONG
/// PreferedMaximumLength, PULONG CountReturned)` (`ntlsa.h`): an array of
/// `POLICY_PRIVILEGE_DEFINITION`.
#[unsafe(no_mangle)]
pub extern "system" fn LsaEnumeratePrivileges(
    h: LsaHandle,
    context: GuestPtr<u32>,
    out: GuestPtr<GuestPtr<u8>>,
    preferred: u32,
    count: GuestPtr<u32>,
) -> NtStatus {
    either((|| {
        h.policy(rules::VIEW_LOCAL_INFORMATION)?;
        not_null(context)?;
        not_null(out)?;
        not_null(count)?;
        let list = privilege::PRIVILEGES;
        let sizes = list.iter().map(|p| 24 + 2 * p.0.len());
        let (start, end, st) = part(context, sizes, list.len(), preferred)?;
        let mut p = Pack::new(false);
        for &(name, luid) in &list[start..end] {
            p.counted_text(name).u32(luid).u32(0);
        }
        give(&p, out)?;
        context.write(end as u32);
        count.write((end - start) as u32);
        Ok(st)
    })())
}
