//! Functions imported from our user32.dll and gdi32.dll, through the
//! import libraries guest-build generates from their `exports.def`.
//!
//! Each import gets a safe wrapper of the same name, whose arguments and result
//! have the types of what they are (D1357). On a host `cargo check` there is
//! nothing to link, so the wrappers are compiled to a fail-fast there.

guest_common::imports! { "minwine_user32", raw_user32;
    fn IsWindow(hwnd: (crate::handle::Hwnd)) -> u32;
    fn GetParent(hwnd: (crate::handle::Hwnd)) -> crate::handle::Hwnd;
    fn GetWindowLongW(hwnd: (crate::handle::Hwnd), index: i32) -> u32;
    fn MapWindowPoints(
        from: (crate::handle::Hwnd), to: (crate::handle::Hwnd), pts: (crate::ptr::GuestPtr<nt_types::abi::Point>),
        count: u32
    ) -> i32;
    fn SendMessageW(
        hwnd: (crate::handle::Hwnd), msg: u32, wp: (guest_common::message::WParam), lp: (guest_common::message::LParam)
    ) -> guest_common::message::LResult;
    fn GetSysColor(index: i32) -> u32;
    fn GetSystemMetrics(index: i32) -> i32;
    fn SystemParametersInfoW(action: u32, wparam: u32, param: (crate::ptr::GuestPtr<u32>), flags: u32) -> u32;
}

guest_common::imports! { "minwine_gdi32", raw_gdi32;
    fn CreateCompatibleDC(hdc: (crate::handle::HDc)) -> crate::handle::HDc;
    fn CreateCompatibleBitmap(hdc: (crate::handle::HDc), cx: i32, cy: i32) -> crate::handle::HBitmap;
    fn CreateDIBSection(
        hdc: (crate::handle::HDc), info: (crate::ptr::GuestPtr<nt_types::abi::BitmapInfo2>), usage: u32,
        bits: (crate::ptr::GuestPtr<crate::ptr::GuestPtr<u8>>), section: (guest_common::handle::Handle), offset: u32
    ) -> crate::handle::HBitmap;
    fn CreateSolidBrush(color: u32) -> crate::handle::HBrush;
    fn DeleteDC(hdc: (crate::handle::HDc)) -> u32;
    fn DeleteObject(object: (crate::handle::HGdiObj)) -> u32;
    fn SelectObject(hdc: (crate::handle::HDc), object: (crate::handle::HGdiObj)) -> crate::handle::HGdiObj;
    fn BitBlt(
        dst: (crate::handle::HDc), x: i32, y: i32, cx: i32, cy: i32, src: (crate::handle::HDc), sx: i32, sy: i32,
        rop: u32
    ) -> u32;
    fn GdiAlphaBlend(
        dst: (crate::handle::HDc), x: i32, y: i32, cx: i32, cy: i32, src: (crate::handle::HDc), sx: i32, sy: i32,
        sw: i32, sh: i32, blend: (crate::buffer::Blend)
    ) -> u32;
    fn SaveDC(hdc: (crate::handle::HDc)) -> i32;
    fn RestoreDC(hdc: (crate::handle::HDc), level: i32) -> u32;
    fn IntersectClipRect(hdc: (crate::handle::HDc), l: i32, t: i32, r: i32, b: i32) -> i32;
    fn ExcludeClipRect(hdc: (crate::handle::HDc), l: i32, t: i32, r: i32, b: i32) -> i32;
    fn OffsetWindowOrgEx(
        hdc: (crate::handle::HDc), x: i32, y: i32, old: (crate::ptr::GuestPtr<nt_types::abi::Point>)
    ) -> u32;
    fn SetViewportOrgEx(
        hdc: (crate::handle::HDc), x: i32, y: i32, old: (crate::ptr::GuestPtr<nt_types::abi::Point>)
    ) -> u32;
}
