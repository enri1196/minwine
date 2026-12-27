//! The objects whose security descriptors are read and set (M11, D844): opened
//! by name or given by handle, and what they answer. Files and directories
//! (`SE_FILE_OBJECT`) go through `NtQuerySecurityObject` and
//! `NtSetSecurityObject`, registry keys (`SE_REGISTRY_KEY` and the WOW64 forms)
//! through kernelbase's `RegGetKeySecurity` and `RegSetKeySecurity`, which
//! resolve the predefined keys.

use nt_types::abi::{IoStatusBlock, SecurityDescriptor};
use nt_types::file::fsctl;
use nt_types::{NtStatus, registry};
use rtl::descriptor::{DACL, GROUP, OWNER};
use rtl::secdesc::{self, FILE_MAPPING, KEY_MAPPING, Mapping};

use crate::descriptor::{Parts, SidBytes, sid};
use crate::error::Win32;
use crate::handle::{HKey, Handle};
use crate::imports::{self as k, LocalBlock};
use crate::ptr::{self, Acl, GuestPtr};
use crate::store::{self, Text, Units};

/// `READ_CONTROL`.
pub const READ_CONTROL: u32 = 0x0002_0000;
const SLASH: u16 = b'\\' as u16;

/// `SE_OBJECT_TYPE` (`accctrl.h`), as the program gives it.
#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(transparent)]
pub struct ObjectType(u32);

#[cfg(target_arch = "x86")]
impl crate::ptr::Arg32 for ObjectType {}

/// How an object's descriptor is read and written.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// An NT handle: a file or directory (or another kernel object, which
    /// the NT layer answers for files and keys only).
    Nt,
    /// A registry key handle, a predefined one included.
    Key,
}

impl Kind {
    pub fn mapping(self) -> &'static Mapping {
        match self {
            Kind::Nt => &FILE_MAPPING,
            Kind::Key => &KEY_MAPPING,
        }
    }
}

impl ObjectType {
    const FILE: ObjectType = ObjectType(1);
    const REGISTRY_KEY: ObjectType = ObjectType(4);
    const KERNEL: ObjectType = ObjectType(6);
    const REGISTRY_WOW64_32KEY: ObjectType = ObjectType(12);
    const REGISTRY_WOW64_64KEY: ObjectType = ObjectType(13);

    /// The kind of an object of this type, by name (`named`) or by handle. The
    /// types minwine has no objects of (services, printers, shares, window
    /// objects, the directory service, providers, WMI) are
    /// `ERROR_CALL_NOT_IMPLEMENTED` (`limit security-object-types`); a value
    /// outside `SE_OBJECT_TYPE` is `ERROR_INVALID_PARAMETER` (native run
    /// 52146788941, D1421).
    pub fn kind(self, named: bool) -> Result<Kind, Win32> {
        match self {
            Self::FILE => Ok(Kind::Nt),
            Self::KERNEL if !named => Ok(Kind::Nt),
            Self::REGISTRY_KEY | Self::REGISTRY_WOW64_32KEY | Self::REGISTRY_WOW64_64KEY => Ok(Kind::Key),
            ObjectType(2..=3 | 5..=11) => Err(Win32::CALL_NOT_IMPLEMENTED),
            _ => Err(Win32::INVALID_PARAMETER),
        }
    }

    /// The registry view asked for: `KEY_WOW64_32KEY`, `KEY_WOW64_64KEY` or
    /// none.
    fn view(self) -> u32 {
        match self {
            Self::REGISTRY_WOW64_32KEY => 0x0200,
            Self::REGISTRY_WOW64_64KEY => 0x0100,
            _ => 0,
        }
    }
}

/// The program's name of an object, with its NUL. It is read once, so what is
/// opened and what it is said to be in are of one name. NULL is
/// `ERROR_INVALID_PARAMETER`.
pub fn name(text: Text) -> Result<Units, Win32> {
    with_nul(text.copy(usize::MAX, Win32::INVALID_NAME)?.ok_or(Win32::INVALID_PARAMETER)?)
}

fn with_nul(mut v: Units) -> Result<Units, Win32> {
    v.try_reserve(1).map_err(|_| Win32::NOT_ENOUGH_MEMORY)?;
    v.push(0);
    Ok(v)
}

#[derive(Clone, Copy)]
enum Object {
    Nt(Handle),
    Key(HKey),
}

/// An object whose descriptor is read or written; closed on drop when it was
/// opened here.
pub struct Opened {
    object: Object,
    close: bool,
}

impl Opened {
    /// The program's own `handle`.
    pub fn given(handle: Handle, kind: Kind) -> Opened {
        let object = match kind {
            Kind::Nt => Object::Nt(handle),
            Kind::Key => Object::Key(HKey::from_wide(handle.wide())), // raw-address: the handle of a key, as its kind says
        };
        Opened { object, close: false }
    }

    /// The key it is, `None` for no key.
    pub fn key(&self) -> Option<HKey> {
        match self.object {
            Object::Nt(_) => None,
            Object::Key(h) => Some(h),
        }
    }

    /// Its parts `info`.
    pub fn query(&self, info: u32) -> Result<Descriptor, Win32> {
        let mut need = 0u32;
        // The size is asked first; a descriptor that grows in between is asked
        // again.
        for _ in 0..4 {
            let block = match need {
                0 => None,
                n => Some(LocalBlock::new(n.into()).ok_or(Win32::NOT_ENOUGH_MEMORY)?),
            };
            let at = block.as_ref().map_or(GuestPtr::null(), ptr::block_at);
            let mut got = need;
            let more = match self.object {
                Object::Nt(h) => match k::NtQuerySecurityObject(h, info, at, need, GuestPtr::of(&mut got)) {
                    NtStatus::SUCCESS => false,
                    NtStatus::BUFFER_TOO_SMALL => true,
                    s => return Err(k::RtlNtStatusToDosError(s)),
                },
                Object::Key(h) => match k::RegGetKeySecurity(h, info, at, GuestPtr::of(&mut got)) {
                    Win32::SUCCESS => false,
                    Win32::INSUFFICIENT_BUFFER => true,
                    e => return Err(e),
                },
            };
            match block {
                Some(b) if !more => return Ok(Descriptor(b)),
                _ => need = got.max(need + 1),
            }
        }
        Err(Win32::NOT_ENOUGH_MEMORY)
    }

    /// Set its parts `info` to those of `sd`.
    pub fn set(&self, info: u32, sd: &mut SecurityDescriptor) -> Result<(), Win32> {
        match self.object {
            Object::Nt(h) => match k::NtSetSecurityObject(h, info, GuestPtr::of(sd)) {
                NtStatus::SUCCESS => Ok(()),
                s => Err(k::RtlNtStatusToDosError(s)),
            },
            Object::Key(h) => k::RegSetKeySecurity(h, info, GuestPtr::of(sd)).ok(),
        }
    }
}

impl Drop for Opened {
    fn drop(&mut self) {
        if !self.close {
            return;
        }
        match self.object {
            Object::Nt(h) => {
                k::NtClose(h);
            }
            Object::Key(h) => {
                k::RegCloseKey(h);
            }
        }
    }
}

/// The self-relative descriptor an object answered with.
pub struct Descriptor(LocalBlock);

impl Descriptor {
    fn at(&self) -> GuestPtr<SecurityDescriptor> {
        ptr::block_at(&self.0)
    }

    pub fn parts(&self) -> Parts {
        Parts::of(self.at())
    }

    pub fn owner(&self) -> Option<SidBytes> {
        let p = self.parts().owner;
        if p.is_null() { None } else { sid(p) }
    }

    pub fn group(&self) -> Option<SidBytes> {
        let p = self.parts().group;
        if p.is_null() { None } else { sid(p) }
    }

    /// The DACL, NULL for a descriptor without one and for a NULL one.
    pub fn dacl(&self) -> GuestPtr<Acl> {
        let parts = self.parts();
        if parts.control & secdesc::SE_DACL_PRESENT != 0 { parts.dacl } else { GuestPtr::null() }
    }

    /// The program's now.
    pub fn into_raw(self) -> GuestPtr<SecurityDescriptor> {
        ptr::block_given(self.0)
    }
}

/// The predefined keys an object name starts with (Learn's
/// `SE_OBJECT_TYPE`: `CLASSES_ROOT`, `CURRENT_USER`, `MACHINE`, `USERS`;
/// `CURRENT_CONFIG` is none: native run 52146788941, D1421), ASCII case ignored.
const ROOTS: [(&str, HKey); 4] = [
    ("CLASSES_ROOT", HKey::CLASSES_ROOT),
    ("CURRENT_USER", HKey::CURRENT_USER),
    ("MACHINE", HKey::LOCAL_MACHINE),
    ("USERS", HKey::USERS),
];

/// A key name's predefined key and the path after it (`None` for the root
/// itself); `None` for any other name (a remote `\\computer\...` one
/// included: `limit security-remote-keys`). The name and the path end with
/// their NUL.
fn key_root(name: &[u16]) -> Option<(HKey, Option<&[u16]>)> {
    ROOTS.iter().find_map(|&(text, root)| {
        let (start, rest) = name.split_at_checked(text.len())?;
        let same =
            start.iter().zip(text.bytes()).all(|(&u, b)| u8::try_from(u).is_ok_and(|u| u.eq_ignore_ascii_case(&b)));
        match rest {
            [0, ..] if same => Some((root, None)),
            [SLASH, sub @ ..] if same => Some((root, Some(sub))),
            _ => None,
        }
    })
}

/// Open key `sub` below `root` (`None`: the root) with `options` and `sam`.
fn open_key(root: HKey, sub: Option<&[u16]>, options: u32, sam: u32) -> Result<Opened, Win32> {
    let mut h = HKey::NULL;
    k::RegOpenKeyExW(root, sub.map_or(GuestPtr::null(), ptr::start_of), options, sam, GuestPtr::of(&mut h)).ok()?;
    // A root comes back as its predefined value, which is not closed.
    Ok(Opened { object: Object::Key(h), close: h != root })
}

fn open_file(name: &[u16], access: u32) -> Result<Opened, Win32> {
    /// `FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE`,
    /// `OPEN_EXISTING`, `FILE_FLAG_BACKUP_SEMANTICS` (a directory opens too).
    const SHARE_ALL: u32 = 0x7;
    const OPEN_EXISTING: u32 = 3;
    const BACKUP_SEMANTICS: u32 = 0x0200_0000;
    let (name, sa) = (ptr::start_of(name), GuestPtr::null());
    let h = k::CreateFileW(name, access, SHARE_ALL, sa, OPEN_EXISTING, BACKUP_SEMANTICS, Handle::NULL);
    if h == INVALID_HANDLE_VALUE {
        return Err(k::GetLastError());
    }
    Ok(Opened { object: Object::Nt(h), close: true })
}

pub const INVALID_HANDLE_VALUE: Handle = Handle::from_wide(u64::MAX);

/// Open the object `name` (with its NUL) of type `ty` with `access`.
pub fn open_named(name: &[u16], ty: ObjectType, access: u32) -> Result<Opened, Win32> {
    match ty.kind(true)? {
        Kind::Nt => open_file(name, access),
        Kind::Key => {
            let (root, sub) = key_root(name).ok_or(Win32::INVALID_PARAMETER)?;
            open_key(root, sub, 0, access | ty.view())
        }
    }
}

/// Where an object of a tree stands: the container that is held open, and
/// where in the object's full name its own, the last part, starts.
#[derive(Clone, Copy)]
pub struct Within<'a> {
    pub dir: &'a Opened,
    pub leaf: usize,
}

/// [`open_named`] for an object of a tree: the one that stands in the open
/// container, never what a link leads to, which may be outside the tree
/// (D1282). Whatever the container's name leads to by now, only an object of
/// that container is opened (D1284). A link key opens itself. A link to a file or
/// directory is `ERROR_NOT_SUPPORTED`: the host keeps no descriptor for a symlink.
pub fn open_own(name: &[u16], within: Within, ty: ObjectType, access: u32) -> Result<Opened, Win32> {
    let mut dir = match within.dir.object {
        Object::Key(dir) => {
            let leaf = name.get(within.leaf..).ok_or(Win32::INVALID_PARAMETER)?;
            return open_key(dir, Some(leaf), registry::options::OPEN_LINK, access | ty.view());
        }
        // A `u64` in both widths (D1284).
        Object::Nt(dir) => dir.wide(),
    };
    let o = open_file(name, access)?;
    let Object::Nt(h) = o.object else { return Err(Win32::INVALID_PARAMETER) };
    let (mut own, mut iosb) = (0u32, IoStatusBlock::default());
    let (iosb, dir, own_at) = (GuestPtr::of(&mut iosb), GuestPtr::of(&mut dir).cast(), GuestPtr::of(&mut own).cast());
    match k::NtFsControlFile(h, Handle::NULL, 0, 0, iosb, fsctl::MINWINE_OWN_NAME, dir, 8, own_at, 4) {
        NtStatus::SUCCESS if own != 0 => Ok(o),
        NtStatus::SUCCESS => Err(Win32::NOT_SUPPORTED),
        s => Err(k::RtlNtStatusToDosError(s)),
    }
}

/// The attributes of the file `name`.
pub fn attributes(name: &[u16]) -> Result<u32, Win32> {
    const INVALID_FILE_ATTRIBUTES: u32 = u32::MAX;
    match k::GetFileAttributesW(ptr::start_of(name)) {
        INVALID_FILE_ATTRIBUTES => Err(k::GetLastError()),
        a => Ok(a),
    }
}

/// `FILE_ATTRIBUTE_DIRECTORY`.
pub const FILE_ATTRIBUTE_DIRECTORY: u32 = 0x10;

/// The full path of file `name`, `None` for a name that has none. A path that
/// grows meanwhile (another thread changes the current directory) is asked for
/// again.
fn full_path(name: &[u16]) -> Result<Option<Units>, Win32> {
    let mut v = store::new_units();
    loop {
        let at = if v.is_empty() { GuestPtr::null() } else { ptr::start_of_mut(&mut v) };
        let n = k::GetFullPathNameW(ptr::start_of(name), v.len() as u32, at, GuestPtr::null()) as usize;
        if n == 0 {
            return Ok(None);
        }
        if n < v.len() {
            v.truncate(n);
            return Ok(Some(v));
        }
        v.try_reserve_exact(n + 1 - v.len()).map_err(|_| Win32::NOT_ENOUGH_MEMORY)?;
        v.resize(n + 1, 0);
    }
}

/// The full path, with its NUL, of file `name`'s directory; `None` at a
/// volume's root or for a name that has no full path.
fn file_parent(name: &[u16]) -> Result<Option<Units>, Win32> {
    let Some(mut path) = full_path(name)? else { return Ok(None) };
    let sep = |c: &u16| *c == SLASH || *c == u16::from(b'/');
    let end = path.iter().rposition(|c| !sep(c)).map_or(0, |i| i + 1);
    let Some(cut) = path[..end].iter().rposition(sep) else { return Ok(None) };
    // A drive's root keeps its separator: `C:\dir`'s parent is `C:\`.
    let end = if cut == 2 && path[1] == u16::from(b':') { 3 } else { cut };
    if end == 0 {
        return Ok(None);
    }
    path.truncate(end);
    with_nul(path).map(Some)
}

/// The name, with its NUL, of the container of the object `name` of kind
/// `kind`: a file's full path up to its last part, a key's name up to its last
/// part. `None` for one that is in no other.
pub fn parent(name: &[u16], kind: Kind) -> Result<Option<Units>, Win32> {
    if kind == Kind::Nt {
        return file_parent(name);
    }
    let name = name.strip_suffix(&[0]).unwrap_or(name);
    let end = name.iter().rposition(|&u| u != SLASH).map_or(0, |i| i + 1);
    match name[..end].iter().rposition(|&u| u == SLASH) {
        Some(cut) => with_nul(store::copy_units(&name[..cut])?).map(Some),
        None => Ok(None),
    }
}

/// What `r` found, `None` when it could not be read. That there was no memory
/// for it stays an error: it says nothing of the object.
pub fn readable<T>(r: Result<T, Win32>) -> Result<Option<T>, Win32> {
    match r {
        Ok(t) => Ok(Some(t)),
        Err(Win32::NOT_ENOUGH_MEMORY) => Err(Win32::NOT_ENOUGH_MEMORY),
        Err(_) => Ok(None),
    }
}

/// The owner, the group and the DACL.
pub const OWNER_GROUP_DACL: u32 = OWNER | GROUP | DACL;
