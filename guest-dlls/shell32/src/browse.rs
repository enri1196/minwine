//! `SHBrowseForFolderA/W` (D1145). The dialog is comdlg32's, which has what
//! dialogs are made of and imports this DLL; so it is loaded when it is
//! asked for, and stays loaded.

use nt_types::abi::BrowseInfoW;

use crate::handle::Handle;
use crate::idl::Pidl;
use crate::imports as k;
use crate::ptr::{GuestFn, GuestPtr};
use crate::z;

/// comdlg32's `minwine_browse_for_folder`: the dialog, its strings in the
/// ANSI code page or not.
type BrowseForFolder = extern "system" fn(info: GuestPtr<BrowseInfoW>, ansi: u32) -> Pidl;

/// The dialog for `info`; the ID list chosen, or NULL.
fn browse(info: GuestPtr<BrowseInfoW>, ansi: bool) -> Pidl {
    let comdlg32 = k::LoadLibraryExW(z("comdlg32.dll").ptr(), Handle::NULL, 0);
    if comdlg32.is_null() {
        return Pidl::NULL;
    }
    match k::GetProcAddress(comdlg32, GuestPtr::new(c"minwine_browse_for_folder".as_ptr() as u64)) {
        0 => Pidl::NULL,
        f => GuestFn::<BrowseForFolder>::new(f).call((info, u32::from(ansi))),
    }
}

/// `PIDLIST_ABSOLUTE SHBrowseForFolderW(LPBROWSEINFOW lpbi)`: the folder
/// chosen, the caller's for `ILFree`/`CoTaskMemFree`; NULL when cancelled.
#[unsafe(no_mangle)]
pub extern "system" fn SHBrowseForFolderW(info: GuestPtr<BrowseInfoW>) -> Pidl {
    browse(info, false)
}

/// `PIDLIST_ABSOLUTE SHBrowseForFolderA(LPBROWSEINFOA lpbi)`: the same
/// structure, its strings in the ANSI code page.
#[unsafe(no_mangle)]
pub extern "system" fn SHBrowseForFolderA(info: GuestPtr<BrowseInfoW>) -> Pidl {
    browse(info, true)
}
