//! ShellExecuteA and ShellExecuteW (D789): a target program's SteamStub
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

use core::mem::size_of;

use guest_common::field;
use guest_common::ptr::GuestPtr;

use crate::imports as k;
use nt_types::{Ptr, SPtr};

const SE_ERR_NOASSOC: u64 = 31;
const ERROR_NO_ASSOCIATION: u32 = 1155;

fn no_association() -> u64 {
    k::SetLastError(ERROR_NO_ASSOCIATION);
    SE_ERR_NOASSOC
}

/// `HINSTANCE ShellExecuteW(HWND, LPCWSTR verb, LPCWSTR file, LPCWSTR
/// parameters, LPCWSTR directory, INT show)`.
#[unsafe(no_mangle)]
pub extern "system" fn ShellExecuteW(_hwnd: SPtr, _verb: Ptr, _file: Ptr, _params: Ptr, _dir: Ptr, _show: i32) -> u64 {
    let _hwnd = nt_types::wide_s(_hwnd);
    let _verb = nt_types::wide(_verb);
    let _file = nt_types::wide(_file);
    let _params = nt_types::wide(_params);
    let _dir = nt_types::wide(_dir);
    no_association()
}

/// `HINSTANCE ShellExecuteA(...)`: as ShellExecuteW.
#[unsafe(no_mangle)]
pub extern "system" fn ShellExecuteA(_hwnd: SPtr, _verb: Ptr, _file: Ptr, _params: Ptr, _dir: Ptr, _show: i32) -> u64 {
    let _hwnd = nt_types::wide_s(_hwnd);
    let _verb = nt_types::wide(_verb);
    let _file = nt_types::wide(_file);
    let _params = nt_types::wide(_params);
    let _dir = nt_types::wide(_dir);
    no_association()
}

nt_types::abi_struct! {
    #[layout(size = 112, x86 = 60, no_padding)]
    /// `SHELLEXECUTEINFOW`, as far as `ShellExecuteExW` reads and
    /// writes it: `cbSize` and `hInstApp`.
    #[repr(C)]
    struct ExecuteInfo {
        size: u32 = 0 | 0,
        mask: u32 = 4 | 4,
        hwnd: SPtr = 8 | 8,
        verb: Ptr = 16 | 12,
        file: Ptr = 24 | 16,
        parameters: Ptr = 32 | 20,
        directory: Ptr = 40 | 24,
        show: i32 = 48 | 28,
        pad: [u8; nt_types::pick(4, 0)] = 52 | 32,
        inst_app: Ptr = 56 | 32,
        id_list: Ptr = 64 | 36,
        class: Ptr = 72 | 40,
        key_class: SPtr = 80 | 44,
        hot_key: u32 = 88 | 48,
        pad2: [u8; nt_types::pick(4, 0)] = 92 | 52,
        icon: SPtr = 96 | 52,
        process: SPtr = 104 | 56,
    }
}

/// `sizeof(SHELLEXECUTEINFOW)`.
const EXECUTE_INFO_SIZE: u32 = size_of::<ExecuteInfo>() as u32;
const ERROR_ACCESS_DENIED: u32 = 5;

/// `BOOL ShellExecuteExW(SHELLEXECUTEINFOW *pExecInfo)` (D907): as
/// ShellExecuteW (D789), nothing is associated, so FALSE with
/// `hInstApp` = SE_ERR_NOASSOC and ERROR_NO_ASSOCIATION; `hProcess` is
/// left alone (Learn sets it only when a process starts). A NULL block or a
/// `cbSize` other than the x64 size (112) is ERROR_ACCESS_DENIED
/// (inferred). Partial for the same reason as ShellExecuteW.
#[unsafe(no_mangle)]
pub extern "system" fn ShellExecuteExW(info: Ptr) -> u32 {
    let info = nt_types::wide(info);
    let e = GuestPtr::<ExecuteInfo>::new(info);
    if info == 0 || field!(e, ExecuteInfo.size).read() != EXECUTE_INFO_SIZE {
        k::SetLastError(ERROR_ACCESS_DENIED);
        return 0;
    }
    field!(e, ExecuteInfo.inst_app).write(nt_types::narrow(no_association()));
    0
}
