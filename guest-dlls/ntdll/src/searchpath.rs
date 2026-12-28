//! Search paths as text (D1277): the ones ntdll makes for `SearchPath`,
//! `CreateProcess` and the loader, and a search along one.
//!
//! The orders are Learn's (SearchPathW, CreateProcessW, "Dynamic-link library
//! search order"). That the current directory is `.`, that a path without
//! search flags has the DLL directory in the current directory's place, and
//! that the second path of `LdrGetDllPath` is NULL are Wine's answers; so is
//! that a relative name with a directory is looked for along the path.

use core::sync::atomic::{AtomicU32, Ordering};

use guest_common::field;
use nt_types::NtStatus;
use nt_types::abi::{KuserSharedData, RtlUserProcessParameters};
use rtl::path::{PathType, path_type};

use crate::dlldir::{self, search};
use crate::env;
use crate::heap::{self, HeapBlock};
use crate::path::{self, FullPath};
use crate::ptr::{self, GuestPtr, GuestSlice, wide_str};
use crate::text::{self, Text, collected, copied, copied_all, counted, terminated};

const BACKSLASH: u16 = b'\\' as u16;
const SEMICOLON: u16 = b';' as u16;

/// A search path being put together.
struct Dirs {
    text: Text,
    /// What is between the directories: `;` in a path, 0 in a list, which a
    /// directory with a `;` in its name stays whole in.
    separator: u16,
}

impl Dirs {
    fn new(separator: u16) -> Result<Dirs, NtStatus> {
        Ok(Dirs { text: text::with_room(260)?, separator })
    }

    fn append(&mut self, units: impl Iterator<Item = u16> + Clone) -> Result<(), NtStatus> {
        // The units, and the next directory's `;`.
        self.text.try_reserve(units.clone().count() + 2).map_err(|_| NtStatus::NO_MEMORY)?;
        self.text.extend(units);
        Ok(())
    }

    /// The next directory; an empty one is none.
    fn dir(&mut self, units: impl Iterator<Item = u16> + Clone) -> Result<(), NtStatus> {
        if units.clone().next().is_none() {
            return Ok(());
        }
        if !self.text.is_empty() {
            self.text.push(self.separator);
        }
        self.append(units)
    }

    fn current(&mut self) -> Result<(), NtStatus> {
        self.dir([u16::from(b'.')].into_iter())
    }

    /// The directory of the process's executable.
    fn application(&mut self) -> Result<(), NtStatus> {
        let image = field!(ptr::process_parameters(), RtlUserProcessParameters.image_path_name).read();
        self.directory_of(counted(image).iter())
    }

    /// The directory of the file `path`.
    fn directory_of(&mut self, path: impl Iterator<Item = u16> + Clone) -> Result<(), NtStatus> {
        let cut = path.clone().enumerate().filter(|&(_, u)| u == BACKSLASH).last().map_or(0, |(i, _)| i);
        self.dir(path.take(cut))
    }

    fn system32(&mut self) -> Result<(), NtStatus> {
        self.under_windows(r"\system32")
    }

    fn under_windows(&mut self, tail: &str) -> Result<(), NtStatus> {
        self.dir(system_root().iter())?;
        self.append(tail.bytes().map(u16::from))
    }

    /// System32, the 16-bit system directory, the Windows directory.
    fn windows(&mut self) -> Result<(), NtStatus> {
        self.system32()?;
        self.under_windows(r"\system")?;
        self.under_windows("")
    }

    /// The directories of the `PATH` variable: in a path as they are in it.
    fn path_variable(&mut self) -> Result<(), NtStatus> {
        let Some(value) = env::query(&b"PATH".map(u16::from))? else { return Ok(()) };
        if self.separator == SEMICOLON {
            return self.dir(value.iter().copied());
        }
        value.split(|&u| u == SEMICOLON).try_for_each(|d| self.dir(d.iter().copied()))
    }

    /// The block that the program gets, for `RtlReleasePath`; two NULs end it, as
    /// they do a list.
    fn into_block(self) -> Result<HeapBlock, NtStatus> {
        let n = self.text.len();
        let block = HeapBlock::new_zeroed(2 * (n as u64 + 2)).ok_or(NtStatus::NO_MEMORY)?;
        GuestSlice::new(block.start(), n).copy_from(&self.text);
        Ok(block)
    }
}

/// `PWSTR RtlGetNtSystemRoot(VOID)`: the Windows directory, in
/// `KUSER_SHARED_DATA`.
#[unsafe(no_mangle)]
pub extern "system" fn RtlGetNtSystemRoot() -> GuestPtr<u16> {
    field!(ptr::kuser_shared_data(), KuserSharedData.nt_system_root).cast()
}

/// The Windows directory.
pub(crate) fn system_root() -> GuestSlice<u16> {
    wide_str(RtlGetNtSystemRoot())
}

/// The path that `make` puts together, with `separator` between its directories.
fn made(separator: u16, make: impl FnOnce(&mut Dirs) -> Result<(), NtStatus>) -> Result<HeapBlock, NtStatus> {
    let mut dirs = Dirs::new(separator)?;
    make(&mut dirs)?;
    dirs.into_block()
}

/// Give the program the path `made` at `out`.
fn answer(out: GuestPtr<GuestPtr<u16>>, made: Result<HeapBlock, NtStatus>) -> NtStatus {
    match made {
        Ok(path) => {
            heap::give(out, path);
            NtStatus::SUCCESS
        }
        Err(s) => s,
    }
}

/// `BASE_SEARCH_PATH_*` (`winbase.h`).
const ENABLE_SAFE: u32 = 0x1;
const DISABLE_SAFE: u32 = 0x1_0000;
const PERMANENT: u32 = 0x8000;

/// The process's `RtlSetSearchPathMode` flags; 0 until it is called: not
/// safe, as `SafeProcessSearchMode` is by default (Learn).
static MODE: AtomicU32 = AtomicU32::new(0);

/// `NTSTATUS RtlSetSearchPathMode(ULONG Flags)`: `SetSearchPathMode`'s rules
/// (Learn): the safe or the unsafe mode, the safe one permanent if asked; once
/// it is, a call for another mode is `STATUS_ACCESS_DENIED`. The same one
/// may be set again (native run 51620172278, D1158).
#[unsafe(no_mangle)]
pub extern "system" fn RtlSetSearchPathMode(flags: u32) -> NtStatus {
    const PERMANENT_SAFE: u32 = ENABLE_SAFE | PERMANENT;
    if !matches!(flags, ENABLE_SAFE | DISABLE_SAFE | PERMANENT_SAFE) {
        return NtStatus::INVALID_PARAMETER;
    }
    let set = MODE.try_update(Ordering::Relaxed, Ordering::Relaxed, |now| {
        (now & PERMANENT == 0 || now == flags).then_some(flags)
    });
    if set.is_ok() { NtStatus::SUCCESS } else { NtStatus::ACCESS_DENIED }
}

/// `NTSTATUS RtlGetSearchPath(PCWSTR *Path)`: `SearchPath`'s, the current
/// directory after the Windows directory in the safe mode.
#[unsafe(no_mangle)]
pub extern "system" fn RtlGetSearchPath(out: GuestPtr<GuestPtr<u16>>) -> NtStatus {
    let safe = MODE.load(Ordering::Relaxed) & ENABLE_SAFE != 0;
    let path = made(SEMICOLON, |dirs| {
        dirs.application()?;
        if !safe {
            dirs.current()?;
        }
        dirs.windows()?;
        if safe {
            dirs.current()?;
        }
        dirs.path_variable()
    });
    answer(out, path)
}

/// `NTSTATUS RtlGetExePath(PCWSTR DosPathName, PCWSTR *Path)`: the path for
/// an executable, without the current directory when
/// `NeedCurrentDirectoryForExePath` says so (Learn): the name has no `\` and
/// `NoDefaultCurrentDirectoryInExePath` is set.
#[unsafe(no_mangle)]
pub extern "system" fn RtlGetExePath(name: GuestPtr<u16>, out: GuestPtr<GuestPtr<u16>>) -> NtStatus {
    let has_directory = wide_str(name).iter().any(|u| u == BACKSLASH);
    let path = made(SEMICOLON, |dirs| {
        dirs.application()?;
        if has_directory || !is_set("NoDefaultCurrentDirectoryInExePath")? {
            dirs.current()?;
        }
        dirs.windows()?;
        dirs.path_variable()
    });
    answer(out, path)
}

/// Is the environment variable `name` there?
fn is_set(name: &str) -> Result<bool, NtStatus> {
    Ok(env::query(&collected(name.encode_utf16())?)?.is_some())
}

/// `VOID RtlReleasePath(PCWSTR Path)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlReleasePath(path: GuestPtr<u16>) {
    drop(HeapBlock::from_raw(path.addr())); // raw-address: `HeapBlock` has numbers
}

/// `NTSTATUS LdrGetDllPath(PCWSTR DllName, ULONG Flags, PWSTR *DllPath, PWSTR
/// *SearchPaths)`: the directories a load with `Flags`
/// (`LOAD_LIBRARY_SEARCH_*`, `LOAD_WITH_ALTERED_SEARCH_PATH`) looks in. The
/// altered path begins with the directory of a name that has a `\`; of
/// another, with the program's (native run 51923981536, D1400). Other flags
/// alone name no directory: the run's path for them is not one, and ours is
/// empty.
#[unsafe(no_mangle)]
pub extern "system" fn LdrGetDllPath(
    name: GuestPtr<u16>,
    flags: u32,
    out: GuestPtr<GuestPtr<u16>>,
    rest: GuestPtr<GuestPtr<u16>>,
) -> NtStatus {
    let path = if flags != 0 && flags & (search::ANY | search::ALTERED) == 0 {
        made(SEMICOLON, |_| Ok(()))
    } else {
        dll_path(SEMICOLON, name, flags)
    };
    let s = answer(out, path);
    if !rest.is_null() && s != NtStatus::INVALID_PARAMETER {
        rest.write(GuestPtr::null());
    }
    s
}

/// `NTSTATUS minwine_dll_directories(PCWSTR DllName, ULONG Flags, PWSTR
/// *Directories)`, minwine's private export: `LdrGetDllPath`'s directories as a
/// list of strings, an empty one its end, for kernelbase, which looks in them
/// one by one. `RtlReleasePath` frees it.
#[unsafe(no_mangle)]
pub extern "system" fn minwine_dll_directories(
    name: GuestPtr<u16>,
    flags: u32,
    out: GuestPtr<GuestPtr<u16>>,
) -> NtStatus {
    answer(out, dll_path(0, name, flags))
}

fn dll_path(separator: u16, name: GuestPtr<u16>, flags: u32) -> Result<HeapBlock, NtStatus> {
    let name = copied(terminated(name))?;
    let own = |dirs: &mut Dirs| dirs.directory_of(name.iter().copied());
    let flags = dlldir::effective(flags);
    // The directory of a name that is not a full path is not known.
    let needs_path = flags & search::DLL_LOAD_DIR != 0;
    if needs_path
        && !matches!(path_type(&name), PathType::UncAbsolute | PathType::DriveAbsolute | PathType::LocalDevice)
    {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    let altered = flags & search::ALTERED != 0 && name.contains(&BACKSLASH);
    made(separator, |dirs| {
        if flags & search::ANY == 0 {
            if altered { own(dirs) } else { dirs.application() }?;
            let (dll_dir, current) = dlldir::standard_dirs()?;
            if let Some(dir) = dll_dir {
                dirs.dir(dir.iter().copied())?;
            }
            dirs.windows()?;
            if current {
                dirs.current()?;
            }
            return dirs.path_variable();
        }
        if needs_path || altered {
            own(dirs)?;
        }
        if flags & (search::APPLICATION_DIR | search::DEFAULT_DIRS) != 0 {
            dirs.application()?;
        }
        if flags & (search::USER_DIRS | search::DEFAULT_DIRS) != 0 {
            dlldir::user_dirs(|dir| dirs.dir(dir.iter().copied()).map(|()| None::<()>))?;
        }
        if flags & (search::SYSTEM32 | search::DEFAULT_DIRS) != 0 {
            dirs.system32()?;
        }
        Ok(())
    })
}

/// Is `u` a separator of a file name's directories?
pub(crate) fn separates(u: u16) -> bool {
    u == BACKSLASH || u == u16::from(b'/')
}

/// The name of `name` and `extension` in the directory `dir`, if such a file is
/// there.
pub(crate) fn exists(dir: &[u16], name: &[u16], extension: &[u16]) -> Result<Option<Text>, NtStatus> {
    let separator: &[u16] = if dir.last().is_none_or(|&u| separates(u)) { &[] } else { &[BACKSLASH] };
    let full = text::joined([dir, separator, name, extension])?;
    Ok(path::exists(&full).then_some(full))
}

/// Has the last element of `name` an extension?
pub(crate) fn has_extension(name: &[u16]) -> bool {
    let last = name.iter().rposition(|&u| separates(u)).map_or(0, |i| i + 1);
    name[last..].contains(&u16::from(b'.'))
}

/// The first file of `name` and `extension`, a relative one, along the
/// `;`-separated directories of `path`: its name. A `;` ends a directory, so an
/// empty one, which is the current directory, has one after it (native run
/// 52296322397).
pub(crate) fn find(path: &[u16], name: &[u16], extension: &[u16]) -> Result<Option<Text>, NtStatus> {
    let ended = path.strip_suffix(&[SEMICOLON]).unwrap_or(path);
    if path.is_empty() {
        return Ok(None);
    }
    for dir in ended.split(|&u| u == SEMICOLON) {
        if let Some(full) = exists(dir, name, extension)? {
            return Ok(Some(full));
        }
    }
    Ok(None)
}

/// `ULONG RtlDosSearchPath_U(PCWSTR Path, PCWSTR FileName, PCWSTR Extension,
/// ULONG BufferLength, PWSTR Buffer, PWSTR *FilePart)`: lengths in bytes; the
/// bytes the full path needs with its terminator when they do not fit, 0 when
/// no directory has the file; the buffer has an empty text then. A name that is no
/// relative one is taken as it is, without the extension, which one with a `.`
/// anywhere does not get either. An empty path is the current directory, but not
/// for `RtlDosSearchPath_Ustr` (native runs 52290304004 and 52296322397).
#[unsafe(no_mangle)]
pub extern "system" fn RtlDosSearchPath_U(
    path: GuestPtr<u16>,
    name: GuestPtr<u16>,
    extension: GuestPtr<u16>,
    size: u32,
    buffer: GuestPtr<u16>,
    file_part: GuestPtr<GuestPtr<u16>>,
) -> u32 {
    let found = copied_all([path, name, extension].map(terminated)).and_then(|[path, name, extension]| {
        let relative = path_type(&name) == PathType::Relative;
        let extension = if name.contains(&u16::from(b'.')) { &[] } else { &*extension };
        let found = match name.is_empty() {
            true => None,
            false if relative && path.is_empty() => exists(&[], &name, extension)?,
            false if relative => find(&path, &name, extension)?,
            false => exists(&[], &name, &[])?,
        };
        FullPath::new(&found.ok_or(NtStatus::NO_SUCH_FILE)?)
    });
    if size >= 2 && !buffer.is_null() {
        // For the program, if it is told no path.
        buffer.write(0);
    }
    found.map_or(0, |path| path.give(size, buffer, file_part))
}
