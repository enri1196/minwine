//! Security descriptors by their parts (D1163): what ntdll's descriptor
//! functions read, check, select and write. A caller reads an absolute or a
//! self-relative descriptor into [`Parts`]; every result is written in the
//! self-relative form.

use nt_types::NtStatus;
use nt_types::abi::Plain;
use nt_types::abi::SecurityDescriptorRelative as Header;

use crate::acl::{self, Error, SE_DACL_DEFAULTED, SE_DACL_PRESENT, SE_GROUP_DEFAULTED, SE_OWNER_DEFAULTED};
use crate::acl::{SE_SACL_DEFAULTED, SE_SACL_PRESENT};
use crate::sid;

/// The control bits (`winnt.h`) that are not a component's presence or
/// default.
pub const SE_DACL_AUTO_INHERIT_REQ: u16 = 0x0100;
pub const SE_SACL_AUTO_INHERIT_REQ: u16 = 0x0200;
pub const SE_DACL_AUTO_INHERITED: u16 = 0x0400;
pub const SE_SACL_AUTO_INHERITED: u16 = 0x0800;
pub const SE_DACL_PROTECTED: u16 = 0x1000;
pub const SE_SACL_PROTECTED: u16 = 0x2000;
pub const SE_RM_CONTROL_VALID: u16 = 0x4000;
pub const SE_SELF_RELATIVE: u16 = 0x8000;
/// The bits `SetSecurityDescriptorControl` may change (Learn): the six
/// inheritance bits.
pub const SETTABLE: u16 = 0x3F00;

/// `SECURITY_INFORMATION` (`winnt.h`).
pub const OWNER: u32 = 0x001;
pub const GROUP: u32 = 0x002;
pub const DACL: u32 = 0x004;
pub const SACL: u32 = 0x008;
pub const LABEL: u32 = 0x010;
pub const ATTRIBUTE: u32 = 0x020;
pub const SCOPE: u32 = 0x040;
pub const TRUST_LABEL: u32 = 0x080;
pub const ACCESS_FILTER: u32 = 0x100;
/// The parts kept in the system ACL, and all of them.
pub const ANY_SACL: u32 = SACL | LABEL | ATTRIBUTE | SCOPE | TRUST_LABEL | ACCESS_FILTER;
pub const BACKUP: u32 = 0x1_0000;

/// A descriptor's components. An ACL present in `control` but `None` is a
/// NULL one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Parts<'a> {
    pub control: u16,
    /// The resource manager's control byte (`Sbz1`).
    pub rm: u8,
    pub owner: Option<&'a [u8]>,
    pub group: Option<&'a [u8]>,
    pub sacl: Option<&'a [u8]>,
    pub dacl: Option<&'a [u8]>,
}

/// A size rounded up to the 4 bytes components are aligned to.
const fn aligned(n: usize) -> usize {
    n.next_multiple_of(4)
}

impl<'a> Parts<'a> {
    /// The parts of the self-relative descriptor in `b`; `None` when its
    /// header, or a component it names, is not whole in `b`, or a SID or ACL
    /// is not valid.
    pub fn of_relative(b: &'a [u8]) -> Option<Parts<'a>> {
        let h = Header::read_from(b)?;
        if h.control & SE_SELF_RELATIVE == 0 {
            return None;
        }
        let part = |offset: u32| -> Option<Option<&'a [u8]>> {
            match offset {
                0 => Some(None),
                _ if !offset.is_multiple_of(4) || (offset as usize) < Header::SIZE => None,
                _ => b.get(offset as usize..).map(Some),
            }
        };
        let sid = |offset| part(offset)?.map_or(Some(None), |b| sid::first(b).map(Some));
        let list = |offset, present| match part(offset)? {
            Some(b) if h.control & present != 0 => b.get(..acl::header(b)?.acl_size.into()).map(Some),
            _ => Some(None),
        };
        Some(Parts {
            control: h.control,
            rm: h.sbz1,
            owner: sid(h.owner)?,
            group: sid(h.group)?,
            sacl: list(h.sacl, SE_SACL_PRESENT)?,
            dacl: list(h.dacl, SE_DACL_PRESENT)?,
        })
    }

    /// Are the components that are there valid? (`RtlValidSecurityDescriptor`)
    pub fn valid(&self) -> bool {
        [self.owner, self.group].into_iter().flatten().all(|s| sid::first(s).is_some())
            && [self.sacl, self.dacl].into_iter().flatten().all(acl::valid)
    }

    /// The bytes of the components, each rounded up to 4.
    pub fn length(&self) -> usize {
        [self.sacl, self.dacl, self.owner, self.group].into_iter().flatten().map(|p| aligned(p.len())).sum()
    }

    /// Write the self-relative form through `put(offset, bytes)`: the
    /// header, then the SACL, the DACL, the owner and the group. Returns its
    /// size.
    pub fn write(&self, put: &mut dyn FnMut(usize, &[u8])) -> usize {
        let mut at = Header::SIZE;
        let mut part = |p: Option<&[u8]>| {
            let Some(p) = p else { return 0 };
            let start = at;
            put(at, p);
            at += p.len();
            put(at, &[0u8; 3][..aligned(at) - at]);
            at = aligned(at);
            start as u32
        };
        let (sacl, dacl, owner, group) = (part(self.sacl), part(self.dacl), part(self.owner), part(self.group));
        put(0, &header(self.control, self.rm, [owner, group, sacl, dacl]));
        at
    }

    /// The parts `info` selects (`RtlQuerySecurityObject`), the system ACL's
    /// kinds of entries apart: [`select_sacl`] does those.
    pub fn select(&self, info: u32) -> Parts<'a> {
        let has = |bits| info & bits != 0;
        let mut control = self.control & SE_RM_CONTROL_VALID;
        let mut take = |on: bool, bits: u16| {
            if on {
                control |= self.control & bits;
            }
        };
        take(has(OWNER), SE_OWNER_DEFAULTED);
        take(has(GROUP), SE_GROUP_DEFAULTED);
        take(has(DACL), DACL_BITS);
        take(has(ANY_SACL), SACL_BITS);
        Parts {
            control,
            rm: self.rm,
            owner: self.owner.filter(|_| has(OWNER)),
            group: self.group.filter(|_| has(GROUP)),
            sacl: self.sacl.filter(|_| has(ANY_SACL)),
            dacl: self.dacl.filter(|_| has(DACL)),
        }
    }
}

/// The control bits that go with each ACL.
pub const DACL_BITS: u16 =
    SE_DACL_PRESENT | SE_DACL_DEFAULTED | SE_DACL_AUTO_INHERIT_REQ | SE_DACL_AUTO_INHERITED | SE_DACL_PROTECTED;
pub const SACL_BITS: u16 =
    SE_SACL_PRESENT | SE_SACL_DEFAULTED | SE_SACL_AUTO_INHERIT_REQ | SE_SACL_AUTO_INHERITED | SE_SACL_PROTECTED;

/// The bytes of a self-relative header with these component offsets (owner,
/// group, SACL, DACL).
pub fn header(control: u16, rm: u8, [owner, group, sacl, dacl]: [u32; 4]) -> [u8; Header::SIZE] {
    let h = Header { revision: 1, sbz1: rm, control: control | SE_SELF_RELATIVE, owner, group, sacl, dacl };
    let mut b = [0u8; Header::SIZE];
    h.write_to(&mut b);
    b
}

/// The `SECURITY_INFORMATION` bit that names a system ACL's entries of the
/// type `ty`; the audit and alarm types are `SACL_SECURITY_INFORMATION`'s.
pub const fn sacl_kind(ty: u8) -> u32 {
    match ty {
        acl::MANDATORY_LABEL => LABEL,
        acl::RESOURCE_ATTRIBUTE => ATTRIBUTE,
        acl::SCOPED_POLICY_ID => SCOPE,
        acl::TRUST_LABEL => TRUST_LABEL,
        acl::ACCESS_FILTER => ACCESS_FILTER,
        _ => SACL,
    }
}

/// `RtlValidRelativeSecurityDescriptor`: revision 1, self-relative, every
/// component whole and valid within the length, and those `required` names
/// there (an ACL by its present bit, which a NULL one has; inferred).
pub fn valid_relative(b: &[u8], required: u32) -> bool {
    let Some(p) = Parts::of_relative(b).filter(|p| b[0] == 1 && p.valid()) else { return false };
    let missing = |bit, there: bool| required & bit != 0 && !there;
    !(missing(OWNER, p.owner.is_some())
        || missing(GROUP, p.group.is_some())
        || missing(DACL, p.control & SE_DACL_PRESENT != 0)
        || missing(SACL, p.control & SE_SACL_PRESENT != 0))
}

/// `RtlSetControlSecurityDescriptor`: `control` with the bits `of_interest`
/// replaced by `bits`. Only [`SETTABLE`] ones, and only `bits` that are of
/// interest.
pub fn set_control(control: u16, of_interest: u16, bits: u16) -> Result<u16, Error> {
    if of_interest & !SETTABLE != 0 || bits & !of_interest != 0 {
        return Err(Error::InvalidParameter);
    }
    Ok(control & !of_interest | bits)
}

/// Is the sub-authority prefix of `old` that of `sid` (as many or more
/// sub-authorities, the same authority)? `RtlReplaceSidInSd`'s match.
pub fn has_prefix(sid: &[u8], old: &[u8]) -> bool {
    sid.len() >= old.len() && old.len() >= 8 && sid[2..8] == old[2..8] && sid[8..old.len()] == old[8..]
}

/// `RTL_ACE_DATA` (phnt): one entry of `RtlCreateAndSetSD`.
#[derive(Clone, Copy, Debug)]
pub struct AceData<'a> {
    pub ty: u8,
    pub inherit: u8,
    /// The audit entries' `SUCCESSFUL_ACCESS_ACE_FLAG` and
    /// `FAILED_ACCESS_ACE_FLAG`.
    pub flags: u8,
    pub mask: u32,
    pub sid: &'a [u8],
}

/// `RtlCreateAndSetSD`: a descriptor of an owner, a group and entries:
/// those of the allow and deny types make the DACL, the audit type's the
/// SACL (another type is `STATUS_INVALID_PARAMETER`; inferred). Each ACL is
/// there only when it has entries.
pub fn of_aces<'a>(
    entries: &mut dyn FnMut(u32) -> Option<AceData<'a>>,
    owner: Option<&[u8]>,
    group: Option<&[u8]>,
    put: &mut dyn FnMut(usize, &[u8]),
) -> Result<usize, NtStatus> {
    let status = |e: Error| NtStatus(e.status());
    let mut at = Header::SIZE;
    let mut offsets = [0u32; 2];
    let mut control = 0;
    for (list, present) in [(0, SE_SACL_PRESENT), (1, SE_DACL_PRESENT)] {
        let mut w = crate::object_security::Writer::new(at, put);
        for i in 0.. {
            let Some(e) = entries(i) else { break };
            let sacl = match e.ty {
                acl::ACCESS_ALLOWED_ACE_TYPE | acl::ACCESS_DENIED => false,
                acl::SYSTEM_AUDIT => true,
                _ => return Err(NtStatus::INVALID_PARAMETER),
            };
            let audit = if sacl { acl::AUDIT_SUCCESS | acl::AUDIT_FAILURE } else { 0 };
            let flags = acl::check_flags(u32::from(e.inherit | e.flags), audit).map_err(status)?;
            let sid = sid::first(e.sid).ok_or(NtStatus::INVALID_SID)?;
            if sacl == (list == 0) {
                w.ace(&acl::Ace::plain(e.ty, flags, e.mask, sid)).map_err(status)?;
            }
        }
        if w.count() != 0 {
            offsets[list] = at as u32;
            control |= present;
            at += w.finish().map_err(status)?;
        }
    }
    let mut sids = [0u32; 2];
    for (o, s) in sids.iter_mut().zip([owner, group]) {
        if let Some(s) = s {
            let s = sid::first(s).ok_or(NtStatus::INVALID_SID)?;
            put(at, s);
            *o = at as u32;
            at += s.len();
        }
    }
    put(0, &header(control, 0, [sids[0], sids[1], offsets[0], offsets[1]]));
    Ok(at)
}

/// The rights a holder needs to query (`READ_CONTROL`) or set (`WRITE_DAC`,
/// `WRITE_OWNER`) parts of a descriptor, and for the system ACL
/// (`ACCESS_SYSTEM_SECURITY`).
const READ_CONTROL: u32 = 0x0002_0000;
const WRITE_DAC: u32 = 0x0004_0000;
const WRITE_OWNER: u32 = 0x0008_0000;
const SYSTEM_SECURITY: u32 = 0x0100_0000;
/// `PROTECTED_DACL_SECURITY_INFORMATION` and its three relatives.
pub const PROTECTED_DACL: u32 = 0x8000_0000;
pub const PROTECTED_SACL: u32 = 0x4000_0000;
pub const UNPROTECTED_DACL: u32 = 0x2000_0000;
pub const UNPROTECTED_SACL: u32 = 0x1000_0000;

/// `QuerySecurityAccessMask`: what querying the parts `info` names takes, by
/// the table of Learn's `SECURITY_INFORMATION`. That table lacks the trust
/// label and the access filter: they are taken as the label (inferred).
pub const fn query_access(info: u32) -> u32 {
    let mut access = 0;
    if info & (OWNER | GROUP | DACL | LABEL | ATTRIBUTE | SCOPE | TRUST_LABEL | ACCESS_FILTER | BACKUP) != 0 {
        access |= READ_CONTROL;
    }
    if info & (SACL | BACKUP) != 0 {
        access |= SYSTEM_SECURITY;
    }
    access
}

/// `SetSecurityAccessMask`: what setting them takes, by the same table; the
/// trust label and the access filter are taken as the DACL (inferred).
pub const fn set_access(info: u32) -> u32 {
    let mut access = 0;
    if info & (OWNER | GROUP | LABEL | BACKUP) != 0 {
        access |= WRITE_OWNER;
    }
    if info & (DACL | ATTRIBUTE | PROTECTED_DACL | UNPROTECTED_DACL | TRUST_LABEL | ACCESS_FILTER | BACKUP) != 0 {
        access |= WRITE_DAC;
    }
    if info & (SACL | SCOPE | PROTECTED_SACL | UNPROTECTED_SACL | BACKUP) != 0 {
        access |= SYSTEM_SECURITY;
    }
    access
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use std::vec::Vec;

    fn sd(text: &str) -> Vec<u8> {
        let w: Vec<u16> = text.encode_utf16().collect();
        let mut b = Vec::new();
        for _ in 0..2 {
            let n = crate::sddl::convert(&|i| w[i], w.len(), &mut |o, x| {
                if o + x.len() <= b.len() {
                    b[o..o + x.len()].copy_from_slice(x);
                }
            })
            .unwrap();
            b.resize(n, 0);
        }
        b
    }

    fn written(p: &Parts) -> Vec<u8> {
        let mut b = std::vec![0xCCu8; p.write(&mut |_, _| {})];
        assert_eq!(p.write(&mut |o, x| b[o..o + x.len()].copy_from_slice(x)), b.len());
        b
    }

    #[test]
    fn a_descriptor_survives_its_parts() {
        let b = sd("O:SYG:BAD:P(A;;GA;;;WD)(D;OICI;GR;;;S-1-5-21-1-2)S:(AU;SA;GA;;;WD)");
        let p = Parts::of_relative(&b).unwrap();
        assert_eq!((p.owner, p.group), (Some(&sid::LOCAL_SYSTEM[..]), Some(&sid::BUILTIN_ADMINISTRATORS[..])));
        assert!(p.valid());
        let again = written(&p);
        assert_eq!(Parts::of_relative(&again), Some(Parts { control: p.control | SE_SELF_RELATIVE, ..p }));
        assert_eq!(again.len(), 20 + p.length());
        assert!(valid_relative(&again, OWNER | GROUP | DACL | SACL));
        assert!(!valid_relative(&again[..again.len() - 1], 0));
        for bad in [1usize, 5, 200] {
            let mut c = again.clone();
            c[4..8].copy_from_slice(&(bad as u32).to_le_bytes());
            assert!(!valid_relative(&c, 0), "owner offset {bad}");
        }
        assert!(!valid_relative(&[], 0));
        let mut absolute = again;
        absolute[3] &= 0x7F;
        assert!(!valid_relative(&absolute, 0));
    }

    #[test]
    fn required_parts_must_be_there() {
        let b = written(&Parts { owner: Some(&sid::EVERYONE), control: SE_DACL_PRESENT, ..Parts::default() });
        assert!(valid_relative(&b, 0) && valid_relative(&b, OWNER | DACL));
        assert!(!valid_relative(&b, GROUP) && !valid_relative(&b, SACL));
    }

    #[test]
    fn selections_take_their_control_bits() {
        let b = sd("O:SYG:BAD:PAI(A;;GA;;;WD)S:(AU;SA;GA;;;WD)");
        let p = Parts::of_relative(&b).unwrap();
        let d = p.select(DACL);
        assert_eq!((d.owner, d.sacl, d.dacl), (None, None, p.dacl));
        assert_eq!(d.control, SE_DACL_PRESENT | SE_DACL_PROTECTED | SE_DACL_AUTO_INHERITED);
        let o = p.select(OWNER | LABEL);
        assert_eq!((o.owner, o.dacl, o.sacl, o.control), (p.owner, None, p.sacl, SE_SACL_PRESENT));
        assert_eq!((sacl_kind(2), sacl_kind(0x11), sacl_kind(0x15)), (SACL, LABEL, ACCESS_FILTER));
    }

    #[test]
    fn only_inheritance_bits_are_settable() {
        assert_eq!(set_control(0x1004, 0x1400, 0x0400), Ok(0x0404));
        assert_eq!(set_control(0, 0x0004, 0), Err(Error::InvalidParameter));
        assert_eq!(set_control(0, 0x0400, 0x1000), Err(Error::InvalidParameter));
    }

    #[test]
    fn prefixes_match_whole_domains() {
        let of = |subs: &[u32]| {
            let (b, n) = sid::encode(sid::NT_AUTHORITY, subs);
            b[..n].to_vec()
        };
        assert!(has_prefix(&of(&[21, 1, 2, 3, 500]), &of(&[21, 1, 2, 3])));
        assert!(has_prefix(&of(&[21, 1]), &of(&[21, 1])));
        assert!(!has_prefix(&of(&[21, 1]), &of(&[21, 1, 2])));
        assert!(!has_prefix(&of(&[21, 9, 2]), &of(&[21, 1])));
    }

    #[test]
    fn ace_data_makes_both_lists() {
        let e = |ty, flags| AceData { ty, inherit: 3, flags, mask: 1, sid: &sid::EVERYONE };
        let all = [e(0, 0), e(2, 0x40), e(1, 0)];
        let run = |all: &[AceData<'static>], put: &mut dyn FnMut(usize, &[u8])| {
            of_aces(&mut |i| all.get(i as usize).copied(), Some(&sid::LOCAL_SYSTEM), None, put)
        };
        let mut b = std::vec![0u8; run(&all, &mut |_, _| {}).unwrap()];
        run(&all, &mut |o, x| b[o..o + x.len()].copy_from_slice(x)).unwrap();
        let p = Parts::of_relative(&b).unwrap();
        assert!(p.valid() && p.group.is_none());
        let types = |a: Option<&[u8]>| acl::entries(a.unwrap()).map(|e| e.unwrap().1[0]).collect::<Vec<_>>();
        assert_eq!((types(p.dacl), types(p.sacl)), (std::vec![0, 1], std::vec![2]));
        assert_eq!(run(&[e(5, 0)], &mut |_, _| {}), Err(NtStatus::INVALID_PARAMETER));
        assert_eq!(run(&[e(0, 0x40)], &mut |_, _| {}), Err(NtStatus::INVALID_PARAMETER));
        let bad = AceData { sid: &[2; 12], ..e(0, 0) };
        assert_eq!(run(&[bad], &mut |_, _| {}), Err(NtStatus::INVALID_SID));
    }

    #[test]
    fn access_masks() {
        assert_eq!((query_access(0), set_access(0)), (0, 0));
        assert_eq!(query_access(OWNER | DACL), 0x2_0000);
        assert_eq!(query_access(SACL), 0x100_0000);
        assert_eq!(query_access(LABEL | SACL), 0x102_0000);
        assert_eq!(query_access(PROTECTED_DACL), 0);
        assert_eq!(set_access(OWNER), 0x8_0000);
        assert_eq!(set_access(LABEL), 0x8_0000);
        assert_eq!(set_access(DACL | PROTECTED_DACL), 0x4_0000);
        assert_eq!(set_access(ATTRIBUTE), 0x4_0000);
        assert_eq!(set_access(SCOPE), 0x100_0000);
        assert_eq!(set_access(BACKUP), 0x10C_0000);
        assert_eq!(query_access(BACKUP), 0x102_0000);
    }
}
