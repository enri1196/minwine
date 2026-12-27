//! Functions imported from our shell32.dll, through the import library
//! guest-build generates from its `exports.def`: the entries jump through
//! them.

guest_common::imports! { "minwine_shell32", raw_shell32;
    fn SHGetFolderPathA(
        hwnd: (crate::hwnd::Hwnd), csidl: i32, token: (crate::handle::Handle), flags: u32,
        path: (crate::ptr::GuestPtr<u8>),
    ) -> u32;
    fn SHGetFolderPathW(
        hwnd: (crate::hwnd::Hwnd), csidl: i32, token: (crate::handle::Handle), flags: u32,
        path: (crate::ptr::GuestPtr<u16>),
    ) -> u32;
}
