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
    pub info: [u8; s::image_information::SIZE],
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
    Ok(Handled::Block(crate::Blocking::Section(SectionOp {
        file,
        max_size: req.max_size,
        protection: req.protection,
        image: image.then_some(ImageRequest { no_execute, catalog }),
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
    /// `SEC_IMAGE` (D445).
    image: Option<ImageRequest>,
    registry: Registry,
    pending: Pending,
}

/// What phase 2 of an image section needs (D445).
#[derive(Debug)]
struct ImageRequest {
    no_execute: bool,
    /// The prefix's share catalog and the file's (device, inode).
    catalog: Option<(Arc<crate::share::Catalog>, (u64, u64))>,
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
    Ok(SectionCore { backing, size, protection, file: true, image: Some(Arc::new(section)) })
}

/// A section made by phase 2, for phase 3 to publish.
#[derive(Debug)]
pub struct Prepared {
    core: Arc<SectionCore>,
    pending: Pending,
}

impl SectionOp {
    pub fn run(self) -> Result<Prepared, NtStatus> {
        if let (Some(req), Some(f)) = (&self.image, &self.file) {
            let core = image_core(f, req, self.protection, &self.registry)?;
            return Ok(Prepared { core: Arc::new(core), pending: self.pending });
        }
        let core = match &self.file {
            None => {
                let size = self.max_size.expect("checked in phase 1");
                let backing = Backing::anonymous(size).map_err(|e| host_status(&e))?;
                SectionCore { backing: Arc::new(backing), size, protection: self.protection, file: false, image: None }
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
                SectionCore { backing, size, protection: self.protection, file: true, image: None }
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
    /// An image section's view: mapped whole, page by page (D445).
    pub image: Option<Arc<ImageSection>>,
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
        size: sec.core.size,
        protection: protect,
        shared: sec.core.image.is_none() && !write_copy(protect),
        image: sec.core.image.clone(),
    })
}

/// `NtQuerySection` (D445): `SectionBasicInformation` for every section,
/// `SectionImageInformation` and `SectionOriginalBaseInformation` for an
/// image section. Returns the data to copy out.
pub(crate) fn query(b: &NtLayer, section: Handle, class: u32, length: u64) -> Result<Vec<u8>, NtStatus> {
    use s::{basic_information as bi, class as c};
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
        c::BASIC => bi::SIZE,
        c::IMAGE => s::image_information::SIZE,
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
        (c::IMAGE, Some(i)) => i.info.to_vec(),
        (c::ORIGINAL_BASE, Some(i)) => i.preferred_base.to_le_bytes().to_vec(),
        _ => {
            let attributes = match &core.image {
                Some(i) if i.no_execute => sec::FILE | sec::IMAGE_NO_EXECUTE,
                Some(_) => sec::FILE | sec::IMAGE,
                None if core.file => sec::FILE | sec::COMMIT,
                None => sec::COMMIT,
            };
            let mut out = vec![0u8; bi::SIZE];
            out[bi::ATTRIBUTES..bi::ATTRIBUTES + 4].copy_from_slice(&attributes.to_le_bytes());
            out[bi::MAXIMUM_SIZE..bi::MAXIMUM_SIZE + 8].copy_from_slice(&core.size.to_le_bytes());
            out
        }
    })
}
