//! Functions imported from our ntdll.dll, kernelbase.dll, user32.dll and
//! gdi32.dll, through the import libraries guest-build generates from their
//! `exports.def`.
//!
//! Each import gets a safe wrapper of the same name, whose arguments and result
//! have the types of what they are (D1355). On a host `cargo check` there is
//! nothing to link, so the wrappers are compiled to a fail-fast there.

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn RtlAllocateHeap(heap: Ptr, flags: u32, size: Ptr) -> Ptr as wide;
    fn RtlFreeHeap(heap: Ptr, flags: u32, ptr: Ptr) -> u8;
}

guest_common::imports! { "minwine_kernelbase", raw_kernelbase;
    fn MultiByteToWideChar(
        cp: u32, flags: u32, src: (crate::ptr::GuestPtr<u8>), len: i32, dst: (crate::ptr::GuestPtr<u16>), dstlen: i32
    ) -> i32;
    fn WideCharToMultiByte(
        cp: u32, flags: u32, src: (crate::ptr::GuestPtr<u16>), len: i32, dst: (crate::ptr::GuestPtr<u8>), dstlen: i32,
        def: (crate::ptr::GuestPtr<u8>), used: (crate::ptr::GuestPtr<u32>)
    ) -> i32;
    fn CompareStringOrdinal(
        a: (crate::ptr::GuestPtr<u16>), na: i32, b: (crate::ptr::GuestPtr<u16>), nb: i32, ignore: u32
    ) -> i32;
}

guest_common::imports! { "minwine_user32", raw_user32;
    fn RegisterClassExW(class: (crate::ptr::GuestPtr<nt_types::abi::WndClassExW>)) -> u16;
    fn UnregisterClassW(name: (crate::ptr::GuestPtr<u16>), instance: (crate::handle::HModule)) -> u32;
    fn GetClassInfoExW(
        instance: (crate::handle::HModule), name: (crate::ptr::GuestPtr<u16>),
        class: (crate::ptr::GuestPtr<nt_types::abi::WndClassExW>)
    ) -> u32;
    fn GetClassNameW(hwnd: (crate::handle::Hwnd), name: (crate::ptr::GuestPtr<u16>), len: i32) -> i32;
    fn LoadCursorW(instance: (crate::handle::HModule), name: (crate::ptr::GuestPtr<u16>)) -> crate::handle::HCursor;
    fn CallWindowProcW(
        prev: (crate::message::WndProc), hwnd: (crate::handle::Hwnd), msg: u32, wp: (guest_common::message::WParam),
        lp: (guest_common::message::LParam)
    ) -> guest_common::message::LResult;
    fn DefWindowProcW(
        hwnd: (crate::handle::Hwnd), msg: u32, wp: (guest_common::message::WParam), lp: (guest_common::message::LParam)
    ) -> guest_common::message::LResult;
    fn SendMessageW(
        hwnd: (crate::handle::Hwnd), msg: u32, wp: (guest_common::message::WParam), lp: (guest_common::message::LParam)
    ) -> guest_common::message::LResult;
    fn GetWindowLongW(hwnd: (crate::handle::Hwnd), index: i32) -> u32;
    fn SetWindowLongW(hwnd: (crate::handle::Hwnd), index: i32, value: u32) -> u32;
    fn GetParent(hwnd: (crate::handle::Hwnd)) -> crate::handle::Hwnd;
    fn GetDlgCtrlID(hwnd: (crate::handle::Hwnd)) -> i32;
    fn GetClientRect(hwnd: (crate::handle::Hwnd), rect: (crate::ptr::GuestPtr<nt_types::abi::Rect>)) -> u32;
    fn GetSysColor(index: i32) -> u32;
    fn GetDC(hwnd: (crate::handle::Hwnd)) -> crate::handle::HDc;
    fn ReleaseDC(hwnd: (crate::handle::Hwnd), hdc: (crate::handle::HDc)) -> i32;
    fn GetFocus() -> crate::handle::Hwnd;
    fn ShowScrollBar(hwnd: (crate::handle::Hwnd), bar: i32, show: u32) -> u32;
    fn IsClipboardFormatAvailable(format: u32) -> u32;
}

// The `LongPtr` forms are exports of the 64-bit user32 only; the 32-bit one's
// `Long` forms move a pointer (D1127).
#[cfg(not(target_arch = "x86"))]
guest_common::imports! { "minwine_user32", raw_user32_long;
    fn GetWindowLongPtrW(hwnd: (crate::handle::Hwnd), index: i32) -> SPtr as wide_s;
    fn SetWindowLongPtrW(hwnd: (crate::handle::Hwnd), index: i32, value: u64) -> SPtr as wide_s;
}

#[cfg(target_arch = "x86")]
pub fn GetWindowLongPtrW(hwnd: crate::handle::Hwnd, index: i32) -> u64 {
    u64::from(GetWindowLongW(hwnd, index))
}

#[cfg(target_arch = "x86")]
pub fn SetWindowLongPtrW(hwnd: crate::handle::Hwnd, index: i32, value: u64) -> u64 {
    u64::from(SetWindowLongW(hwnd, index, value as u32))
}

guest_common::imports! { "minwine_gdi32", raw_gdi32;
    fn CreateFontIndirectW(lf: (crate::ptr::GuestPtr<nt_types::abi::LogFontW>)) -> crate::handle::HFont;
    fn DeleteObject(object: (crate::handle::HGdiObj)) -> u32;
    fn GetObjectW(object: (crate::handle::HGdiObj), size: i32, buffer: (crate::ptr::GuestPtr<u8>)) -> i32;
    fn GetStockObject(index: i32) -> crate::handle::HGdiObj;
    fn GetDeviceCaps(hdc: (crate::handle::HDc), index: i32) -> i32;
}

// riched20.dll's ProcessHeap, SecretHeap and HeapBlock over ntdll's heap
// (D682 item 2).
guest_common::process_heap!(RtlAllocateHeap, RtlFreeHeap);
