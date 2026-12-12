//! Key security descriptors (D307): a key's own, or the one Windows would
//! give it, built as native run r3 of M9 Task 19 read them. The owner is
//! Administrators; the group is the user's primary group (a user hive) or
//! SYSTEM (the machine hive); the DACL is the nearest ancestor's inheritable
//! (`CI`) entries, flags kept, down from a hive root's own DACL.
//!
//! The descriptors are self-relative: a `SECURITY_DESCRIPTOR_RELATIVE`
//! head, then its parts; each ACL an `ACL` head, then its ACEs (the
//! `nt_types::abi` structs).

use std::mem::offset_of;

use nt_types::abi::{AccessAllowedAce, AceHeader, Acl, Plain, SecurityDescriptorRelative, Sid};

/// `SE_SELF_RELATIVE | SE_DACL_PRESENT`, as r3 read a new key's.
const CONTROL: u16 = 0x8004;
const CONTAINER_INHERIT: u8 = 0x02;
const OBJECT_INHERIT: u8 = 0x01;
const KEY_ALL: u32 = 0x000F_003F;
const KEY_READ: u32 = 0x0002_0019;

pub const OWNER: u32 = 1;
pub const GROUP: u32 = 2;
pub const DACL: u32 = 4;
pub const SACL: u32 = 8;

/// A SID's binary form, from `S-1-<authority>-<sub>...`.
pub fn sid(s: &str) -> Option<Vec<u8>> {
    let mut parts = s.strip_prefix("S-1-")?.split('-');
    let authority: u64 = parts.next()?.parse().ok()?;
    let subs: Vec<u32> = parts.map(|p| p.parse().ok()).collect::<Option<_>>()?;
    if subs.is_empty() || subs.len() > 15 || authority >= 1 << 48 {
        return None;
    }
    let mut b = vec![1, subs.len() as u8];
    b.extend_from_slice(&authority.to_be_bytes()[2..]);
    for x in subs {
        b.extend(x.to_le_bytes());
    }
    Some(b)
}

/// `value`'s bytes appended to `out`.
fn push<T: Plain>(out: &mut Vec<u8>, value: &T) {
    let at = out.len();
    out.resize(at + T::SIZE, 0);
    value.write_to(&mut out[at..]);
}

/// An ACL of access-allowed entries: (flags, mask, SID).
pub fn acl(entries: &[(u8, u32, Vec<u8>)]) -> Vec<u8> {
    let mut body = Vec::new();
    for (flags, mask, s) in entries {
        let size = (AccessAllowedAce::SIZE + s.len()) as u16;
        // ACCESS_ALLOWED_ACE_TYPE (0), then the SID.
        let header = AceHeader { ace_type: 0, ace_flags: *flags, ace_size: size };
        push(&mut body, &AccessAllowedAce { header, mask: *mask });
        body.extend(s);
    }
    let mut a = Vec::new();
    // ACL_REVISION (2).
    let size = (Acl::SIZE + body.len()) as u16;
    push(&mut a, &Acl { acl_revision: 2, sbz1: 0, acl_size: size, ace_count: entries.len() as u16, sbz2: 0 });
    a.extend(body);
    a
}

/// The entries of an ACL: (type, flags, mask, SID). Each is read as an
/// [`AccessAllowedAce`] and its SID, the layout of the allowed, denied and
/// audit types.
fn entries(acl: &[u8]) -> Vec<(u8, u8, u32, Vec<u8>)> {
    let mut out = Vec::new();
    let Some(head) = Acl::read_from(acl) else { return out };
    let mut at = Acl::SIZE;
    for _ in 0..head.ace_count {
        let Some(ace) = acl.get(at..).and_then(AccessAllowedAce::read_from) else { break };
        let size = usize::from(ace.header.ace_size);
        if size < AccessAllowedAce::SIZE || at + size > acl.len() {
            break;
        }
        let sid = acl[at + AccessAllowedAce::SIZE..at + size].to_vec();
        out.push((ace.header.ace_type, ace.header.ace_flags, ace.mask, sid));
        at += size;
    }
    out
}

/// A self-relative descriptor's parts: (control, owner, group, sacl, dacl).
pub type Parts = (u16, Option<Vec<u8>>, Option<Vec<u8>>, Option<Vec<u8>>, Option<Vec<u8>>);

/// The parts of a self-relative descriptor.
pub fn parts(sd: &[u8]) -> Option<Parts> {
    let head = SecurityDescriptorRelative::read_from(sd)?;
    if head.revision != 1 {
        return None;
    }
    // A SID: its 8-byte head, then `SubAuthorityCount` sub-authorities.
    const SID_HEAD: usize = offset_of!(Sid, sub_authority);
    let sid_at = |o: u32| -> Option<Vec<u8>> {
        let o = o as usize;
        if o == 0 || o + SID_HEAD > sd.len() {
            return None;
        }
        let n = SID_HEAD + u32::SIZE * usize::from(sd[o + offset_of!(Sid, sub_authority_count)]);
        sd.get(o..o + n).map(<[u8]>::to_vec)
    };
    // An ACL: `AclSize` bytes from its head.
    let acl_at = |o: u32| -> Option<Vec<u8>> {
        let o = o as usize;
        if o == 0 {
            return None;
        }
        let n = usize::from(Acl::read_from(sd.get(o..)?)?.acl_size);
        sd.get(o..o + n).map(<[u8]>::to_vec)
    };
    Some((head.control, sid_at(head.owner), sid_at(head.group), acl_at(head.sacl), acl_at(head.dacl)))
}

/// A self-relative descriptor from its parts.
pub fn build(
    control: u16,
    owner: Option<&[u8]>,
    group: Option<&[u8]>,
    sacl: Option<&[u8]>,
    dacl: Option<&[u8]>,
) -> Vec<u8> {
    let mut control = control | 0x8000;
    if dacl.is_some() {
        control |= 0x0004;
    }
    if sacl.is_some() {
        control |= 0x0010;
    }
    // Revision 1, then each part's offset (0 for none), the parts after
    // the head in this order.
    let mut head = SecurityDescriptorRelative { revision: 1, control, ..Default::default() };
    let mut tail = Vec::<u8>::new();
    let mut put = |part: Option<&[u8]>| match part {
        Some(p) => {
            let at = (SecurityDescriptorRelative::SIZE + tail.len()) as u32;
            tail.extend(p);
            at
        }
        None => 0,
    };
    head.owner = put(owner);
    head.group = put(group);
    head.sacl = put(sacl);
    head.dacl = put(dacl);
    let mut out = Vec::new();
    push(&mut out, &head);
    out.extend(tail);
    out
}

/// Which hive a key is in, for its defaults.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Machine,
    User,
}

/// A hive root's own descriptor (r3: the user hive's keys and `SOFTWARE`).
pub fn root(kind: Kind, user_sid: &str) -> Vec<u8> {
    let s = |x: &str| sid(x).expect("a well-formed SID");
    let user = sid(user_sid).unwrap_or_else(|| s("S-1-5-32-545"));
    let oici = OBJECT_INHERIT | CONTAINER_INHERIT;
    let (group, dacl) = match kind {
        Kind::User => {
            let domain = user_sid.rsplit_once('-').map(|(d, _)| d).unwrap_or("S-1-5-32");
            (
                sid(&format!("{domain}-513")).unwrap_or_else(|| s("S-1-5-32-545")),
                acl(&[
                    (oici, KEY_ALL, user),
                    (oici, KEY_ALL, s("S-1-5-18")),
                    (oici, KEY_ALL, s("S-1-5-32-544")),
                    (oici, KEY_READ, s("S-1-5-12")),
                ]),
            )
        }
        Kind::Machine => (
            s("S-1-5-18"),
            acl(&[
                (CONTAINER_INHERIT, KEY_READ, s("S-1-5-32-545")),
                (CONTAINER_INHERIT, KEY_ALL, s("S-1-5-32-544")),
                (CONTAINER_INHERIT, KEY_ALL, s("S-1-5-18")),
                (CONTAINER_INHERIT, KEY_ALL, s("S-1-3-0")),
                (CONTAINER_INHERIT, KEY_READ, s("S-1-15-2-1")),
            ]),
        ),
    };
    build(CONTROL, Some(&s("S-1-5-32-544")), Some(&group), None, Some(&dacl))
}

/// The descriptor a child of a key with descriptor `parent` gets: the
/// parent's owner and group, and its inheritable (`CI`) entries (r3:
/// `security-child-inherits`).
pub fn inherit(parent: &[u8]) -> Vec<u8> {
    let Some((_, owner, group, _, dacl)) = parts(parent) else { return parent.to_vec() };
    let kept: Vec<(u8, u32, Vec<u8>)> = dacl
        .as_deref()
        .map(entries)
        .unwrap_or_default()
        .into_iter()
        .filter(|(ty, flags, _, _)| *ty == 0 && flags & CONTAINER_INHERIT != 0)
        .map(|(_, flags, mask, s)| (flags, mask, s))
        .collect();
    build(CONTROL, owner.as_deref(), group.as_deref(), None, Some(&acl(&kept)))
}

/// The parts of `sd` that `info` asks for, as a self-relative descriptor.
pub fn select(sd: &[u8], info: u32) -> Vec<u8> {
    let Some((control, owner, group, sacl, dacl)) = parts(sd) else { return sd.to_vec() };
    let keep = control & !(0x0004 | 0x0010);
    build(
        keep,
        owner.as_deref().filter(|_| info & OWNER != 0),
        group.as_deref().filter(|_| info & GROUP != 0),
        sacl.as_deref().filter(|_| info & SACL != 0),
        dacl.as_deref().filter(|_| info & DACL != 0),
    )
}

/// `sd` with the parts `info` names replaced from `new` (`None` if `new`
/// lacks a part it names: `STATUS_INVALID_PARAMETER`, D307).
pub fn merge(sd: &[u8], info: u32, new: &[u8]) -> Option<Vec<u8>> {
    let (control, mut owner, mut group, mut sacl, mut dacl) = parts(sd)?;
    let (_, n_owner, n_group, n_sacl, n_dacl) = parts(new)?;
    if info & OWNER != 0 {
        owner = Some(n_owner?);
    }
    if info & GROUP != 0 {
        group = Some(n_group?);
    }
    if info & DACL != 0 {
        dacl = n_dacl;
    }
    if info & SACL != 0 {
        sacl = n_sacl;
    }
    Some(build(control & !(0x0004 | 0x0010), owner.as_deref(), group.as_deref(), sacl.as_deref(), dacl.as_deref()))
}

/// `PROTECTED_DACL_SECURITY_INFORMATION` and
/// `UNPROTECTED_DACL_SECURITY_INFORMATION` (`winnt.h`).
pub const PROTECTED_DACL: u32 = 0x8000_0000;
pub const UNPROTECTED_DACL: u32 = 0x2000_0000;
/// `SE_DACL_AUTO_INHERITED`, `SE_DACL_PROTECTED`.
const AUTO_INHERITED: u16 = 0x0400;
const PROTECTED: u16 = 0x1000;

/// `merged`, a set's result, with the DACL's control bits of the new
/// descriptor `new` when `info` sets the DACL (D844): its
/// `SE_DACL_AUTO_INHERITED` and `SE_DACL_PROTECTED`, then
/// `PROTECTED_DACL_SECURITY_INFORMATION` sets the protection and
/// `UNPROTECTED_DACL_SECURITY_INFORMATION` clears it (Learn's
/// `SECURITY_INFORMATION`).
pub fn dacl_control(mut merged: Vec<u8>, info: u32, new: &[u8]) -> Vec<u8> {
    let (Some(mut head), Some(n)) =
        (SecurityDescriptorRelative::read_from(&merged), SecurityDescriptorRelative::read_from(new))
    else {
        return merged;
    };
    if info & DACL == 0 {
        return merged;
    }
    let keep = AUTO_INHERITED | PROTECTED;
    head.control = head.control & !keep | n.control & keep;
    if info & PROTECTED_DACL != 0 {
        head.control |= PROTECTED;
    } else if info & UNPROTECTED_DACL != 0 {
        head.control &= !PROTECTED;
    }
    head.write_to(&mut merged);
    merged
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_user_key_s_default_has_r3_s_size() {
        // r3 `security-get 0x7 ... 172`: owner BA, group <domain>-513, four entries.
        let sd = root(Kind::User, "S-1-5-21-3289802278-1561746829-1498425070-500");
        assert_eq!(sd.len(), 172);
        assert_eq!(select(&sd, OWNER).len(), 20 + 16);
        assert_eq!(select(&sd, GROUP).len(), 20 + 28);
        assert_eq!(select(&sd, DACL).len(), 128, "r3: 128 for the DACL alone");
        let child = inherit(&sd);
        assert_eq!(child, sd, "every entry is OICI");
        let d = acl(&[
            (OBJECT_INHERIT | CONTAINER_INHERIT, KEY_ALL, sid("S-1-1-0").unwrap()),
            (0, KEY_READ, sid("S-1-5-32-544").unwrap()),
        ]);
        let set = merge(&sd, DACL, &build(0, None, None, None, Some(&d))).unwrap();
        let (_, _, _, _, dacl) = parts(&inherit(&set)).unwrap();
        assert_eq!(entries(&dacl.unwrap()).len(), 1, "only the CI entry is inherited");
        assert!(merge(&sd, OWNER, &build(0, None, None, None, Some(&d))).is_none());
    }

    #[test]
    fn descriptors_and_acls_are_their_winnt_layouts() {
        // SECURITY_DESCRIPTOR_RELATIVE: revision 1 at 0, Sbz1 0, Control at 2
        // (self-relative and DACL present added), the four part offsets at 4,
        // 8, 12 and 16 (0 for none), then the parts in that order.
        let owner = sid("S-1-5-18").unwrap();
        assert_eq!(owner, [1, 1, 0, 0, 0, 0, 0, 5, 18, 0, 0, 0]);
        let d = acl(&[(CONTAINER_INHERIT, KEY_READ, sid("S-1-1-0").unwrap())]);
        // ACL: AclRevision 2, Sbz1 0, AclSize at 2, AceCount at 4, Sbz2 0;
        // each ACCESS_ALLOWED_ACE: AceType 0, AceFlags at 1, AceSize at 2,
        // Mask at 4, the SID from 8.
        let ace = [0, CONTAINER_INHERIT, 20, 0, 0x19, 0, 2, 0, 1, 1, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0];
        let mut want_acl = vec![2, 0, 28, 0, 1, 0, 0, 0];
        want_acl.extend(ace);
        assert_eq!(d, want_acl);
        let sd = build(0x0100, Some(&owner), None, None, Some(&d));
        let mut want = vec![1, 0, 0x04, 0x81, 20, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 32, 0, 0, 0];
        want.extend(&owner);
        want.extend(&want_acl);
        assert_eq!(sd, want);
        // Read back: the parts, the entries, and a descriptor's SACL.
        let (control, o, g, s, a) = parts(&sd).unwrap();
        assert_eq!((control, o.as_deref(), g, s, a.as_deref()), (0x8104, Some(&owner[..]), None, None, Some(&d[..])));
        assert_eq!(entries(&d), [(0, CONTAINER_INHERIT, KEY_READ, sid("S-1-1-0").unwrap())]);
        let audit = build(0, None, None, Some(&d), None);
        assert_eq!(audit[2..4], [0x10, 0x80]);
        assert_eq!(audit[12..16], [20, 0, 0, 0]);
        assert_eq!(parts(&audit).unwrap().3.as_deref(), Some(&d[..]));
        // An entry of another type keeps its type; a short or bad one ends the
        // list; a revision other than 1 is not a descriptor.
        let mut deny = d.clone();
        deny[8] = 1;
        assert_eq!(entries(&deny)[0].0, 1);
        deny[10] = 4;
        assert!(entries(&deny).is_empty(), "AceSize below 8");
        assert!(entries(&d[..7]).is_empty());
        let mut bad = sd.clone();
        bad[0] = 2;
        assert!(parts(&bad).is_none());
        assert!(parts(&sd[..19]).is_none());
    }
}
