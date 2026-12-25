//! shlwapi's own path helpers (M11, D1324): the ones kernelbase has no name
//! for. The rules are `shell::paths`'; the file system, the registry and the
//! window's font are asked here.

use guest_common::exports_aw;
use guest_common::ptr;
use shell::paths::Fit;
use shell::text::{Text, TextMut};
use shell::{legacy, paths};

use crate::base::{self, Wide, g};
use crate::imports as k;
use crate::late;

const FALSE: u32 = 0;
const TRUE: u32 = 1;
const INVALID_FILE_ATTRIBUTES: u32 = u32::MAX;
const READONLY: u32 = 1;
const SYSTEM: u32 = 4;
const DIRECTORY: u32 = 0x10;
const HKEY_CLASSES_ROOT: u64 = 0xFFFF_FFFF_8000_0000;
/// `RRF_RT_REG_SZ`.
const REG_SZ_ONLY: u32 = 2;
const WM_GETFONT: u32 = 0x31;

/// The string at `p` in UTF-16 with its terminator; `None` for NULL.
pub fn terminated(p: u64, wide: bool) -> Option<Wide> {
    if p == 0 {
        return None;
    }
    let mut t = base::text_of(p, wide)?;
    base::push(&mut t, [0])?;
    Some(t)
}

pub fn at(t: &Wide) -> u64 {
    t.as_ptr() as u64
}

fn attributes(p: u64, wide: bool) -> u32 {
    if wide { k::GetFileAttributesW(p) } else { k::GetFileAttributesA(p) }
}

/// The attributes of a folder, `None` for a file or nothing.
fn folder(p: u64, wide: bool) -> Option<u32> {
    let a = if p == 0 { INVALID_FILE_ATTRIBUTES } else { attributes(p, wide) };
    (a != INVALID_FILE_ATTRIBUTES && a & DIRECTORY != 0).then_some(a)
}

/// Learn, "How to Customize Folders with Desktop.ini": `PathMakeSystemFolder`
/// "sets the read-only bit on the folder"; the system bit counts too
/// (inferred).
fn is_system(attributes: u32) -> bool {
    attributes != INVALID_FILE_ATTRIBUTES && attributes & DIRECTORY != 0 && attributes & (READONLY | SYSTEM) != 0
}

/// Give a folder these attributes. minwine's file layer keeps no read-only or
/// system bit for a folder, so a change it does not keep is a failure and not
/// a false success.
fn set_folder(p: u64, wide: bool, value: u32) -> u32 {
    const ERROR_NOT_SUPPORTED: u32 = 50;
    let set = if wide { k::SetFileAttributesW(p, value) } else { k::SetFileAttributesA(p, value) };
    if set == 0 {
        return FALSE;
    }
    if is_system(attributes(p, wide)) != is_system(value) {
        k::SetLastError(ERROR_NOT_SUPPORTED);
        return FALSE;
    }
    TRUE
}

/// A folder that a function writes to a buffer of `size` characters.
fn system_folder(get: fn(u64, u32) -> u32) -> Option<Wide> {
    let mut v = base::zeros::<u16>(paths::MAX_PATH)?;
    let n = get(v.as_mut_ptr() as u64, paths::MAX_PATH as u32) as usize;
    v.truncate(n);
    (0 < n && n < paths::MAX_PATH).then_some(v)
}

/// `folder\name`, if it is a file and fits in `MAX_PATH`.
fn file_in(folder: &[u16], name: &Wide) -> Option<Wide> {
    if folder.is_empty() {
        return None;
    }
    let mut path = base::empty();
    let sep = (folder.last() != Some(&0x5C)).then_some(0x5C);
    base::push(&mut path, folder.iter().copied().chain(sep).chain(name.iter().copied()))?;
    let a = k::GetFileAttributesW(at(&path));
    (path.len() <= paths::MAX_PATH && a != INVALID_FILE_ATTRIBUTES && a & DIRECTORY == 0).then_some(path)
}

/// The first of the caller's folders, the system folders and those of PATH
/// that has the file.
fn on_path(name: &Wide, others: u64, wide: bool) -> Option<Wide> {
    let mut entry = others;
    while entry != 0 {
        let folder = ptr::read_ptr(entry);
        if folder == 0 {
            break;
        }
        if let Some(found) = file_in(&base::text_of(folder, wide)?, name) {
            return Some(found);
        }
        entry += ptr::PTR_BYTES;
    }
    for get in [k::GetSystemDirectoryW as fn(u64, u32) -> u32, k::GetWindowsDirectoryW] {
        if let Some(found) = system_folder(get).and_then(|f| file_in(&f, name)) {
            return Some(found);
        }
    }
    let var = "PATH\0".encode_utf16();
    let mut key = [0u16; 5];
    key.iter_mut().zip(var).for_each(|(k, u)| *k = u);
    let size = k::GetEnvironmentVariableW(base::addr_of(&mut key), 0, 0);
    let mut list = base::zeros::<u16>(size as usize)?;
    let n = k::GetEnvironmentVariableW(base::addr_of(&mut key), list.as_mut_ptr() as u64, size);
    list.truncate((n as usize).min(size as usize));
    list.split(|&c| c == u16::from(b';')).find_map(|f| file_in(f, name))
}

/// The width of `units` in the font of `dc`.
fn width(dc: u64, units: impl Iterator<Item = u16>) -> Option<i32> {
    let mut text = base::empty();
    base::push(&mut text, units)?;
    let mut size = [0i32; 2];
    late::GetTextExtentPoint32W(dc, at(&text), text.len() as i32, base::addr_of(&mut size));
    Some(size[0])
}

/// `PathCompactPath` on a UTF-16 path: what the text becomes, and whether it
/// fits.
fn compact(dc: u64, path: &[u16], dx: u32) -> Option<(Wide, bool)> {
    // Without a DC, the screen's and its font (inferred).
    let own = if dc == 0 { late::GetDC(0) } else { 0 };
    let dc = if dc == 0 { own } else { dc };
    let mut memory = true;
    let result = paths::compact_width(paths::name_at(path), |keep| {
        let w = match keep {
            None => width(dc, path.iter().copied()),
            Some(n) => width(dc, paths::compacted(path, n)),
        };
        memory &= w.is_some();
        w.is_some_and(|w| w <= dx.min(i32::MAX as u32) as i32)
    });
    if own != 0 {
        late::ReleaseDC(0, own);
    }
    let mut text = base::empty();
    match result {
        Fit::Whole => base::push(&mut text, path.iter().copied())?,
        Fit::Cut(keep) => base::push(&mut text, paths::compacted(path, keep))?,
        // Learn's program gets "...\sample.txt" for a width it does not fit.
        Fit::Nothing if paths::name_at(path) > 0 => base::push(&mut text, paths::compacted(path, 0))?,
        Fit::Nothing => base::push(&mut text, path.iter().copied())?,
    }
    memory.then_some((text, result != Fit::Nothing))
}

exports_aw! {
    /// `PTSTR PathBuildRoot(PTSTR pszRoot, int iDrive)`
    fn PathBuildRootA/PathBuildRootW(root: Ptr, drive: i32; wide) -> u64 {
        if root != 0 && (0..26).contains(&drive) {
            let mut r = g(root, wide);
            [b'A' + drive as u8, b':', b'\\', 0].into_iter().enumerate().for_each(|(i, b)| r.put(i, u16::from(b)));
        }
        root
    }
    /// `BOOL PathCompactPathEx(PTSTR pszOut, PCTSTR pszSrc, UINT cchMax, DWORD
    /// dwFlags)`: `dwFlags` has no meaning Learn names.
    fn PathCompactPathExA/PathCompactPathExW(out: Ptr, src: Ptr, cch: u32, _flags: u32; wide) -> u32 {
        if out == 0 || src == 0 || cch == 0 {
            return FALSE;
        }
        // The buffer may be the source's own.
        let Some(text) = base::copy_of(src, wide) else { return FALSE };
        let (mut o, mut n) = (g(out, wide), 0);
        paths::compact(&g(text.addr(), wide), cch as usize - 1, |u| {
            o.put(n, u);
            n += 1;
        });
        g(out, wide).put(n, 0);
        TRUE
    }
    /// `BOOL PathCompactPath(HDC hDC, PTSTR pszPath, UINT dx)`
    fn PathCompactPathA/PathCompactPathW(dc: SPtr, path: Ptr, dx: u32; wide) -> u32 {
        if path == 0 {
            return FALSE;
        }
        let Some((text, fits)) = base::text_of(path, wide).and_then(|t| compact(dc, &t, dx)) else { return FALSE };
        // "...\" can be longer than what it replaces: the buffer holds
        // MAX_PATH characters (Learn).
        base::put(&text, path, paths::MAX_PATH.max(text.len() + 1), wide);
        u32::from(fits)
    }
    /// `void PathSetDlgItemPath(HWND hDlg, int id, PCTSTR pszPath)`: the path
    /// shortened to the control's client width in the control's font.
    fn PathSetDlgItemPathA/PathSetDlgItemPathW(dialog: SPtr, id: i32, path: Ptr; wide) -> () {
        let control = late::GetDlgItem(dialog, id);
        let Some(text) = (path != 0).then(|| base::text_of(path, wide)).flatten().filter(|_| control != 0) else {
            return;
        };
        let mut rect = [0i32; 4];
        late::GetClientRect(control, base::addr_of(&mut rect));
        let dc = late::GetDC(control);
        let font = late::SendMessageW(control, WM_GETFONT, 0, 0);
        let old = if font != 0 { late::SelectObject(dc, font) } else { 0 };
        let shown = compact(dc, &text, (rect[2] - rect[0]).max(0) as u32);
        if old != 0 {
            late::SelectObject(dc, old);
        }
        late::ReleaseDC(control, dc);
        if let Some((mut shown, _)) = shown
            && base::push(&mut shown, [0]).is_some()
        {
            late::SetWindowTextW(control, at(&shown));
        }
    }
    /// `BOOL PathFindOnPath(PTSTR pszPath, PZPCTSTR ppszOtherDirs)`: a file,
    /// by its name alone (inferred); the buffer holds `MAX_PATH` characters.
    fn PathFindOnPathA/PathFindOnPathW(path: Ptr, others: Ptr; wide) -> u32 {
        if path == 0 || g(path, wide).is_empty() || !paths::is_file_spec(&g(path, wide)) {
            return FALSE;
        }
        let saved = k::GetLastError();
        let Some(name) = terminated(path, wide) else { return FALSE };
        let Some(found) = on_path(&name, others, wide) else { return FALSE };
        k::SetLastError(saved);
        // The path without its terminator, which `put` writes.
        u32::from(base::put(&found[..found.len() - 1], path, paths::MAX_PATH, wide).is_some_and(|(_, whole)| whole))
    }
    /// `PCTSTR PathFindSuffixArray(PCTSTR pszPath, const PCTSTR *apszSuffix,
    /// int iArraySize)`: Learn's "a pointer to a string with the matching
    /// suffix" is the entry of the array (inferred).
    fn PathFindSuffixArrayA/PathFindSuffixArrayW(path: Ptr, list: Ptr, count: i32; wide) -> u64 {
        if path == 0 || list == 0 {
            return 0;
        }
        (0..count.max(0) as u64)
            .map(|i| ptr::read_ptr(list + i * ptr::PTR_BYTES))
            .find(|&s| s != 0 && paths::suffix(&g(path, wide), &g(s, wide)).is_some())
            .unwrap_or(0)
    }
    /// `BOOL PathIsContentType(PCTSTR pszPath, PCTSTR pszContentType)`: the
    /// extension's `Content Type` under `HKEY_CLASSES_ROOT`.
    fn PathIsContentTypeA/PathIsContentTypeW(path: Ptr, content: Ptr; wide) -> u32 {
        let (Some(path), Some(content)) = (terminated(path, wide), terminated(content, wide)) else { return FALSE };
        let ext = legacy::find_extension(&path[..]);
        if path[ext] == 0 {
            return FALSE;
        }
        let mut name = [0u16; 13];
        name.iter_mut().zip("Content Type".bytes()).for_each(|(u, b)| *u = u16::from(b));
        let (key, name) = (at(&path) + 2 * ext as u64, base::addr_of(&mut name));
        let mut size = 0u32;
        if k::RegGetValueW(HKEY_CLASSES_ROOT, key, name, REG_SZ_ONLY, 0, 0, base::addr_of(&mut size)) != 0 {
            return FALSE;
        }
        let Some(mut value) = base::zeros::<u16>(size as usize / 2 + 1) else { return FALSE };
        let mut size = value.len() as u32 * 2;
        let (data, bytes) = (value.as_mut_ptr() as u64, base::addr_of(&mut size));
        if k::RegGetValueW(HKEY_CLASSES_ROOT, key, name, REG_SZ_ONLY, 0, data, bytes) != 0 {
            return FALSE;
        }
        u32::from(k::StrCmpIW(at(&value), at(&content)) == 0)
    }
    /// `BOOL PathIsDirectoryEmpty(PCTSTR pszPath)`
    fn PathIsDirectoryEmptyA/PathIsDirectoryEmptyW(path: Ptr; wide) -> u32 {
        if folder(path, wide).is_none() {
            return FALSE;
        }
        let Some(mut pattern) = base::text_of(path, wide) else { return FALSE };
        let sep = pattern.last().is_none_or(|&c| c != 0x5C && c != 0x2F).then_some(0x5C);
        if base::push(&mut pattern, sep.into_iter().chain([u16::from(b'*'), 0])).is_none() {
            return FALSE;
        }
        // A `WIN32_FIND_DATAW`, whose name is at byte 44 in both widths.
        const NAME: u64 = 44;
        let mut data = [0u32; 148];
        let data = base::addr_of(&mut data);
        let find = k::FindFirstFileW(at(&pattern), data);
        if find == k::INVALID_HANDLE {
            return FALSE;
        }
        let mut empty = TRUE;
        loop {
            let name = g(data + NAME, true);
            let dots = name.at(0) == 0x2E && (name.at(1) == 0 || (name.at(1) == 0x2E && name.at(2) == 0));
            if !dots {
                empty = FALSE;
                break;
            }
            if k::FindNextFileW(find, data) == 0 {
                break;
            }
        }
        k::FindClose(find);
        empty
    }
    /// `BOOL PathIsSystemFolder(PCTSTR pszPath, DWORD dwAttrb)`
    fn PathIsSystemFolderA/PathIsSystemFolderW(path: Ptr, given: u32; wide) -> u32 {
        u32::from(is_system(if path == 0 { given } else { attributes(path, wide) }))
    }
    /// `BOOL PathMakeSystemFolder(PCTSTR pszPath)`
    fn PathMakeSystemFolderA/PathMakeSystemFolderW(path: Ptr; wide) -> u32 {
        folder(path, wide).map_or(FALSE, |a| set_folder(path, wide, a | READONLY))
    }
    /// `BOOL PathUnmakeSystemFolder(PCTSTR pszPath)`
    fn PathUnmakeSystemFolderA/PathUnmakeSystemFolderW(path: Ptr; wide) -> u32 {
        folder(path, wide).map_or(FALSE, |a| set_folder(path, wide, a & !(READONLY | SYSTEM)))
    }
    /// `BOOL PathMakePretty(PTSTR pszPath)`
    fn PathMakePrettyA/PathMakePrettyW(path: Ptr; wide) -> u32 {
        // `CharUpper` and `CharLower`'s tables, through `LCMapString`.
        u32::from(path != 0 && paths::make_pretty(&mut g(path, wide), base::mapped(wide, true), base::mapped(wide, false)))
    }
    /// `void PathRemoveArgs(PTSTR pszPath)`
    fn PathRemoveArgsA/PathRemoveArgsW(path: Ptr; wide) -> () {
        if path != 0 {
            paths::remove_args(&mut g(path, wide));
        }
    }
    /// `void PathUndecorate(PTSTR pszPath)`
    fn PathUndecorateA/PathUndecorateW(path: Ptr; wide) -> () {
        if path != 0 {
            paths::undecorate(&mut g(path, wide));
        }
    }
}
