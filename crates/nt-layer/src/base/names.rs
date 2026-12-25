//! Object directories and symbolic links a program makes (D1300), and what a
//! name leads to through them.
//!
//! - The directories every process finds are [`SYSTEM`]'s; `\KnownDlls` stays
//!   [`crate::objdir`]'s. A name relative to a directory's handle, or under a
//!   directory a program made, becomes a full name here, which is how the
//!   other named objects (events, sections, ports, jobs) are known, so all of
//!   them live in these directories.
//! - A directory lasts as long as a handle to it is open, in any process of
//!   the family, and so does a link: an event entered in the family's catalog
//!   (D273) under its name stands for it there, with a mark that says what it
//!   is. What a program finds in a listing are its own process's objects
//!   (`limit directory-listing`).
//! - Each directory a program makes is another one, whatever its name: what is
//!   in it is known by the directory's name and its instance ([`Directory`]),
//!   so one made again under the same name does not have the objects of the one
//!   before, some of which may live on (inferred).

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use guest_mem::GuestPtr;
use nt_abi::{NtReply, ObjectAttributes};
use nt_types::file::OBJ_CASE_INSENSITIVE;
use nt_types::file::access::{MAXIMUM_ALLOWED, READ_CONTROL};
use nt_types::sync::{self, OBJ_OPENIF, directory, symbolic_link};
use nt_types::{Handle, NtStatus};

use super::{BaseObject, check_attributes, reply};
use crate::family::ObjId;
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
    /// Which of the directories that have had this name it is; 0 for
    /// [`SYSTEM`]'s.
    pub(crate) instance: u64,
    /// What the family's catalog knows it by: none for [`SYSTEM`]'s.
    pub(crate) marker: Option<SyncObject>,
}

impl Directory {
    pub fn named(&self) -> bool {
        !self.path.starts_with(UNNAMED)
    }

    /// The first part of the full name of what is in it.
    pub(super) fn inside(&self) -> String {
        inside(&self.path, self.instance)
    }
}

/// [`Directory::inside`]: the instance is a component of its own, so the
/// components after a directory of [`SYSTEM`]'s are a name and an instance in
/// turn.
fn inside(path: &str, instance: u64) -> String {
    if instance == 0 { path.to_string() } else { format!(r"{path}\{instance:x}") }
}

/// The name a program knows an object by, whose full name here is `full`:
/// without the instances of the directories it is in.
pub(crate) fn shown(full: &str) -> String {
    let within = |p: &str| full.starts_with(p) && full[p.len()..].starts_with('\\');
    let start = SYSTEM.iter().filter(|(p, makes)| *makes && within(p)).map(|(p, _)| p.len()).max();
    let start = match start {
        Some(n) => n,
        None if full.starts_with(UNNAMED) => 0,
        None => return full.to_string(),
    };
    let names = full[start..].split('\\').skip(1).step_by(2);
    names.fold(full[..start].to_string(), |name, part| name + r"\" + part)
}

/// An instance no directory of the same name has had: the time, which each
/// call here moves on. Two processes take turns to make one name, under the
/// family's lock.
fn new_instance() -> u64 {
    static LAST: AtomicU64 = AtomicU64::new(LINK);
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_nanos() as u64);
    let next = |last: u64| Some(now.max(last + 1));
    LAST.try_update(Ordering::Relaxed, Ordering::Relaxed, next).map_or(now, |last| now.max(last + 1))
}

/// A symbolic link.
#[derive(Debug)]
pub struct Link {
    pub path: Option<String>,
    pub target: Vec<u16>,
    /// What the family's catalog knows it by: none for an unnamed one or one
    /// of [`SYSTEM_LINKS`].
    pub(crate) marker: Option<SyncObject>,
}

/// The mark of a link in the family's catalog; another one but 0 is a
/// directory's instance.
const LINK: u64 = 1;

/// What is at a full name.
enum Found {
    /// A directory: its full name and instance.
    Directory(String, u64),
    /// A link's target.
    Link(String),
    /// Another object: one of this process's, or one that only the family's
    /// catalog has.
    Object(Option<Named>),
    Nothing,
}

fn system(path: &str) -> Option<&'static (&'static str, bool)> {
    SYSTEM.iter().find(|(p, _)| p.eq_ignore_ascii_case(path))
}

/// What is at `path`, whose last component compares without case when `ci`.
fn look(b: &NtLayer, path: &str, ci: bool) -> Found {
    if let Some((p, _)) = system(path) {
        return Found::Directory(p.to_string(), 0);
    }
    if let Some((_, target)) = SYSTEM_LINKS.iter().find(|(p, _)| p.eq_ignore_ascii_case(path)) {
        return Found::Link(target.to_string());
    }
    if path.starts_with(UNNAMED) && !path[1..].contains('\\') {
        return Found::Nothing;
    }
    if let Some(o) = b.names.find(path, ci) {
        return match &o {
            Named::Base(base) => match &**base {
                BaseObject::Directory(d) => Found::Directory(d.path.clone(), d.instance),
                BaseObject::Link(l) => Found::Link(String::from_utf16_lossy(&l.target)),
                _ => Found::Object(Some(o)),
            },
            _ => Found::Object(Some(o)),
        };
    }
    let Some(f) = b.engine.family() else { return Found::Nothing };
    let g = f.lock();
    let Some(id) = f.lookup_name(&g, &units(path), ci) else { return Found::Nothing };
    let (name, target) = f.name_and_text(&g, id);
    match f.mark(&g, id) {
        0 => Found::Object(None),
        LINK => Found::Link(String::from_utf16_lossy(&target)),
        instance => Found::Directory(String::from_utf16_lossy(&name), instance),
    }
}

fn units(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

/// The directory behind `root`, for a name relative to it: any handle to it
/// will do, whatever its rights.
fn root_of(b: &NtLayer, root: Handle) -> Result<Found, NtStatus> {
    base_of(b, root, 0, |o| match o {
        BaseObject::Directory(d) => Some(Found::Directory(d.path.clone(), d.instance)),
        _ => None,
    })
}

/// Where a name leads.
struct Place {
    /// The first part of the full name of what is in the directory it is in,
    /// and its own there; `leaf` is empty for a directory reached by its
    /// handle, or the root.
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
        let root = root_of(b, oa.root)?;
        let Found::Directory(path, instance) = &root else { unreachable!("a directory") };
        if name.is_empty() {
            return Ok(Some(Place { parent: path.clone(), found: root, leaf: String::new() }));
        }
        if name.starts_with('\\') {
            return Err(NtStatus::OBJECT_PATH_SYNTAX_BAD);
        }
        (inside(path, *instance), name)
    } else {
        if name.is_empty() {
            return Ok(None);
        }
        let rest = name.strip_prefix('\\').ok_or(NtStatus::OBJECT_PATH_SYNTAX_BAD)?;
        // The way to the named objects, which nearly every name takes.
        let known = SYSTEM.iter().filter(|(_, makes)| *makes).find_map(|(p, _)| {
            let (way, tail) = name.split_at_checked(p.len())?;
            Some((p.to_string(), tail.strip_prefix('\\').filter(|_| way.eq_ignore_ascii_case(p))?.to_string()))
        });
        known.filter(|(_, tail)| !tail.is_empty()).unwrap_or_else(|| (String::new(), rest.to_string()))
    };
    for _ in 0..MAX_LINKS {
        loop {
            if at.is_empty() && rest.is_empty() {
                return Ok(Some(Place { found: Found::Directory(at.clone(), 0), parent: at, leaf: rest }));
            }
            let (leaf, tail) = rest.split_once('\\').map_or((rest.as_str(), None), |(l, t)| (l, Some(t)));
            if leaf.is_empty() {
                return Err(NtStatus::OBJECT_NAME_INVALID);
            }
            // The directories on the way compare without case, as minwine's
            // always have (D984).
            match (look(b, &format!(r"{at}\{leaf}"), ci || tail.is_some()), tail) {
                (Found::Directory(d, instance), Some(tail)) => (at, rest) = (inside(&d, instance), tail.to_string()),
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

/// What has the name of an object that is no directory or link.
pub(crate) enum Known {
    /// An object of this process.
    Here(Named),
    /// One the family's catalog has.
    Elsewhere,
    Nothing,
}

/// The full name of a named object that is no directory or link, and what is
/// there: `None` for no name. The name of a directory is
/// `STATUS_OBJECT_TYPE_MISMATCH`.
pub(crate) fn object_at(b: &NtLayer, oa: &ObjectAttributes) -> Result<Option<(String, Known)>, NtStatus> {
    let Some(place) = walk(b, oa, true)? else { return Ok(None) };
    let path = place.path();
    let known = match place.found {
        Found::Directory(..) => return Err(NtStatus::OBJECT_TYPE_MISMATCH),
        _ if !makes_objects(&place.parent) => return Err(NtStatus::OBJECT_PATH_NOT_FOUND),
        Found::Object(Some(o)) => Known::Here(o),
        Found::Object(None) => Known::Elsewhere,
        // A link that is there is followed; one made meanwhile is found by
        // whoever creates.
        Found::Link(_) | Found::Nothing => Known::Nothing,
    };
    Ok(Some((path, known)))
}

/// [`object_at`]'s name.
pub(crate) fn object_name(b: &NtLayer, oa: &ObjectAttributes) -> Result<Option<String>, NtStatus> {
    Ok(object_at(b, oa)?.map(|(name, _)| name))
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

/// The directory `path` of this `instance`, which [`look`] found.
fn directory_at(b: &mut NtLayer, path: &str, instance: u64) -> Result<Arc<BaseObject>, NtStatus> {
    if system(path).is_some() {
        let d = Directory { path: path.to_string(), instance: 0, marker: None };
        return Ok(Arc::new(BaseObject::Directory(d)));
    }
    // By its instance, which finds a namespace that was deleted too.
    if let Some(Named::Base(o)) = b.names.find(&inside(path, instance), false) {
        return Ok(o);
    }
    find_shared(b, path, false)?.ok_or(NtStatus::OBJECT_NAME_NOT_FOUND)
}

/// The directory or link `path` that another process of the family has,
/// entered in this process's names; or the one this process has of it.
pub(super) fn find_shared(b: &mut NtLayer, path: &str, ci: bool) -> Result<Option<Arc<BaseObject>>, NtStatus> {
    let Some(fam) = b.engine.family().cloned() else { return Ok(None) };
    let (id, mark, name, target) = {
        let g = fam.lock();
        let Some(id) = fam.lookup_name(&g, &units(path), ci) else { return Ok(None) };
        let (mark, (name, target)) = (fam.mark(&g, id), fam.name_and_text(&g, id));
        let name = String::from_utf16_lossy(&name);
        if mark == 0 {
            return Ok(None);
        }
        let own = b.names.find(&if mark == LINK { name.clone() } else { inside(&name, mark) }, false);
        if let Some(Named::Base(o)) = own {
            return Ok(Some(o));
        }
        fam.add_ref(&g, id, fam.member());
        (id, mark, name, target)
    };
    let marker = Some(b.engine.import(id).map_err(|_| NtStatus::INSUFFICIENT_RESOURCES)?);
    let o = match mark {
        LINK => BaseObject::Link(Link { path: Some(name), target, marker }),
        instance => BaseObject::Directory(Directory { path: name, instance, marker }),
    };
    known(b, o).map(Some)
}

/// Enter `o` in this process's names.
fn known(b: &mut NtLayer, o: BaseObject) -> Result<Arc<BaseObject>, NtStatus> {
    let (path, inside) = match &o {
        BaseObject::Directory(d) => (Some(d.path.clone()), Some(d.inside())),
        BaseObject::Link(l) => (l.path.clone(), None),
        _ => (None, None),
    };
    let o = Arc::new(o);
    for name in path.iter().chain(&inside) {
        b.names.insert(name, Named::Base(o.clone()))?;
    }
    Ok(o)
}

/// Enter an inherited directory or link, whose family object is `id`, in this
/// process's names. One deleted already, or given a later name, is known by its
/// instance only.
pub(crate) fn inherited(b: &mut NtLayer, o: BaseObject, id: Option<ObjId>) -> Result<Arc<BaseObject>, NtStatus> {
    let (Some(id), Some(path)) = (id, o.path()) else { return Ok(Arc::new(o)) };
    let there = b.engine.family().is_some_and(|f| f.lookup_name(&f.lock(), &units(path), false) == Some(id));
    if there {
        return known(b, o);
    }
    let inside = if let BaseObject::Directory(d) = &o { Some(d.inside()) } else { None };
    let o = Arc::new(o);
    if let Some(inside) = inside {
        b.names.insert(&inside, Named::Base(o.clone()))?;
    }
    Ok(o)
}

/// A new directory `path`, entered in the names here and in the family's.
/// `None`: another process has made something of that name since the caller
/// looked, so that one of them makes it and the others find it.
pub(super) fn new_directory(b: &mut NtLayer, path: String, ci: bool) -> Result<Option<Arc<BaseObject>>, NtStatus> {
    let marker = Some(b.engine.create_event(true, false).map_err(|_| NtStatus::INSUFFICIENT_RESOURCES)?);
    let o = BaseObject::Directory(Directory { path, instance: new_instance(), marker });
    if enter(b, &o, ci)? { known(b, o).map(Some) } else { Ok(None) }
}

/// Enter `o` in the family's catalog, if there is one: false when its name is
/// taken there.
pub(crate) fn enter(b: &NtLayer, o: &BaseObject, ci: bool) -> Result<bool, NtStatus> {
    let (path, marker, mark, text) = match o {
        BaseObject::Directory(d) => (&d.path, &d.marker, d.instance, &[][..]),
        BaseObject::Link(Link { path: Some(path), target, marker }) => (path, marker, LINK, target.as_slice()),
        _ => return Ok(true),
    };
    let (Some(fam), Some(marker)) = (b.engine.family(), marker) else { return Ok(true) };
    let id = b.engine.promote(marker)?;
    let g = fam.lock();
    if fam.lookup_name(&g, &units(path), ci).is_some_and(|there| there != id) {
        return Ok(false);
    }
    fam.insert_marked(&g, &units(path), id, mark, text)?;
    Ok(true)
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
        // The root, or the directory of the handle, by no name of its own
        // (inferred).
        Found::Directory(..) if link && place.leaf.is_empty() => Err(NtStatus::OBJECT_TYPE_MISMATCH),
        Found::Nothing if !makes_objects(&place.parent) => Err(NtStatus::ACCESS_DENIED),
        Found::Nothing => Ok(Some(place)),
        _ if oa.attributes & OBJ_OPENIF == 0 => Err(NtStatus::OBJECT_NAME_COLLISION),
        Found::Directory(..) if !link => Ok(Some(place)),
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
        root_of(b, shadow)?;
        return Err(NtStatus::NOT_IMPLEMENTED);
    }
    let attributes = object.map_or(0, |o| o.attributes);
    loop {
        let place = match object {
            Some(oa) => destination(b, oa, false)?,
            None => None,
        };
        let path = match place {
            None => unnamed_path(b),
            Some(Place { found: Found::Directory(path, instance), .. }) => {
                let granted = granted(&path, access)?;
                let o = directory_at(b, &path, instance)?;
                return reply(b, NtStatus::OBJECT_NAME_EXISTS, o, granted, attributes, handle_out);
            }
            Some(place) => place.path(),
        };
        // Taken meanwhile: look again at what is there now.
        if let Some(o) = new_directory(b, path, attributes & OBJ_CASE_INSENSITIVE != 0)? {
            return reply(b, NtStatus::SUCCESS, o, directory::MAPPING.map(access), attributes, handle_out);
        }
    }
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
    let ci = attributes & OBJ_CASE_INSENSITIVE != 0;
    loop {
        let place = match object {
            Some(oa) => destination(b, oa, true)?,
            None => None,
        };
        let path = place.as_ref().map(Place::path);
        if let (Some(Place { found: Found::Link(_), .. }), Some(path)) = (&place, &path) {
            // One of SYSTEM_LINKS is not a program's to change.
            let o = link_at(b, path, ci)?.ok_or(NtStatus::ACCESS_DENIED)?;
            return reply(b, NtStatus::OBJECT_NAME_EXISTS, o, granted, attributes, handle_out);
        }
        let marker = match &path {
            Some(_) => Some(b.engine.create_event(true, false).map_err(|_| NtStatus::INSUFFICIENT_RESOURCES)?),
            None => None,
        };
        let o = BaseObject::Link(Link { path, target: target.to_vec(), marker });
        if enter(b, &o, ci)? {
            let o = known(b, o)?;
            return reply(b, NtStatus::SUCCESS, o, granted, attributes, handle_out);
        }
    }
}

/// The link `path` a program made, in this process or another.
fn link_at(b: &mut NtLayer, path: &str, ci: bool) -> Result<Option<Arc<BaseObject>>, NtStatus> {
    match b.names.find(path, ci) {
        Some(Named::Base(o)) => Ok(Some(o)),
        _ => find_shared(b, path, ci),
    }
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
        (Found::Directory(path, instance), false) => {
            let granted = granted(path, access)?;
            let o = directory_at(b, path, *instance)?;
            reply(b, NtStatus::SUCCESS, o, granted, oa.attributes, handle_out)
        }
        (Found::Link(target), true) => {
            let path = place.path();
            let o = match link_at(b, &path, oa.attributes & OBJ_CASE_INSENSITIVE != 0)? {
                Some(o) => o,
                // One of SYSTEM_LINKS.
                None => Arc::new(BaseObject::Link(Link { path: Some(path), target: units(target), marker: None })),
            };
            reply(b, NtStatus::SUCCESS, o, symbolic_link::MAPPING.map(access), oa.attributes, handle_out)
        }
        (Found::Nothing, _) if place.parent.is_empty() => Err(NtStatus::NOT_IMPLEMENTED),
        (Found::Nothing, _) => Err(NtStatus::OBJECT_NAME_NOT_FOUND),
        _ => Err(NtStatus::OBJECT_TYPE_MISMATCH),
    }
}

/// What the full names of the objects in the directory behind `h` start with;
/// the handle needs `right`.
pub(crate) fn directory_of(b: &NtLayer, h: Handle, right: u32) -> Result<String, NtStatus> {
    base_of(b, h, right, |o| match o {
        BaseObject::Directory(d) => Some(d.inside()),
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

/// The entries of the directory whose objects' full names start with `path`,
/// (name, type name), by name.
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
