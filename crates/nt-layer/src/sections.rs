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
//! - A named pagefile section is backed by a file of the prefix's
//!   `run/sections/` (D532), not a memfd, so that another member of the
//!   family can open it by name: its name and file enter the family catalog
//!   (a family `Section` object), and the file is unlinked when the last
//!   reference goes. Opening another member's section opens that file in
//!   phase 2, like a creation's host work.
//! - Image sections (`SEC_IMAGE`, `SEC_IMAGE_NO_EXECUTE`, D445): phase 2
//!   reads the file and hands it to the installed [`ImageParser`] (the
//!   runtime's, over the loader's own PE code: this crate does not parse PE,
//!   D90), then lays it out in a memfd of `SizeOfImage` bytes; views map
//!   that memfd copy-on-write with each page's protection, so nothing ever
//!   reaches the file. The memfd backing carries the
//!   file's image record in the prefix share catalog: while the section or
//!   any view lives, opens for write fail with `STATUS_SHARING_VIOLATION`
//!   and deletes with `STATUS_CANNOT_DELETE`, in every process of the
//!   prefix ([`crate::share`]).

use std::collections::HashMap;
use std::os::fd::{AsFd, OwnedFd};
use std::os::unix::fs::MetadataExt;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, Weak};

use guest_mem::{GuestPtr, to_bytes};
use nt_abi::{NtReply, ObjectAttributes};
use nt_types::abi::{Plain, SectionBasicInformation, SectionImageInformation};
use nt_types::file::{OBJ_CASE_INSENSITIVE, access as acc};
use nt_types::memory::{
    MEM_DIFFERENT_IMAGE_BASE_OK, MEM_TOP_DOWN, PAGE_EXECUTE, PAGE_EXECUTE_READ, PAGE_EXECUTE_READWRITE,
    PAGE_EXECUTE_WRITECOPY, PAGE_NOACCESS, PAGE_READONLY, PAGE_READWRITE, PAGE_WRITECOPY,
};
use nt_types::section::{self as s, sec};
use nt_types::sync::OBJ_OPENIF;
use nt_types::{Handle, NtStatus};
use sys::mm::Backing;

use crate::base::names::{Use, catalog_name, object_at};
use crate::family::{Family, Guard, ObjId, SectionInfo, section_file_name};
use crate::handles::{Entry, FileObject};
use crate::waits::{Named, new_entry};
use crate::{CallCtx, Handled, NtLayer, Object};

/// What every handle and view of one section shares.
#[derive(Debug)]
pub struct SectionCore {
    pub backing: Arc<Backing>,
    /// The exact size in bytes: only `NtExtendSection` changes it (D1301).
    size: AtomicU64,
    /// The section's `PAGE_*` protection.
    pub protection: u32,
    /// A file section, not a pagefile one.
    pub file: bool,
    /// A named pagefile section's file in `run/sections/` (D532).
    pub shared: Mutex<Option<SectionFile>>,
    /// What an image section's views need (D445); `None` for a data or
    /// pagefile section.
    pub image: Option<Arc<ImageSection>>,
}

/// An image section's layout and header facts (D445).
#[derive(Debug)]
pub struct ImageSection {
    /// The `PAGE_*` protection of each page of a view, execute dropped for
    /// `SEC_IMAGE_NO_EXECUTE`.
    pub pages: Vec<u32>,
    /// `OptionalHeader.ImageBase`.
    pub preferred_base: u64,
    /// `IMAGE_FILE_RELOCS_STRIPPED`: the image cannot be placed elsewhere.
    pub relocs_stripped: bool,
    /// `FileHeader.Machine`.
    pub machine: u16,
    /// `SEC_IMAGE_NO_EXECUTE`.
    pub no_execute: bool,
    /// `SECTION_IMAGE_INFORMATION`, as `NtQuerySection` gives it.
    pub info: SectionImageInformation,
}

/// An image file as the memory manager keeps it (D445): its size, where
/// its bytes go, and its view facts.
#[derive(Debug)]
pub struct ImageLayout {
    /// `SizeOfImage` rounded up to a page.
    pub size: u64,
    /// (offset in the image, offset in the file, length) of each copy.
    pub copies: Vec<(usize, usize, usize)>,
    pub section: ImageSection,
}

/// What validates and lays out an image file: `(bytes, no_execute)` to the
/// layout, or the status for a file that is not an image. The NT layer does
/// not parse PE (D90): the runtime installs the loader's own PE code here
/// (`runtime::image_section`).
pub type ImageParser = fn(&[u8], bool) -> Result<ImageLayout, NtStatus>;

static IMAGE_PARSER: std::sync::OnceLock<ImageParser> = std::sync::OnceLock::new();

/// Install the image parser, once per process; later calls change nothing.
pub fn install_image_parser(parser: ImageParser) {
    let _ = IMAGE_PARSER.set(parser);
}

/// A named pagefile section's backing file in the prefix's `run/sections/`
/// (D532).
#[derive(Debug)]
pub struct SectionFile {
    pub id: u64,
    dir: OwnedFd,
    /// Once in the family catalog: the arena and the object. The family
    /// then owns the file: it goes with the object's last reference.
    family: Option<(Arc<Family>, ObjId)>,
}

impl SectionCore {
    pub fn new(backing: Arc<Backing>, size: u64, protection: u32, file: bool) -> SectionCore {
        SectionCore { backing, size: AtomicU64::new(size), protection, file, shared: Mutex::new(None), image: None }
    }

    pub fn size(&self) -> u64 {
        self.size.load(Ordering::Acquire)
    }

    fn shared(&self) -> std::sync::MutexGuard<'_, Option<SectionFile>> {
        self.shared.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Enter this named pagefile section in `fam`'s catalog as `name`
    /// (D532): its creation in a family member, or its promotion when the
    /// family is made; nothing to do if it has no file or is already entered.
    /// When the name is taken, what `taken` says about the object that has it,
    /// under the lock.
    pub(crate) fn enter_family<T>(
        &self,
        fam: &Arc<Family>,
        name: &[u16],
        ci: bool,
        taken: impl FnOnce(&Guard<'_>, ObjId) -> T,
    ) -> Result<Option<T>, NtStatus> {
        let mut sh = self.shared();
        let Some(f) = sh.as_mut().filter(|f| f.family.is_none()) else { return Ok(None) };
        let g = fam.lock();
        if let Some(there) = fam.lookup_name(&g, name, ci) {
            return Ok(Some(taken(&g, there)));
        }
        let info = SectionInfo { file_id: f.id, size: self.size(), protection: self.protection };
        let id = fam.create_section(&g, info)?;
        if let Err(s) = fam.insert_name(&g, name, id) {
            fam.release_with(&g, id);
            return Err(s);
        }
        f.family = Some((fam.clone(), id));
        Ok(None)
    }

    /// The family object of this section, if it is in the catalog.
    fn family_id(&self) -> Option<ObjId> {
        self.shared().as_ref().and_then(|f| f.family.as_ref().map(|(_, id)| *id))
    }
}

impl Drop for SectionCore {
    fn drop(&mut self) {
        let Some(f) = self.shared.get_mut().unwrap_or_else(|p| p.into_inner()).take() else { return };
        match f.family {
            // The family unlinks the file with the last reference.
            Some((fam, id)) => fam.release(id),
            // Never shared: this process's file alone.
            None => {
                let _ = sys::fs::unlink_in(f.dir.as_fd(), section_file_name(f.id).as_bytes(), false);
            }
        }
    }
}

/// The next section file number of this process (D532): a file id is the
/// host pid in the high half and this number in the low one.
static NEXT_FILE: AtomicU32 = AtomicU32::new(1);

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
    if attributes & OBJ_OPENIF == 0 {
        return Some(Err(NtStatus::OBJECT_NAME_COLLISION));
    }
    Some(match existing {
        Named::Section(sec) => open_existing(b, sec, granted, attributes, NtStatus::OBJECT_NAME_EXISTS, handle_out),
        Named::Sync(_)
        | Named::Port(_)
        | Named::Job(_)
        | Named::GpuShared(_)
        | Named::KeyedEvent(_)
        | Named::Base(_) => Err(NtStatus::OBJECT_TYPE_MISMATCH),
    })
}

/// A section of the family catalog named `name` (D532): the arena, the
/// object (with a reference for this member) and its description. `Err`
/// for a name of another type.
fn family_section(
    b: &NtLayer,
    name: &str,
    case_insensitive: bool,
) -> Result<Option<(Arc<Family>, ObjId, SectionInfo)>, NtStatus> {
    let Some(fam) = b.engine.family().cloned() else { return Ok(None) };
    let units = catalog_name(name);
    let info = {
        let g = fam.lock();
        let Some(id) = fam.lookup_name(&g, &units, case_insensitive) else { return Ok(None) };
        referenced(&fam, &g, id)?
    };
    Ok(Some((fam, info.0, info.1)))
}

/// The section `id` of the catalog, with a reference for this member, under the
/// lock `g` it was found with.
fn referenced(fam: &Family, g: &Guard<'_>, id: ObjId) -> Result<(ObjId, SectionInfo), NtStatus> {
    let info = fam.section(g, id).ok_or(NtStatus::OBJECT_TYPE_MISMATCH)?;
    fam.add_ref(g, id, fam.member());
    Ok((id, info))
}

/// Phase 2 for another member's section, which [`family_section`] found (D532).
fn opening(
    b: &NtLayer,
    (fam, id, info): (Arc<Family>, ObjId, SectionInfo),
    pending: Pending,
) -> Result<SectionOp, NtStatus> {
    let Some(dir) = sections_dir(b) else {
        fam.release(id);
        return Err(NtStatus::OBJECT_NAME_NOT_FOUND);
    };
    Ok(SectionOp {
        file: None,
        max_size: None,
        protection: info.protection,
        registry: b.sections.clone(),
        dir: Some(dir),
        open: Some((fam, id, info)),
        image: None,
        pending,
    })
}

/// Another member's section `id`, whose reference for this member the core
/// takes over: its file in `dir` is opened (D532).
fn family_core(dir: OwnedFd, fam: Arc<Family>, id: ObjId, info: SectionInfo) -> Result<Arc<SectionCore>, NtStatus> {
    use sys::fs::flags::{O_CLOEXEC, O_RDWR};
    let opened = sys::fs::open_at(dir.as_fd(), section_file_name(info.file_id).as_bytes(), O_RDWR | O_CLOEXEC, 0)
        .map(std::fs::File::from)
        .and_then(|f| Backing::of_file(&f));
    let Ok(backing) = opened else {
        fam.release(id);
        return Err(NtStatus::OBJECT_NAME_NOT_FOUND);
    };
    let core = SectionCore::new(Arc::new(backing), info.size, info.protection, false);
    *core.shared() = Some(SectionFile { id: info.file_id, dir, family: Some((fam, id)) });
    Ok(Arc::new(core))
}

/// A duplicate of the prefix's `run/sections/` directory (D532).
fn sections_dir(b: &NtLayer) -> Option<OwnedFd> {
    b.vfs.sections_dir().and_then(|d| d.try_clone_to_owned().ok())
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
        Some(o) => object_at(b, o, Use::Create)?.map(|(name, _)| name),
        None => None,
    };
    let a = req.attributes & !1; // SEC_COMMIT|1 was observed to succeed (D173).
    if a == 0 || a & !sec::KNOWN != 0 || a & (sec::COMMIT | sec::RESERVE) == sec::COMMIT | sec::RESERVE {
        return Err(NtStatus::INVALID_PARAMETER_6);
    }
    // "No other attributes are valid with SEC_IMAGE" (CreateFileMapping,
    // D445); SEC_IMAGE_NO_EXECUTE is SEC_IMAGE | SEC_NOCACHE.
    let image = a & sec::IMAGE != 0;
    if image && a != sec::IMAGE && a != sec::IMAGE_NO_EXECUTE {
        return Err(NtStatus::INVALID_PARAMETER_6);
    }
    if !image && a & sec::LARGE_PAGES != 0 {
        return Err(NtStatus::PRIVILEGE_NOT_HELD);
    }
    if !image && a & !sec::COMMIT != 0 {
        // Reserved, large-page, uncached and write-combined sections are
        // out of scope (D170): fail visibly.
        return Err(NtStatus::NOT_SUPPORTED);
    }
    if !valid_protection(req.protection) {
        return Err(NtStatus::INVALID_PAGE_PROTECTION);
    }
    // SEC_IMAGE_NO_EXECUTE "must be combined with PAGE_READONLY".
    let no_execute = a == sec::IMAGE_NO_EXECUTE;
    if no_execute && req.protection != PAGE_READONLY {
        return Err(NtStatus::INVALID_PAGE_PROTECTION);
    }
    let granted = s::MAPPING.map(req.access) & s::VALID_ACCESS;
    if let Some(n) = &name
        && let Some(r) = existing_name(b, n, obj_attributes, granted, req.handle_out)
    {
        return r.map(Handled::Reply);
    }
    // Another member's section of that name (D532).
    if let Some(n) = &name
        && let Some(theirs) = match family_section(b, n, obj_attributes & OBJ_CASE_INSENSITIVE != 0) {
            // Whatever is there, it is taken.
            Ok(Some((fam, id, _))) if obj_attributes & OBJ_OPENIF == 0 => {
                fam.release(id);
                return Err(NtStatus::OBJECT_NAME_COLLISION);
            }
            Err(NtStatus::OBJECT_TYPE_MISMATCH) if obj_attributes & OBJ_OPENIF == 0 => {
                return Err(NtStatus::OBJECT_NAME_COLLISION);
            }
            r => r?,
        }
    {
        let pending = Pending {
            name,
            granted,
            attributes: obj_attributes,
            handle_out: req.handle_out,
            status: NtStatus::OBJECT_NAME_EXISTS,
            known: None,
        };
        return opening(b, theirs, pending).map(|op| Handled::Block(crate::Blocking::Section(op)));
    }
    let file = match req.file {
        Handle::NULL => None,
        h if h.is_pseudo() => return Err(NtStatus::OBJECT_TYPE_MISMATCH),
        h => {
            let e = b.handles.get(h)?;
            let f = match &e.object {
                Object::File(f) if !f.is_dir && f.pipe.is_none() => f.clone(),
                Object::File(_)
                | Object::StdStream(_)
                | Object::NullDevice(_)
                | Object::NamedPipeRoot(_)
                | Object::CngDevice(_)
                | Object::Console(_) => {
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
    if image && file.is_none() {
        // An image section needs its file (choice, D445).
        return Err(NtStatus::INVALID_FILE_FOR_SECTION);
    }
    // The image's record in the share catalog is made with the section
    // (phase 2): the catalog and the file's identity.
    let catalog = match (&file, image) {
        (Some(f), true) => f.share.as_ref().map(|r| (r.catalog().clone(), r.id())),
        _ => None,
    };
    if file.is_none() {
        let size = req.max_size.filter(|&s| s != 0).ok_or(NtStatus::INVALID_PARAMETER_4)?;
        if size > s::MAX_PAGEFILE_SIZE || size.checked_next_multiple_of(nt_types::layout::PAGE_SIZE).is_none() {
            return Err(NtStatus::SECTION_TOO_BIG);
        }
    }
    // A named pagefile section gets a file other members can open (D532).
    let dir = if file.is_none() && name.is_some() { sections_dir(b) } else { None };
    Ok(Handled::Block(crate::Blocking::Section(SectionOp {
        file,
        max_size: req.max_size,
        protection: req.protection,
        image: image.then_some(ImageRequest { no_execute, catalog }),
        registry: b.sections.clone(),
        dir,
        open: None,
        pending: Pending {
            name,
            granted,
            attributes: obj_attributes,
            handle_out: req.handle_out,
            status: NtStatus::SUCCESS,
            known: None,
        },
    })))
}

/// What phase 3 needs besides the core.
#[derive(Debug)]
struct Pending {
    name: Option<String>,
    granted: u32,
    attributes: u32,
    handle_out: GuestPtr<Handle>,
    /// The status of the reply: `STATUS_OBJECT_NAME_EXISTS` for a create
    /// that opened another member's section.
    status: NtStatus,
    /// A known DLL's section (D984): its index in `objdir::NAMES`. It is
    /// kept by the process, not entered in the local namespace.
    known: Option<usize>,
}

/// The phase 2 of the first open of a known DLL's section (D984): an image
/// section of `file`, the System32 file `objdir::NAMES[index]` names,
/// opened by phase 1 with its record in `catalog`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn known_op(
    b: &NtLayer,
    index: usize,
    file: Arc<FileObject>,
    catalog: (Arc<crate::share::Catalog>, (u64, u64)),
    name: String,
    granted: u32,
    attributes: u32,
    handle_out: GuestPtr<Handle>,
) -> SectionOp {
    SectionOp {
        file: Some(file),
        max_size: None,
        // What the memory manager's known-DLL sections are made with
        // (inferred); an image view ignores it (D445).
        protection: PAGE_EXECUTE,
        image: Some(ImageRequest { no_execute: false, catalog: Some(catalog) }),
        registry: b.sections.clone(),
        dir: None,
        open: None,
        pending: Pending {
            name: Some(name),
            granted,
            attributes,
            handle_out,
            status: NtStatus::SUCCESS,
            known: Some(index),
        },
    }
}

/// `NtCreateSection`, phase 2: the host work, without the NT-layer lock.
#[derive(Debug)]
pub struct SectionOp {
    file: Option<Arc<FileObject>>,
    max_size: Option<u64>,
    protection: u32,
    /// `SEC_IMAGE` (D445).
    image: Option<ImageRequest>,
    registry: Registry,
    /// `run/sections/`: where a named pagefile section's file is made or
    /// another member's is opened (D532).
    dir: Option<OwnedFd>,
    /// Another member's section to open instead of making one (D532).
    open: Option<(Arc<Family>, ObjId, SectionInfo)>,
    pending: Pending,
}

/// What phase 2 of an image section needs (D445).
#[derive(Debug)]
struct ImageRequest {
    no_execute: bool,
    /// The prefix's share catalog and the file's (device, inode).
    catalog: Option<(Arc<crate::share::Catalog>, (u64, u64))>,
}

/// The longest file an image section is made of (D840): 4 GiB less a byte.
pub const MAX_IMAGE_FILE: u64 = u32::MAX as u64;

/// An image file the loader reads and maps itself (D1064).
#[derive(Debug)]
pub struct LoaderFile {
    /// The file, whatever becomes of its handle.
    pub backing: Arc<Backing>,
    /// Its length now.
    pub len: u64,
    /// A file of the `--system32` overlay itself, which nothing writes in
    /// place: it is replaced by renaming a new file over it.
    pub overlay: bool,
}

impl LoaderFile {
    /// `f`'s file, for the loader (typed host access, D93). As for an image
    /// section, its bytes are the file's, whatever byte ranges are locked in
    /// it. `STATUS_INVALID_FILE_FOR_SECTION` for a file of 4 GiB or more, as
    /// for a section of it (D840). Host work: call it without the NT-layer
    /// lock.
    pub fn of(f: &FileObject) -> Result<LoaderFile, NtStatus> {
        let m = f.file.metadata().map_err(|e| host_status(&e))?;
        if !m.is_file() || m.len() > MAX_IMAGE_FILE {
            return Err(NtStatus::INVALID_FILE_FOR_SECTION);
        }
        let backing = Arc::new(Backing::of_file(&f.file).map_err(|e| host_status(&e))?);
        Ok(LoaderFile { backing, len: m.len(), overlay: f.overlay })
    }
}

/// Phase 2 of an image section: read, validate, lay out in a memfd, record
/// in the catalog (D445).
fn image_core(
    f: &FileObject,
    req: &ImageRequest,
    protection: u32,
    registry: &Registry,
) -> Result<SectionCore, NtStatus> {
    use std::os::unix::fs::FileExt;
    let _io = f.io.lock().unwrap_or_else(|p| p.into_inner());
    let m = f.file.metadata().map_err(|e| host_status(&e))?;
    // A file of 4 GiB or more is no image file (native run 48995863837,
    // `overlay-4g`, D840), whatever it holds; it is not read.
    if m.len() > MAX_IMAGE_FILE {
        return Err(NtStatus::INVALID_FILE_FOR_SECTION);
    }
    let len = usize::try_from(m.len()).map_err(|_| NtStatus::INVALID_IMAGE_FORMAT)?;
    let mut bytes = vec![0u8; len];
    f.file.read_exact_at(&mut bytes, 0).map_err(|e| host_status(&e))?;
    // Without a parser (a process that never installed one) image
    // sections fail visibly.
    let parse = IMAGE_PARSER.get().ok_or(NtStatus::NOT_SUPPORTED)?;
    let ImageLayout { size, copies, section } = parse(&bytes, req.no_execute)?;
    let backing = Backing::anonymous(size).map_err(|e| host_status(&e))?;
    for (dst, src, n) in copies {
        let data = bytes.get(src..src + n).ok_or(NtStatus::INVALID_IMAGE_FORMAT)?;
        backing.write_at(dst as u64, data).map_err(|e| host_status(&e))?;
    }
    let backing = match &req.catalog {
        Some((cat, id)) => backing.with_keepalive(Box::new(cat.image(*id)?)),
        None => backing,
    };
    let backing = Arc::new(backing);
    // Truncation is refused while it lives, as for a data section.
    registry.insert((m.dev(), m.ino()), &backing);
    let mut core = SectionCore::new(backing, size, protection, true);
    core.image = Some(Arc::new(section));
    Ok(core)
}

/// A section made by phase 2, for phase 3 to publish.
#[derive(Debug)]
pub struct Prepared {
    core: Arc<SectionCore>,
    pending: Pending,
}

impl SectionOp {
    pub fn run(self) -> Result<Prepared, NtStatus> {
        use sys::fs::flags::{O_CLOEXEC, O_CREAT, O_EXCL, O_RDWR};
        if let Some((fam, id, info)) = self.open {
            let core = family_core(self.dir.expect("checked in phase 1"), fam, id, info)?;
            return Ok(Prepared { core, pending: self.pending });
        }
        if let (Some(req), Some(f)) = (&self.image, &self.file) {
            let core = image_core(f, req, self.protection, &self.registry)?;
            return Ok(Prepared { core: Arc::new(core), pending: self.pending });
        }
        let core = match &self.file {
            None if self.dir.is_some() => {
                let size = self.max_size.expect("checked in phase 1");
                let dir = self.dir.expect("matched");
                let id = (sys::shm::host_pid() as u64) << 32 | NEXT_FILE.fetch_add(1, Ordering::Relaxed) as u64;
                let name = section_file_name(id);
                let file = sys::fs::open_at(dir.as_fd(), name.as_bytes(), O_RDWR | O_CREAT | O_EXCL | O_CLOEXEC, 0o600)
                    .map(std::fs::File::from)
                    .map_err(|e| host_status(&e))?;
                let made = file.set_len(size).and_then(|()| Backing::of_file(&file));
                let backing = match made {
                    Ok(b) => b,
                    Err(e) => {
                        let _ = sys::fs::unlink_in(dir.as_fd(), name.as_bytes(), false);
                        return Err(host_status(&e));
                    }
                };
                let core = SectionCore::new(Arc::new(backing), size, self.protection, false);
                *core.shared() = Some(SectionFile { id, dir, family: None });
                core
            }
            None => {
                let size = self.max_size.expect("checked in phase 1");
                let backing = Backing::anonymous(size).map_err(|e| host_status(&e))?;
                SectionCore::new(Arc::new(backing), size, self.protection, false)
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
                SectionCore::new(backing, size, self.protection, true)
            }
        };
        Ok(Prepared { core: Arc::new(core), pending: self.pending })
    }
}

/// `NtCreateSection`, phase 3 (under the NT-layer lock again): check the
/// name once more, then insert the handle and the name.
pub(crate) fn finish(b: &mut NtLayer, prepared: Prepared) -> NtReply {
    let Prepared { mut core, pending: mut p } = prepared;
    // A known DLL's section (D984): the process keeps the first one made;
    // a racing open's is dropped.
    if let Some(i) = p.known {
        let object = b.known_dlls.keep(i, SectionObject { core, name: p.name });
        return match b.handles.insert_entry(new_entry(Object::Section(object), p.granted, p.attributes)) {
            Ok(handle) => NtReply::Handle { status: p.status, handle, handle_out: p.handle_out, extra: Vec::new() },
            Err(s) => NtReply::Status(s),
        };
    }
    if let Some(n) = &p.name
        && let Some(r) = existing_name(b, n, p.attributes, p.granted, p.handle_out)
    {
        // A racing creator won: ours is dropped. An opened family section
        // leaves its reference to the local one, which is the same object
        // or holds its own (D532).
        if core.family_id().is_some_and(|id| local_family_id(b, n) == Some(id)) {
            core.shared().take();
        }
        return r.unwrap_or_else(NtReply::Status);
    }
    // A new named section in a family member enters the catalog (D532).
    if let Some(n) = &p.name
        && p.status == NtStatus::SUCCESS
        && let Some(fam) = b.engine.family().cloned()
    {
        let units = catalog_name(n);
        let ci = p.attributes & OBJ_CASE_INSENSITIVE != 0;
        let open = p.attributes & OBJ_OPENIF != 0;
        // Another member made the name since phase 1: theirs is opened if that
        // will do (D1257), referenced under the lock that shows it, so that it
        // cannot go before; ours is dropped.
        let taken =
            |g: &Guard<'_>, id| if open { referenced(&fam, g, id) } else { Err(NtStatus::OBJECT_NAME_COLLISION) };
        match core.enter_family(&fam, &units, ci, taken) {
            Ok(None) => {}
            Ok(Some(Ok((id, info)))) => {
                let Some(dir) = sections_dir(b) else {
                    fam.release(id);
                    return NtReply::Status(NtStatus::OBJECT_NAME_NOT_FOUND);
                };
                core = match family_core(dir, fam, id, info) {
                    Ok(theirs) => theirs,
                    Err(s) => return NtReply::Status(s),
                };
                p.status = NtStatus::OBJECT_NAME_EXISTS;
            }
            Ok(Some(Err(s))) | Err(s) => return NtReply::Status(s),
        }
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
    NtReply::Handle { status: p.status, handle, handle_out: p.handle_out, extra: Vec::new() }
}

/// The family object of the local section named `name`, if it has one.
fn local_family_id(b: &NtLayer, name: &str) -> Option<ObjId> {
    match b.names.find(name, false)? {
        Named::Section(s) => s.core.family_id(),
        _ => None,
    }
}

/// `NtOpenSection`.
/// `NtOpenSection`: a section of this process's namespace, or another
/// family member's, whose file is opened in phase 2 (D532).
pub(crate) fn open(
    b: &mut NtLayer,
    handle_out: GuestPtr<Handle>,
    access: u32,
    object: &ObjectAttributes,
) -> Result<Handled, NtStatus> {
    // A known DLL (D984), by its `\KnownDlls\` name or relative to the
    // directory's handle.
    if let Some(r) = crate::objdir::resolve(b, object)? {
        return crate::objdir::open_section(b, r, handle_out, access, object.attributes);
    }
    let name = object_at(b, object, Use::Open)?.ok_or(NtStatus::OBJECT_PATH_SYNTAX_BAD)?.0;
    let ci = object.attributes & OBJ_CASE_INSENSITIVE != 0;
    let granted = s::MAPPING.map(access) & s::VALID_ACCESS;
    match b.names.find(&name, ci) {
        Some(Named::Section(sec)) => {
            if granted == 0 || granted & acc::SYNCHRONIZE != 0 {
                return Err(NtStatus::ACCESS_DENIED);
            }
            return open_existing(b, sec, granted, object.attributes, NtStatus::SUCCESS, handle_out)
                .map(Handled::Reply);
        }
        Some(_) => return Err(NtStatus::OBJECT_TYPE_MISMATCH),
        None => {}
    }
    let theirs = family_section(b, &name, ci)?.ok_or(NtStatus::OBJECT_NAME_NOT_FOUND)?;
    if granted == 0 || granted & acc::SYNCHRONIZE != 0 {
        theirs.0.release(theirs.1);
        return Err(NtStatus::ACCESS_DENIED);
    }
    let pending = Pending {
        name: Some(name),
        granted,
        attributes: object.attributes,
        handle_out,
        status: NtStatus::SUCCESS,
        known: None,
    };
    opening(b, theirs, pending).map(|op| Handled::Block(crate::Blocking::Section(op)))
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
    /// An image section's view: mapped whole, page by page (D445).
    pub image: Option<Arc<ImageSection>>,
    /// `MEM_DIFFERENT_IMAGE_BASE_OK` was passed: an image view away from
    /// its preferred base succeeds with `STATUS_IMAGE_AT_DIFFERENT_BASE`
    /// ([`image_view_status`], D981).
    pub different_base_ok: bool,
}

/// The success status of an image view of an image for `machine` in a
/// process of machine `own` (i386 for a WoW64 one, D1143), placed at `base`, whose preferred base is `preferred` (D445, D981): another
/// machine's image is `STATUS_IMAGE_MACHINE_TYPE_MISMATCH`; away from the
/// preferred base, `STATUS_IMAGE_AT_DIFFERENT_BASE` when the view was asked
/// with `MEM_DIFFERENT_IMAGE_BASE_OK` (native runs 50464881772 and
/// 50465955894: 0x40000036 with a requested base 4 GiB below ntdll) and
/// `STATUS_IMAGE_NOT_AT_BASE` without it; at it, `STATUS_SUCCESS` (`nobase`
/// in both runs, with the flag). The machine is checked first; the
/// mismatch's precedence over the flag is inferred, not observed.
pub fn image_view_status(machine: u16, own: u16, base: u64, preferred: u64, different_base_ok: bool) -> NtStatus {
    if machine != own {
        NtStatus::IMAGE_MACHINE_TYPE_MISMATCH
    } else if base == preferred {
        NtStatus::SUCCESS
    } else if different_base_ok {
        NtStatus::IMAGE_AT_DIFFERENT_BASE
    } else {
        NtStatus::IMAGE_NOT_AT_BASE
    }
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
    // `MEM_DIFFERENT_IMAGE_BASE_OK` lets an image view go to a base other
    // than the one the memory manager would choose; minwine places image
    // views where they are asked for already (D974). It changes the success
    // status of an image view away from its preferred base (D981).
    if allocation_type & !(MEM_TOP_DOWN | MEM_DIFFERENT_IMAGE_BASE_OK | 1) != 0 {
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
    match &sec.core.image {
        // "For section objects created with the SEC_IMAGE attribute, the
        // Win32Protect parameter has no effect"; "for SEC_IMAGE_NO_EXECUTE
        // [it] must be set to PAGE_READONLY" (ZwMapViewOfSection, D445).
        Some(i) if i.no_execute && base_protect != PAGE_READONLY => return Err(NtStatus::SECTION_PROTECTION),
        Some(_) => {}
        None if !view_allowed(sec.core.protection, base_protect) => return Err(NtStatus::SECTION_PROTECTION),
        None => {}
    }
    if protect != base_protect {
        return Err(NtStatus::NOT_SUPPORTED);
    }
    Ok(ViewGrant {
        backing: sec.core.backing.clone(),
        size: sec.core.size(),
        protection: protect,
        shared: sec.core.image.is_none() && !write_copy(protect),
        image: sec.core.image.clone(),
        different_base_ok: allocation_type & MEM_DIFFERENT_IMAGE_BASE_OK != 0,
    })
}

/// `NtQuerySection` (D445): `SectionBasicInformation` for every section,
/// `SectionImageInformation` and `SectionOriginalBaseInformation` for an
/// image section. Returns the data to copy out.
pub(crate) fn query(b: &NtLayer, section: Handle, class: u32, length: u64) -> Result<Vec<u8>, NtStatus> {
    use s::class as c;
    if section.is_pseudo() {
        return Err(NtStatus::OBJECT_TYPE_MISMATCH);
    }
    let e: &Entry = b.handles.get(section)?;
    let Object::Section(sec) = &e.object else { return Err(NtStatus::OBJECT_TYPE_MISMATCH) };
    if e.access.0 & s::QUERY == 0 {
        return Err(NtStatus::ACCESS_DENIED);
    }
    let core = &sec.core;
    let need = match class {
        c::BASIC => SectionBasicInformation::SIZE,
        c::IMAGE => SectionImageInformation::SIZE,
        c::ORIGINAL_BASE => 8,
        // The relocation delta and the internal image information are not
        // provided (D445): fail visibly.
        c::RELOCATION | c::INTERNAL_IMAGE => return Err(NtStatus::NOT_IMPLEMENTED),
        _ => return Err(NtStatus::INVALID_INFO_CLASS),
    };
    if class != c::BASIC && core.image.is_none() {
        return Err(NtStatus::SECTION_NOT_IMAGE);
    }
    if length < need as u64 {
        return Err(NtStatus::INFO_LENGTH_MISMATCH);
    }
    Ok(match (class, &core.image) {
        (c::IMAGE, Some(i)) => to_bytes(&i.info),
        (c::ORIGINAL_BASE, Some(i)) => i.preferred_base.to_le_bytes().to_vec(),
        _ => {
            let attributes = match &core.image {
                Some(i) if i.no_execute => sec::FILE | sec::IMAGE_NO_EXECUTE,
                Some(_) => sec::FILE | sec::IMAGE,
                None if core.file => sec::FILE | sec::COMMIT,
                None => sec::COMMIT,
            };
            // No base address: the section is not mapped.
            to_bytes(&SectionBasicInformation {
                allocation_attributes: attributes,
                maximum_size: core.size() as i64,
                ..Default::default()
            })
        }
    })
}

/// `NtExtendSection`: make the section behind `h` at least `size` bytes, and
/// give its size. Only a section of a file grows, and the file with it if the
/// section writes to it; every other one is `STATUS_SECTION_NOT_EXTENDED`
/// (inferred). The views there are stay as they are (phnt), and so does what a
/// child process inherited (`limit extend-section-inherited`).
pub(crate) fn extend(b: &NtLayer, h: Handle, size: i64) -> Result<i64, NtStatus> {
    if h.is_pseudo() {
        return Err(NtStatus::OBJECT_TYPE_MISMATCH);
    }
    let e = b.handles.get(h)?;
    let Object::Section(section) = &e.object else { return Err(NtStatus::OBJECT_TYPE_MISMATCH) };
    if e.access.0 & s::EXTEND_SIZE == 0 {
        return Err(NtStatus::ACCESS_DENIED);
    }
    let core = &section.core;
    if core.image.is_some() || !core.file {
        return Err(NtStatus::SECTION_NOT_EXTENDED);
    }
    let now = core.size() as i64;
    if size <= now {
        // Not the size there is (run 52106714478, D1417).
        return Ok(size);
    }
    let (file, ..) = core.backing.stat().map_err(|e| host_status(&e))?;
    if size as u64 > file {
        if !writes_through(core.protection) {
            return Err(NtStatus::SECTION_NOT_EXTENDED);
        }
        // What a longer file would answer: STATUS_DISK_FULL without room.
        core.backing.grow(size as u64).map_err(|e| crate::files::io_status(&e))?;
    }
    core.size.store(size as u64, Ordering::Release);
    Ok(size)
}
