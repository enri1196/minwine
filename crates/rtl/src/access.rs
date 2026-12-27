//! `AccessCheck`'s decision (D909, D1300): the access a security
//! descriptor's DACL grants a token, by the rules of Learn's "How DACLs
//! Control Access to an Object" and "How AccessCheck Works", and for a tree
//! of object types by [MS-DTYP] 2.5.3.2.
//!
//! - The descriptor must have an owner and a group (Learn: otherwise
//!   `ERROR_INVALID_SECURITY_DESCR`), and the desired access may hold no
//!   generic right (`STATUS_GENERIC_NOT_MAPPED`).
//! - `ACCESS_SYSTEM_SECURITY` needs `SeSecurityPrivilege`, else
//!   `STATUS_PRIVILEGE_NOT_HELD`; `WRITE_OWNER` that the DACL does not give is
//!   granted for `SeTakeOwnershipPrivilege` (Learn's "Privilege Constants").
//! - No DACL (or a NULL one) grants everything: what was asked, or the
//!   mapping's `GENERIC_ALL` for `MAXIMUM_ALLOWED`.
//! - The owner is granted `READ_CONTROL` and `WRITE_DAC`, unless the DACL
//!   has an `OWNER RIGHTS` (S-1-3-4) entry, whose rights then stand for the
//!   owner's; an owner held for denying only is denied by it still.
//! - The entries are read in order; an inherit-only entry is skipped. A
//!   deny entry for a right not yet granted denies; an allow entry grants
//!   its rights. Generic rights in an entry are rights of their own: they are
//!   not mapped, and `MAXIMUM_ALLOWED` gives them back (run 51923981536,
//!   D1331). An entry that would grant or deny and whose SID cannot be read
//!   spoils the list (`STATUS_INVALID_ACL`, inferred).
//! - The condition of a callback entry is worked out
//!   ([`condition::truth`]); an allow entry grants when it holds, a deny
//!   entry denies unless it does not hold, so one that cannot be worked out
//!   denies and never grants ([MS-DTYP] 2.4.4.17.3, observed in that run).
//! - An object entry with a type applies to that node of the tree and what is
//!   below it, and to nothing when the type is not in the tree (Learn's
//!   `AccessCheckByType`). A node all of whose children are allowed a right
//!   is allowed it; one with a denied child is denied it. In a check that is
//!   given no types such an entry does not grant, and does deny (D1331).
//! - An entry for S-1-5-10 (`PRINCIPAL_SELF`) is one for the principal's SID,
//!   when the call gives one.
//! - A group held for denying only counts for deny entries only. A token with
//!   restricting SIDs must be allowed twice, by its groups and by those SIDs
//!   (Learn's "Restricted Tokens"); a write-restricted one the second time
//!   for the rights only the mapping's `GENERIC_WRITE` has, and for `DELETE`,
//!   `WRITE_DAC` and `WRITE_OWNER` (D1331).
//! - Before any of that, a token whose integrity level is below the object's
//!   is allowed only what the object's mandatory label leaves it (Learn's
//!   "Mandatory Integrity Control"; [MS-DTYP] 2.5.3.3): without
//!   `NO_WRITE_UP`'s write access what the mapping's `GENERIC_READ` and
//!   `GENERIC_EXECUTE` have, and so on; where reading or running is left, so
//!   are `READ_CONTROL` and `SYNCHRONIZE` (D1331). An object without a label is
//!   one of the medium level with `NO_WRITE_UP`. A label that forbids nothing leaves
//!   everything (inferred: [MS-DTYP] still refuses writing there).
//! - `MAXIMUM_ALLOWED` collects every right allowed before it is denied.
//!
//! Not in Learn, observed (D1331): a desired access of 0 without
//! `MAXIMUM_ALLOWED` is denied; `MAXIMUM_ALLOWED` that ends with no right is
//! denied.

use crate::acl;
use crate::condition;
use crate::secdesc::Mapping;
use crate::sid;
use nt_types::abi::{AccessAllowedAce, AceHeader, Acl, Plain, SecurityDescriptorRelative};

/// `STATUS_ACCESS_DENIED`, `STATUS_PRIVILEGE_NOT_HELD`.
pub const ACCESS_DENIED: u32 = 0xC000_0022;
pub const PRIVILEGE_NOT_HELD: u32 = 0xC000_0061;

/// Access rights (`winnt.h`).
pub const DELETE: u32 = 0x0001_0000;
pub const READ_CONTROL: u32 = 0x0002_0000;
pub const WRITE_DAC: u32 = 0x0004_0000;
pub const WRITE_OWNER: u32 = 0x0008_0000;
pub const SYNCHRONIZE: u32 = 0x0010_0000;
pub const ACCESS_SYSTEM_SECURITY: u32 = 0x0100_0000;
pub const MAXIMUM_ALLOWED: u32 = 0x0200_0000;
const GENERIC: u32 = 0xF000_0000;

/// `SE_DACL_PRESENT`, `SE_SELF_RELATIVE`.
const SE_DACL_PRESENT: u16 = 0x0004;
const SE_SACL_PRESENT: u16 = 0x0010;
const SE_SELF_RELATIVE: u16 = 0x8000;
/// `INHERIT_ONLY_ACE`.
pub(crate) const INHERIT_ONLY: u8 = 0x08;
/// `ACCESS_ALLOWED_CALLBACK_ACE_TYPE`, `ACCESS_DENIED_CALLBACK_ACE_TYPE` and
/// their forms with object types.
const ALLOWED_CALLBACK: u8 = 0x09;
const ALLOWED_CALLBACK_OBJECT: u8 = 0x0B;
const DENIED_CALLBACK: u8 = 0x0A;
const DENIED_CALLBACK_OBJECT: u8 = 0x0C;
/// `SYSTEM_MANDATORY_LABEL_NO_WRITE_UP`, `_NO_READ_UP`, `_NO_EXECUTE_UP`.
const NO_WRITE_UP: u32 = 1;
const NO_READ_UP: u32 = 2;
const NO_EXECUTE_UP: u32 = 4;
/// The level of an object without a label (`SECURITY_MANDATORY_MEDIUM_RID`).
const MEDIUM: u32 = 0x2000;
/// The bytes of a `GUID`.
const GUID: usize = 16;
/// S-1-3-4, `OWNER RIGHTS`.
pub(crate) const OWNER_RIGHTS: [u8; 12] = [1, 1, 0, 0, 0, 0, 0, 3, 4, 0, 0, 0];
/// S-1-5-10, `PRINCIPAL_SELF`.
const PRINCIPAL_SELF: [u8; 12] = [1, 1, 0, 0, 0, 0, 0, 5, 10, 0, 0, 0];

/// Why the check itself failed (the call's status, not the verdict).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// `STATUS_INVALID_SECURITY_DESCR`: not a self-relative revision-1
    /// descriptor, no owner or group, or a part past its end.
    InvalidDescriptor,
    /// `STATUS_INVALID_ACL`.
    InvalidAcl,
    /// `STATUS_GENERIC_NOT_MAPPED`.
    GenericNotMapped,
}

impl Error {
    /// The NTSTATUS.
    pub fn status(self) -> u32 {
        match self {
            Error::InvalidDescriptor => 0xC000_0079,
            Error::InvalidAcl => 0xC000_0077,
            Error::GenericNotMapped => 0xC000_00E6,
        }
    }
}

/// The structure `T` at `o` of `b`, if it fits.
fn at<T: Plain>(b: &[u8], o: usize) -> Option<T> {
    T::read_from(b.get(o..o.checked_add(T::SIZE)?)?)
}

/// The SID at `o` of `b`: its bytes, if they fit and its header is valid.
fn sid_at(b: &[u8], o: usize) -> Option<&[u8]> {
    let header: &[u8; 8] = b.get(o..o + 8)?.try_into().ok()?;
    if !sid::valid_header(header) {
        return None;
    }
    b.get(o..o + sid::length(header[1]))
}

/// Which SIDs a token holds: `holds(sid, deny)`, `deny` when it is asked for
/// a deny entry, for which a deny-only group counts too.
pub type Holds<'a> = &'a dyn Fn(&[u8], bool) -> bool;

/// The token an access is checked for.
#[derive(Clone, Copy)]
pub struct Client<'a> {
    pub holds: Holds<'a>,
    /// The restricting SIDs of a restricted token.
    pub restricting: Option<Holds<'a>>,
    /// They count for writing only (`WRITE_RESTRICTED`).
    pub write_only: bool,
    /// `SeSecurityPrivilege` and `SeTakeOwnershipPrivilege` are enabled.
    pub security: bool,
    pub take_ownership: bool,
    /// Its integrity level; none for a token whose policy does not ask for
    /// the check.
    pub integrity: Option<u32>,
}

impl core::fmt::Debug for Client<'_> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Client").field("restricted", &self.restricting.is_some()).finish_non_exhaustive()
    }
}

impl<'a> Client<'a> {
    /// A token of the SIDs `holds` accepts, without a privilege.
    pub fn of(holds: Holds<'a>) -> Client<'a> {
        Client { holds, restricting: None, write_only: false, security: false, take_ownership: false, integrity: None }
    }
}

/// The privileges an access was granted for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Used {
    pub security: bool,
    pub take_ownership: bool,
}

/// A node of the tree of object types, in the order of the caller's
/// `OBJECT_TYPE_LIST`: each node, then what is below it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Node {
    pub level: u16,
    /// `None` in the one node of a check that is given no types.
    pub object_type: Option<[u8; GUID]>,
    /// The access granted, and `STATUS_SUCCESS` or why it is not all that was
    /// asked for: `AccessCheckByTypeResultList` then gives the part of it that
    /// would be granted, the other checks 0 (run 51923981536, D1331).
    pub granted: u32,
    pub status: u32,
    /// What the entries read so far allow and deny.
    allowed: u32,
    denied: u32,
}

impl Node {
    pub fn new(level: u16, object_type: [u8; GUID]) -> Node {
        Node { level, object_type: Some(object_type), ..Node::default() }
    }
}

/// Is `nodes` a tree: one root at level 0, first, and no node more than a
/// level below the one before it (Learn's `OBJECT_TYPE_LIST`)?
pub fn is_tree(nodes: &[Node]) -> bool {
    nodes.first().is_some_and(|n| n.level == 0)
        && nodes.windows(2).all(|w| w[1].level > 0 && w[1].level <= w[0].level.saturating_add(1))
}

/// One past the last node below node `i`.
fn end_of(nodes: &[Node], i: usize) -> usize {
    nodes[i + 1..].iter().position(|n| n.level <= nodes[i].level).map_or(nodes.len(), |n| i + 1 + n)
}

/// The node above node `i`.
fn parent_of(nodes: &[Node], i: usize) -> Option<usize> {
    nodes[..i].iter().rposition(|n| n.level < nodes[i].level)
}

/// Allow `mask` on node `i` and below; a node above gets what all of its
/// children have.
fn allow(nodes: &mut [Node], i: usize, mask: u32) {
    let end = end_of(nodes, i);
    for n in &mut nodes[i..end] {
        n.allowed |= mask & !n.denied;
    }
    let mut at = i;
    while let Some(p) = parent_of(nodes, at) {
        let end = end_of(nodes, p);
        let level = nodes[p].level.saturating_add(1);
        let all = nodes[p + 1..end].iter().filter(|n| n.level == level).fold(!0, |a, n| a & n.allowed);
        nodes[p].allowed |= all & !nodes[p].denied;
        at = p;
    }
}

/// Deny `mask` on node `i`, below it and above it.
fn deny(nodes: &mut [Node], i: usize, mask: u32) {
    let end = end_of(nodes, i);
    for n in &mut nodes[i..end] {
        n.denied |= mask & !n.allowed;
    }
    let mut at = i;
    while let Some(p) = parent_of(nodes, at) {
        nodes[p].denied |= mask & !nodes[p].allowed;
        at = p;
    }
}

/// Does an entry of the type `ty` allow (`true`), deny, or neither?
fn allows(ty: u8) -> Option<bool> {
    match ty {
        acl::ACCESS_ALLOWED_ACE_TYPE | acl::ALLOWED_OBJECT | ALLOWED_CALLBACK | ALLOWED_CALLBACK_OBJECT => Some(true),
        acl::ACCESS_DENIED | acl::DENIED_OBJECT | DENIED_CALLBACK | DENIED_CALLBACK_OBJECT => Some(false),
        _ => None,
    }
}

/// The object type of the entry `ace`, if it has one.
fn object_type(ace: &[u8]) -> Option<&[u8]> {
    let typed = acl::is_object(*ace.first()?) && at::<u32>(ace, 8)? & acl::OBJECT_TYPE_PRESENT != 0;
    if typed { ace.get(12..12 + GUID) } else { None }
}

/// Does the entry `ace` have a condition ([MS-DTYP] 2.4.4.17)?
pub(crate) fn conditional(ty: u8) -> bool {
    matches!(ty, ALLOWED_CALLBACK | ALLOWED_CALLBACK_OBJECT | DENIED_CALLBACK | DENIED_CALLBACK_OBJECT)
}

/// What the entry `ace` of a DACL does for a token of the SIDs `holds`
/// accepts: grants (`Some(true)`), denies (`Some(false)`) or, by its type or
/// its condition, nothing.
fn effect(ace: &[u8], holds: Holds<'_>) -> Option<bool> {
    let yes = allows(*ace.first()?)?;
    if conditional(ace[0]) {
        let after = acl::sid_offset(ace)? + acl::sid_of(ace)?.len();
        let truth = condition::truth(ace.get(after..)?, &|s| holds(s, false));
        // An unknown condition grants nothing and denies.
        return (truth.unwrap_or(!yes)).then_some(yes);
    }
    Some(yes)
}

/// The verdict of `AccessCheck` on the self-relative descriptor `sd` for a
/// token that holds the SIDs `holds` accepts (its user and enabled
/// groups): `Ok(Ok(granted))`, `Ok(Err(status))` for a denial, `Err` when
/// the call fails.
pub fn check(sd: &[u8], holds: &dyn Fn(&[u8]) -> bool, desired: u32, m: &Mapping) -> Result<Result<u32, u32>, Error> {
    let mut nodes = [Node::default()];
    check_tree(sd, &Client::of(&|s, _| holds(s)), None, desired, m, &mut nodes)?;
    Ok(if nodes[0].status == 0 { Ok(nodes[0].granted) } else { Err(nodes[0].status) })
}

/// `AccessCheckByTypeResultList`: the verdict for every node of `nodes`
/// ([`is_tree`]; one node for a check without types), left in it, and the
/// privileges used. The root's verdict is `AccessCheckByType`'s.
pub fn check_tree(
    sd: &[u8],
    client: &Client<'_>,
    principal: Option<&[u8]>,
    desired: u32,
    m: &Mapping,
    nodes: &mut [Node],
) -> Result<Used, Error> {
    if desired & GENERIC != 0 {
        return Err(Error::GenericNotMapped);
    }
    let h = at::<SecurityDescriptorRelative>(sd, 0).ok_or(Error::InvalidDescriptor)?;
    let control = h.control;
    if h.revision != 1 || control & SE_SELF_RELATIVE == 0 {
        return Err(Error::InvalidDescriptor);
    }
    let (owner, group, dacl) = (h.owner as usize, h.group as usize, h.dacl as usize);
    if owner == 0 || group == 0 {
        return Err(Error::InvalidDescriptor);
    }
    let owner = sid_at(sd, owner).ok_or(Error::InvalidDescriptor)?;
    sid_at(sd, group).ok_or(Error::InvalidDescriptor)?;
    let mut used = Used::default();
    let mut privileged = 0;
    if desired & ACCESS_SYSTEM_SECURITY != 0 {
        if !client.security {
            for n in nodes {
                (n.granted, n.status) = (0, PRIVILEGE_NOT_HELD);
            }
            return Ok(used);
        }
        used.security = true;
        privileged = ACCESS_SYSTEM_SECURITY;
    }
    let within = client.integrity.map_or(!0, |level| mandatory(sd, control, h.sacl as usize, level, m));
    let max = desired & MAXIMUM_ALLOWED != 0;
    let want = desired & !(MAXIMUM_ALLOWED | ACCESS_SYSTEM_SECURITY);
    if control & SE_DACL_PRESENT == 0 || dacl == 0 {
        for n in &mut *nodes {
            n.granted = if max { want | m.all } else { want };
        }
    } else {
        let aces = entries(sd, dacl)?;
        pass(&aces, client.holds, owner, principal, nodes);
        if let Some(restricting) = client.restricting {
            let write = m.write & !(m.read | m.execute) | DELETE | WRITE_DAC | WRITE_OWNER;
            for n in &mut *nodes {
                n.granted = n.allowed;
            }
            pass(&aces, restricting, owner, principal, nodes);
            let unchecked = if client.write_only { !write } else { 0 };
            for n in &mut *nodes {
                n.granted &= n.allowed | unchecked;
            }
        } else {
            for n in &mut *nodes {
                n.granted = n.allowed;
            }
        }
    }
    for n in nodes {
        n.granted &= within;
        if want & WRITE_OWNER & !n.granted & within != 0 && client.take_ownership {
            n.granted |= WRITE_OWNER;
            used.take_ownership = true;
        }
        let nothing = if max { n.granted == 0 } else { want == 0 };
        let denied = want & !n.granted != 0 || (nothing && privileged == 0);
        (n.granted, n.status) = match denied {
            true => (n.granted & want, ACCESS_DENIED),
            false => ((if max { n.granted | want } else { want }) | privileged, 0),
        };
    }
    Ok(used)
}

/// The rights the mandatory label of the object leaves a token of the
/// integrity `level`. A SACL or label that cannot be read is none.
fn mandatory(sd: &[u8], control: u16, sacl: usize, level: u32, m: &Mapping) -> u32 {
    let present = control & SE_SACL_PRESENT != 0 && sacl != 0;
    let label = present.then(|| entries(sd, sacl).ok()).flatten().and_then(|mut aces| {
        let ace = aces.find(|e| e.ace.first() == Some(&acl::MANDATORY_LABEL) && e.flags & INHERIT_ONLY == 0)?;
        Some((sid::label_level(ace.sid)?, ace.mask))
    });
    let (object, policy) = label.unwrap_or((MEDIUM, NO_WRITE_UP));
    let refused = [(NO_READ_UP, m.read), (NO_WRITE_UP, m.write), (NO_EXECUTE_UP, m.execute)];
    if level >= object || refused.iter().all(|(p, _)| policy & p == 0) {
        return !0;
    }
    let left = refused.iter().filter(|(p, _)| policy & p == 0).fold(0, |all, (_, rights)| all | rights);
    // Observed with both left; that one is enough is inferred.
    let looks = policy & (NO_READ_UP | NO_EXECUTE_UP) != NO_READ_UP | NO_EXECUTE_UP;
    left | if looks { READ_CONTROL | SYNCHRONIZE } else { 0 }
}

/// What the entries allow the SIDs `holds` accepts, in each node.
fn pass<'a>(
    aces: &(impl Iterator<Item = Entry<'a>> + Clone),
    holds: Holds<'_>,
    owner: &[u8],
    principal: Option<&[u8]>,
    nodes: &mut [Node],
) {
    let is_owner = holds(owner, false);
    // An inherit-only entry is for the object's children, not for its owner.
    let owner_rights = aces.clone().any(|e| e.sid == OWNER_RIGHTS && e.flags & INHERIT_ONLY == 0);
    for n in &mut *nodes {
        (n.allowed, n.denied) = (if is_owner && !owner_rights { READ_CONTROL | WRITE_DAC } else { 0 }, 0);
    }
    // A check without types has one node, which every entry that counts reaches.
    let typed = nodes.first().is_some_and(|n| n.object_type.is_some());
    for e in aces.clone() {
        // Without types, an allow entry for one of them grants nothing.
        let Some(allows) = effect(e.ace, holds).filter(|&yes| typed || !yes || object_type(e.ace).is_none()) else {
            continue;
        };
        let sid = if e.sid == PRINCIPAL_SELF { principal.unwrap_or(e.sid) } else { e.sid };
        if e.flags & INHERIT_ONLY != 0 || !holds(if sid == OWNER_RIGHTS { owner } else { sid }, !allows) {
            continue;
        }
        let node = match object_type(e.ace) {
            Some(g) if typed => nodes.iter().position(|n| n.object_type.is_some_and(|t| t == g)),
            _ => Some(0),
        };
        let Some(i) = node else { continue };
        if allows { allow(nodes, i, e.mask) } else { deny(nodes, i, e.mask) }
    }
}

/// An entry of an ACL: its bytes, flags, mask and SID (none for a type
/// without one).
#[derive(Clone, Copy)]
struct Entry<'a> {
    ace: &'a [u8],
    flags: u8,
    mask: u32,
    sid: &'a [u8],
}

/// The entries of the ACL at `start`, each checked against the ACL's size.
fn entries(sd: &[u8], start: usize) -> Result<impl Iterator<Item = Entry<'_>> + Clone, Error> {
    let h = at::<Acl>(sd, start).ok_or(Error::InvalidAcl)?;
    let (size, count) = (usize::from(h.acl_size), usize::from(h.ace_count));
    let acl = sd.get(start..start + size).ok_or(Error::InvalidAcl)?;
    if size < Acl::SIZE || !matches!(h.acl_revision, 2 | 4) {
        return Err(Error::InvalidAcl);
    }
    let mut o = Acl::SIZE;
    for _ in 0..count {
        let s = usize::from(at::<AceHeader>(acl, o).ok_or(Error::InvalidAcl)?.ace_size);
        let ace = acl.get(o..o + s).filter(|a| a.len() >= 8).ok_or(Error::InvalidAcl)?;
        // An entry that grants or denies to nobody that can be read.
        if allows(ace[0]).is_some() && acl::sid_of(ace).is_none() {
            return Err(Error::InvalidAcl);
        }
        o += s;
    }
    let mut o = Acl::SIZE;
    Ok((0..count).map(move |_| {
        let e = at::<AccessAllowedAce>(acl, o).unwrap_or_default();
        let ace = acl.get(o..o + usize::from(e.header.ace_size)).unwrap_or(&[]);
        o += ace.len();
        Entry { ace, flags: e.header.ace_flags, mask: e.mask, sid: acl::sid_of(ace).unwrap_or(&[]) }
    }))
}

#[cfg(test)]
mod tests {
    extern crate alloc;
    use alloc::vec;
    use alloc::vec::Vec;

    use super::*;
    use crate::secdesc::FILE_MAPPING;

    const USER: [u8; 28] = [1, 5, 0, 0, 0, 0, 0, 5, 21, 0, 0, 0, 1, 0, 0, 0, 2, 0, 0, 0, 3, 0, 0, 0, 0xE9, 3, 0, 0];
    const EVERYONE: [u8; 12] = [1, 1, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0];
    const SYSTEM: [u8; 12] = [1, 1, 0, 0, 0, 0, 0, 5, 18, 0, 0, 0];
    const ALLOWED: u8 = acl::ACCESS_ALLOWED_ACE_TYPE;
    const DENIED: u8 = acl::ACCESS_DENIED;
    const ALLOWED_OBJECT: u8 = acl::ALLOWED_OBJECT;
    const DENIED_OBJECT: u8 = acl::DENIED_OBJECT;
    const TYPE_PRESENT: u32 = acl::OBJECT_TYPE_PRESENT;
    const FILE_READ_DATA: u32 = 1;
    const FILE_WRITE_DATA: u32 = 2;

    /// An entry: type, flags, mask, SID.
    type Ace<'a> = (u8, u8, u32, &'a [u8]);

    /// A self-relative descriptor: owner, group SYSTEM, and the DACL of
    /// `aces` when `dacl`.
    fn sd(owner: &[u8], dacl: Option<&[Ace]>) -> Vec<u8> {
        let mut acl = Vec::new();
        if let Some(aces) = dacl {
            let mut body = Vec::new();
            for (ty, flags, mask, s) in aces {
                body.extend([*ty, *flags]);
                body.extend(((8 + s.len()) as u16).to_le_bytes());
                body.extend(mask.to_le_bytes());
                body.extend(*s);
            }
            acl.extend([2, 0]);
            acl.extend(((8 + body.len()) as u16).to_le_bytes());
            acl.extend((aces.len() as u16).to_le_bytes());
            acl.extend([0, 0]);
            acl.extend(body);
        }
        let control: u16 = SE_SELF_RELATIVE | if dacl.is_some() { SE_DACL_PRESENT } else { 0 };
        let mut out = vec![1u8, 0];
        out.extend(control.to_le_bytes());
        let owner_at = 20u32;
        let group_at = owner_at + owner.len() as u32;
        let dacl_at = if dacl.is_some() { group_at + SYSTEM.len() as u32 } else { 0 };
        for o in [owner_at, group_at, 0, dacl_at] {
            out.extend(o.to_le_bytes());
        }
        out.extend(owner);
        out.extend(SYSTEM);
        out.extend(acl);
        out
    }

    fn token(s: &[u8]) -> bool {
        s == USER || s == EVERYONE
    }

    fn check_of(sd: &[u8], desired: u32) -> Result<Result<u32, u32>, Error> {
        check(sd, &token, desired, &FILE_MAPPING)
    }

    #[test]
    fn allow_and_deny_entries_in_order() {
        let d = sd(&SYSTEM, Some(&[(ALLOWED, 0, FILE_READ_DATA, &USER), (DENIED, 0, FILE_WRITE_DATA, &EVERYONE)]));
        assert_eq!(check_of(&d, FILE_READ_DATA), Ok(Ok(FILE_READ_DATA)));
        assert_eq!(check_of(&d, FILE_READ_DATA | FILE_WRITE_DATA), Ok(Err(ACCESS_DENIED)));
        // A deny entry after the allow that granted the right does not take it back.
        let d = sd(&SYSTEM, Some(&[(ALLOWED, 0, 0x1F01FF, &USER), (DENIED, 0, FILE_WRITE_DATA, &EVERYONE)]));
        assert_eq!(check_of(&d, FILE_WRITE_DATA), Ok(Ok(FILE_WRITE_DATA)));
        // A deny first wins.
        let d = sd(&SYSTEM, Some(&[(DENIED, 0, FILE_WRITE_DATA, &EVERYONE), (ALLOWED, 0, 0x1F01FF, &USER)]));
        assert_eq!(check_of(&d, FILE_WRITE_DATA), Ok(Err(ACCESS_DENIED)));
        assert_eq!(check_of(&d, MAXIMUM_ALLOWED), Ok(Ok(0x1F01FF & !FILE_WRITE_DATA)));
        // An entry for a SID the token lacks, and an inherit-only entry, count for nothing.
        let d = sd(&SYSTEM, Some(&[(ALLOWED, 0, 0x1F01FF, &SYSTEM), (ALLOWED, INHERIT_ONLY, 0x1F01FF, &USER)]));
        assert_eq!(check_of(&d, FILE_READ_DATA), Ok(Err(ACCESS_DENIED)));
        assert_eq!(check_of(&d, MAXIMUM_ALLOWED), Ok(Err(ACCESS_DENIED)));
    }

    #[test]
    fn what_is_not_worked_out_denies_and_never_grants() {
        let all = 0x1F01FF;
        let after = |ty: u8, who: &[u8]| {
            let d = sd(&SYSTEM, Some(&[(ty, 0, FILE_WRITE_DATA, who), (ALLOWED, 0, all, &USER)]));
            (check_of(&d, FILE_WRITE_DATA), check_of(&d, MAXIMUM_ALLOWED))
        };
        let denied = (Ok(Err(ACCESS_DENIED)), Ok(Ok(all & !FILE_WRITE_DATA)));
        let granted = (Ok(Ok(FILE_WRITE_DATA)), Ok(Ok(all)));
        // The flags word of an object entry, its object type, then the SID.
        let typed = [&[1, 0, 0, 0][..], &[0xAB; 16], &EVERYONE].concat();
        let inheriting = [&[2, 0, 0, 0][..], &[0xAB; 16], &EVERYONE].concat();
        let untyped = [&[0, 0, 0, 0][..], &EVERYONE].concat();
        assert_eq!(after(DENIED_CALLBACK, &EVERYONE), denied);
        assert_eq!(after(DENIED_CALLBACK, &SYSTEM), granted, "someone else's");
        for ty in [acl::DENIED_OBJECT, DENIED_CALLBACK_OBJECT] {
            for who in [&typed, &inheriting, &untyped] {
                assert_eq!(after(ty, who), denied, "{ty}");
            }
        }
        let alone = |ty: u8, who: &[u8]| check_of(&sd(&SYSTEM, Some(&[(ty, 0, all, who)])), FILE_READ_DATA);
        assert_eq!(alone(acl::ALLOWED_OBJECT, &untyped), Ok(Ok(FILE_READ_DATA)));
        assert_eq!(alone(acl::ALLOWED_OBJECT, &typed), Ok(Err(ACCESS_DENIED)));
        for (ty, who) in [(0x09, &EVERYONE[..]), (0x0B, &untyped), (acl::MANDATORY_LABEL, &EVERYONE)] {
            assert_eq!(alone(ty, who), Ok(Err(ACCESS_DENIED)), "{ty}");
        }
    }

    /// The answers of run 51923981536 for conditional entries, to its token
    /// of Everyone (probe `token`, section `conditions`).
    #[test]
    fn a_condition_decides_what_its_entry_does() {
        let of = |dacl: &str, desired: u32| {
            let text: Vec<u16> = alloc::format!("O:SYG:SYD:{dacl}").encode_utf16().collect();
            let at = |i: usize| text[i];
            let mut b = vec![0; crate::sddl::convert(&at, text.len(), &mut |_, _| {}).unwrap()];
            crate::sddl::convert(&at, text.len(), &mut |o, x| b[o..o + x.len()].copy_from_slice(x)).unwrap();
            check_of(&b, desired).unwrap()
        };
        let no = Err(ACCESS_DENIED);
        for (condition, granted) in [
            ("(1 == 1)", None),
            ("(Member_of {SID(WD)})", Some(3)),
            ("(Member_of {SID(PS)})", None),
            ("(!(Member_of {SID(PS)}))", Some(3)),
            ("(Member_of_Any {SID(PS), SID(WD)})", Some(3)),
            ("(@User.minwine == 5)", None),
            ("(!(@User.minwine == 5))", None),
            ("(Exists minwine)", None),
            ("(@User.minwine == 5 || Member_of {SID(WD)})", Some(3)),
        ] {
            let dacl = alloc::format!("(XA;;0x3;;;WD;{condition})");
            assert_eq!(of(&dacl, MAXIMUM_ALLOWED), granted.ok_or(ACCESS_DENIED), "{condition}");
            assert_eq!(of(&dacl, 2), granted.map(|_| 2).ok_or(ACCESS_DENIED), "{condition}");
        }
        for (condition, granted) in
            [("(@User.minwine == 5)", 2), ("(Member_of {SID(WD)})", 2), ("(Member_of {SID(PS)})", 3)]
        {
            let dacl = alloc::format!("(XD;;0x1;;;WD;{condition})(A;;0x3;;;WD)");
            assert_eq!(of(&dacl, MAXIMUM_ALLOWED), Ok(granted), "{condition}");
        }
        // Generic rights are not mapped.
        assert_eq!((of("(A;;GR;;;WD)", 1), of("(A;;GR;;;WD)", MAXIMUM_ALLOWED)), (no, Ok(0x8000_0000)));
    }

    #[test]
    fn an_entry_whose_sid_cannot_be_read_spoils_the_list() {
        let mut wrong = EVERYONE;
        wrong[0] = 9; // the SID's revision
        for ty in [DENIED, ALLOWED, DENIED_CALLBACK] {
            let d = sd(&SYSTEM, Some(&[(ty, 0, FILE_WRITE_DATA, &wrong), (ALLOWED, 0, 0x1F01FF, &USER)]));
            assert_eq!(check_of(&d, FILE_WRITE_DATA), Err(Error::InvalidAcl), "{ty}");
        }
        // A label or an audit has no part in the check.
        let d = sd(&SYSTEM, Some(&[(acl::MANDATORY_LABEL, 0, 1, &wrong), (ALLOWED, 0, 0x1F01FF, &USER)]));
        assert_eq!(check_of(&d, FILE_WRITE_DATA), Ok(Ok(FILE_WRITE_DATA)));
    }

    #[test]
    fn generic_requests_fail() {
        let d = sd(&SYSTEM, Some(&[(ALLOWED, 0, 0x8000_0000, &USER)]));
        assert_eq!(check_of(&d, 0x8000_0000), Err(Error::GenericNotMapped));
    }

    #[test]
    fn the_owner_gets_read_control_and_write_dac_unless_owner_rights_says() {
        let d = sd(&USER, Some(&[]));
        assert_eq!(check_of(&d, READ_CONTROL | WRITE_DAC), Ok(Ok(READ_CONTROL | WRITE_DAC)));
        assert_eq!(check_of(&d, FILE_READ_DATA), Ok(Err(ACCESS_DENIED)), "an empty DACL");
        assert_eq!(check_of(&d, MAXIMUM_ALLOWED), Ok(Ok(READ_CONTROL | WRITE_DAC)));
        let d = sd(&USER, Some(&[(ALLOWED, 0, READ_CONTROL, &OWNER_RIGHTS)]));
        assert_eq!(check_of(&d, READ_CONTROL), Ok(Ok(READ_CONTROL)));
        assert_eq!(check_of(&d, WRITE_DAC), Ok(Err(ACCESS_DENIED)));
        // One for the children only leaves the owner its rights.
        let d = sd(&USER, Some(&[(ALLOWED, INHERIT_ONLY, READ_CONTROL, &OWNER_RIGHTS)]));
        assert_eq!(check_of(&d, READ_CONTROL | WRITE_DAC), Ok(Ok(READ_CONTROL | WRITE_DAC)));
        // An owner held for denying only is denied by one, and allowed by none.
        let deny_only = Client::of(&|s, deny| s == EVERYONE || deny && s == USER);
        for ace in [(DENIED, 0, FILE_READ_DATA, &OWNER_RIGHTS[..]), (ALLOWED, 0, FILE_WRITE_DATA, &OWNER_RIGHTS)] {
            let d = sd(&USER, Some(&[ace, (ALLOWED, 0, FILE_READ_DATA, &EVERYONE)]));
            let mut n = [Node::default()];
            check_tree(&d, &deny_only, None, ace.2, &FILE_MAPPING, &mut n).unwrap();
            assert_eq!(n[0].status, ACCESS_DENIED, "{ace:?}");
        }
    }

    #[test]
    fn no_dacl_grants_all_and_the_descriptor_is_checked() {
        let d = sd(&SYSTEM, None);
        assert_eq!(check_of(&d, FILE_WRITE_DATA), Ok(Ok(FILE_WRITE_DATA)));
        assert_eq!(check_of(&d, MAXIMUM_ALLOWED), Ok(Ok(FILE_MAPPING.all)));
        assert_eq!(check_of(&d, 0), Ok(Err(ACCESS_DENIED)));
        assert_eq!(check_of(&d, ACCESS_SYSTEM_SECURITY), Ok(Err(PRIVILEGE_NOT_HELD)));
        let mut no_owner = d.clone();
        no_owner[4..8].copy_from_slice(&0u32.to_le_bytes());
        assert_eq!(check_of(&no_owner, FILE_READ_DATA), Err(Error::InvalidDescriptor));
        assert_eq!(check_of(&d[..22], FILE_READ_DATA), Err(Error::InvalidDescriptor));
        let mut bad_acl = sd(&SYSTEM, Some(&[(ALLOWED, 0, 1, &USER)]));
        let n = bad_acl.len();
        bad_acl[n - 28 - 6] = 200; // the ACE's size past the ACL
        assert_eq!(check_of(&bad_acl, FILE_READ_DATA), Err(Error::InvalidAcl));
    }

    /// An allowed or denied object entry for the type of 16 bytes `t`.
    fn object_ace(ty: u8, mask: u32, t: u8, sid: &[u8]) -> Vec<u8> {
        let mut v = vec![ty, 0];
        v.extend(((12 + GUID + sid.len()) as u16).to_le_bytes());
        v.extend(mask.to_le_bytes());
        v.extend(TYPE_PRESENT.to_le_bytes());
        v.extend([t; GUID]);
        v.extend(sid);
        v
    }

    /// `sd` with the raw entries `aces` as its DACL.
    fn with_entries(aces: &[Vec<u8>]) -> Vec<u8> {
        let mut d = sd(&SYSTEM, Some(&[]));
        let acl = d.len() - 8;
        let body: Vec<u8> = aces.concat();
        d[acl] = 4;
        d[acl + 2..acl + 4].copy_from_slice(&((8 + body.len()) as u16).to_le_bytes());
        d[acl + 4..acl + 6].copy_from_slice(&(aces.len() as u16).to_le_bytes());
        d.extend(body);
        d
    }

    /// A root (1) with a set (2) of two properties (3 and 4), and another
    /// set (5).
    fn tree() -> [Node; 5] {
        [(0, 1), (1, 2), (2, 3), (2, 4), (1, 5)].map(|(level, t)| Node::new(level, [t; GUID]))
    }

    fn on_tree(d: &[u8], client: &Client<'_>, desired: u32) -> Vec<(u32, u32)> {
        let mut nodes = tree();
        check_tree(d, client, None, desired, &FILE_MAPPING, &mut nodes).unwrap();
        nodes.iter().map(|n| (n.granted, n.status)).collect()
    }

    #[test]
    fn an_object_entry_reaches_its_node_what_is_below_and_a_whole_parent() {
        let me = Client::of(&|s, _| token(s));
        let (yes, no) = ((1, 0), (0, ACCESS_DENIED));
        let d = with_entries(&[object_ace(ALLOWED_OBJECT, 1, 2, &USER)]);
        assert_eq!(on_tree(&d, &me, 1), [no, yes, yes, yes, no]);
        // One property is not its set; both are.
        let d = with_entries(&[object_ace(ALLOWED_OBJECT, 1, 3, &USER)]);
        assert_eq!(on_tree(&d, &me, 1), [no, no, yes, no, no]);
        let d = with_entries(&[object_ace(ALLOWED_OBJECT, 1, 3, &USER), object_ace(ALLOWED_OBJECT, 1, 4, &USER)]);
        assert_eq!(on_tree(&d, &me, 1), [no, yes, yes, yes, no]);
        let all: Vec<_> = [2, 5].map(|t| object_ace(ALLOWED_OBJECT, 1, t, &USER)).into();
        assert_eq!(on_tree(&with_entries(&all), &me, 1), [yes; 5]);
        // A denied property denies its set and the root, not the others.
        let d = with_entries(&[object_ace(DENIED_OBJECT, 1, 4, &USER), object_ace(ALLOWED_OBJECT, 1, 1, &USER)]);
        assert_eq!(on_tree(&d, &me, 1), [no, no, yes, no, yes]);
        assert_eq!(on_tree(&d, &me, MAXIMUM_ALLOWED), [no, no, yes, no, yes]);
        // What was asked is not all there: the part that is.
        assert_eq!(on_tree(&d, &me, 3)[2], (1, ACCESS_DENIED));
        // A type that is not in the tree, or no tree at all.
        let d = with_entries(&[object_ace(ALLOWED_OBJECT, 1, 9, &USER)]);
        assert_eq!(on_tree(&d, &me, 1), [no; 5]);
        assert_eq!(check_of(&d, 1), Ok(Err(ACCESS_DENIED)));
    }

    #[test]
    fn what_is_not_worked_out_denies_in_a_tree_too() {
        let me = Client::of(&|s, _| token(s));
        let (yes, no) = ((1, 0), (0, ACCESS_DENIED));
        let all = object_ace(ALLOWED_OBJECT, 1, 1, &USER);
        // A conditional deny on a property denies it, its set and the root.
        let d = with_entries(&[object_ace(DENIED_CALLBACK_OBJECT, 1, 4, &EVERYONE), all.clone()]);
        assert_eq!(on_tree(&d, &me, 1), [no, no, yes, no, yes]);
        // One without a type, everything.
        let d = sd(&SYSTEM, Some(&[(DENIED_CALLBACK, 0, 1, &EVERYONE), (ALLOWED, 0, 3, &USER)]));
        assert_eq!((on_tree(&d, &me, 1), on_tree(&d, &me, 2)), (vec![no; 5], vec![(2, 0); 5]));
        // A conditional allow (9, 11) grants nothing.
        let d = with_entries(&[object_ace(0x0B, 1, 1, &USER)]);
        assert_eq!(on_tree(&d, &me, 1), [no; 5]);
        assert_eq!(on_tree(&sd(&SYSTEM, Some(&[(0x09, 0, 1, &USER)])), &me, 1), [no; 5]);
        // A denied type that is not in the tree counts for nothing; without a
        // tree it denies.
        let d = with_entries(&[object_ace(DENIED_OBJECT, 1, 9, &USER), all]);
        assert_eq!(on_tree(&d, &me, 1), [yes; 5]);
        let plain = [&[ALLOWED, 0, 36, 0, 3, 0, 0, 0][..], &USER].concat();
        let d = with_entries(&[object_ace(DENIED_OBJECT, 1, 9, &USER), plain]);
        assert_eq!((check_of(&d, 1), check_of(&d, 2)), (Ok(Err(ACCESS_DENIED)), Ok(Ok(2))));
    }

    #[test]
    fn a_sid_that_cannot_be_read_spoils_the_list_of_a_tree() {
        let me = Client::of(&|s, _| token(s));
        let mut wrong = EVERYONE;
        wrong[0] = 9; // the SID's revision
        let allow = object_ace(ALLOWED_OBJECT, 1, 1, &USER);
        let run = |d: &[u8]| check_tree(d, &me, None, 1, &FILE_MAPPING, &mut tree());
        for ty in [ALLOWED_OBJECT, DENIED_OBJECT, DENIED_CALLBACK_OBJECT] {
            let d = with_entries(&[object_ace(ty, 1, 9, &wrong), allow.clone()]);
            assert_eq!((run(&d), check_of(&d, 1)), (Err(Error::InvalidAcl), Err(Error::InvalidAcl)), "{ty}");
            // Too short for its type and SID.
            let mut short = object_ace(ty, 1, 9, &USER);
            short.truncate(16);
            short[2] = 16;
            assert_eq!(run(&with_entries(&[short, allow.clone()])), Err(Error::InvalidAcl), "{ty}");
        }
        let label = [&[acl::MANDATORY_LABEL, 0, 20, 0, 1, 0, 0, 0][..], &wrong].concat();
        assert!(run(&with_entries(&[label, allow])).is_ok(), "a label has no part in the check");
    }

    #[test]
    fn a_tree_has_one_root_and_no_gaps() {
        let level = |l: &[u16]| is_tree(&l.iter().map(|&l| Node::new(l, [0; GUID])).collect::<Vec<_>>());
        assert!(is_tree(&tree()) && level(&[0]));
        for bad in [&[][..], &[1], &[0, 2], &[0, 1, 0], &[0, 0]] {
            assert!(!level(bad), "{bad:?}");
        }
    }

    #[test]
    fn the_principal_stands_for_principal_self() {
        let d = sd(&SYSTEM, Some(&[(ALLOWED, 0, 1, &PRINCIPAL_SELF)]));
        let me = Client::of(&|s, _| token(s));
        let grants = |principal: Option<&[u8]>| {
            let mut n = [Node::default()];
            check_tree(&d, &me, principal, 1, &FILE_MAPPING, &mut n).unwrap();
            n[0].status == 0
        };
        assert!(grants(Some(&USER)));
        assert!(!grants(Some(&SYSTEM)) && !grants(None));
    }

    #[test]
    fn deny_only_groups_and_restricting_sids() {
        // Everyone is held for denying only.
        let holds = |s: &[u8], deny: bool| s == USER || deny && s == EVERYONE;
        let client = Client::of(&holds);
        let one = |d: &[u8], c: &Client<'_>, desired: u32| {
            let mut n = [Node::default()];
            check_tree(d, c, None, desired, &FILE_MAPPING, &mut n).unwrap();
            (n[0].granted, n[0].status)
        };
        let allows = |s: &[u8]| sd(&SYSTEM, Some(&[(ALLOWED, 0, 3, s)]));
        assert_eq!(one(&allows(&EVERYONE), &client, 1), (0, ACCESS_DENIED));
        let d = sd(&SYSTEM, Some(&[(DENIED, 0, 1, &EVERYONE), (ALLOWED, 0, 3, &USER)]));
        assert_eq!((one(&d, &client, 1), one(&d, &client, 2)), ((0, ACCESS_DENIED), (2, 0)));
        // Restricted to Everyone: both must be allowed.
        let restricting = |s: &[u8], _: bool| s == EVERYONE;
        let r = Client { restricting: Some(&restricting), ..client };
        assert_eq!(one(&allows(&USER), &r, 1), (0, ACCESS_DENIED));
        let both = sd(&SYSTEM, Some(&[(ALLOWED, 0, 3, &USER), (ALLOWED, 0, 1, &EVERYONE)]));
        assert_eq!((one(&both, &r, 1), one(&both, &r, 2)), ((1, 0), (0, ACCESS_DENIED)));
        // Restricted for writing only.
        let w = Client { write_only: true, ..r };
        assert_eq!((one(&allows(&USER), &w, 1), one(&allows(&USER), &w, 2)), ((1, 0), (0, ACCESS_DENIED)));
        let all = sd(&SYSTEM, Some(&[(ALLOWED, 0, 0x1F01FF, &USER)]));
        let left = 0x1F01FF & !(FILE_MAPPING.write & !(FILE_MAPPING.read | FILE_MAPPING.execute)) & !0xD_0000;
        assert_eq!(one(&all, &w, MAXIMUM_ALLOWED), (left, 0));
    }

    /// `d` with a SACL of one mandatory label: flags, policy and level.
    fn labelled(mut d: Vec<u8>, flags: u8, policy: u32, level: u32) -> Vec<u8> {
        let at = (d.len() as u32).to_le_bytes();
        d[2] |= SE_SACL_PRESENT as u8;
        d[12..16].copy_from_slice(&at);
        d.extend([2, 0, 28, 0, 1, 0, 0, 0, acl::MANDATORY_LABEL, flags, 20, 0]);
        d.extend(policy.to_le_bytes());
        d.extend([1, 1, 0, 0, 0, 0, 0, 16]);
        d.extend(level.to_le_bytes());
        d
    }

    #[test]
    fn a_lower_token_gets_what_the_label_leaves_it() {
        const LOW: u32 = 0x1000;
        const HIGH: u32 = 0x3000;
        let all = || sd(&USER, Some(&[(ALLOWED, 0, 0x1F01FF, &USER)]));
        let run = |d: &[u8], level: u32, desired: u32| {
            let mut n = [Node::default()];
            let client = Client { integrity: Some(level), ..Client::of(&|s, _| token(s)) };
            check_tree(d, &client, None, desired, &FILE_MAPPING, &mut n).unwrap();
            if n[0].status == 0 { n[0].granted } else { 0 }
        };
        let (read, execute) = (FILE_MAPPING.read, FILE_MAPPING.execute);
        // No label, one of the medium level, one for the children only, and
        // SACLs that say nothing: a low token does not write, nor delete.
        let mut broken = labelled(all(), 0, NO_WRITE_UP, LOW);
        let end = broken.len();
        broken[end - 12] = 9; // the SID's revision
        for d in [
            all(),
            sd(&USER, None),
            labelled(all(), 0, NO_WRITE_UP, MEDIUM),
            labelled(all(), INHERIT_ONLY, NO_WRITE_UP | NO_READ_UP, HIGH),
            broken,
        ] {
            for right in [FILE_WRITE_DATA, DELETE, WRITE_DAC, WRITE_OWNER, FILE_READ_DATA | FILE_WRITE_DATA] {
                assert_eq!((run(&d, LOW, right), run(&d, MEDIUM, right)), (0, right), "{right:#x}");
            }
            assert_eq!(run(&d, LOW, FILE_READ_DATA), FILE_READ_DATA);
            assert_eq!(run(&d, LOW, MAXIMUM_ALLOWED), read | execute);
            assert_eq!(run(&d, MEDIUM, MAXIMUM_ALLOWED), 0x1F01FF);
        }
        // A low object is a low token's to write; a high one no medium
        // token's, and by its policy not to read or run either.
        assert_eq!(run(&labelled(all(), 0, NO_WRITE_UP, LOW), LOW, FILE_WRITE_DATA), FILE_WRITE_DATA);
        assert_eq!(run(&labelled(all(), 0, NO_WRITE_UP, HIGH), MEDIUM, FILE_WRITE_DATA), 0);
        let d = labelled(all(), 0, NO_WRITE_UP | NO_READ_UP, HIGH);
        assert_eq!((run(&d, MEDIUM, FILE_READ_DATA), run(&d, MEDIUM, MAXIMUM_ALLOWED)), (0, execute));
        assert_eq!(run(&labelled(all(), 0, 7, HIGH), MEDIUM, MAXIMUM_ALLOWED), 0);
        assert_eq!(run(&labelled(all(), 0, 0, HIGH), MEDIUM, FILE_WRITE_DATA), FILE_WRITE_DATA);
        // The DACL still counts, and the privilege does not go around it.
        assert_eq!(run(&sd(&USER, Some(&[])), LOW, FILE_READ_DATA), 0);
        let mut n = [Node::default()];
        let owner = Client { integrity: Some(LOW), take_ownership: true, ..Client::of(&|s, _| token(s)) };
        check_tree(&all(), &owner, None, WRITE_OWNER, &FILE_MAPPING, &mut n).unwrap();
        assert_eq!(n[0].status, ACCESS_DENIED);
        // Without the policy there is no such check.
        assert_eq!(check_of(&labelled(all(), 0, 7, HIGH), FILE_WRITE_DATA), Ok(Ok(FILE_WRITE_DATA)));
    }

    #[test]
    fn privileges_grant_the_sacl_and_ownership() {
        let d = sd(&SYSTEM, Some(&[(ALLOWED, 0, 1, &USER)]));
        let run = |c: &Client<'_>, desired: u32| {
            let mut n = [Node::default()];
            let used = check_tree(&d, c, None, desired, &FILE_MAPPING, &mut n).unwrap();
            (n[0].granted, n[0].status, used)
        };
        let none = Client::of(&|s, _| token(s));
        assert_eq!(run(&none, ACCESS_SYSTEM_SECURITY), (0, PRIVILEGE_NOT_HELD, Used::default()));
        assert_eq!(run(&none, WRITE_OWNER), (0, ACCESS_DENIED, Used::default()));
        let both = Client { security: true, take_ownership: true, ..none };
        let sacl = Used { security: true, take_ownership: false };
        assert_eq!(run(&both, ACCESS_SYSTEM_SECURITY), (ACCESS_SYSTEM_SECURITY, 0, sacl));
        assert_eq!(run(&both, ACCESS_SYSTEM_SECURITY | 2), (0, ACCESS_DENIED, sacl));
        assert_eq!(run(&both, WRITE_OWNER | 1), (WRITE_OWNER | 1, 0, Used { security: false, take_ownership: true }));
        assert_eq!(run(&both, 1), (1, 0, Used::default()));
    }
}
