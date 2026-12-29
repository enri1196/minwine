//! The security descriptors of a resource manager's own objects (M11,
//! D1273): `RtlNewSecurityObject` and its kin. The rules are
//! `rtl::object_security`'s, over copies of what the program gives (D1429); the
//! results are self-relative descriptors on the process heap, which
//! `RtlDeleteSecurityObject` frees.

use nt_types::NtStatus;
use nt_types::abi::SecurityDescriptor;
use rtl::acl;
use rtl::descriptor::{self, AceData};
use rtl::object_security as rules;

use guest_common::handle::Handle;

use crate::copies::{Bytes, Things, built, copied, give, none, push};
use crate::heap::{self, HeapBlock};
use crate::ptr::{self, Building, GuestPtr, GuestSlice};
use crate::secabi::{AceEntry, GenericMapping, Guid, Luid, Sid};
use crate::secdesc::{self, SdCopy, code};
use crate::sid::{SidCopy, mapping};
use crate::token::{Defaults, SECURITY, Token};

type Sd = GuestPtr<SecurityDescriptor>;

/// The arguments `RtlNewSecurityObject` and its kin share.
struct New {
    parent: Sd,
    creator: Sd,
    out: GuestPtr<Sd>,
    container: u8,
    flags: u32,
    token: Handle,
    mapping: GuestPtr<GenericMapping>,
}

/// The types of the object: their GUIDs, or an array of pointers to them.
enum Types {
    One(GuestPtr<Guid>),
    Many(GuestSlice<GuestPtr<Guid>>),
}

impl Types {
    /// Add those that are there to those of `from`.
    fn copy(self, from: &mut Building<Sources>) -> Result<(), NtStatus> {
        let mut add = |p: GuestPtr<Guid>| {
            if p.is_null() {
                return Ok(());
            }
            let guid = p.read();
            from.change(|from| push(&mut from.types, guid))
        };
        match self {
            Types::One(p) => add(p),
            Types::Many(all) if all.ptr().is_null() => Ok(()),
            Types::Many(all) => all.iter().try_for_each(add),
        }
    }
}

/// What a new object's descriptor is made of.
struct Sources {
    defaults: Option<Defaults>,
    parent: Option<SdCopy>,
    creator: Option<SdCopy>,
    types: Things<Guid>,
}

/// Is there an entry in the lists of `parent` that may name a type of object? The
/// program's types are read for those only.
fn names_types(parent: &SdCopy) -> bool {
    let parts = parent.parts();
    let entries = [parts.sacl, parts.dacl].into_iter().flatten().flat_map(acl::entries);
    entries.map_while(Result::ok).any(|(_, ace)| acl::is_object(ace[0]))
}

/// Build the descriptor `n` asks for an object of the types `types`.
fn new_object(n: &New, types: Types) -> NtStatus {
    code((|| {
        let token = Token::of(n.token);
        let new = Sources { defaults: None, parent: None, creator: None, types: none() };
        let (from, read) = ptr::building(new, |from| {
            let defaults = if n.token.is_null() { None } else { Some(token.defaults()?) };
            from.change(|from| from.defaults = defaults);
            let mapping = mapping(n.mapping);
            let parent = SdCopy::optional(n.parent)?;
            from.change(|from| from.parent = parent);
            let creator = SdCopy::optional(n.creator)?;
            from.change(|from| from.creator = creator);
            if from.parent.as_ref().is_some_and(names_types) {
                types.copy(from)?;
            }
            Ok(mapping)
        });
        let request = rules::New {
            parent: from.parent.as_ref().map(SdCopy::parts),
            creator: from.creator.as_ref().map(SdCopy::parts),
            container: n.container != 0,
            mapping: &read?,
            is_type: &|g| from.types.iter().any(|t| t == g),
            flags: n.flags,
            token: from.defaults.as_ref().map(Defaults::token),
            may_own: &|s| token.may_own(s),
            may_audit: &|| token.has_enabled(SECURITY),
        };
        let made = built(|put| rules::new_object(&request, put))?;
        drop(from);
        give(n.out, made)
    })())
}

#[unsafe(no_mangle)]
pub extern "system" fn RtlNewSecurityObject(
    parent: Sd,
    creator: Sd,
    out: GuestPtr<Sd>,
    container: u8,
    token: Handle,
    mapping: GuestPtr<GenericMapping>,
) -> NtStatus {
    RtlNewSecurityObjectEx(parent, creator, out, GuestPtr::null(), container, 0, token, mapping)
}

#[unsafe(no_mangle)]
pub extern "system" fn RtlNewSecurityObjectEx(
    parent: Sd,
    creator: Sd,
    out: GuestPtr<Sd>,
    ty: GuestPtr<Guid>,
    container: u8,
    flags: u32,
    token: Handle,
    mapping: GuestPtr<GenericMapping>,
) -> NtStatus {
    new_object(&New { parent, creator, out, container, flags, token, mapping }, Types::One(ty))
}

/// The object is of each of the types in an array of `GUID` addresses.
#[unsafe(no_mangle)]
pub extern "system" fn RtlNewSecurityObjectWithMultipleInheritance(
    parent: Sd,
    creator: Sd,
    out: GuestPtr<Sd>,
    types: GuestPtr<GuestPtr<Guid>>,
    count: u32,
    container: u8,
    flags: u32,
    token: Handle,
    mapping: GuestPtr<GenericMapping>,
) -> NtStatus {
    let types = Types::Many(GuestSlice::new(types, count as usize));
    new_object(&New { parent, creator, out, container, flags, token, mapping }, types)
}

/// A new descriptor for an instance only when something changed: one of
/// the descriptors, or the client's token since `old_modified`: its
/// `ModifiedId`.
#[unsafe(no_mangle)]
pub extern "system" fn RtlNewInstanceSecurityObject(
    parent_changed: u8,
    creator_changed: u8,
    old_modified: GuestPtr<Luid>,
    new_modified: GuestPtr<Luid>,
    parent: Sd,
    creator: Sd,
    out: GuestPtr<Sd>,
    container: u8,
    token: Handle,
    mapping: GuestPtr<GenericMapping>,
) -> NtStatus {
    let modified = match Token::of(token).modified() {
        Err(e) => return e,
        Ok(m) => m,
    };
    new_modified.write(modified);
    if parent_changed == 0 && creator_changed == 0 && old_modified.read() == modified {
        out.write(GuestPtr::null());
        return NtStatus::SUCCESS;
    }
    RtlNewSecurityObject(parent, creator, out, container, token, mapping)
}

/// The object's descriptor is replaced by a new block, and the old one
/// freed: `ObjectsSecurityDescriptor` is self-relative and from the process
/// heap (Learn). The program lets one thread at a time change an object's. A NULL one,
/// or no change, raises (run A42).
#[unsafe(no_mangle)]
pub extern "system" fn RtlSetSecurityObjectEx(
    info: u32,
    change: Sd,
    object: GuestPtr<Sd>,
    flags: u32,
    mapping: GuestPtr<GenericMapping>,
    token: Handle,
) -> NtStatus {
    code((|| {
        let old = object.read();
        // An absolute one is of the wrong form (run A41).
        let current = SdCopy::relative(old)?;
        let (current, read) =
            ptr::keeping(current, |_| Ok((crate::sid::mapping(mapping), SdCopy::of_any_revision(change)?)));
        let (mapping, change) = read?;
        let client = Token::of(token);
        let request = rules::Set {
            info,
            change: change.parts(),
            current: current.parts(),
            flags,
            mapping: &mapping,
            has_token: !token.is_null(),
            may_own: &|s| client.may_own(s),
        };
        let made = built(|put| rules::set_object(&request, put))?;
        drop((current, change));
        give(object, made)?;
        drop(HeapBlock::from_ptr(old));
        Ok(())
    })())
}

#[unsafe(no_mangle)]
pub extern "system" fn RtlSetSecurityObject(
    info: u32,
    change: Sd,
    object: GuestPtr<Sd>,
    mapping: GuestPtr<GenericMapping>,
    token: Handle,
) -> NtStatus {
    RtlSetSecurityObjectEx(info, change, object, 0, mapping, token)
}

#[unsafe(no_mangle)]
pub extern "system" fn RtlQuerySecurityObject(
    object: Sd,
    info: u32,
    out: Sd,
    len: u32,
    need: GuestPtr<u32>,
) -> NtStatus {
    code((|| {
        let object = SdCopy::of_any_revision(object)?;
        let made = built(|put| rules::query(&object.parts(), info, put))?;
        drop(object);
        let write = |made: &mut Bytes| {
            need.write(made.len() as u32);
            if (len as usize) < made.len() || out.is_null() {
                return Err(NtStatus::BUFFER_TOO_SMALL);
            }
            ptr::write_bytes(out.cast(), made);
            Ok(())
        };
        ptr::keeping(made, write).1
    })())
}

/// The slot keeps the freed address (phnt's note).
#[unsafe(no_mangle)]
pub extern "system" fn RtlDeleteSecurityObject(object: GuestPtr<Sd>) -> NtStatus {
    drop(HeapBlock::from_ptr(object.read()));
    NtStatus::SUCCESS
}

#[unsafe(no_mangle)]
pub extern "system" fn RtlConvertToAutoInheritSecurityObject(
    parent: Sd,
    current: Sd,
    out: GuestPtr<Sd>,
    ty: GuestPtr<Guid>,
    container: u8,
    mapping: GuestPtr<GenericMapping>,
) -> NtStatus {
    code((|| {
        let (own, read) = ptr::keeping(SdCopy::read(current)?, |_| {
            let (parent, read) = ptr::keeping(SdCopy::optional(parent)?.unwrap_or_default(), |parent| {
                let ty = if !ty.is_null() && names_types(parent) { Some(ty.read()) } else { None };
                (crate::sid::mapping(mapping), ty)
            });
            Ok((parent, read))
        });
        let (others, (mapping, ty)) = read?;
        let (current, parent) = (own.parts(), others.parts());
        let child = rules::Child {
            container: container != 0,
            mapping: &mapping,
            is_type: &|g| ty.is_some_and(|ty| ty == g),
            owner: current.owner,
            group: current.group,
        };
        let theirs = |list: Option<&[u8]>| list.map(|l| built(|put| rules::inherited(l, &child, put))).transpose();
        let (sacl, dacl) = (theirs(parent.sacl)?, theirs(parent.dacl)?);
        let made = built(|put| rules::convert(&current, [sacl.as_deref(), dacl.as_deref()], put))?;
        drop((sacl, dacl, own, others));
        give(out, made)
    })())
}

/// The descriptor of an array of `RTL_ACE_DATA`, an owner and a group, which are not
/// looked at. An entry's SID that cannot be read raises, NULL too (run A45).
fn of_aces(
    entries: GuestPtr<AceEntry>,
    count: u32,
    owner: GuestPtr<Sid>,
    group: GuestPtr<Sid>,
) -> Result<HeapBlock, NtStatus> {
    let (list, read) = ptr::keeping(copied(GuestSlice::new(entries, count as usize))?, |list| {
        let (sids, read) = ptr::building(none(), |sids: &mut Building<Things<Option<SidCopy>>>| {
            list.iter().try_for_each(|e| {
                let sid = SidCopy::there(e.sid.read());
                sids.change(|sids| push(sids, sid))
            })
        });
        read.map(|()| sids)
    });
    let sids = read?;
    let mut entry = |i: u32| {
        let (e, sid) = (list.get(i as usize)?, sids.get(i as usize)?);
        Some(AceData {
            ty: e.ace_type,
            inherit: e.inherit_flags,
            flags: e.ace_flags,
            mask: e.access_mask,
            // One that is not valid is refused as one of no bytes.
            sid: sid.as_ref().map_or(&[], SidCopy::bytes),
        })
    };
    let lists = built(|put| descriptor::of_aces(&mut entry, None, None, put))?;
    secdesc::with_lists(&lists, owner, group)
}

/// The descriptor is an absolute one with the program's own owner and group (inferred:
/// Windows does not look at them, run A45).
#[unsafe(no_mangle)]
pub extern "system" fn RtlCreateAndSetSD(
    entries: GuestPtr<AceEntry>,
    count: u32,
    owner: GuestPtr<Sid>,
    group: GuestPtr<Sid>,
    out: GuestPtr<Sd>,
) -> NtStatus {
    code(of_aces(entries, count, owner, group).map(|made| heap::give(out, made)))
}

/// The same as an object's: with the process's token, by
/// `RtlNewSecurityObject` without a parent.
#[unsafe(no_mangle)]
pub extern "system" fn RtlCreateUserSecurityObject(
    entries: GuestPtr<AceEntry>,
    count: u32,
    owner: GuestPtr<Sid>,
    group: GuestPtr<Sid>,
    container: u8,
    mapping: GuestPtr<GenericMapping>,
    out: GuestPtr<Sd>,
) -> NtStatus {
    let made = of_aces(entries, count, owner, group).and_then(|made| Ok((made, Token::for_defaults()?)));
    let from = match made {
        Err(e) => return e,
        Ok(from) => from,
    };
    let object = |(creator, token): &mut (HeapBlock, Token)| {
        RtlNewSecurityObject(GuestPtr::null(), creator.start(), out, container, token.handle(), mapping)
    };
    ptr::keeping(from, object).1
}
