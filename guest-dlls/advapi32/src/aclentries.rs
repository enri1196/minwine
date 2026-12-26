//! ACLs described as `EXPLICIT_ACCESS` entries, and what they grant a
//! trustee (M11, D1281), over `rtl::aclinfo`. On Windows these are
//! ntmarta's, reached through advapi32. Each returns a Win32 error.

use guest_common::ptr::{self, GuestPtr, addr_of, write_ptr, write_u32};
use nt_types::abi::{Acl, ExplicitAccess, ObjectsAndSid, Plain, SecurityDescriptorRelative, Trustee};
use nt_types::{Ptr, narrow, wide};
use rtl::aclinfo::{self, Explicit};
use rtl::secdesc::Sid;

use crate::account::{FULL_NAME, full_name};
use crate::ansi::to_ansi;
use crate::imports::LocalBlock;
use crate::security::{current_user, relative_copy, trustee_sid};

const SUCCESS: u32 = 0;
const NOT_ENOUGH_MEMORY: u32 = 8;
const INVALID_PARAMETER: u32 = 87;
const NONE_MAPPED: u32 = 1332;
const INVALID_ACL: u32 = 1336;
const INVALID_SECURITY_DESCR: u32 = 1338;
/// `TRUSTEE_FORM`.
const IS_SID: u32 = 0;
const IS_NAME: u32 = 1;
const IS_OBJECTS_AND_SID: u32 = 3;

/// The bytes of the ACL at `p`, as many as its header says.
pub(crate) fn acl_at<'a>(p: u64) -> Result<&'a [u8], u32> {
    let size = Acl::read_from(ptr::bytes(p, Acl::SIZE)).map_or(0, |h| usize::from(h.acl_size));
    if size < Acl::SIZE { Err(INVALID_ACL) } else { Ok(ptr::bytes(p, size)) }
}

/// How a list names its trustees.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Named {
    BySid,
    Unicode,
    Ansi,
}

/// The name of `sid` at `out` (0: only measured), and its size in bytes with
/// the NUL. A SID without a name is no error (run 51923981536, D1331); that
/// its string stands for the name is inferred.
fn put_name(sid: &[u8], how: Named, out: u64) -> Result<u32, u32> {
    let mut s: Sid = ([0; rtl::sid::length(rtl::sid::MAX_SUB_AUTHORITIES)], sid.len());
    s.0.get_mut(..sid.len()).ok_or(NONE_MAPPED)?.copy_from_slice(sid);
    let (mut name, len) = full_name(&s).or_else(|| text_of(sid)).ok_or(NONE_MAPPED)?;
    if how == Named::Ansi {
        let need = to_ansi(addr_of(&mut name), 0, 0);
        return Ok(if out == 0 { need } else { to_ansi(addr_of(&mut name), out, need) });
    }
    let bytes = 2 * (len as u32 + 1);
    if out != 0 {
        ptr::copy(out, addr_of(&mut name), bytes.into());
    }
    Ok(bytes)
}

/// The string of `sid`.
fn text_of(sid: &[u8]) -> Option<([u16; FULL_NAME], usize)> {
    let (mut out, mut n) = ([0; FULL_NAME], 0);
    rtl::sidstr::format(sid, &mut |u| {
        // The last one stays the NUL.
        if n + 1 < FULL_NAME {
            out[n] = u;
            n += 1;
        }
    })
    .ok()?;
    Some((out, n))
}

/// The SID, or its name, that an entry's trustee points to.
fn put_trustee(e: &Explicit, how: Named, out: u64) -> Result<u32, u32> {
    if how != Named::BySid {
        return put_name(e.sid, how, out);
    }
    if out != 0 {
        ptr::write_bytes(GuestPtr::new(out), e.sid);
    }
    Ok(e.sid.len() as u32)
}

/// The entries of `acl` as one block: the `EXPLICIT_ACCESS` array, the
/// `OBJECTS_AND_SID` structures of its object entries, then the SIDs or
/// names. No block for an ACL without entries.
fn list(acl: &[u8], how: Named) -> Result<(u32, Option<LocalBlock>), u32> {
    let entries = aclinfo::explicit(acl).map_err(rtl::acl::Error::win32)?;
    let with_objects = |e: &Explicit| if how == Named::BySid { e.objects } else { None };
    let (mut count, mut objects, mut tail) = (0u32, 0u64, 0u64);
    for e in entries.clone() {
        count += 1;
        objects += u64::from(with_objects(&e).is_some());
        tail += u64::from(put_trustee(&e, how, 0)?);
    }
    if count == 0 {
        return Ok((0, None));
    }
    let array = u64::from(count) * ExplicitAccess::SIZE as u64;
    let block = LocalBlock::new(array + objects * ObjectsAndSid::SIZE as u64 + tail).ok_or(NOT_ENOUGH_MEMORY)?;
    let mut object = block.addr() + array;
    let mut who = object + objects * ObjectsAndSid::SIZE as u64;
    for (i, e) in entries.enumerate() {
        let (mut form, mut name) = (if how == Named::BySid { IS_SID } else { IS_NAME }, who);
        if let Some((present, ty, inherited)) = with_objects(&e) {
            GuestPtr::<ObjectsAndSid>::new(object).write(ObjectsAndSid {
                objects_present: present,
                object_type_guid: ty,
                inherited_object_type_guid: inherited,
                sid: narrow(who),
                ..Default::default()
            });
            (form, name) = (IS_OBJECTS_AND_SID, object);
            object += ObjectsAndSid::SIZE as u64;
        }
        who += u64::from(put_trustee(&e, how, who)?);
        GuestPtr::<ExplicitAccess>::new(block.addr()).add(i).write(ExplicitAccess {
            access_permissions: e.mask,
            access_mode: e.mode,
            inheritance: e.inheritance,
            trustee_form: form,
            trustee_name: narrow(name),
            ..Default::default()
        });
    }
    Ok((count, Some(block)))
}

fn code(r: Result<(), u32>) -> u32 {
    r.err().unwrap_or(SUCCESS)
}

fn raw(b: Option<LocalBlock>) -> u64 {
    b.map_or(0, LocalBlock::into_raw)
}

/// The trustees are SIDs, or `OBJECTS_AND_SID`s for object entries, so both
/// forms answer alike. No ACL, and an empty one, give 0 and NULL (inferred).
fn explicit_entries(acl: Ptr, count: Ptr, entries: Ptr) -> u32 {
    if count == 0 || entries == 0 {
        return INVALID_PARAMETER;
    }
    let made = if acl == 0 { Ok((0, None)) } else { acl_at(wide(acl)).and_then(|a| list(a, Named::BySid)) };
    code(made.map(|(n, block)| {
        write_u32(wide(count), n);
        write_ptr(wide(entries), raw(block));
    }))
}

#[unsafe(no_mangle)]
pub extern "system" fn GetExplicitEntriesFromAclW(acl: Ptr, count: Ptr, entries: Ptr) -> u32 {
    explicit_entries(acl, count, entries)
}

#[unsafe(no_mangle)]
pub extern "system" fn GetExplicitEntriesFromAclA(acl: Ptr, count: Ptr, entries: Ptr) -> u32 {
    explicit_entries(acl, count, entries)
}

/// Run `f` over the ACL and the test for the trustee's SIDs. A NULL
/// argument is `ERROR_INVALID_PARAMETER` (inferred).
fn rights<T>(
    acl: Ptr,
    trustee: Ptr,
    unicode: bool,
    f: impl FnOnce(&[u8], &dyn Fn(&[u8]) -> bool) -> Result<T, u32>,
) -> Result<T, u32> {
    if acl == 0 || trustee == 0 {
        return Err(INVALID_PARAMETER);
    }
    let t = GuestPtr::<Trustee>::new(wide(trustee)).read();
    let sid = trustee_sid(wide(t.multiple_trustee), t.trustee_form, wide(t.name), unicode)?;
    let user = current_user().ok_or(NONE_MAPPED)?;
    let holds = |s: &[u8]| aclinfo::is_member(&sid.0[..sid.1], s, &user.0[..user.1]);
    f(acl_at(wide(acl))?, &holds)
}

fn effective(acl: Ptr, trustee: Ptr, access: Ptr, unicode: bool) -> u32 {
    if access == 0 {
        return INVALID_PARAMETER;
    }
    code(rights(acl, trustee, unicode, aclinfo::effective).map(|a| write_u32(wide(access), a)))
}

/// The group members are the local account's (`rtl::aclinfo::is_member`);
/// generic rights come back as they are in the ACL.
#[unsafe(no_mangle)]
pub extern "system" fn GetEffectiveRightsFromAclW(acl: Ptr, trustee: Ptr, access: Ptr) -> u32 {
    effective(acl, trustee, access, true)
}

#[unsafe(no_mangle)]
pub extern "system" fn GetEffectiveRightsFromAclA(acl: Ptr, trustee: Ptr, access: Ptr) -> u32 {
    effective(acl, trustee, access, false)
}

fn audited(acl: Ptr, trustee: Ptr, success: Ptr, failure: Ptr, unicode: bool) -> u32 {
    if success == 0 || failure == 0 {
        return INVALID_PARAMETER;
    }
    code(rights(acl, trustee, unicode, aclinfo::audited).map(|(s, f)| {
        write_u32(wide(success), s);
        write_u32(wide(failure), f);
    }))
}

#[unsafe(no_mangle)]
pub extern "system" fn GetAuditedPermissionsFromAclW(acl: Ptr, trustee: Ptr, success: Ptr, failure: Ptr) -> u32 {
    audited(acl, trustee, success, failure, true)
}

#[unsafe(no_mangle)]
pub extern "system" fn GetAuditedPermissionsFromAclA(acl: Ptr, trustee: Ptr, success: Ptr, failure: Ptr) -> u32 {
    audited(acl, trustee, success, failure, false)
}

/// A name trustee and its name in one block.
fn named_trustee(sid: &[u8], how: Named) -> Result<LocalBlock, u32> {
    let size = put_name(sid, how, 0)?;
    let block = LocalBlock::new(Trustee::SIZE as u64 + u64::from(size)).ok_or(NOT_ENOUGH_MEMORY)?;
    let name = block.addr() + Trustee::SIZE as u64;
    put_name(sid, how, name)?;
    let t = Trustee { trustee_form: IS_NAME, name: narrow(name), ..Default::default() };
    GuestPtr::<Trustee>::new(block.addr()).write(t);
    Ok(block)
}

/// Nothing is stored unless every part asked for was found. A part the
/// descriptor lacks is NULL (inferred). The object types of an object entry have
/// no place in the name form Learn gives, and are dropped.
#[allow(clippy::too_many_arguments)]
fn parts(owner: Ptr, group: Ptr, n: Ptr, access: Ptr, audit_n: Ptr, audit: Ptr, sd: Ptr, how: Named) -> u32 {
    if sd == 0 || (n == 0) != (access == 0) || (audit_n == 0) != (audit == 0) {
        return INVALID_PARAMETER;
    }
    let found = (|| {
        let copy = relative_copy(wide(sd)).ok_or(NOT_ENOUGH_MEMORY)?;
        let sd = ptr::bytes(copy.addr(), copy.size());
        if !rtl::descriptor::valid_relative(sd, 0) {
            return Err(INVALID_SECURITY_DESCR);
        }
        let head = SecurityDescriptorRelative::read_from(sd).unwrap_or_default();
        let trustee = |out: Ptr, at: u32| {
            let sid = (out != 0 && at != 0).then(|| sd.get(at as usize..).and_then(rtl::sid::first)).flatten();
            sid.map(|s| named_trustee(s, how)).transpose()
        };
        let entries = |out: Ptr, at: u32| match sd.get(at as usize..) {
            Some(acl) if out != 0 && at != 0 => list(acl, how),
            _ => Ok((0, None)),
        };
        Ok((
            trustee(owner, head.owner)?,
            trustee(group, head.group)?,
            entries(access, head.dacl)?,
            entries(audit, head.sacl)?,
        ))
    })();
    code(found.map(|(o, g, (dn, d), (sn, s))| {
        for (out, block) in [(owner, o), (group, g), (access, d), (audit, s)] {
            if out != 0 {
                write_ptr(wide(out), raw(block));
            }
        }
        for (out, count) in [(n, dn), (audit_n, sn)] {
            if out != 0 {
                write_u32(wide(out), count);
            }
        }
    }))
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn LookupSecurityDescriptorPartsW(
    owner: Ptr,
    group: Ptr,
    count: Ptr,
    access: Ptr,
    audit_count: Ptr,
    audit: Ptr,
    sd: Ptr,
) -> u32 {
    parts(owner, group, count, access, audit_count, audit, sd, Named::Unicode)
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn LookupSecurityDescriptorPartsA(
    owner: Ptr,
    group: Ptr,
    count: Ptr,
    access: Ptr,
    audit_count: Ptr,
    audit: Ptr,
    sd: Ptr,
) -> u32 {
    parts(owner, group, count, access, audit_count, audit, sd, Named::Ansi)
}
