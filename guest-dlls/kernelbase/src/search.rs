//! `SearchPath` and the other searches for a file by its name (D1444): what is
//! looked for and the lists of directories are copies of our own, so neither a
//! program nor an environment that changes meanwhile leads elsewhere.

use guest_common::field;
use nt_types::abi::{RtlUserProcessParameters, UnicodeString};
use nt_types::file::attribute;
use rtl::path::{SEARCH_PATH_ORDER, STANDARD_SEARCH_ORDER, SearchDir, is_bare_name};

use crate::answer::*;
use crate::base;
use crate::env;
use crate::fileops::{self, answer_path, full_path, information};
use crate::nt::imports as ntdll;
use crate::ptr::{self, GuestPtr, GuestSlice};
use crate::text::*;
use crate::touch;

const BACKSLASH: u16 = b'\\' as u16;
const SLASH: u16 = b'/' as u16;

/// What is looked for.
pub(crate) struct Search<'a> {
    name: &'a [u16],
    /// For a name without one.
    extension: &'a [u16],
}

impl<'a> Search<'a> {
    pub fn new(name: &'a [u16], extension: &'a [u16]) -> Search<'a> {
        let last = name.rsplit(|&c| c == BACKSLASH || c == SLASH).next().unwrap_or(name);
        let has_one = last.contains(&u16::from(b'.'));
        Search { name, extension: if has_one { &[] } else { extension } }
    }

    /// The path of the file in `directory`, if it is there; the name as it is for an
    /// empty one.
    pub fn in_directory(&self, directory: &[u16]) -> R<Option<Text>> {
        let found = self.anything_in(directory)?;
        Ok(found.filter(|(_, attributes)| attributes & attribute::DIRECTORY == 0).map(|(path, _)| path))
    }

    /// The path of the file or directory in `directory` and its attributes, if it is there.
    fn anything_in(&self, directory: &[u16]) -> R<Option<(Text, u32)>> {
        let mut path = with_room(directory.len() + self.name.len() + self.extension.len() + 2)?;
        path.extend_from_slice(directory);
        if directory.last().is_some_and(|&c| c != BACKSLASH) {
            path.push(BACKSLASH);
        }
        path.extend_from_slice(self.name);
        path.extend_from_slice(self.extension);
        let path = Text::ended(path);
        let there = u16::path(path.ptr()).and_then(|mut nt| information(&mut nt));
        Ok(there.ok().map(|info| (path, info.attributes)))
    }

    /// The first directory of `list`, separated by `;`, that has it.
    pub fn in_list(&self, list: &[u16]) -> R<Option<Text>> {
        for directory in list.split(|&c| c == u16::from(b';')).filter(|directory| !directory.is_empty()) {
            if let Some(found) = self.in_directory(directory)? {
                return Ok(Some(found));
            }
        }
        Ok(None)
    }

    /// The first directory of `order` that has it.
    fn in_order(&self, order: &[SearchDir]) -> R<Option<Text>> {
        for directory in order {
            let directory = match directory {
                SearchDir::Application => application()?,
                SearchDir::Current => fileops::current()?,
                SearchDir::System => fileops::under_root(fileops::SYSTEM32)?,
                SearchDir::Windows => fileops::under_root("")?,
                SearchDir::Path => match self.in_list(&env::variable("PATH").unwrap_or(with_room(0)?))? {
                    None => continue,
                    found => return Ok(found),
                },
            };
            if !directory.is_empty()
                && let Some(found) = self.in_directory(&directory)?
            {
                return Ok(Some(found));
            }
        }
        Ok(None)
    }
}

/// The directory of the process's executable.
fn application() -> R<Units> {
    let image = field!(base::params(), RtlUserProcessParameters.image_path_name);
    let mut path = copy_in(ptr::wide_str(field!(image, UnicodeString.buffer).read().into()), 0)?;
    path.truncate(path.iter().rposition(|&c| c == BACKSLASH).unwrap_or(0));
    Ok(path)
}

/// The list of directories that ntdll searches (`RtlGetSearchPath`, D1277).
fn search_path() -> R<Text> {
    /// Given back when it is dropped.
    struct List(GuestPtr<u16>);
    impl Drop for List {
        fn drop(&mut self) {
            ntdll::RtlReleasePath(self.0);
        }
    }
    let mut list = GuestPtr::null();
    check(ntdll::RtlGetSearchPath(GuestPtr::of(&mut list)))?;
    let list = List(list);
    Text::new(list.0)
}

/// The full path of `name` in the directories of `order`, or as it is when it has a
/// path; `ERROR_FILE_NOT_FOUND` when it is not there.
fn find(name: &[u16], extension: &[u16], order: &[SearchDir]) -> R<Text> {
    if name.is_empty() {
        return Err(Win32::INVALID_PARAMETER);
    }
    let search = Search::new(name, extension);
    let bare = is_bare_name(name.iter().copied());
    let found = if bare { search.in_order(order)? } else { search.in_directory(&[])? };
    full_path(found.ok_or(Win32::FILE_NOT_FOUND)?.ptr()).map(|(path, _)| Text::ended(path))
}

/// The program `CreateProcess` runs for `name`: the order is its own (Learn),
/// whatever [`SetSearchPathMode`] says.
pub(crate) fn program(name: &[u16]) -> R<Text> {
    let exe = b".exe".map(u16::from);
    find(name, &exe, &SEARCH_PATH_ORDER)
}

/// The file that the bare name `name` names, found in the standard search order
/// (D902: the application directory, System32, the Windows directory, the current
/// directory, then `PATH`).
pub(crate) fn standard(name: &[u16]) -> R<Text> {
    find(name, &[], &STANDARD_SEARCH_ORDER)
}

/// `SearchPath`: with no path, ntdll's list.
pub(crate) fn search_for<T: Char>(path: GuestPtr<T>, name: GuestPtr<T>, extension: GuestPtr<T>) -> R<Text> {
    touch!(path, name, extension);
    let (path, name) = (Text::optional(path)?, Text::optional(name)?);
    let extension = Text::optional(extension)?;
    let name = name.as_ref().map(Text::units).filter(|name| !name.is_empty()).ok_or(Win32::INVALID_PARAMETER)?;
    let search = Search::new(name, extension.as_ref().map_or(&[], Text::units));
    let found = if is_bare_name(name.iter().copied()) {
        let path = path.map_or_else(search_path, Ok)?;
        search.in_list(path.units())?
    } else {
        search.in_directory(&[])?
    };
    found.ok_or(Win32::FILE_NOT_FOUND)
}

/// The file or directory of a bare name in ntdll's list, for `PathSearchAndQualify`, which
/// finds `system32` in Windows' directory (run B38).
pub(crate) fn anything(name: &[u16]) -> R<Text> {
    let (search, list) = (Search::new(name, &[]), search_path()?);
    for directory in list.units().split(|&c| c == u16::from(b';')).filter(|directory| !directory.is_empty()) {
        if let Some((found, _)) = search.anything_in(directory)? {
            return Ok(found);
        }
    }
    Err(Win32::FILE_NOT_FOUND)
}

/// `DWORD SearchPathW(LPCWSTR lpPath, LPCWSTR lpFileName, LPCWSTR lpExtension,
/// DWORD nBufferLength, LPWSTR lpBuffer, LPWSTR *lpFilePart)`
#[unsafe(no_mangle)]
pub extern "system" fn SearchPathW(
    path: GuestPtr<u16>,
    name: GuestPtr<u16>,
    extension: GuestPtr<u16>,
    size: u32,
    buffer: GuestPtr<u16>,
    file_part: GuestPtr<GuestPtr<u16>>,
) -> u32 {
    touch_room(GuestSlice::new(buffer, size as usize));
    touch_out(file_part);
    let found = search_for(path, name, extension);
    or_zero(found.map(|found| fileops::GetFullPathNameW(found.ptr(), size, buffer, file_part)))
}

/// `DWORD SearchPathA(...)`
#[unsafe(no_mangle)]
pub extern "system" fn SearchPathA(
    path: GuestPtr<u8>,
    name: GuestPtr<u8>,
    extension: GuestPtr<u8>,
    size: u32,
    buffer: GuestPtr<u8>,
    file_part: GuestPtr<GuestPtr<u8>>,
) -> u32 {
    let room = GuestSlice::new(buffer, size as usize);
    touch_room(room);
    touch_out(file_part);
    let found = search_for(path, name, extension);
    or_zero(found.and_then(|found| answer_path(full_path(found.ptr())?, room, file_part)))
}

/// `BOOL SetSearchPathMode(DWORD Flags)`: ntdll keeps the mode (D1277).
#[unsafe(no_mangle)]
pub extern "system" fn SetSearchPathMode(flags: u32) -> u32 {
    boolean(check(ntdll::RtlSetSearchPathMode(flags)))
}
