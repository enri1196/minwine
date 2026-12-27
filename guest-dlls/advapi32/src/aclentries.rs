//! ACLs built from `EXPLICIT_ACCESS` entries (M11, D844) and described as such
//! entries, and what they grant a trustee (D1281), over `rtl::secdesc` and
//! `rtl::aclinfo`. On Windows these are ntmarta's, reached through advapi32.
//! Each returns a Win32 error.

use alloc::vec::Vec;

use nt_types::abi::{ExplicitAccess, Plain, SecurityDescriptor, SecurityDescriptorRelative, Trustee};
use rtl::{aclinfo, secdesc};

use crate::account::trustee_name;
use crate::descriptor::{AclCopy, SdCopy, owned, sid_bytes};
use crate::error::{self, Win32};
use crate::imports::{LocalBlock, ProcessHeap};
use crate::ptr::{Acl, GuestPtr};
use crate::store::{self, Chars, Pack};
use crate::trustee::{Entries, IS_NAME, IS_OBJECTS_AND_SID, IS_SID, current_user, trustee};

// ---------------------------------------------------------------------------
// SetEntriesInAcl.

fn set_entries(entries: Entries, old: GuestPtr<Acl>, out: GuestPtr<GuestPtr<Acl>>) -> Result<(), Win32> {
    if out.is_null() || entries.missing() {
        return Err(Win32::INVALID_PARAMETER);
    }
    let entries = entries.read(false)?;
    if entries.is_empty() && old.is_null() {
        // Nothing to build: no ACL (Wine's tests, which ran on Windows).
        out.write(GuestPtr::null());
        return Ok(());
    }
    // An ACL at an odd address is no valid one (native run 52150693778, D1421).
    if !old.addr().is_multiple_of(2) {
        return Err(Win32::INVALID_PARAMETER);
    }
    let old = if old.is_null() { None } else { Some(AclCopy::read(old)?) };
    let old_at = old.as_ref().map(AclCopy::at);
    let old = old_at.as_ref().map(|at| secdesc::Acl { at });
    let acl = store::collect(|put| secdesc::set_entries(old, &entries, put).map_err(|e| Win32(e.win32())))?;
    store::hand(out, store::local(&acl)?);
    Ok(())
}

/// `DWORD SetEntriesInAclW(ULONG cCountOfExplicitEntries,
/// PEXPLICIT_ACCESS_W pListOfExplicitEntries, PACL OldAcl, PACL *NewAcl)`
/// (Learn): the entries merged into a copy of `OldAcl`
/// (`rtl::secdesc::set_entries`, the merge of `BuildSecurityDescriptorW`, by
/// what native run 51923981536 shows, D1401), in `LocalAlloc` memory. Trustees as
/// `BuildSecurityDescriptorW`'s (D794, D844, D1282); at most 32 entries.
#[unsafe(no_mangle)]
pub extern "system" fn SetEntriesInAclW(
    count: u32,
    list: GuestPtr<ExplicitAccess>,
    old: GuestPtr<Acl>,
    new: GuestPtr<GuestPtr<Acl>>,
) -> Win32 {
    set_entries(Entries { count, list, ansi: false }, old, new).into()
}

/// `SetEntriesInAclA`: as the W form, trustee names in ANSI.
#[unsafe(no_mangle)]
pub extern "system" fn SetEntriesInAclA(
    count: u32,
    list: GuestPtr<ExplicitAccess>,
    old: GuestPtr<Acl>,
    new: GuestPtr<GuestPtr<Acl>>,
) -> Win32 {
    set_entries(Entries { count, list, ansi: true }, old, new).into()
}

// ---------------------------------------------------------------------------
// The entries of an ACL.

/// Entries in a block for the program, and how many. There is no block for an
/// ACL without entries.
struct Described {
    count: u32,
    block: Option<LocalBlock>,
}

impl Described {
    const NONE: Described = Described { count: 0, block: None };

    /// The entries of `acl` as one block: the `EXPLICIT_ACCESS` array, the
    /// `OBJECTS_AND_SID` structures of its object entries, then the SIDs.
    fn of(acl: &[u8]) -> Result<Described, Win32> {
        let entries = aclinfo::explicit(acl).map_err(|e| Win32(e.win32()))?;
        let mut p = Pack::new(false);
        let mut objects = Vec::new_in(ProcessHeap::new());
        let mut count = 0;
        for e in entries {
            count += 1;
            p.align(size_of::<usize>()).u32(e.mask).u32(e.mode).u32(e.inheritance);
            // `TRUSTEE`: no multiple trustee, of type `TRUSTEE_IS_UNKNOWN`.
            let form = if e.objects.is_some() { IS_OBJECTS_AND_SID } else { IS_SID };
            p.null().u32(0).u32(form).u32(0);
            match e.objects {
                None => {
                    p.data(e.sid, 4);
                }
                Some(o) => {
                    objects.try_reserve(1).map_err(|_| Win32::NOT_ENOUGH_MEMORY)?;
                    objects.push((p.later(), o, e.sid));
                }
            }
        }
        if count == 0 {
            return Ok(Described::NONE);
        }
        for (at, (present, object, inherited), sid) in objects {
            p.here(at);
            p.u32(present).raw(&object).raw(&inherited).data(sid, 4);
        }
        Ok(Described { count, block: Some(p.give()?) })
    }
}

/// Store a block's address, NULL for none, where `out` says, if anywhere.
fn put<T>(out: GuestPtr<GuestPtr<T>>, block: Option<LocalBlock>) {
    if out.is_null() {
        return;
    }
    match block {
        Some(b) => store::hand(out, b),
        None => out.write(GuestPtr::null()),
    }
}

/// The trustees are SIDs, or `OBJECTS_AND_SID`s for object entries, so both
/// forms answer alike. No ACL, and an empty one, give 0 and NULL (native run
/// 52146788941, D1421).
fn explicit_entries(
    acl: GuestPtr<Acl>,
    count: GuestPtr<u32>,
    entries: GuestPtr<GuestPtr<ExplicitAccess>>,
) -> Result<(), Win32> {
    if count.is_null() || entries.is_null() {
        return Err(Win32::INVALID_PARAMETER);
    }
    let made = if acl.is_null() { Described::NONE } else { Described::of(AclCopy::sized(acl)?.bytes())? };
    count.write(made.count);
    put(entries, made.block);
    Ok(())
}

#[unsafe(no_mangle)]
pub extern "system" fn GetExplicitEntriesFromAclW(
    acl: GuestPtr<Acl>,
    count: GuestPtr<u32>,
    entries: GuestPtr<GuestPtr<ExplicitAccess>>,
) -> Win32 {
    explicit_entries(acl, count, entries).into()
}

#[unsafe(no_mangle)]
pub extern "system" fn GetExplicitEntriesFromAclA(
    acl: GuestPtr<Acl>,
    count: GuestPtr<u32>,
    entries: GuestPtr<GuestPtr<ExplicitAccess>>,
) -> Win32 {
    explicit_entries(acl, count, entries).into()
}

/// Run `f` over the ACL and the test for the trustee's SIDs, `None` for no
/// trustee.
fn rights<T: Default>(
    acl: GuestPtr<Acl>,
    who: GuestPtr<Trustee>,
    ansi: bool,
    f: impl FnOnce(&[u8], &dyn Fn(&[u8]) -> bool) -> Result<T, u32>,
) -> Result<T, Win32> {
    let Some(sid) = trustee(who, ansi)? else { return Ok(T::default()) };
    let user = current_user().ok_or(error::NONE_MAPPED)?;
    let holds = |s: &[u8]| aclinfo::is_member(sid_bytes(&sid), s, sid_bytes(&user));
    f(AclCopy::sized(acl)?.bytes(), &holds).map_err(Win32)
}

fn effective(acl: GuestPtr<Acl>, who: GuestPtr<Trustee>, access: GuestPtr<u32>, ansi: bool) -> Result<(), Win32> {
    /// What no ACL grants whoever asks.
    const EVERYTHING: u32 = 0x03FF_FFFF;
    access.write(if acl.is_null() { EVERYTHING } else { rights(acl, who, ansi, aclinfo::effective)? });
    Ok(())
}

/// The group members are the local account's (`rtl::aclinfo::is_member`);
/// generic rights come back as they are in the ACL. NULL arguments answer as
/// in native run 52146788941 (D1421): no ACL grants every right, no trustee is
/// no error, and nowhere to write is an access violation.
#[unsafe(no_mangle)]
pub extern "system" fn GetEffectiveRightsFromAclW(
    acl: GuestPtr<Acl>,
    who: GuestPtr<Trustee>,
    access: GuestPtr<u32>,
) -> Win32 {
    effective(acl, who, access, false).into()
}

#[unsafe(no_mangle)]
pub extern "system" fn GetEffectiveRightsFromAclA(
    acl: GuestPtr<Acl>,
    who: GuestPtr<Trustee>,
    access: GuestPtr<u32>,
) -> Win32 {
    effective(acl, who, access, true).into()
}

fn audited(
    acl: GuestPtr<Acl>,
    who: GuestPtr<Trustee>,
    success: GuestPtr<u32>,
    failure: GuestPtr<u32>,
    ansi: bool,
) -> Result<(), Win32> {
    let (s, f) = if acl.is_null() { (0, 0) } else { rights(acl, who, ansi, aclinfo::audited)? };
    success.write(s);
    failure.write(f);
    Ok(())
}

/// No ACL audits nothing (native run 52150693778, D1421).
#[unsafe(no_mangle)]
pub extern "system" fn GetAuditedPermissionsFromAclW(
    acl: GuestPtr<Acl>,
    who: GuestPtr<Trustee>,
    success: GuestPtr<u32>,
    failure: GuestPtr<u32>,
) -> Win32 {
    audited(acl, who, success, failure, false).into()
}

#[unsafe(no_mangle)]
pub extern "system" fn GetAuditedPermissionsFromAclA(
    acl: GuestPtr<Acl>,
    who: GuestPtr<Trustee>,
    success: GuestPtr<u32>,
    failure: GuestPtr<u32>,
) -> Win32 {
    audited(acl, who, success, failure, true).into()
}

// ---------------------------------------------------------------------------
// LookupSecurityDescriptorParts.

/// A name trustee and its name in one block. A SID without a name is no error
/// (run 51923981536, D1401); that its string stands for the name is inferred.
fn named_trustee(sid: &[u8], ansi: bool) -> Result<LocalBlock, Win32> {
    let name = trustee_name(&owned(sid).ok_or(error::NONE_MAPPED)?)?;
    let mut p = Pack::new(false);
    p.null().u32(0).u32(IS_NAME).u32(0).text(&Chars::new(name, ansi)?);
    p.give()
}

/// Where the parts of a descriptor go, NULL for what is not wanted.
struct PartsOut {
    owner: GuestPtr<GuestPtr<Trustee>>,
    group: GuestPtr<GuestPtr<Trustee>>,
    count: GuestPtr<u32>,
    access: GuestPtr<GuestPtr<ExplicitAccess>>,
    audit_count: GuestPtr<u32>,
    audit: GuestPtr<GuestPtr<ExplicitAccess>>,
}

impl PartsOut {
    /// Nothing is stored unless every part asked for was found: an owner or a
    /// group that the descriptor lacks is `ERROR_INVALID_SID` (native run
    /// 52146788941, D1421), and an ACL it lacks is NULL (run 52150693778). The
    /// owner and the group are named, the entries' trustees are SIDs, against
    /// Learn (run 52106714478, D1417).
    fn give(self, sd: GuestPtr<SecurityDescriptor>, ansi: bool) -> Result<(), Win32> {
        if sd.is_null()
            || self.count.is_null() != self.access.is_null()
            || self.audit_count.is_null() != self.audit.is_null()
        {
            return Err(Win32::INVALID_PARAMETER);
        }
        let copy = SdCopy::read(sd)?;
        let sd = copy.bytes();
        if !rtl::descriptor::valid_relative(sd, 0) {
            return Err(error::INVALID_SECURITY_DESCR);
        }
        let head = SecurityDescriptorRelative::read_from(sd).unwrap_or_default();
        let part = |wanted: bool, at: u32| sd.get(at as usize..).filter(|_| wanted && at != 0);
        let named = |wanted, at| match part(wanted, at) {
            None if wanted => Err(error::INVALID_SID),
            sid => sid.map(|b| named_trustee(b, ansi)).transpose(),
        };
        let entries = |wanted, at| part(wanted, at).map_or(Ok(Described::NONE), Described::of);
        let (owner, group) = (named(!self.owner.is_null(), head.owner)?, named(!self.group.is_null(), head.group)?);
        let access = entries(!self.access.is_null(), head.dacl)?;
        let audit = entries(!self.audit.is_null(), head.sacl)?;
        put(self.owner, owner);
        put(self.group, group);
        for (count, list, d) in [(self.count, self.access, access), (self.audit_count, self.audit, audit)] {
            if !count.is_null() {
                count.write(d.count);
            }
            put(list, d.block);
        }
        Ok(())
    }
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn LookupSecurityDescriptorPartsW(
    owner: GuestPtr<GuestPtr<Trustee>>,
    group: GuestPtr<GuestPtr<Trustee>>,
    count: GuestPtr<u32>,
    access: GuestPtr<GuestPtr<ExplicitAccess>>,
    audit_count: GuestPtr<u32>,
    audit: GuestPtr<GuestPtr<ExplicitAccess>>,
    sd: GuestPtr<SecurityDescriptor>,
) -> Win32 {
    PartsOut { owner, group, count, access, audit_count, audit }.give(sd, false).into()
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn LookupSecurityDescriptorPartsA(
    owner: GuestPtr<GuestPtr<Trustee>>,
    group: GuestPtr<GuestPtr<Trustee>>,
    count: GuestPtr<u32>,
    access: GuestPtr<GuestPtr<ExplicitAccess>>,
    audit_count: GuestPtr<u32>,
    audit: GuestPtr<GuestPtr<ExplicitAccess>>,
    sd: GuestPtr<SecurityDescriptor>,
) -> Win32 {
    PartsOut { owner, group, count, access, audit_count, audit }.give(sd, true).into()
}
