//! shlwapi's newer path helpers (`api-ms-win-downlevel-shlwapi-l1-1-0`, M11,
//! D1324, D1450): kernelbase's copy, which shlwapi.dll forwards to. The rules are
//! `shell::paths`'; a NULL path is no path (inferred).

use shell::text::BACKSLASH;
use shell::{hr, matchspec, paths};

use crate::answer::*;
use crate::env::variable;
use crate::fileops::full_path;
use crate::ptr::{GuestPtr, GuestSlice, keeping};
use crate::search::search_for;
use crate::shl_str::fold;
use crate::shl_text::{FALSE, InPlace, Unit, characters, copies_of, give_whole, measured, place, widths};
use crate::text::{Text, Units, with_room};

/// `TRUE` if `rule` says so of the text at `path`, which NULL is not.
fn is<T: Unit>(path: GuestPtr<T>, rule: impl FnOnce(&InPlace<T>) -> bool) -> u32 {
    (!path.is_null() && rule(&InPlace(path))).into()
}

/// [`is`] of two texts.
fn are<T: Unit>(a: GuestPtr<T>, b: GuestPtr<T>, rule: impl FnOnce(&InPlace<T>, &InPlace<T>) -> bool) -> u32 {
    (!a.is_null() && !b.is_null() && rule(&InPlace(a), &InPlace(b))).into()
}

/// The variables of Learn's table that name a folder, longest match first,
/// then in this order (inferred).
const FOLDERS: [&str; 6] = ["ALLUSERSPROFILE", "APPDATA", "ProgramFiles", "SystemRoot", "SystemDrive", "USERPROFILE"];

/// `path` with its first folders as an environment string; `None` when no
/// variable's value begins it.
fn unexpand(path: &[u16]) -> Option<Units> {
    let up = fold::<u16>();
    let mut best: Option<(usize, usize, &str)> = None;
    for name in FOLDERS {
        let Some(value) = variable(name) else { continue };
        if let Some(n) = paths::env_prefix(path, &value[..], up)
            && best.is_none_or(|(_, b, _)| n > b)
        {
            best = Some((0, n, name));
        }
    }
    // The system's name is a server's: `\\name\share` (inferred).
    if let (None, [BACKSLASH, BACKSLASH, server @ ..]) = (best, path) {
        let name = variable("COMPUTERNAME")?;
        best = paths::env_prefix(server, &name[..], up).map(|n| (2, n + 2, "COMPUTERNAME"));
    }
    let (start, end, name) = best?;
    let mut text = with_room(path.len() - end + start + name.len() + 2).ok()?;
    text.extend_from_slice(&path[..start]);
    text.extend(b"%".iter().chain(name.as_bytes()).chain(b"%").map(|&b| u16::from(b)));
    text.extend_from_slice(&path[end..]);
    Some(text)
}

/// Where the text at `path` leads: a name alone is searched for as `SearchPath` does, and
/// anything not found that way gets its full path (inferred; Learn only says that the
/// buffer receives "the path to be referenced").
fn qualified<T: Unit>(path: GuestPtr<T>) -> R<Units> {
    let path = Text::new(path)?;
    let name = path.units();
    if !name.is_empty() && paths::is_file_spec(name) {
        let found = search_for(GuestPtr::null(), path.ptr(), GuestPtr::null());
        if let Some(found) = or(found.and_then(|found| full_path(found.ptr())).map(Some), None) {
            return Ok(found.0);
        }
    }
    full_path(path.ptr()).map(|(path, _)| path)
}

/// Is the flag one of `PathMatchSpecEx`'s?
fn is_match_flag(flags: u32) -> bool {
    flags & !(matchspec::PMSF_MULTIPLE | matchspec::PMSF_DONT_STRIP_SPACES) == 0
}

fn matched(yes: bool) -> HResult {
    HResult(if yes { hr::S_OK } else { hr::S_FALSE })
}

widths! {
    /// `int PathCommonPrefix(PCTSTR pszFile1, PCTSTR pszFile2, PTSTR
    /// achPath)`: "set to NULL" without one (Learn) is an empty string.
    fn PathCommonPrefixA/PathCommonPrefixW(a: GuestPtr<T>, b: GuestPtr<T>, to: GuestPtr<T>) -> i32 {
        let one = a.is_null() || b.is_null();
        let mut n = if one { 0 } else { paths::common_prefix(&InPlace(a), &InPlace(b), fold::<T>()) };
        if !to.is_null() {
            n = n.min(paths::MAX_PATH - 1);
            (0..n).for_each(|i| to.add(i).write(a.add(i).read()));
            to.add(n).write(T::default());
        }
        n as i32
    }
    /// `BOOL PathIsPrefix(PCTSTR pszPrefix, PCTSTR pszPath)`
    fn PathIsPrefixA/PathIsPrefixW(prefix: GuestPtr<T>, path: GuestPtr<T>) -> u32 {
        are(prefix, path, |prefix, path| paths::is_prefix(prefix, path, fold::<T>()))
    }
    /// `BOOL PathIsSameRoot(PCTSTR pszPath1, PCTSTR pszPath2)`
    fn PathIsSameRootA/PathIsSameRootW(a: GuestPtr<T>, b: GuestPtr<T>) -> u32 {
        are(a, b, |a, b| paths::is_same_root(a, b, T::WIDE, fold::<T>()))
    }
    /// `BOOL PathRelativePathTo(PTSTR pszPath, PCTSTR pszFrom, DWORD
    /// dwAttrFrom, PCTSTR pszTo, DWORD dwAttrTo)`: `dwAttrTo` changes nothing.
    /// A result longer than `MAX_PATH` fails (inferred).
    fn PathRelativePathToA/PathRelativePathToW(
        to: GuestPtr<T>,
        from: GuestPtr<T>,
        from_attributes: u32,
        target: GuestPtr<T>,
        _target_attributes: u32,
    ) -> u32 {
        const DIRECTORY: u32 = 0x10;
        if to.is_null() {
            return FALSE;
        }
        if from.is_null() || target.is_null() {
            to.write(T::default());
            return FALSE;
        }
        let Ok((Some(from), Some(target))) = copies_of(from, target) else { return FALSE };
        keeping((from, target), |(from, target)| {
            let is_folder = from_attributes & DIRECTORY != 0;
            let mut n = 0;
            if let Some(units) = paths::relative(&from[..], is_folder, &target[..], fold::<T>()) {
                for c in units {
                    if n + 1 >= paths::MAX_PATH {
                        n = 0;
                        break;
                    }
                    to.add(n).write(T::of(c));
                    n += 1;
                }
            }
            to.add(n).write(T::default());
            u32::from(n > 0)
        })
        .1
    }
    /// `PTSTR PathFindNextComponent(PCTSTR pszPath)`
    fn PathFindNextComponentA/PathFindNextComponentW(path: GuestPtr<T>) -> GuestPtr<T> {
        if path.is_null() { path } else { place(path, paths::next_component(&InPlace(path))) }
    }
    /// `PTSTR PathGetArgs(PCTSTR pszPath)`
    fn PathGetArgsA/PathGetArgsW(path: GuestPtr<T>) -> GuestPtr<T> {
        if path.is_null() { path } else { path.add(paths::args(&InPlace(path))) }
    }
    /// `BOOL PathIsFileSpec(PCTSTR pszPath)`
    fn PathIsFileSpecA/PathIsFileSpecW(path: GuestPtr<T>) -> u32 {
        is(path, paths::is_file_spec)
    }
    /// `BOOL PathIsLFNFileSpec(PCTSTR pszName)`
    fn PathIsLFNFileSpecA/PathIsLFNFileSpecW(path: GuestPtr<T>) -> u32 {
        is(path, paths::is_long_name)
    }
    /// `BOOL PathIsUNCServer(PCTSTR pszPath)`
    fn PathIsUNCServerA/PathIsUNCServerW(path: GuestPtr<T>) -> u32 {
        is(path, |path| paths::unc_parts(path) == Some(1))
    }
    /// `BOOL PathIsUNCServerShare(PCTSTR pszPath)`
    fn PathIsUNCServerShareA/PathIsUNCServerShareW(path: GuestPtr<T>) -> u32 {
        is(path, |path| paths::unc_parts(path) == Some(2))
    }
    /// `int PathParseIconLocation(PTSTR pszIconFile)`
    fn PathParseIconLocationA/PathParseIconLocationW(path: GuestPtr<T>) -> i32 {
        if path.is_null() { 0 } else { paths::icon_location(&mut InPlace(path)) }
    }
    /// `BOOL PathSearchAndQualify(PCTSTR pszPath, PTSTR pszBuf, UINT cchBuf)`: [`qualified`],
    /// FALSE when it does not fit.
    fn PathSearchAndQualifyA/PathSearchAndQualifyW(path: GuestPtr<T>, to: GuestPtr<T>, size: u32) -> u32 {
        if path.is_null() || to.is_null() {
            return FALSE;
        }
        or(qualified(path).map(|path| give_whole(path, GuestSlice::new(to, size as usize)).into()), FALSE)
    }
    /// `BOOL PathUnExpandEnvStrings(PCTSTR pszPath, PTSTR pszBuf, UINT
    /// cchBuf)`: without a folder to replace, or room, the buffer is left
    /// alone (inferred).
    fn PathUnExpandEnvStringsA/PathUnExpandEnvStringsW(path: GuestPtr<T>, to: GuestPtr<T>, size: u32) -> u32 {
        if path.is_null() || to.is_null() {
            return FALSE;
        }
        // Variables that are not set are no error of the caller's.
        let error = last();
        let text = characters(measured(path)).ok().and_then(|path| unexpand(&path));
        set_last(error);
        text.is_some_and(|text| give_whole(text, GuestSlice::new(to, size as usize))).into()
    }
}

/// `HRESULT PathMatchSpecExW(PCWSTR pszFile, PCWSTR pszSpec, DWORD dwFlags)`: an unknown
/// flag, or a NULL string, is `E_INVALIDARG` (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn PathMatchSpecExW(name: GuestPtr<u16>, spec: GuestPtr<u16>, flags: u32) -> HResult {
    if name.is_null() || spec.is_null() || !is_match_flag(flags) {
        return HResult::INVALID_ARG;
    }
    matched(matchspec::match_spec(&InPlace(name), &InPlace(spec), flags))
}

/// `HRESULT PathMatchSpecExA(PCSTR pszFile, PCSTR pszSpec, DWORD dwFlags)`: of the
/// characters, as `?` is one.
#[unsafe(no_mangle)]
pub extern "system" fn PathMatchSpecExA(name: GuestPtr<u8>, spec: GuestPtr<u8>, flags: u32) -> HResult {
    if name.is_null() || spec.is_null() || !is_match_flag(flags) {
        return HResult::INVALID_ARG;
    }
    let (name, spec) = (measured(name), measured(spec));
    match characters(name).and_then(|name| Ok((name, characters(spec)?))) {
        Ok((name, spec)) => matched(matchspec::match_spec(&name[..], &spec[..], flags)),
        Err(e) => HResult::no_memory(e),
    }
}

/// `UINT PathGetCharTypeW(WCHAR ch)`
#[unsafe(no_mangle)]
pub extern "system" fn PathGetCharTypeW(c: u16) -> u32 {
    paths::char_type(c)
}

/// `UINT PathGetCharTypeA(UCHAR ch)`
#[unsafe(no_mangle)]
pub extern "system" fn PathGetCharTypeA(c: u8) -> u32 {
    paths::char_type(c.into())
}
