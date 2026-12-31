//! shlwapi's `Path*` helpers (`api-ms-win-core-shlwapi-legacy-l1-1-0`,
//! M9 Task 22, D325, D327; typed D1450): kernelbase's copy, which shlwapi.dll forwards
//! to. The rules are `shell::legacy`'s over the caller's own buffer; the A
//! forms are the same rules on bytes, without `\\?\` (D327). A NULL
//! argument is answered as run r2 measured, without a fault.

use shell::legacy;

use crate::answer::*;
use crate::fileops;
use crate::ptr::{GuestPtr, keeping};
use crate::shl_text::{FALSE, InPlace, Unit, copies_of, copy_of, place, widths};

/// `TRUE` if `rule` says so of the text at `path`, and for NULL `otherwise`.
fn says<T: Unit>(path: GuestPtr<T>, otherwise: bool, rule: impl FnOnce(&mut InPlace<T>) -> bool) -> u32 {
    if path.is_null() { otherwise } else { rule(&mut InPlace(path)) }.into()
}

/// The place in the text at `path` that `rule` answers; NULL for NULL.
fn finds<T: Unit>(path: GuestPtr<T>, rule: impl FnOnce(&mut InPlace<T>) -> Option<usize>) -> GuestPtr<T> {
    if path.is_null() { path } else { place(path, rule(&mut InPlace(path))) }
}

/// Change the text at `path`; NULL does nothing.
fn change<T: Unit>(path: GuestPtr<T>, rule: impl FnOnce(&mut InPlace<T>)) {
    if !path.is_null() {
        rule(&mut InPlace(path));
    }
}

widths! {
    /// `LPTSTR PathAddBackslash(LPTSTR pszPath)`
    fn PathAddBackslashA/PathAddBackslashW(path: GuestPtr<T>) -> GuestPtr<T> {
        finds(path, legacy::add_backslash)
    }
    /// `LPTSTR PathRemoveBackslash(LPTSTR pszPath)`
    fn PathRemoveBackslashA/PathRemoveBackslashW(path: GuestPtr<T>) -> GuestPtr<T> {
        finds(path, |path| Some(legacy::remove_backslash(path, T::WIDE)))
    }
    /// `void PathRemoveExtension(LPTSTR pszPath)`
    fn PathRemoveExtensionA/PathRemoveExtensionW(path: GuestPtr<T>) {
        change(path, legacy::remove_extension)
    }
    /// `BOOL PathRemoveFileSpec(LPTSTR pszPath)`
    fn PathRemoveFileSpecA/PathRemoveFileSpecW(path: GuestPtr<T>) -> u32 {
        says(path, false, |path| legacy::remove_file_spec(path, T::WIDE))
    }
    /// `BOOL PathStripToRoot(LPTSTR pszPath)`
    fn PathStripToRootA/PathStripToRootW(path: GuestPtr<T>) -> u32 {
        says(path, false, |path| legacy::strip_to_root(path, T::WIDE))
    }
    /// `void PathStripPath(LPTSTR pszPath)` (D962): the file name `PathFindFileName` finds,
    /// moved to the start; NULL does nothing (inferred).
    fn PathStripPathA/PathStripPathW(path: GuestPtr<T>) {
        change(path, legacy::strip_path)
    }
    /// `BOOL PathUnquoteSpaces(LPTSTR lpsz)`
    fn PathUnquoteSpacesA/PathUnquoteSpacesW(path: GuestPtr<T>) -> u32 {
        says(path, false, legacy::unquote_spaces)
    }
    /// `BOOL PathQuoteSpaces(LPTSTR lpsz)`
    fn PathQuoteSpacesA/PathQuoteSpacesW(path: GuestPtr<T>) -> u32 {
        says(path, false, legacy::quote_spaces)
    }
    /// `LPTSTR PathFindExtension(LPCTSTR pszPath)`
    fn PathFindExtensionA/PathFindExtensionW(path: GuestPtr<T>) -> GuestPtr<T> {
        finds(path, |path| Some(legacy::find_extension(path)))
    }
    /// `LPTSTR PathFindFileName(LPCTSTR pszPath)`
    fn PathFindFileNameA/PathFindFileNameW(path: GuestPtr<T>) -> GuestPtr<T> {
        finds(path, |path| Some(legacy::find_file_name(path)))
    }
    /// `LPTSTR PathSkipRoot(LPCTSTR pszPath)`
    fn PathSkipRootA/PathSkipRootW(path: GuestPtr<T>) -> GuestPtr<T> {
        finds(path, |path| legacy::skip_root(path, T::WIDE))
    }
    /// `int PathGetDriveNumber(LPCTSTR pszPath)`
    fn PathGetDriveNumberA/PathGetDriveNumberW(path: GuestPtr<T>) -> i32 {
        if path.is_null() { -1 } else { legacy::drive_number(&InPlace(path), T::WIDE) }
    }
    /// `BOOL PathIsRelative(LPCTSTR pszPath)`: NULL is relative (run r2).
    fn PathIsRelativeA/PathIsRelativeW(path: GuestPtr<T>) -> u32 {
        says(path, true, |path| legacy::is_relative(path))
    }
    /// `BOOL PathIsRoot(LPCTSTR pszPath)`
    fn PathIsRootA/PathIsRootW(path: GuestPtr<T>) -> u32 {
        says(path, false, |path| legacy::is_root(path, T::WIDE))
    }
    /// `BOOL PathIsUNC(LPCTSTR pszPath)`
    fn PathIsUNCA/PathIsUNCW(path: GuestPtr<T>) -> u32 {
        says(path, false, |path| legacy::is_unc(path, T::WIDE))
    }
    /// `BOOL PathAddExtension(LPTSTR pszPath, LPCTSTR pszExt)`
    fn PathAddExtensionA/PathAddExtensionW(path: GuestPtr<T>, extension: GuestPtr<T>) -> u32 {
        let given = (!extension.is_null()).then_some(InPlace(extension));
        says(path, false, |path| legacy::add_extension(path, given.as_ref()))
    }
    /// `BOOL PathRenameExtension(LPTSTR pszPath, LPCTSTR pszExt)`
    fn PathRenameExtensionA/PathRenameExtensionW(path: GuestPtr<T>, extension: GuestPtr<T>) -> u32 {
        says(path, false, |path| !extension.is_null() && legacy::rename_extension(path, &InPlace(extension)))
    }
    /// `BOOL PathAppend(LPTSTR pszPath, LPCTSTR pszMore)`: `pszMore` may lie in the path's
    /// buffer, so a copy of it is read.
    fn PathAppendA/PathAppendW(path: GuestPtr<T>, more: GuestPtr<T>) -> u32 {
        if path.is_null() || more.is_null() {
            return FALSE;
        }
        let Ok(more) = copy_of(more) else { return FALSE };
        keeping(more, |more| legacy::append(&mut InPlace(path), Some(&more[..]), T::WIDE)).1.into()
    }
    /// `BOOL PathCanonicalize(LPTSTR pszBuf, LPCTSTR pszPath)`
    fn PathCanonicalizeA/PathCanonicalizeW(to: GuestPtr<T>, path: GuestPtr<T>) -> u32 {
        if to.is_null() || path.is_null() {
            if !to.is_null() {
                to.write(T::default());
            }
            set_last(Win32::INVALID_PARAMETER);
            return FALSE;
        }
        let Ok(path) = copy_of(path) else { return FALSE };
        keeping(path, |path| legacy::canonicalize(&mut InPlace(to), &path[..], T::WIDE)).1.into()
    }
    /// `LPTSTR PathCombine(LPTSTR pszDest, LPCTSTR pszDir, LPCTSTR pszFile)`
    fn PathCombineA/PathCombineW(to: GuestPtr<T>, folder: GuestPtr<T>, file: GuestPtr<T>) -> GuestPtr<T> {
        if to.is_null() {
            return to;
        }
        let Ok(parts) = copies_of(folder, file) else { return GuestPtr::null() };
        let combine = |(folder, file): &mut (Option<_>, Option<_>)| {
            legacy::combine(&mut InPlace(to), folder.as_deref(), file.as_deref(), T::WIDE)
        };
        place(to, keeping(parts, combine).1)
    }
    /// `BOOL PathFileExists(LPCTSTR pszPath)`: the last error is the attribute query's on
    /// failure, untouched on success (run r2).
    fn PathFileExistsA/PathFileExistsW(path: GuestPtr<T>) -> u32 {
        if path.is_null() { FALSE } else { or(fileops::attributes_or_device(path).map(|_| 1), FALSE) }
    }
}
