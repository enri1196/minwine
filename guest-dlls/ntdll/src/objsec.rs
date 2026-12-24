//! The security descriptors of a resource manager's own objects (M11,
//! D1163): `RtlNewSecurityObject` and its kin. The rules are
//! `rtl::object_security`'s; the results are self-relative descriptors on
//! the process heap, which `RtlDeleteSecurityObject` frees.

use nt_types::{NtStatus, Ptr, wide};
use rtl::descriptor::{self, AceData, SE_SELF_RELATIVE};
use rtl::object_security as rules;

use crate::heap::HeapBlock;
use crate::ptr::{self, GuestPtr, write_u32};
use crate::secabi::AceEntry;
use crate::secdesc::{block, code, optional, parts};
use crate::token::{SECURITY, Token};

/// The arguments `RtlNewSecurityObject` and its kin share.
struct New {
    parent: Ptr,
    creator: Ptr,
    out: Ptr,
    container: u8,
    flags: u32,
    token: Ptr,
    mapping: Ptr,
}

/// Build the descriptor `n` asks for an object of the types `is_type`
/// takes.
fn new_object(n: &New, is_type: &dyn Fn(&[u8]) -> bool) -> u32 {
    code((|| {
        let token = Token::of(n.token);
        let defaults = if n.token != 0 { Some(token.defaults()?) } else { None };
        let mapping = crate::sid::mapping(wide(n.mapping));
        let request = rules::New {
            parent: optional(n.parent)?,
            creator: optional(n.creator)?,
            container: n.container != 0,
            mapping: &mapping,
            is_type,
            flags: n.flags,
            token: defaults.as_ref().map(|d| d.token()),
            may_own: &|s| token.may_own(s),
            may_audit: &|| token.has_enabled(SECURITY) == Ok(true),
        };
        let (b, _) = block(&|put| rules::new_object(&request, put))?;
        ptr::write_ptr(wide(n.out), b.into_raw());
        Ok(())
    })())
}

/// The GUID at `p` is `g`.
fn is_guid(p: u64, g: &[u8]) -> bool {
    p != 0 && ptr::bytes(p, 16) == g
}

#[unsafe(no_mangle)]
pub extern "system" fn RtlNewSecurityObject(
    parent: Ptr,
    creator: Ptr,
    out: Ptr,
    container: u8,
    token: Ptr,
    mapping: Ptr,
) -> u32 {
    new_object(&New { parent, creator, out, container, flags: 0, token, mapping }, &|_| false)
}

#[unsafe(no_mangle)]
pub extern "system" fn RtlNewSecurityObjectEx(
    parent: Ptr,
    creator: Ptr,
    out: Ptr,
    ty: Ptr,
    container: u8,
    flags: u32,
    token: Ptr,
    mapping: Ptr,
) -> u32 {
    new_object(&New { parent, creator, out, container, flags, token, mapping }, &|g| is_guid(wide(ty), g))
}

/// The object is of each of the types in an array of `GUID` addresses.
#[unsafe(no_mangle)]
pub extern "system" fn RtlNewSecurityObjectWithMultipleInheritance(
    parent: Ptr,
    creator: Ptr,
    out: Ptr,
    types: Ptr,
    count: u32,
    container: u8,
    flags: u32,
    token: Ptr,
    mapping: Ptr,
) -> u32 {
    let word = size_of::<Ptr>() as u64;
    let is_type =
        |g: &[u8]| types != 0 && (0..u64::from(count)).any(|i| is_guid(ptr::read_ptr(wide(types) + i * word), g));
    new_object(&New { parent, creator, out, container, flags, token, mapping }, &is_type)
}

/// A new descriptor for an instance only when something changed: one of
/// the descriptors, or the client's token since `old_modified`. The token's
/// `ModifiedId` is the NT layer's to give, whose error is this call's
/// (`limit token-classes`).
#[unsafe(no_mangle)]
pub extern "system" fn RtlNewInstanceSecurityObject(
    parent_changed: u8,
    creator_changed: u8,
    old_modified: Ptr,
    new_modified: Ptr,
    parent: Ptr,
    creator: Ptr,
    out: Ptr,
    container: u8,
    token: Ptr,
    mapping: Ptr,
) -> u32 {
    let modified = match Token::of(token).modified() {
        Err(e) => return e.0,
        Ok(m) => m,
    };
    ptr::write_u64(wide(new_modified), modified);
    if parent_changed == 0 && creator_changed == 0 && ptr::read_u64(wide(old_modified)) == modified {
        ptr::write_ptr(wide(out), 0);
        return NtStatus::SUCCESS.0;
    }
    RtlNewSecurityObject(parent, creator, out, container, token, mapping)
}

/// The object's descriptor is replaced by a new block, and the old one
/// freed: `ObjectsSecurityDescriptor` is self-relative and from the process
/// heap (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn RtlSetSecurityObjectEx(
    info: u32,
    change: Ptr,
    object: Ptr,
    flags: u32,
    mapping: Ptr,
    token: Ptr,
) -> u32 {
    code((|| {
        let old = ptr::read_ptr(wide(object));
        let current = parts(old)?;
        if current.control & SE_SELF_RELATIVE == 0 {
            return Err(NtStatus::INVALID_SECURITY_DESCR);
        }
        let mapping = crate::sid::mapping(wide(mapping));
        let client = Token::of(token);
        let request = rules::Set {
            info,
            change: parts(wide(change))?,
            current,
            flags,
            mapping: &mapping,
            has_token: token != 0,
            may_own: &|s| client.may_own(s),
        };
        let (b, _) = block(&|put| rules::set_object(&request, put))?;
        ptr::write_ptr(wide(object), b.into_raw());
        drop(HeapBlock::from_raw(old));
        Ok(())
    })())
}

#[unsafe(no_mangle)]
pub extern "system" fn RtlSetSecurityObject(info: u32, change: Ptr, object: Ptr, mapping: Ptr, token: Ptr) -> u32 {
    RtlSetSecurityObjectEx(info, change, object, 0, mapping, token)
}

#[unsafe(no_mangle)]
pub extern "system" fn RtlQuerySecurityObject(object: Ptr, info: u32, out: Ptr, len: u32, need: Ptr) -> u32 {
    code((|| {
        let object = parts(wide(object))?;
        let n = rules::query(&object, info, &mut |_, _| {})?;
        write_u32(wide(need), n as u32);
        if (len as usize) < n || out == 0 {
            return Err(NtStatus::BUFFER_TOO_SMALL);
        }
        rules::query(&object, info, &mut |o, b| ptr::write_bytes(GuestPtr::new(wide(out) + o as u64), b))?;
        Ok(())
    })())
}

/// The slot keeps the freed address (phnt's note).
#[unsafe(no_mangle)]
pub extern "system" fn RtlDeleteSecurityObject(object: Ptr) -> u32 {
    drop(HeapBlock::from_raw(ptr::read_ptr(wide(object))));
    NtStatus::SUCCESS.0
}

#[unsafe(no_mangle)]
pub extern "system" fn RtlConvertToAutoInheritSecurityObject(
    parent: Ptr,
    current: Ptr,
    out: Ptr,
    ty: Ptr,
    container: u8,
    mapping: Ptr,
) -> u32 {
    code((|| {
        let current = parts(wide(current))?;
        let parent = optional(parent)?.unwrap_or_default();
        let mapping = crate::sid::mapping(wide(mapping));
        let child = rules::Child {
            container: container != 0,
            mapping: &mapping,
            is_type: &|g| is_guid(wide(ty), g),
            owner: current.owner,
            group: current.group,
        };
        let theirs = |list: Option<&[u8]>| match list {
            None => Ok(None),
            Some(l) => block(&|put| rules::inherited(l, &child, put)).map(Some),
        };
        let (sacl, dacl) = (theirs(parent.sacl)?, theirs(parent.dacl)?);
        let lists = [&sacl, &dacl].map(|l| l.as_ref().map(|(b, n)| ptr::bytes(b.addr(), *n)));
        let (b, _) = block(&|put| rules::convert(&current, lists, put))?;
        ptr::write_ptr(wide(out), b.into_raw());
        Ok(())
    })())
}

/// The descriptor of an array of `RTL_ACE_DATA`, an owner and a group.
fn of_aces(entries: Ptr, count: u32, owner: Ptr, group: Ptr) -> Result<HeapBlock, NtStatus> {
    let entry = |i: u32| {
        if i >= count {
            return None;
        }
        let e = GuestPtr::<AceEntry>::new(wide(entries)).add(i as usize).read();
        // A SID that is not valid is refused as one of no bytes.
        let sid = crate::sid::at(ptr::read_ptr(wide(e.sid))).unwrap_or_default();
        Some(AceData { ty: e.ace_type, inherit: e.inherit_flags, flags: e.ace_flags, mask: e.access_mask, sid })
    };
    let sid = |p: Ptr| if p == 0 { None } else { Some(crate::sid::at(wide(p)).unwrap_or_default()) };
    block(&|put| descriptor::of_aces(&mut |i| entry(i), sid(owner), sid(group), put)).map(|(b, _)| b)
}

#[unsafe(no_mangle)]
pub extern "system" fn RtlCreateAndSetSD(entries: Ptr, count: u32, owner: Ptr, group: Ptr, out: Ptr) -> u32 {
    code(of_aces(entries, count, owner, group).map(|b| ptr::write_ptr(wide(out), b.into_raw())))
}

/// The same as an object's: with the process's token, by
/// `RtlNewSecurityObject` without a parent.
#[unsafe(no_mangle)]
pub extern "system" fn RtlCreateUserSecurityObject(
    entries: Ptr,
    count: u32,
    owner: Ptr,
    group: Ptr,
    container: u8,
    mapping: Ptr,
    out: Ptr,
) -> u32 {
    let made = of_aces(entries, count, owner, group).and_then(|b| Ok((b, Token::for_defaults()?)));
    match made {
        Err(e) => e.0,
        Ok((b, token)) => RtlNewSecurityObject(0, nt_types::narrow(b.addr()), out, container, token.handle(), mapping),
    }
}
