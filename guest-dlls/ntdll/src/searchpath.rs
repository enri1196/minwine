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
use nt_types::abi::{BuffPtr, KuserSharedData, RtlUserProcessParameters, UnicodeString};
use nt_types::{NtStatus, Ptr, narrow, wide};

use crate::dlldir::{self, search};
use crate::env::RtlQueryEnvironmentVariable_U;
use crate::heap::HeapBlock;
use crate::path::{self, RtlDoesFileExists_U, RtlGetFullPathName_U, Scratch, scratch};
use crate::ptr::{self, GuestPtr, GuestSlice, addr_of, write_ptr};
use crate::strings::units;

const BACKSLASH: u16 = b'\\' as u16;
const SEMICOLON: u16 = b';' as u16;

/// A search path being put together, and what is between its directories: `;`
/// in a path, 0 in a list, which a directory with a `;` in its name stays
/// whole in.
struct Dirs(Scratch, u16);

impl Dirs {
    fn new(separator: u16) -> Result<Dirs, NtStatus> {
        let mut text = scratch(260).ok_or(NtStatus::NO_MEMORY)?;
        text.clear();
        Ok(Dirs(text, separator))
    }

    fn append(&mut self, units: impl Iterator<Item = u16> + Clone) -> Result<(), NtStatus> {
        // The units, and the next directory's `;`.
        self.0.try_reserve(units.clone().count() + 2).map_err(|_| NtStatus::NO_MEMORY)?;
        self.0.extend(units);
        Ok(())
    }

    /// The next directory; an empty one is none.
    fn dir(&mut self, units: impl Iterator<Item = u16> + Clone) -> Result<(), NtStatus> {
        if units.clone().next().is_none() {
            return Ok(());
        }
        if !self.0.is_empty() {
            self.0.push(self.1);
        }
        self.append(units)
    }

    fn current(&mut self) -> Result<(), NtStatus> {
        self.dir([u16::from(b'.')].into_iter())
    }

    /// The directory of the process's executable.
    fn application(&mut self) -> Result<(), NtStatus> {
        let image = field!(ptr::process_parameters(), RtlUserProcessParameters.image_path_name).read();
        self.directory_of(image.buffer.addr(), usize::from(image.length) / 2)
    }

    /// The directory of the file named by the `n` units at `path`.
    fn directory_of(&mut self, path: u64, n: usize) -> Result<(), NtStatus> {
        let cut = units(path, n).enumerate().filter(|&(_, u)| u == BACKSLASH).last().map_or(0, |(i, _)| i);
        self.dir(units(path, cut))
    }

    fn system32(&mut self) -> Result<(), NtStatus> {
        self.under_windows(r"\system32")
    }

    fn under_windows(&mut self, tail: &str) -> Result<(), NtStatus> {
        let root = wide(RtlGetNtSystemRoot());
        self.dir(units(root, ptr::wcslen(root)))?;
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
        let name = b"PATH".map(u16::from);
        let mut name = UnicodeString::counted(BuffPtr::of(&name), name.len());
        let mut room = scratch(1024).ok_or(NtStatus::NO_MEMORY)?;
        loop {
            let mut value = UnicodeString {
                length: 0,
                maximum_length: 2 * room.len() as u16,
                buffer: BuffPtr::new(room.as_mut_ptr() as u64),
            };
            let s = RtlQueryEnvironmentVariable_U(0, narrow(addr_of(&mut name)), narrow(addr_of(&mut value)));
            let n = usize::from(value.length) / 2;
            match NtStatus(s) {
                NtStatus::SUCCESS if self.1 == SEMICOLON => return self.dir(room[..n].iter().copied()),
                NtStatus::SUCCESS => {
                    return room[..n].split(|&u| u == SEMICOLON).try_for_each(|d| self.dir(d.iter().copied()));
                }
                NtStatus::BUFFER_TOO_SMALL if n > room.len() => {
                    room = scratch(n).ok_or(NtStatus::NO_MEMORY)?;
                }
                // No variable, or one no string can hold.
                _ => return Ok(()),
            }
        }
    }

    /// Hand the path to the program, for `RtlReleasePath`; two NULs end it, as
    /// they do a list.
    fn into_raw(self) -> Result<u64, NtStatus> {
        let n = self.0.len();
        let block = HeapBlock::new_zeroed(2 * (n as u64 + 2)).ok_or(NtStatus::NO_MEMORY)?;
        let to = GuestPtr::<u16>::new(block.addr());
        GuestSlice::new(to, n).copy_from(&self.0);
        Ok(block.into_raw())
    }
}

/// `PWSTR RtlGetNtSystemRoot(VOID)`: the Windows directory, in
/// `KUSER_SHARED_DATA`.
#[unsafe(no_mangle)]
pub extern "system" fn RtlGetNtSystemRoot() -> Ptr {
    let shared = GuestPtr::<KuserSharedData>::new(nt_types::layout::KUSER_SHARED_DATA);
    narrow(field!(shared, KuserSharedData.nt_system_root).addr())
}

/// Store the path `make` puts together at `out`.
fn answer(out: Ptr, make: impl FnOnce(&mut Dirs) -> Result<(), NtStatus>) -> u32 {
    answer_with(SEMICOLON, out, make)
}

/// [`answer`], with `separator` between the directories.
fn answer_with(separator: u16, out: Ptr, make: impl FnOnce(&mut Dirs) -> Result<(), NtStatus>) -> u32 {
    let made = Dirs::new(separator).and_then(|mut dirs| {
        make(&mut dirs)?;
        dirs.into_raw()
    });
    match made {
        Ok(path) => {
            write_ptr(wide(out), path);
            NtStatus::SUCCESS.to_raw()
        }
        Err(s) => s.to_raw(),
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
pub extern "system" fn RtlSetSearchPathMode(flags: u32) -> u32 {
    const PERMANENT_SAFE: u32 = ENABLE_SAFE | PERMANENT;
    if !matches!(flags, ENABLE_SAFE | DISABLE_SAFE | PERMANENT_SAFE) {
        return NtStatus::INVALID_PARAMETER.to_raw();
    }
    let set = MODE.try_update(Ordering::Relaxed, Ordering::Relaxed, |now| {
        (now & PERMANENT == 0 || now == flags).then_some(flags)
    });
    if set.is_ok() { NtStatus::SUCCESS.to_raw() } else { NtStatus::ACCESS_DENIED.to_raw() }
}

/// `NTSTATUS RtlGetSearchPath(PCWSTR *Path)`: `SearchPath`'s, the current
/// directory after the Windows directory in the safe mode.
#[unsafe(no_mangle)]
pub extern "system" fn RtlGetSearchPath(out: Ptr) -> u32 {
    let safe = MODE.load(Ordering::Relaxed) & ENABLE_SAFE != 0;
    answer(out, |dirs| {
        dirs.application()?;
        if !safe {
            dirs.current()?;
        }
        dirs.windows()?;
        if safe {
            dirs.current()?;
        }
        dirs.path_variable()
    })
}

/// `NTSTATUS RtlGetExePath(PCWSTR DosPathName, PCWSTR *Path)`: the path for
/// an executable, without the current directory when
/// `NeedCurrentDirectoryForExePath` says so (Learn): the name has no `\` and
/// `NoDefaultCurrentDirectoryInExePath` is set.
#[unsafe(no_mangle)]
pub extern "system" fn RtlGetExePath(name: Ptr, out: Ptr) -> u32 {
    let name = wide(name);
    let current =
        units(name, ptr::wcslen(name)).any(|u| u == BACKSLASH) || !is_set("NoDefaultCurrentDirectoryInExePath");
    answer(out, |dirs| {
        dirs.application()?;
        if current {
            dirs.current()?;
        }
        dirs.windows()?;
        dirs.path_variable()
    })
}

/// Is the environment variable `name` there?
fn is_set(name: &str) -> bool {
    let mut text = [0u16; 64];
    for (t, b) in text.iter_mut().zip(name.bytes()) {
        *t = b.into();
    }
    let mut name = UnicodeString::counted(BuffPtr::of(&text), name.len());
    let mut value = UnicodeString::default();
    let s = RtlQueryEnvironmentVariable_U(0, narrow(addr_of(&mut name)), narrow(addr_of(&mut value)));
    s != NtStatus::VARIABLE_NOT_FOUND.to_raw()
}

/// `VOID RtlReleasePath(PCWSTR Path)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlReleasePath(path: Ptr) {
    if path != 0 {
        drop(HeapBlock::from_raw(wide(path)));
    }
}

/// `NTSTATUS LdrGetDllPath(PCWSTR DllName, ULONG Flags, PWSTR *DllPath, PWSTR
/// *SearchPaths)`: the directories a load with `Flags`
/// (`LOAD_LIBRARY_SEARCH_*`, `LOAD_WITH_ALTERED_SEARCH_PATH`) looks in. The
/// altered path begins with the directory of a name that has a `\`; of
/// another, with the program's (native run 51923981536, D1400). Other flags
/// alone name no directory: the run's path for them is not one, and ours is
/// empty.
#[unsafe(no_mangle)]
pub extern "system" fn LdrGetDllPath(name: Ptr, flags: u32, out: Ptr, rest: Ptr) -> u32 {
    let s = if flags != 0 && flags & (search::ANY | search::ALTERED) == 0 {
        answer_with(SEMICOLON, out, |_| Ok(()))
    } else {
        dll_path(SEMICOLON, wide(name), flags, out)
    };
    if rest != 0 && s != NtStatus::INVALID_PARAMETER.to_raw() {
        write_ptr(wide(rest), 0);
    }
    s
}

/// `NTSTATUS minwine_dll_directories(PCWSTR DllName, ULONG Flags, PWSTR
/// *Directories)`, minwine's private export: `LdrGetDllPath`'s directories as a
/// list of strings, an empty one its end, for kernelbase, which looks in them
/// one by one. `RtlReleasePath` frees it.
#[unsafe(no_mangle)]
pub extern "system" fn minwine_dll_directories(name: Ptr, flags: u32, out: Ptr) -> u32 {
    dll_path(0, wide(name), flags, out)
}

fn dll_path(separator: u16, name: u64, flags: u32, out: Ptr) -> u32 {
    let own = |dirs: &mut Dirs| dirs.directory_of(name, ptr::wcslen(name));
    let flags = dlldir::effective(flags);
    // The directory of a name that is not a full path is not known.
    let needs_path = flags & search::DLL_LOAD_DIR != 0;
    if needs_path && (name == 0 || !matches!(path::RtlDetermineDosPathNameType_U(narrow(name)), 1 | 2 | 6)) {
        return NtStatus::INVALID_PARAMETER.to_raw();
    }
    let altered = flags & search::ALTERED != 0 && name != 0 && units(name, ptr::wcslen(name)).any(|u| u == BACKSLASH);
    answer_with(separator, out, |dirs| {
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

/// The name of `name` and `extension` in the directory `dir`,
/// NUL-terminated, if such a file is there.
pub(crate) fn exists(dir: &[u16], name: &[u16], extension: &[u16]) -> Result<Option<Scratch>, NtStatus> {
    let separator: &[u16] = if dir.last().is_none_or(|&u| separates(u)) { &[] } else { &[BACKSLASH] };
    let parts = [dir, separator, name, extension];
    let mut full = scratch(parts.iter().map(|p| p.len()).sum::<usize>() + 1).ok_or(NtStatus::NO_MEMORY)?;
    for (o, &u) in full.iter_mut().zip(parts.into_iter().flatten()) {
        *o = u;
    }
    Ok((RtlDoesFileExists_U(narrow(full.as_ptr() as u64)) != 0).then_some(full))
}

/// Has the last element of `name` an extension?
pub(crate) fn has_extension(name: &[u16]) -> bool {
    let last = name.iter().rposition(|&u| separates(u)).map_or(0, |i| i + 1);
    name[last..].contains(&u16::from(b'.'))
}

/// The first file `name`, a relative one, with `extension` when it has none,
/// along the `;`-separated directories of `path`: its name, NUL-terminated.
pub(crate) fn find(path: &[u16], name: &[u16], extension: &[u16]) -> Result<Option<Scratch>, NtStatus> {
    let extension = if has_extension(name) { &[] } else { extension };
    for dir in path.split(|&u| u == SEMICOLON).filter(|d| !d.is_empty()) {
        if let Some(full) = exists(dir, name, extension)? {
            return Ok(Some(full));
        }
    }
    Ok(None)
}

/// The NUL-terminated text at `at`, copied; an empty one for NULL.
fn text(at: u64) -> Option<Scratch> {
    path::copy_in(at, if at == 0 { 0 } else { ptr::wcslen(at) })
}

/// `ULONG RtlDosSearchPath_U(PCWSTR Path, PCWSTR FileName, PCWSTR Extension,
/// ULONG BufferLength, PWSTR Buffer, PWSTR *FilePart)`: lengths in bytes; the
/// bytes the full path needs with its terminator when they do not fit, 0 when
/// no directory has the file. A name that is no relative one is taken as it
/// is, without the extension (inferred, from what Wine expects).
#[unsafe(no_mangle)]
pub extern "system" fn RtlDosSearchPath_U(
    path: Ptr,
    name: Ptr,
    extension: Ptr,
    size: u32,
    buffer: Ptr,
    file_part: Ptr,
) -> u32 {
    let (Some(path), Some(name), Some(extension)) = (text(wide(path)), text(wide(name)), text(wide(extension))) else {
        return 0;
    };
    let relative = rtl::path::path_type(&name) == rtl::path::PathType::Relative;
    match if relative { find(&path, &name, &extension) } else { exists(&[], &name, &[]) } {
        Ok(Some(full)) if !name.is_empty() => {
            RtlGetFullPathName_U(narrow(full.as_ptr() as u64), size, buffer, file_part)
        }
        _ => 0,
    }
}
