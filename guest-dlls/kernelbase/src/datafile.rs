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
//! Inferred: a plain data file is opened with all sharing;
//! a data-file flag with `LOAD_LIBRARY_AS_IMAGE_RESOURCE` maps an image and
//! falls back to a data file ("the loader chooses", Learn).

use guest_common::ptr::{self, GuestPtr, addr_of, read_u16};
use guest_common::sync::SpinLock;
use nt_types::NtStatus;
use nt_types::file::{access, options as opt, share};
use nt_types::memory::PAGE_READONLY;
use nt_types::section::{self, sec};

use crate::answer::{R, Win32, check};
use crate::base::{self, CURRENT_PROCESS, NtPath, err};
use crate::imports;
use crate::search::Search;
use crate::text::{Text, Units, copy_in, with_room};

/// The handle's tags: a data file, an image resource
/// (`LDR_IS_DATAFILE`, `LDR_IS_IMAGEMAPPING`).
const DATA: u64 = 1;
const IMAGE: u64 = 2;
pub(crate) const TAGS: u64 = DATA | IMAGE;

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

/// The mappings `LOAD_LIBRARY_AS_DATAFILE_EXCLUSIVE` made: the view and the
/// file handle that keeps writers out until `FreeLibrary`. View 0 is a free
/// slot.
const EXCLUSIVE_SLOTS: usize = 64;
static EXCLUSIVE: SpinLock<[(u64, u64); EXCLUSIVE_SLOTS]> = SpinLock::new([(0, 0); EXCLUSIVE_SLOTS]);

/// `ERROR_EXE_MACHINE_TYPE_MISMATCH`.
const ERROR_EXE_MACHINE_TYPE_MISMATCH: u32 = 216;

/// Load `name` as `kind` says, looking for a name without a full path as
/// `search` (`LOAD_LIBRARY_SEARCH_*`, 0: the standard order) says: the
/// tagged handle, or the Win32 error.
pub(crate) fn load(name: u64, kind: Kind, search: u32) -> Result<u64, u32> {
    if read_u16(name) == 0 {
        return Err(err::INVALID_PARAMETER);
    }
    let text = Text::new(GuestPtr::<u16>::new(name)).map_err(|e| e.0)?;
    let mut us = base::unicode_string(text.ptr().addr());
    let mut module = 0u64;
    if imports::LdrGetDllHandle(0, 0, addr_of(&mut us), addr_of(&mut module)) == 0
        && imports::LdrAddRefDll(0, module) == 0
    {
        return Ok(module);
    }
    let dll = b".dll".map(u16::from);
    let what = Search::new(text.units(), &dll);
    let found = if is_relative(text.ptr().addr()) {
        let directories = directories(&text, search).map_err(|_| err::FILE_NOT_FOUND)?;
        what.in_list(&directories)
    } else {
        what.in_directory(&[])
    };
    let path = found.map_err(|e| e.0)?.ok_or(err::FILE_NOT_FOUND)?;
    let file = open(path.ptr().addr(), kind.exclusive)?;
    let made = map(file, kind);
    let keep = match made {
        Ok(h) if kind.exclusive => EXCLUSIVE.with(|slots| {
            let slot = slots.iter_mut().find(|s| s.0 == 0)?;
            *slot = (h & !TAGS, file);
            Some(())
        }),
        _ => None,
    };
    if keep.is_some() {
        return made;
    }
    base::close(file);
    match made {
        Ok(h) if kind.exclusive => {
            // No slot to keep the file open with: not an exclusive load.
            unmap(h);
            Err(err::NOT_ENOUGH_MEMORY)
        }
        r => r,
    }
}

/// Is `name` looked up in the search directories? A bare name or a relative
/// path, except one that starts with `.` or `..`, which a data-file load
/// treats as an absolute path (Learn).
fn is_relative(name: u64) -> bool {
    const RELATIVE: u32 = 5;
    let at = |i: usize| GuestPtr::<u16>::new(name).add(i).read();
    let dot = u16::from(b'.');
    let sep = |c: u16| c == u16::from(b'\\') || c == u16::from(b'/');
    if imports::RtlDetermineDosPathNameType_U(name) != RELATIVE {
        return false;
    }
    let dots = (0..2).take_while(|&i| at(i) == dot).count();
    dots == 0 || !sep(at(dots))
}

/// The directories that a load of `name` with `search` looks in, which ntdll
/// knows (D1277), with a `;` behind each. Windows makes one text of them for a
/// data file, so a `;` in a directory's name ends it (run 52106714478, D1416).
fn directories(name: &Text, search: u32) -> R<Units> {
    /// ntdll's strings, one after another, an empty one at the end; given back when
    /// dropped.
    struct List(u64);
    impl Drop for List {
        fn drop(&mut self) {
            imports::RtlReleasePath(self.0);
        }
    }
    let mut dirs = 0u64;
    check(NtStatus(imports::minwine_dll_directories(name.ptr().addr(), search, addr_of(&mut dirs))))?;
    let list = List(dirs);
    let mut from = GuestPtr::<u16>::new(list.0);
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

fn open(path: u64, exclusive: bool) -> Result<u64, u32> {
    let win32 = imports::RtlNtStatusToDosError;
    let mut nt = NtPath::new(path).map_err(win32)?;
    let sharing = if exclusive { share::READ | share::DELETE } else { share::VALID };
    base::open_nt(
        &mut nt.us,
        access::FILE_GENERIC_READ,
        sharing,
        opt::FILE_SYNCHRONOUS_IO_NONALERT | opt::FILE_NON_DIRECTORY_FILE,
    )
    .map_err(win32)
}

fn map(file: u64, kind: Kind) -> Result<u64, u32> {
    if kind.image {
        let r = view(file, sec::IMAGE);
        if r.is_ok() || !kind.data {
            // Whatever the section call finds wrong with the image.
            return r.map(|(base, _)| base | IMAGE).map_err(|e| match e {
                ERROR_EXE_MACHINE_TYPE_MISMATCH => err::BAD_EXE_FORMAT,
                e => e,
            });
        }
    }
    let (base, size) = view(file, sec::COMMIT)?;
    let mut nt = 0u64;
    if imports::RtlImageNtHeaderEx(0, base, size, addr_of(&mut nt)) != 0 {
        unmap(base);
        return Err(err::BAD_EXE_FORMAT);
    }
    Ok(base | DATA)
}

/// A read-only view of `file` with the section attributes `attributes`: its
/// base and size.
fn view(file: u64, attributes: u32) -> Result<(u64, u64), u32> {
    let mut section = 0u64;
    let s = imports::NtCreateSection(
        addr_of(&mut section),
        section::QUERY | section::MAP_READ,
        0,
        0,
        PAGE_READONLY,
        attributes,
        file,
    );
    if s != 0 {
        return Err(imports::RtlNtStatusToDosError(s));
    }
    let (mut base, mut size) = (0u64, 0u64);
    let s = imports::NtMapViewOfSection(
        section,
        CURRENT_PROCESS,
        addr_of(&mut base),
        0,
        0,
        0,
        addr_of(&mut size),
        section::VIEW_UNMAP,
        0,
        PAGE_READONLY,
    );
    base::close(section);
    // An image not at its base, or of another machine, is a success (D445).
    if (s as i32) < 0 { Err(imports::RtlNtStatusToDosError(s)) } else { Ok((base, size)) }
}

fn unmap(h: u64) -> u32 {
    imports::NtUnmapViewOfSection(CURRENT_PROCESS, h & !TAGS)
}

/// `FreeLibrary` of the tagged handle `h`: the NTSTATUS. A handle that maps
/// nothing is no image (seen: `ERROR_BAD_EXE_FORMAT`).
pub(crate) fn free(h: u64) -> u32 {
    let file = EXCLUSIVE.with(|slots| {
        let slot = slots.iter_mut().find(|s| s.0 == h & !TAGS)?;
        Some(core::mem::take(slot).1)
    });
    let s = unmap(h);
    if let Some(file) = file {
        base::close(file);
    }
    if s == 0 { s } else { NtStatus::INVALID_IMAGE_FORMAT.to_raw() }
}
