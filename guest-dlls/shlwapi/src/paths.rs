//! shlwapi's own path helpers (M11, D1324, D1467): the ones kernelbase has no name
//! for. The rules are `shell::paths`'; the file system, the registry and the
//! window's font are asked here. A path that is used more than once is copied first, so
//! that each use has the same one.

use nt_types::abi::{Rect, Size, Win32FindDataW};
use shell::legacy;
use shell::paths::{self, Fit, MAX_PATH};
use shell::text::utf16;

use crate::handle::{HDc, HKey, Hwnd, Owned, Win32, WindowDc, window_font};
use crate::imports as k;
use crate::late;
use crate::ptr::{GuestPtr, GuestSlice, keeping, start_of, start_of_mut};
use crate::text::{Case, InPlace, NoMemory, Text, Unit, copied, mapped, numbers, optional, put_last, zeros};
use crate::widths;

const FALSE: u32 = 0;
const TRUE: u32 = 1;
pub const INVALID_FILE_ATTRIBUTES: u32 = u32::MAX;
pub const DIRECTORY: u32 = 0x10;
const READONLY: u32 = 1;
const SYSTEM: u32 = 4;
const BACKSLASH: u16 = b'\\' as u16;

/// The attributes of a folder, `None` for a file or nothing.
fn folder(path: &Text) -> Option<u32> {
    let a = k::GetFileAttributesW(path.ptr());
    (a != INVALID_FILE_ATTRIBUTES && a & DIRECTORY != 0).then_some(a)
}

/// Learn, "How to Customize Folders with Desktop.ini": `PathMakeSystemFolder`
/// "sets the read-only bit on the folder"; the system bit counts too (run C41).
fn is_system(attributes: u32) -> bool {
    attributes != INVALID_FILE_ATTRIBUTES && attributes & DIRECTORY != 0 && attributes & (READONLY | SYSTEM) != 0
}

/// Give the folder at `path` the attributes that `change` makes of its own. minwine's
/// file layer keeps no read-only or system bit for a folder, so a change it does not keep
/// is a failure and not a false success.
fn change_folder<T: Unit>(path: GuestPtr<T>, change: impl FnOnce(u32) -> u32) -> u32 {
    let Ok(Some(path)) = copied(optional(path)) else { return FALSE };
    let Some(value) = folder(&path).map(change) else { return FALSE };
    if k::SetFileAttributesW(path.ptr(), value) == 0 {
        return FALSE;
    }
    if is_system(k::GetFileAttributesW(path.ptr())) != is_system(value) {
        k::SetLastError(Win32::NOT_SUPPORTED);
        return FALSE;
    }
    TRUE
}

/// A folder that a function writes to a buffer of so many characters.
fn system_folder(get: fn(GuestPtr<u16>, u32) -> u32) -> Result<Text, NoMemory> {
    Text::filled(MAX_PATH, |to| match get(to.ptr(), MAX_PATH as u32) as usize {
        n if n < MAX_PATH => n,
        _ => 0,
    })
}

/// `folder\name`, if it is there and has room in `MAX_PATH` characters: a file, or a
/// folder too (run C41).
fn found_in(folder: &[u16], name: &Text) -> Result<Option<Text>, NoMemory> {
    if folder.is_empty() || folder.len() + name.units().len() + 2 > MAX_PATH {
        return Ok(None);
    }
    // One more for the separator and one for the NUL.
    let mut path = zeros::<u16>(MAX_PATH)?;
    if legacy::combine(&mut InPlace(start_of_mut(&mut path)), Some(folder), Some(name), false).is_none() {
        return Ok(None);
    }
    let path = Text::of(path)?.up_to_nul();
    Ok((k::GetFileAttributesW(path.ptr()) != INVALID_FILE_ATTRIBUTES).then_some(path))
}

/// The value of the variable PATH, empty without one.
fn path_variable() -> Result<Text, NoMemory> {
    let name = utf16::<5>("PATH");
    let mut size = 0;
    loop {
        // Another thread may set it between the two calls.
        let mut need = 0;
        let value = Text::filled(size as usize, |to| {
            need = k::GetEnvironmentVariableW(start_of(&name), to.ptr(), size);
            if need < size { need as usize } else { 0 }
        })?;
        if need < size || need == 0 {
            return Ok(value);
        }
        size = need;
    }
}

/// The first of the caller's folders, the system folders and those of PATH that has the
/// file.
fn on_path<T: Unit>(name: &Text, others: GuestPtr<GuestPtr<T>>) -> Result<Option<Text>, NoMemory> {
    let mut entry = others;
    while !entry.is_null() {
        let Some(folder) = optional(entry.read()) else { break };
        let folder = T::copied(folder)?;
        if let Some(found) = found_in(folder.units(), name)? {
            return Ok(Some(found));
        }
        entry = entry.add(1);
    }
    for get in [k::GetSystemDirectoryW as fn(GuestPtr<u16>, u32) -> u32, k::GetWindowsDirectoryW] {
        if let Some(found) = found_in(system_folder(get)?.units(), name)? {
            return Ok(Some(found));
        }
    }
    let list = path_variable()?;
    for folder in list.units().split(|&c| c == u16::from(b';')) {
        if let Some(found) = found_in(folder, name)? {
            return Ok(Some(found));
        }
    }
    Ok(None)
}

/// The width of `units` in the font of `dc`: 0 without one.
fn width(dc: HDc, units: impl Iterator<Item = u16>) -> Result<i32, NoMemory> {
    let text = Text::of(units)?;
    let mut size = Size { cx: 0, cy: 0 };
    late::GetTextExtentPoint32W(dc, text.ptr(), text.units().len() as i32, GuestPtr::of(&mut size));
    Ok(size.cx)
}

/// `PathCompactPath` on a UTF-16 path: what the text becomes.
fn compact(dc: HDc, path: &Text, dx: u32) -> Result<Text, NoMemory> {
    let most = i32::try_from(dx).unwrap_or(i32::MAX);
    let mut memory = Ok(());
    let mut fits = |fit: Fit| match width(dc, paths::compacted(path, fit)) {
        Ok(w) => w <= most,
        Err(e) => {
            memory = Err(e);
            true
        }
    };
    let fit = paths::compact_width(path, &mut fits);
    memory?;
    Text::of(paths::compacted(path, fit))
}

widths! {
    /// `PTSTR PathBuildRoot(PTSTR pszRoot, int iDrive)`: an empty string for a
    /// number that is no drive's (run 52106714478). NULL is an error of the A form
    /// alone (run C41).
    fn PathBuildRootA/PathBuildRootW(root: GuestPtr<T>, drive: i32) -> GuestPtr<T> {
        if T::WIDE || !root.is_null() {
            let text = if (0..26).contains(&drive) { &[b'A' + drive as u8, b':', b'\\', 0][..] } else { &[0] };
            text.iter().enumerate().for_each(|(i, &b)| root.add(i).write(T::of(b.into())));
        }
        root
    }
    /// `BOOL PathCompactPathEx(PTSTR pszOut, PCTSTR pszSrc, UINT cchMax, DWORD
    /// dwFlags)`: `dwFlags` has no meaning Learn names. All of the room is filled (run
    /// C41). Where the two buffers are one, Windows loses the text; it is shortened here.
    fn PathCompactPathExA/PathCompactPathExW(out: GuestPtr<T>, src: GuestPtr<T>, cch: u32, _flags: u32) -> u32 {
        if out.is_null() || src.is_null() || cch == 0 {
            return FALSE;
        }
        let Ok(text) = Text::of(numbers(T::measure(src))) else { return FALSE };
        let room = GuestSlice::new(out, cch as usize);
        keeping(text.up_to_nul(), |text| {
            room.fill(T::NUL);
            let mut n = 0;
            paths::compact(text, room.len() - 1, |c| {
                room.set(n, T::of(c));
                n += 1;
            });
        });
        TRUE
    }
    /// `BOOL PathCompactPath(HDC hDC, PTSTR pszPath, UINT dx)`: TRUE for a
    /// width that not even the file name fits, too (run 52106714478), and without a path
    /// (run C43).
    fn PathCompactPathA/PathCompactPathW(dc: HDc, path: GuestPtr<T>, dx: u32) -> u32 {
        let Some(text) = optional(path) else { return TRUE };
        // "...\" can be longer than what it replaces: the buffer holds MAX_PATH
        // characters (Learn).
        let room = MAX_PATH.max(text.len() + 1);
        let shown = T::copied(text).and_then(|text| {
            if !dc.is_null() {
                return compact(dc, &text, dx);
            }
            // The screen's and its font (inferred).
            let screen = WindowDc::screen();
            compact(screen.get(), &text, dx)
        });
        shown.and_then(|text| put_last(text, path, room)).is_ok().into()
    }
    /// `void PathSetDlgItemPath(HWND hDlg, int id, PCTSTR pszPath)`: the path
    /// shortened to the control's client width in the control's font; in a control without
    /// one the whole path, and without a path an empty text. Learn says `void`; Windows
    /// answers TRUE, or FALSE without the control (run C46).
    fn PathSetDlgItemPathA/PathSetDlgItemPathW(dialog: Hwnd, id: i32, path: GuestPtr<T>) -> u32 {
        let control = late::GetDlgItem(dialog, id);
        if control.is_null() {
            return FALSE;
        }
        let path = optional(path);
        // The control's procedure is the program's.
        let font = window_font(control);
        let set = |text: Text| keeping(text, |text| late::SetWindowTextW(control, text.ptr())).1;
        let Ok(text) = copied(path) else { return FALSE };
        let text = text.unwrap_or(Text::new());
        if font.is_null() || text.is_empty() {
            return set(text);
        }
        let mut rect = Rect { left: 0, top: 0, right: 0, bottom: 0 };
        late::GetClientRect(control, GuestPtr::of(&mut rect));
        let dc = WindowDc::of(control, font);
        let shown = compact(dc.get(), &text, (rect.right - rect.left).max(0) as u32);
        drop(dc);
        drop(text);
        shown.map_or(FALSE, set)
    }
    /// `BOOL PathFindOnPath(PTSTR pszPath, PZPCTSTR ppszOtherDirs)`: something with this
    /// name, which has no folder in it (run C41); the buffer holds `MAX_PATH` characters.
    fn PathFindOnPathA/PathFindOnPathW(path: GuestPtr<T>, others: GuestPtr<GuestPtr<T>>) -> u32 {
        let Ok(Some(name)) = copied(optional(path)) else { return FALSE };
        if !paths::is_file_spec(&name) {
            return FALSE;
        }
        let saved = k::GetLastError();
        // The list and its folders may be bad.
        let Ok(Some(found)) = keeping(name, |name| on_path(name, others)).1 else { return FALSE };
        k::SetLastError(saved);
        put_last(found, path, MAX_PATH).is_ok_and(|put| put.is_whole()).into()
    }
    /// `PCTSTR PathFindSuffixArray(PCTSTR pszPath, const PCTSTR *apszSuffix,
    /// int iArraySize)`: where the first suffix that fits begins in the path (run C41),
    /// against Learn's "a pointer to a string with the matching suffix".
    fn PathFindSuffixArrayA/PathFindSuffixArrayW(
        path: GuestPtr<T>, list: GuestPtr<GuestPtr<T>>, count: i32,
    ) -> GuestPtr<T> {
        if path.is_null() || list.is_null() {
            return GuestPtr::null();
        }
        (0..count.max(0) as usize)
            .map(|i| list.add(i).read())
            .filter(|suffix| !suffix.is_null())
            .find_map(|suffix| paths::suffix(&InPlace(path), &InPlace(suffix)))
            .map_or(GuestPtr::null(), |at| path.add(at))
    }
    /// `BOOL PathIsContentType(PCTSTR pszPath, PCTSTR pszContentType)`: the extension's
    /// `Content Type` under `HKEY_CLASSES_ROOT`, of fewer than `MAX_PATH` characters (run
    /// C41).
    fn PathIsContentTypeA/PathIsContentTypeW(path: GuestPtr<T>, content: GuestPtr<T>) -> u32 {
        const RRF_RT_REG_SZ: u32 = 2;
        let (path, content) = (optional(path), optional(content));
        let (Ok(Some(path)), Ok(Some(content))) = (copied(path), copied(content)) else { return FALSE };
        let ext = legacy::find_extension(&path);
        if ext == path.units().len() {
            return FALSE;
        }
        let name = utf16::<13>("Content Type");
        let mut value = [0u16; MAX_PATH];
        let mut size = size_of_val(&value) as u32;
        let (data, none) = (start_of_mut(&mut value).cast(), GuestPtr::null());
        let (key, name) = (path.from(ext), start_of(&name));
        k::RegGetValueW(HKey::CLASSES_ROOT, key, name, RRF_RT_REG_SZ, none, data, GuestPtr::of(&mut size))
            .ok()
            .is_ok_and(|()| k::StrCmpIW(start_of(&value), content.ptr()) == 0)
            .into()
    }
    /// `BOOL PathIsDirectoryEmpty(PCTSTR pszPath)`
    fn PathIsDirectoryEmptyA/PathIsDirectoryEmptyW(path: GuestPtr<T>) -> u32 {
        const DOT: u16 = b'.' as u16;
        let Ok(Some(mut pattern)) = copied(optional(path)) else { return FALSE };
        let Some(&last) = pattern.units().last() else { return FALSE };
        let sep = (last != BACKSLASH && last != u16::from(b'/')).then_some(BACKSLASH);
        if pattern.push(sep.into_iter().chain([u16::from(b'*')])).is_err() {
            return FALSE;
        }
        let mut data = Win32FindDataW::default();
        let Some(find) = Owned::new(k::FindFirstFileW(pattern.ptr(), GuestPtr::of(&mut data))) else { return FALSE };
        loop {
            // Its own name and its parent's are no content.
            if !matches!(data.file_name, [DOT, 0, ..] | [DOT, DOT, 0, ..]) {
                return FALSE;
            }
            if k::FindNextFileW(find.get(), GuestPtr::of(&mut data)) == 0 {
                return TRUE;
            }
        }
    }
    /// `BOOL PathIsSystemFolder(PCTSTR pszPath, DWORD dwAttrb)`: the attributes count
    /// without a path.
    fn PathIsSystemFolderA/PathIsSystemFolderW(path: GuestPtr<T>, given: u32) -> u32 {
        let attributes = match copied(optional(path)) {
            Ok(Some(path)) => k::GetFileAttributesW(path.ptr()),
            Ok(None) => given,
            Err(NoMemory) => INVALID_FILE_ATTRIBUTES,
        };
        is_system(attributes).into()
    }
    /// `BOOL PathMakeSystemFolder(PCTSTR pszPath)`: the read-only bit takes the place of
    /// the system bit (run C41).
    fn PathMakeSystemFolderA/PathMakeSystemFolderW(path: GuestPtr<T>) -> u32 {
        change_folder(path, |a| a & !SYSTEM | READONLY)
    }
    /// `BOOL PathUnmakeSystemFolder(PCTSTR pszPath)`
    fn PathUnmakeSystemFolderA/PathUnmakeSystemFolderW(path: GuestPtr<T>) -> u32 {
        change_folder(path, |a| a & !(READONLY | SYSTEM))
    }
    /// `BOOL PathMakePretty(PTSTR pszPath)`
    fn PathMakePrettyA/PathMakePrettyW(path: GuestPtr<T>) -> u32 {
        let pretty = |path| paths::make_pretty(&mut InPlace(path), mapped::<T>(Case::Upper), mapped::<T>(Case::Lower));
        (!path.is_null() && pretty(path)).into()
    }
    /// `void PathRemoveArgs(PTSTR pszPath)`
    fn PathRemoveArgsA/PathRemoveArgsW(path: GuestPtr<T>) {
        if !path.is_null() {
            paths::remove_args(&mut InPlace(path));
        }
    }
    /// `void PathUndecorate(PTSTR pszPath)`
    fn PathUndecorateA/PathUndecorateW(path: GuestPtr<T>) {
        if !path.is_null() {
            paths::undecorate(&mut InPlace(path));
        }
    }
}
