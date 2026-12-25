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
//! A descriptor larger than the filesystem's xattrs can hold (it refuses
//! the value with `ENOSPC` or `E2BIG`) is kept in the prefix instead, in
//! `<prefix>/security-descriptors/<sha256>`, and the inode's xattr holds a
//! reference to it (D937): the inode still names its descriptor, so it
//! still follows renames and hard links.
//!
//! The descriptor is minwine's record only: nothing checks access against
//! it (D89: no security boundary), as before D844.

use std::os::fd::{AsFd, AsRawFd, BorrowedFd};
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

use guest_mem::GuestPtr;
use nt_abi::{NtReply, Output};
use nt_types::abi::{AceHeader, Acl as AclHeader, Plain};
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
/// `LABEL_SECURITY_INFORMATION`: the SACL's mandatory label entries, read
/// with `READ_CONTROL` and written with `WRITE_OWNER` (Learn's
/// `SECURITY_INFORMATION`; D951).
const LABEL: u32 = 0x10;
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

/// The prefix folder of descriptors too large for their file's xattrs
/// (D937).
const STORE: &str = "security-descriptors";

/// The start of an xattr that refers to a descriptor in [`STORE`] rather
/// than holding it; the descriptor's SHA-256 follows (D937). No descriptor
/// starts so: a descriptor's first byte is its revision, 1.
const REFERENCE_TAG: &[u8; 8] = b"MWSDREF1";

/// `ENOSPC` and `E2BIG`: the filesystem refuses an xattr value as too
/// large for it (D937).
const ENOSPC: i32 = 28;
const E2BIG: i32 = 7;

/// `<prefix>/security-descriptors`, or `None` when the prefix folder is
/// unknown.
fn store_dir(b: &NtLayer) -> Option<PathBuf> {
    b.vfs.prefix_dir().ok().map(|p| p.join(STORE))
}

/// The name of the store file of a descriptor with this digest.
fn store_name(digest: &[u8]) -> String {
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

/// What a file's xattr holds, as a descriptor: the descriptor itself, or
/// the one its reference names when the store file is there and hashes to
/// the reference's digest. Anything else reads as no stored descriptor, as
/// a malformed one does (D844, D937).
fn resolve(store: Option<&Path>, raw: Option<Vec<u8>>) -> Option<Vec<u8>> {
    let raw = raw?;
    let Some(digest) = raw.strip_prefix(&REFERENCE_TAG[..]).filter(|d| d.len() == 32) else {
        return stored(Some(raw));
    };
    let bytes = std::fs::read(store?.join(store_name(digest))).ok()?;
    if Sha256::digest(&bytes)[..] != *digest {
        return None;
    }
    stored(Some(bytes))
}

/// Store `sd` for the open file `fd`: in its xattr, or, when the filesystem
/// refuses the value as too large, in the prefix with a reference in the
/// xattr (D937).
fn write(store: Option<&Path>, fd: BorrowedFd<'_>, sd: &[u8]) -> std::io::Result<()> {
    match sys::fs::set_security_xattr(fd, sd) {
        Err(e) if matches!(e.raw_os_error(), Some(ENOSPC | E2BIG)) => match store {
            Some(store) => write_by_reference(store, fd, sd),
            None => Err(e),
        },
        r => r,
    }
}

/// Write `sd` to its store file, through a temporary name so a reader
/// never sees part of it, and set the reference on `fd` (D937).
fn write_by_reference(store: &Path, fd: BorrowedFd<'_>, sd: &[u8]) -> std::io::Result<()> {
    static TEMP: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let digest = Sha256::digest(sd);
    let name = store_name(&digest);
    std::fs::create_dir_all(store)?;
    let n = TEMP.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let temp = store.join(format!("{name}.{}.{n}.tmp", std::process::id()));
    let placed = std::fs::write(&temp, sd).and_then(|()| std::fs::rename(&temp, store.join(&name)));
    if placed.is_err() {
        let _ = std::fs::remove_file(&temp);
    }
    placed?;
    let mut reference = REFERENCE_TAG.to_vec();
    reference.extend_from_slice(&digest);
    sys::fs::set_security_xattr(fd, &reference)
}

/// The descriptor of file object `f`: its own, else the one inherited down
/// from its nearest host ancestor with one, else from [`root`].
fn effective(b: &mut NtLayer, f: &FileObject) -> Result<Vec<u8>, NtStatus> {
    let store = store_dir(b);
    if let Some(sd) = resolve(store.as_deref(), sys::fs::security_xattr(f.file.as_fd())) {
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
            if let Some(sd) = resolve(store.as_deref(), sys::fs::security_xattr_at(dir)) {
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
    if info & (security::OWNER | security::GROUP | security::DACL | LABEL) != 0 {
        want |= READ_CONTROL;
    }
    if info & security::SACL != 0 {
        want |= ACCESS_SYSTEM_SECURITY;
    }
    let f = file_with(b, h, want)?;
    let current = effective(b, &f)?;
    let mut sd = security::select(&current, info);
    if info & LABEL != 0 && info & security::SACL == 0 {
        sd = with_labels_of(&sd, &current);
    }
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
/// claimed (D844). So is a symlink reparse point opened itself (D833): the
/// host keeps no user xattr on a symlink (D1176).
pub(crate) fn set(b: &mut NtLayer, h: Handle, info: u32, descriptor: &[u8]) -> Result<NtReply, NtStatus> {
    let mut want = 0;
    if info & security::DACL != 0 {
        want |= WRITE_DAC;
    }
    if info & (security::OWNER | security::GROUP | LABEL) != 0 {
        want |= WRITE_OWNER;
    }
    if info & security::SACL != 0 {
        want |= ACCESS_SYSTEM_SECURITY;
    }
    let f = file_with(b, h, want)?;
    if info & (security::OWNER | security::GROUP | security::DACL | security::SACL | LABEL) == 0 {
        return Ok(NtReply::Status(NtStatus::SUCCESS));
    }
    if crate::reparse::link_of(&f).is_some() {
        return Err(NtStatus::NOT_SUPPORTED);
    }
    if info & security::OWNER != 0 {
        let owner = security::parts(descriptor).and_then(|p| p.1).ok_or(NtStatus::INVALID_PARAMETER)?;
        if owner != creator(b)?.0 {
            return Err(NtStatus::INVALID_OWNER);
        }
    }
    let current = effective(b, &f)?;
    let new = security::merge(&current, info, descriptor).ok_or(NtStatus::INVALID_PARAMETER)?;
    let mut new = security::dacl_control(new, info, descriptor);
    if info & LABEL != 0 && info & security::SACL == 0 {
        new = set_labels(&new, descriptor).ok_or(NtStatus::INVALID_PARAMETER)?;
    }
    write(store_dir(b).as_deref(), f.file.as_fd(), &new).map_err(|e| xattr_status(&e))?;
    Ok(NtReply::Status(NtStatus::SUCCESS))
}

/// `SYSTEM_MANDATORY_LABEL_ACE_TYPE`.
const ML_ACE: u8 = 0x11;
/// `SE_SACL_AUTO_INHERITED`, `SE_SACL_PROTECTED`.
const SACL_CONTROL: u16 = 0x0800 | 0x2000;

/// The entries of `acl` (each whole, its header included) whose type is
/// (`label`) or is not (`!label`) the mandatory label's.
fn label_entries(acl: &[u8], label: bool) -> Vec<&[u8]> {
    let mut out = Vec::new();
    let count = AclHeader::read_from(acl).map_or(0, |h| h.ace_count);
    let mut at = AclHeader::SIZE;
    for _ in 0..count {
        let Some(head) = acl.get(at..).and_then(AceHeader::read_from) else { break };
        let size = usize::from(head.ace_size);
        let Some(ace) = acl.get(at..at + size).filter(|_| size >= 8) else { break };
        if (head.ace_type == ML_ACE) == label {
            out.push(ace);
        }
        at += size;
    }
    out
}

/// An ACL (`ACL_REVISION` 2) of these entries.
fn acl_of(entries: &[&[u8]]) -> Vec<u8> {
    let size = 8 + entries.iter().map(|e| e.len()).sum::<usize>();
    let mut a = vec![2, 0];
    a.extend((size as u16).to_le_bytes());
    a.extend((entries.len() as u16).to_le_bytes());
    a.extend([0, 0]);
    for e in entries {
        a.extend_from_slice(e);
    }
    a
}

/// `selected` (a query's result without its SACL) with the label entries
/// of `current`'s SACL, for `LABEL_SECURITY_INFORMATION` (D951): a SACL of
/// those entries and the SACL's control bits, none when it has none.
fn with_labels_of(selected: &[u8], current: &[u8]) -> Vec<u8> {
    let (Some(sel), Some(cur)) = (security::parts(selected), security::parts(current)) else {
        return selected.to_vec();
    };
    let labels = cur.3.as_deref().map(|s| label_entries(s, true)).unwrap_or_default();
    if labels.is_empty() {
        return selected.to_vec();
    }
    let control = sel.0 & !(0x0004 | 0x0010 | SACL_CONTROL) | cur.0 & SACL_CONTROL;
    security::build(control, sel.1.as_deref(), sel.2.as_deref(), Some(&acl_of(&labels)), sel.4.as_deref())
}

/// `merged` (a set's result) with its SACL's label entries replaced by
/// those of `new`'s SACL and its SACL control bits taken from `new`, for
/// `LABEL_SECURITY_INFORMATION` (D951); a SACL left empty is dropped.
fn set_labels(merged: &[u8], new: &[u8]) -> Option<Vec<u8>> {
    let (control, owner, group, sacl, dacl) = security::parts(merged)?;
    let (new_control, .., new_sacl, _) = security::parts(new)?;
    let mut entries = sacl.as_deref().map(|s| label_entries(s, false)).unwrap_or_default();
    entries.extend(new_sacl.as_deref().map(|s| label_entries(s, true)).unwrap_or_default());
    let control = control & !(0x0004 | 0x0010 | SACL_CONTROL) | new_control & SACL_CONTROL;
    let sacl = (!entries.is_empty()).then(|| acl_of(&entries));
    let control = if sacl.is_some() { control } else { control & !SACL_CONTROL };
    Some(security::build(control, owner.as_deref(), group.as_deref(), sacl.as_deref(), dacl.as_deref()))
}

/// The status of a failed store: a filesystem without user xattrs (or a
/// pipe, which has no inode path) cannot keep a descriptor, or a reference
/// to one (D937).
fn xattr_status(e: &std::io::Error) -> NtStatus {
    const ENOTSUP: i32 = 95;
    const ENOENT: i32 = 2;
    match e.raw_os_error() {
        Some(ENOTSUP | ENOENT) => NtStatus::NOT_SUPPORTED,
        _ => crate::files::io_status(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A fresh folder with a file in it, or `None` where the filesystem
    /// keeps no user xattrs.
    fn scratch(name: &str) -> Option<(PathBuf, std::fs::File)> {
        let d = std::env::temp_dir().join(format!("minwine-filesec-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let f = std::fs::File::create(d.join("f")).unwrap();
        match sys::fs::set_security_xattr(f.as_fd(), b"probe") {
            Err(e) if e.raw_os_error() == Some(95) => None,
            r => r.map(|()| (d, f)).ok(),
        }
    }

    fn descriptor(entries: u32) -> Vec<u8> {
        let everyone = security::sid("S-1-1-0").unwrap();
        let d = security::acl(&(0..entries).map(|i| (3, i + 1, everyone.clone())).collect::<Vec<_>>());
        security::build(0x1000, None, None, None, Some(&d))
    }

    #[test]
    fn a_reference_names_a_descriptor_in_the_store_by_its_hash() {
        let Some((d, f)) = scratch("reference") else { return };
        let store = d.join(STORE);
        let sd = descriptor(10);
        write_by_reference(&store, f.as_fd(), &sd).unwrap();
        let raw = sys::fs::security_xattr(f.as_fd()).unwrap();
        assert_eq!((raw.len(), &raw[..8]), (40, &REFERENCE_TAG[..]));
        let name = store_name(&raw[8..]);
        assert_eq!(name.len(), 64);
        assert_eq!(std::fs::read(store.join(&name)).unwrap(), sd);
        assert_eq!(resolve(Some(&store), Some(raw.clone())), Some(sd.clone()));
        assert_eq!(std::fs::read_dir(&store).unwrap().count(), 1, "no temporary file left");
        // Without the store, or with a store file that does not hash to the
        // digest, there is no stored descriptor.
        assert_eq!(resolve(None, Some(raw.clone())), None);
        std::fs::write(store.join(&name), descriptor(11)).unwrap();
        assert_eq!(resolve(Some(&store), Some(raw.clone())), None, "tampered");
        std::fs::remove_file(store.join(&name)).unwrap();
        assert_eq!(resolve(Some(&store), Some(raw)), None, "missing");
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn a_descriptor_too_large_for_the_xattr_goes_to_the_store_and_reads_back() {
        let Some((d, f)) = scratch("large") else { return };
        let store = d.join(STORE);
        // A descriptor that fits is the xattr itself.
        let small = descriptor(2);
        write(Some(&store), f.as_fd(), &small).unwrap();
        assert_eq!(sys::fs::security_xattr(f.as_fd()), Some(small.clone()));
        assert_eq!(resolve(Some(&store), sys::fs::security_xattr(f.as_fd())), Some(small));
        // 2000 entries, 40 KiB: past ext4's and btrfs's default limits.
        let large = descriptor(2000);
        write(Some(&store), f.as_fd(), &large).unwrap();
        assert_eq!(resolve(Some(&store), sys::fs::security_xattr(f.as_fd())), Some(large));
        std::fs::remove_dir_all(&d).unwrap();
    }

    /// A SACL of a label entry (`ML`, `flags`, policy `mask`, level `rid`).
    fn label_sacl(flags: u8, mask: u32, rid: u32) -> Vec<u8> {
        let mut ace = vec![ML_ACE, flags, 20, 0];
        ace.extend(mask.to_le_bytes());
        ace.extend(security::sid(&format!("S-1-16-{rid}")).unwrap());
        acl_of(&[&ace])
    }

    #[test]
    fn labels_are_read_and_replaced_alone() {
        // A DACL and an audit entry; the label set replaces no other part.
        let audit = {
            let mut a = security::acl(&[(0, 1, security::sid("S-1-1-0").unwrap())]);
            a[8] = 2; // SYSTEM_AUDIT_ACE_TYPE
            a
        };
        let current = security::build(0x0400, None, None, Some(&audit), Some(&security::acl(&[])));
        assert_eq!(with_labels_of(&security::select(&current, LABEL), &current), security::select(&current, LABEL));
        // Set High (NW) with the SACL auto-inherited: the audit entry stays.
        let new = security::build(0x0800, None, None, Some(&label_sacl(0, 1, 12288)), None);
        let set = set_labels(&current, &new).unwrap();
        let (control, _, _, sacl, dacl) = security::parts(&set).unwrap();
        assert_eq!(control & (0x0010 | SACL_CONTROL | 0x0400), 0x0010 | 0x0800 | 0x0400);
        assert!(dacl.is_some());
        let sacl = sacl.unwrap();
        assert_eq!((label_entries(&sacl, false).len(), label_entries(&sacl, true).len()), (1, 1));
        // Read back with the label only: the SACL holds the label alone.
        let read = with_labels_of(&security::select(&set, LABEL), &set);
        let (control, o, g, sacl, dacl) = security::parts(&read).unwrap();
        assert_eq!((o, g, dacl), (None, None, None));
        assert_eq!(control & (0x0010 | SACL_CONTROL), 0x0010 | 0x0800);
        assert_eq!(sacl.unwrap(), label_sacl(0, 1, 12288));
        // A new label replaces the old one; none removes it and its SACL bits.
        let low = security::build(0, None, None, Some(&label_sacl(3, 1, 4096)), None);
        let set2 = set_labels(&set, &low).unwrap();
        let sacl = security::parts(&set2).unwrap().3.unwrap();
        assert_eq!(label_entries(&sacl, true), [&label_sacl(3, 1, 4096)[8..]]);
        let label_only = security::build(0, None, None, Some(&label_sacl(0, 1, 8192)), None);
        let only = set_labels(&security::build(0, None, None, None, None), &label_only).unwrap();
        let none = set_labels(&only, &security::build(0, None, None, None, None)).unwrap();
        assert_eq!(security::parts(&none).unwrap().3, None);
        assert_eq!(security::parts(&none).unwrap().0 & (0x0010 | SACL_CONTROL), 0);
    }

    #[test]
    fn a_well_formed_descriptor_is_not_taken_for_a_reference() {
        let sd = descriptor(1);
        assert_eq!(sd[0], 1, "a descriptor starts with its revision");
        assert_eq!(resolve(None, Some(sd.clone())), Some(sd));
        let mut short = REFERENCE_TAG.to_vec();
        short.extend_from_slice(&[0; 31]);
        assert_eq!(resolve(None, Some(short)), None, "a malformed reference is no descriptor");
    }
}
