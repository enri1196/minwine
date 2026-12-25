//! `AccessCheck`'s decision (D909): the access a security descriptor's DACL
//! grants a token, by the rules of Learn's "How DACLs Control Access to an
//! Object" and "How AccessCheck Works".
//!
//! - The descriptor must have an owner and a group (Learn: otherwise
//!   `ERROR_INVALID_SECURITY_DESCR`), and the desired access may hold no
//!   generic right (`STATUS_GENERIC_NOT_MAPPED`).
//! - `ACCESS_SYSTEM_SECURITY` needs `SeSecurityPrivilege`, which minwine's
//!   token does not hold (D798): `STATUS_PRIVILEGE_NOT_HELD`.
//! - No DACL (or a NULL one) grants everything: what was asked, or the
//!   mapping's `GENERIC_ALL` for `MAXIMUM_ALLOWED`.
//! - The owner is granted `READ_CONTROL` and `WRITE_DAC`, unless the DACL
//!   has an `OWNER RIGHTS` (S-1-3-4) entry, whose rights then stand for the
//!   owner's.
//! - The entries are read in order; an inherit-only entry is skipped. A
//!   deny entry for a right not yet granted denies; an allow entry grants
//!   its rights. Generic rights in an entry are mapped with the call's
//!   mapping (inferred).
//! - What cannot be worked out never grants ([`effect`], D1282; `limit
//!   access-check-aces`): the condition of a callback entry is not
//!   evaluated, which [MS-DTYP] 2.4.4.17.3 calls UNKNOWN: an allow entry
//!   does not grant then, a deny entry denies. An object entry without an
//!   object type is a plain one (Learn, `ACCESS_DENIED_OBJECT_ACE`). One
//!   with a type does not grant here, as this check is given no types, and
//!   does deny (inferred: [MS-DTYP] 2.5.3.2 only has the check with them).
//! - `MAXIMUM_ALLOWED` collects every right allowed before it is denied.
//!
//! Inferred, not in Learn: a desired access of 0 without `MAXIMUM_ALLOWED`
//! is denied; `MAXIMUM_ALLOWED` that ends with no right is denied.

use crate::acl;
use crate::secdesc::{Mapping, map_generic};
use crate::sid;
use nt_types::abi::{AccessAllowedAce, AceHeader, Acl, Plain, SecurityDescriptorRelative};

/// `STATUS_ACCESS_DENIED`, `STATUS_PRIVILEGE_NOT_HELD`.
pub const ACCESS_DENIED: u32 = 0xC000_0022;
pub const PRIVILEGE_NOT_HELD: u32 = 0xC000_0061;

/// Access rights (`winnt.h`).
pub const READ_CONTROL: u32 = 0x0002_0000;
pub const WRITE_DAC: u32 = 0x0004_0000;
pub const ACCESS_SYSTEM_SECURITY: u32 = 0x0100_0000;
pub const MAXIMUM_ALLOWED: u32 = 0x0200_0000;
const GENERIC: u32 = 0xF000_0000;

/// `SE_DACL_PRESENT`, `SE_SELF_RELATIVE`.
const SE_DACL_PRESENT: u16 = 0x0004;
const SE_SELF_RELATIVE: u16 = 0x8000;
/// `INHERIT_ONLY_ACE`.
pub(crate) const INHERIT_ONLY: u8 = 0x08;
/// `ACCESS_DENIED_CALLBACK_ACE_TYPE`, `ACCESS_DENIED_CALLBACK_OBJECT_ACE_TYPE`.
const DENIED_CALLBACK: u8 = 0x0A;
const DENIED_CALLBACK_OBJECT: u8 = 0x0C;
/// S-1-3-4, `OWNER RIGHTS`.
pub(crate) const OWNER_RIGHTS: [u8; 12] = [1, 1, 0, 0, 0, 0, 0, 3, 4, 0, 0, 0];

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

/// What an entry of a DACL does in a check without object types: grants
/// (`Some(true)`), denies (`Some(false)`) or nothing.
pub(crate) fn effect(ace: &[u8]) -> Option<bool> {
    let typed = || ace.get(8).is_some_and(|f| u32::from(*f) & acl::OBJECT_TYPE_PRESENT != 0);
    match *ace.first()? {
        acl::ACCESS_ALLOWED_ACE_TYPE => Some(true),
        acl::ALLOWED_OBJECT if !typed() => Some(true),
        acl::ACCESS_DENIED | acl::DENIED_OBJECT | DENIED_CALLBACK | DENIED_CALLBACK_OBJECT => Some(false),
        _ => None,
    }
}

/// The verdict of `AccessCheck` on the self-relative descriptor `sd` for a
/// token that holds the SIDs `holds` accepts (its user and enabled
/// groups): `Ok(Ok(granted))`, `Ok(Err(status))` for a denial, `Err` when
/// the call fails.
pub fn check(sd: &[u8], holds: &dyn Fn(&[u8]) -> bool, desired: u32, m: &Mapping) -> Result<Result<u32, u32>, Error> {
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
    if desired & ACCESS_SYSTEM_SECURITY != 0 {
        return Ok(Err(PRIVILEGE_NOT_HELD));
    }
    let max = desired & MAXIMUM_ALLOWED != 0;
    let want = desired & !MAXIMUM_ALLOWED;
    if control & SE_DACL_PRESENT == 0 || dacl == 0 {
        let g = if max { want | m.all } else { want };
        return Ok(if g == 0 { Err(ACCESS_DENIED) } else { Ok(g) });
    }
    let aces = entries(sd, dacl)?;
    let is_owner = holds(owner);
    let owner_rights = aces.clone().any(|(_, _, _, s)| s == OWNER_RIGHTS);
    let (mut granted, mut denied) = (0u32, 0u32);
    if is_owner && !owner_rights {
        granted |= READ_CONTROL | WRITE_DAC;
    }
    for (effect, flags, mask, s) in aces {
        let Some(grants) = effect.filter(|_| flags & INHERIT_ONLY == 0) else { continue };
        if !(holds(s) || is_owner && s == OWNER_RIGHTS) {
            continue;
        }
        let mask = map_generic(mask, m);
        if grants {
            granted |= mask & !denied;
        } else {
            denied |= mask & !granted;
        }
        if !max && want & !granted == 0 {
            break;
        }
        if !max && want & denied != 0 {
            return Ok(Err(ACCESS_DENIED));
        }
    }
    if want & !granted != 0 || (max && granted == 0) || (!max && want == 0) {
        return Ok(Err(ACCESS_DENIED));
    }
    Ok(Ok(if max { granted | want } else { want }))
}

/// An entry's [`effect`], flags, mask and SID.
type Seen<'a> = (Option<bool>, u8, u32, &'a [u8]);

/// The entries of the ACL at `start`, each checked against the ACL's size.
fn entries(sd: &[u8], start: usize) -> Result<impl Iterator<Item = Seen<'_>> + Clone, Error> {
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
        // An entry that grants or denies to nobody that can be read (D1284).
        if effect(ace).is_some() && acl::sid_of(ace).is_none() {
            return Err(Error::InvalidAcl);
        }
        o += s;
    }
    let mut o = Acl::SIZE;
    Ok((0..count).map(move |_| {
        let e = at::<AccessAllowedAce>(acl, o).unwrap_or_default();
        let ace = acl.get(o..o + usize::from(e.header.ace_size)).unwrap_or(&[]);
        o += ace.len();
        (effect(ace), e.header.ace_flags, e.mask, acl::sid_of(ace).unwrap_or(&[]))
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
    fn generic_entries_map_and_generic_requests_fail() {
        let d = sd(&SYSTEM, Some(&[(ALLOWED, 0, 0x8000_0000, &USER)]));
        assert_eq!(check_of(&d, FILE_MAPPING.read), Ok(Ok(FILE_MAPPING.read)));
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
}
