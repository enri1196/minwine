//! An object's security descriptor by name or handle, and ACLs built from
//! explicit access entries (M11, D844): `GetNamedSecurityInfoA/W`,
//! `GetSecurityInfo`, `SetNamedSecurityInfoA/W`, `SetSecurityInfo` and
//! `SetEntriesInAclA/W`. a target program Part I reads and sets its save
//! folder's DACL with them. On Windows they are ntmarta's, reached through
//! advapi32; minwine has no ntmarta.dll, so advapi32 holds them.
//!
//! Files and directories (`SE_FILE_OBJECT`) go through
//! `NtQuerySecurityObject` and `NtSetSecurityObject` (D844), registry keys
//! (`SE_REGISTRY_KEY` and the WOW64 forms) through kernelbase's
//! `RegGetKeySecurity` and `RegSetKeySecurity`, which resolve the
//! predefined keys. Each function returns a Win32 error, `ERROR_SUCCESS` on
//! success (Learn). Descriptors handed out are self-relative, in
//! `LocalAlloc` memory the caller frees with `LocalFree`, and the part
//! pointers point into them.

use guest_common::ptr::{GuestPtr, addr_of, wcslen, write_ptr};
use nt_types::abi::{ExplicitAccess, IoStatusBlock, SecurityDescriptor, SecurityDescriptorRelative};
use nt_types::file::fsctl;
use rtl::secdesc::{self, Acl, Child, Entry, Mapping, Sid};
use rtl::sid;

use crate::imports::{self as k, HeapBlock, LocalBlock};
use crate::security::{MAX_ENTRIES, explicit_entry, read_sid};
use nt_types::{Ptr, SPtr};

const SUCCESS: u32 = 0;
const ERROR_NOT_ENOUGH_MEMORY: u32 = 8;
const ERROR_NOT_SUPPORTED: u32 = 50;
const ERROR_INVALID_PARAMETER: u32 = 87;
const ERROR_CALL_NOT_IMPLEMENTED: u32 = 120;
const ERROR_INSUFFICIENT_BUFFER: u32 = 122;
const ERROR_PRIVILEGE_NOT_HELD: u32 = 1314;
const ERROR_INVALID_SID: u32 = 1337;
const STATUS_BUFFER_TOO_SMALL: u32 = 0xC000_0023;

/// `SE_OBJECT_TYPE` values (`accctrl.h`).
const SE_FILE_OBJECT: u32 = 1;
const SE_REGISTRY_KEY: u32 = 4;
const SE_KERNEL_OBJECT: u32 = 6;
const SE_REGISTRY_WOW64_32KEY: u32 = 12;
const SE_REGISTRY_WOW64_64KEY: u32 = 13;

/// `SECURITY_INFORMATION` bits (`winnt.h`).
pub(crate) const OWNER: u32 = 0x1;
pub(crate) const GROUP: u32 = 0x2;
pub(crate) const DACL: u32 = 0x4;
pub(crate) const SACL: u32 = 0x8;
const PROTECTED_DACL: u32 = 0x8000_0000;
/// `LABEL_SECURITY_INFORMATION`, `PROTECTED_SACL_SECURITY_INFORMATION`.
pub(crate) const LABEL: u32 = 0x10;
const PROTECTED_SACL: u32 = 0x4000_0000;
/// `SE_SACL_PRESENT`, `SE_SACL_AUTO_INHERITED`, `SE_SACL_PROTECTED`.
const SE_SACL_PRESENT: u16 = 0x0010;
const SE_SACL_AUTO_INHERITED: u16 = 0x0800;
const SE_SACL_PROTECTED: u16 = 0x2000;
pub(crate) const UNPROTECTED_DACL: u32 = 0x2000_0000;

/// `READ_CONTROL`, `WRITE_DAC`, `WRITE_OWNER`.
pub(crate) const READ_CONTROL: u32 = 0x0002_0000;
const WRITE_DAC: u32 = 0x0004_0000;
const WRITE_OWNER: u32 = 0x0008_0000;
/// `KEY_WOW64_64KEY`, `KEY_WOW64_32KEY`.
const KEY_WOW64_64KEY: u32 = 0x0100;
const KEY_WOW64_32KEY: u32 = 0x0200;

/// `FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE`,
/// `OPEN_EXISTING`, `FILE_FLAG_BACKUP_SEMANTICS` (a directory opens too).
const SHARE_ALL: u32 = 0x7;
const OPEN_EXISTING: u32 = 3;
const BACKUP_SEMANTICS: u32 = 0x0200_0000;
const INVALID_HANDLE_VALUE: u64 = u64::MAX;
const FILE_ATTRIBUTE_DIRECTORY: u32 = 0x10;
const INVALID_FILE_ATTRIBUTES: u32 = u32::MAX;

/// `SE_DACL_PRESENT`.
pub(crate) const SE_DACL_PRESENT: u16 = 0x0004;

/// The parts of a self-relative descriptor, in `SecurityDescriptorRelative`.
#[derive(Clone, Copy)]
pub(crate) enum Part {
    Owner,
    Group,
    Dacl,
    Sacl,
}

/// How an object's descriptor is read and written.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    /// An NT handle: a file or directory (or another kernel object, which
    /// the NT layer answers for files and keys only).
    Nt,
    /// A registry key handle, a predefined one included.
    Key,
}

/// The kind of object type `ty`, by name (`named`) or by handle. The types
/// minwine has no objects of (services, printers, shares, window objects,
/// the directory service, providers, WMI) are `ERROR_CALL_NOT_IMPLEMENTED`
/// (`limit security-object-types`); a value outside `SE_OBJECT_TYPE` is
/// `ERROR_INVALID_PARAMETER` (inferred).
pub(crate) fn kind_of(ty: u32, named: bool) -> Result<Kind, u32> {
    match ty {
        SE_FILE_OBJECT => Ok(Kind::Nt),
        SE_KERNEL_OBJECT if !named => Ok(Kind::Nt),
        SE_REGISTRY_KEY | SE_REGISTRY_WOW64_32KEY | SE_REGISTRY_WOW64_64KEY => Ok(Kind::Key),
        2..=3 | 5..=11 => Err(ERROR_CALL_NOT_IMPLEMENTED),
        _ => Err(ERROR_INVALID_PARAMETER),
    }
}

/// The registry view an object type asks for.
fn wow_of(ty: u32) -> u32 {
    match ty {
        SE_REGISTRY_WOW64_32KEY => KEY_WOW64_32KEY,
        SE_REGISTRY_WOW64_64KEY => KEY_WOW64_64KEY,
        _ => 0,
    }
}

/// An object whose descriptor is read or written; the handle is closed on
/// drop when it was opened here.
pub(crate) struct Opened {
    kind: Kind,
    h: u64,
    close: bool,
}

impl Opened {
    pub(crate) fn handle(&self) -> u64 {
        self.h
    }
}

impl Drop for Opened {
    fn drop(&mut self) {
        if self.close {
            match self.kind {
                Kind::Nt => {
                    k::NtClose(self.h);
                }
                Kind::Key => {
                    k::RegCloseKey(self.h);
                }
            }
        }
    }
}

/// The predefined keys an object name starts with (Learn's
/// `SE_OBJECT_TYPE`: `CLASSES_ROOT`, `CURRENT_USER`, `MACHINE`, `USERS`;
/// `CURRENT_CONFIG` too, inferred), ASCII case ignored.
const ROOTS: [(&str, u64); 5] = [
    ("CLASSES_ROOT", 0x8000_0000),
    ("CURRENT_USER", 0x8000_0001),
    ("MACHINE", 0x8000_0002),
    ("USERS", 0x8000_0003),
    ("CURRENT_CONFIG", 0x8000_0005),
];

/// A key name's predefined key and the address of the path after it (0
/// for the root itself); `None` for any other name (a remote
/// `\\computer\...` one included: `limit security-remote-keys`).
fn key_root(name: u64) -> Option<(u64, u64)> {
    let unit = |i: usize| GuestPtr::<u16>::new(name).add(i).read();
    for (text, hkey) in ROOTS {
        // A mismatch (the NUL among them) stops the comparison.
        let same = text.bytes().enumerate().all(|(i, b)| {
            let u = unit(i);
            u < 0x80 && (u as u8).eq_ignore_ascii_case(&b)
        });
        if !same {
            continue;
        }
        let n = text.len();
        match unit(n) {
            0 => return Some((hkey, 0)),
            0x5C => return Some((hkey, name + 2 * (n as u64 + 1))),
            _ => {}
        }
    }
    None
}

/// Open key `sub` below `root` (0: the root) with `options` and `sam`.
fn open_key(root: u64, sub: u64, options: u32, sam: u32) -> Result<Opened, u32> {
    let mut h = 0u64;
    let e = k::RegOpenKeyExW(root, sub, options, sam, addr_of(&mut h));
    if e != SUCCESS {
        return Err(e);
    }
    // A root comes back as its predefined value, which is not closed.
    Ok(Opened { kind: Kind::Key, h, close: h != root })
}

/// Open the object named `name` of kind `kind` with `access`.
pub(crate) fn open_named(name: u64, kind: Kind, ty: u32, access: u32) -> Result<Opened, u32> {
    match kind {
        Kind::Nt => {
            let h = k::CreateFileW(name, access, SHARE_ALL, 0, OPEN_EXISTING, BACKUP_SEMANTICS, 0);
            if h == INVALID_HANDLE_VALUE {
                return Err(k::GetLastError());
            }
            Ok(Opened { kind, h, close: true })
        }
        Kind::Key => {
            let (root, sub) = key_root(name).ok_or(ERROR_INVALID_PARAMETER)?;
            open_key(root, sub, 0, access | wow_of(ty))
        }
    }
}

/// Where an object of a tree stands: the container that is held open, and
/// the address of the object's name in it, the last part of its full name.
#[derive(Clone, Copy)]
pub(crate) struct Within<'a> {
    pub dir: &'a Opened,
    pub leaf: u64,
}

/// [`open_named`] for an object of a tree: the one that stands in the open
/// container, never what a link leads to, which may be outside the tree
/// (D1282). Whatever the container's name leads to by now, only an object of
/// that container is opened (D1284). A link key opens itself. A link to a file or
/// directory is `ERROR_NOT_SUPPORTED`: the host keeps no descriptor for a symlink.
pub(crate) fn open_own(name: u64, within: Within, ty: u32, access: u32) -> Result<Opened, u32> {
    let Within { dir, leaf } = within;
    if dir.kind == Kind::Key {
        return open_key(dir.h, leaf, nt_types::registry::options::OPEN_LINK, access | wow_of(ty));
    }
    let o = open_named(name, Kind::Nt, ty, access)?;
    let (mut container, mut own, mut iosb) = (dir.h, 0u32, IoStatusBlock::default());
    let (dir_at, own_at, iosb_at) = (addr_of(&mut container), addr_of(&mut own), addr_of(&mut iosb));
    match k::NtFsControlFile(o.h, 0, 0, 0, iosb_at, fsctl::MINWINE_OWN_NAME, dir_at, 8, own_at, 4) {
        0 if own != 0 => Ok(o),
        0 => Err(ERROR_NOT_SUPPORTED),
        s => Err(k::RtlNtStatusToDosError(s)),
    }
}

/// The self-relative descriptor of `o`'s parts `info`, in a `LocalAlloc`
/// block.
pub(crate) fn query(o: &Opened, info: u32) -> Result<LocalBlock, u32> {
    let mut need = 0u32;
    // The size is asked first; a descriptor that grows in between is asked
    // again.
    for _ in 0..4 {
        let block =
            if need == 0 { None } else { Some(LocalBlock::new(u64::from(need)).ok_or(ERROR_NOT_ENOUGH_MEMORY)?) };
        let at = block.as_ref().map_or(0, LocalBlock::addr);
        let mut got = need;
        let more = match o.kind {
            Kind::Nt => match k::NtQuerySecurityObject(o.h, info, at, need, addr_of(&mut got)) {
                0 => false,
                STATUS_BUFFER_TOO_SMALL => true,
                s => return Err(k::RtlNtStatusToDosError(s)),
            },
            Kind::Key => match k::RegGetKeySecurity(o.h, info, at, addr_of(&mut got)) {
                SUCCESS => false,
                ERROR_INSUFFICIENT_BUFFER => true,
                e => return Err(e),
            },
        };
        match block {
            Some(b) if !more => return Ok(b),
            _ => need = got.max(need + 1),
        }
    }
    Err(ERROR_NOT_ENOUGH_MEMORY)
}

/// Self-relative descriptor `sd`'s control.
pub(crate) fn control_of(sd: u64) -> u16 {
    GuestPtr::<SecurityDescriptorRelative>::new(sd).read().control
}

/// The address of part `p` of self-relative descriptor `sd`, 0 for none.
pub(crate) fn part(sd: u64, p: Part) -> u64 {
    let head = GuestPtr::<SecurityDescriptorRelative>::new(sd).read();
    match match p {
        Part::Owner => head.owner,
        Part::Group => head.group,
        Part::Dacl => head.dacl,
        Part::Sacl => head.sacl,
    } {
        0 => 0,
        o => sd + u64::from(o),
    }
}

/// The out pointers a get was given are enough (inferred from Wine's
/// tests, which ran on Windows): a descriptor pointer, or a pointer for
/// each part asked for, at least one.
fn outs_ok(info: u32, parts: [u64; 4], sd: u64) -> bool {
    if sd != 0 {
        return true;
    }
    parts.iter().any(|&p| p != 0)
        && [OWNER, GROUP, DACL, SACL].iter().zip(parts).all(|(&bit, p)| info & bit == 0 || p != 0)
}

/// Read `o`'s parts `info` and hand them out: the descriptor at `sd_out`
/// (when given; otherwise it is not freed, as the caller has no pointer to
/// free), the parts' addresses in it at `parts` (`ppsidOwner`,
/// `ppsidGroup`, `ppDacl`, `ppSacl`), NULL for a part it lacks.
fn get(o: &Opened, info: u32, parts: [u64; 4], sd_out: u64) -> u32 {
    let block = match query(o, info) {
        Ok(b) => b,
        Err(e) => return e,
    };
    let sd = block.addr();
    for (out, at) in parts.into_iter().zip([Part::Owner, Part::Group, Part::Dacl, Part::Sacl]) {
        if out != 0 {
            write_ptr(out, part(sd, at));
        }
    }
    let raw = block.into_raw();
    if sd_out != 0 {
        write_ptr(sd_out, raw);
    }
    SUCCESS
}

/// `GetNamedSecurityInfoW`'s and `GetNamedSecurityInfoA`'s common part,
/// `name` UTF-16.
fn get_named(name: u64, ty: u32, info: u32, parts: [u64; 4], sd_out: u64) -> u32 {
    if name == 0 {
        return ERROR_INVALID_PARAMETER;
    }
    let kind = match kind_of(ty, true) {
        Ok(k) => k,
        Err(e) => return e,
    };
    if !outs_ok(info, parts, sd_out) {
        return ERROR_INVALID_PARAMETER;
    }
    if info & SACL != 0 {
        // The SACL needs ACCESS_SYSTEM_SECURITY, which needs
        // SeSecurityPrivilege; the token holds none (D798, D844).
        return ERROR_PRIVILEGE_NOT_HELD;
    }
    match open_named(name, kind, ty, READ_CONTROL) {
        Ok(o) => get(&o, info, parts, sd_out),
        Err(e) => e,
    }
}

/// `DWORD GetNamedSecurityInfoW(LPCWSTR pObjectName, SE_OBJECT_TYPE
/// ObjectType, SECURITY_INFORMATION SecurityInfo, PSID *ppsidOwner, PSID
/// *ppsidGroup, PACL *ppDacl, PACL *ppSacl, PSECURITY_DESCRIPTOR
/// *ppSecurityDescriptor)` (Learn).
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn GetNamedSecurityInfoW(
    name: Ptr,
    ty: u32,
    info: u32,
    owner: Ptr,
    group: Ptr,
    dacl: Ptr,
    sacl: Ptr,
    sd: Ptr,
) -> u32 {
    let name = nt_types::wide(name);
    let owner = nt_types::wide(owner);
    let group = nt_types::wide(group);
    let dacl = nt_types::wide(dacl);
    let sacl = nt_types::wide(sacl);
    let sd = nt_types::wide(sd);
    get_named(name, ty, info, [owner, group, dacl, sacl], sd)
}

/// `GetNamedSecurityInfoA`: as the W form, the name an ANSI string.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn GetNamedSecurityInfoA(
    name: Ptr,
    ty: u32,
    info: u32,
    owner: Ptr,
    group: Ptr,
    dacl: Ptr,
    sacl: Ptr,
    sd: Ptr,
) -> u32 {
    let name = nt_types::wide(name);
    let owner = nt_types::wide(owner);
    let group = nt_types::wide(group);
    let dacl = nt_types::wide(dacl);
    let sacl = nt_types::wide(sacl);
    let sd = nt_types::wide(sd);
    let Some(w) = crate::Wide::from_ansi(name) else { return ERROR_NOT_ENOUGH_MEMORY };
    get_named(w.ptr(), ty, info, [owner, group, dacl, sacl], sd)
}

/// `DWORD GetSecurityInfo(HANDLE handle, SE_OBJECT_TYPE ObjectType,
/// SECURITY_INFORMATION SecurityInfo, PSID *ppsidOwner, PSID *ppsidGroup,
/// PACL *ppDacl, PACL *ppSacl, PSECURITY_DESCRIPTOR *ppSecurityDescriptor)`
/// (Learn): the handle's own access decides; a SACL without
/// `ACCESS_SYSTEM_SECURITY` is `ERROR_ACCESS_DENIED`.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn GetSecurityInfo(
    handle: SPtr,
    ty: u32,
    info: u32,
    owner: Ptr,
    group: Ptr,
    dacl: Ptr,
    sacl: Ptr,
    sd: Ptr,
) -> u32 {
    let handle = nt_types::wide_s(handle);
    let owner = nt_types::wide(owner);
    let group = nt_types::wide(group);
    let dacl = nt_types::wide(dacl);
    let sacl = nt_types::wide(sacl);
    let sd = nt_types::wide(sd);
    let kind = match kind_of(ty, false) {
        Ok(k) => k,
        Err(e) => return e,
    };
    let parts = [owner, group, dacl, sacl];
    if !outs_ok(info, parts, sd) {
        return ERROR_INVALID_PARAMETER;
    }
    get(&Opened { kind, h: handle, close: false }, info, parts, sd)
}

// ---------------------------------------------------------------------------
// Setting.

/// Where a named object's parent is, for the entries its DACL inherits.
pub(crate) enum Parent {
    /// A file's: the directory's full path, NUL-terminated.
    File(HeapBlock),
    /// A key's: the predefined key and the path below it (`None`: the
    /// predefined key itself), and the registry view.
    Key(u64, Option<HeapBlock>, u32),
}

/// The full path of file `name`'s directory; `None` at a volume's root or
/// for a name that has no full path.
pub(crate) fn file_parent(name: u64) -> Option<Parent> {
    let n = k::GetFullPathNameW(name, 0, 0, 0);
    if n == 0 {
        return None;
    }
    let b = HeapBlock::new(2 * u64::from(n))?;
    let got = k::GetFullPathNameW(name, n, b.addr(), 0);
    if got == 0 || got >= n {
        return None;
    }
    let p = GuestPtr::<u16>::new(b.addr());
    let sep = |c: u16| c == u16::from(b'\\') || c == u16::from(b'/');
    let mut len = got as usize;
    while len > 0 && sep(p.add(len - 1).read()) {
        len -= 1;
    }
    let cut = (0..len).rev().find(|&i| sep(p.add(i).read()))?;
    // A drive's root keeps its separator: `C:\dir`'s parent is `C:\`.
    let end = if cut == 2 && p.add(1).read() == u16::from(b':') { 3 } else { cut };
    if end == 0 {
        return None;
    }
    p.add(end).write(0);
    Some(Parent::File(b))
}

/// The parent of key `name`: the path before its last component, or the
/// predefined key; `None` for a predefined key itself.
fn key_parent(name: u64, ty: u32) -> Option<Parent> {
    let (root, sub) = key_root(name)?;
    if sub == 0 {
        return None;
    }
    let units = GuestPtr::<u16>::new(sub);
    let n = wcslen(sub);
    let mut len = n;
    while len > 0 && units.add(len - 1).read() == 0x5C {
        len -= 1;
    }
    if len == 0 {
        return None;
    }
    let Some(cut) = (0..len).rev().find(|&i| units.add(i).read() == 0x5C) else {
        return Some(Parent::Key(root, None, wow_of(ty)));
    };
    let path = HeapBlock::from_units((0..cut).map(|i| units.add(i).read()))?;
    Some(Parent::Key(root, Some(path), wow_of(ty)))
}

/// What an object's DACL inherits from.
enum Above<'a> {
    Named(Parent),
    /// The container a tree call holds open.
    Held(&'a Opened),
}

/// The parent's descriptor (its DACL asked for); `None` when it cannot be
/// read, which leaves nothing to inherit (inferred).
fn parent_sd(p: &Above) -> Option<LocalBlock> {
    let o = match p {
        Above::Held(o) => return query(o, DACL).ok(),
        Above::Named(Parent::File(path)) => open_named(path.addr(), Kind::Nt, SE_FILE_OBJECT, READ_CONTROL).ok()?,
        Above::Named(Parent::Key(root, path, wow)) => {
            open_key(*root, path.as_ref().map_or(0, HeapBlock::addr), 0, READ_CONTROL | wow).ok()?
        }
    };
    query(&o, DACL).ok()
}

/// A SID at guest address `p` (the caller's owner or group).
fn sid_at(p: u64) -> Result<Sid, u32> {
    read_sid(p).ok_or(ERROR_INVALID_SID)
}

/// An ACL in guest memory, read a byte at a time.
fn reader(at: u64) -> impl Fn(usize) -> u8 {
    move |i| GuestPtr::<u8>::new(at).add(i).read()
}

/// The DACL a set gives a named object that is not protected (D844):
/// `own`'s explicit entries, then what the parent's DACL passes down to a
/// child of this kind (`rtl::secdesc::inherit`, Learn's "ACE inheritance
/// rules"), in a process-heap block.
fn reinherit(own: u64, parent: Option<&LocalBlock>, child: &Child) -> Result<HeapBlock, u32> {
    let own_at = reader(own);
    let own_acl = Some(Acl { at: &own_at });
    let parent_dacl = parent.map_or(0, |b| {
        let sd = b.addr();
        if control_of(sd) & SE_DACL_PRESENT != 0 { part(sd, Part::Dacl) } else { 0 }
    });
    let parent_at = reader(parent_dacl);
    let parent_acl = (parent_dacl != 0).then_some(Acl { at: &parent_at });
    let size = secdesc::inherit(own_acl, parent_acl, child, &mut |_, _| {}).map_err(secdesc::Error::win32)?;
    let block = HeapBlock::new(size as u64).ok_or(ERROR_NOT_ENOUGH_MEMORY)?;
    let dst = GuestPtr::<u8>::new(block.addr());
    let wrote = secdesc::inherit(own_acl, parent_acl, child, &mut |o, b| {
        for (i, &v) in b.iter().enumerate() {
            dst.add(o + i).write(v);
        }
    });
    debug_assert_eq!(wrote, Ok(size));
    Ok(block)
}

/// The object a set acts on: opened, its parent (named objects), whether
/// it is a container, and its type's generic mapping.
struct Target<'a> {
    o: Opened,
    parent: Option<Above<'a>>,
    container: bool,
    mapping: &'static Mapping,
}

/// Apply `info`'s parts to `t`. The DACL's protection is the one `info`
/// names (`PROTECTED_DACL_SECURITY_INFORMATION`,
/// `UNPROTECTED_DACL_SECURITY_INFORMATION`), else the object's own. A
/// DACL that is not protected gets the parent's inheritable entries after
/// its explicit ones and `SE_DACL_AUTO_INHERITED` (Learn's
/// `SetNamedSecurityInfoW` remarks); without a parent (a handle) the DACL
/// is set as given (`limit security-handle-inherit`).
fn set(t: &Target, info: u32, owner: u64, group: u64, dacl: u64, sacl: u64) -> u32 {
    let (new_owner, new_group) = match (
        (info & OWNER != 0).then(|| sid_at(owner)).transpose(),
        (info & GROUP != 0).then(|| sid_at(group)).transpose(),
    ) {
        (Ok(o), Ok(g)) => (o, g),
        (Err(e), _) | (_, Err(e)) => return e,
    };
    let mut control = 0u16;
    let mut dacl_at = dacl;
    let mut _merged = None;
    if info & DACL != 0 {
        control |= SE_DACL_PRESENT;
        // The object's own control, owner and group (for CREATOR OWNER and
        // CREATOR GROUP); a handle without READ_CONTROL reads as nothing.
        let current = query(&t.o, OWNER | GROUP | DACL).ok();
        let cur_control = current.as_ref().map_or(0, |b| control_of(b.addr()));
        let protected = info & PROTECTED_DACL != 0
            || (info & UNPROTECTED_DACL == 0 && cur_control & secdesc::SE_DACL_PROTECTED != 0);
        if protected {
            control |= secdesc::SE_DACL_PROTECTED;
            // A named object keeps its DACL marked auto-inherited (D951:
            // run 50122810967 read `D:PAI` back after icacls protected one).
            if t.parent.is_some() {
                control |= secdesc::SE_DACL_AUTO_INHERITED;
            }
        } else if let Some(p) = &t.parent {
            control |= secdesc::SE_DACL_AUTO_INHERITED;
            if dacl != 0 {
                let cur_sid = |p: Part| current.as_ref().and_then(|b| read_sid_part(b.addr(), p));
                let o = new_owner.or_else(|| cur_sid(Part::Owner));
                let g = new_group.or_else(|| cur_sid(Part::Group));
                let child = Child { container: t.container, mapping: t.mapping, owner: o.as_ref(), group: g.as_ref() };
                let parent = parent_sd(p);
                match reinherit(dacl, parent.as_ref(), &child) {
                    Ok(b) => {
                        dacl_at = b.addr();
                        _merged = Some(b);
                    }
                    Err(e) => return e,
                }
            }
        } else {
            control |= cur_control & secdesc::SE_DACL_AUTO_INHERITED;
        }
    }
    // The mandatory label (D951): the SACL's label entries, auto-inherited
    // unless protected (native run 50122810967 read `S:AI(ML;...)` back).
    if info & LABEL != 0 {
        control |= SE_SACL_PRESENT;
        control |= if info & PROTECTED_SACL != 0 { SE_SACL_PROTECTED } else { SE_SACL_AUTO_INHERITED };
    }
    let (mut o_sid, mut g_sid) = (new_owner, new_group);
    let mut sd = SecurityDescriptor {
        revision: 1,
        control,
        owner: o_sid.as_mut().map_or(0, |s| nt_types::narrow(addr_of(&mut s.0))),
        group: g_sid.as_mut().map_or(0, |s| nt_types::narrow(addr_of(&mut s.0))),
        dacl: if info & DACL != 0 { nt_types::narrow(dacl_at) } else { 0 },
        sacl: if info & LABEL != 0 { nt_types::narrow(sacl) } else { 0 },
        ..Default::default()
    };
    match t.o.kind {
        Kind::Nt => match k::NtSetSecurityObject(t.o.h, info, addr_of(&mut sd)) {
            0 => SUCCESS,
            s => k::RtlNtStatusToDosError(s),
        },
        Kind::Key => k::RegSetKeySecurity(t.o.h, info, addr_of(&mut sd)),
    }
}

/// Part `p` (the owner or the group) of self-relative descriptor `sd`, if any.
pub(crate) fn read_sid_part(sd: u64, p: Part) -> Option<Sid> {
    match part(sd, p) {
        0 => None,
        p => read_sid(p),
    }
}

/// The checks every set makes first: the parts `info` names have their
/// arguments (inferred), and no SACL (as for a get).
fn set_checks(info: u32, owner: u64, group: u64) -> Result<(), u32> {
    if (info & OWNER != 0 && owner == 0) || (info & GROUP != 0 && group == 0) {
        return Err(ERROR_INVALID_PARAMETER);
    }
    if info & SACL != 0 {
        return Err(ERROR_PRIVILEGE_NOT_HELD);
    }
    Ok(())
}

/// The access a set opens its object with.
fn set_access(info: u32) -> u32 {
    let mut access = READ_CONTROL;
    if info & (OWNER | GROUP | LABEL) != 0 {
        access |= WRITE_OWNER;
    }
    if info & DACL != 0 {
        access |= WRITE_DAC;
    }
    access
}

/// `SetNamedSecurityInfoW`'s and `SetNamedSecurityInfoA`'s common part,
/// `name` UTF-16.
fn set_named(name: u64, ty: u32, info: u32, owner: u64, group: u64, dacl: u64, sacl: u64) -> u32 {
    set_by_name(name, None, ty, info, owner, group, dacl, sacl)
}

/// Set the parts of object `name`, or of the object of a tree `within` says.
#[allow(clippy::too_many_arguments)]
pub(crate) fn set_by_name(
    name: u64,
    within: Option<Within>,
    ty: u32,
    info: u32,
    owner: u64,
    group: u64,
    dacl: u64,
    sacl: u64,
) -> u32 {
    if name == 0 {
        return ERROR_INVALID_PARAMETER;
    }
    let kind = match kind_of(ty, true) {
        Ok(k) => k,
        Err(e) => return e,
    };
    if let Err(e) = set_checks(info, owner, group) {
        return e;
    }
    let access = set_access(info);
    let o = match within {
        Some(w) => open_own(name, w, ty, access),
        None => open_named(name, kind, ty, access),
    };
    let o = match o {
        Ok(o) => o,
        Err(e) => return e,
    };
    let above = |named: Option<Parent>| within.map(|w| Above::Held(w.dir)).or(named.map(Above::Named));
    let t = match kind {
        Kind::Nt => {
            let attrs = k::GetFileAttributesW(name);
            let container = attrs != INVALID_FILE_ATTRIBUTES && attrs & FILE_ATTRIBUTE_DIRECTORY != 0;
            Target { o, parent: above(file_parent(name)), container, mapping: &secdesc::FILE_MAPPING }
        }
        Kind::Key => Target { o, parent: above(key_parent(name, ty)), container: true, mapping: &secdesc::KEY_MAPPING },
    };
    set(&t, info, owner, group, dacl, sacl)
}

/// `DWORD SetNamedSecurityInfoW(LPWSTR pObjectName, SE_OBJECT_TYPE
/// ObjectType, SECURITY_INFORMATION SecurityInfo, PSID psidOwner, PSID
/// psidGroup, PACL pDacl, PACL pSacl)` (Learn). The descriptor is stored
/// with the file (D844: an xattr; a filesystem without user xattrs is
/// `ERROR_NOT_SUPPORTED`) or the key. Existing children that have a
/// descriptor of their own are not updated (`limit
/// security-propagation`); the others inherit from it when read. With
/// `LABEL_SECURITY_INFORMATION` the SACL's label entries are set (D951).
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn SetNamedSecurityInfoW(
    name: Ptr,
    ty: u32,
    info: u32,
    owner: Ptr,
    group: Ptr,
    dacl: Ptr,
    sacl: Ptr,
) -> u32 {
    let name = nt_types::wide(name);
    let owner = nt_types::wide(owner);
    let group = nt_types::wide(group);
    let dacl = nt_types::wide(dacl);
    let sacl = nt_types::wide(sacl);
    set_named(name, ty, info, owner, group, dacl, sacl)
}

/// `SetNamedSecurityInfoA`: as the W form, the name an ANSI string.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn SetNamedSecurityInfoA(
    name: Ptr,
    ty: u32,
    info: u32,
    owner: Ptr,
    group: Ptr,
    dacl: Ptr,
    sacl: Ptr,
) -> u32 {
    let name = nt_types::wide(name);
    let owner = nt_types::wide(owner);
    let group = nt_types::wide(group);
    let dacl = nt_types::wide(dacl);
    let sacl = nt_types::wide(sacl);
    let Some(w) = crate::Wide::from_ansi(name) else { return ERROR_NOT_ENOUGH_MEMORY };
    set_named(w.ptr(), ty, info, owner, group, dacl, sacl)
}

/// `DWORD SetSecurityInfo(HANDLE handle, SE_OBJECT_TYPE ObjectType,
/// SECURITY_INFORMATION SecurityInfo, PSID psidOwner, PSID psidGroup, PACL
/// pDacl, PACL pSacl)` (Learn): as the named form on the handle, with the
/// handle's own access.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn SetSecurityInfo(
    handle: SPtr,
    ty: u32,
    info: u32,
    owner: Ptr,
    group: Ptr,
    dacl: Ptr,
    sacl: Ptr,
) -> u32 {
    let handle = nt_types::wide_s(handle);
    let owner = nt_types::wide(owner);
    let group = nt_types::wide(group);
    let dacl = nt_types::wide(dacl);
    let sacl = nt_types::wide(sacl);
    let kind = match kind_of(ty, false) {
        Ok(k) => k,
        Err(e) => return e,
    };
    if let Err(e) = set_checks(info, owner, group) {
        return e;
    }
    let mapping = if kind == Kind::Key { &secdesc::KEY_MAPPING } else { &secdesc::FILE_MAPPING };
    let t = Target { o: Opened { kind, h: handle, close: false }, parent: None, container: true, mapping };
    set(&t, info, owner, group, dacl, sacl)
}

// ---------------------------------------------------------------------------
// SetEntriesInAcl.

/// `NOT_USED_ACCESS`, `SET_AUDIT_SUCCESS`, `SET_AUDIT_FAILURE`.
const NOT_USED_ACCESS: u32 = 0;
const SET_AUDIT_SUCCESS: u32 = 5;
const SET_AUDIT_FAILURE: u32 = 6;

fn set_entries_in_acl(count: u32, list: u64, old: u64, new_out: u64, wide: bool) -> u32 {
    if new_out == 0 || (count != 0 && list == 0) {
        return ERROR_INVALID_PARAMETER;
    }
    let none: Sid = ([0; sid::length(sid::MAX_SUB_AUTHORITIES)], 0);
    let mut entries = [Entry { mode: 0, mask: 0, inherit: 0, objects: None, sid: none }; MAX_ENTRIES];
    let mut n = 0;
    for i in 0..count as usize {
        let e = GuestPtr::<ExplicitAccess>::new(list).add(i).read();
        match e.access_mode {
            NOT_USED_ACCESS => continue,
            // An audit entry belongs in a SACL: `limit set-entries-audit`.
            SET_AUDIT_SUCCESS | SET_AUDIT_FAILURE => return ERROR_CALL_NOT_IMPLEMENTED,
            _ => {}
        }
        let entry = match explicit_entry(&e, wide) {
            Ok(entry) => entry,
            Err(err) => return err,
        };
        let Some(slot) = entries.get_mut(n) else { return ERROR_NOT_ENOUGH_MEMORY };
        *slot = entry;
        n += 1;
    }
    if n == 0 && old == 0 {
        // Nothing to build: no ACL (Wine's tests, which ran on Windows).
        write_ptr(new_out, 0);
        return SUCCESS;
    }
    let old_at = reader(old);
    let old_acl = (old != 0).then_some(Acl { at: &old_at });
    let entries = &entries[..n];
    let size = match secdesc::set_entries(old_acl, entries, &mut |_, _| {}) {
        Ok(s) => s,
        Err(e) => return e.win32(),
    };
    let Some(block) = LocalBlock::new(size as u64) else { return ERROR_NOT_ENOUGH_MEMORY };
    let dst = GuestPtr::<u8>::new(block.addr());
    let wrote = secdesc::set_entries(old_acl, entries, &mut |o, b| {
        for (i, &v) in b.iter().enumerate() {
            dst.add(o + i).write(v);
        }
    });
    debug_assert_eq!(wrote, Ok(size));
    write_ptr(new_out, block.into_raw());
    SUCCESS
}

/// `DWORD SetEntriesInAclW(ULONG cCountOfExplicitEntries,
/// PEXPLICIT_ACCESS_W pListOfExplicitEntries, PACL OldAcl, PACL *NewAcl)`
/// (Learn): the entries merged into a copy of `OldAcl`
/// (`rtl::secdesc::set_entries`, the merge of `BuildSecurityDescriptorW`),
/// in canonical order, in `LocalAlloc` memory. Trustees as
/// `BuildSecurityDescriptorW`'s (D794, D844, D1282); at most 32 entries.
#[unsafe(no_mangle)]
pub extern "system" fn SetEntriesInAclW(count: u32, list: Ptr, old: Ptr, new_acl: Ptr) -> u32 {
    let list = nt_types::wide(list);
    let old = nt_types::wide(old);
    let new_acl = nt_types::wide(new_acl);
    set_entries_in_acl(count, list, old, new_acl, true)
}

/// `SetEntriesInAclA`: as the W form, trustee names in ANSI.
#[unsafe(no_mangle)]
pub extern "system" fn SetEntriesInAclA(count: u32, list: Ptr, old: Ptr, new_acl: Ptr) -> u32 {
    let list = nt_types::wide(list);
    let old = nt_types::wide(old);
    let new_acl = nt_types::wide(new_acl);
    set_entries_in_acl(count, list, old, new_acl, false)
}
