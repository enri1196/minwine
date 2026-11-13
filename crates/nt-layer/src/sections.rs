//! File sections (D170): `NtCreateSection`, `NtOpenSection`, and the access
//! and protection checks of `NtMapViewOfSection`.
//!
//! - A handle holds a [`SectionObject`]: the shared [`SectionCore`] and the
//!   optional NT name. The namespace holds it weakly, so a name goes away
//!   with the last handle, as on Windows.
//! - The core owns the host backing (`sys::mm::Backing`): a private
//!   duplicate of the file's descriptor or a memfd. A view holds only the
//!   backing, through the runtime's VA manager, so closing the file handle
//!   or every section handle never affects a live view. The section never
//!   holds the file object, which would delay delete-on-close and the last
//!   handle's lock release beyond the last file handle.
//! - Creation runs in three phases: checks under the NT-layer lock, host
//!   work (`fstat`, extension, the duplicate or memfd) without it under the
//!   file's I/O mutex, then the handle and name under the lock again
//!   ([`Unblocked::Finish`](crate::Unblocked::Finish)). No host syscall in
//!   this module runs under the NT-layer lock.
//! - The mapped-file [`Registry`] marks inodes with a live backing, from a
//!   section or a view; truncating such a file fails with
//!   `STATUS_USER_MAPPED_FILE` ([`crate::files`]).

use std::collections::HashMap;
use std::os::unix::fs::MetadataExt;
use std::sync::{Arc, Mutex, Weak};

use guest_mem::GuestPtr;
use nt_abi::{NtReply, ObjectAttributes};
use nt_types::file::{OBJ_CASE_INSENSITIVE, access as acc};
use nt_types::memory::{
    MEM_TOP_DOWN, PAGE_EXECUTE, PAGE_EXECUTE_READ, PAGE_EXECUTE_READWRITE, PAGE_EXECUTE_WRITECOPY, PAGE_NOACCESS,
    PAGE_READONLY, PAGE_READWRITE, PAGE_WRITECOPY,
};
use nt_types::section::{self as s, sec};
use nt_types::{Handle, NtStatus};
use sys::mm::Backing;

use crate::handles::{Entry, FileObject};
use crate::waits::{Named, new_entry, object_name};
use crate::{CallCtx, Handled, NtLayer, Object};

/// What every handle and view of one section shares.
#[derive(Debug)]
pub struct SectionCore {
    pub backing: Arc<Backing>,
    /// The exact size in bytes.
    pub size: u64,
    /// The section's `PAGE_*` protection.
    pub protection: u32,
    /// A file section, not a pagefile one.
    pub file: bool,
}

/// A section as handles see it.
#[derive(Debug)]
pub struct SectionObject {
    pub core: Arc<SectionCore>,
    /// The full NT name (`\BaseNamedObjects\x`), for a named section.
    pub name: Option<String>,
}

/// The inodes with a live backing: a section, or a view whose section is
/// gone. The lock is short and no syscall runs under it.
#[derive(Clone, Debug, Default)]
pub struct Registry(Arc<Mutex<Inodes>>);

/// (device, inode) to the backings of that file.
type Inodes = HashMap<(u64, u64), Vec<Weak<Backing>>>;

impl Registry {
    pub(crate) fn insert(&self, inode: (u64, u64), backing: &Arc<Backing>) {
        let mut map = self.0.lock().unwrap_or_else(|p| p.into_inner());
        map.retain(|_, v| {
            v.retain(|w| w.strong_count() > 0);
            !v.is_empty()
        });
        map.entry(inode).or_default().push(Arc::downgrade(backing));
    }

    /// Does a section or a view still map the file?
    pub fn is_mapped(&self, inode: (u64, u64)) -> bool {
        let map = self.0.lock().unwrap_or_else(|p| p.into_inner());
        map.get(&inode).is_some_and(|v| v.iter().any(|w| w.strong_count() > 0))
    }
}

/// The seven protections a section or a view can have.
pub fn valid_protection(p: u32) -> bool {
    matches!(
        p,
        PAGE_READONLY
            | PAGE_READWRITE
            | PAGE_WRITECOPY
            | PAGE_EXECUTE
            | PAGE_EXECUTE_READ
            | PAGE_EXECUTE_READWRITE
            | PAGE_EXECUTE_WRITECOPY
    )
}

fn executable(p: u32) -> bool {
    matches!(p, PAGE_EXECUTE | PAGE_EXECUTE_READ | PAGE_EXECUTE_READWRITE | PAGE_EXECUTE_WRITECOPY)
}

/// Writes reach the file (copy-on-write ones do not).
fn writes_through(p: u32) -> bool {
    matches!(p, PAGE_READWRITE | PAGE_EXECUTE_READWRITE)
}

/// `PAGE_WRITECOPY` or `PAGE_EXECUTE_WRITECOPY`: a private view.
pub fn write_copy(p: u32) -> bool {
    matches!(p, PAGE_WRITECOPY | PAGE_EXECUTE_WRITECOPY)
}

/// The file access a section protection needs (CreateFileMapping).
fn file_access_for(protection: u32) -> u32 {
    if protection == PAGE_EXECUTE {
        return acc::FILE_EXECUTE;
    }
    let mut need = acc::FILE_READ_DATA;
    if writes_through(protection) {
        need |= acc::FILE_WRITE_DATA;
    }
    if executable(protection) {
        need |= acc::FILE_EXECUTE;
    }
    need
}

/// Does a section handle's access allow a view with protection `p`?
fn handle_allows(granted: u32, p: u32) -> bool {
    let data = match p {
        PAGE_NOACCESS | PAGE_READONLY | PAGE_WRITECOPY | PAGE_EXECUTE_READ | PAGE_EXECUTE_WRITECOPY => {
            granted & s::MAP_READ != 0
        }
        PAGE_READWRITE | PAGE_EXECUTE_READWRITE => granted & s::MAP_WRITE != 0,
        _ => true,
    };
    let exec = !executable(p) || granted & s::MAP_EXECUTE != 0;
    data && exec
}

/// The views a section protection allows (D170).
pub fn view_allowed(section: u32, view: u32) -> bool {
    s::view_compatible(section, view)
}

/// A host error of section creation as the status Windows gives.
fn host_status(e: &std::io::Error) -> NtStatus {
    const ENOMEM: i32 = 12;
    const ENFILE: i32 = 23;
    const EMFILE: i32 = 24;
    const EFBIG: i32 = 27;
    const ENOSPC: i32 = 28;
    const EDQUOT: i32 = 122;
    match e.raw_os_error() {
        Some(EMFILE | ENFILE) => NtStatus::TOO_MANY_OPENED_FILES,
        Some(ENOMEM) => NtStatus::NO_MEMORY,
        Some(ENOSPC | EDQUOT) => NtStatus::DISK_FULL,
        Some(EFBIG) => NtStatus::SECTION_TOO_BIG,
        _ => NtStatus::UNSUCCESSFUL,
    }
}

/// What a create or open hands out: a handle to an existing named section.
fn open_existing(
    b: &mut NtLayer,
    existing: Arc<SectionObject>,
    granted: u32,
    attributes: u32,
    status: NtStatus,
    handle_out: GuestPtr<Handle>,
) -> Result<NtReply, NtStatus> {
    let handle = b.handles.insert_entry(new_entry(Object::Section(existing), granted, attributes))?;
    Ok(NtReply::Handle { status, handle, handle_out, extra: Vec::new() })
}

/// An existing name met by a create: the reply, or `None` if it is free.
fn existing_name(
    b: &mut NtLayer,
    name: &str,
    attributes: u32,
    granted: u32,
    handle_out: GuestPtr<Handle>,
) -> Option<Result<NtReply, NtStatus>> {
    let existing = b.names.find(name, attributes & OBJ_CASE_INSENSITIVE != 0)?;
    if attributes & nt_types::sync::OBJ_OPENIF == 0 {
        return Some(Err(NtStatus::OBJECT_NAME_COLLISION));
    }
    Some(match existing {
        Named::Section(sec) => open_existing(b, sec, granted, attributes, NtStatus::OBJECT_NAME_EXISTS, handle_out),
        Named::Sync(_) | Named::Port(_) => Err(NtStatus::OBJECT_TYPE_MISMATCH),
    })
}

/// The arguments of `NtCreateSection`.
#[derive(Debug)]
pub struct CreateSection<'a> {
    pub handle_out: GuestPtr<Handle>,
    pub access: u32,
    pub object: Option<&'a ObjectAttributes>,
    pub max_size: Option<u64>,
    pub protection: u32,
    pub attributes: u32,
    pub file: Handle,
}

/// `NtCreateSection`, phase 1 (under the NT-layer lock): every check that
/// needs no host call, in D170's order.
pub(crate) fn create(b: &mut NtLayer, _ctx: &CallCtx, req: CreateSection<'_>) -> Result<Handled, NtStatus> {
    let obj_attributes = req.object.map_or(0, |o| o.attributes);
    let name = match req.object {
        Some(o) => object_name(b, o)?,
        None => None,
    };
    let a = req.attributes & !1; // SEC_COMMIT|1 was observed to succeed (D173).
    if a == 0 || a & !sec::KNOWN != 0 || a & (sec::COMMIT | sec::RESERVE) == sec::COMMIT | sec::RESERVE {
        return Err(NtStatus::INVALID_PARAMETER_6);
    }
    if a & sec::LARGE_PAGES != 0 {
        return Err(NtStatus::PRIVILEGE_NOT_HELD);
    }
    if a & !sec::COMMIT != 0 {
        // Image, reserved, large-page, uncached and write-combined
        // sections are out of scope (D170): fail visibly.
        return Err(NtStatus::NOT_SUPPORTED);
    }
    if !valid_protection(req.protection) {
        return Err(NtStatus::INVALID_PAGE_PROTECTION);
    }
    let granted = s::MAPPING.map(req.access) & s::VALID_ACCESS;
    if let Some(n) = &name
        && let Some(r) = existing_name(b, n, obj_attributes, granted, req.handle_out)
    {
        return r.map(Handled::Reply);
    }
    let file = match req.file {
        Handle::NULL => None,
        h if h.is_pseudo() => return Err(NtStatus::OBJECT_TYPE_MISMATCH),
        h => {
            let e = b.handles.get(h)?;
            let f = match &e.object {
                Object::File(f) if !f.is_dir && f.pipe.is_none() => f.clone(),
                Object::File(_) | Object::StdStream(_) | Object::NullDevice | Object::NamedPipeRoot => {
                    return Err(NtStatus::INVALID_FILE_FOR_SECTION);
                }
                _ => return Err(NtStatus::OBJECT_TYPE_MISMATCH),
            };
            let need = file_access_for(req.protection);
            if e.access.0 & need != need {
                return Err(NtStatus::ACCESS_DENIED);
            }
            Some(f)
        }
    };
    if file.is_none() {
        let size = req.max_size.filter(|&s| s != 0).ok_or(NtStatus::INVALID_PARAMETER_4)?;
        if size > s::MAX_PAGEFILE_SIZE || size.checked_next_multiple_of(nt_types::layout::PAGE_SIZE).is_none() {
            return Err(NtStatus::SECTION_TOO_BIG);
        }
    }
    Ok(Handled::Block(crate::Blocking::Section(SectionOp {
        file,
        max_size: req.max_size,
        protection: req.protection,
        registry: b.sections.clone(),
        pending: Pending { name, granted, attributes: obj_attributes, handle_out: req.handle_out },
    })))
}

/// What phase 3 needs besides the core.
#[derive(Debug)]
struct Pending {
    name: Option<String>,
    granted: u32,
    attributes: u32,
    handle_out: GuestPtr<Handle>,
}

/// `NtCreateSection`, phase 2: the host work, without the NT-layer lock.
#[derive(Debug)]
pub struct SectionOp {
    file: Option<Arc<FileObject>>,
    max_size: Option<u64>,
    protection: u32,
    registry: Registry,
    pending: Pending,
}

/// A section made by phase 2, for phase 3 to publish.
#[derive(Debug)]
pub struct Prepared {
    core: Arc<SectionCore>,
    pending: Pending,
}

impl SectionOp {
    pub fn run(self) -> Result<Prepared, NtStatus> {
        let core = match &self.file {
            None => {
                let size = self.max_size.expect("checked in phase 1");
                let backing = Backing::anonymous(size).map_err(|e| host_status(&e))?;
                SectionCore { backing: Arc::new(backing), size, protection: self.protection, file: false }
            }
            Some(f) => {
                // The file's I/O mutex makes the extension atomic with
                // truncation's mapped-file check (D95, D170).
                let _io = f.io.lock().unwrap_or_else(|p| p.into_inner());
                let m = f.file.metadata().map_err(|e| host_status(&e))?;
                let (len, dev, ino) = (m.len(), m.dev(), m.ino());
                let size = match self.max_size {
                    None | Some(0) => len,
                    Some(size) => size,
                };
                if size == 0 {
                    return Err(NtStatus::MAPPED_FILE_SIZE_ZERO);
                }
                if size > len {
                    if !writes_through(self.protection) || size > i64::MAX as u64 {
                        return Err(NtStatus::SECTION_TOO_BIG);
                    }
                    // Extended with zeros, as Windows does. An extension
                    // stays done even if the section is dropped later.
                    f.file.set_len(size).map_err(|e| host_status(&e))?;
                }
                let backing = Arc::new(Backing::of_file(&f.file).map_err(|e| host_status(&e))?);
                self.registry.insert((dev, ino), &backing);
                SectionCore { backing, size, protection: self.protection, file: true }
            }
        };
        Ok(Prepared { core: Arc::new(core), pending: self.pending })
    }
}

/// `NtCreateSection`, phase 3 (under the NT-layer lock again): check the
/// name once more, then insert the handle and the name.
pub(crate) fn finish(b: &mut NtLayer, prepared: Prepared) -> NtReply {
    let Prepared { core, pending: p } = prepared;
    if let Some(n) = &p.name
        && let Some(r) = existing_name(b, n, p.attributes, p.granted, p.handle_out)
    {
        // A racing creator won: ours is dropped.
        return r.unwrap_or_else(NtReply::Status);
    }
    let object = Arc::new(SectionObject { core, name: p.name.clone() });
    let handle = match b.handles.insert_entry(new_entry(Object::Section(object.clone()), p.granted, p.attributes)) {
        Ok(h) => h,
        Err(s) => return NtReply::Status(s),
    };
    if let Some(n) = &p.name
        && let Err(s) = b.names.insert(n, Named::Section(object))
    {
        let _ = b.handles.remove(handle);
        return NtReply::Status(s);
    }
    NtReply::Handle { status: NtStatus::SUCCESS, handle, handle_out: p.handle_out, extra: Vec::new() }
}

/// `NtOpenSection`.
pub(crate) fn open(
    b: &mut NtLayer,
    handle_out: GuestPtr<Handle>,
    access: u32,
    object: &ObjectAttributes,
) -> Result<NtReply, NtStatus> {
    let name = object_name(b, object)?.ok_or(NtStatus::OBJECT_PATH_SYNTAX_BAD)?;
    let found =
        b.names.find(&name, object.attributes & OBJ_CASE_INSENSITIVE != 0).ok_or(NtStatus::OBJECT_NAME_NOT_FOUND)?;
    let Named::Section(sec) = found else { return Err(NtStatus::OBJECT_TYPE_MISMATCH) };
    let granted = s::MAPPING.map(access) & s::VALID_ACCESS;
    if granted == 0 || granted & acc::SYNCHRONIZE != 0 {
        return Err(NtStatus::ACCESS_DENIED);
    }
    open_existing(b, sec, granted, object.attributes, NtStatus::SUCCESS, handle_out)
}

/// What a view of a section may be: the runtime maps it (D170).
#[derive(Clone, Debug)]
pub struct ViewGrant {
    pub backing: Arc<Backing>,
    /// The section's exact size.
    pub size: u64,
    /// The view's `PAGE_*` protection, checked.
    pub protection: u32,
    /// `MAP_SHARED`; false for a copy-on-write view.
    pub shared: bool,
}

/// `NtMapViewOfSection` steps 2 to 7 (D170): the section handle, the
/// inherit disposition, the allocation type, the protection, the handle's
/// access and the section's protection. Takes no host call.
pub(crate) fn view_grant(
    b: &NtLayer,
    section: Handle,
    inherit: u32,
    allocation_type: u32,
    protect: u32,
) -> Result<ViewGrant, NtStatus> {
    if section.is_pseudo() {
        return Err(NtStatus::OBJECT_TYPE_MISMATCH);
    }
    let e: &Entry = b.handles.get(section)?;
    let Object::Section(sec) = &e.object else { return Err(NtStatus::OBJECT_TYPE_MISMATCH) };
    if inherit != s::VIEW_SHARE && inherit != s::VIEW_UNMAP {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    if allocation_type & !(MEM_TOP_DOWN | 1) != 0 {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    const MODIFIERS: u32 = 0x100 | 0x200 | 0x400; // GUARD, NOCACHE, WRITECOMBINE.
    let base_protect = protect & !MODIFIERS;
    if base_protect != PAGE_NOACCESS && !valid_protection(base_protect) {
        return Err(NtStatus::INVALID_PAGE_PROTECTION);
    }
    if !handle_allows(e.access.0, base_protect) {
        return Err(NtStatus::ACCESS_DENIED);
    }
    if !view_allowed(sec.core.protection, base_protect) {
        return Err(NtStatus::SECTION_PROTECTION);
    }
    if protect != base_protect {
        return Err(NtStatus::NOT_SUPPORTED);
    }
    Ok(ViewGrant {
        backing: sec.core.backing.clone(),
        size: sec.core.size,
        protection: protect,
        shared: !write_copy(protect),
    })
}
