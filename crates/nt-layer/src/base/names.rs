//! Object directories and symbolic links a program makes (D1300), and what a
//! name leads to through them.
//!
//! - The directories every process finds are [`SYSTEM`]'s; `\KnownDlls` stays
//!   [`crate::objdir`]'s. A name relative to a directory's handle, or under a
//!   directory a program made, becomes a full name here, which is how the
//!   other named objects (events, sections, ports, jobs) are known, so all of
//!   them live in these directories.
//! - A directory lasts as long as a handle to it is open, in any process of
//!   the family: an event entered in the family's catalog (D273) under the
//!   directory's name and a last backslash, which no object's name has, stands
//!   for it there. What a program finds in a listing are its own process's
//!   objects (`limit directory-listing`), and links and a directory's shadow
//!   stay in their process (`limit link-in-process`).

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use guest_mem::GuestPtr;
use nt_abi::{NtReply, ObjectAttributes};
use nt_types::file::OBJ_CASE_INSENSITIVE;
use nt_types::file::access::{MAXIMUM_ALLOWED, READ_CONTROL};
use nt_types::sync::{self, OBJ_OPENIF, directory, symbolic_link};
use nt_types::{Handle, NtStatus};

use super::{BaseObject, check_attributes, reply};
use crate::sync::{SyncBackend, SyncObject};
use crate::waits::Named;
use crate::{NtLayer, Object, vfs};

/// `OBJ_PERMANENT`.
const OBJ_PERMANENT: u32 = 0x10;
/// How many links one name goes through (inferred; Windows ends a loop too).
const MAX_LINKS: u32 = 32;
/// The first part of the full name of what has no name of its own: `*` is in
/// no path a program can walk, because nothing is at its first component.
const UNNAMED: &str = r"\*";

/// The directories every process finds (Windows Internals), with whether a
/// program makes objects there. The root is the empty path.
const SYSTEM: [(&str, bool); 5] = [
    ("", false),
    (r"\BaseNamedObjects", true),
    (r"\Sessions", false),
    (r"\Sessions\1", false),
    (r"\Sessions\1\BaseNamedObjects", true),
];

/// The links in the two directories of named objects, by which a name says
/// which of them it means (Learn, "Kernel object namespaces").
const SYSTEM_LINKS: [(&str, &str); 4] = [
    (r"\BaseNamedObjects\Global", r"\BaseNamedObjects"),
    (r"\BaseNamedObjects\Local", r"\BaseNamedObjects"),
    (r"\Sessions\1\BaseNamedObjects\Global", r"\BaseNamedObjects"),
    (r"\Sessions\1\BaseNamedObjects\Local", r"\Sessions\1\BaseNamedObjects"),
];

/// An object directory.
#[derive(Debug)]
pub struct Directory {
    /// Its full name, without a last backslash: the root's is empty. An
    /// unnamed directory and a private namespace have one no program can say.
    pub path: String,
    /// What the family's catalog knows it by: none for [`SYSTEM`]'s.
    pub(super) marker: Option<SyncObject>,
}

impl Directory {
    pub fn named(&self) -> bool {
        !self.path.starts_with(UNNAMED)
    }
}

/// A symbolic link.
#[derive(Debug)]
pub struct Link {
    pub path: Option<String>,
    pub target: Vec<u16>,
}

/// What is at a full name.
enum Found {
    /// A directory, by its full name.
    Directory(String),
    /// A link's target.
    Link(String),
    /// Another object.
    Other,
    Nothing,
}

fn system(path: &str) -> Option<&'static (&'static str, bool)> {
    SYSTEM.iter().find(|(p, _)| p.eq_ignore_ascii_case(path))
}

/// The catalog's name of the directory `path`.
pub(super) fn catalog_name(path: &str) -> Vec<u16> {
    path.encode_utf16().chain([u16::from(b'\\')]).collect()
}

/// What is at `path`, whose last component compares without case when `ci`.
fn look(b: &NtLayer, path: &str, ci: bool) -> Found {
    if let Some((p, _)) = system(path) {
        return Found::Directory(p.to_string());
    }
    if let Some((_, target)) = SYSTEM_LINKS.iter().find(|(p, _)| p.eq_ignore_ascii_case(path)) {
        return Found::Link(target.to_string());
    }
    match b.names.find(path, ci) {
        Some(Named::Base(o)) => match &*o {
            BaseObject::Directory(d) => return Found::Directory(d.path.clone()),
            BaseObject::Link(l) => return Found::Link(String::from_utf16_lossy(&l.target)),
            _ => return Found::Other,
        },
        Some(_) => return Found::Other,
        None => {}
    }
    let there = b.engine.family().is_some_and(|f| f.lookup_name(&f.lock(), &catalog_name(path), ci).is_some());
    if there { Found::Directory(path.to_string()) } else { Found::Nothing }
}

/// The directory behind `root`, for a name relative to it: the handle must
/// allow going through it (inferred, `DIRECTORY_TRAVERSE`'s purpose).
fn root_path(b: &NtLayer, root: Handle) -> Result<String, NtStatus> {
    if root.is_pseudo() {
        return Err(NtStatus::OBJECT_TYPE_MISMATCH);
    }
    let e = b.handles.get(root)?;
    let Object::Base(o) = &e.object else { return Err(NtStatus::OBJECT_TYPE_MISMATCH) };
    let BaseObject::Directory(d) = &**o else { return Err(NtStatus::OBJECT_TYPE_MISMATCH) };
    if e.access.0 & directory::TRAVERSE == 0 {
        return Err(NtStatus::ACCESS_DENIED);
    }
    Ok(d.path.clone())
}

/// Where a name leads.
struct Place {
    /// The full name of the directory it is in, and its own there; `leaf` is
    /// empty for a directory reached by its handle, or the root.
    parent: String,
    leaf: String,
    found: Found,
}

impl Place {
    fn path(&self) -> String {
        if self.leaf.is_empty() { self.parent.clone() } else { format!(r"{}\{}", self.parent, self.leaf) }
    }
}

/// Walk `oa`'s name; a link it ends in is followed when `follow`. `None` for
/// no name.
fn walk(b: &NtLayer, oa: &ObjectAttributes, follow: bool) -> Result<Option<Place>, NtStatus> {
    check_attributes(oa.attributes)?;
    let ci = oa.attributes & OBJ_CASE_INSENSITIVE != 0;
    let name = vfs::utf16_name(oa.name.as_deref().unwrap_or(&[]))?;
    let (mut at, mut rest) = if oa.root != Handle::NULL {
        let root = root_path(b, oa.root)?;
        if name.is_empty() {
            return Ok(Some(Place { found: Found::Directory(root.clone()), parent: root, leaf: String::new() }));
        }
        if name.starts_with('\\') {
            return Err(NtStatus::OBJECT_PATH_SYNTAX_BAD);
        }
        (root, name)
    } else {
        if name.is_empty() {
            return Ok(None);
        }
        let rest = name.strip_prefix('\\').ok_or(NtStatus::OBJECT_PATH_SYNTAX_BAD)?;
        (String::new(), rest.to_string())
    };
    for _ in 0..MAX_LINKS {
        loop {
            if at.is_empty() && rest.is_empty() {
                return Ok(Some(Place { found: Found::Directory(at.clone()), parent: at, leaf: rest }));
            }
            let (leaf, tail) = rest.split_once('\\').map_or((rest.as_str(), None), |(l, t)| (l, Some(t)));
            if leaf.is_empty() {
                return Err(NtStatus::OBJECT_NAME_INVALID);
            }
            // The directories on the way compare without case, as minwine's
            // always have (D984).
            match (look(b, &format!(r"{at}\{leaf}"), ci || tail.is_some()), tail) {
                (Found::Directory(d), Some(tail)) => (at, rest) = (d, tail.to_string()),
                (Found::Link(target), tail) if follow || tail.is_some() => {
                    let target = target.strip_prefix('\\').ok_or(NtStatus::OBJECT_PATH_SYNTAX_BAD)?;
                    rest = match tail {
                        Some(tail) => format!(r"{target}\{tail}"),
                        None => target.to_string(),
                    };
                    at = String::new();
                    break;
                }
                (_, Some(_)) => return Err(NtStatus::OBJECT_PATH_NOT_FOUND),
                (found, None) => return Ok(Some(Place { leaf: leaf.to_string(), parent: at, found })),
            }
        }
    }
    Err(NtStatus::OBJECT_NAME_INVALID)
}

/// May a program make objects in the directory `path`?
fn makes_objects(path: &str) -> bool {
    system(path).is_none_or(|(_, makes)| *makes)
}

/// The full name of a named object that is no directory or link: `None` for
/// no name. The name of a directory is `STATUS_OBJECT_TYPE_MISMATCH`.
pub(crate) fn object_name(b: &NtLayer, oa: &ObjectAttributes) -> Result<Option<String>, NtStatus> {
    let Some(place) = walk(b, oa, true)? else { return Ok(None) };
    if matches!(place.found, Found::Directory(_)) {
        return Err(NtStatus::OBJECT_TYPE_MISMATCH);
    }
    if !makes_objects(&place.parent) {
        return Err(NtStatus::OBJECT_PATH_NOT_FOUND);
    }
    Ok(Some(place.path()))
}

/// The rights a system directory is opened with: what names an object there
/// needs, but not changing its security (inferred; `\KnownDlls` refuses
/// them, D984).
fn granted(path: &str, access: u32) -> Result<u32, NtStatus> {
    let allowed = match system(path) {
        None => return Ok(directory::MAPPING.map(access)),
        Some((_, true)) => READ_CONTROL | 0xF,
        Some((_, false)) => READ_CONTROL | directory::QUERY | directory::TRAVERSE,
    };
    let want = directory::MAPPING.map(access & !MAXIMUM_ALLOWED);
    if want & !allowed != 0 {
        return Err(NtStatus::ACCESS_DENIED);
    }
    Ok(if access & MAXIMUM_ALLOWED != 0 { want | allowed } else { want })
}

/// The directory `path`, which [`look`] found.
fn directory_at(b: &mut NtLayer, path: &str) -> Result<Arc<BaseObject>, NtStatus> {
    if system(path).is_some() {
        let d = Directory { path: path.to_string(), marker: None };
        return Ok(Arc::new(BaseObject::Directory(d)));
    }
    if let Some(Named::Base(o)) = b.names.find(path, false) {
        return Ok(o);
    }
    find_shared(b, path)?.ok_or(NtStatus::OBJECT_NAME_NOT_FOUND)
}

/// The directory `path` another process of the family has open, entered in
/// this process's names.
pub(super) fn find_shared(b: &mut NtLayer, path: &str) -> Result<Option<Arc<BaseObject>>, NtStatus> {
    let Some(fam) = b.engine.family().cloned() else { return Ok(None) };
    let Some(id) = fam.find_name(&fam.lock(), &catalog_name(path), true) else { return Ok(None) };
    let marker = b.engine.import(id).map_err(|_| NtStatus::INSUFFICIENT_RESOURCES)?;
    let o = Arc::new(BaseObject::Directory(Directory { path: path.to_string(), marker: Some(marker) }));
    b.names.insert(path, Named::Base(o.clone()))?;
    Ok(Some(o))
}

/// A new directory `path`, entered in the names here and in the family's.
pub(super) fn new_directory(b: &mut NtLayer, path: String) -> Result<Arc<BaseObject>, NtStatus> {
    let marker = b.engine.create_event(true, false).map_err(|_| NtStatus::INSUFFICIENT_RESOURCES)?;
    let d = Directory { path: path.clone(), marker: Some(marker) };
    if let Some(fam) = b.engine.family().cloned() {
        enter(b, &fam, &d)?;
    }
    let o = Arc::new(BaseObject::Directory(d));
    b.names.insert(&path, Named::Base(o.clone()))?;
    Ok(o)
}

/// Enter `d` in the family's catalog.
pub(crate) fn enter(b: &NtLayer, fam: &crate::family::Family, d: &Directory) -> Result<(), NtStatus> {
    let Some(marker) = &d.marker else { return Ok(()) };
    let id = b.engine.promote(marker)?;
    fam.insert_name(&fam.lock(), &catalog_name(&d.path), id)
}

/// A full name for a directory without one: no other process of the prefix
/// makes the same.
fn unnamed_path(b: &NtLayer) -> String {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    format!("{UNNAMED}{}-{}", b.process_id, NEXT.fetch_add(1, Ordering::Relaxed))
}

/// Where a new object goes, or what of the kind is there: `Err` for one that
/// cannot be made. `same` says whether what was found is of the kind.
fn destination(b: &NtLayer, oa: &ObjectAttributes, link: bool) -> Result<Option<Place>, NtStatus> {
    if oa.attributes & OBJ_PERMANENT != 0 {
        // SeCreatePermanentPrivilege (Learn, OBJECT_ATTRIBUTES).
        check_attributes(oa.attributes)?;
        return Err(NtStatus::PRIVILEGE_NOT_HELD);
    }
    let Some(place) = walk(b, oa, !link)? else { return Ok(None) };
    match &place.found {
        Found::Nothing if !makes_objects(&place.parent) => Err(NtStatus::ACCESS_DENIED),
        Found::Nothing => Ok(Some(place)),
        _ if oa.attributes & OBJ_OPENIF == 0 => Err(NtStatus::OBJECT_NAME_COLLISION),
        Found::Directory(_) if !link => Ok(Some(place)),
        Found::Link(_) if link => Ok(Some(place)),
        _ => Err(NtStatus::OBJECT_TYPE_MISMATCH),
    }
}

/// `NtCreateDirectoryObjectEx`. A shadow directory, where names the new one
/// lacks are looked up, is not modelled: `STATUS_NOT_IMPLEMENTED`. Flags are
/// for silos, which need `SeTcbPrivilege` (inferred).
pub(super) fn create_directory(
    b: &mut NtLayer,
    handle_out: GuestPtr<Handle>,
    access: u32,
    object: Option<&ObjectAttributes>,
    shadow: Handle,
    flags: u32,
) -> Result<NtReply, NtStatus> {
    if flags != 0 {
        return Err(if flags & !3 != 0 { NtStatus::INVALID_PARAMETER } else { NtStatus::PRIVILEGE_NOT_HELD });
    }
    if shadow != Handle::NULL {
        root_path(b, shadow)?;
        return Err(NtStatus::NOT_IMPLEMENTED);
    }
    let attributes = object.map_or(0, |o| o.attributes);
    let place = match object {
        Some(oa) => destination(b, oa, false)?,
        None => None,
    };
    let (status, o) = match place {
        None => {
            let path = unnamed_path(b);
            (NtStatus::SUCCESS, new_directory(b, path)?)
        }
        Some(Place { found: Found::Directory(path), .. }) => {
            let granted = granted(&path, access)?;
            let o = directory_at(b, &path)?;
            return reply(b, NtStatus::OBJECT_NAME_EXISTS, o, granted, attributes, handle_out);
        }
        Some(place) => (NtStatus::SUCCESS, new_directory(b, place.path())?),
    };
    reply(b, status, o, directory::MAPPING.map(access), attributes, handle_out)
}

/// `NtCreateSymbolicLinkObject`. An empty target is
/// `STATUS_INVALID_PARAMETER` (inferred); that the target exists is not
/// checked.
pub(super) fn create_link(
    b: &mut NtLayer,
    handle_out: GuestPtr<Handle>,
    access: u32,
    object: Option<&ObjectAttributes>,
    target: &[u16],
) -> Result<NtReply, NtStatus> {
    if target.is_empty() {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    let granted = symbolic_link::MAPPING.map(access);
    let attributes = object.map_or(0, |o| o.attributes);
    let place = match object {
        Some(oa) => destination(b, oa, true)?,
        None => None,
    };
    let path = place.as_ref().map(Place::path);
    if let (Some(Place { found: Found::Link(_), .. }), Some(path)) = (&place, &path) {
        let Some(Named::Base(o)) = b.names.find(path, true) else { return Err(NtStatus::ACCESS_DENIED) };
        return reply(b, NtStatus::OBJECT_NAME_EXISTS, o, granted, attributes, handle_out);
    }
    let o = Arc::new(BaseObject::Link(Link { path: path.clone(), target: target.to_vec() }));
    if let Some(path) = &path {
        b.names.insert(path, Named::Base(o.clone()))?;
    }
    reply(b, NtStatus::SUCCESS, o, granted, attributes, handle_out)
}

/// `NtSetInformationSymbolicLink`: both classes (phnt's
/// `SymbolicLinkGlobalInformation` 1 and `SymbolicLinkAccessMask` 2) need
/// `SeTcbPrivilege` (inferred).
pub(super) fn set_link(b: &NtLayer, link: Handle, class: u32, length: u32) -> Result<NtReply, NtStatus> {
    link_of(b, link, 0)?;
    Err(match (class, length) {
        (1 | 2, 4) => NtStatus::PRIVILEGE_NOT_HELD,
        (1 | 2, _) => NtStatus::INFO_LENGTH_MISMATCH,
        _ => NtStatus::INVALID_INFO_CLASS,
    })
}

/// `NtOpenDirectoryObject` and, with `link`, `NtOpenSymbolicLinkObject`, for
/// a name [`crate::objdir`] does not have. A directory of Windows' that is
/// not modelled is `STATUS_NOT_IMPLEMENTED` (D984).
pub(crate) fn open(
    b: &mut NtLayer,
    link: bool,
    handle_out: GuestPtr<Handle>,
    access: u32,
    oa: &ObjectAttributes,
) -> Result<NtReply, NtStatus> {
    let place = walk(b, oa, !link)?.ok_or(NtStatus::OBJECT_PATH_SYNTAX_BAD)?;
    match (&place.found, link) {
        (Found::Directory(path), false) => {
            let granted = granted(path, access)?;
            let o = directory_at(b, path)?;
            reply(b, NtStatus::SUCCESS, o, granted, oa.attributes, handle_out)
        }
        (Found::Link(target), true) => {
            let path = place.path();
            let o = match b.names.find(&path, true) {
                Some(Named::Base(o)) => o,
                _ => Arc::new(BaseObject::Link(Link { path: Some(path), target: target.encode_utf16().collect() })),
            };
            reply(b, NtStatus::SUCCESS, o, symbolic_link::MAPPING.map(access), oa.attributes, handle_out)
        }
        (Found::Nothing, _) if place.parent.is_empty() => Err(NtStatus::NOT_IMPLEMENTED),
        (Found::Nothing, _) => Err(NtStatus::OBJECT_NAME_NOT_FOUND),
        _ => Err(NtStatus::OBJECT_TYPE_MISMATCH),
    }
}

/// The directory behind `h`, whose handle needs `right`.
pub(crate) fn directory_of(b: &NtLayer, h: Handle, right: u32) -> Result<String, NtStatus> {
    base_of(b, h, right, |o| match o {
        BaseObject::Directory(d) => Some(d.path.clone()),
        _ => None,
    })
}

/// The target of the link behind `h`, whose handle needs `right`.
pub(crate) fn link_of(b: &NtLayer, h: Handle, right: u32) -> Result<Vec<u16>, NtStatus> {
    base_of(b, h, right, |o| match o {
        BaseObject::Link(l) => Some(l.target.clone()),
        _ => None,
    })
}

/// What `get` makes of the object behind `h`, whose handle needs `right`.
pub(super) fn base_of<R>(
    b: &NtLayer,
    h: Handle,
    right: u32,
    get: impl Fn(&BaseObject) -> Option<R>,
) -> Result<R, NtStatus> {
    if h.is_pseudo() {
        return Err(NtStatus::OBJECT_TYPE_MISMATCH);
    }
    let e = b.handles.get(h)?;
    let Object::Base(o) = &e.object else { return Err(NtStatus::OBJECT_TYPE_MISMATCH) };
    let r = get(o).ok_or(NtStatus::OBJECT_TYPE_MISMATCH)?;
    if e.access.0 & right != right { Err(NtStatus::ACCESS_DENIED) } else { Ok(r) }
}

/// The entries of the directory `path`, (name, type name), by name.
pub(crate) fn entries(b: &NtLayer, path: &str) -> Vec<(String, &'static str)> {
    let under = |full: &str| {
        let leaf = full.strip_prefix(path)?.strip_prefix('\\')?;
        (!leaf.is_empty() && !leaf.contains('\\') && !leaf.starts_with('*')).then(|| leaf.to_string())
    };
    let known = [r"\KnownDlls", r"\KnownDlls32"].map(|p| (p, "Directory"));
    let fixed = SYSTEM.iter().map(|(p, _)| (*p, "Directory")).chain(SYSTEM_LINKS.map(|(p, _)| (p, "SymbolicLink")));
    let mut all: Vec<_> = fixed.chain(known).filter_map(|(p, t)| Some((under(p)?, t))).collect();
    all.extend(b.names.all().filter_map(|(p, o)| Some((under(p)?, crate::objects::type_name(&o.object())))));
    all.sort();
    all
}

const _: () = assert!(sync::SESSION_ID == 1, "SYSTEM names session 1");
