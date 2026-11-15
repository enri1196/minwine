//! Key security descriptors (D307): a key's own, or the one Windows would
//! give it, built as native run r3 of M9 Task 19 read them. The owner is
//! Administrators; the group is the user's primary group (a user hive) or
//! SYSTEM (the machine hive); the DACL is the nearest ancestor's inheritable
//! (`CI`) entries, flags kept, down from a hive root's own DACL.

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

/// An ACL of access-allowed entries: (flags, mask, SID).
pub fn acl(entries: &[(u8, u32, Vec<u8>)]) -> Vec<u8> {
    let mut body = Vec::new();
    for (flags, mask, s) in entries {
        let size = (8 + s.len()) as u16;
        body.push(0); // ACCESS_ALLOWED_ACE_TYPE
        body.push(*flags);
        body.extend(size.to_le_bytes());
        body.extend(mask.to_le_bytes());
        body.extend(s);
    }
    let mut a = vec![2, 0];
    a.extend(((8 + body.len()) as u16).to_le_bytes());
    a.extend((entries.len() as u16).to_le_bytes());
    a.extend([0, 0]);
    a.extend(body);
    a
}

/// The entries of an ACL: (type, flags, mask, SID).
fn entries(acl: &[u8]) -> Vec<(u8, u8, u32, Vec<u8>)> {
    let mut out = Vec::new();
    if acl.len() < 8 {
        return out;
    }
    let count = u16::from_le_bytes([acl[4], acl[5]]) as usize;
    let mut at = 8;
    for _ in 0..count {
        if at + 8 > acl.len() {
            break;
        }
        let size = u16::from_le_bytes([acl[at + 2], acl[at + 3]]) as usize;
        if size < 8 || at + size > acl.len() {
            break;
        }
        let mask = u32::from_le_bytes(acl[at + 4..at + 8].try_into().expect("4"));
        out.push((acl[at], acl[at + 1], mask, acl[at + 8..at + size].to_vec()));
        at += size;
    }
    out
}

/// A self-relative descriptor's parts: (control, owner, group, sacl, dacl).
pub type Parts = (u16, Option<Vec<u8>>, Option<Vec<u8>>, Option<Vec<u8>>, Option<Vec<u8>>);

/// The parts of a self-relative descriptor.
pub fn parts(sd: &[u8]) -> Option<Parts> {
    if sd.len() < 20 || sd[0] != 1 {
        return None;
    }
    let control = u16::from_le_bytes([sd[2], sd[3]]);
    let off = |i: usize| u32::from_le_bytes(sd[4 + 4 * i..8 + 4 * i].try_into().expect("4")) as usize;
    let sid_at = |o: usize| -> Option<Vec<u8>> {
        if o == 0 || o + 8 > sd.len() {
            return None;
        }
        let n = 8 + 4 * sd[o + 1] as usize;
        sd.get(o..o + n).map(<[u8]>::to_vec)
    };
    let acl_at = |o: usize| -> Option<Vec<u8>> {
        if o == 0 || o + 8 > sd.len() {
            return None;
        }
        let n = u16::from_le_bytes([sd[o + 2], sd[o + 3]]) as usize;
        sd.get(o..o + n).map(<[u8]>::to_vec)
    };
    Some((control, sid_at(off(0)), sid_at(off(1)), acl_at(off(2)), acl_at(off(3))))
}

/// A self-relative descriptor from its parts.
pub fn build(
    control: u16,
    owner: Option<&[u8]>,
    group: Option<&[u8]>,
    sacl: Option<&[u8]>,
    dacl: Option<&[u8]>,
) -> Vec<u8> {
    let mut out = vec![0u8; 20];
    out[0] = 1;
    let mut control = control | 0x8000;
    if dacl.is_some() {
        control |= 0x0004;
    }
    if sacl.is_some() {
        control |= 0x0010;
    }
    out[2..4].copy_from_slice(&control.to_le_bytes());
    for (slot, part) in [(0usize, owner), (1, group), (2, sacl), (3, dacl)] {
        if let Some(p) = part {
            let at = out.len() as u32;
            out[4 + 4 * slot..8 + 4 * slot].copy_from_slice(&at.to_le_bytes());
            out.extend(p);
        }
    }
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
}
