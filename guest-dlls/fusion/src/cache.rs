//! The cache on disk, `C:\Windows\assembly`, and the objects over it.

use alloc::vec::Vec;
use core::sync::atomic::{AtomicUsize, Ordering};

use assembly::{Bad, FOLDERS, Manifest, Name};
use guest_common::com::{IAssemblyCache, IAssemblyEnum, IAssemblyName, IUnknown, InstallReference};
use guest_common::object::{Answer, FALSE, OK, create};
use guest_common::ptr::GuestPtr;
use guest_common::{class, field, implement};
use nt_types::abi::AssemblyInfo;

use crate::error::{
    ASSEMBLY_EXPECTED, E_INVALIDARG, E_NOTIMPL, FILE_NOT_FOUND, INSUFFICIENT_BUFFER, NEWER_RUNTIME, NO_STRONG_NAME, R,
    done,
};
use crate::files::{self, Path, append, empty, give};
use crate::imports::{self as k, ProcessHeap};
use crate::name::{self, NameObject, Stored};

/// `C:\Windows\assembly`.
pub fn root() -> R<Path> {
    Path::windows()?.with(r"\assembly")
}

/// One of the [`FOLDERS`].
fn part_of(root: &Path, folder: &str) -> R<Path> {
    root.with("\\")?.with(folder)
}

/// An assembly in the cache.
struct Found {
    name: Stored,
    folder: Path,
    file: Path,
}

/// The assemblies `asked` asks for; all of them for `None`.
fn find(asked: Option<&Name>) -> R<Vec<Found, ProcessHeap>> {
    let root = root()?;
    let mut out = empty();
    for (folder, arch) in FOLDERS {
        let part = part_of(&root, folder)?;
        for simple in files::folders(&part)? {
            if asked.is_some_and(|n| !n.is_named(&Name { simple: &simple, ..Name::default() })) {
                continue;
            }
            let of_name = part.child(&simple)?;
            for leaf in files::folders(&of_name)? {
                let Some(name) = Name::of_folder(&simple, &leaf, arch) else { continue };
                if asked.is_some_and(|n| !n.asks_for(&name)) {
                    continue;
                }
                let folder = of_name.child(&leaf)?;
                let file = folder.child(&simple)?;
                let (dll, exe) = (file.with(".dll")?, file.with(".exe")?);
                let file = if dll.exists() { dll } else { exe };
                if file.exists() {
                    files::push(&mut out, Found { name: Stored::of(&name)?, folder, file })?;
                }
            }
        }
    }
    Ok(out)
}

const REFRESH: u32 = 1;
const FORCE_REFRESH: u32 = 2;

/// Copy an assembly's file into the cache. One that is there already stays
/// without a flag, and is replaced by the same or a later file version with
/// [`REFRESH`], by any with [`FORCE_REFRESH`].
fn install(flags: u32, from: GuestPtr<u16>) -> R<()> {
    if from.is_null() || flags & !(REFRESH | FORCE_REFRESH) != 0 {
        return Err(E_INVALIDARG);
    }
    let from = Path::of(&files::given(from)?)?;
    let bytes = files::read(&from)?;
    let m = Manifest::read(&bytes).map_err(|(Bad::NoAssembly | Bad::Damaged)| ASSEMBLY_EXPECTED)?;
    if !m.runtime.starts_with("v1.") && !m.runtime.starts_with("v2.") {
        return Err(NEWER_RUNTIME);
    }
    if m.has_more_files {
        crate::limit(b"fusion-files: an assembly of more than one file is not installed");
        return Err(E_NOTIMPL);
    }
    let (mut simple, mut culture, mut leaf) = (empty(), empty(), empty());
    append(&mut simple, m.name.encode_utf16())?;
    append(&mut culture, m.culture.encode_utf16())?;
    let version = m.version.map(Some);
    let name = Name { simple: &simple, version, culture: Some(&culture), key: Some(m.key), arch: m.arch };
    if !name.folder(&mut |u| files::push(&mut leaf, u))? {
        return Err(NO_STRONG_NAME);
    }
    crate::limit(b"fusion-signature: an assembly's strong name signature is not checked");
    let root = root()?;
    let part = part_of(&root, FOLDERS.iter().find(|f| f.1 == m.arch).map_or("GAC", |f| f.0))?;
    let of_name = part.child(&simple)?;
    let own = of_name.child(&leaf)?;
    let is_exe = from.get().len() >= 4
        && from.get().iter().rev().zip(".exe".bytes().rev()).all(|(&u, b)| u | 0x20 == u16::from(b | 0x20));
    let to = own.child(&simple)?.with(if is_exe { ".exe" } else { ".dll" })?;
    if to.exists() {
        let replace =
            flags & FORCE_REFRESH != 0 || flags & REFRESH != 0 && files::version(&from)? >= files::version(&to)?;
        if !replace {
            return Ok(());
        }
    }
    [&root, &part, &of_name, &own].into_iter().try_for_each(Path::make)?;
    done(k::CopyFileW(from.at(), to.at(), 0))
}

/// `IASSEMBLYCACHE_UNINSTALL_DISPOSITION_*`.
const UNINSTALLED: u32 = 1;
const STILL_IN_USE: u32 = 2;
const ALREADY_UNINSTALLED: u32 = 3;

/// Delete the assemblies a name asks for.
fn uninstall(asked: &Name) -> R<u32> {
    const SHARING_VIOLATION: u32 = 0x8007_0020;
    const ACCESS_DENIED: u32 = 0x8007_0005;
    let found = find(Some(asked))?;
    if found.is_empty() {
        return Ok(ALREADY_UNINSTALLED);
    }
    for f in &found {
        match done(k::DeleteFileW(f.file.at())) {
            Err(SHARING_VIOLATION | ACCESS_DENIED) => return Ok(STILL_IN_USE),
            r => r?,
        }
        // A folder with something else in it stays.
        k::RemoveDirectoryW(f.folder.at());
    }
    Ok(UNINSTALLED)
}

/// The assembly of the highest version that a name asks for.
fn query(asked: &Name, info: GuestPtr<AssemblyInfo>) -> R<()> {
    const INSTALLED: u32 = 1;
    let found = find(Some(asked))?.into_iter().max_by_key(|f| f.name.name().version).ok_or(FILE_NOT_FOUND)?;
    if info.is_null() {
        return Ok(());
    }
    field!(info, AssemblyInfo.flags).write(INSTALLED);
    field!(info, AssemblyInfo.kilobytes).write(files::size(&found.file)?.div_ceil(1024));
    let to = GuestPtr::new(nt_types::wide(field!(info, AssemblyInfo.path).read()));
    let room = field!(info, AssemblyInfo.path_room);
    if to.is_null() && room.read() != 0 {
        return Err(INSUFFICIENT_BUFFER);
    }
    give(found.file.get(), to, room)
}

/// `IAssemblyCache`: all of its state is on disk.
pub struct Cache;

class! { Cache in ProcessHeap { IAssemblyCache } }

/// Who installs an assembly is not kept, so nobody's uninstallation waits for
/// another's.
fn reference(given: GuestPtr<InstallReference>) {
    if !given.is_null() {
        crate::limit(b"fusion-references: the cache does not keep who installed an assembly");
    }
}

implement! {
    IAssemblyCache for Cache {
        fn uninstall_assembly(
            _s, _flags: u32, name: GuestPtr<u16>, by: GuestPtr<InstallReference>, disposition: GuestPtr<u32>,
        ) {
            reference(by);
            let what = uninstall(&name::parse(name)?.name())?;
            if !disposition.is_null() {
                disposition.write(what);
            }
            if what == UNINSTALLED { OK } else { FALSE }
        }
        fn query_assembly_info(_s, _flags: u32, name: GuestPtr<u16>, info: GuestPtr<AssemblyInfo>) {
            query(&name::parse(name)?.name(), info)?;
            OK
        }
        fn create_assembly_cache_item(
            _s, _flags: u32, _reserved: GuestPtr<u8>, _item: GuestPtr<GuestPtr<IUnknown>>, _name: GuestPtr<u16>,
        ) {
            crate::limit(b"fusion-cache-item: an assembly is installed from its file alone");
            Err(E_NOTIMPL)
        }
        fn create_assembly_scavenger(_s, _out: GuestPtr<GuestPtr<IUnknown>>) {
            Err(E_NOTIMPL)
        }
        fn install_assembly(_s, flags: u32, file: GuestPtr<u16>, by: GuestPtr<InstallReference>) {
            reference(by);
            install(flags, file)?;
            OK
        }
    }
}

pub fn cache(out: GuestPtr<GuestPtr<IAssemblyCache>>) -> Answer {
    create(Cache)?.into_com().give(out);
    OK
}

/// `IAssemblyEnum`: the assemblies there were when it was made.
pub struct Assemblies {
    names: Vec<Stored, ProcessHeap>,
    next: AtomicUsize,
}

class! { Assemblies in ProcessHeap { IAssemblyEnum } }

impl Assemblies {
    fn give(names: Vec<Stored, ProcessHeap>, next: usize, out: GuestPtr<GuestPtr<IAssemblyEnum>>) -> Answer {
        create(Assemblies { names, next: AtomicUsize::new(next) })?.into_com().give(out);
        OK
    }
}

implement! {
    IAssemblyEnum for Assemblies {
        fn get_next_assembly(s, _reserved: GuestPtr<u8>, out: GuestPtr<GuestPtr<IAssemblyName>>, _flags: u32) {
            if out.is_null() {
                return Err(E_INVALIDARG);
            }
            out.write(GuestPtr::null());
            let Some(name) = s.names.get(s.next.load(Ordering::Relaxed)) else { return FALSE };
            let object = NameObject::new(Stored::of(&name.name())?)?;
            s.next.fetch_add(1, Ordering::Relaxed);
            object.into_com().give(out);
            OK
        }
        fn reset(s) {
            s.next.store(0, Ordering::Relaxed);
            OK
        }
        fn clone(s, out: GuestPtr<GuestPtr<IAssemblyEnum>>) {
            if out.is_null() {
                return Err(E_INVALIDARG);
            }
            let mut names = empty();
            s.names.iter().try_for_each(|n| files::push(&mut names, Stored::of(&n.name())?))?;
            Assemblies::give(names, s.next.load(Ordering::Relaxed), out)
        }
    }
}

/// An enumerator of the assemblies a name asks for, or of all.
pub fn assemblies(asked: Option<&Name>, out: GuestPtr<GuestPtr<IAssemblyEnum>>) -> Answer {
    let mut names = empty();
    append(&mut names, find(asked)?.into_iter().map(|f| f.name))?;
    Assemblies::give(names, 0, out)
}

/// An enumerator of nothing.
pub fn none(out: GuestPtr<GuestPtr<IAssemblyEnum>>) -> Answer {
    Assemblies::give(empty(), 0, out)
}

/// The folder of the native images Windows' `ngen` makes for programs of the
/// process's width.
pub const NATIVE_IMAGES: &str =
    if cfg!(target_pointer_width = "64") { r"\NativeImages_v2.0.50727_64" } else { r"\NativeImages_v2.0.50727_32" };
