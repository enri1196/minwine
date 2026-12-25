//! `BuildSecurityDescriptorW`'s merge (M11, D794): a new self-relative
//! security descriptor from an old one's parts, an owner and a group, and
//! `EXPLICIT_ACCESS` entries applied to the old DACL as `SetEntriesInAcl`
//! applies them.
//!
//! Learn's `ACCESS_MODE` gives each mode's effect on the trustee's
//! existing entries:
//! - `GRANT_ACCESS`: an allow entry with the rights combined with the
//!   trustee's existing allowed rights;
//! - `SET_ACCESS`: an allow entry, the trustee's existing entries
//!   discarded;
//! - `DENY_ACCESS`: a deny entry, added to the trustee's existing denied
//!   rights;
//! - `REVOKE_ACCESS`: the trustee's allow entries removed, nothing added.
//!
//! Learn's "Order of ACEs in a DACL" gives the canonical order the result
//! keeps: explicit deny entries, explicit allow entries, then inherited
//! ones in their old order.
//!
//! Inferred, not observed (`m11_security_probe` prints each):
//! - new entries come before the old explicit entries of their class;
//! - "existing" means explicit entries with the same inheritance flags,
//!   inherited entries stay as they are, and `GRANT_ACCESS` leaves the
//!   trustee's deny entries alone;
//! - a NULL old DACL counts as an empty one;
//! - an entry for object types is an object entry, and merges with the
//!   trustee's old entries for the same types only (D1282);
//! - the parts after the header in the order SACL, DACL, owner, group, as
//!   [`crate::sddl`] lays them out.

use nt_types::abi::{AceHeader, Acl as AclHeader, Plain};

use crate::acl::{ALLOWED_OBJECT, DENIED_OBJECT, MAX_ACL_REVISION};
use crate::acl::{INHERITED_OBJECT_TYPE_PRESENT, OBJECT_TYPE_PRESENT};
use crate::aclinfo::Objects;
use crate::sid;

/// A SID's bytes and length.
pub type Sid = ([u8; sid::length(sid::MAX_SUB_AUTHORITIES)], usize);

/// `ACCESS_MODE` values.
pub const GRANT_ACCESS: u32 = 1;
pub const SET_ACCESS: u32 = 2;
pub const DENY_ACCESS: u32 = 3;
pub const REVOKE_ACCESS: u32 = 4;

/// `SECURITY_DESCRIPTOR_CONTROL` bits.
pub const SE_DACL_PRESENT: u16 = 0x0004;
pub const SE_SACL_PRESENT: u16 = 0x0010;
pub const SE_SELF_RELATIVE: u16 = 0x8000;
/// `SECURITY_DESCRIPTOR_RELATIVE`'s size.
pub const HEADER: usize = 20;
const ACL_HEADER: usize = 8;
const ACL_REVISION: u8 = 2;
const ACCESS_ALLOWED: u8 = 0x00;
const ACCESS_DENIED: u8 = 0x01;
/// The access-denied types, the callback forms (0x0A, 0x0C) among them.
const fn denies(ty: u8) -> bool {
    matches!(ty, ACCESS_DENIED | DENIED_OBJECT | 0x0A | 0x0C)
}
/// `INHERITED_ACE`.
const INHERITED: u8 = 0x10;
/// `VALID_INHERIT_FLAGS`.
const INHERIT_MASK: u8 = 0x1F;

/// Why no descriptor was built.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// An unknown mode or a malformed entry.
    InvalidParameter,
    /// The old ACL is malformed, or the new one would not fit 64 KiB.
    InvalidAcl,
}

impl Error {
    /// The Win32 error `BuildSecurityDescriptorW` returns:
    /// `ERROR_INVALID_PARAMETER`, `ERROR_INVALID_ACL` (inferred).
    pub const fn win32(self) -> u32 {
        match self {
            Error::InvalidParameter => 87,
            Error::InvalidAcl => 1336,
        }
    }
}

/// One `EXPLICIT_ACCESS`, its trustee already a SID.
#[derive(Clone, Copy, Debug)]
pub struct Entry {
    pub mode: u32,
    pub mask: u32,
    /// `grfInheritance`'s ACE flags.
    pub inherit: u8,
    /// The object types of an object entry (`OBJECTS_AND_SID`).
    pub objects: Option<Objects>,
    pub sid: Sid,
}

impl Entry {
    /// What an object entry has between its mask and its SID: the flags and
    /// the types it has. Nothing for a plain one.
    fn middle(&self) -> ([u8; 36], usize) {
        let (mut b, mut n) = ([0; 36], 0);
        let mut put = |part: &[u8]| {
            b[n..n + part.len()].copy_from_slice(part);
            n += part.len();
        };
        if let Some((present, ty, inherited)) = &self.objects {
            put(&present.to_le_bytes());
            for (bit, guid) in [(OBJECT_TYPE_PRESENT, ty), (INHERITED_OBJECT_TYPE_PRESENT, inherited)] {
                if present & bit != 0 {
                    put(guid);
                }
            }
        }
        (b, n)
    }
}

/// An ACL's bytes from its header on.
#[derive(Clone, Copy)]
pub struct Acl<'a> {
    pub at: &'a dyn Fn(usize) -> u8,
}

impl core::fmt::Debug for Acl<'_> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Acl").field("size", &self.size()).finish()
    }
}

/// One entry of an ACL as read.
#[derive(Clone, Copy)]
struct Ace {
    start: usize,
    ty: u8,
    flags: u8,
    size: usize,
}

impl Acl<'_> {
    /// `N` bytes from `at`.
    fn bytes<const N: usize>(&self, at: usize) -> [u8; N] {
        core::array::from_fn(|i| (self.at)(at + i))
    }

    /// The `ACL` header.
    fn header(&self) -> AclHeader {
        AclHeader::read_from(&self.bytes::<{ AclHeader::SIZE }>(0)).unwrap_or_default()
    }

    /// The `ACE_HEADER` at `at`.
    fn ace_header(&self, at: usize) -> AceHeader {
        AceHeader::read_from(&self.bytes::<{ AceHeader::SIZE }>(at)).unwrap_or_default()
    }

    fn revision(&self) -> u8 {
        self.header().acl_revision
    }

    fn size(&self) -> usize {
        usize::from(self.header().acl_size)
    }

    /// The ACL's entries, checked against its size.
    fn aces(&self) -> Result<impl Iterator<Item = Ace> + '_, Error> {
        let (size, count) = (self.size(), self.header().ace_count);
        let mut at = ACL_HEADER;
        for _ in 0..count {
            let s = usize::from(self.ace_header(at).ace_size);
            if s < 8 || at + s > size {
                return Err(Error::InvalidAcl);
            }
            at += s;
        }
        let mut at = ACL_HEADER;
        Ok((0..count).map(move |_| {
            let h = self.ace_header(at);
            let ace = Ace { start: at, ty: h.ace_type, flags: h.ace_flags, size: usize::from(h.ace_size) };
            at += ace.size;
            ace
        }))
    }

    fn mask(&self, a: Ace) -> u32 {
        u32::from_le_bytes([0, 1, 2, 3].map(|i| (self.at)(a.start + 4 + i)))
    }

    /// Whether `a` is an allow or deny entry for `e`'s trustee, and for its
    /// object types if it has any.
    fn is_for(&self, a: Ace, e: &Entry) -> bool {
        let types = if e.objects.is_some() { [ALLOWED_OBJECT, DENIED_OBJECT] } else { [ACCESS_ALLOWED, ACCESS_DENIED] };
        let (middle, n) = e.middle();
        let mut want = middle[..n].iter().chain(&e.sid.0[..e.sid.1]).zip(a.start + 8..);
        types.contains(&a.ty) && 8 + n + e.sid.1 <= a.size && want.all(|(&b, i)| (self.at)(i) == b)
    }
}

/// The parts of the descriptor the new one is merged with.
#[derive(Debug)]
pub struct Old<'a> {
    pub control: u16,
    pub owner: Option<Sid>,
    pub group: Option<Sid>,
    /// `None` with `SE_SACL_PRESENT` set is a NULL SACL.
    pub sacl: Option<Acl<'a>>,
    /// `None` with `SE_DACL_PRESENT` set is a NULL DACL.
    pub dacl: Option<Acl<'a>>,
}

struct Out<'a> {
    put: &'a mut dyn FnMut(usize, &[u8]),
    at: usize,
}

impl Out<'_> {
    fn bytes(&mut self, b: &[u8]) {
        (self.put)(self.at, b);
        self.at += b.len();
    }

    fn ace(&mut self, ty: u8, flags: u8, mask: u32, sid: &Sid) -> Result<(), Error> {
        let size = u16::try_from(8 + sid.1).map_err(|_| Error::InvalidParameter)?;
        self.bytes(&[ty, flags]);
        self.bytes(&size.to_le_bytes());
        self.bytes(&mask.to_le_bytes());
        self.bytes(&sid.0[..sid.1]);
        Ok(())
    }

    /// `e` as an allow or a deny entry with the rights `mask`.
    fn entry(&mut self, e: &Entry, deny: bool, mask: u32) -> Result<(), Error> {
        let (middle, n) = e.middle();
        let ty = match (e.objects.is_some(), deny) {
            (false, false) => ACCESS_ALLOWED,
            (false, true) => ACCESS_DENIED,
            (true, false) => ALLOWED_OBJECT,
            (true, true) => DENIED_OBJECT,
        };
        let size = u16::try_from(8 + n + e.sid.1).map_err(|_| Error::InvalidParameter)?;
        self.bytes(&[ty, e.inherit]);
        self.bytes(&size.to_le_bytes());
        self.bytes(&mask.to_le_bytes());
        self.bytes(&middle[..n]);
        self.bytes(&e.sid.0[..e.sid.1]);
        Ok(())
    }

    fn copy(&mut self, acl: &Acl, a: Ace) {
        for i in 0..a.size {
            self.bytes(&[(acl.at)(a.start + i)]);
        }
    }
}

/// Is the old entry `a` replaced or merged by one of `entries`?
fn taken(acl: &Acl, a: Ace, entries: &[Entry]) -> bool {
    if a.flags & INHERITED != 0 {
        return false;
    }
    entries.iter().any(|e| {
        acl.is_for(a, e)
            && match e.mode {
                SET_ACCESS => true,
                REVOKE_ACCESS => !denies(a.ty),
                GRANT_ACCESS => !denies(a.ty) && a.flags & INHERIT_MASK == e.inherit,
                DENY_ACCESS => denies(a.ty) && a.flags & INHERIT_MASK == e.inherit,
                _ => false,
            }
    })
}

/// The new DACL at `out`; returns nothing, the writer keeps the offset.
fn dacl(old: Option<Acl>, entries: &[Entry], out: &mut Out) -> Result<(), Error> {
    let start = out.at;
    out.at += ACL_HEADER;
    let mut count: u16 = 0;
    let mut bump = || count.checked_add(1).map(|c| count = c).ok_or(Error::InvalidAcl);
    // The old entries an entry merges with add their rights.
    let merged = |e: &Entry, deny: bool| -> Result<u32, Error> {
        let Some(acl) = old else { return Ok(e.mask) };
        Ok(acl
            .aces()?
            .filter(|&a| denies(a.ty) == deny && a.flags & INHERITED == 0 && a.flags & INHERIT_MASK == e.inherit)
            .filter(|&a| acl.is_for(a, e))
            .fold(e.mask, |m, a| m | acl.mask(a)))
    };
    for e in entries.iter().filter(|e| e.mode == DENY_ACCESS) {
        out.entry(e, true, merged(e, true)?)?;
        bump()?;
    }
    if let Some(acl) = old {
        for a in acl.aces()?.filter(|a| denies(a.ty) && a.flags & INHERITED == 0) {
            if !taken(&acl, a, entries) {
                out.copy(&acl, a);
                bump()?;
            }
        }
    }
    for e in entries.iter().filter(|e| e.mode == GRANT_ACCESS || e.mode == SET_ACCESS) {
        let mask = if e.mode == GRANT_ACCESS { merged(e, false)? } else { e.mask };
        out.entry(e, false, mask)?;
        bump()?;
    }
    if let Some(acl) = old {
        for a in acl.aces()?.filter(|a| !denies(a.ty) && a.flags & INHERITED == 0) {
            if !taken(&acl, a, entries) {
                out.copy(&acl, a);
                bump()?;
            }
        }
        for a in acl.aces()?.filter(|a| a.flags & INHERITED != 0) {
            out.copy(&acl, a);
            bump()?;
        }
    }
    let size = u16::try_from(out.at - start).map_err(|_| Error::InvalidAcl)?;
    let end = out.at;
    out.at = start;
    let least = if entries.iter().any(|e| e.objects.is_some()) { MAX_ACL_REVISION as u8 } else { ACL_REVISION };
    let revision = old.map_or(least, |a| a.revision().max(least));
    out.bytes(&[revision, 0]);
    out.bytes(&size.to_le_bytes());
    out.bytes(&count.to_le_bytes());
    out.bytes(&[0, 0]);
    out.at = end;
    Ok(())
}

/// The merged self-relative descriptor, written through `put(offset,
/// bytes)`; returns its size. A `put` that keeps nothing measures it.
pub fn build(
    old: Option<&Old>,
    owner: Option<&Sid>,
    group: Option<&Sid>,
    entries: &[Entry],
    put: &mut dyn FnMut(usize, &[u8]),
) -> Result<usize, Error> {
    if entries.iter().any(|e| !(GRANT_ACCESS..=REVOKE_ACCESS).contains(&e.mode) || e.inherit & !INHERIT_MASK != 0) {
        return Err(Error::InvalidParameter);
    }
    let mut out = Out { put, at: HEADER };
    // Windows' control was SE_SELF_RELATIVE | SE_SACL_PRESENT |
    // SE_DACL_PRESENT in every case native run 48656215886 tried (D802):
    // the SACL present (NULL when the old descriptor has none), and the old
    // descriptor's protected and auto-inherited bits not kept.
    let mut control = SE_SELF_RELATIVE | SE_SACL_PRESENT;
    let mut offsets = [0u32; 4]; // owner, group, sacl, dacl
    if let Some(o) = old
        && o.control & SE_SACL_PRESENT != 0
        && let Some(acl) = o.sacl
    {
        offsets[2] = out.at as u32;
        let _checked = acl.aces()?.count();
        for i in 0..acl.size() {
            out.bytes(&[(acl.at)(i)]);
        }
    }
    let old_dacl = old.filter(|o| o.control & SE_DACL_PRESENT != 0);
    if old_dacl.is_some() || !entries.is_empty() {
        control |= SE_DACL_PRESENT;
        offsets[3] = out.at as u32;
        dacl(old_dacl.and_then(|o| o.dacl), entries, &mut out)?;
    }
    let owner = owner.copied().or_else(|| old.and_then(|o| o.owner));
    let group = group.copied().or_else(|| old.and_then(|o| o.group));
    for (s, slot) in [(owner, 0), (group, 1)] {
        if let Some((bytes, n)) = s {
            offsets[slot] = out.at as u32;
            out.bytes(&bytes[..n]);
        }
    }
    let size = out.at;
    out.at = 0;
    out.bytes(&[1, 0]);
    out.bytes(&control.to_le_bytes());
    for o in offsets {
        out.bytes(&o.to_le_bytes());
    }
    Ok(size)
}

// ---------------------------------------------------------------------------
// SetEntriesInAcl and ACE inheritance (D844).

/// `SetEntriesInAclW`'s ACL (D844): `entries` applied to `old` as
/// [`build`] applies them to a descriptor's DACL (the same modes, the same
/// canonical order), written through `put(offset, bytes)` from offset 0;
/// returns its size. A `put` that keeps nothing measures it. With no
/// entries the old ACL is copied as it is (inferred: nothing to merge).
pub fn set_entries(old: Option<Acl>, entries: &[Entry], put: &mut dyn FnMut(usize, &[u8])) -> Result<usize, Error> {
    if entries.iter().any(|e| !(GRANT_ACCESS..=REVOKE_ACCESS).contains(&e.mode) || e.inherit & !INHERIT_MASK != 0) {
        return Err(Error::InvalidParameter);
    }
    if let Some(acl) = old {
        if acl.size() < ACL_HEADER {
            return Err(Error::InvalidAcl);
        }
        let _checked = acl.aces()?.count();
        if entries.is_empty() {
            let mut out = Out { put, at: 0 };
            for i in 0..acl.size() {
                out.bytes(&[(acl.at)(i)]);
            }
            return Ok(out.at);
        }
    }
    let mut out = Out { put, at: 0 };
    dacl(old, entries, &mut out)?;
    Ok(out.at)
}

/// A generic mapping: what `GENERIC_READ`, `GENERIC_WRITE`,
/// `GENERIC_EXECUTE` and `GENERIC_ALL` stand for on one object type.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Mapping {
    pub read: u32,
    pub write: u32,
    pub execute: u32,
    pub all: u32,
}

/// Files and directories (`FILE_GENERIC_READ`, `FILE_GENERIC_WRITE`,
/// `FILE_GENERIC_EXECUTE`, `FILE_ALL_ACCESS`, `winnt.h`).
pub const FILE_MAPPING: Mapping =
    Mapping { read: 0x0012_0089, write: 0x0012_0116, execute: 0x0012_00A0, all: 0x001F_01FF };
/// Registry keys (`KEY_READ`, `KEY_WRITE`, `KEY_EXECUTE`,
/// `KEY_ALL_ACCESS`, `winnt.h`).
pub const KEY_MAPPING: Mapping =
    Mapping { read: 0x0002_0019, write: 0x0002_0006, execute: 0x0002_0019, all: 0x000F_003F };

const GENERIC_READ: u32 = 0x8000_0000;
const GENERIC_WRITE: u32 = 0x4000_0000;
const GENERIC_EXECUTE: u32 = 0x2000_0000;
const GENERIC_ALL: u32 = 0x1000_0000;
const GENERIC: u32 = GENERIC_READ | GENERIC_WRITE | GENERIC_EXECUTE | GENERIC_ALL;

/// `mask` with its generic rights replaced by the specific ones `m`
/// gives them (`MapGenericMask`).
pub const fn map_generic(mask: u32, m: &Mapping) -> u32 {
    let mut out = mask & !GENERIC;
    if mask & GENERIC_READ != 0 {
        out |= m.read;
    }
    if mask & GENERIC_WRITE != 0 {
        out |= m.write;
    }
    if mask & GENERIC_EXECUTE != 0 {
        out |= m.execute;
    }
    if mask & GENERIC_ALL != 0 {
        out |= m.all;
    }
    out
}

/// ACE flags (`winnt.h`).
pub const OBJECT_INHERIT: u8 = 0x01;
pub const CONTAINER_INHERIT: u8 = 0x02;
pub const NO_PROPAGATE_INHERIT: u8 = 0x04;
pub const INHERIT_ONLY: u8 = 0x08;
pub const INHERITED_ACE: u8 = INHERITED;
/// `SE_DACL_AUTO_INHERITED`, `SE_DACL_PROTECTED`.
pub const SE_DACL_AUTO_INHERITED: u16 = 0x0400;
pub const SE_DACL_PROTECTED: u16 = 0x1000;

/// `CREATOR OWNER` (S-1-3-0) and `CREATOR GROUP` (S-1-3-1).
const CREATOR: [u8; 8] = [1, 1, 0, 0, 0, 0, 0, 3];

/// What a new or re-inheriting object gets of its parent (D844).
#[derive(Clone, Copy, Debug)]
pub struct Child<'a> {
    /// A container (a directory, a key) or not (a file).
    pub container: bool,
    /// The object type's generic mapping.
    pub mapping: &'a Mapping,
    /// The SIDs `CREATOR OWNER` and `CREATOR GROUP` stand for.
    pub owner: Option<&'a Sid>,
    pub group: Option<&'a Sid>,
}

/// Whom a creator SID stands for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Creator {
    Owner,
    Group,
}

/// Is `sid` `CREATOR OWNER` or `CREATOR GROUP`?
pub fn creator(sid: &[u8]) -> Option<Creator> {
    match sid.strip_prefix(&CREATOR)? {
        [0, 0, 0, 0] => Some(Creator::Owner),
        [1, 0, 0, 0] => Some(Creator::Group),
        _ => None,
    }
}

/// What a parent's entry with ACE flags `f` is on a child of the kind
/// `container` says: is it effective there, and which inheritance flags it
/// keeps for the child's own children. `None`: it does not reach the child.
pub const fn passes_down(f: u8, container: bool) -> Option<(bool, u8)> {
    let (oi, ci, np) = (f & OBJECT_INHERIT != 0, f & CONTAINER_INHERIT != 0, f & NO_PROPAGATE_INHERIT != 0);
    match (container, ci, oi) {
        (true, true, _) => Some((true, if np { 0 } else { f & (OBJECT_INHERIT | CONTAINER_INHERIT) })),
        (true, false, true) if !np => Some((false, OBJECT_INHERIT)),
        (false, _, true) => Some((true, 0)),
        _ => None,
    }
}

/// The ACL an object gets (D844): `own`'s explicit entries (those without
/// `INHERITED_ACE`, in their order), then what `parent`'s allow and deny
/// entries pass down to `child`, each flagged `INHERITED_ACE`, in the
/// parent's order. Learn's "ACE inheritance rules":
/// - a container child takes `CONTAINER_INHERIT` entries as effective
///   ones, keeping `OBJECT_INHERIT | CONTAINER_INHERIT` unless
///   `NO_PROPAGATE_INHERIT`; an `OBJECT_INHERIT`-only entry comes as
///   inherit-only, for the container's own children (none with
///   `NO_PROPAGATE_INHERIT`);
/// - a non-container child takes `OBJECT_INHERIT` entries as effective
///   ones, with no inheritance flags.
///
/// An effective entry has its generic rights mapped and `CREATOR OWNER` or
/// `CREATOR GROUP` replaced by the SID it stands for; one that also passes
/// further down is split, the inherit-only copy keeping the rights and the
/// SID as they were (inferred from `CreatePrivateObjectSecurity`'s
/// remarks, not observed). Other entry types are not inherited
/// (`limit acl-inherit-types`). Written through `put` from offset 0;
/// returns the size.
pub fn inherit(
    own: Option<Acl>,
    parent: Option<Acl>,
    child: &Child,
    put: &mut dyn FnMut(usize, &[u8]),
) -> Result<usize, Error> {
    fn bump(count: &mut u16) -> Result<(), Error> {
        *count = count.checked_add(1).ok_or(Error::InvalidAcl)?;
        Ok(())
    }
    let mut out = Out { put, at: ACL_HEADER };
    let mut count: u16 = 0;
    let mut revision = ACL_REVISION;
    if let Some(acl) = own {
        revision = revision.max(acl.revision());
        for a in acl.aces()?.filter(|a| a.flags & INHERITED == 0) {
            out.copy(&acl, a);
            bump(&mut count)?;
        }
    }
    if let Some(acl) = parent {
        for a in acl.aces()?.filter(|a| a.ty == ACCESS_ALLOWED || a.ty == ACCESS_DENIED) {
            let mut sid: Sid = ([0; sid::length(sid::MAX_SUB_AUTHORITIES)], 0);
            let len = sid::length((acl.at)(a.start + 9).min(sid::MAX_SUB_AUTHORITIES));
            if 8 + len > a.size {
                return Err(Error::InvalidAcl);
            }
            for (i, b) in sid.0[..len].iter_mut().enumerate() {
                *b = (acl.at)(a.start + 8 + i);
            }
            sid.1 = len;
            let mask = acl.mask(a);
            let Some((effective, onward)) = passes_down(a.flags, child.container) else { continue };
            let stands_for = match creator(&sid.0[..sid.1]) {
                Some(Creator::Owner) => child.owner,
                Some(Creator::Group) => child.group,
                None => None,
            };
            let special = mask & GENERIC != 0 || stands_for.is_some();
            if effective {
                if special || onward == 0 {
                    let s = stands_for.copied().unwrap_or(sid);
                    out.ace(a.ty, INHERITED, map_generic(mask, child.mapping), &s)?;
                    bump(&mut count)?;
                    if onward != 0 {
                        out.ace(a.ty, onward | INHERIT_ONLY | INHERITED, mask, &sid)?;
                        bump(&mut count)?;
                    }
                } else {
                    out.ace(a.ty, onward | INHERITED, mask, &sid)?;
                    bump(&mut count)?;
                }
            } else {
                out.ace(a.ty, onward | INHERIT_ONLY | INHERITED, mask, &sid)?;
                bump(&mut count)?;
            }
        }
    }
    let size = u16::try_from(out.at).map_err(|_| Error::InvalidAcl)?;
    let end = out.at;
    out.at = 0;
    out.bytes(&[revision, 0]);
    out.bytes(&size.to_le_bytes());
    out.bytes(&count.to_le_bytes());
    out.bytes(&[0, 0]);
    Ok(end)
}

#[cfg(test)]
mod tests {
    use super::*;

    extern crate std;
    use std::vec::Vec;

    fn sd_of(s: &str) -> Vec<u8> {
        let w: Vec<u16> = s.encode_utf16().collect();
        let at = |i: usize| w[i];
        let n = crate::sddl::convert(&at, w.len(), &mut |_, _| {}).unwrap();
        let mut buf = std::vec![0u8; n];
        crate::sddl::convert(&at, w.len(), &mut |o, b| buf[o..o + b.len()].copy_from_slice(b)).unwrap();
        buf
    }

    fn u16_at(b: &[u8], o: usize) -> u16 {
        u16::from_le_bytes([b[o], b[o + 1]])
    }
    fn u32_at(b: &[u8], o: usize) -> u32 {
        u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
    }

    fn sid(auth: u8, subs: &[u32]) -> Sid {
        sid::encode([0, 0, 0, 0, 0, auth], subs)
    }

    fn read_sid(b: &[u8], o: usize) -> Sid {
        let n = sid::length(b[o + 1]);
        let mut s = [0u8; 68];
        s[..n].copy_from_slice(&b[o..o + n]);
        (s, n)
    }

    /// The old descriptor's parts, as advapi32 reads a self-relative one.
    fn merge(old: Option<&[u8]>, entries: &[Entry], owner: Option<&Sid>) -> Vec<u8> {
        let empty: &[u8] = &[];
        let b = old.unwrap_or(empty);
        let off = |o: usize| if old.is_some() { u32_at(b, o) as usize } else { 0 };
        let (ow, gr, sa, da) = (off(4), off(8), off(12), off(16));
        let at_s = |i: usize| b[sa + i];
        let at_d = |i: usize| b[da + i];
        let old_sd = old.map(|_| Old {
            control: u16_at(b, 2),
            owner: (ow != 0).then(|| read_sid(b, ow)),
            group: (gr != 0).then(|| read_sid(b, gr)),
            sacl: (sa != 0).then_some(Acl { at: &at_s }),
            dacl: (da != 0).then_some(Acl { at: &at_d }),
        });
        let n = build(old_sd.as_ref(), owner, None, entries, &mut |_, _| {}).unwrap();
        let mut buf = std::vec![0u8; n];
        let m =
            build(old_sd.as_ref(), owner, None, entries, &mut |o, x| buf[o..o + x.len()].copy_from_slice(x)).unwrap();
        assert_eq!(n, m);
        buf
    }

    /// Each DACL entry as (type, flags, mask, sid bytes).
    fn dacl_of(b: &[u8]) -> Vec<(u8, u8, u32, Vec<u8>)> {
        let d = u32_at(b, 16) as usize;
        let mut at = d + 8;
        (0..u16_at(b, d + 4))
            .map(|_| {
                let size = u16_at(b, at + 2) as usize;
                let e = (b[at], b[at + 1], u32_at(b, at + 4), b[at + 8..at + size].to_vec());
                at += size;
                e
            })
            .collect()
    }

    const USER: [u32; 5] = [21, 1, 2, 3, 1001];
    const GA: u32 = 0x1000_0000;

    #[test]
    fn the_crash_clients_call_adds_the_user_before_the_old_entries() {
        let old = sd_of("D:(A;;GA;;;SY)(A;;GWGR;;;S-1-15-2-1)S:(ML;;;;;S-1-16-0)");
        let user = sid(5, &USER);
        let b =
            merge(Some(&old), &[Entry { mode: GRANT_ACCESS, mask: GA, inherit: 0, objects: None, sid: user }], None);
        assert_eq!(u16_at(&b, 2), SE_SELF_RELATIVE | SE_DACL_PRESENT | SE_SACL_PRESENT);
        assert_eq!(u32_at(&b, 12), HEADER as u32, "the SACL first, copied");
        assert_eq!(&b[HEADER..HEADER + 28], &old[HEADER..HEADER + 28]);
        let d = dacl_of(&b);
        assert_eq!(d.len(), 3);
        assert_eq!((d[0].0, d[0].2, &d[0].3[..]), (0, GA, &user.0[..user.1]));
        assert_eq!((d[1].2, d[2].2), (GA, 0xC000_0000));
    }

    #[test]
    fn grant_merges_set_replaces_deny_leads_revoke_removes() {
        let bu = sid(5, &[32, 545]);
        let old = sd_of("D:(A;;GR;;;BU)(D;;GX;;;BU)(A;ID;GA;;;SY)");
        let d = dacl_of(&merge(
            Some(&old),
            &[Entry { mode: GRANT_ACCESS, mask: 0x4000_0000, inherit: 0, objects: None, sid: bu }],
            None,
        ));
        assert_eq!(
            d.iter().map(|e| (e.0, e.1, e.2)).collect::<Vec<_>>(),
            [(1, 0, 0x2000_0000), (0, 0, 0xC000_0000), (0, 0x10, GA)]
        );
        let d = dacl_of(&merge(
            Some(&old),
            &[Entry { mode: SET_ACCESS, mask: 0x4000_0000, inherit: 0, objects: None, sid: bu }],
            None,
        ));
        assert_eq!(d.iter().map(|e| (e.0, e.2)).collect::<Vec<_>>(), [(0, 0x4000_0000), (0, GA)]);
        let d = dacl_of(&merge(
            Some(&old),
            &[Entry { mode: DENY_ACCESS, mask: 0x4000_0000, inherit: 0, objects: None, sid: bu }],
            None,
        ));
        assert_eq!(d.iter().map(|e| (e.0, e.2)).collect::<Vec<_>>(), [(1, 0x6000_0000), (0, 0x8000_0000), (0, GA)]);
        let d = dacl_of(&merge(
            Some(&old),
            &[Entry { mode: REVOKE_ACCESS, mask: 0, inherit: 0, objects: None, sid: bu }],
            None,
        ));
        assert_eq!(d.iter().map(|e| (e.0, e.2)).collect::<Vec<_>>(), [(1, 0x2000_0000), (0, GA)]);
    }

    #[test]
    fn no_old_descriptor_owner_and_refusals() {
        let user = sid(5, &USER);
        let e = Entry { mode: GRANT_ACCESS, mask: GA, inherit: 3, objects: None, sid: user };
        let b = merge(None, &[e], Some(&user));
        // Windows' control (native run 48656215886, build.no-old, D802).
        assert_eq!(u16_at(&b, 2), 0x8014);
        assert_eq!(u32_at(&b, 12), 0, "a NULL SACL");
        assert_eq!(dacl_of(&b)[0].1, 3);
        let owner = u32_at(&b, 4) as usize;
        assert_eq!(&b[owner..owner + user.1], &user.0[..user.1]);
        let kept = merge(Some(&sd_of("O:BAG:SYD:P(A;;GA;;;SY)")), &[], None);
        assert_eq!(u16_at(&kept, 2), 0x8014, "protected not kept (build.protected-old)");
        assert_ne!(u32_at(&kept, 4), 0, "owner kept");
        assert_eq!(merge(None, &[], None).len(), HEADER, "nothing at all");
        let bad = Entry { mode: 9, ..e };
        assert_eq!(build(None, None, None, &[bad], &mut |_, _| {}), Err(Error::InvalidParameter));
    }

    /// An ACL's bytes through [`set_entries`].
    fn set(old: Option<&[u8]>, entries: &[Entry]) -> Result<Vec<u8>, Error> {
        let at = |i: usize| old.map_or(0, |b| b[i]);
        let acl = old.map(|_| Acl { at: &at });
        let n = set_entries(acl, entries, &mut |_, _| {})?;
        let mut buf = std::vec![0u8; n];
        set_entries(acl, entries, &mut |o, x| buf[o..o + x.len()].copy_from_slice(x))?;
        Ok(buf)
    }

    /// An ACL's entries as (type, flags, mask, sid bytes).
    fn aces_of(acl: &[u8]) -> Vec<(u8, u8, u32, Vec<u8>)> {
        let mut at = 8;
        (0..u16_at(acl, 4))
            .map(|_| {
                let size = u16_at(acl, at + 2) as usize;
                let e = (acl[at], acl[at + 1], u32_at(acl, at + 4), acl[at + 8..at + size].to_vec());
                at += size;
                e
            })
            .collect()
    }

    /// The DACL of an SDDL descriptor.
    fn dacl_bytes(s: &str) -> Vec<u8> {
        let b = sd_of(s);
        let d = u32_at(&b, 16) as usize;
        b[d..d + u16_at(&b, d + 2) as usize].to_vec()
    }

    #[test]
    fn set_entries_builds_an_acl_alone() {
        let everyone = sid(1, &[0]);
        let e = Entry { mode: GRANT_ACCESS, mask: GA, inherit: 3, objects: None, sid: everyone };
        let acl = set(None, &[e]).unwrap();
        // ACL_REVISION, the size, one entry, then the entry.
        assert_eq!((acl[0], u16_at(&acl, 2) as usize, u16_at(&acl, 4)), (2, acl.len(), 1));
        assert_eq!(aces_of(&acl), [(0, 3, GA, everyone.0[..12].to_vec())]);
        // Merged into an old ACL: the grant first among the explicit allow
        // entries, the inherited one last; a deny entry leads.
        let old = dacl_bytes("D:(A;ID;FA;;;SY)(A;;FR;;;BU)(D;;FW;;;BG)");
        let acl = set(Some(&old), &[e]).unwrap();
        let types: Vec<(u8, u8)> = aces_of(&acl).iter().map(|a| (a.0, a.1)).collect();
        assert_eq!(types, [(1, 0), (0, 3), (0, 0), (0, 0x10)]);
        // No entries: a copy of the old one.
        assert_eq!(aces_of(&set(Some(&old), &[]).unwrap()), aces_of(&old));
        assert_eq!(set(None, &[Entry { mode: 5, ..e }]), Err(Error::InvalidParameter), "an audit mode");
        let mut short = old.clone();
        short[2] = 9;
        assert_eq!(set(Some(&short), &[e]), Err(Error::InvalidAcl));
    }

    #[test]
    fn an_object_entry_merges_with_its_own_object_types() {
        let who = sid(1, &[0]);
        let plain = Entry { mode: GRANT_ACCESS, mask: 1, inherit: 0, objects: None, sid: who };
        let of = |mode, mask, objects| Entry { mode, mask, objects: Some(objects), ..plain };
        let (a, b, none) = ([0xAA; 16], [0xBB; 16], [0; 16]);
        let one = (OBJECT_TYPE_PRESENT, a, none);
        let both = (OBJECT_TYPE_PRESENT | INHERITED_OBJECT_TYPE_PRESENT, a, b);
        let acl = set(None, &[of(GRANT_ACCESS, 0x10, one), plain, of(DENY_ACCESS, 0x20, both)]).unwrap();
        assert_eq!((acl[0], crate::acl::valid(&acl)), (4, true), "ACL_REVISION_DS");
        // The entries come back as they were given, the deny entry first.
        let described = |acl: &[u8]| -> Vec<_> {
            let all = crate::aclinfo::explicit(acl).unwrap();
            all.map(|e| (e.mode, e.mask, e.objects, e.sid == &who.0[..who.1])).collect()
        };
        let want = [
            (DENY_ACCESS, 0x20, Some(both), true),
            (GRANT_ACCESS, 0x10, Some(one), true),
            (GRANT_ACCESS, 1, None, true),
        ];
        assert_eq!(described(&acl), want);
        // Only the entry for the same types is merged, replaced or removed.
        let acl2 = set(Some(&acl), &[of(GRANT_ACCESS, 0x40, one)]).unwrap();
        assert_eq!(described(&acl2).iter().map(|e| e.1).collect::<Vec<_>>(), [0x20, 0x50, 1]);
        let acl2 = set(Some(&acl), &[of(REVOKE_ACCESS, 0, one), of(SET_ACCESS, 0x80, both)]).unwrap();
        assert_eq!(described(&acl2).iter().map(|e| e.1).collect::<Vec<_>>(), [0x80, 1]);
        // A plain entry leaves the object entries, and their order, alone.
        let acl2 = set(Some(&acl), &[Entry { mode: SET_ACCESS, mask: 2, ..plain }]).unwrap();
        assert_eq!(described(&acl2).iter().map(|e| e.1).collect::<Vec<_>>(), [0x20, 2, 0x10]);
    }

    /// The ACL [`inherit`] gives.
    fn inherited(own: Option<&[u8]>, parent: &[u8], container: bool, owner: Option<&Sid>) -> Vec<u8> {
        let at_o = |i: usize| own.map_or(0, |b| b[i]);
        let at_p = |i: usize| parent[i];
        let child = Child { container, mapping: &FILE_MAPPING, owner, group: None };
        let own = own.map(|_| Acl { at: &at_o });
        let p = Some(Acl { at: &at_p });
        let n = inherit(own, p, &child, &mut |_, _| {}).unwrap();
        let mut buf = std::vec![0u8; n];
        let m = inherit(own, p, &child, &mut |o, x| buf[o..o + x.len()].copy_from_slice(x)).unwrap();
        assert_eq!((n, u16_at(&buf, 2) as usize), (m, n));
        buf
    }

    #[test]
    fn inheritance_follows_learns_rules() {
        // OICI, CI, OI, OI|NP, CI|NP, IO|OICI, and an explicit-only entry.
        let parent = dacl_bytes(
            "D:(A;OICI;FA;;;SY)(A;CI;FR;;;BU)(A;OI;FW;;;BG)(A;OINP;FX;;;WD)(A;CINP;FR;;;AU)(A;OICIIO;FA;;;BA)(A;;FA;;;LS)",
        );
        let flags = |acl: &[u8]| aces_of(acl).iter().map(|a| a.1).collect::<Vec<_>>();
        let dir = inherited(None, &parent, true, None);
        assert_eq!(flags(&dir), [0x13, 0x12, 0x19, 0x10, 0x13]);
        let file = inherited(None, &parent, false, None);
        assert_eq!(flags(&file), [0x10, 0x10, 0x10, 0x10]);
        assert!(aces_of(&file).iter().all(|a| a.2 & 0xF000_0000 == 0));
        // A generic entry splits for a container: the effective one mapped,
        // the inherit-only one as it was; CREATOR OWNER becomes the owner.
        let user = sid(5, &USER);
        let parent = dacl_bytes("D:(A;OICI;GA;;;WD)(A;OICIIO;GA;;;CO)");
        let dir = aces_of(&inherited(None, &parent, true, Some(&user)));
        assert_eq!(
            dir.iter().map(|a| (a.1, a.2)).collect::<Vec<_>>(),
            [(0x10, 0x1F_01FF), (0x1B, GA), (0x10, 0x1F_01FF), (0x1B, GA)]
        );
        assert_eq!(dir[2].3, user.0[..user.1].to_vec());
        assert_eq!(dir[3].3, sid(3, &[0]).0[..12].to_vec());
        // The object's own explicit entries come first, its inherited ones
        // are replaced by the parent's.
        let own = dacl_bytes("D:(D;;FW;;;BU)(A;ID;FR;;;BG)");
        let file = aces_of(&inherited(Some(&own), &parent, false, Some(&user)));
        assert_eq!(
            file.iter().map(|a| (a.0, a.1, a.2)).collect::<Vec<_>>(),
            [(1, 0, 0x12_0116), (0, 0x10, 0x1F_01FF), (0, 0x10, 0x1F_01FF)]
        );
        assert_eq!(map_generic(0xA000_0001, &KEY_MAPPING), 0x2_0019 | 1);
    }
}
