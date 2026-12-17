//! ACLs as icacls edits them (D951): a fixed-size list of entries read from
//! and written back to the binary `ACL` layout, and the edits of `/grant`,
//! `/deny`, `/remove`, `/inheritance` and `/verify` as native run
//! 50122810967 showed them.

use nt_types::abi::{AccessAllowedAce, AceHeader, Acl as AclHeader, Plain};

use crate::perm::{ID, SYNCHRONIZE};

/// The most entries an ACL may hold here (`limit icacls-acl-size`).
pub const MAX_ACES: usize = 128;
/// The largest entry kept: an object ACE with both GUIDs and a SID of 15
/// sub-authorities.
pub const MAX_ACE: usize = 8 + 4 + 32 + 68;

pub const ALLOWED: u8 = 0;
pub const DENIED: u8 = 1;
pub const LABEL: u8 = 0x11;

/// A SID's bytes.
pub type Sid = ([u8; 68], usize);

/// One entry, as its bytes.
#[derive(Clone, Copy, Debug)]
pub struct Ace {
    bytes: [u8; MAX_ACE],
    len: usize,
}

impl Ace {
    /// An entry of type `ty` with `flags`, `mask` and SID `sid`.
    pub fn new(ty: u8, flags: u8, mask: u32, sid: &[u8]) -> Ace {
        let mut a = Ace { bytes: [0; MAX_ACE], len: AccessAllowedAce::SIZE + sid.len() };
        let header = AceHeader { ace_type: ty, ace_flags: flags, ace_size: a.len as u16 };
        AccessAllowedAce { header, mask }.write_to(&mut a.bytes);
        a.bytes[AccessAllowedAce::SIZE..a.len].copy_from_slice(sid);
        a
    }

    /// The `ACE_HEADER` and the mask after it.
    fn head(&self) -> AccessAllowedAce {
        AccessAllowedAce::read_from(&self.bytes).unwrap_or_default()
    }

    pub fn ty(&self) -> u8 {
        self.head().header.ace_type
    }

    pub fn flags(&self) -> u8 {
        self.head().header.ace_flags
    }

    pub fn set_flags(&mut self, f: u8) {
        let mut h = self.head();
        h.header.ace_flags = f;
        h.write_to(&mut self.bytes);
    }

    pub fn mask(&self) -> u32 {
        self.head().mask
    }

    pub fn set_mask(&mut self, m: u32) {
        let mut h = self.head();
        h.mask = m;
        h.write_to(&mut self.bytes);
    }

    /// The SID at offset 8, where icacls reads it for every type (run
    /// 50122810967 showed an object ACE's flags word read as a SID).
    pub fn sid(&self) -> &[u8] {
        let s = &self.bytes[AccessAllowedAce::SIZE..self.len];
        let n = s.get(1).map_or(0, |&c| 8 + 4 * usize::from(c));
        &s[..n.min(s.len())]
    }

    pub fn inherited(&self) -> bool {
        self.flags() & ID != 0
    }

    /// An explicit entry of type `ty` for `sid`.
    fn is(&self, ty: u8, sid: &[u8]) -> bool {
        self.ty() == ty && !self.inherited() && self.sid() == sid
    }

    pub fn bytes(&self) -> &[u8] {
        &self.bytes[..self.len]
    }
}

/// An ACL: present or NULL, and its entries.
#[derive(Clone, Debug)]
pub struct Acl {
    pub null: bool,
    aces: [Option<Ace>; MAX_ACES],
    count: usize,
}

/// More entries than [`MAX_ACES`], or a malformed ACL.
#[derive(Debug, PartialEq, Eq)]
pub struct TooLarge;

impl Default for Acl {
    fn default() -> Self {
        Acl { null: false, aces: [None; MAX_ACES], count: 0 }
    }
}

impl Acl {
    /// The NULL ACL.
    pub fn null() -> Acl {
        Acl { null: true, ..Acl::default() }
    }

    /// The ACL at the start of `b`.
    pub fn decode(b: &[u8]) -> Result<Acl, TooLarge> {
        let mut acl = Acl::default();
        let header = AclHeader::read_from(b).ok_or(TooLarge)?;
        let size = usize::from(header.acl_size).min(b.len());
        let mut at = AclHeader::SIZE;
        for _ in 0..header.ace_count {
            let head = AceHeader::read_from(b.get(at..).ok_or(TooLarge)?).ok_or(TooLarge)?;
            let n = usize::from(head.ace_size);
            let raw = b.get(at..at + n).filter(|_| n >= AccessAllowedAce::SIZE && at + n <= size).ok_or(TooLarge)?;
            let mut a = Ace { bytes: [0; MAX_ACE], len: n.min(MAX_ACE) };
            a.bytes[..a.len].copy_from_slice(&raw[..a.len]);
            acl.push(a)?;
            at += n;
        }
        Ok(acl)
    }

    /// The ACL's bytes through `out`, returning their count.
    pub fn encode(&self, out: &mut [u8]) -> usize {
        let size = AclHeader::SIZE + self.iter().map(|a| a.len).sum::<usize>();
        if out.len() < size {
            return size;
        }
        let header =
            AclHeader { acl_revision: 2, sbz1: 0, acl_size: size as u16, ace_count: self.count as u16, sbz2: 0 };
        header.write_to(out);
        let mut at = AclHeader::SIZE;
        for a in self.iter() {
            out[at..at + a.len].copy_from_slice(a.bytes());
            at += a.len;
        }
        size
    }

    pub fn len(&self) -> usize {
        self.count
    }

    pub fn is_empty(&self) -> bool {
        self.count == 0
    }

    pub fn iter(&self) -> impl Iterator<Item = &Ace> {
        self.aces[..self.count].iter().flatten()
    }

    pub fn get(&self, i: usize) -> Option<&Ace> {
        self.aces[..self.count].get(i).and_then(Option::as_ref)
    }

    pub fn push(&mut self, a: Ace) -> Result<(), TooLarge> {
        self.insert(self.count, a)
    }

    pub fn insert(&mut self, at: usize, a: Ace) -> Result<(), TooLarge> {
        if self.count == MAX_ACES {
            return Err(TooLarge);
        }
        self.aces.copy_within(at..self.count, at + 1);
        self.aces[at] = Some(a);
        self.count += 1;
        self.null = false;
        Ok(())
    }

    pub fn remove(&mut self, at: usize) {
        self.aces.copy_within(at + 1..self.count, at);
        self.count -= 1;
        self.aces[self.count] = None;
    }

    /// Keep the entries `keep` accepts.
    pub fn retain(&mut self, keep: &mut dyn FnMut(&Ace) -> bool) {
        let mut i = 0;
        while i < self.count {
            if self.aces[i].as_ref().is_some_and(&mut *keep) {
                i += 1;
            } else {
                self.remove(i);
            }
        }
    }

    fn update(&mut self, i: usize, f: impl FnOnce(&mut Ace)) {
        if let Some(a) = self.aces[i].as_mut() {
            f(a);
        }
    }

    /// Clear `bits` (but `SYNCHRONIZE`) from the explicit entries of type
    /// `ty` for `sid`; an entry left with `SYNCHRONIZE` alone, or nothing,
    /// is removed (run 50122810967, `deny-*` and `grant` after a deny).
    fn take_from(&mut self, ty: u8, sid: &[u8], bits: u32) {
        let clear = bits & !SYNCHRONIZE;
        for i in 0..self.count {
            if self.get(i).is_some_and(|a| a.is(ty, sid)) {
                self.update(i, |a| a.set_mask(a.mask() & !clear));
            }
        }
        self.retain(&mut |a| !(a.is(ty, sid) && a.mask() & !SYNCHRONIZE == 0));
    }

    /// Where a new explicit allow goes: after the leading explicit denies.
    fn allow_at(&self) -> usize {
        self.iter().take_while(|a| a.ty() == DENIED && !a.inherited()).count()
    }

    /// `/grant sid:perm`: the bits leave the SID's explicit denies; an
    /// explicit allow of the SID with the same flags takes them, else a new
    /// one goes after the explicit denies.
    pub fn grant(&mut self, sid: &[u8], flags: u8, mask: u32) -> Result<(), TooLarge> {
        self.take_from(DENIED, sid, mask);
        if let Some(i) =
            (0..self.count).find(|&i| self.get(i).is_some_and(|a| a.is(ALLOWED, sid) && a.flags() == flags))
        {
            self.update(i, |a| a.set_mask(a.mask() | mask));
            return Ok(());
        }
        self.insert(self.allow_at(), Ace::new(ALLOWED, flags, mask, sid))
    }

    /// `/grant:r sid:perm`: the SID's first explicit allow becomes this
    /// one, in its place; its other explicit allows go (inferred).
    pub fn grant_replace(&mut self, sid: &[u8], flags: u8, mask: u32) -> Result<(), TooLarge> {
        self.take_from(DENIED, sid, mask);
        let Some(first) = (0..self.count).find(|&i| self.get(i).is_some_and(|a| a.is(ALLOWED, sid))) else {
            return self.insert(self.allow_at(), Ace::new(ALLOWED, flags, mask, sid));
        };
        let new = Ace::new(ALLOWED, flags, mask, sid);
        self.aces[first] = Some(new);
        let mut i = 0;
        self.retain(&mut |a| {
            let keep = i <= first || !a.is(ALLOWED, sid);
            i += 1;
            keep
        });
        Ok(())
    }

    /// `/deny sid:perm`: the bits leave the SID's explicit allows (inferred)
    /// and a new deny goes first, never merged (run 50122810967, `deny-2`).
    pub fn deny(&mut self, sid: &[u8], flags: u8, mask: u32) -> Result<(), TooLarge> {
        self.take_from(ALLOWED, sid, mask);
        self.insert(0, Ace::new(DENIED, flags, mask, sid))
    }

    /// `/remove[:g|:d] sid`: the SID's explicit allows, denies or both go.
    pub fn remove_sid(&mut self, sid: &[u8], allows: bool, denies: bool) {
        self.retain(&mut |a| !((allows && a.is(ALLOWED, sid)) || (denies && a.is(DENIED, sid))));
    }

    /// The explicit entries in canonical order: explicit denies before
    /// explicit allows, all of them before the inherited ones.
    pub fn canonical(&self) -> bool {
        let mut seen_allow = false;
        let mut seen_inherited = false;
        for a in self.iter() {
            if a.inherited() {
                seen_inherited = true;
                continue;
            }
            if seen_inherited {
                return false;
            }
            match a.ty() {
                DENIED if seen_allow => return false,
                ALLOWED => seen_allow = true,
                _ => {}
            }
        }
        true
    }
}
