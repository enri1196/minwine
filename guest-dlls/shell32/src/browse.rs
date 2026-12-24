//! `SHBrowseForFolderA/W` (D1145). The dialog is comdlg32's, which has what
//! dialogs are made of and imports this DLL; so it is loaded when it is
//! asked for, and stays loaded.

use guest_common::ptr;
use nt_types::Ptr;

use crate::imports as k;
use crate::z;

/// The dialog for the `BROWSEINFO` at `info`; the ID list chosen, or NULL.
fn browse(info: Ptr, ansi: u32) -> u64 {
    let m = k::LoadLibraryExW(z("comdlg32.dll").ptr(), 0, 0);
    let f = if m == 0 { 0 } else { k::GetProcAddress(m, c"minwine_browse_for_folder".as_ptr() as u64) };
    if f == 0 { 0 } else { ptr::call2(f, nt_types::wide(info), u64::from(ansi)) }
}

/// `PIDLIST_ABSOLUTE SHBrowseForFolderW(LPBROWSEINFOW lpbi)`: the folder
/// chosen, the caller's for `ILFree`/`CoTaskMemFree`; NULL when cancelled.
#[unsafe(no_mangle)]
pub extern "system" fn SHBrowseForFolderW(info: Ptr) -> u64 {
    browse(info, 0)
}

/// `PIDLIST_ABSOLUTE SHBrowseForFolderA(LPBROWSEINFOA lpbi)`: the same
/// structure, its strings in the ANSI code page.
#[unsafe(no_mangle)]
pub extern "system" fn SHBrowseForFolderA(info: Ptr) -> u64 {
    browse(info, 1)
}
