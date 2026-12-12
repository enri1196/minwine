//! Files' and directories' security descriptors (D844):
//! `NtQuerySecurityObject` and `NtSetSecurityObject` on a file object.
//!
//! A file keeps the descriptor a set gave it in a user xattr of its host
//! inode (`sys::fs::SECURITY_XATTR`), so it follows the file through
//! renames and hard links as an NTFS descriptor does. A file without one
//! has the descriptor Windows would have given it at creation (Learn's
//! "ACE inheritance rules", [`rtl::secdesc::inherit`]): the nearest host
//! ancestor's stored descriptor passed down level by level, owned by the
//! token's user with the user's primary group. Above every host directory
//! stands [`root`], the DACL a user profile's files inherit on Windows
//! (SYSTEM, Administrators and the user with full control, inherited by
//! files and directories; inferred, no native run has read one).
//!
//! The descriptor is minwine's record only: nothing checks access against
//! it (D89: no security boundary), as before D844.

use std::os::fd::{AsFd, AsRawFd};

use guest_mem::GuestPtr;
use nt_abi::{NtReply, Output};
use nt_types::{Handle, NtStatus};
use rtl::secdesc::{self, Acl, Child};

use crate::NtLayer;
use crate::handles::{FileObject, Object};
use crate::registry::security;

/// `READ_CONTROL`, `WRITE_DAC`, `WRITE_OWNER`, `ACCESS_SYSTEM_SECURITY`.
const READ_CONTROL: u32 = 0x0002_0000;
const WRITE_DAC: u32 = 0x0004_0000;
const WRITE_OWNER: u32 = 0x0008_0000;
const ACCESS_SYSTEM_SECURITY: u32 = 0x0100_0000;
/// `FILE_ALL_ACCESS`.
const FILE_ALL: u32 = 0x001F_01FF;
/// `OBJECT_INHERIT_ACE | CONTAINER_INHERIT_ACE`.
const OICI: u8 = 0x03;
/// `SE_DACL_AUTO_INHERITED`: a descriptor whose DACL came from its parent
/// (`security::build` adds `SE_SELF_RELATIVE | SE_DACL_PRESENT`).
const AUTO_INHERITED: u16 = 0x0400;
/// `DOMAIN_GROUP_RID_USERS`: the user's primary group.
const PRIMARY_GROUP_RID: u32 = 513;

/// Is `h` a file object's handle (a file, a directory or a pipe end)?
pub(crate) fn is_file(b: &NtLayer, h: Handle) -> bool {
    !h.is_pseudo() && b.handles.get(h).is_ok_and(|e| matches!(e.object, Object::File(_)))
}

/// The file object behind `h`, if its handle grants `needed`.
fn file_with(b: &NtLayer, h: Handle, needed: u32) -> Result<std::sync::Arc<FileObject>, NtStatus> {
    let e = b.handles.get(h)?;
    let Object::File(f) = &e.object else { return Err(NtStatus::OBJECT_TYPE_MISMATCH) };
    if e.access.0 & needed != needed {
        return Err(NtStatus::ACCESS_DENIED);
    }
    Ok(f.clone())
}

/// The token's user and primary group (D794, D802).
fn creator(b: &mut NtLayer) -> Result<(Vec<u8>, Vec<u8>), NtStatus> {
    let user = crate::tokens::user_sid(b)?;
    let group = crate::tokens::domain_sid(&user, PRIMARY_GROUP_RID);
    Ok((user, group))
}

/// The descriptor above every host directory (inferred): owned by the
/// user, the DACL a user profile passes down.
fn root(user: &[u8], group: &[u8]) -> Vec<u8> {
    let s = |x: &str| security::sid(x).expect("a well-formed SID");
    let dacl = security::acl(&[
        (OICI, FILE_ALL, s("S-1-5-18")),
        (OICI, FILE_ALL, s("S-1-5-32-544")),
        (OICI, FILE_ALL, user.to_vec()),
    ]);
    security::build(0, Some(user), Some(group), None, Some(&dacl))
}

/// A SID's bytes as `rtl::secdesc` holds one.
fn rtl_sid(b: &[u8]) -> secdesc::Sid {
    let mut s: secdesc::Sid = ([0; rtl::sid::length(rtl::sid::MAX_SUB_AUTHORITIES)], 0);
    let n = b.len().min(s.0.len());
    s.0[..n].copy_from_slice(&b[..n]);
    s.1 = n;
    s
}

/// The descriptor a child (a container or not) of a directory with
/// descriptor `parent` gets at creation, owned by `user`.
fn inherit_from(parent: &[u8], container: bool, user: &[u8], group: &[u8]) -> Vec<u8> {
    let (owner, grp) = (rtl_sid(user), rtl_sid(group));
    let child = Child { container, mapping: &secdesc::FILE_MAPPING, owner: Some(&owner), group: Some(&grp) };
    let dacl = security::parts(parent).and_then(|p| p.4);
    let acl = match &dacl {
        Some(d) => {
            let at = |i: usize| d.get(i).copied().unwrap_or(0);
            let p = Some(Acl { at: &at });
            secdesc::inherit(None, p, &child, &mut |_, _| {}).ok().map(|n| {
                let mut buf = vec![0u8; n];
                let _ = secdesc::inherit(None, p, &child, &mut |o, x| buf[o..o + x.len()].copy_from_slice(x));
                buf
            })
        }
        None => None,
    };
    // Nothing inheritable: the token's default DACL (Learn's "DACL for a new
    // object"), its GENERIC_ALL for the user and SYSTEM mapped (D802).
    let acl = acl.filter(|a| a.get(4..6).is_some_and(|c| c != [0, 0])).unwrap_or_else(|| {
        security::acl(&[(0, FILE_ALL, user.to_vec()), (0, FILE_ALL, security::sid("S-1-5-18").expect("SYSTEM"))])
    });
    security::build(AUTO_INHERITED, Some(user), Some(group), None, Some(&acl))
}

/// A stored descriptor, if it is a well-formed one.
fn stored(sd: Option<Vec<u8>>) -> Option<Vec<u8>> {
    sd.filter(|s| security::parts(s).is_some())
}

/// The descriptor of file object `f`: its own, else the one inherited down
/// from its nearest host ancestor with one, else from [`root`].
fn effective(b: &mut NtLayer, f: &FileObject) -> Result<Vec<u8>, NtStatus> {
    if let Some(sd) = stored(sys::fs::security_xattr(f.file.as_fd())) {
        return Ok(sd);
    }
    let (user, group) = creator(b)?;
    // The levels from the object up (container or not), below the first
    // ancestor that has a descriptor of its own.
    let mut levels = vec![f.is_dir];
    let mut top = None;
    let path = std::fs::read_link(format!("/proc/self/fd/{}", f.file.as_raw_fd())).ok();
    if let Some(p) = path.as_deref().filter(|p| p.is_absolute()) {
        let mut cur = p.parent();
        while let Some(dir) = cur {
            if let Some(sd) = stored(sys::fs::security_xattr_at(dir)) {
                top = Some(sd);
                break;
            }
            levels.push(true);
            cur = dir.parent();
        }
    }
    let mut sd = top.unwrap_or_else(|| root(&user, &group));
    for &container in levels.iter().rev() {
        sd = inherit_from(&sd, container, &user, &group);
    }
    Ok(sd)
}

/// `NtQuerySecurityObject` on a file object: the parts `info` names, with
/// `READ_CONTROL` (owner, group, DACL) and `ACCESS_SYSTEM_SECURITY` (the
/// SACL, which no handle is granted: the token holds no
/// `SeSecurityPrivilege`, D798). `STATUS_BUFFER_TOO_SMALL` with the size in
/// `LengthNeeded` when it does not fit, as for a key (D307).
pub(crate) fn query(
    b: &mut NtLayer,
    h: Handle,
    info: u32,
    buffer: GuestPtr<u8>,
    length: u32,
    needed: GuestPtr<u32>,
) -> Result<NtReply, NtStatus> {
    let mut want = 0;
    if info & (security::OWNER | security::GROUP | security::DACL) != 0 {
        want |= READ_CONTROL;
    }
    if info & security::SACL != 0 {
        want |= ACCESS_SYSTEM_SECURITY;
    }
    let f = file_with(b, h, want)?;
    let sd = security::select(&effective(b, &f)?, info);
    let mut outputs = vec![Output::u32(needed, sd.len() as u32)];
    if (length as usize) < sd.len() {
        return Ok(NtReply::Out { status: NtStatus::BUFFER_TOO_SMALL, outputs });
    }
    outputs.insert(0, Output::new(buffer.addr(), sd));
    Ok(NtReply::Out { status: NtStatus::SUCCESS, outputs })
}

/// `NtSetSecurityObject` on a file object: the parts `info` names replace
/// the file's, with `WRITE_DAC` (DACL), `WRITE_OWNER` (owner, group) and
/// `ACCESS_SYSTEM_SECURITY` (SACL, never granted), and the result is
/// stored with the file. The owner may only be the token's user, the one
/// owner a standard user's token can assign (Learn's `SetSecurityInfo`:
/// the user or a group with `SE_GROUP_OWNER`, which none of its groups
/// has); another is `STATUS_INVALID_OWNER`. A filesystem that keeps no user
/// xattrs is `STATUS_NOT_SUPPORTED`: nothing is stored, and nothing is
/// claimed (D844).
pub(crate) fn set(b: &mut NtLayer, h: Handle, info: u32, descriptor: &[u8]) -> Result<NtReply, NtStatus> {
    let mut want = 0;
    if info & security::DACL != 0 {
        want |= WRITE_DAC;
    }
    if info & (security::OWNER | security::GROUP) != 0 {
        want |= WRITE_OWNER;
    }
    if info & security::SACL != 0 {
        want |= ACCESS_SYSTEM_SECURITY;
    }
    let f = file_with(b, h, want)?;
    if info & (security::OWNER | security::GROUP | security::DACL | security::SACL) == 0 {
        return Ok(NtReply::Status(NtStatus::SUCCESS));
    }
    if info & security::OWNER != 0 {
        let owner = security::parts(descriptor).and_then(|p| p.1).ok_or(NtStatus::INVALID_PARAMETER)?;
        if owner != creator(b)?.0 {
            return Err(NtStatus::INVALID_OWNER);
        }
    }
    let current = effective(b, &f)?;
    let new = security::merge(&current, info, descriptor).ok_or(NtStatus::INVALID_PARAMETER)?;
    let new = security::dacl_control(new, info, descriptor);
    sys::fs::set_security_xattr(f.file.as_fd(), &new).map_err(|e| xattr_status(&e))?;
    Ok(NtReply::Status(NtStatus::SUCCESS))
}

/// The status of a failed store: a filesystem without user xattrs (or a
/// pipe, which has no inode path) cannot keep a descriptor.
fn xattr_status(e: &std::io::Error) -> NtStatus {
    const ENOTSUP: i32 = 95;
    const ENOENT: i32 = 2;
    match e.raw_os_error() {
        Some(ENOTSUP | ENOENT) => NtStatus::NOT_SUPPORTED,
        _ => crate::files::io_status(e),
    }
}
