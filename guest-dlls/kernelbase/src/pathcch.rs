//! `api-ms-win-core-path-l1-1-0` (M9 Task 22, D327; D179's
//! `PathCchSkipRoot` before it; typed D1450). The rules are `shell::cch`'s; this file
//! reads and writes the guest's buffers in place, and copies a path to the
//! heap where the output is the input.

use shell::cch::{self, MAX_CCH};
use shell::hr;
use shell::text::Text;

use crate::answer::*;
use crate::ptr::{GuestPtr, keeping, start_of_mut};
use crate::shl_text::{InPlace, copies_of, copy_of, place};
use crate::text::zeroed;

/// What `rule` answers of the path, which is not NULL.
fn of_path(path: GuestPtr<u16>, rule: impl FnOnce(&mut InPlace<u16>) -> u32) -> HResult {
    if path.is_null() { HResult::INVALID_ARG } else { HResult(rule(&mut InPlace(path))) }
}

/// `HRESULT PathCchSkipRoot(PCWSTR pszPath, PCWSTR *ppszRootEnd)`
#[unsafe(no_mangle)]
pub extern "system" fn PathCchSkipRoot(path: GuestPtr<u16>, end: GuestPtr<GuestPtr<u16>>) -> HResult {
    if path.is_null() || end.is_null() || InPlace(path).is_empty() {
        return HResult::INVALID_ARG;
    }
    let root = cch::skip_root(&InPlace(path));
    end.write(place(path, root.ok()));
    HResult(root.err().unwrap_or(hr::S_OK))
}

/// `BOOL PathCchIsRoot(PCWSTR pszPath)`
#[unsafe(no_mangle)]
pub extern "system" fn PathCchIsRoot(path: GuestPtr<u16>) -> u32 {
    (!path.is_null() && cch::is_root(&InPlace(path))).into()
}

/// `HRESULT PathCchAddBackslash(PWSTR pszPath, size_t cchPath)`
#[unsafe(no_mangle)]
pub extern "system" fn PathCchAddBackslash(path: GuestPtr<u16>, size: usize) -> HResult {
    of_path(path, |path| cch::add_backslash(path, size))
}

/// The `Ex` form's two answers more: where the path now ends, and the room behind that.
fn with_end(
    path: GuestPtr<u16>,
    end: GuestPtr<GuestPtr<u16>>,
    left: GuestPtr<usize>,
    rule: impl FnOnce(&mut InPlace<u16>) -> (u32, Option<usize>, usize),
) -> HResult {
    of_path(path, |text| {
        let (answer, at, room) = rule(text);
        if at.is_some() {
            if !end.is_null() {
                end.write(place(path, at));
            }
            if !left.is_null() {
                left.write(room);
            }
        }
        answer
    })
}

/// `HRESULT PathCchAddBackslashEx(PWSTR pszPath, size_t cchPath, PWSTR *ppszEnd,
/// size_t *pcchRemaining)`
#[unsafe(no_mangle)]
pub extern "system" fn PathCchAddBackslashEx(
    path: GuestPtr<u16>,
    size: usize,
    end: GuestPtr<GuestPtr<u16>>,
    left: GuestPtr<usize>,
) -> HResult {
    with_end(path, end, left, |path| cch::add_backslash_ex(path, size))
}

/// `HRESULT PathCchRemoveBackslash(PWSTR pszPath, size_t cchPath)`
#[unsafe(no_mangle)]
pub extern "system" fn PathCchRemoveBackslash(path: GuestPtr<u16>, size: usize) -> HResult {
    of_path(path, |path| cch::remove_backslash(path, size))
}

/// `HRESULT PathCchRemoveBackslashEx(PWSTR pszPath, size_t cchPath, PWSTR *ppszEnd,
/// size_t *pcchRemaining)`
#[unsafe(no_mangle)]
pub extern "system" fn PathCchRemoveBackslashEx(
    path: GuestPtr<u16>,
    size: usize,
    end: GuestPtr<GuestPtr<u16>>,
    left: GuestPtr<usize>,
) -> HResult {
    with_end(path, end, left, |path| cch::remove_backslash_ex(path, size))
}

/// `HRESULT PathCchFindExtension(PCWSTR pszPath, size_t cchPath, PCWSTR *ppszExt)`
#[unsafe(no_mangle)]
pub extern "system" fn PathCchFindExtension(
    path: GuestPtr<u16>,
    size: usize,
    extension: GuestPtr<GuestPtr<u16>>,
) -> HResult {
    if extension.is_null() {
        return HResult::INVALID_ARG;
    }
    if path.is_null() {
        extension.write(path);
        return HResult::INVALID_ARG;
    }
    let (answer, at) = cch::find_extension(&InPlace(path), size);
    extension.write(place(path, at));
    HResult(answer)
}

/// `HRESULT PathCchAddExtension(PWSTR pszPath, size_t cchPath, PCWSTR pszExt)`
#[unsafe(no_mangle)]
pub extern "system" fn PathCchAddExtension(path: GuestPtr<u16>, size: usize, extension: GuestPtr<u16>) -> HResult {
    if extension.is_null() {
        return HResult::INVALID_ARG;
    }
    of_path(path, |path| cch::add_extension(path, size, &InPlace(extension)))
}

/// `HRESULT PathCchRenameExtension(PWSTR pszPath, size_t cchPath, PCWSTR pszExt)`
#[unsafe(no_mangle)]
pub extern "system" fn PathCchRenameExtension(path: GuestPtr<u16>, size: usize, extension: GuestPtr<u16>) -> HResult {
    if extension.is_null() {
        return HResult::INVALID_ARG;
    }
    of_path(path, |path| cch::rename_extension(path, size, &InPlace(extension)))
}

/// `HRESULT PathCchRemoveExtension(PWSTR pszPath, size_t cchPath)`
#[unsafe(no_mangle)]
pub extern "system" fn PathCchRemoveExtension(path: GuestPtr<u16>, size: usize) -> HResult {
    of_path(path, |path| cch::remove_extension(path, size))
}

/// `HRESULT PathCchRemoveFileSpec(PWSTR pszPath, size_t cchPath)`
#[unsafe(no_mangle)]
pub extern "system" fn PathCchRemoveFileSpec(path: GuestPtr<u16>, size: usize) -> HResult {
    of_path(path, |path| cch::remove_file_spec(path, size))
}

/// `HRESULT PathCchStripPrefix(PWSTR pszPath, size_t cchPath)`
#[unsafe(no_mangle)]
pub extern "system" fn PathCchStripPrefix(path: GuestPtr<u16>, size: usize) -> HResult {
    of_path(path, |path| cch::strip_prefix(path, size))
}

/// `HRESULT PathCchStripToRoot(PWSTR pszPath, size_t cchPath)`
#[unsafe(no_mangle)]
pub extern "system" fn PathCchStripToRoot(path: GuestPtr<u16>, size: usize) -> HResult {
    of_path(path, |path| cch::strip_to_root(path, size))
}

/// `rule` writes to `to` what it makes of a copy of `path`, for the two may be one.
fn canonical(
    to: GuestPtr<u16>,
    size: usize,
    path: GuestPtr<u16>,
    rule: impl FnOnce(&mut InPlace<u16>, &[u16]) -> u32,
) -> HResult {
    if to.is_null() || path.is_null() {
        if !to.is_null() && (1..=MAX_CCH).contains(&size) {
            to.write(0);
        }
        return HResult::INVALID_ARG;
    }
    match copy_of(path) {
        Ok(path) => HResult(keeping(path, |path| rule(&mut InPlace(to), path)).1),
        Err(e) => HResult::no_memory(e),
    }
}

/// `HRESULT PathCchCanonicalize(PWSTR pszPathOut, size_t cchPathOut, PCWSTR pszPathIn)`
#[unsafe(no_mangle)]
pub extern "system" fn PathCchCanonicalize(to: GuestPtr<u16>, size: usize, path: GuestPtr<u16>) -> HResult {
    canonical(to, size, path, |to, path| cch::canonicalize_cch(to, size, path))
}

/// `HRESULT PathCchCanonicalizeEx(PWSTR pszPathOut, size_t cchPathOut, PCWSTR pszPathIn,
/// ULONG dwFlags)`
#[unsafe(no_mangle)]
pub extern "system" fn PathCchCanonicalizeEx(
    to: GuestPtr<u16>,
    size: usize,
    path: GuestPtr<u16>,
    flags: u32,
) -> HResult {
    canonical(to, size, path, |to, path| cch::canonicalize_ex(to, size, path, flags))
}

/// A path of two to `to`, the room of `size` units: `rule` has the parts, of which `to` may
/// be one, as copies, and scratch room of the same size where a long path may need it.
fn joined(
    to: GuestPtr<u16>,
    size: usize,
    (a, b): (GuestPtr<u16>, GuestPtr<u16>),
    flags: u32,
    rule: impl FnOnce(&mut InPlace<u16>, Option<&[u16]>, Option<&[u16]>, &mut InPlace<u16>) -> u32,
) -> HResult {
    if to.is_null() || !(1..=MAX_CCH).contains(&size) {
        return HResult::INVALID_ARG;
    }
    let scratch = if flags & cch::flags::ALLOW_LONG_PATHS != 0 { size } else { 0 };
    let parts = copies_of(a, b).and_then(|parts| Ok((parts, zeroed::<u16>(scratch)?)));
    match parts {
        Ok(parts) => {
            let joined = keeping(parts, |((a, b), scratch)| {
                rule(&mut InPlace(to), a.as_deref(), b.as_deref(), &mut InPlace(start_of_mut(scratch)))
            });
            HResult(joined.1)
        }
        Err(e) => HResult::no_memory(e),
    }
}

/// `HRESULT PathCchCombine(PWSTR pszPathOut, size_t cchPathOut, PCWSTR pszPathIn,
/// PCWSTR pszMore)`
#[unsafe(no_mangle)]
pub extern "system" fn PathCchCombine(
    to: GuestPtr<u16>,
    size: usize,
    folder: GuestPtr<u16>,
    more: GuestPtr<u16>,
) -> HResult {
    PathCchCombineEx(to, size, folder, more, 0)
}

/// `HRESULT PathCchCombineEx(PWSTR pszPathOut, size_t cchPathOut, PCWSTR pszPathIn,
/// PCWSTR pszMore, ULONG dwFlags)`
#[unsafe(no_mangle)]
pub extern "system" fn PathCchCombineEx(
    to: GuestPtr<u16>,
    size: usize,
    folder: GuestPtr<u16>,
    more: GuestPtr<u16>,
    flags: u32,
) -> HResult {
    joined(to, size, (folder, more), flags, |to, folder, more, scratch| {
        cch::combine_ex(to, size, folder, more, flags, scratch)
    })
}

/// `HRESULT PathCchAppend(PWSTR pszPath, size_t cchPath, PCWSTR pszMore)`
#[unsafe(no_mangle)]
pub extern "system" fn PathCchAppend(path: GuestPtr<u16>, size: usize, more: GuestPtr<u16>) -> HResult {
    PathCchAppendEx(path, size, more, 0)
}

/// `HRESULT PathCchAppendEx(PWSTR pszPath, size_t cchPath, PCWSTR pszMore, ULONG dwFlags)`
#[unsafe(no_mangle)]
pub extern "system" fn PathCchAppendEx(path: GuestPtr<u16>, size: usize, more: GuestPtr<u16>, flags: u32) -> HResult {
    joined(path, size, (path, more), flags, |to, path, more, scratch| {
        cch::append_ex(to, size, path.unwrap_or(&[]), more, flags, scratch)
    })
}
