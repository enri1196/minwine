//! Functions imported from our shell32.dll, through the import library
//! guest-build generates from its `exports.def`: the entries jump through
//! them.

guest_common::imports! { "minwine_shell32", raw_shell32;
    fn SHGetFolderPathA(hwnd: SPtr, csidl: i32, token: SPtr, flags: u32, path: Ptr) -> u32;
    fn SHGetFolderPathW(hwnd: SPtr, csidl: i32, token: SPtr, flags: u32, path: Ptr) -> u32;
}
