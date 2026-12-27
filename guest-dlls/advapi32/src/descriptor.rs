//! The program's SIDs, ACLs and security descriptors, copied (D1421): each byte
//! is read once, and what a copy's headers say is what the copy has. So a
//! program that changes one while a call reads it gets the answer for one or
//! the other, or an error, never a block that is written past its end.

use guest_common::field;
use nt_types::abi::{SecurityDescriptor, SecurityDescriptorRelative};
use rtl::secdesc;
use rtl::sid::{self, MAX_SUB_AUTHORITIES};

use crate::error::{self, Win32};
use crate::ptr::{self, Acl, GuestPtr, GuestSlice, Sid};
use crate::store::{self, Bytes};

/// A SID's bytes, by value, and how many they are.
pub type SidBytes = secdesc::Sid;

/// The bytes at `p` of a SID with header `head`, or as many as one can have.
fn body(p: GuestPtr<Sid>, head: [u8; 8]) -> SidBytes {
    let len = sid::length(head[1].min(MAX_SUB_AUTHORITIES));
    let mut out: SidBytes = ([0; sid::length(MAX_SUB_AUTHORITIES)], len);
    out.0[..head.len()].copy_from_slice(&head);
    ptr::read_bytes_into(p.cast::<u8>().add(head.len()), &mut out.0[head.len()..len]);
    out
}

/// The program's SID at `p`, if its header is valid.
pub fn sid(p: GuestPtr<Sid>) -> Option<SidBytes> {
    let head = p.cast::<[u8; 8]>().read_once();
    sid::valid_header(&head).then(|| body(p, head))
}

/// The same, `ERROR_INVALID_SID` for another.
pub fn valid_sid(p: GuestPtr<Sid>) -> Result<SidBytes, Win32> {
    sid(p).ok_or(error::INVALID_SID)
}

/// The SID whose bytes `b` starts with, by value.
pub fn owned(b: &[u8]) -> Option<SidBytes> {
    let b = sid::first(b)?;
    let mut out: SidBytes = ([0; sid::length(MAX_SUB_AUTHORITIES)], b.len());
    out.0.get_mut(..b.len())?.copy_from_slice(b);
    Some(out)
}

pub fn sid_bytes(s: &SidBytes) -> &[u8] {
    &s.0[..s.1]
}

/// A copy of an ACL: its header, and as many bytes as that says.
pub struct AclCopy {
    all: Bytes,
    /// `AclSize`.
    size: usize,
}

impl AclCopy {
    /// Touches the ACL's bytes: what ends in a fault ends the call before anything
    /// is copied ([`Text::touch`](store::Text::touch)).
    fn touch(p: GuestPtr<Acl>) {
        store::touch(GuestSlice::new(p.cast(), p.read_once().size.into()));
    }

    /// Not checked at all: one whose size is less than a header's has the
    /// header.
    pub fn read(p: GuestPtr<Acl>) -> Result<AclCopy, Win32> {
        // The header is read after the fault that the touch may make: the program
        // can have another ACL there then.
        AclCopy::touch(p);
        let head = p.read_once();
        let size = usize::from(head.size);
        let mut all = store::bytes(GuestSlice::new(p.cast(), size.max(size_of::<Acl>())))?;
        ptr::start_of_mut(&mut all).cast::<Acl>().write(head);
        Ok(AclCopy { all, size })
    }

    /// `ERROR_INVALID_ACL` for a size less than a header's.
    pub fn sized(p: GuestPtr<Acl>) -> Result<AclCopy, Win32> {
        let copy = AclCopy::read(p)?;
        if copy.size < size_of::<Acl>() { Err(error::INVALID_ACL) } else { Ok(copy) }
    }

    pub fn bytes(&self) -> &[u8] {
        &self.all
    }

    /// The byte at `i`, 0 past the end: no entry is there.
    pub fn at(&self) -> impl Fn(usize) -> u8 {
        |i| self.all.get(i).copied().unwrap_or(0)
    }
}

/// Where a descriptor's parts are, NULL for one it lacks.
pub struct Parts {
    pub control: u16,
    pub owner: GuestPtr<Sid>,
    pub group: GuestPtr<Sid>,
    pub sacl: GuestPtr<Acl>,
    pub dacl: GuestPtr<Acl>,
}

impl Parts {
    /// Those of the self-relative or absolute descriptor at `sd`.
    pub fn of(sd: GuestPtr<SecurityDescriptor>) -> Parts {
        let control = field!(sd, SecurityDescriptor.control).read();
        if control & secdesc::SE_SELF_RELATIVE != 0 {
            return Parts::relative(control, sd.cast());
        }
        let abs = sd.read();
        Parts {
            control,
            owner: ptr::field_at(abs.owner),
            group: ptr::field_at(abs.group),
            sacl: ptr::field_at(abs.sacl),
            dacl: ptr::field_at(abs.dacl),
        }
    }

    fn relative(control: u16, sd: GuestPtr<SecurityDescriptorRelative>) -> Parts {
        fn at<T>(sd: GuestPtr<SecurityDescriptorRelative>, offset: u32) -> GuestPtr<T> {
            if offset == 0 { GuestPtr::null() } else { sd.cast::<u8>().add(offset as usize).cast() }
        }
        let head = sd.read();
        Parts {
            control,
            owner: at(sd, head.owner),
            group: at(sd, head.group),
            sacl: at(sd, head.sacl),
            dacl: at(sd, head.dacl),
        }
    }
}

/// A self-relative copy of a descriptor: the header, then the owner, the
/// group, the SACL and the DACL.
pub struct SdCopy(Bytes);

impl SdCopy {
    /// Of the self-relative or absolute descriptor at `sd`. Nothing of it is
    /// checked but that a SID has no more sub-authorities than one can have.
    pub fn read(sd: GuestPtr<SecurityDescriptor>) -> Result<SdCopy, Win32> {
        let revision = field!(sd, SecurityDescriptor.revision).read();
        let parts = Parts::of(sd);
        [parts.owner, parts.group].into_iter().filter(|p| !p.is_null()).for_each(|p| {
            body(p, p.cast().read_once());
        });
        [parts.sacl, parts.dacl].into_iter().filter(|p| !p.is_null()).for_each(AclCopy::touch);
        let mut v = store::new_bytes();
        let (owner, group) = (append_sid(&mut v, parts.owner)?, append_sid(&mut v, parts.group)?);
        let (sacl, dacl) = (append_acl(&mut v, parts.sacl)?, append_acl(&mut v, parts.dacl)?);
        let [c0, c1] = (parts.control | secdesc::SE_SELF_RELATIVE).to_le_bytes();
        v[..4].copy_from_slice(&[revision, 0, c0, c1]);
        // `SECURITY_DESCRIPTOR_RELATIVE`: owner, group, SACL, DACL offsets.
        for (slot, offset) in v[4..secdesc::HEADER].as_chunks_mut::<4>().0.iter_mut().zip([owner, group, sacl, dacl]) {
            *slot = offset.to_le_bytes();
        }
        Ok(SdCopy(v))
    }

    pub fn bytes(&self) -> &[u8] {
        &self.0
    }
}

/// Add `b` to the copy `v`, whose header is first; its offset.
fn append(v: &mut Bytes, b: &[u8]) -> Result<u32, Win32> {
    let at = v.len().max(secdesc::HEADER);
    v.try_reserve(at + b.len() - v.len()).map_err(|_| Win32::NOT_ENOUGH_MEMORY)?;
    v.resize(at, 0);
    v.extend_from_slice(b);
    Ok(at as u32)
}

/// The SID at `p`, 0 for NULL (as for an ACL).
fn append_sid(v: &mut Bytes, p: GuestPtr<Sid>) -> Result<u32, Win32> {
    if p.is_null() {
        return append(v, &[]).map(|_| 0);
    }
    append(v, sid_bytes(&body(p, p.cast().read_once())))
}

fn append_acl(v: &mut Bytes, p: GuestPtr<Acl>) -> Result<u32, Win32> {
    if p.is_null() {
        return Ok(0);
    }
    let acl = AclCopy::read(p)?;
    append(v, &acl.all[..acl.size])
}
