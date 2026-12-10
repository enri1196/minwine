//! ShellExecuteA and ShellExecuteW (D789): God of War Ragnarok's SteamStub
//! payload imports ShellExecuteA, and its loader fails the game when the
//! import is missing ('B', ERROR_PROC_NOT_FOUND).
//!
//! Learn: the result is greater than 32 on success, otherwise one of the
//! SE_ERR_ codes; SE_ERR_NOASSOC (31) is "there is no application
//! associated with the given file name extension". minwine's prefix
//! registers no file type, URL protocol or verb handler, so every request
//! is SE_ERR_NOASSOC with the last error ERROR_NO_ASSOCIATION, and nothing
//! is started: no program, no URL, no host handler. Partial: Windows
//! starts an executable for "open" (its own association) and opens what
//! the registry associates.

use crate::imports as k;

const SE_ERR_NOASSOC: u64 = 31;
const ERROR_NO_ASSOCIATION: u32 = 1155;

fn no_association() -> u64 {
    k::SetLastError(ERROR_NO_ASSOCIATION);
    SE_ERR_NOASSOC
}

/// `HINSTANCE ShellExecuteW(HWND, LPCWSTR verb, LPCWSTR file, LPCWSTR
/// parameters, LPCWSTR directory, INT show)`.
#[unsafe(no_mangle)]
pub extern "system" fn ShellExecuteW(_hwnd: u64, _verb: u64, _file: u64, _params: u64, _dir: u64, _show: i32) -> u64 {
    no_association()
}

/// `HINSTANCE ShellExecuteA(...)`: as ShellExecuteW.
#[unsafe(no_mangle)]
pub extern "system" fn ShellExecuteA(_hwnd: u64, _verb: u64, _file: u64, _params: u64, _dir: u64, _show: i32) -> u64 {
    no_association()
}
