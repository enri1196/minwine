//! shlwapi's newer path helpers (`api-ms-win-downlevel-shlwapi-l1-1-0`, M11,
//! D1324, D1450): kernelbase's copy, which shlwapi.dll forwards to. The rules are
//! `shell::paths`'; a NULL path is no path (run B39).

use shell::text::{BACKSLASH, DOT, SLASH};
use shell::{hr, matchspec, paths};

use crate::answer::*;
use crate::env::setting;
use crate::fileops::full_path;
use crate::ptr::{GuestPtr, GuestSlice, keeping};
use crate::search::anything;
use crate::shl_str::{Case, fold, matcher};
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

/// The variables of Learn's table that name a folder, in the order they are tried in
/// (run B38). `COMPUTERNAME`, which it has too, is a server's.
const FOLDERS: [&str; 6] = ["ALLUSERSPROFILE", "APPDATA", "ProgramFiles", "SystemRoot", "SystemDrive", "USERPROFILE"];

/// `path` with its beginning as the first of the variables whose value that is; `None` when
/// there is none.
fn unexpand(path: &[u16]) -> Option<Units> {
    let up = fold::<u16>();
    let begins = |name| Some((name, paths::env_prefix(path, &setting(name)?[..], up)?));
    // `\\name\share` begins with the system's name when no folder begins it (runs r2 and C41); that it
    // is the whole name is inferred.
    let server = |rest: &[u16]| {
        let name = setting("COMPUTERNAME")?;
        let end = paths::env_prefix(rest, &name[..], up)?;
        (end > 0 && matches!(rest.get(end), None | Some(&BACKSLASH))).then_some(("COMPUTERNAME", end))
    };
    let (skip, (name, end)) = match FOLDERS.into_iter().find_map(begins) {
        Some(found) => (0, found),
        None => (2, server(path.strip_prefix(&[BACKSLASH; 2])?)?),
    };
    let (slashes, path) = path.split_at(skip);
    let mut text = with_room(skip + path.len() - end + name.len() + 2).ok()?;
    text.extend_from_slice(slashes);
    text.extend(b"%".iter().chain(name.as_bytes()).chain(b"%").map(|&b| u16::from(b)));
    text.extend_from_slice(&path[end..]);
    Some(text)
}

/// Where the text at `path` leads: a name alone is searched for, and one not found that way
/// gets its full path and leaves the search's error, as anything else gets its full path
/// (run B38).
fn qualified<T: Unit>(path: GuestPtr<T>) -> R<Units> {
    let path = Text::new(path)?;
    let name = path.units();
    if name.is_empty() {
        return Err(Win32::INVALID_NAME);
    }
    let bare = !matches!(name, [DOT] | [DOT, DOT]) && !name.contains(&SLASH) && paths::is_file_spec(name);
    let found = if bare { or(anything(name).map(Some), None) } else { None };
    full_path(found.unwrap_or(path).ptr()).map(|(path, _)| path)
}

/// `PathMatchSpecEx`'s answer.
fn matched(name: &(impl shell::text::Text + ?Sized), spec: &(impl shell::text::Text + ?Sized), flags: u32) -> HResult {
    let yes = matchspec::path_match_by(name, spec, flags, fold::<u16>());
    HResult(if yes { hr::S_OK } else { hr::S_FALSE })
}

widths! {
    /// `int PathCommonPrefix(PCTSTR pszFile1, PCTSTR pszFile2, PTSTR
    /// achPath)`: "set to NULL" without one (Learn) is an empty string; without one of the
    /// paths nothing is set (run B38).
    fn PathCommonPrefixA/PathCommonPrefixW(a: GuestPtr<T>, b: GuestPtr<T>, to: GuestPtr<T>) -> i32 {
        if a.is_null() || b.is_null() {
            return 0;
        }
        let mut n = paths::common_prefix(&InPlace(a), &InPlace(b), matcher::<T>(Case::Ignored));
        if !to.is_null() {
            n = n.min(paths::MAX_PATH - 1);
            (0..n).for_each(|i| to.add(i).write(a.add(i).read()));
            to.add(n).write(T::default());
        }
        n as i32
    }
    /// `BOOL PathIsPrefix(PCTSTR pszPrefix, PCTSTR pszPath)`
    fn PathIsPrefixA/PathIsPrefixW(prefix: GuestPtr<T>, path: GuestPtr<T>) -> u32 {
        are(prefix, path, |prefix, path| paths::is_prefix(prefix, path, matcher::<T>(Case::Ignored)))
    }
    /// `BOOL PathIsSameRoot(PCTSTR pszPath1, PCTSTR pszPath2)`
    fn PathIsSameRootA/PathIsSameRootW(a: GuestPtr<T>, b: GuestPtr<T>) -> u32 {
        are(a, b, |a, b| paths::is_same_root(a, b, T::WIDE, matcher::<T>(Case::Ignored)))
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
            if let Some(units) = paths::relative(&from[..], is_folder, &target[..], matcher::<T>(Case::Ignored)) {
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
    /// FALSE and an empty text when there is none or it does not fit.
    fn PathSearchAndQualifyA/PathSearchAndQualifyW(path: GuestPtr<T>, to: GuestPtr<T>, size: u32) -> u32 {
        if path.is_null() || to.is_null() {
            return FALSE;
        }
        let room = GuestSlice::new(to, size as usize);
        let given = or(qualified(path).map(|path| give_whole(path, room)), false);
        if !given && !room.is_empty() {
            room.set(0, T::default());
        }
        given.into()
    }
    /// `BOOL PathUnExpandEnvStrings(PCTSTR pszPath, PTSTR pszBuf, UINT
    /// cchBuf)`: without a folder to replace, or room, the buffer is left
    /// alone (run B38).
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
/// flag changes nothing, and without one of the strings nothing matches (run B38).
#[unsafe(no_mangle)]
pub extern "system" fn PathMatchSpecExW(name: GuestPtr<u16>, spec: GuestPtr<u16>, flags: u32) -> HResult {
    if name.is_null() || spec.is_null() {
        return HResult(hr::S_FALSE);
    }
    matched(&InPlace(name), &InPlace(spec), flags)
}

/// `HRESULT PathMatchSpecExA(PCSTR pszFile, PCSTR pszSpec, DWORD dwFlags)`: of the
/// characters, as `?` is one.
#[unsafe(no_mangle)]
pub extern "system" fn PathMatchSpecExA(name: GuestPtr<u8>, spec: GuestPtr<u8>, flags: u32) -> HResult {
    if name.is_null() || spec.is_null() {
        return HResult(hr::S_FALSE);
    }
    let (name, spec) = (measured(name), measured(spec));
    match characters(name).and_then(|name| Ok((name, characters(spec)?))) {
        Ok((name, spec)) => matched(&name[..], &spec[..], flags),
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
