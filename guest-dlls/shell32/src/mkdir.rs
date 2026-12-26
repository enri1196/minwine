//! SHCreateDirectoryExW (M10 target program, D776): a directory and its
//! missing parents, as the program's executable creates its folder under Documents.
//!
//! Learn: the path is fully qualified, at most 248 characters with the
//! terminator; a relative path is ERROR_BAD_PATHNAME, a longer one
//! ERROR_FILENAME_EXCED_RANGE, an existing directory ERROR_ALREADY_EXISTS
//! or ERROR_FILE_EXISTS; missing intermediate folders "are created as
//! well". the program's executable treats 0, ERROR_ALREADY_EXISTS and ERROR_CANCELLED
//! as success, so the existing directory's code is CreateDirectoryW's
//! ERROR_ALREADY_EXISTS. Inferred, and observed by m10_witcher_imports's
//! native run: "relative" is PathIsRelativeW's test (no leading backslash
//! and no drive colon); a NULL path is relative; `psa` goes to every
//! directory created; the result is also the thread's last error.
//!
//! Observed (native run 48535403403, D781): a success leaves the last error
//! 0; a relative path is ERROR_BAD_PATHNAME and a NULL path too; parents
//! are found at backslashes only, so a path whose missing parents are
//! separated by forward slashes is ERROR_PATH_NOT_FOUND and nothing is
//! made.
//! minwine shows no UI and every file is visible, so ERROR_CANCELLED
//! never comes.

use crate::handle::Hwnd;
use crate::ptr::{GuestPtr, start_of_mut};
use crate::{imports as k, read_wide, terminated};
use nt_types::abi::SecurityAttributes;
use shell::known::PathBuf;
use shell::text::BACKSLASH;

const ERROR_PATH_NOT_FOUND: u32 = 3;
const ERROR_BAD_PATHNAME: u32 = 161;
const ERROR_FILENAME_EXCED_RANGE: u32 = 206;
const ERROR_ALREADY_EXISTS: u32 = 183;
/// Learn: "maximum length of 248 characters, including the terminating
/// null character".
const MAX_UNITS: usize = 248;
const COLON: u16 = b':' as u16;

fn fail(e: u32) -> i32 {
    k::SetLastError(e);
    e as i32
}

fn done() -> i32 {
    k::SetLastError(0);
    0
}

/// CreateDirectoryW on the first `n` units of `p`: 0 or its error.
fn make(p: &mut PathBuf, n: usize, sa: GuestPtr<SecurityAttributes>) -> u32 {
    let saved = p.u[n];
    p.u[n] = 0;
    let ok = k::CreateDirectoryW(start_of_mut(&mut p.u), sa) != 0;
    p.u[n] = saved;
    if ok { 0 } else { k::GetLastError() }
}

/// The directory `p` and its missing parents: 0 or a Win32 error, an
/// existing one's ERROR_ALREADY_EXISTS among them.
pub(crate) fn make_all(p: &mut PathBuf, sa: GuestPtr<SecurityAttributes>) -> u32 {
    let n = p.len;
    // The directory itself first: done, or there, or a parent missing.
    terminated(p);
    match make(p, n, sa) {
        0 => return 0,
        ERROR_PATH_NOT_FOUND => {}
        e => return e,
    }
    // Each missing parent, from the root down (an existing one answers
    // ERROR_ALREADY_EXISTS), then the directory again.
    let root = shell::cch::skip_root(p).unwrap_or(0);
    for i in root + 1..n {
        if p.u[i] == BACKSLASH {
            if p.u[i - 1] == BACKSLASH {
                continue;
            }
            match make(p, i, sa) {
                0 | ERROR_ALREADY_EXISTS => {}
                e => return e,
            }
        }
    }
    make(p, n, sa)
}

/// `int SHCreateDirectoryExW(HWND hwnd, LPCWSTR pszPath, const
/// SECURITY_ATTRIBUTES *psa)`: ERROR_SUCCESS or a Win32 error code.
#[unsafe(no_mangle)]
pub extern "system" fn SHCreateDirectoryExW(_hwnd: Hwnd, path: GuestPtr<u16>, sa: GuestPtr<SecurityAttributes>) -> i32 {
    let mut p = PathBuf::new();
    if path.is_null() {
        return fail(ERROR_BAD_PATHNAME);
    }
    if !read_wide(path, &mut p) || p.len >= MAX_UNITS {
        return fail(ERROR_FILENAME_EXCED_RANGE);
    }
    let n = p.len;
    if n == 0 || (p.u[0] != BACKSLASH && !(n > 1 && p.u[1] == COLON)) {
        return fail(ERROR_BAD_PATHNAME);
    }
    match make_all(&mut p, sa) {
        0 => done(),
        e => fail(e),
    }
}
