//! Access control lists (M11, D1273). The rules are `rtl::acl`'s; this
//! module reads and writes the program's memory.

use nt_types::abi::{Acl, Plain};
use nt_types::{NtStatus, Ptr, wide};
use rtl::acl::{self, Ace, Error};
use rtl::claims::{self, Value};

use crate::heap::HeapBlock;
use crate::ptr::{self, GuestPtr, read_u32, write_u32};
use crate::secabi::{AclSizeInformation, Claim, Claims, OctetString};
use crate::sid::{checked, status};

/// The bytes of the ACL at `p`: its header's `AclSize` of them, the header
/// alone when that is less. The caller must not write them while the slice
/// is alive.
pub(crate) fn at<'a>(p: u64) -> &'a [u8] {
    if p == 0 {
        return &[];
    }
    ptr::bytes(p, header(p).map_or(0, |h| h.acl_size.into()).max(Acl::SIZE))
}

/// The header of the ACL at `p`.
fn header(p: u64) -> Option<Acl> {
    Acl::read_from(ptr::bytes(p, Acl::SIZE))
}

fn write_header(p: u64, h: &Acl) {
    let mut b = [0u8; Acl::SIZE];
    h.write_to(&mut b);
    ptr::write_bytes(GuestPtr::new(p), &b);
}

#[unsafe(no_mangle)]
pub extern "system" fn RtlCreateAcl(p: Ptr, len: u32, revision: u32) -> u32 {
    status(acl::init_acl(len, revision).map(|h| write_header(wide(p), &h)))
}

#[unsafe(no_mangle)]
pub extern "system" fn RtlValidAcl(p: Ptr) -> u8 {
    acl::valid(at(wide(p))).into()
}

/// `BOOLEAN RtlOwnerAcesPresent(PACL pAcl)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlOwnerAcesPresent(p: Ptr) -> u8 {
    acl::has_owner_rights(at(wide(p))).into()
}

/// Append `ace` to the ACL at `p`.
fn append(p: Ptr, revision: u32, ace: &Ace) -> Result<(), Error> {
    let p = wide(p);
    acl::add(&|i| GuestPtr::new(p).add(i).read(), revision, ace, &mut |o, b| {
        ptr::write_bytes(GuestPtr::new(p + o as u64), b)
    })
}

/// Append an entry of the plain shape, its flags checked against the
/// inheritance ones and `extra`.
fn plain(p: Ptr, revision: u32, ty: u8, (flags, extra): (u32, u32), mask: u32, s: Ptr) -> u32 {
    status((|| {
        let s = checked(wide(s))?;
        append(p, revision, &Ace::plain(ty, acl::check_flags(flags, extra)?, mask, s))
    })())
}

#[unsafe(no_mangle)]
pub extern "system" fn RtlAddAccessAllowedAce(p: Ptr, revision: u32, mask: u32, s: Ptr) -> u32 {
    RtlAddAccessAllowedAceEx(p, revision, 0, mask, s)
}

#[unsafe(no_mangle)]
pub extern "system" fn RtlAddAccessAllowedAceEx(p: Ptr, revision: u32, flags: u32, mask: u32, s: Ptr) -> u32 {
    plain(p, revision, acl::ACCESS_ALLOWED_ACE_TYPE, (flags, acl::CRITICAL), mask, s)
}

#[unsafe(no_mangle)]
pub extern "system" fn RtlAddAccessDeniedAce(p: Ptr, revision: u32, mask: u32, s: Ptr) -> u32 {
    RtlAddAccessDeniedAceEx(p, revision, 0, mask, s)
}

#[unsafe(no_mangle)]
pub extern "system" fn RtlAddAccessDeniedAceEx(p: Ptr, revision: u32, flags: u32, mask: u32, s: Ptr) -> u32 {
    plain(p, revision, acl::ACCESS_DENIED, (flags, 0), mask, s)
}

/// The audit flags of the two BOOLEANs and those given with the entry's.
fn audit_flags(flags: u32, success: u8, failure: u8) -> (u32, u32) {
    let bit = |on: u8, f: u32| if on != 0 { f } else { 0 };
    let both = acl::AUDIT_SUCCESS | acl::AUDIT_FAILURE;
    (flags | bit(success, acl::AUDIT_SUCCESS) | bit(failure, acl::AUDIT_FAILURE), both)
}

#[unsafe(no_mangle)]
pub extern "system" fn RtlAddAuditAccessAce(p: Ptr, revision: u32, mask: u32, s: Ptr, success: u8, failure: u8) -> u32 {
    RtlAddAuditAccessAceEx(p, revision, 0, mask, s, success, failure)
}

#[unsafe(no_mangle)]
pub extern "system" fn RtlAddAuditAccessAceEx(
    p: Ptr,
    revision: u32,
    flags: u32,
    mask: u32,
    s: Ptr,
    success: u8,
    failure: u8,
) -> u32 {
    plain(p, revision, acl::SYSTEM_AUDIT, audit_flags(flags, success, failure), mask, s)
}

/// Append an object entry, or with neither GUID the plain one (phnt's
/// note). An object entry needs revision 4 (`ACL_REVISION_DS`, Learn).
fn object(
    p: Ptr,
    revision: u32,
    types: (u8, u8),
    (flags, extra): (u32, u32),
    mask: u32,
    guids: (Ptr, Ptr),
    s: Ptr,
) -> u32 {
    if guids == (0, 0) {
        return plain(p, revision, types.0, (flags, extra), mask, s);
    }
    let guid = |g: Ptr| ptr::bytes(wide(g), if g == 0 { 0 } else { 16 }).first_chunk::<16>();
    status((|| {
        let s = checked(wide(s))?;
        if revision != acl::MAX_ACL_REVISION {
            return Err(Error::RevisionMismatch);
        }
        let flags = acl::check_flags(flags, extra)?;
        append(p, revision, &Ace::object(types.1, flags, mask, guid(guids.0), guid(guids.1), s))
    })())
}

#[unsafe(no_mangle)]
pub extern "system" fn RtlAddAccessAllowedObjectAce(
    p: Ptr,
    revision: u32,
    flags: u32,
    mask: u32,
    ty: Ptr,
    inherited: Ptr,
    s: Ptr,
) -> u32 {
    let types = (acl::ACCESS_ALLOWED_ACE_TYPE, acl::ALLOWED_OBJECT);
    object(p, revision, types, (flags, acl::CRITICAL), mask, (ty, inherited), s)
}

#[unsafe(no_mangle)]
pub extern "system" fn RtlAddAccessDeniedObjectAce(
    p: Ptr,
    revision: u32,
    flags: u32,
    mask: u32,
    ty: Ptr,
    inherited: Ptr,
    s: Ptr,
) -> u32 {
    object(p, revision, (acl::ACCESS_DENIED, acl::DENIED_OBJECT), (flags, 0), mask, (ty, inherited), s)
}

#[unsafe(no_mangle)]
pub extern "system" fn RtlAddAuditAccessObjectAce(
    p: Ptr,
    revision: u32,
    flags: u32,
    mask: u32,
    ty: Ptr,
    inherited: Ptr,
    s: Ptr,
    success: u8,
    failure: u8,
) -> u32 {
    let flags = audit_flags(flags, success, failure);
    object(p, revision, (acl::SYSTEM_AUDIT, acl::AUDIT_OBJECT), flags, mask, (ty, inherited), s)
}

/// A compound entry (type 4): the server's SID, then the client's. The
/// ACL's revision must be 3 or more (inferred from `ACL_REVISION3`).
#[unsafe(no_mangle)]
pub extern "system" fn RtlAddCompoundAce(p: Ptr, revision: u32, kind: u8, mask: u32, server: Ptr, client: Ptr) -> u32 {
    status((|| {
        let (server, client) = (checked(wide(server))?, checked(wide(client))?);
        if kind != acl::COMPOUND_IMPERSONATION {
            return Err(Error::InvalidParameter);
        }
        if revision < acl::ACL_REVISION3 {
            return Err(Error::RevisionMismatch);
        }
        append(p, revision, &Ace::compound(kind, mask, server, client))
    })())
}

/// The mandatory label's entry: the argument order is phnt's. The type must
/// be the label's, the SID one of authority 16, the mask of the three
/// `SYSTEM_MANDATORY_LABEL_NO_*_UP` bits. The SID is read last: a wrong type
/// or mask with a SID that is none is refused, not a fault (D1401).
#[unsafe(no_mangle)]
pub extern "system" fn RtlAddMandatoryAce(p: Ptr, revision: u32, flags: u32, s: Ptr, ty: u8, mask: u32) -> u32 {
    if ty != acl::MANDATORY_LABEL || mask & !acl::LABEL_MASK != 0 {
        return NtStatus::INVALID_PARAMETER.0;
    }
    match checked(wide(s)) {
        Err(e) => e.status(),
        Ok(sid) if rtl::sid::label_level(sid).is_none() => NtStatus::INVALID_PARAMETER.0,
        Ok(_) => plain(p, revision, ty, (flags, 0), mask, s),
    }
}

/// The access filter's entry (type 0x15): `buffer`, the condition, follows
/// the SID. It is required, but not looked at, and the flag
/// `TRUST_PROTECTED_FILTER_ACE_FLAG` is refused (run 52106714478, D1417).
#[unsafe(no_mangle)]
pub extern "system" fn RtlAddAccessFilterAce(
    p: Ptr,
    revision: u32,
    flags: u32,
    s: Ptr,
    ty: u8,
    mask: u32,
    buffer: Ptr,
    len: u16,
) -> u32 {
    status((|| {
        let s = checked(wide(s))?;
        if ty != acl::ACCESS_FILTER || mask & !acl::FILTER_MASK != 0 || buffer == 0 || len == 0 {
            return Err(Error::InvalidParameter);
        }
        let flags = acl::check_flags(flags, 0)?;
        append(p, revision, &Ace::plain(ty, flags, mask, s).with_tail(ptr::bytes(wide(buffer), len.into())))
    })())
}

/// The UTF-16 string at `p` as its bytes, without the terminator.
fn text<'a>(p: u64) -> &'a [u8] {
    if p == 0 { &[] } else { ptr::bytes(p, 2 * ptr::wcslen(p)) }
}

/// The relative form of the claim `info` describes: one attribute of
/// version 1 (Learn's `AddResourceAttributeAce`), with its size.
fn claim(info: u64) -> Result<(HeapBlock, usize), u32> {
    let bad = NtStatus::INVALID_PARAMETER.0;
    if info == 0 {
        return Err(bad);
    }
    let all = GuestPtr::<Claims>::new(info).read();
    if all.attribute == 0 || all.version != 1 || all.attribute_count != 1 {
        return Err(bad);
    }
    let c = GuestPtr::<Claim>::new(wide(all.attribute)).read();
    let (name, ty, flags, count) = (text(wide(c.name)), c.value_type, c.flags, c.value_count);
    let values = wide(c.values);
    let value = |i: u32| {
        let i = i as usize;
        match ty {
            claims::STRING => Value::Text(text(wide(GuestPtr::<Ptr>::new(values).add(i).read()))),
            claims::SID | claims::OCTETS => {
                let e = GuestPtr::<OctetString>::new(values).add(i).read();
                Value::Counted(ptr::bytes(wide(e.value), e.length as usize))
            }
            _ => Value::Number(GuestPtr::new(values).add(i).read()),
        }
    };
    // Learn gives a fully qualified binary name's relative form as the offset
    // of its structure, whose name is an address, and not how the name is
    // stored; [MS-DTYP] 2.4.10.1 lacks the type. Windows refuses the probe's
    // with this status, and so is every one here (D1274, D1417).
    if ty == claims::FQBN {
        return Err(bad);
    }
    let known = [claims::INT64, claims::UINT64, claims::STRING, claims::SID, claims::BOOLEAN, claims::OCTETS];
    if !known.contains(&ty) || values == 0 {
        return Err(bad);
    }
    let n = claims::relative(name, ty, flags, count, &value, &mut |_, _| {}).map_err(Error::status)?;
    let b = HeapBlock::new(n as u64).ok_or(NtStatus::NO_MEMORY.0)?;
    let put = &mut |o: usize, x: &[u8]| ptr::write_bytes(GuestPtr::new(b.addr() + o as u64), x);
    claims::relative(name, ty, flags, count, &value, put).map_err(Error::status)?;
    Ok((b, n))
}

/// The resource attribute's entry (type 0x12): the mask is 0 and the SID
/// Everyone's (Learn). `ReturnLength` is what the ACL uses, or needs when
/// there is no room, which is `STATUS_ALLOTTED_SPACE_EXCEEDED` (run
/// 52106714478, D1417; Learn's `ERROR_INSUFFICIENT_BUFFER` for the Win32 form
/// is not what that status gives).
#[unsafe(no_mangle)]
pub extern "system" fn RtlAddResourceAttributeAce(
    p: Ptr,
    revision: u32,
    flags: u32,
    mask: u32,
    s: Ptr,
    info: Ptr,
    out: Ptr,
) -> u32 {
    let sid = match checked(wide(s)) {
        Err(e) => return e.status(),
        Ok(s) => s,
    };
    let flags = acl::check_flags(flags, 0).map_err(Error::status);
    let (Ok(flags), 0, true) = (flags, mask, sid == rtl::sid::EVERYONE) else {
        return NtStatus::INVALID_PARAMETER.0;
    };
    let (c, len) = match claim(wide(info)) {
        Err(e) => return e,
        Ok(c) => c,
    };
    let ace = Ace::plain(acl::RESOURCE_ATTRIBUTE, flags, 0, sid).with_tail(ptr::bytes(c.addr(), len));
    let Some(used) = acl::used(at(wide(p))) else { return NtStatus::INVALID_ACL.0 };
    let r = append(p, revision, &ace);
    if matches!(r, Ok(()) | Err(Error::AllottedSpaceExceeded)) {
        write_u32(wide(out), (used + ace.size()) as u32);
    }
    status(r)
}

#[unsafe(no_mangle)]
pub extern "system" fn RtlAddAce(p: Ptr, revision: u32, index: u32, list: Ptr, len: u32) -> u32 {
    let (p, list, len) = (wide(p), wide(list), len as usize);
    status(acl::insert(at(p), revision, index, ptr::bytes(list, len)).map(|i| {
        let to = p + i.tail.0 as u64;
        ptr::copy(to + len as u64, to, i.tail.1 as u64);
        ptr::copy(to, list, len as u64);
        write_header(p, &i.header);
    }))
}

/// The bytes the entry took at the end of the list become zero.
#[unsafe(no_mangle)]
pub extern "system" fn RtlDeleteAce(p: Ptr, index: u32) -> u32 {
    let p = wide(p);
    status(acl::delete(at(p), index).map(|((from, len), end)| {
        let (from, len, end) = (from as u64, len as u64, end as u64);
        ptr::copy(p + from, p + from + len, end - from - len);
        ptr::fill(p + end - len, len, 0);
        if let Some(h) = header(p) {
            write_header(p, &Acl { ace_count: h.ace_count - 1, ..h });
        }
    }))
}

#[unsafe(no_mangle)]
pub extern "system" fn RtlGetAce(p: Ptr, index: u32, out: Ptr) -> u32 {
    let a = at(wide(p));
    match acl::entries(a).nth(index as usize) {
        Some(Ok((o, _))) if acl::header(a).is_some() => {
            ptr::write_ptr(wide(out), wide(p) + o as u64);
            NtStatus::SUCCESS.0
        }
        _ => NtStatus::INVALID_PARAMETER.0,
    }
}

/// The first entry of type `ty` from `*index` on, whose index is stored;
/// NULL without one.
#[unsafe(no_mangle)]
pub extern "system" fn RtlFindAceByType(p: Ptr, ty: u8, index: Ptr) -> u64 {
    let from = if index == 0 { 0 } else { read_u32(wide(index)) as usize };
    let found = acl::entries(at(wide(p))).map_while(Result::ok).enumerate().skip(from).find(|(_, (_, a))| a[0] == ty);
    let Some((i, (o, _))) = found else { return 0 };
    if index != 0 {
        write_u32(wide(index), i as u32);
    }
    wide(p) + o as u64
}

/// NULL and FALSE for a malformed ACL; the address after the ACL for a full
/// one (Learn's `FindFirstFreeAce`).
#[unsafe(no_mangle)]
pub extern "system" fn RtlFirstFreeAce(p: Ptr, out: Ptr) -> u8 {
    let free = acl::free_offset(at(wide(p)));
    ptr::write_ptr(wide(out), free.map_or(0, |o| wide(p) + o as u64));
    free.is_some().into()
}

/// `ACL_INFORMATION_CLASS`: `AclRevisionInformation`,
/// `AclSizeInformation`.
const REVISION: u32 = 1;
const SIZE: u32 = 2;

#[unsafe(no_mangle)]
pub extern "system" fn RtlQueryInformationAcl(p: Ptr, out: Ptr, len: u32, class: u32) -> u32 {
    let (a, out) = (at(wide(p)), wide(out));
    let (Some(h), true) = (acl::header(a), acl::valid(a)) else { return NtStatus::INVALID_PARAMETER.0 };
    let need = match class {
        REVISION => 4,
        SIZE => 12,
        _ => return NtStatus::INVALID_INFO_CLASS.0,
    };
    if len < need {
        return NtStatus::BUFFER_TOO_SMALL.0;
    }
    if class == REVISION {
        write_u32(out, h.acl_revision.into());
    } else {
        let used = acl::used(a).unwrap_or_default() as u32;
        GuestPtr::new(out).write(AclSizeInformation {
            ace_count: h.ace_count.into(),
            acl_bytes_in_use: used,
            acl_bytes_free: u32::from(h.acl_size) - used,
        });
    }
    NtStatus::SUCCESS.0
}

/// Only the revision can be set, to any (run 52106714478, D1417).
#[unsafe(no_mangle)]
pub extern "system" fn RtlSetInformationAcl(p: Ptr, info: Ptr, len: u32, class: u32) -> u32 {
    if !acl::valid(at(wide(p))) {
        return NtStatus::INVALID_PARAMETER.0;
    }
    if class != REVISION {
        return NtStatus::INVALID_INFO_CLASS.0;
    }
    if len < 4 {
        return NtStatus::BUFFER_TOO_SMALL.0;
    }
    ptr::write_u8(wide(p), read_u32(wide(info)) as u8);
    NtStatus::SUCCESS.0
}
