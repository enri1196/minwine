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
use crate::family::{Family, Guard, ObjId};
use crate::sync::{SyncBackend, SyncObject};
use crate::waits::Named;
use crate::{NtLayer, Object, vfs};

/// `OBJ_PERMANENT`.
const OBJ_PERMANENT: u32 = 0x10;
/// How many links one name goes through (inferred; Windows ends a loop too).
const MAX_LINKS: u32 = 32;
/// How often a create looks again at a name that another process gives to
/// something of another type meanwhile; then it is a collision. What it can open
/// it opens under the lock that shows it, so that this does not depend on luck.
pub(crate) const TRIES: u32 = 64;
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
    let Some(start) = start_of(full) else { return full.to_string() };
    let names = full[start..].split('\\').skip(1).step_by(2);
    names.fold(full[..start].to_string(), |name, part| name + r"\" + part)
}

/// Where in `full` the names programs give start.
fn start_of(full: &str) -> Option<usize> {
    let within = |p: &str| full.starts_with(p) && full[p.len()..].starts_with('\\');
    let start = SYSTEM.iter().filter(|(p, makes)| *makes && within(p)).map(|(p, _)| p.len()).max();
    start.or(full.starts_with(UNNAMED).then_some(0))
}

/// The name the family's catalog has for the object whose full name is `full`.
/// What is in a directory a program made goes by that directory's instance
/// alone, which no two directories share, so that neither the way there nor the
/// instance takes room from its own name.
pub(crate) fn catalog_name(full: &str) -> Vec<u16> {
    match within_made(full) {
        Some((instance, leaf)) => units(&format!(r"{UNNAMED}{instance}\{leaf}")),
        None => units(full),
    }
}

/// The instance of the directory a program made that `full` is in, and its name
/// there.
fn within_made(full: &str) -> Option<(&str, &str)> {
    let (way, leaf) = full.rsplit_once('\\')?;
    let (_, instance) = way.rsplit_once('\\')?;
    // A name and an instance in turn, then the object's name.
    (parts(full)? >= 3).then_some((instance, leaf))
}

/// How many components `full` has after the directory of [`SYSTEM`]'s a
/// program makes objects in, or in all when it starts at an unnamed one.
fn parts(full: &str) -> Option<usize> {
    Some(full[start_of(full)?..].matches('\\').count())
}

/// The full name of what the catalog has as `name` and was looked up as `path`:
/// its own name as it was given, which may differ in case.
pub(crate) fn full_name(path: &str, name: &[u16]) -> String {
    let name = String::from_utf16_lossy(name);
    match (path.rsplit_once('\\'), name.rsplit_once('\\')) {
        (Some((way, _)), Some((_, leaf))) => format!(r"{way}\{leaf}"),
        _ => name,
    }
}

/// An instance no other directory has: the time in microseconds, which each
/// call here moves on, and the process.
fn new_instance(b: &NtLayer) -> u64 {
    static LAST: AtomicU64 = AtomicU64::new(LINK);
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_micros() as u64);
    let next = |last: u64| Some(now.max(last + 1));
    let time = LAST.try_update(Ordering::Relaxed, Ordering::Relaxed, next).map_or(now, |last| now.max(last + 1));
    // Process ids are multiples of four, and no two of the 1,024 members of a
    // family have the same (D272).
    time << 12 | b.process_id >> 2 & 0xFFF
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

/// What is at `path`. Its last component compares without case when `ci`, and
/// when it is on the way to another one (`way`): the directories there always
/// have (D984), but not [`SYSTEM_LINKS`], which are found as the call says. On
/// Windows `local\x` is not `Local\x` (native run, D536).
fn look(b: &NtLayer, path: &str, ci: bool, way: bool) -> Found {
    if let Some((p, _)) = system(path) {
        return Found::Directory(p.to_string(), 0);
    }
    if let Some((_, target)) = SYSTEM_LINKS.iter().find(|(p, _)| *p == path || ci && p.eq_ignore_ascii_case(path)) {
        return Found::Link(target.to_string());
    }
    let ci = ci || way;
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
    let Some(id) = f.lookup_name(&g, &catalog_name(path), ci) else { return Found::Nothing };
    let (name, target) = f.name_and_text(&g, id);
    match f.mark(&g, id) {
        0 => Found::Object(None),
        LINK => Found::Link(String::from_utf16_lossy(&target)),
        instance => Found::Directory(full_name(path, &name), instance),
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
            match (look(b, &format!(r"{at}\{leaf}"), ci, tail.is_some()), tail) {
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

/// What a name is asked for.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Use {
    Create,
    Open,
}

/// What an object of another type under the name answers: a create without
/// `OBJ_OPENIF` collides with whatever is there.
fn other_type(oa: &ObjectAttributes, to: Use) -> NtStatus {
    if to == Use::Create && oa.attributes & OBJ_OPENIF == 0 {
        NtStatus::OBJECT_NAME_COLLISION
    } else {
        NtStatus::OBJECT_TYPE_MISMATCH
    }
}

/// The full name of a named object that is no directory or link, and what is
/// there: `None` for no name. A directory is an object of [`other_type`].
pub(crate) fn object_at(b: &NtLayer, oa: &ObjectAttributes, to: Use) -> Result<Option<(String, Known)>, NtStatus> {
    let Some(place) = walk(b, oa, true)? else { return Ok(None) };
    let path = place.path();
    let known = match place.found {
        Found::Directory(..) => return Err(other_type(oa, to)),
        _ if !makes_objects(&place.parent) => return Err(NtStatus::OBJECT_PATH_NOT_FOUND),
        Found::Object(Some(o)) => Known::Here(o),
        Found::Object(None) => Known::Elsewhere,
        // A link that is there is followed; one made meanwhile is found by
        // whoever creates.
        Found::Link(_) | Found::Nothing => Known::Nothing,
    };
    Ok(Some((path, known)))
}

/// [`object_at`]'s name, for a type whose names stay in their process: what only
/// the family's catalog has is of another one.
pub(crate) fn object_name(b: &NtLayer, oa: &ObjectAttributes, to: Use) -> Result<Option<String>, NtStatus> {
    match object_at(b, oa, to)? {
        Some((_, Known::Elsewhere)) => Err(other_type(oa, to)),
        there => Ok(there.map(|(name, _)| name)),
    }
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
    let there = find_shared(b, path, false)?.filter(|o| matches!(**o, BaseObject::Directory(_)));
    there.ok_or(NtStatus::OBJECT_NAME_NOT_FOUND)
}

/// The directory or link `path` that another process of the family has,
/// entered in this process's names; or the one this process has of it.
pub(super) fn find_shared(b: &mut NtLayer, path: &str, ci: bool) -> Result<Option<Arc<BaseObject>>, NtStatus> {
    let Some(fam) = b.engine.family().cloned() else { return Ok(None) };
    let there = {
        let g = fam.lock();
        let Some(id) = fam.lookup_name(&g, &catalog_name(path), ci) else { return Ok(None) };
        shared(b, &fam, &g, id, path)?
    };
    there.map(|s| opened(b, s)).transpose()
}

/// The directory or link `id` of the family's catalog, which was looked up as
/// `path` under the lock `g`, taken with a reference for this process under the
/// same hold (D1257); [`opened`] is to follow. `None` for another type.
enum Shared {
    /// This process has it already.
    Own(Arc<BaseObject>),
    New(BaseObject),
}

fn shared(b: &NtLayer, fam: &Family, g: &Guard<'_>, id: ObjId, path: &str) -> Result<Option<Shared>, NtStatus> {
    let (mark, (name, target)) = (fam.mark(g, id), fam.name_and_text(g, id));
    if mark == 0 {
        return Ok(None);
    }
    let name = full_name(path, &name);
    let own = b.names.find(&if mark == LINK { name.clone() } else { inside(&name, mark) }, false);
    if let Some(Named::Base(o)) = own {
        return Ok(Some(Shared::Own(o)));
    }
    fam.add_ref(g, id, fam.member());
    let marker = Some(b.engine.import_with(g, id).map_err(|_| NtStatus::INSUFFICIENT_RESOURCES)?);
    Ok(Some(Shared::New(match mark {
        LINK => BaseObject::Link(Link { path: Some(name), target, marker }),
        instance => BaseObject::Directory(Directory { path: name, instance, marker }),
    })))
}

fn opened(b: &mut NtLayer, there: Shared) -> Result<Arc<BaseObject>, NtStatus> {
    match there {
        Shared::Own(o) => Ok(o),
        Shared::New(o) => known(b, o),
    }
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
    let there = b.engine.family().is_some_and(|f| f.lookup_name(&f.lock(), &catalog_name(path), false) == Some(id));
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

/// A new directory `path`; see [`make`].
pub(super) fn new_directory(b: &mut NtLayer, path: String, ci: bool, open: bool) -> Result<Option<Made>, NtStatus> {
    let marker = Some(b.engine.create_event(true, false).map_err(|_| NtStatus::INSUFFICIENT_RESOURCES)?);
    let instance = new_instance(b);
    make(b, BaseObject::Directory(Directory { path, instance, marker }), ci, open)
}

/// The directory or link of a create, with `STATUS_SUCCESS` for the new one and
/// `STATUS_OBJECT_NAME_EXISTS` for another process's.
pub(super) type Made = (NtStatus, Arc<BaseObject>);

/// Enter `o` in the names here and in the family's. When another process has
/// made one of its type under the name since the caller looked, that is opened
/// if `open`; `None` for whatever else is there.
fn make(b: &mut NtLayer, o: BaseObject, ci: bool, open: bool) -> Result<Option<Made>, NtStatus> {
    let link = matches!(o, BaseObject::Link(_));
    let path = o.path().unwrap_or_default();
    let taken = enter(b, &o, ci, |fam, g, id| {
        if open && (fam.mark(g, id) == LINK) == link { shared(b, fam, g, id, path) } else { Ok(None) }
    })?;
    match taken {
        None => Ok(Some((NtStatus::SUCCESS, known(b, o)?))),
        Some(theirs) => {
            let Some(theirs) = theirs? else { return Ok(None) };
            Ok(Some((NtStatus::OBJECT_NAME_EXISTS, opened(b, theirs)?)))
        }
    }
}

/// Enter `o` in the family's catalog, if there is one. When its name is taken
/// there, what `taken` says about the object that has it, under the lock.
pub(crate) fn enter<T>(
    b: &NtLayer,
    o: &BaseObject,
    ci: bool,
    taken: impl FnOnce(&Family, &Guard<'_>, ObjId) -> T,
) -> Result<Option<T>, NtStatus> {
    let (path, marker, mark, text) = match o {
        BaseObject::Directory(d) => (&d.path, &d.marker, d.instance, &[][..]),
        BaseObject::Link(Link { path: Some(path), target, marker }) => (path, marker, LINK, target.as_slice()),
        _ => return Ok(None),
    };
    let (Some(fam), Some(marker)) = (b.engine.family(), marker) else { return Ok(None) };
    let id = b.engine.promote(marker)?;
    let name = catalog_name(path);
    let g = fam.lock();
    if let Some(there) = fam.lookup_name(&g, &name, ci).filter(|there| *there != id) {
        return Ok(Some(taken(fam, &g, there)));
    }
    fam.insert_marked(&g, &name, id, mark, text)?;
    Ok(None)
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
/// for silos, which need `SeTcbPrivilege` (inferred); one there is not is the
/// fifth parameter's fault (run 51923981536, D1401).
pub(super) fn create_directory(
    b: &mut NtLayer,
    handle_out: GuestPtr<Handle>,
    access: u32,
    object: Option<&ObjectAttributes>,
    shadow: Handle,
    flags: u32,
) -> Result<NtReply, NtStatus> {
    if flags != 0 {
        return Err(if flags & !3 != 0 { NtStatus::INVALID_PARAMETER_5 } else { NtStatus::PRIVILEGE_NOT_HELD });
    }
    if shadow != Handle::NULL {
        root_of(b, shadow)?;
        return Err(NtStatus::NOT_IMPLEMENTED);
    }
    let attributes = object.map_or(0, |o| o.attributes);
    let (ci, open) = (attributes & OBJ_CASE_INSENSITIVE != 0, attributes & OBJ_OPENIF != 0);
    for _ in 0..TRIES {
        let place = match object {
            Some(oa) => destination(b, oa, false)?,
            None => None,
        };
        let path = match place {
            None => unnamed_path(b),
            Some(Place { found: Found::Directory(path, instance), .. }) => {
                let granted = granted(&path, access)?;
                match directory_at(b, &path, instance) {
                    Ok(o) => return reply(b, NtStatus::OBJECT_NAME_EXISTS, o, granted, attributes, handle_out),
                    // Closed meanwhile.
                    Err(NtStatus::OBJECT_NAME_NOT_FOUND) => path,
                    Err(s) => return Err(s),
                }
            }
            Some(place) => place.path(),
        };
        if let Some((status, o)) = new_directory(b, path, ci, open)? {
            return reply(b, status, o, directory::MAPPING.map(access), attributes, handle_out);
        }
    }
    Err(NtStatus::OBJECT_NAME_COLLISION)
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
    let (ci, open) = (attributes & OBJ_CASE_INSENSITIVE != 0, attributes & OBJ_OPENIF != 0);
    for _ in 0..TRIES {
        let place = match object {
            Some(oa) => destination(b, oa, true)?,
            None => None,
        };
        let path = place.as_ref().map(Place::path);
        if let (Some(Place { found: Found::Link(_), .. }), Some(path)) = (&place, &path) {
            if let Some(o) = link_at(b, path, ci)? {
                return reply(b, NtStatus::OBJECT_NAME_EXISTS, o, granted, attributes, handle_out);
            }
            // One of SYSTEM_LINKS is not a program's to change; another one was
            // closed meanwhile.
            if SYSTEM_LINKS.iter().any(|(p, _)| p.eq_ignore_ascii_case(path)) {
                return Err(NtStatus::ACCESS_DENIED);
            }
        }
        let marker = match &path {
            Some(_) => Some(b.engine.create_event(true, false).map_err(|_| NtStatus::INSUFFICIENT_RESOURCES)?),
            None => None,
        };
        let o = BaseObject::Link(Link { path, target: target.to_vec(), marker });
        if let Some((status, o)) = make(b, o, ci, open)? {
            return reply(b, status, o, granted, attributes, handle_out);
        }
    }
    Err(NtStatus::OBJECT_NAME_COLLISION)
}

/// The link `path` a program made, in this process or another.
fn link_at(b: &mut NtLayer, path: &str, ci: bool) -> Result<Option<Arc<BaseObject>>, NtStatus> {
    match b.names.find(path, ci) {
        Some(Named::Base(o)) => Ok(Some(o)),
        _ => Ok(find_shared(b, path, ci)?.filter(|o| matches!(**o, BaseObject::Link(_)))),
    }
}

/// `NtSetInformationSymbolicLink`: both classes (phnt's
/// `SymbolicLinkGlobalInformation` 1 and `SymbolicLinkAccessMask` 2) need
/// `SeTcbPrivilege` (inferred), and the handle `SYMBOLIC_LINK_SET`:
/// `SYMBOLIC_LINK_QUERY` alone was refused (run 52106714478, D1417).
pub(super) fn set_link(b: &NtLayer, link: Handle, class: u32, length: u32) -> Result<NtReply, NtStatus> {
    /// `SYMBOLIC_LINK_SET`.
    const SET: u32 = 2;
    link_of(b, link, SET)?;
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
