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

use guest_common::ptr::{GuestPtr, addr_of, last_error, read_u16};
use guest_common::sync::SpinLock;
use nt_types::NtStatus;
use nt_types::file::{access, options as opt, share};
use nt_types::memory::PAGE_READONLY;
use nt_types::section::{self, sec};
use rtl::path::{STANDARD_SEARCH_ORDER, SearchDir};

use crate::base::{self, CURRENT_PROCESS, NtPath, err};
use crate::fileops::{TryDir, search_order, search_with};
use crate::imports::{self, HeapBlock};
use crate::module::{USER_DIR_SLOTS, dll_directory, user_dir};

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

/// The units of a path buffer.
const PATH_UNITS: u32 = 32800;

/// Load `name` as `kind` says, looking for a name without a full path as
/// `search` (`LOAD_LIBRARY_SEARCH_*`, 0: the standard order) says: the
/// tagged handle, or the Win32 error.
pub(crate) fn load(name: u64, kind: Kind, search: u32) -> Result<u64, u32> {
    if read_u16(name) == 0 {
        return Err(err::INVALID_PARAMETER);
    }
    let mut us = base::unicode_string(name);
    let mut module = 0u64;
    if imports::LdrGetDllHandle(0, 0, addr_of(&mut us), addr_of(&mut module)) == 0
        && imports::LdrAddRefDll(0, module) == 0
    {
        return Ok(module);
    }
    // The search leaves the error of each directory without the file.
    let before = last_error();
    let path = HeapBlock::new(2 * u64::from(PATH_UNITS)).ok_or(err::NOT_ENOUGH_MEMORY)?;
    let mut dll = [b'.' as u16, b'd' as u16, b'l' as u16, b'l' as u16, 0];
    let relative = is_relative(name);
    let n = search_with(name, addr_of(&mut dll), PATH_UNITS, path.addr(), 0, |try_dir| {
        if relative { search_dirs(search, try_dir) } else { try_dir(name, 0) }
    });
    if n == 0 || n >= PATH_UNITS {
        return Err(err::FILE_NOT_FOUND);
    }
    base::set_error(before);
    let file = open(path.addr(), kind.exclusive)?;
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

/// Try the directories a load with `search` looks in, in the loader's order
/// (D902, D908, D912). `SetDllDirectory("")` is not told from no DLL
/// directory here, so the current directory stays.
fn search_dirs(search: u32, try_dir: TryDir<'_>) -> Option<u32> {
    /// `LOAD_LIBRARY_SEARCH_*`.
    const APPLICATION_DIR: u32 = 0x200;
    const USER_DIRS: u32 = 0x400;
    const SYSTEM32: u32 = 0x800;
    const DEFAULT_DIRS: u32 = 0x1000;

    let Some(dir) = HeapBlock::new(2 * u64::from(PATH_UNITS)) else {
        return Some(base::fail(err::NOT_ENOUGH_MEMORY));
    };
    let dll_dir = || match dll_directory(0x7FFF, dir.addr()) {
        Ok(n) if n > 0 => Some(n as usize),
        _ => None,
    };
    if search == 0 {
        if let Some(r) = search_order(&[SearchDir::Application], try_dir) {
            return Some(r);
        }
        let Some(n) = dll_dir() else { return search_order(&STANDARD_SEARCH_ORDER[1..], try_dir) };
        return try_dir(dir.addr(), n)
            .or_else(|| search_order(&[SearchDir::System, SearchDir::Windows, SearchDir::Path], try_dir));
    }
    if search & (APPLICATION_DIR | DEFAULT_DIRS) != 0
        && let Some(r) = search_order(&[SearchDir::Application], try_dir)
    {
        return Some(r);
    }
    if search & (USER_DIRS | DEFAULT_DIRS) != 0 {
        for slot in 0..USER_DIR_SLOTS {
            if let Some(n) = user_dir(slot, dir.addr())
                && let Some(r) = try_dir(dir.addr(), n)
            {
                return Some(r);
            }
        }
        if let Some(n) = dll_dir()
            && let Some(r) = try_dir(dir.addr(), n)
        {
            return Some(r);
        }
    }
    if search & (SYSTEM32 | DEFAULT_DIRS) != 0 { search_order(&[SearchDir::System], try_dir) } else { None }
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
