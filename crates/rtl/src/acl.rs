//! The absolute security descriptor and ACL editors behind kernelbase's
//! `InitializeSecurityDescriptor`, `SetSecurityDescriptorDacl`,
//! `SetSecurityDescriptorOwner`, `SetSecurityDescriptorGroup`,
//! `InitializeAcl` and `AddAccessAllowedAce` (M11, D880), and
//! `IsValidSecurityDescriptor`'s check (D1198). The caller reads
//! and writes guest memory; this module only decides.
//!
//! Learn gives the layouts (`winnt.h`), the parameters and the error codes
//! each function names. Inferred, not observed on Windows (D880 labels
//! each): the order of the checks, and which status each refusal is when
//! Learn lists several.

use nt_types::abi::{AccessAllowedAce, AceHeader, Acl, Plain, SecurityDescriptor};

use crate::secdesc;

/// `SECURITY_DESCRIPTOR_REVISION`.
pub const SD_REVISION: u32 = 1;
/// `MIN_ACL_REVISION` (`ACL_REVISION`) and `MAX_ACL_REVISION`
/// (`ACL_REVISION_DS`).
pub const MIN_ACL_REVISION: u32 = 2;
pub const MAX_ACL_REVISION: u32 = 4;
/// `MAX_ACL_SIZE`: `AclSize` is a `WORD`.
pub const MAX_ACL_SIZE: u32 = 0xFFFF;
/// `ACCESS_ALLOWED_ACE_TYPE`.
pub const ACCESS_ALLOWED_ACE_TYPE: u8 = 0;

/// `SECURITY_DESCRIPTOR_CONTROL` bits (`winnt.h`).
pub const SE_OWNER_DEFAULTED: u16 = 0x0001;
pub const SE_GROUP_DEFAULTED: u16 = 0x0002;
pub const SE_DACL_PRESENT: u16 = 0x0004;
pub const SE_DACL_DEFAULTED: u16 = 0x0008;
pub const SE_SELF_RELATIVE: u16 = 0x8000;

/// Why a call is refused: each the Win32 error of its NTSTATUS.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// `STATUS_BUFFER_TOO_SMALL`: `ERROR_INSUFFICIENT_BUFFER`.
    BufferTooSmall,
    /// `STATUS_INVALID_PARAMETER`: `ERROR_INVALID_PARAMETER`.
    InvalidParameter,
    /// `STATUS_UNKNOWN_REVISION`: `ERROR_UNKNOWN_REVISION`.
    UnknownRevision,
    /// `STATUS_REVISION_MISMATCH`: `ERROR_REVISION_MISMATCH`.
    RevisionMismatch,
    /// `STATUS_INVALID_SECURITY_DESCR`: `ERROR_INVALID_SECURITY_DESCR`.
    InvalidSecurityDescr,
    /// `STATUS_INVALID_ACL`: `ERROR_INVALID_ACL`.
    InvalidAcl,
    /// `STATUS_INVALID_SID`: `ERROR_INVALID_SID`.
    InvalidSid,
    /// `STATUS_ALLOTTED_SPACE_EXCEEDED`: `ERROR_ALLOTTED_SPACE_EXCEEDED`.
    AllottedSpaceExceeded,
}

impl Error {
    /// The Win32 error code (`winerror.h`).
    pub const fn win32(self) -> u32 {
        match self {
            Error::BufferTooSmall => 122,
            Error::InvalidParameter => 87,
            Error::UnknownRevision => 1305,
            Error::RevisionMismatch => 1306,
            Error::InvalidSecurityDescr => 1338,
            Error::InvalidAcl => 1336,
            Error::InvalidSid => 1337,
            Error::AllottedSpaceExceeded => 1344,
        }
    }
}

/// `InitializeSecurityDescriptor`: an empty absolute descriptor (no owner,
/// group, SACL or DACL; control 0). A revision other than
/// `SECURITY_DESCRIPTOR_REVISION` is `ERROR_UNKNOWN_REVISION` (Learn names
/// the revision; the error is inferred).
pub fn init_security_descriptor(revision: u32) -> Result<SecurityDescriptor, Error> {
    if revision != SD_REVISION {
        return Err(Error::UnknownRevision);
    }
    Ok(SecurityDescriptor { revision: SD_REVISION as u8, ..Default::default() })
}

/// A part `set_part` sets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    /// `SetSecurityDescriptorOwner`: the owner SID.
    Owner,
    /// `SetSecurityDescriptorGroup`: the primary group SID.
    Group,
    /// `SetSecurityDescriptorDacl` with `bDaclPresent` TRUE.
    Dacl,
    /// `SetSecurityDescriptorDacl` with `bDaclPresent` FALSE: Learn says
    /// the function clears `SE_DACL_PRESENT` and ignores `pDacl` and
    /// `bDaclDefaulted`.
    NoDacl,
}

/// `sd` with `part` set to `value` (an address, NULL allowed: Learn's NULL
/// DACL grants everyone full access, a NULL owner or group removes it) and
/// its `*_DEFAULTED` bit set to `defaulted`. A descriptor whose revision is
/// not 1 is `ERROR_UNKNOWN_REVISION`; a self-relative one is
/// `ERROR_INVALID_SECURITY_DESCR` (the functions take an absolute
/// descriptor, Learn; both errors inferred).
pub fn set_part(sd: SecurityDescriptor, part: Part, value: u64, defaulted: bool) -> Result<SecurityDescriptor, Error> {
    if u32::from(sd.revision) != SD_REVISION {
        return Err(Error::UnknownRevision);
    }
    if sd.control & SE_SELF_RELATIVE != 0 {
        return Err(Error::InvalidSecurityDescr);
    }
    let mut out = sd;
    let flag = |control: u16, bit: u16| if defaulted { control | bit } else { control & !bit };
    match part {
        Part::Owner => {
            out.owner = nt_types::narrow(value);
            out.control = flag(out.control, SE_OWNER_DEFAULTED);
        }
        Part::Group => {
            out.group = nt_types::narrow(value);
            out.control = flag(out.control, SE_GROUP_DEFAULTED);
        }
        Part::Dacl => {
            out.dacl = nt_types::narrow(value);
            out.control = flag(out.control | SE_DACL_PRESENT, SE_DACL_DEFAULTED);
        }
        Part::NoDacl => out.control &= !SE_DACL_PRESENT,
    }
    Ok(out)
}

/// `InitializeAcl`: the header of an empty ACL of `len` bytes. Fewer bytes
/// than the header is `ERROR_INSUFFICIENT_BUFFER`; a revision outside
/// `ACL_REVISION`..=`ACL_REVISION_DS` or a length above `MAX_ACL_SIZE` is
/// `ERROR_INVALID_PARAMETER` (Learn names the revisions and the
/// `DWORD`-aligned length; the errors and the unrounded length are
/// inferred).
pub fn init_acl(len: u32, revision: u32) -> Result<Acl, Error> {
    if len < Acl::SIZE as u32 {
        return Err(Error::BufferTooSmall);
    }
    if !(MIN_ACL_REVISION..=MAX_ACL_REVISION).contains(&revision) || len > MAX_ACL_SIZE {
        return Err(Error::InvalidParameter);
    }
    Ok(Acl { acl_revision: revision as u8, acl_size: len as u16, ..Default::default() })
}

/// Where an ACE goes: the offset of the first free byte after the ACL's
/// `AceCount` entries, or `None` when the entries fill it. An entry
/// shorter than its header or running past `AclSize` is
/// `ERROR_INVALID_ACL`.
pub fn first_free(acl: &dyn Fn(usize) -> u8) -> Result<Option<usize>, Error> {
    let header = Acl::read_from(&core::array::from_fn::<u8, { Acl::SIZE }, _>(acl)).unwrap_or_default();
    let size = usize::from(header.acl_size);
    if size < Acl::SIZE {
        return Err(Error::InvalidAcl);
    }
    let mut at = Acl::SIZE;
    for _ in 0..header.ace_count {
        if at + AceHeader::SIZE > size {
            return Err(Error::InvalidAcl);
        }
        let ace = AceHeader::read_from(&core::array::from_fn::<u8, { AceHeader::SIZE }, _>(|i| acl(at + i)))
            .unwrap_or_default();
        let n = usize::from(ace.ace_size);
        if n < AceHeader::SIZE || at + n > size {
            return Err(Error::InvalidAcl);
        }
        at += n;
    }
    Ok((at < size).then_some(at))
}

/// The first 8 bytes of a descriptor's parts, and its ACLs' readers;
/// `None` is a part that is absent or NULL.
#[derive(Clone, Copy, Debug)]
pub struct Parts<'a> {
    pub owner: Option<[u8; 8]>,
    pub group: Option<[u8; 8]>,
    pub sacl: Option<secdesc::Acl<'a>>,
    pub dacl: Option<secdesc::Acl<'a>>,
}

/// `IsValidSecurityDescriptor` (D1198): "the function checks the validity
/// of the components that are present" (Learn): revision 1, SIDs with a
/// valid header, ACLs of a known revision whose entries lie inside them.
pub fn valid_descriptor(revision: u8, parts: &Parts) -> bool {
    let sid = |s: Option<[u8; 8]>| s.is_none_or(|h| crate::sid::valid_header(&h));
    let acl = |a: Option<secdesc::Acl>| {
        a.is_none_or(|a| {
            (MIN_ACL_REVISION..=MAX_ACL_REVISION).contains(&u32::from((a.at)(0))) && first_free(a.at).is_ok()
        })
    };
    u32::from(revision) == SD_REVISION && sid(parts.owner) && sid(parts.group) && acl(parts.sacl) && acl(parts.dacl)
}

/// What `add_allowed` decided: write `ace` then the SID's `sid_len` bytes
/// at `offset` and the new `header` over the ACL's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Added {
    pub offset: usize,
    pub ace: AccessAllowedAce,
    pub header: Acl,
}

/// `AddAccessAllowedAce`: an `ACCESS_ALLOWED_ACE` granting `mask` to the
/// SID (`sid_header`'s 8 bytes give its length), with ACE flags `flags`,
/// appended to the ACL `acl` reads. The ACL's revision becomes the larger
/// of its own and `revision` (Learn: `ACL_REVISION_DS` for an ACL with
/// object entries).
///
/// Refusals, in this order (inferred): a SID header that is not valid is
/// `ERROR_INVALID_SID`; an ACE or ACL revision above `ACL_REVISION_DS` or
/// below `ACL_REVISION` is `ERROR_REVISION_MISMATCH` (Learn lists it); a
/// malformed ACL is `ERROR_INVALID_ACL`; an entry that does not fit in
/// `AclSize` is `ERROR_ALLOTTED_SPACE_EXCEEDED`.
pub fn add_allowed(
    acl: &dyn Fn(usize) -> u8,
    revision: u32,
    flags: u8,
    mask: u32,
    sid_header: &[u8; 8],
) -> Result<Added, Error> {
    if !crate::sid::valid_header(sid_header) {
        return Err(Error::InvalidSid);
    }
    let sid_len = crate::sid::length(sid_header[1]);
    let header = Acl::read_from(&core::array::from_fn::<u8, { Acl::SIZE }, _>(acl)).unwrap_or_default();
    let acl_revision = u32::from(header.acl_revision);
    let valid = MIN_ACL_REVISION..=MAX_ACL_REVISION;
    if !valid.contains(&revision) || !valid.contains(&acl_revision) {
        return Err(Error::RevisionMismatch);
    }
    let offset = first_free(acl)?.ok_or(Error::AllottedSpaceExceeded)?;
    let n = AccessAllowedAce::SIZE + sid_len;
    if offset + n > usize::from(header.acl_size) {
        return Err(Error::AllottedSpaceExceeded);
    }
    let ace = AccessAllowedAce {
        header: AceHeader { ace_type: ACCESS_ALLOWED_ACE_TYPE, ace_flags: flags, ace_size: n as u16 },
        mask,
    };
    let header =
        Acl { acl_revision: revision.max(acl_revision) as u8, ace_count: header.ace_count.wrapping_add(1), ..header };
    Ok(Added { offset, ace, header })
}

#[cfg(test)]
mod tests {
    use super::*;

    extern crate std;
    use std::vec::Vec;

    /// S-1-1-0 (Everyone).
    const WORLD: [u8; 12] = [1, 1, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0];

    fn header_of(sid: &[u8]) -> [u8; 8] {
        sid[..8].try_into().unwrap()
    }

    fn acl_bytes(len: u32, revision: u32) -> Vec<u8> {
        let mut b = std::vec![0u8; len as usize];
        init_acl(len, revision).unwrap().write_to(&mut b);
        b
    }

    fn add(b: &mut [u8], revision: u32, mask: u32, sid: &[u8]) -> Result<(), Error> {
        let a = {
            let read = |i: usize| b[i];
            add_allowed(&read, revision, 0, mask, &header_of(sid))?
        };
        a.ace.write_to(&mut b[a.offset..]);
        b[a.offset + AccessAllowedAce::SIZE..a.offset + AccessAllowedAce::SIZE + sid.len()].copy_from_slice(sid);
        a.header.write_to(b);
        Ok(())
    }

    #[test]
    fn descriptors_start_empty_and_parts_set_their_bits() {
        assert_eq!(init_security_descriptor(2), Err(Error::UnknownRevision));
        let sd = init_security_descriptor(1).unwrap();
        assert_eq!((sd.revision, sd.control, sd.owner, sd.dacl), (1, 0, 0, 0));
        let sd = set_part(sd, Part::Dacl, 0x1000, true).unwrap();
        assert_eq!((sd.control, sd.dacl), (SE_DACL_PRESENT | SE_DACL_DEFAULTED, 0x1000));
        let sd = set_part(sd, Part::Dacl, 0, false).unwrap();
        assert_eq!((sd.control, sd.dacl), (SE_DACL_PRESENT, 0), "a NULL DACL is present");
        let sd = set_part(sd, Part::NoDacl, 0x2000, true).unwrap();
        assert_eq!((sd.control, sd.dacl), (0, 0), "not present: pDacl ignored");
        let sd = set_part(sd, Part::Owner, 0x3000, true).unwrap();
        let sd = set_part(sd, Part::Group, 0x4000, true).unwrap();
        assert_eq!((sd.owner, sd.group, sd.control), (0x3000, 0x4000, SE_OWNER_DEFAULTED | SE_GROUP_DEFAULTED));
        let sd = set_part(sd, Part::Owner, 0x3000, false).unwrap();
        assert_eq!(sd.control, SE_GROUP_DEFAULTED);
        let relative = SecurityDescriptor { control: SE_SELF_RELATIVE, ..sd };
        assert_eq!(set_part(relative, Part::Owner, 0, false), Err(Error::InvalidSecurityDescr));
        let bad = SecurityDescriptor { revision: 0, ..sd };
        assert_eq!(set_part(bad, Part::Group, 0, false), Err(Error::UnknownRevision));
    }

    #[test]
    fn acls_check_their_length_and_revision() {
        assert_eq!(init_acl(7, 2), Err(Error::BufferTooSmall));
        assert_eq!(init_acl(8, 1), Err(Error::InvalidParameter));
        assert_eq!(init_acl(8, 5), Err(Error::InvalidParameter));
        assert_eq!(init_acl(0x1_0000, 2), Err(Error::InvalidParameter));
        let a = init_acl(64, 4).unwrap();
        assert_eq!((a.acl_revision, a.acl_size, a.ace_count), (4, 64, 0));
        assert_eq!(init_acl(0xFFFF, 2).unwrap().acl_size, 0xFFFF);
    }

    #[test]
    fn allowed_entries_append_until_the_acl_is_full() {
        // Two entries of 8 + 12 bytes fit 8 + 40; a third does not.
        let mut b = acl_bytes(48, 2);
        add(&mut b, 2, 0x1F_01FF, &WORLD).unwrap();
        add(&mut b, 2, 0x12_0089, &WORLD).unwrap();
        assert_eq!(u16::from_le_bytes([b[4], b[5]]), 2, "AceCount");
        assert_eq!(&b[8..12], &[0, 0, 20, 0], "type, flags, size");
        assert_eq!(u32::from_le_bytes(b[12..16].try_into().unwrap()), 0x1F_01FF);
        assert_eq!(&b[16..28], &WORLD);
        assert_eq!(u32::from_le_bytes(b[32..36].try_into().unwrap()), 0x12_0089);
        assert_eq!(add(&mut b, 2, 1, &WORLD), Err(Error::AllottedSpaceExceeded));
        // A partial fit is refused too.
        let mut c = acl_bytes(24, 2);
        assert_eq!(add(&mut c, 2, 1, &WORLD), Err(Error::AllottedSpaceExceeded));
    }

    #[test]
    fn a_descriptor_is_valid_when_its_parts_are() {
        let mut b = acl_bytes(48, 2);
        add(&mut b, 2, 1, &WORLD).unwrap();
        let mut bad = b.clone();
        bad[10] = 200;
        let mut old = b.clone();
        old[0] = 1;
        let (good, bad, old) = (|i: usize| b[i], |i: usize| bad[i], |i: usize| old[i]);
        fn acl(at: &dyn Fn(usize) -> u8) -> secdesc::Acl<'_> {
            secdesc::Acl { at }
        }
        let none = || Parts { owner: None, group: None, sacl: None, dacl: None };
        assert!(valid_descriptor(1, &none()));
        assert!(!valid_descriptor(2, &none()));
        let world = Some(header_of(&WORLD));
        assert!(valid_descriptor(1, &Parts { owner: world, group: world, sacl: None, dacl: Some(acl(&good)) }));
        assert!(!valid_descriptor(1, &Parts { dacl: Some(acl(&bad)), ..none() }), "an entry runs past the ACL");
        assert!(!valid_descriptor(1, &Parts { sacl: Some(acl(&old)), ..none() }), "ACL revision 1");
        assert!(!valid_descriptor(1, &Parts { group: Some([9, 1, 0, 0, 0, 0, 0, 5]), ..none() }));
    }

    #[test]
    fn the_acl_revision_rises_to_the_entrys() {
        let mut b = acl_bytes(64, 2);
        add(&mut b, 4, 1, &WORLD).unwrap();
        assert_eq!(b[0], 4);
        add(&mut b, 2, 1, &WORLD).unwrap();
        assert_eq!(b[0], 4, "never lowered");
        assert_eq!(add(&mut b, 5, 1, &WORLD), Err(Error::RevisionMismatch));
        assert_eq!(add(&mut b, 1, 1, &WORLD), Err(Error::RevisionMismatch));
    }

    #[test]
    fn bad_sids_and_malformed_acls_are_refused() {
        let mut b = acl_bytes(64, 2);
        let mut bad = WORLD;
        bad[0] = 2;
        assert_eq!(add(&mut b, 2, 1, &bad), Err(Error::InvalidSid));
        // An entry whose size runs past AclSize.
        let mut m = acl_bytes(32, 2);
        m[4] = 1;
        m[8..12].copy_from_slice(&[0, 0, 40, 0]);
        assert_eq!(add(&mut m, 2, 1, &WORLD), Err(Error::InvalidAcl));
        // An entry shorter than its header.
        m[8..12].copy_from_slice(&[0, 0, 2, 0]);
        assert_eq!(add(&mut m, 2, 1, &WORLD), Err(Error::InvalidAcl));
        // A full ACL with no free byte.
        let mut f = acl_bytes(28, 2);
        add(&mut f, 2, 1, &WORLD).unwrap();
        let read = |i: usize| f[i];
        assert_eq!(first_free(&read), Ok(None));
    }
}
