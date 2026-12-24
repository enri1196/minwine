//! Functions imported from our user32.dll and gdi32.dll, through the
//! import libraries guest-build generates from their `exports.def`.
//!
//! Each import gets a safe wrapper of the same name: the arguments are
//! integers and guest pointers (numbers). On a host `cargo check` there is
//! nothing to link, so the wrappers are compiled to a fail-fast there.

guest_common::imports! { "minwine_user32", raw_user32;
    fn IsWindow(hwnd: SPtr) -> u32;
    fn GetParent(hwnd: SPtr) -> u64;
    fn GetWindowLongW(hwnd: SPtr, index: i32) -> u32;
    fn GetClientRect(hwnd: SPtr, rect: Ptr) -> u32;
    fn MapWindowPoints(from: SPtr, to: SPtr, pts: Ptr, count: u32) -> i32;
    fn SendMessageW(hwnd: SPtr, msg: u32, wp: Ptr, lp: SPtr) -> u64;
    fn GetSysColor(index: i32) -> u32;
    fn GetSystemMetrics(index: i32) -> i32;
    fn SystemParametersInfoW(action: u32, wparam: u32, param: Ptr, flags: u32) -> u32;
}

guest_common::imports! { "minwine_gdi32", raw_gdi32;
    fn CreateCompatibleDC(hdc: SPtr) -> u64;
    fn CreateCompatibleBitmap(hdc: SPtr, cx: i32, cy: i32) -> u64;
    fn CreateDIBSection(hdc: SPtr, info: Ptr, usage: u32, bits: Ptr, section: SPtr, offset: u32) -> u64;
    fn CreateSolidBrush(color: u32) -> u64;
    fn DeleteDC(hdc: SPtr) -> u32;
    fn DeleteObject(object: Ptr) -> u32;
    fn SelectObject(hdc: SPtr, object: Ptr) -> u64;
    fn BitBlt(dst: SPtr, x: i32, y: i32, cx: i32, cy: i32, src: SPtr, sx: i32, sy: i32, rop: u32) -> u32;
    fn GdiAlphaBlend(dst: SPtr, x: i32, y: i32, cx: i32, cy: i32, src: SPtr, sx: i32, sy: i32, sw: i32, sh: i32, blend: u32) -> u32;
    fn SaveDC(hdc: SPtr) -> i32;
    fn RestoreDC(hdc: SPtr, level: i32) -> u32;
    fn IntersectClipRect(hdc: SPtr, l: i32, t: i32, r: i32, b: i32) -> i32;
    fn ExcludeClipRect(hdc: SPtr, l: i32, t: i32, r: i32, b: i32) -> i32;
    fn OffsetWindowOrgEx(hdc: SPtr, x: i32, y: i32, old: Ptr) -> u32;
    fn SetViewportOrgEx(hdc: SPtr, x: i32, y: i32, old: Ptr) -> u32;
}
