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
//! - the parts after the header in the order SACL, DACL, owner, group, as
//!   [`crate::sddl`] lays them out.

use nt_types::abi::{AceHeader, Acl as AclHeader, Plain};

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
    pub sid: Sid,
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

    /// Whether `a` is an allow or deny entry for `sid`.
    fn is_for(&self, a: Ace, sid: &Sid) -> bool {
        if a.ty != ACCESS_ALLOWED && a.ty != ACCESS_DENIED {
            return false;
        }
        let at = a.start + 8;
        let len = sid::length((self.at)(at + 1).min(sid::MAX_SUB_AUTHORITIES));
        len == sid.1 && 8 + len <= a.size && (0..len).all(|i| (self.at)(at + i) == sid.0[i])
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
        acl.is_for(a, &e.sid)
            && match e.mode {
                SET_ACCESS => true,
                REVOKE_ACCESS => a.ty == ACCESS_ALLOWED,
                GRANT_ACCESS => a.ty == ACCESS_ALLOWED && a.flags & INHERIT_MASK == e.inherit,
                DENY_ACCESS => a.ty == ACCESS_DENIED && a.flags & INHERIT_MASK == e.inherit,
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
    let merged = |e: &Entry, ty: u8| -> Result<u32, Error> {
        let Some(acl) = old else { return Ok(e.mask) };
        Ok(acl
            .aces()?
            .filter(|&a| a.ty == ty && a.flags & INHERITED == 0 && a.flags & INHERIT_MASK == e.inherit)
            .filter(|&a| acl.is_for(a, &e.sid))
            .fold(e.mask, |m, a| m | acl.mask(a)))
    };
    for e in entries.iter().filter(|e| e.mode == DENY_ACCESS) {
        let mask = merged(e, ACCESS_DENIED)?;
        out.ace(ACCESS_DENIED, e.inherit, mask, &e.sid)?;
        bump()?;
    }
    if let Some(acl) = old {
        for a in acl.aces()?.filter(|a| a.ty == ACCESS_DENIED && a.flags & INHERITED == 0) {
            if !taken(&acl, a, entries) {
                out.copy(&acl, a);
                bump()?;
            }
        }
    }
    for e in entries.iter().filter(|e| e.mode == GRANT_ACCESS || e.mode == SET_ACCESS) {
        let mask = if e.mode == GRANT_ACCESS { merged(e, ACCESS_ALLOWED)? } else { e.mask };
        out.ace(ACCESS_ALLOWED, e.inherit, mask, &e.sid)?;
        bump()?;
    }
    if let Some(acl) = old {
        for a in acl.aces()?.filter(|a| a.ty != ACCESS_DENIED && a.flags & INHERITED == 0) {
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
    let revision = old.map_or(ACL_REVISION, |a| a.revision().max(ACL_REVISION));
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
        let b = merge(Some(&old), &[Entry { mode: GRANT_ACCESS, mask: GA, inherit: 0, sid: user }], None);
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
        let d =
            dacl_of(&merge(Some(&old), &[Entry { mode: GRANT_ACCESS, mask: 0x4000_0000, inherit: 0, sid: bu }], None));
        assert_eq!(
            d.iter().map(|e| (e.0, e.1, e.2)).collect::<Vec<_>>(),
            [(1, 0, 0x2000_0000), (0, 0, 0xC000_0000), (0, 0x10, GA)]
        );
        let d =
            dacl_of(&merge(Some(&old), &[Entry { mode: SET_ACCESS, mask: 0x4000_0000, inherit: 0, sid: bu }], None));
        assert_eq!(d.iter().map(|e| (e.0, e.2)).collect::<Vec<_>>(), [(0, 0x4000_0000), (0, GA)]);
        let d =
            dacl_of(&merge(Some(&old), &[Entry { mode: DENY_ACCESS, mask: 0x4000_0000, inherit: 0, sid: bu }], None));
        assert_eq!(d.iter().map(|e| (e.0, e.2)).collect::<Vec<_>>(), [(1, 0x6000_0000), (0, 0x8000_0000), (0, GA)]);
        let d = dacl_of(&merge(Some(&old), &[Entry { mode: REVOKE_ACCESS, mask: 0, inherit: 0, sid: bu }], None));
        assert_eq!(d.iter().map(|e| (e.0, e.2)).collect::<Vec<_>>(), [(1, 0x2000_0000), (0, GA)]);
    }

    #[test]
    fn no_old_descriptor_owner_and_refusals() {
        let user = sid(5, &USER);
        let e = Entry { mode: GRANT_ACCESS, mask: GA, inherit: 3, sid: user };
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
}
