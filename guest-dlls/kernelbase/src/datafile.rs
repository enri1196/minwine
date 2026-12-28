//! `LoadLibraryEx` with `LOAD_LIBRARY_AS_DATAFILE`,
//! `LOAD_LIBRARY_AS_DATAFILE_EXCLUSIVE` and `LOAD_LIBRARY_AS_IMAGE_RESOURCE`
//! (D1119): a file mapped for its resources alone.
//!
//! Documented (LoadLibraryExW): no `DllMain`, no imports; the file is not in
//! the module lists; a data file's handle has bit 0 set and an image
//! resource's bit 1; a DLL that is already loaded as an executable module
//! answers its own handle and gains a reference; two loads are two mappings;
//! an exclusive data file cannot be opened for writing by others;
//! `FreeLibrary` ends the mapping. ntdll's resource functions read both
//! kinds of handle (`ntdll/src/resource.rs`), so `FindResource`,
//! `LoadResource`, `SizeofResource` and `EnumResource*` work on them.
//!
//! Seen on Windows (run 51620172278, D1158): a file that is not found is
//! `ERROR_FILE_NOT_FOUND`, one that is no PE file `ERROR_BAD_EXE_FORMAT` for
//! both kinds, as is a second `FreeLibrary` of a handle, and a load that
//! succeeds leaves the last error alone.
//!
//! Seen in run B27 (D1444): no kind loads a file that somebody has open for writing; a
//! directory is `ERROR_ACCESS_DENIED`, an empty file as an image resource no image.
//!
//! Inferred: a data-file flag with `LOAD_LIBRARY_AS_IMAGE_RESOURCE` maps an image and
//! falls back to a data file ("the loader chooses", Learn).

use guest_common::sync::SpinLock;
use nt_types::NtStatus;
use nt_types::file::{access, attribute, options as opt, share};
use nt_types::memory::PAGE_READONLY;
use nt_types::section::{self, sec};

use alloc::vec::Vec;

use crate::answer::*;
use crate::fileops::GetFileAttributesW;
use crate::handle::{HModule, Handle};
use crate::imports::ProcessHeap;
use crate::nt::{self, CURRENT_PROCESS, Create, NtPath, OBJ_CASE_INSENSITIVE, imports as ntdll};
use crate::owned::{File, Owned};
use crate::ptr::{self, GuestPtr};
use crate::search::Search;
use crate::text::*;

/// The tags of the handle of a data file and of an image resource
/// (`LDR_IS_DATAFILE`, `LDR_IS_IMAGEMAPPING`).
const DATA: u64 = 1;
const IMAGE: u64 = 2;
const TAGS: u64 = DATA | IMAGE;

/// Does `module` have a tag? Then it is no executable module.
pub(crate) fn is_tagged(module: HModule) -> bool {
    module.wide() & TAGS != 0
}

/// How to load a file for its resources.
#[derive(Clone, Copy)]
pub(crate) struct Kind {
    /// `LOAD_LIBRARY_AS_DATAFILE` or `_EXCLUSIVE`.
    pub data: bool,
    /// `LOAD_LIBRARY_AS_DATAFILE_EXCLUSIVE`.
    pub exclusive: bool,
    /// `LOAD_LIBRARY_AS_IMAGE_RESOURCE`.
    pub image: bool,
}

/// A mapping `LOAD_LIBRARY_AS_DATAFILE_EXCLUSIVE` made: where it is, and the open file
/// that keeps writers out until `FreeLibrary`.
struct Exclusive {
    base: GuestPtr<u8>,
    file: File,
}

type Mappings = Vec<Exclusive, ProcessHeap>;
static EXCLUSIVE: SpinLock<Option<Mappings>> = SpinLock::new(None);

/// Keep `mapping`'s file open.
fn keep(mapping: Exclusive) -> R<()> {
    // Declared first: the smaller list is given back when the lock is.
    let mut larger: Mappings = with_room(0)?;
    loop {
        let needed = {
            let mut kept = EXCLUSIVE.lock();
            let kept = kept.get_or_insert_with(|| Vec::new_in(ProcessHeap::new()));
            if larger.capacity() > kept.len() && kept.len() == kept.capacity() {
                larger.append(kept);
                core::mem::swap(kept, &mut larger);
            }
            if kept.len() < kept.capacity() {
                kept.push(mapping);
                return Ok(());
            }
            kept.len() + 1
        };
        larger = with_room(2 * needed)?;
    }
}

const EXE_MACHINE_TYPE_MISMATCH: Win32 = Win32(216);

/// Load `name` as `kind` says, looking for a name without a full path as
/// `search` (`LOAD_LIBRARY_SEARCH_*`, 0: the standard order) says: the
/// tagged handle.
pub(crate) fn load(name: GuestPtr<u16>, kind: Kind, search: u32) -> R<HModule> {
    let name = Text::new(name)?;
    if name.units().is_empty() {
        return Err(Win32::INVALID_PARAMETER);
    }
    if let Some(module) = loaded(&name) {
        return Ok(module);
    }
    let dll = nt::units::<4>(".dll");
    let what = Search::new(name.units(), &dll);
    let found = if is_relative(&name) {
        what.in_list(&directories(&name, search).map_err(|_| Win32::FILE_NOT_FOUND)?)
    } else {
        what.in_directory(&[])
    };
    let missing = || match GetFileAttributesW(name.ptr()) {
        a if a != u32::MAX && a & attribute::DIRECTORY != 0 => Win32::ACCESS_DENIED,
        _ => Win32::FILE_NOT_FOUND,
    };
    let file = open(&found?.ok_or_else(missing)?)?;
    let (view, tag) = map(&file, kind)?;
    if kind.exclusive {
        keep(Exclusive { base: view.base, file })?;
    }
    Ok(HModule::from_wide(view.into_base().addr() | tag))
}

/// The executable module `name`, with one reference more, if it is loaded.
fn loaded(name: &Text) -> Option<HModule> {
    let mut name = nt::string(name.units()).ok()?;
    let mut module = HModule::NULL;
    let (name, at) = (GuestPtr::of(&mut name), GuestPtr::of(&mut module));
    let there = ntdll::LdrGetDllHandle(GuestPtr::null(), GuestPtr::null(), name, at) == NtStatus::SUCCESS
        && ntdll::LdrAddRefDll(0, module) == NtStatus::SUCCESS;
    there.then_some(module)
}

/// Is `name` looked up in the search directories? A bare name or a relative
/// path, except one that starts with `.` or `..`, which a data-file load
/// treats as an absolute path (Learn).
fn is_relative(name: &Text) -> bool {
    const RELATIVE: u32 = 5;
    let units = name.units();
    let dots = units.iter().take(2).take_while(|&&c| c == u16::from(b'.')).count();
    ntdll::RtlDetermineDosPathNameType_U(name.ptr()) == RELATIVE
        && (dots == 0 || !matches!(units.get(dots), Some(0x5C | 0x2F)))
}

/// The directories that a load of `name` with `search` looks in, which ntdll
/// knows (D1277), with a `;` behind each. Windows makes one text of them for a
/// data file, so a `;` in a directory's name ends it (run 52106714478, D1416).
fn directories(name: &Text, search: u32) -> R<Units> {
    /// ntdll's strings, one after another, an empty one at the end; given back when
    /// dropped.
    struct List(GuestPtr<u16>);
    impl Drop for List {
        fn drop(&mut self) {
            ntdll::RtlReleasePath(self.0);
        }
    }
    let mut dirs = GuestPtr::null();
    check(ntdll::minwine_dll_directories(name.ptr(), search, GuestPtr::of(&mut dirs)))?;
    let list = List(dirs);
    let mut from = list.0;
    let mut all = with_room(0)?;
    while from.read() != 0 {
        let directory = copy_in(ptr::wide_str(from), 0)?;
        all.try_reserve(directory.len() + 1).map_err(|_| Win32::NOT_ENOUGH_MEMORY)?;
        all.extend_from_slice(&directory);
        all.push(u16::from(b';'));
        from = from.add(directory.len() + 1);
    }
    Ok(all)
}

/// Open the file at `path`, which nobody may have open for writing, whatever the kind
/// (run B27).
fn open(path: &Text) -> R<File> {
    let mut path = NtPath::new(path.ptr()).map_err(of_status)?;
    let create = Create {
        access: access::FILE_GENERIC_READ | access::SYNCHRONIZE,
        attributes: 0,
        share: share::READ | share::DELETE,
        disposition: nt_types::file::disposition::FILE_OPEN,
        options: opt::FILE_SYNCHRONOUS_IO_NONALERT | opt::FILE_NON_DIRECTORY_FILE,
    };
    create.file(&mut path.attributes(OBJ_CASE_INSENSITIVE)).map(|(file, _)| file).map_err(of_status)
}

/// A view of a file, unmapped when dropped.
struct View {
    base: GuestPtr<u8>,
    size: usize,
}

impl Drop for View {
    fn drop(&mut self) {
        ntdll::NtUnmapViewOfSection(CURRENT_PROCESS, self.base);
    }
}

impl View {
    /// A read-only one with the section attributes `attributes`.
    fn new(file: &File, attributes: u32) -> R<View> {
        let mut section = Handle::NULL;
        check(ntdll::NtCreateSection(
            GuestPtr::of(&mut section),
            section::QUERY | section::MAP_READ,
            GuestPtr::null(),
            GuestPtr::null(),
            PAGE_READONLY,
            attributes,
            file.handle(),
        ))?;
        let section = Owned::new(section);
        let (mut base, mut size) = (GuestPtr::null(), 0);
        let status = ntdll::NtMapViewOfSection(
            section.handle(),
            CURRENT_PROCESS,
            GuestPtr::of(&mut base),
            0,
            0,
            GuestPtr::null(),
            GuestPtr::of(&mut size),
            section::VIEW_UNMAP,
            0,
            PAGE_READONLY,
        );
        // An image not at its base, or of another machine, is a success (D445).
        if status.is_error() { Err(of_status(status)) } else { Ok(View { base, size }) }
    }

    /// Where it is, to be unmapped by `FreeLibrary`.
    fn into_base(self) -> GuestPtr<u8> {
        core::mem::ManuallyDrop::new(self).base
    }
}

/// The view of `file` that `kind` asks for, and the tag of its handle.
fn map(file: &File, kind: Kind) -> R<(View, u64)> {
    if kind.image {
        match View::new(file, sec::IMAGE) {
            Ok(view) => return Ok((view, IMAGE)),
            Err(_) if kind.data => {}
            // Whatever the section call finds wrong with the image.
            Err(EXE_MACHINE_TYPE_MISMATCH | FILE_INVALID) => return Err(BAD_EXE_FORMAT),
            Err(e) => return Err(e),
        }
    }
    let view = View::new(file, sec::COMMIT)?;
    let mut headers = GuestPtr::null();
    match ntdll::RtlImageNtHeaderEx(0, view.base, view.size as u64, GuestPtr::of(&mut headers)) {
        NtStatus::SUCCESS => Ok((view, DATA)),
        _ => Err(BAD_EXE_FORMAT),
    }
}

/// `FreeLibrary` of the tagged handle `module`. One that maps nothing is no image
/// (seen: `ERROR_BAD_EXE_FORMAT`).
pub(crate) fn free(module: HModule) -> R<()> {
    let base = GuestPtr::new(module.wide() & !TAGS);
    // Its file is closed behind the unmapping, when this is dropped.
    let _file = EXCLUSIVE.with(|kept| {
        let kept = kept.as_mut()?;
        let at = kept.iter().position(|mapping| mapping.base == base)?;
        Some(kept.swap_remove(at).file)
    });
    match ntdll::NtUnmapViewOfSection(CURRENT_PROCESS, base) {
        NtStatus::SUCCESS => Ok(()),
        _ => Err(of_status(NtStatus::INVALID_IMAGE_FORMAT)),
    }
}
