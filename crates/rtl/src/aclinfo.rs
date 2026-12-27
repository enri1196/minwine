//! What an ACL says, as advapi32's `GetExplicitEntriesFromAcl`,
//! `GetEffectiveRightsFromAcl`, `GetAuditedPermissionsFromAcl` and
//! `GetInheritanceSource` tell it (M11, D1281). The rules are Learn's pages
//! of those functions; what they leave open is marked inferred.

use crate::acl::{self, Error};
use crate::secdesc::{Creator, Mapping, creator, map_generic, passes_down};

/// `ACCESS_MODE` (`accctrl.h`).
pub const GRANT_ACCESS: u32 = 1;
pub const DENY_ACCESS: u32 = 3;
pub const SET_AUDIT_SUCCESS: u32 = 5;
pub const SET_AUDIT_FAILURE: u32 = 6;

/// What [`effective`] and [`audited`] refuse a list with:
/// `ERROR_INVALID_ACL`, `ERROR_UNKNOWN_PROPERTY`.
const INVALID_ACL: u32 = 1336;
const UNKNOWN_PROPERTY: u32 = 1608;

const INHERIT_ONLY: u8 = 0x08;
/// `INHERITED_ACE`.
const INHERITED: u8 = 0x10;

/// What an entry does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Does {
    Allow,
    Deny,
    Audit,
}

fn does(ty: u8) -> Option<Does> {
    match ty {
        acl::ACCESS_ALLOWED_ACE_TYPE | acl::ALLOWED_OBJECT => Some(Does::Allow),
        acl::ACCESS_DENIED | acl::DENIED_OBJECT => Some(Does::Deny),
        acl::SYSTEM_AUDIT | acl::AUDIT_OBJECT => Some(Does::Audit),
        _ => None,
    }
}

fn mask(ace: &[u8]) -> u32 {
    ace.get(4..).and_then(<[u8]>::first_chunk).map_or(0, |b| u32::from_le_bytes(*b))
}

/// The object types of an object entry: which it has (`ACE_OBJECT_*`
/// flags), its own and the inheriting objects', zero when absent.
pub type Objects = (u32, [u8; 16], [u8; 16]);

fn objects(ace: &[u8]) -> Option<Objects> {
    if !acl::is_object(*ace.first()?) {
        return None;
    }
    let flags = u32::from_le_bytes(*ace.get(8..)?.first_chunk()?);
    let mut guids = ace.get(12..)?.as_chunks::<16>().0.iter();
    let mut next = |bit| if flags & bit == 0 { Some([0; 16]) } else { guids.next().copied() };
    Some((flags, next(acl::OBJECT_TYPE_PRESENT)?, next(acl::INHERITED_OBJECT_TYPE_PRESENT)?))
}

/// An entry as an `EXPLICIT_ACCESS` describes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Explicit<'a> {
    pub mask: u32,
    pub mode: u32,
    pub inheritance: u32,
    pub objects: Option<Objects>,
    pub sid: &'a [u8],
}

/// The explicit entries of `acl` in order: the inherited ones are left out.
/// An audit entry for both successes and failures is described twice. A list
/// with a conditional entry is `ERROR_INVALID_PARAMETER` (all observed in run
/// 51923981536, D1331); so is a malformed one (inferred: the run shows that it
/// is not `ERROR_INVALID_ACL`). Entries that allow, deny and audit nothing (a
/// mandatory label) are left out (inferred).
pub fn explicit(bytes: &[u8]) -> Result<impl Iterator<Item = Explicit<'_>> + Clone, Error> {
    if !acl::valid(bytes) || any(bytes, |ace| is_callback(ace[0])) {
        return Err(Error::InvalidParameter);
    }
    let own = |ace: &&[u8]| ace[1] & INHERITED == 0;
    Ok(acl::entries(bytes).filter_map(Result::ok).map(|(_, ace)| ace).filter(own).flat_map(|ace| {
        let (ty, flags) = (ace[0], ace[1]);
        let audits = |bit: u32| u32::from(flags) & bit != 0;
        let modes = match does(ty) {
            Some(Does::Allow) => [Some(GRANT_ACCESS), None],
            Some(Does::Deny) => [Some(DENY_ACCESS), None],
            Some(Does::Audit) => [
                audits(acl::AUDIT_SUCCESS).then_some(SET_AUDIT_SUCCESS),
                audits(acl::AUDIT_FAILURE).then_some(SET_AUDIT_FAILURE),
            ],
            None => [None, None],
        };
        modes.into_iter().flatten().filter_map(move |mode| {
            Some(Explicit {
                mask: mask(ace),
                mode,
                inheritance: u32::from(flags) & acl::INHERIT_FLAGS,
                objects: objects(ace),
                sid: acl::sid_of(ace)?,
            })
        })
    }))
}

/// Is one of the entries such a one?
fn any(bytes: &[u8], is: impl Fn(&[u8]) -> bool) -> bool {
    acl::entries(bytes).filter_map(Result::ok).any(|(_, ace)| is(ace))
}

/// An entry with a condition or an application's data after its SID.
fn is_callback(ty: u8) -> bool {
    matches!(ty, 0x09..=0x10)
}

/// The place of an entry in the canonical order: explicit deny entries,
/// explicit allow entries, inherited ones (Learn's "Order of ACEs in a
/// DACL").
pub(crate) fn rank(ty: u8, flags: u8) -> u8 {
    match does(ty) {
        _ if flags & INHERITED != 0 => 2,
        Some(Does::Deny) => 0,
        _ => 1,
    }
}

/// The entries that are for the object itself and for a trustee `holds`
/// accepts: not the inherit-only ones.
fn applying<'a>(
    bytes: &'a [u8],
    holds: &'a dyn Fn(&[u8]) -> bool,
) -> impl Iterator<Item = (Option<Does>, u32, u32)> + 'a {
    acl::entries(bytes).filter_map(Result::ok).filter_map(move |(_, ace)| {
        let applies = ace[1] & INHERIT_ONLY == 0 && holds(acl::sid_of(ace)?);
        applies.then(|| (does(ace[0]), ace[1].into(), mask(ace)))
    })
}

/// The rights the ACL grants a trustee who is, or is a member of, the SIDs
/// `holds` accepts: each right as the first entry for it says. A list out of
/// the canonical order, or with an entry that is conditional or audits, is
/// `ERROR_INVALID_ACL`, one with an object entry `ERROR_UNKNOWN_PROPERTY`; an
/// inherited access-denied entry, which Learn says is refused, is not (run
/// 51923981536, D1331). What is inside the inherited entries is not ordered
/// (inferred: each ancestor's are in the order of their own).
pub fn effective(bytes: &[u8], holds: &dyn Fn(&[u8]) -> bool) -> Result<u32, u32> {
    let ranks = || acl::entries(bytes).filter_map(Result::ok).map(|(_, ace)| rank(ace[0], ace[1]));
    let grants = |ace: &[u8]| matches!(does(ace[0]), Some(Does::Allow | Does::Deny));
    if !acl::valid(bytes) || !ranks().is_sorted() || any(bytes, |ace| !grants(ace)) {
        return Err(INVALID_ACL);
    }
    if any(bytes, |ace| acl::is_object(ace[0])) {
        return Err(UNKNOWN_PROPERTY);
    }
    let (mut granted, mut denied) = (0, 0);
    for (what, _, mask) in applying(bytes, holds) {
        match what {
            Some(Does::Allow) => granted |= mask & !denied,
            _ => denied |= mask & !granted,
        }
    }
    Ok(granted)
}

/// The rights whose use, and whose refused use, by that trustee is audited. A
/// list with an entry that does not audit is `ERROR_INVALID_ACL`. An entry
/// that audits both outcomes counted for neither in run 51923981536 (D1331);
/// that one for a single outcome counts is Learn's word, that an object
/// entry's rights are left out is inferred.
pub fn audited(bytes: &[u8], holds: &dyn Fn(&[u8]) -> bool) -> Result<(u32, u32), u32> {
    if !acl::valid(bytes) || any(bytes, |ace| does(ace[0]) != Some(Does::Audit)) {
        return Err(INVALID_ACL);
    }
    let (mut success, mut failure) = (0, 0);
    for (_, flags, mask) in applying(bytes, holds) {
        match (flags & acl::AUDIT_SUCCESS != 0, flags & acl::AUDIT_FAILURE != 0) {
            (true, false) => success |= mask,
            (false, true) => failure |= mask,
            _ => {}
        }
    }
    Ok((success, failure))
}

/// Is `group` the trustee, or a group the trustee's account is a member of?
/// Every account is one of Everyone's; the prefix's `user` is also one of
/// BUILTIN\Users and of its machine's `None` group (RID 513). Learn leaves
/// the groups of the logon session out of these functions. That a group is
/// a member of none is inferred.
pub fn is_member(trustee: &[u8], group: &[u8], user: &[u8]) -> bool {
    /// S-1-1-0, S-1-5-32-545, and what S-1-5-21-a-b-c-513 ends with.
    const EVERYONE: [u8; 12] = [1, 1, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0];
    const USERS: [u8; 16] = [1, 2, 0, 0, 0, 0, 0, 5, 32, 0, 0, 0, 0x21, 2, 0, 0];
    const NONE: [u8; 4] = 513u32.to_le_bytes();
    if trustee == group {
        return true;
    }
    if trustee != user {
        return false;
    }
    let none = user.split_last_chunk::<4>().is_some_and(|(domain, _)| group.strip_prefix(domain) == Some(&NONE[..]));
    group == EVERYONE || group == USERS || none
}

/// The object whose inherited entries are traced: its kind, its type's
/// mapping, and the owner and group a CREATOR entry stood for.
#[derive(Clone, Copy, Debug)]
pub struct Heir<'a> {
    pub container: bool,
    pub mapping: &'a Mapping,
    pub owner: Option<&'a [u8]>,
    pub group: Option<&'a [u8]>,
}

/// Did the inherited entry `ace` of `heir` come from an explicit entry of
/// `ancestor`, the DACL of the container `generations` levels above it (1:
/// its parent)? Inferred from Learn's "ACE Inheritance Rules": the entry has
/// the ancestor's type, its SID (or the object's owner or group for a
/// CREATOR one) and its rights, mapped or not, and the ancestor's
/// inheritance flags reach that far down.
pub fn came_from(ace: &[u8], ancestor: &[u8], generations: u32, heir: &Heir) -> bool {
    let reaches = |flags: u8| {
        let mut flags = flags;
        for _ in 1..generations {
            match passes_down(flags, true) {
                Some((_, onward)) if onward != 0 => flags = onward,
                _ => return false,
            }
        }
        passes_down(flags, heir.container).is_some()
    };
    let Some(sid) = acl::sid_of(ace) else { return false };
    acl::entries(ancestor).filter_map(Result::ok).any(|(_, from)| {
        let Some(from_sid) = acl::sid_of(from) else { return false };
        let same_rights = mask(ace) == mask(from) || mask(ace) == map_generic(mask(from), heir.mapping);
        let stands_for = match creator(from_sid) {
            Some(Creator::Owner) => heir.owner,
            Some(Creator::Group) => heir.group,
            None => None,
        };
        from[1] & INHERITED == 0
            && from[0] == ace[0]
            && same_rights
            && (sid == from_sid || stands_for == Some(sid))
            && objects(from) == objects(ace)
            && reaches(from[1])
    })
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use crate::secdesc::FILE_MAPPING;
    use crate::sid::encode;
    use std::vec::Vec;

    const EVERYONE: &[u32] = &[0];

    fn sid(authority: u8, subs: &[u32]) -> Vec<u8> {
        let (b, n) = encode([0, 0, 0, 0, 0, authority], subs);
        b[..n].to_vec()
    }

    fn ace(ty: u8, flags: u8, mask: u32, middle: &[u8], sid: &[u8]) -> Vec<u8> {
        let size = (8 + middle.len() + sid.len()) as u16;
        let mut b = std::vec![ty, flags];
        b.extend(size.to_le_bytes());
        b.extend(mask.to_le_bytes());
        b.extend(middle);
        b.extend(sid);
        b
    }

    fn acl_of(aces: &[Vec<u8>]) -> Vec<u8> {
        let size = 8 + aces.iter().map(Vec::len).sum::<usize>();
        let mut b = std::vec![4, 0];
        b.extend((size as u16).to_le_bytes());
        b.extend((aces.len() as u16).to_le_bytes());
        b.extend([0, 0]);
        b.extend(aces.concat());
        b
    }

    fn user() -> Vec<u8> {
        sid(5, &[21, 7, 8, 9, 1001])
    }

    #[test]
    fn entries_are_described_in_order() {
        let who = sid(1, EVERYONE);
        let mut middle = std::vec![2, 0, 0, 0];
        middle.extend([0xAB; 16]);
        let b = acl_of(&[
            ace(1, 0, 0x2, &[], &user()),
            ace(0, 0x03, 0x1F, &[], &who),
            ace(0x11, 0, 1, &[], &sid(16, &[0x2000])),
            ace(2, 0xC0, 0x4, &[], &who),
            ace(5, 0, 0x100, &middle, &who),
            ace(0, 0x10, 0x8, &[], &who),
        ]);
        let all: Vec<_> = explicit(&b).unwrap().map(|e| (e.mode, e.mask, e.inheritance, e.objects)).collect();
        let object = Some((2, [0; 16], [0xAB; 16]));
        let want = [
            (DENY_ACCESS, 0x2, 0, None),
            (GRANT_ACCESS, 0x1F, 0x03, None),
            (SET_AUDIT_SUCCESS, 0x4, 0, None),
            (SET_AUDIT_FAILURE, 0x4, 0, None),
            (GRANT_ACCESS, 0x100, 0, object),
        ];
        assert_eq!(all, want);
        assert_eq!(explicit(&b).unwrap().next().unwrap().sid, user());
        assert_eq!(explicit(&acl_of(&[])).unwrap().count(), 0);
        // One entry fewer than the header counts; an entry past the end; no header.
        let mut short = acl_of(&[]);
        short[4] = 1;
        let mut long = b.clone();
        long[10] = 0xFF;
        for bad in [&short[..], &long[..], &b[..6], &[]] {
            assert_eq!(explicit(bad).err(), Some(Error::InvalidParameter));
            assert_eq!((effective(bad, &|_| true), audited(bad, &|_| true)), (Err(1336), Err(1336)));
        }
        assert_eq!(explicit(&acl_of(&[ace(9, 0, 1, &[], &who)])).err(), Some(Error::InvalidParameter));
    }

    #[test]
    fn the_first_entry_for_a_right_decides() {
        let (u, who) = (user(), sid(1, EVERYONE));
        let of = |t: Vec<u8>, b: &[u8]| effective(b, &|s| is_member(&t, s, &user()));
        let b = acl_of(&[
            ace(1, 0, 0x2, &[], &u),
            ace(0, 0, 0x1, &[], &who),
            ace(0, 0, 0x6, &[], &sid(5, &[32, 545])),
            ace(0, 0x0B, 0x80, &[], &u),
            ace(1, 0x10, 0x9, &[], &u),
            ace(0, 0x10, 0x18, &[], &u),
        ]);
        assert_eq!(of(u.clone(), &b), Ok(0x15));
        assert_eq!(of(who.clone(), &b), Ok(0x1));
        assert_eq!(of(sid(5, &[18]), &b), Ok(0));
        // Out of order, explicit after inherited, a condition, an audit.
        let of_types = |entries: &[(u8, u8)]| {
            let middle = |ty| if acl::is_object(ty) { [0u8; 4].to_vec() } else { Vec::new() };
            let aces: Vec<_> = entries.iter().map(|&(ty, flags)| ace(ty, flags, 1, &middle(ty), &who)).collect();
            of(who.clone(), &acl_of(&aces))
        };
        for bad in [&[(0, 0), (1, 0)][..], &[(0, 0x10), (1, 0)], &[(9, 0)], &[(0x0A, 0)], &[(2, 0x40)]] {
            assert_eq!(of_types(bad), Err(1336), "{bad:?}");
        }
        assert_eq!((of_types(&[(5, 0)]), of_types(&[(6, 0)])), (Err(1608), Err(1608)));
    }

    #[test]
    fn audits_are_collected_by_outcome() {
        let who = sid(1, EVERYONE);
        let b = acl_of(&[
            ace(2, 0x40, 0x1, &[], &who),
            ace(2, 0x80, 0x2, &[], &user()),
            ace(2, 0xC0, 0x4, &[], &user()),
            ace(2, 0x48, 0x8, &[], &user()),
        ]);
        assert_eq!(audited(&b, &|s| is_member(&user(), s, &user())), Ok((0x1, 0x2)));
        assert_eq!(audited(&b, &|s| is_member(&who, s, &user())), Ok((0x1, 0)));
        assert_eq!(audited(&acl_of(&[ace(0, 0, 0x10, &[], &who)]), &|_| true), Err(1336));
    }

    #[test]
    fn the_user_is_in_its_groups_and_a_group_in_none() {
        let u = user();
        assert!(is_member(&u, &sid(5, &[21, 7, 8, 9, 513]), &u));
        assert!(!is_member(&u, &sid(5, &[21, 7, 8, 10, 513]), &u));
        assert!(!is_member(&u, &sid(5, &[4]), &u));
        assert!(!is_member(&sid(5, &[32, 545]), &sid(1, EVERYONE), &u));
        assert!(!is_member(&[], &sid(1, EVERYONE), &u));
    }

    #[test]
    fn an_inherited_entry_is_traced_to_its_ancestor() {
        let (u, who) = (user(), sid(1, EVERYONE));
        let m = &FILE_MAPPING;
        let heir = |container| Heir { container, mapping: m, owner: Some(&u), group: Some(&who) };
        let came_from = |ace: &[u8], from: &[u8], n, container| came_from(ace, from, n, &heir(container));
        let child = ace(0, 0x10, m.read, &[], &u);
        let from = |flags: u8, mask: u32, s: &[u8]| acl_of(&[ace(0, flags, mask, &[], s)]);
        let read = 0x8000_0000;
        assert!(came_from(&child, &from(0x3, read, &u), 1, false));
        assert!(came_from(&child, &from(0x3, m.read, &u), 5, false));
        // CREATOR OWNER is the object's owner, CREATOR GROUP its group.
        let (owner, group) = (from(0xB, read, &sid(3, &[0])), from(0xB, read, &sid(3, &[1])));
        let others = ace(0, 0x10, m.read, &[], &sid(5, &[21, 7, 8, 9, 1002]));
        let groups = ace(0, 0x10, m.read, &[], &who);
        assert!(came_from(&child, &owner, 1, false) && !came_from(&child, &group, 1, false));
        assert!(came_from(&groups, &group, 1, false) && !came_from(&groups, &owner, 1, false));
        assert!(!came_from(&others, &owner, 1, false) && !came_from(&others, &group, 1, false));
        assert!(!came_from(&child, &from(0x2, read, &u), 1, false), "containers only");
        assert!(came_from(&child, &from(0x2, read, &u), 2, true));
        assert!(came_from(&child, &from(0x7, read, &u), 1, false), "one level");
        assert!(!came_from(&child, &from(0x7, read, &u), 2, false), "no further");
        assert!(!came_from(&child, &from(0x13, read, &u), 1, false), "itself inherited");
        assert!(!came_from(&child, &from(0x3, read, &who), 1, false));
        assert!(!came_from(&child, &from(0x3, 0x4000_0000, &u), 1, false));
        assert!(!came_from(&child[..4], &from(0x3, read, &u), 1, false), "too short");
    }
}
