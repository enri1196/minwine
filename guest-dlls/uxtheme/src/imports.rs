//! Functions imported from our user32.dll and gdi32.dll, through the
//! import libraries guest-build generates from their `exports.def`.
//!
//! Each import gets a safe wrapper of the same name: the arguments are
//! integers and guest pointers (numbers). On a host `cargo check` there is
//! nothing to link, so the wrappers are compiled to a fail-fast there.

macro_rules! imports {
    ($lib:literal, $raw:ident; $( fn $name:ident($($arg:ident: $ty:ty),* $(,)?) -> $ret:ty; )*) => {
        #[cfg(windows)]
        mod $raw {
            #[link(name = $lib, kind = "dylib")]
            unsafe extern "system" {
                $( pub fn $name($($arg: $ty),*) -> $ret; )*
            }
        }
        $(
            #[allow(clippy::too_many_arguments, dead_code)]
            pub fn $name($($arg: $ty),*) -> $ret {
                #[cfg(windows)]
                {
                    // SAFETY: an export of our own DLL with this exact
                    // signature (see its source); every argument is a
                    // plain integer or a guest pointer passed through.
                    unsafe { $raw::$name($($arg),*) }
                }
                #[cfg(not(windows))]
                {
                    let _ = ($($arg,)*);
                    guest_common::rt::fail_fast(nt_types::NtStatus::NOT_IMPLEMENTED)
                }
            }
        )*
    };
}

imports! { "minwine_user32", raw_user32;
    fn IsWindow(hwnd: u64) -> u32;
    fn GetParent(hwnd: u64) -> u64;
    fn GetWindowLongW(hwnd: u64, index: i32) -> u32;
    fn GetClientRect(hwnd: u64, rect: u64) -> u32;
    fn MapWindowPoints(from: u64, to: u64, pts: u64, count: u32) -> i32;
    fn SendMessageW(hwnd: u64, msg: u32, wp: u64, lp: u64) -> u64;
}

imports! { "minwine_gdi32", raw_gdi32;
    fn CreateCompatibleDC(hdc: u64) -> u64;
    fn CreateCompatibleBitmap(hdc: u64, cx: i32, cy: i32) -> u64;
    fn CreateDIBSection(hdc: u64, info: u64, usage: u32, bits: u64, section: u64, offset: u32) -> u64;
    fn DeleteDC(hdc: u64) -> u32;
    fn DeleteObject(object: u64) -> u32;
    fn SelectObject(hdc: u64, object: u64) -> u64;
    fn BitBlt(dst: u64, x: i32, y: i32, cx: i32, cy: i32, src: u64, sx: i32, sy: i32, rop: u32) -> u32;
    fn GdiAlphaBlend(dst: u64, x: i32, y: i32, cx: i32, cy: i32, src: u64, sx: i32, sy: i32, sw: i32, sh: i32, blend: u32) -> u32;
    fn SaveDC(hdc: u64) -> i32;
    fn RestoreDC(hdc: u64, level: i32) -> u32;
    fn IntersectClipRect(hdc: u64, l: i32, t: i32, r: i32, b: i32) -> i32;
    fn ExcludeClipRect(hdc: u64, l: i32, t: i32, r: i32, b: i32) -> i32;
    fn OffsetWindowOrgEx(hdc: u64, x: i32, y: i32, old: u64) -> u32;
    fn SetViewportOrgEx(hdc: u64, x: i32, y: i32, old: u64) -> u32;
}
