//! The absolute security descriptor and ACL editors behind kernelbase's
//! `InitializeSecurityDescriptor`, `SetSecurityDescriptorDacl`,
//! `SetSecurityDescriptorOwner`, `SetSecurityDescriptorGroup`,
//! `InitializeAcl` and `AddAccessAllowedAce` (M11, D880). The caller reads
//! and writes guest memory; this module only decides.
//!
//! Learn gives the layouts (`winnt.h`), the parameters and the error codes
//! each function names. Inferred, not observed on Windows (D880 labels
//! each): the order of the checks, and which status each refusal is when
//! Learn lists several.

use nt_types::abi::{AccessAllowedAce, AceHeader, Acl, Plain, SecurityDescriptor};

/// `SECURITY_DESCRIPTOR_REVISION`.
pub const SD_REVISION: u32 = 1;
/// `MIN_ACL_REVISION` (`ACL_REVISION`) and `MAX_ACL_REVISION`
/// (`ACL_REVISION_DS`).
pub const MIN_ACL_REVISION: u32 = 2;
pub const MAX_ACL_REVISION: u32 = 4;
/// The largest ACL `RtlCreateAcl` makes (phnt): the last multiple of 4 that
/// `AclSize`, a `WORD`, holds.
pub const MAX_ACL_SIZE: u32 = 0xFFFC;
/// `ACCESS_ALLOWED_ACE_TYPE`.
pub const ACCESS_ALLOWED_ACE_TYPE: u8 = 0;

/// `SECURITY_DESCRIPTOR_CONTROL` bits (`winnt.h`).
pub const SE_OWNER_DEFAULTED: u16 = 0x0001;
pub const SE_GROUP_DEFAULTED: u16 = 0x0002;
pub const SE_DACL_PRESENT: u16 = 0x0004;
pub const SE_DACL_DEFAULTED: u16 = 0x0008;
pub const SE_SACL_PRESENT: u16 = 0x0010;
pub const SE_SACL_DEFAULTED: u16 = 0x0020;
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

    /// The NTSTATUS (`ntstatus.h`).
    pub const fn status(self) -> u32 {
        match self {
            Error::BufferTooSmall => 0xC000_0023,
            Error::InvalidParameter => 0xC000_000D,
            Error::UnknownRevision => 0xC000_0058,
            Error::RevisionMismatch => 0xC000_0059,
            Error::InvalidSecurityDescr => 0xC000_0079,
            Error::InvalidAcl => 0xC000_0077,
            Error::InvalidSid => 0xC000_0078,
            Error::AllottedSpaceExceeded => 0xC000_0099,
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
    /// `RtlSetSaclSecurityDescriptor`: as [`Part::Dacl`] and
    /// [`Part::NoDacl`], for the system ACL (D1273).
    Sacl,
    NoSacl,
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
        Part::Sacl => {
            out.sacl = nt_types::narrow(value);
            out.control = flag(out.control | SE_SACL_PRESENT, SE_SACL_DEFAULTED);
        }
        Part::NoSacl => out.control &= !SE_SACL_PRESENT,
    }
    Ok(out)
}

/// `InitializeAcl`: the header of an empty ACL of `len` bytes. Fewer bytes
/// than the header is `ERROR_INSUFFICIENT_BUFFER`; a revision outside
/// `ACL_REVISION`..=`ACL_REVISION_DS` or a length above `MAX_ACL_SIZE` is
/// `ERROR_INVALID_PARAMETER` (Learn names the revisions and the
/// `DWORD`-aligned length; the errors are inferred). A length that is no
/// multiple of 4 is rounded down, as phnt has it of `RtlCreateAcl`: Windows'
/// `InitializeAcl` is taken to be the same function (inferred).
pub fn init_acl(len: u32, revision: u32) -> Result<Acl, Error> {
    if len < Acl::SIZE as u32 {
        return Err(Error::BufferTooSmall);
    }
    if !(MIN_ACL_REVISION..=MAX_ACL_REVISION).contains(&revision) || len > MAX_ACL_SIZE {
        return Err(Error::InvalidParameter);
    }
    Ok(Acl { acl_revision: revision as u8, acl_size: len as u16 & !3, ..Default::default() })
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
    let n = AccessAllowedAce::SIZE + crate::sid::length(sid_header[1]);
    let (offset, header) = append(acl, revision, n)?;
    let ace = AccessAllowedAce {
        header: AceHeader { ace_type: ACCESS_ALLOWED_ACE_TYPE, ace_flags: flags, ace_size: n as u16 },
        mask,
    };
    Ok(Added { offset, ace, header })
}

/// Where an entry of `size` bytes goes at the end of the ACL, and the ACL's
/// header once it is there: `add_allowed`'s checks for any entry (D1273).
pub fn append(acl: &dyn Fn(usize) -> u8, revision: u32, size: usize) -> Result<(usize, Acl), Error> {
    let header = Acl::read_from(&core::array::from_fn::<u8, { Acl::SIZE }, _>(acl)).unwrap_or_default();
    let acl_revision = u32::from(header.acl_revision);
    let valid = MIN_ACL_REVISION..=MAX_ACL_REVISION;
    if !valid.contains(&revision) || !valid.contains(&acl_revision) {
        return Err(Error::RevisionMismatch);
    }
    let offset = first_free(acl)?.ok_or(Error::AllottedSpaceExceeded)?;
    if offset + size > usize::from(header.acl_size) {
        return Err(Error::AllottedSpaceExceeded);
    }
    let header =
        Acl { acl_revision: revision.max(acl_revision) as u8, ace_count: header.ace_count.wrapping_add(1), ..header };
    Ok((offset, header))
}

// ---------------------------------------------------------------------------
// ntdll's ACL functions (D1273), over an ACL's bytes: its header's `AclSize`
// of them, or fewer when the caller's buffer is shorter.

/// ACE types (`winnt.h`).
pub const ACCESS_DENIED: u8 = 0x01;
pub const SYSTEM_AUDIT: u8 = 0x02;
pub const SYSTEM_ALARM: u8 = 0x03;
pub const ALLOWED_COMPOUND: u8 = 0x04;
pub const ALLOWED_OBJECT: u8 = 0x05;
pub const DENIED_OBJECT: u8 = 0x06;
pub const AUDIT_OBJECT: u8 = 0x07;
pub const AUDIT_CALLBACK: u8 = 0x0D;
pub const ALARM_CALLBACK: u8 = 0x0E;
pub const AUDIT_CALLBACK_OBJECT: u8 = 0x0F;
pub const ALARM_CALLBACK_OBJECT: u8 = 0x10;
pub const MANDATORY_LABEL: u8 = 0x11;
pub const RESOURCE_ATTRIBUTE: u8 = 0x12;
pub const SCOPED_POLICY_ID: u8 = 0x13;
pub const TRUST_LABEL: u8 = 0x14;
pub const ACCESS_FILTER: u8 = 0x15;
/// `VALID_INHERIT_FLAGS`, `CRITICAL_ACE_FLAG`,
/// `TRUST_PROTECTED_FILTER_ACE_FLAG`, `SUCCESSFUL_ACCESS_ACE_FLAG`,
/// `FAILED_ACCESS_ACE_FLAG`.
pub const INHERIT_FLAGS: u32 = 0x1F;
pub const CRITICAL: u32 = 0x20;
pub const TRUST_PROTECTED_FILTER: u32 = 0x40;
pub const AUDIT_SUCCESS: u32 = 0x40;
pub const AUDIT_FAILURE: u32 = 0x80;
/// `ACE_OBJECT_TYPE_PRESENT`, `ACE_INHERITED_OBJECT_TYPE_PRESENT`.
pub const OBJECT_TYPE_PRESENT: u32 = 1;
pub const INHERITED_OBJECT_TYPE_PRESENT: u32 = 2;
/// `COMPOUND_ACE_IMPERSONATION`, and `ACL_REVISION3`, the first revision
/// with compound entries.
pub const COMPOUND_IMPERSONATION: u8 = 1;
pub const ACL_REVISION3: u32 = 3;
/// `SYSTEM_MANDATORY_LABEL_VALID_MASK`, `SYSTEM_ACCESS_FILTER_VALID_MASK`.
pub const LABEL_MASK: u32 = 7;
pub const FILTER_MASK: u32 = 0x00FF_FFFF;

/// Is `ty` one of the object entry types, whose mask a flags word and up to
/// two GUIDs follow?
pub const fn is_object(ty: u8) -> bool {
    matches!(ty, 0x05..=0x08 | 0x0B | 0x0C | AUDIT_CALLBACK_OBJECT | ALARM_CALLBACK_OBJECT)
}

/// The type of the entry that says what one of the object type `ty` does,
/// without its GUIDs.
pub const fn plain_type(ty: u8) -> u8 {
    match ty {
        0x05..=0x08 => ty - 5,
        0x0B | 0x0C | AUDIT_CALLBACK_OBJECT | ALARM_CALLBACK_OBJECT => ty - 2,
        _ => ty,
    }
}

/// Where the SID of the entry `ace` (its bytes, header included) starts;
/// `None` for a type `winnt.h` does not define or an entry too short to
/// say. A compound entry's first SID is the server's.
pub fn sid_offset(ace: &[u8]) -> Option<usize> {
    match *ace.first()? {
        ty if is_object(ty) => {
            let flags = u32::from_le_bytes(*ace.get(8..12)?.first_chunk()?);
            Some(12 + 16 * (flags & (OBJECT_TYPE_PRESENT | INHERITED_OBJECT_TYPE_PRESENT)).count_ones() as usize)
        }
        ALLOWED_COMPOUND => Some(12),
        0x00..=0x03 | 0x09..=ACCESS_FILTER => Some(8),
        _ => None,
    }
}

/// The SID of the entry `ace`, when it has one that is valid and fits.
pub fn sid_of(ace: &[u8]) -> Option<&[u8]> {
    crate::sid::first(ace.get(sid_offset(ace)?..)?)
}

/// The header of the ACL in `acl`, when `acl` holds one.
pub fn header(acl: &[u8]) -> Option<Acl> {
    Acl::read_from(acl).filter(|h| usize::from(h.acl_size) >= Acl::SIZE && usize::from(h.acl_size) <= acl.len())
}

/// The entries of the ACL `acl`, as their (offset, bytes) in order. The
/// walk ends early, after an `Err`, at an entry shorter than its header or
/// running past `AclSize`.
pub fn entries(acl: &[u8]) -> impl Iterator<Item = Result<(usize, &[u8]), Error>> + Clone {
    let h = header(acl).unwrap_or_default();
    let acl = &acl[..usize::from(h.acl_size)];
    let mut at = Acl::SIZE;
    let mut left = h.ace_count;
    core::iter::from_fn(move || {
        left = left.checked_sub(1)?;
        let ace = (|| {
            let size = usize::from(AceHeader::read_from(acl.get(at..)?)?.ace_size);
            if size < AceHeader::SIZE { None } else { acl.get(at..at + size) }
        })();
        let Some(ace) = ace else {
            left = 0;
            return Some(Err(Error::InvalidAcl));
        };
        at += ace.len();
        Some(Ok((at - ace.len(), ace)))
    })
}

/// [`entries`] of a list that is read while it is walked (D1429): `ace(offset)`
/// answers the header of the entry there, and is asked once for each. The entries
/// are their (offset, header) in the list whose own header is `head`.
pub fn places(
    head: Acl,
    mut ace: impl FnMut(usize) -> AceHeader,
) -> impl Iterator<Item = Result<(usize, AceHeader), Error>> {
    let end = usize::from(head.acl_size);
    let mut at = Acl::SIZE;
    let mut left = if end < Acl::SIZE { 0 } else { head.ace_count };
    core::iter::from_fn(move || {
        left = left.checked_sub(1)?;
        let found = (at + AceHeader::SIZE <= end).then(|| ace(at));
        let Some(header) =
            found.filter(|h| usize::from(h.ace_size) >= AceHeader::SIZE && at + usize::from(h.ace_size) <= end)
        else {
            left = 0;
            return Some(Err(Error::InvalidAcl));
        };
        let from = at;
        at += usize::from(header.ace_size);
        Some(Ok((from, header)))
    })
}

/// Where `RtlGetAce` finds entry `index` of the list whose header is `head`, and
/// whether it is one: it goes by the `size(offset)` of the entries before it, whatever
/// they are, and refuses only what starts at the list's end or behind it (run A41,
/// D1429). `None` when the header does not count so many.
pub fn nth(head: Acl, index: u32, mut size: impl FnMut(usize) -> u16) -> Option<(usize, bool)> {
    if index >= head.ace_count.into() {
        return None;
    }
    let mut at = Acl::SIZE;
    for _ in 0..index {
        if at >= head.acl_size.into() {
            break;
        }
        at += usize::from(size(at));
    }
    Some((at, at < head.acl_size.into()))
}

/// Where the entries end that `RtlFirstFreeAce` walks as [`nth`] does: `None` for a
/// list that counts one at its end or behind it, whatever the last one's end is (run
/// A42).
pub fn free(head: Acl, mut size: impl FnMut(usize) -> u16) -> Option<usize> {
    let mut at = Acl::SIZE;
    for _ in 0..head.ace_count {
        if at >= head.acl_size.into() {
            return None;
        }
        at += usize::from(size(at));
    }
    Some(at)
}

/// The bytes the ACL's header and entries take; `None` when an entry is
/// malformed.
pub fn used(acl: &[u8]) -> Option<usize> {
    header(acl)?;
    entries(acl).try_fold(Acl::SIZE, |_, e| e.ok().map(|(at, ace)| at + ace.len()))
}

/// `RtlOwnerAcesPresent`: does an entry of the ACL name `OWNER RIGHTS`
/// (S-1-3-4), which takes the owner's place in an access check? An entry only
/// for inheritance takes no part in it, so it does not count (inferred, as is
/// that this is phnt's "owner flag").
pub fn has_owner_rights(acl: &[u8]) -> bool {
    use crate::access::{INHERIT_ONLY, OWNER_RIGHTS};
    entries(acl).flatten().any(|(_, ace)| ace[1] & INHERIT_ONLY == 0 && sid_of(ace) == Some(&OWNER_RIGHTS))
}

/// `RtlValidAcl` (Learn's `IsValidAcl`: the revision and that the entries
/// match the count and size). Inferred from the layouts: sizes are
/// multiples of 4, and an entry of a type `winnt.h` defines holds a whole
/// valid SID (a compound entry two).
pub fn valid(acl: &[u8]) -> bool {
    let Some(h) = header(acl) else { return false };
    if !(MIN_ACL_REVISION..=MAX_ACL_REVISION).contains(&u32::from(h.acl_revision)) || h.acl_size % 4 != 0 {
        return false;
    }
    entries(acl).all(|e| {
        let Ok((_, ace)) = e else { return false };
        let sids = match sid_offset(ace) {
            None => return ace.len() % 4 == 0 && ace[0] > ACCESS_FILTER,
            Some(at) => at,
        };
        let Some(sid) = sid_of(ace) else { return false };
        let client = ace[0] != ALLOWED_COMPOUND || crate::sid::first(&ace[sids + sid.len()..]).is_some();
        ace.len() % 4 == 0 && client
    })
}

/// An entry to write: its type, flags and rights, the bytes between them
/// and the SID, the SID, and what follows it.
#[derive(Clone, Copy, Debug)]
pub struct Ace<'a> {
    ty: u8,
    flags: u8,
    mask: u32,
    middle: ([u8; 36], usize),
    sid: &'a [u8],
    tail: &'a [u8],
}

impl<'a> Ace<'a> {
    /// `ACCESS_ALLOWED_ACE` and the types of its shape.
    pub fn plain(ty: u8, flags: u8, mask: u32, sid: &'a [u8]) -> Ace<'a> {
        Ace { ty, flags, mask, middle: ([0; 36], 0), sid, tail: &[] }
    }

    /// The entry with `tail` after its SID: a condition, a claim, a
    /// compound entry's client SID.
    pub fn with_tail(self, tail: &'a [u8]) -> Ace<'a> {
        Ace { tail, ..self }
    }

    /// `ACCESS_ALLOWED_OBJECT_ACE` and the types of its shape: only the
    /// GUIDs given are stored, their flags say which.
    pub fn object(
        ty: u8,
        flags: u8,
        mask: u32,
        object: Option<&[u8; 16]>,
        inherited: Option<&[u8; 16]>,
        sid: &'a [u8],
    ) -> Ace<'a> {
        let mut m = [0u8; 36];
        let mut n = 4;
        for (guid, bit) in [(object, OBJECT_TYPE_PRESENT as u8), (inherited, INHERITED_OBJECT_TYPE_PRESENT as u8)] {
            if let Some(g) = guid {
                m[0] |= bit;
                m[n..n + 16].copy_from_slice(g);
                n += 16;
            }
        }
        Ace { middle: (m, n), ..Ace::plain(ty, flags, mask, sid) }
    }

    /// The compound entry `RtlAddCompoundAce` makes: its kind, a reserved
    /// word, the server's SID and the client's.
    pub fn compound(kind: u8, mask: u32, server: &'a [u8], client: &'a [u8]) -> Ace<'a> {
        let mut m = [0u8; 36];
        m[0] = kind;
        Ace { middle: (m, 4), ..Ace::plain(ALLOWED_COMPOUND, 0, mask, server) }.with_tail(client)
    }

    /// `AceSize`: a multiple of 4.
    pub fn size(&self) -> usize {
        (AccessAllowedAce::SIZE + self.middle.1 + self.sid.len() + self.tail.len()).next_multiple_of(4)
    }

    /// Write the entry through `put(offset, bytes)` from offset 0. One
    /// whose size does not fit `AceSize` is `InvalidParameter`.
    pub fn write(&self, put: &mut dyn FnMut(usize, &[u8])) -> Result<usize, Error> {
        let size = self.size();
        let ace_size = u16::try_from(size).map_err(|_| Error::InvalidParameter)?;
        let head = AccessAllowedAce {
            header: AceHeader { ace_type: self.ty, ace_flags: self.flags, ace_size },
            mask: self.mask,
        };
        let mut b = [0u8; AccessAllowedAce::SIZE];
        head.write_to(&mut b);
        let mut at = 0;
        for part in [&b[..], &self.middle.0[..self.middle.1], self.sid, self.tail] {
            put(at, part);
            at += part.len();
        }
        put(at, &[0u8; 3][..size - at]);
        Ok(size)
    }
}

/// The flags an entry-adding function may be given besides the inheritance
/// ones: another is `STATUS_INVALID_PARAMETER` (inferred).
pub fn check_flags(flags: u32, extra: u32) -> Result<u8, Error> {
    if flags & !(INHERIT_FLAGS | extra) != 0 { Err(Error::InvalidParameter) } else { Ok(flags as u8) }
}

/// Append `ace` to the ACL `acl` reads through `put(offset in the ACL,
/// bytes)`, the header last. The refusals are [`add_allowed`]'s.
pub fn add(
    acl: &dyn Fn(usize) -> u8,
    revision: u32,
    ace: &Ace,
    put: &mut dyn FnMut(usize, &[u8]),
) -> Result<(), Error> {
    let (offset, header) = append(acl, revision, ace.size())?;
    ace.write(&mut |o, b| put(offset + o, b))?;
    let mut h = [0u8; Acl::SIZE];
    header.write_to(&mut h);
    put(0, &h);
    Ok(())
}

/// Where `RtlAddAce` puts a list of entries: `tail` (offset, length) moves
/// up by the list's length, the list goes at `tail.0`, then `header`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Insert {
    pub tail: (usize, usize),
    pub header: Acl,
}

/// `RtlAddAce` (Learn): the entries of `list` before entry `index`, or
/// after the last one when there is no such entry (`MAXULONG`). A malformed
/// ACL or list, or an unknown revision, is `STATUS_INVALID_PARAMETER`, no
/// room `STATUS_BUFFER_TOO_SMALL` (Learn).
pub fn insert(acl: &[u8], revision: u32, index: u32, list: &[u8]) -> Result<Insert, Error> {
    let bad = Error::InvalidParameter;
    let h = header(acl).filter(|_| valid(acl)).ok_or(bad)?;
    if !(MIN_ACL_REVISION..=MAX_ACL_REVISION).contains(&revision) {
        return Err(bad);
    }
    let end = used(acl).ok_or(bad)?;
    let (mut at, mut added) = (0, 0u16);
    while at < list.len() {
        let size = usize::from(list.get(at..).and_then(AceHeader::read_from).ok_or(bad)?.ace_size);
        if size < AceHeader::SIZE || at + size > list.len() {
            return Err(bad);
        }
        at += size;
        added = added.checked_add(1).ok_or(bad)?;
    }
    if end + list.len() > usize::from(h.acl_size) {
        return Err(Error::BufferTooSmall);
    }
    let from = entries(acl).nth(index as usize).and_then(Result::ok).map_or(end, |(at, _)| at);
    let acl_revision = revision.max(u32::from(h.acl_revision)) as u8;
    let ace_count = h.ace_count.checked_add(added).ok_or(bad)?;
    Ok(Insert { tail: (from, end - from), header: Acl { acl_revision, ace_count, ..h } })
}

/// `RtlDeleteAce`: the (offset, length) of entry `index` and the end of the
/// used bytes. A malformed ACL or an entry it does not have is
/// `STATUS_INVALID_PARAMETER`.
pub fn delete(acl: &[u8], index: u32) -> Result<((usize, usize), usize), Error> {
    let end = used(acl).filter(|_| valid(acl)).ok_or(Error::InvalidParameter)?;
    let (at, ace) = entries(acl).nth(index as usize).ok_or(Error::InvalidParameter)??;
    Ok(((at, ace.len()), end))
}

/// `RtlFirstFreeAce`: the offset after the last entry, `AclSize` when the
/// ACL is full (Learn's `FindFirstFreeAce`); `None` for a malformed one.
pub fn free_offset(acl: &[u8]) -> Option<usize> {
    let end = used(acl)?;
    // An entry count that ends exactly at the size is a full ACL.
    (end <= usize::from(header(acl)?.acl_size)).then_some(end)
}

#[cfg(test)]
mod tests {
    use super::*;

    extern crate std;
    use std::vec::Vec;

    /// S-1-1-0 (Everyone).
    const WORLD: [u8; 12] = [1, 1, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0];

    /// The walk of a list that is read meanwhile finds what [`entries`] finds in its
    /// bytes, good or bad.
    #[test]
    fn places_are_those_of_the_entries() {
        let mut seed = 1u32;
        let mut next = || {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
            (seed >> 16) as usize
        };
        for _ in 0..20_000 {
            let mut b = [0u8; 96];
            let size = [96, 96, 96, 7, 60, 8][next() % 6];
            (b[0], b[2], b[4]) = (2, size as u8, (next() % 6) as u8);
            let mut at = 8;
            while at + 4 <= b.len() {
                let n = [4, 8, 20, 16, 3, 12, 28, 200][next() % 8];
                (b[at], b[at + 2]) = ((next() % 24) as u8, n as u8);
                at += n.max(1);
            }
            let whole: Vec<_> = entries(&b).map(|e| e.map(|(at, ace)| (at, ace[0], ace.len()))).collect();
            let walked = places(Acl::read_from(&b).unwrap(), |at| AceHeader::read_from(&b[at..]).unwrap());
            let walked: Vec<_> = walked.map(|e| e.map(|(at, h)| (at, h.ace_type, h.ace_size.into()))).collect();
            assert_eq!(whole, walked);
        }
    }

    /// Run A41's lists: 48 bytes, two entries, the second with `AceSize` 20 at 28.
    #[test]
    fn entries_are_found_by_their_sizes_alone() {
        for (first, places, end) in [
            (0u16, [(8, true), (8, true)], Some(8)),
            (2, [(8, true), (10, true)], Some(10)),
            (6, [(8, true), (14, true)], Some(14)),
            (20, [(8, true), (28, true)], Some(48)),
            (200, [(8, true), (208, false)], None),
        ] {
            let head = Acl { acl_revision: 2, acl_size: 48, ace_count: 2, ..Acl::default() };
            let size = |at| match at {
                8 => first,
                28 => 20,
                _ => 0,
            };
            for (i, place) in places.into_iter().enumerate() {
                assert_eq!(nth(head, i as u32, size), Some(place), "{first}");
            }
            assert_eq!((nth(head, 2, size), free(head, size)), (None, end), "{first}");
            let one = Acl { ace_count: 1, ..head };
            assert_eq!(free(one, size), Some(8 + usize::from(first)), "{first}");
        }
    }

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
        // The size stored is a multiple of 4, so that the ACL is valid
        // (phnt's `RtlCreateAcl`; D1274).
        let a = init_acl(63, 2).unwrap();
        assert_eq!(a.acl_size, 60);
        let mut b = std::vec![0u8; 63];
        a.write_to(&mut b);
        assert!(valid(&b));
        assert_eq!(init_acl(0xFFFC, 2).unwrap().acl_size, 0xFFFC);
        assert_eq!(init_acl(0xFFFD, 2), Err(Error::InvalidParameter));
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
    fn owner_rights_count_only_where_they_apply() {
        const OWNER: [u8; 12] = [1, 1, 0, 0, 0, 0, 0, 3, 4, 0, 0, 0];
        let with = |flags: u8, sid: &[u8]| {
            let mut b = acl_bytes(64, 2);
            add(&mut b, 2, 1, &WORLD).unwrap();
            add(&mut b, 2, 1, sid).unwrap();
            // The second entry's `AceFlags`.
            b[8 + 20 + 1] = flags;
            b
        };
        assert!(has_owner_rights(&with(0, &OWNER)));
        assert!(has_owner_rights(&with(3, &OWNER)));
        assert!(!has_owner_rights(&with(INHERIT_ONLY_FLAG, &OWNER)));
        assert!(!has_owner_rights(&with(0, &WORLD)));
        assert!(!has_owner_rights(&acl_bytes(64, 2)));
        assert!(!has_owner_rights(&[]));
        // An entry that is cut off has no SID.
        assert!(!has_owner_rights(&with(0, &OWNER)[..40]));
    }

    /// `INHERIT_ONLY_ACE`.
    const INHERIT_ONLY_FLAG: u8 = 8;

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

    fn sid_bytes(authority: u8, subs: &[u32]) -> Vec<u8> {
        let (b, n) = crate::sid::encode([0, 0, 0, 0, 0, authority], subs);
        b[..n].to_vec()
    }

    fn add_ace(b: &mut [u8], revision: u32, ace: &Ace) -> Result<(), Error> {
        let old = b.to_vec();
        super::add(&|i| old[i], revision, ace, &mut |o, x| b[o..o + x.len()].copy_from_slice(x))
    }

    const G1: [u8; 16] = [0x11; 16];
    const G2: [u8; 16] = [0x22; 16];

    #[test]
    fn every_entry_shape_is_written_and_valid() {
        let mut b = acl_bytes(400, 2);
        let user = sid_bytes(5, &[21, 7]);
        add_ace(&mut b, 2, &Ace::plain(ACCESS_DENIED, 3, 0x10, &WORLD)).unwrap();
        add_ace(&mut b, 4, &Ace::object(ALLOWED_OBJECT, 0, 1, Some(&G1), None, &WORLD)).unwrap();
        add_ace(&mut b, 4, &Ace::object(DENIED_OBJECT, 0, 1, None, Some(&G2), &user)).unwrap();
        add_ace(&mut b, 4, &Ace::object(AUDIT_OBJECT, 0x40, 1, Some(&G1), Some(&G2), &user)).unwrap();
        add_ace(&mut b, 3, &Ace::compound(COMPOUND_IMPERSONATION, 5, &WORLD, &user)).unwrap();
        add_ace(&mut b, 2, &Ace::plain(ACCESS_FILTER, 0, 1, &WORLD).with_tail(b"artxa")).unwrap();
        assert!(valid(&b));
        assert_eq!(b[0], 4, "the revision rose");
        let all: Vec<_> = entries(&b).map(|e| e.unwrap()).collect();
        assert_eq!(all.iter().map(|(_, a)| a.len()).collect::<Vec<_>>(), [20, 40, 44, 60, 40, 28]);
        assert_eq!(all.iter().map(|(_, a)| sid_offset(a)).collect::<Vec<_>>(), [8, 28, 28, 44, 12, 8].map(Some));
        assert_eq!(sid_of(all[3].1), Some(&user[..]));
        assert_eq!((all[2].1[8], &all[2].1[12..28]), (2, &G2[..]));
        assert_eq!(&all[4].1[24..], &user[..], "the client's SID after the server's");
        assert_eq!(&all[5].1[20..], b"artxa\0\0\0");
        assert_eq!(used(&b), Some(8 + 232));
        assert_eq!(free_offset(&b), Some(240));
        // A compound entry without its client SID, and a cut SID.
        let mut c = b.clone();
        c[all[4].0 + 25] = 9;
        assert!(!valid(&c));
        c = b.clone();
        c[all[0].0 + 9] = 4;
        assert!(!valid(&c));
        // An unknown type is not looked into.
        c[all[0].0] = 0x30;
        assert!(valid(&c));
    }

    #[test]
    fn malformed_acls_are_not_valid() {
        assert!(!valid(&[]));
        assert!(!valid(&[2, 0, 4, 0, 0, 0, 0, 0]));
        assert!(valid(&[2, 0, 8, 0, 0, 0, 0, 0]));
        assert!(!valid(&[2, 0, 8, 0, 1, 0, 0, 0]), "an entry it has no room for");
        assert!(!valid(&[1, 0, 8, 0, 0, 0, 0, 0]));
        assert!(!valid(&[5, 0, 8, 0, 0, 0, 0, 0]));
        assert!(!valid(&[2, 0, 12, 0, 0, 0, 0, 0]), "a buffer shorter than AclSize");
        assert_eq!(free_offset(&[2, 0, 8, 0, 0, 0, 0, 0]), Some(8), "full");
        assert_eq!(free_offset(&[2, 0, 8, 0, 1, 0, 0, 0]), None);
        let mut zero = acl_bytes(32, 2);
        zero[4] = 1;
        assert!(!valid(&zero), "an entry of size 0");
    }

    #[test]
    fn entries_are_inserted_and_deleted() {
        let mut b = acl_bytes(8 + 3 * 20, 2);
        add_ace(&mut b, 2, &Ace::plain(0, 0, 1, &WORLD)).unwrap();
        let mut list = std::vec![0u8; 20];
        Ace::plain(1, 0, 2, &WORLD).write(&mut |o, x| list[o..o + x.len()].copy_from_slice(x)).unwrap();
        let i = insert(&b, 2, 0, &list).unwrap();
        assert_eq!((i.tail, i.header.ace_count), ((8, 20), 2));
        assert_eq!(insert(&b, 3, u32::MAX, &list).unwrap().tail, (28, 0));
        assert_eq!(insert(&b, 3, 1, &list).unwrap().header.acl_revision, 3);
        let two = [&list[..], &list[..]].concat();
        assert_eq!(insert(&b, 2, 0, &two).unwrap().header.ace_count, 3);
        let three = [&two[..], &list[..]].concat();
        assert_eq!(insert(&b, 2, 0, &three), Err(Error::BufferTooSmall));
        assert_eq!(insert(&b, 2, 0, &list[..19]), Err(Error::InvalidParameter));
        assert_eq!(insert(&b, 2, 0, &[0; 8]), Err(Error::InvalidParameter), "entries of size 0");
        assert_eq!(insert(&b, 5, 0, &list), Err(Error::InvalidParameter));
        assert_eq!(delete(&b, 0), Ok(((8, 20), 28)));
        assert_eq!(delete(&b, 1), Err(Error::InvalidParameter));
        assert_eq!(delete(&[2, 0, 8, 0, 1, 0, 0, 0], 0), Err(Error::InvalidParameter));
        assert_eq!((check_flags(0x1F, 0), check_flags(0x40, 0)), (Ok(0x1F), Err(Error::InvalidParameter)));
    }

    #[test]
    fn a_sacl_is_set_as_a_dacl_is() {
        let sd = init_security_descriptor(1).unwrap();
        let sd = set_part(sd, Part::Sacl, 0x1000, true).unwrap();
        assert_eq!((sd.control, sd.sacl), (SE_SACL_PRESENT | SE_SACL_DEFAULTED, 0x1000));
        assert_eq!(set_part(sd, Part::NoSacl, 0, false).unwrap().control, SE_SACL_DEFAULTED);
        assert_eq!((Error::InvalidAcl.status(), Error::UnknownRevision.status()), (0xC000_0077, 0xC000_0058));
    }
}
