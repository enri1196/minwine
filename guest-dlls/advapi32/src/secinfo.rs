//! An object's security descriptor by name or handle (M11, D844):
//! `GetNamedSecurityInfoA/W`, `GetSecurityInfo`, `SetNamedSecurityInfoA/W` and
//! `SetSecurityInfo`. a target program Part I reads and sets its save folder's
//! DACL with them. On Windows they are ntmarta's, reached through advapi32;
//! minwine has no ntmarta.dll, so advapi32 holds them.
//!
//! Each function returns a Win32 error, `ERROR_SUCCESS` on success (Learn).
//! Descriptors handed out are self-relative, in `LocalAlloc` memory the caller
//! frees with `LocalFree`, and the part pointers point into them.

use nt_types::abi::SecurityDescriptor;
use rtl::descriptor::{DACL, GROUP, LABEL, OWNER, PROTECTED_DACL, PROTECTED_SACL, SACL, UNPROTECTED_DACL};
use rtl::descriptor::{SE_SACL_AUTO_INHERITED, SE_SACL_PROTECTED};
use rtl::secdesc::{self, Child, Mapping, SE_DACL_PRESENT, SE_SACL_PRESENT};

use crate::descriptor::{AclCopy, SidBytes, valid_sid};
use crate::error::{self, Win32};
use crate::handle::Handle;
use crate::object::{
    self, Descriptor, FILE_ATTRIBUTE_DIRECTORY, Kind, OWNER_GROUP_DACL, ObjectType, Opened, READ_CONTROL, Within,
    open_named, open_own, readable,
};
use crate::ptr::{self, Acl, GuestPtr, Sid};
use crate::store::{self, Bytes, Text, Units};

/// Where a get stores what it is asked for (`ppsidOwner`, `ppsidGroup`,
/// `ppDacl`, `ppSacl`, `ppSecurityDescriptor`), NULL for what is not wanted.
struct Outs {
    owner: GuestPtr<GuestPtr<Sid>>,
    group: GuestPtr<GuestPtr<Sid>>,
    dacl: GuestPtr<GuestPtr<Acl>>,
    sacl: GuestPtr<GuestPtr<Acl>>,
    sd: GuestPtr<GuestPtr<SecurityDescriptor>>,
}

impl Outs {
    /// They are enough for `info` (inferred from Wine's tests, which ran on
    /// Windows): a descriptor pointer, or a pointer for each part asked for, at
    /// least one.
    fn enough(&self, info: u32) -> bool {
        if !self.sd.is_null() {
            return true;
        }
        let given = [
            (OWNER, !self.owner.is_null()),
            (GROUP, !self.group.is_null()),
            (DACL, !self.dacl.is_null()),
            (SACL, !self.sacl.is_null()),
        ];
        given.iter().any(|g| g.1) && given.iter().all(|&(bit, given)| given || info & bit == 0)
    }

    /// Hand `d` out, a part it lacks as NULL. Without a pointer for the
    /// descriptor it is never freed: the caller has nothing to free it by.
    fn give(self, d: Descriptor) {
        fn put<T>(out: GuestPtr<GuestPtr<T>>, p: GuestPtr<T>) {
            if !out.is_null() {
                out.write(p);
            }
        }
        let parts = d.parts();
        put(self.owner, parts.owner);
        put(self.group, parts.group);
        put(self.dacl, parts.dacl);
        put(self.sacl, parts.sacl);
        put(self.sd, d.into_raw());
    }
}

fn get_named(name: Text, ty: ObjectType, info: u32, outs: Outs) -> Result<(), Win32> {
    if name.is_null() {
        return Err(Win32::INVALID_PARAMETER);
    }
    ty.kind(true)?;
    if !outs.enough(info) {
        return Err(Win32::INVALID_PARAMETER);
    }
    if info & SACL != 0 {
        // The SACL needs ACCESS_SYSTEM_SECURITY, which needs
        // SeSecurityPrivilege; the token holds none (D798, D844).
        return Err(error::PRIVILEGE_NOT_HELD);
    }
    let object = open_named(&object::name(name)?, ty, READ_CONTROL)?;
    outs.give(object.query(info)?);
    Ok(())
}

/// `DWORD GetNamedSecurityInfoW(LPCWSTR pObjectName, SE_OBJECT_TYPE
/// ObjectType, SECURITY_INFORMATION SecurityInfo, PSID *ppsidOwner, PSID
/// *ppsidGroup, PACL *ppDacl, PACL *ppSacl, PSECURITY_DESCRIPTOR
/// *ppSecurityDescriptor)` (Learn).
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn GetNamedSecurityInfoW(
    name: GuestPtr<u16>,
    ty: ObjectType,
    info: u32,
    owner: GuestPtr<GuestPtr<Sid>>,
    group: GuestPtr<GuestPtr<Sid>>,
    dacl: GuestPtr<GuestPtr<Acl>>,
    sacl: GuestPtr<GuestPtr<Acl>>,
    sd: GuestPtr<GuestPtr<SecurityDescriptor>>,
) -> Win32 {
    get_named(name.into(), ty, info, Outs { owner, group, dacl, sacl, sd }).into()
}

/// `GetNamedSecurityInfoA`: as the W form, the name an ANSI string.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn GetNamedSecurityInfoA(
    name: GuestPtr<u8>,
    ty: ObjectType,
    info: u32,
    owner: GuestPtr<GuestPtr<Sid>>,
    group: GuestPtr<GuestPtr<Sid>>,
    dacl: GuestPtr<GuestPtr<Acl>>,
    sacl: GuestPtr<GuestPtr<Acl>>,
    sd: GuestPtr<GuestPtr<SecurityDescriptor>>,
) -> Win32 {
    get_named(name.into(), ty, info, Outs { owner, group, dacl, sacl, sd }).into()
}

/// `DWORD GetSecurityInfo(HANDLE handle, SE_OBJECT_TYPE ObjectType,
/// SECURITY_INFORMATION SecurityInfo, PSID *ppsidOwner, PSID *ppsidGroup,
/// PACL *ppDacl, PACL *ppSacl, PSECURITY_DESCRIPTOR *ppSecurityDescriptor)`
/// (Learn): the handle's own access decides; a SACL without
/// `ACCESS_SYSTEM_SECURITY` is `ERROR_ACCESS_DENIED`.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn GetSecurityInfo(
    handle: Handle,
    ty: ObjectType,
    info: u32,
    owner: GuestPtr<GuestPtr<Sid>>,
    group: GuestPtr<GuestPtr<Sid>>,
    dacl: GuestPtr<GuestPtr<Acl>>,
    sacl: GuestPtr<GuestPtr<Acl>>,
    sd: GuestPtr<GuestPtr<SecurityDescriptor>>,
) -> Win32 {
    let outs = Outs { owner, group, dacl, sacl, sd };
    let got = ty.kind(false).and_then(|kind| {
        if !outs.enough(info) {
            return Err(Win32::INVALID_PARAMETER);
        }
        Opened::given(handle, kind).query(info)
    });
    got.map(|d| outs.give(d)).into()
}

// ---------------------------------------------------------------------------
// Setting.

/// What a set is asked to change: `info` says which of the parts.
#[derive(Clone, Copy)]
pub struct Change {
    pub info: u32,
    pub owner: GuestPtr<Sid>,
    pub group: GuestPtr<Sid>,
    pub dacl: GuestPtr<Acl>,
    pub sacl: GuestPtr<Acl>,
}

/// What an object's DACL inherits from.
enum Above<'a> {
    /// The name of a named object's container, with its NUL, and its type.
    Named(Units, ObjectType),
    /// The container a tree call holds open.
    Held(&'a Opened),
}

impl Above<'_> {
    /// Its descriptor (the DACL asked for); `None` when it cannot be read,
    /// which leaves nothing to inherit (inferred).
    fn descriptor(&self) -> Result<Option<Descriptor>, Win32> {
        readable(match self {
            Above::Named(name, ty) => open_named(name, *ty, READ_CONTROL).and_then(|o| o.query(DACL)),
            Above::Held(o) => o.query(DACL),
        })
    }
}

/// The DACL a set gives a named object that is not protected (D844):
/// `own`'s explicit entries, then what the parent's DACL passes down to a
/// child of this kind (`rtl::secdesc::inherit`, Learn's "ACE inheritance
/// rules").
fn reinherit(own: &AclCopy, parent: Option<Descriptor>, child: &Child) -> Result<Bytes, Win32> {
    let parent = match parent.as_ref().map(Descriptor::dacl).filter(|p| !p.is_null()) {
        Some(p) => Some(AclCopy::read(p)?),
        None => None,
    };
    let (own_at, parent_at) = (own.at(), parent.as_ref().map(AclCopy::at));
    let own = Some(secdesc::Acl { at: &own_at });
    let parent = parent_at.as_ref().map(|at| secdesc::Acl { at });
    store::collect(|put| secdesc::inherit(own, parent, child, put).map_err(|e| Win32(e.win32())))
}

/// The object a set acts on: opened, what it is in (named objects), whether
/// it is a container, and its type's generic mapping.
struct Target<'a> {
    o: Opened,
    above: Option<Above<'a>>,
    container: bool,
    mapping: &'static Mapping,
}

impl Target<'_> {
    /// Make change `c`. The DACL's protection is the one `info` names
    /// (`PROTECTED_DACL_SECURITY_INFORMATION`,
    /// `UNPROTECTED_DACL_SECURITY_INFORMATION`), else the object's own. A
    /// DACL that is not protected gets the parent's inheritable entries after
    /// its explicit ones and `SE_DACL_AUTO_INHERITED` (Learn's
    /// `SetNamedSecurityInfoW` remarks); without a parent (a handle) the DACL
    /// is set as given (`limit security-handle-inherit`).
    fn set(&self, c: &Change) -> Result<(), Win32> {
        let info = c.info;
        let sid = |bit: u32, p: GuestPtr<Sid>| (info & bit != 0).then(|| valid_sid(p)).transpose();
        let (owner, group) = (sid(OWNER, c.owner)?, sid(GROUP, c.group)?);
        let mut control = 0u16;
        let mut merged = None;
        if info & DACL != 0 {
            let (more, dacl) = self.dacl(c, owner, group)?;
            control |= SE_DACL_PRESENT | more;
            merged = dacl;
        }
        // The mandatory label (D951): the SACL's label entries, auto-inherited
        // unless protected (native run 50122810967 read `S:AI(ML;...)` back).
        if info & LABEL != 0 {
            control |= SE_SACL_PRESENT;
            control |= if info & PROTECTED_SACL != 0 { SE_SACL_PROTECTED } else { SE_SACL_AUTO_INHERITED };
        }
        let sid = |s: &Option<SidBytes>| s.as_ref().map_or(0, |s| ptr::start_of(&s.0).arg());
        let dacl = merged.as_ref().map_or(c.dacl.arg(), |b| ptr::start_of(b).arg());
        let mut sd = SecurityDescriptor {
            revision: 1,
            control,
            owner: sid(&owner),
            group: sid(&group),
            dacl: if info & DACL != 0 { dacl } else { 0 },
            sacl: if info & LABEL != 0 { c.sacl.arg() } else { 0 },
            ..Default::default()
        };
        self.o.set(info, &mut sd)
    }

    /// The DACL's control bits, and the DACL itself where it is not the one
    /// given.
    fn dacl(
        &self,
        c: &Change,
        owner: Option<SidBytes>,
        group: Option<SidBytes>,
    ) -> Result<(u16, Option<Bytes>), Win32> {
        // The object's own control, owner and group (for CREATOR OWNER and
        // CREATOR GROUP); a handle without READ_CONTROL reads as nothing.
        let current = readable(self.o.query(OWNER_GROUP_DACL))?;
        let current_control = current.as_ref().map_or(0, |d| d.parts().control);
        let protected = c.info & PROTECTED_DACL != 0
            || (c.info & UNPROTECTED_DACL == 0 && current_control & secdesc::SE_DACL_PROTECTED != 0);
        if protected {
            // A named object keeps its DACL marked auto-inherited (D951:
            // run 50122810967 read `D:PAI` back after icacls protected one).
            let marked = if self.above.is_some() { secdesc::SE_DACL_AUTO_INHERITED } else { 0 };
            return Ok((secdesc::SE_DACL_PROTECTED | marked, None));
        }
        let Some(above) = &self.above else {
            return Ok((current_control & secdesc::SE_DACL_AUTO_INHERITED, None));
        };
        if c.dacl.is_null() {
            return Ok((secdesc::SE_DACL_AUTO_INHERITED, None));
        }
        let owner = owner.or_else(|| current.as_ref()?.owner());
        let group = group.or_else(|| current.as_ref()?.group());
        let child =
            Child { container: self.container, mapping: self.mapping, owner: owner.as_ref(), group: group.as_ref() };
        let merged = reinherit(&AclCopy::read(c.dacl)?, above.descriptor()?, &child)?;
        Ok((secdesc::SE_DACL_AUTO_INHERITED, Some(merged)))
    }
}

/// The checks every set makes first: the parts `info` names have their
/// arguments (inferred), and no SACL (as for a get).
fn set_checks(c: &Change) -> Result<(), Win32> {
    if (c.info & OWNER != 0 && c.owner.is_null()) || (c.info & GROUP != 0 && c.group.is_null()) {
        return Err(Win32::INVALID_PARAMETER);
    }
    if c.info & SACL != 0 {
        return Err(error::PRIVILEGE_NOT_HELD);
    }
    Ok(())
}

/// The access a set opens its object with.
fn set_access(info: u32) -> u32 {
    /// `WRITE_DAC`, `WRITE_OWNER`.
    const WRITE_DAC: u32 = 0x0004_0000;
    const WRITE_OWNER: u32 = 0x0008_0000;
    let mut access = READ_CONTROL;
    if info & (OWNER | GROUP | LABEL) != 0 {
        access |= WRITE_OWNER;
    }
    if info & DACL != 0 {
        access |= WRITE_DAC;
    }
    access
}

/// Change object `name` (with its NUL), or the object of a tree `within` says.
pub fn set_by_name(name: &[u16], within: Option<Within>, ty: ObjectType, c: &Change) -> Result<(), Win32> {
    let kind = ty.kind(true)?;
    set_checks(c)?;
    let access = set_access(c.info);
    let o = match within {
        Some(w) => open_own(name, w, ty, access)?,
        None => open_named(name, ty, access)?,
    };
    let above = match within {
        Some(w) => Some(Above::Held(w.dir)),
        None => object::parent(name, kind)?.map(|parent| Above::Named(parent, ty)),
    };
    let container = kind == Kind::Key || object::attributes(name).is_ok_and(|a| a & FILE_ATTRIBUTE_DIRECTORY != 0);
    Target { o, above, container, mapping: kind.mapping() }.set(c)
}

fn set_named(name: Text, ty: ObjectType, c: Change) -> Result<(), Win32> {
    if name.is_null() {
        return Err(Win32::INVALID_PARAMETER);
    }
    set_by_name(&object::name(name)?, None, ty, &c)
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
    name: GuestPtr<u16>,
    ty: ObjectType,
    info: u32,
    owner: GuestPtr<Sid>,
    group: GuestPtr<Sid>,
    dacl: GuestPtr<Acl>,
    sacl: GuestPtr<Acl>,
) -> Win32 {
    set_named(name.into(), ty, Change { info, owner, group, dacl, sacl }).into()
}

/// `SetNamedSecurityInfoA`: as the W form, the name an ANSI string.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn SetNamedSecurityInfoA(
    name: GuestPtr<u8>,
    ty: ObjectType,
    info: u32,
    owner: GuestPtr<Sid>,
    group: GuestPtr<Sid>,
    dacl: GuestPtr<Acl>,
    sacl: GuestPtr<Acl>,
) -> Win32 {
    set_named(name.into(), ty, Change { info, owner, group, dacl, sacl }).into()
}

/// `DWORD SetSecurityInfo(HANDLE handle, SE_OBJECT_TYPE ObjectType,
/// SECURITY_INFORMATION SecurityInfo, PSID psidOwner, PSID psidGroup, PACL
/// pDacl, PACL pSacl)` (Learn): as the named form on the handle, with the
/// handle's own access.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn SetSecurityInfo(
    handle: Handle,
    ty: ObjectType,
    info: u32,
    owner: GuestPtr<Sid>,
    group: GuestPtr<Sid>,
    dacl: GuestPtr<Acl>,
    sacl: GuestPtr<Acl>,
) -> Win32 {
    let c = Change { info, owner, group, dacl, sacl };
    let set = ty.kind(false).and_then(|kind| {
        set_checks(&c)?;
        let o = Opened::given(handle, kind);
        Target { o, above: None, container: true, mapping: kind.mapping() }.set(&c)
    });
    set.into()
}
