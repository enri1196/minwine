//! Functions imported from our ntdll.dll, kernelbase.dll, gdi32.dll and
//! user32.dll, through the import libraries guest-build generates from their
//! `exports.def`.
//!
//! Each import gets a safe wrapper of the same name, whose arguments and result
//! have the types of what they are (D1356). On a host `cargo check` there is
//! nothing to link, so the wrappers are compiled to a fail-fast there.

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn RtlAllocateHeap(heap: Ptr, flags: u32, size: Ptr) -> Ptr as wide;
    fn RtlFreeHeap(heap: Ptr, flags: u32, ptr: Ptr) -> u8;
    fn RtlMultiByteToUnicodeN(
        dst: (crate::ptr::GuestPtr<u16>), dst_bytes: u32, written: (crate::ptr::GuestPtr<u32>),
        src: (crate::ptr::GuestPtr<u8>), src_bytes: u32
    ) -> u32;
}

guest_common::imports! { "minwine_kernelbase", raw_kernelbase;
    fn CreateFileW(
        name: (crate::ptr::GuestPtr<u16>), access: u32, share: u32, sa: (crate::ptr::GuestPtr<u8>), disposition: u32,
        flags: u32, template: (guest_common::handle::Handle)
    ) -> guest_common::handle::Handle;
    fn WriteFile(
        file: (guest_common::handle::Handle), buffer: (crate::ptr::GuestPtr<u8>), len: u32,
        written: (crate::ptr::GuestPtr<u32>), overlapped: (crate::ptr::GuestPtr<u8>)
    ) -> u32;
    fn ReadFile(
        file: (guest_common::handle::Handle), buffer: (crate::ptr::GuestPtr<u8>), len: u32,
        read: (crate::ptr::GuestPtr<u32>), overlapped: (crate::ptr::GuestPtr<u8>)
    ) -> u32;
    fn GetFileSizeEx(file: (guest_common::handle::Handle), size: (crate::ptr::GuestPtr<u64>)) -> u32;
    fn CloseHandle(handle: (guest_common::handle::Handle)) -> u32;
}

guest_common::imports! { "minwine_gdi32", raw_gdi32;
    fn CreateCompatibleDC(hdc: (crate::handle::HDc)) -> crate::handle::HDc;
    fn DeleteDC(hdc: (crate::handle::HDc)) -> u32;
    fn GetDeviceCaps(hdc: (crate::handle::HDc), index: i32) -> i32;
    fn GetObjectW(
        object: (crate::handle::HBitmap), size: i32, out: (crate::ptr::GuestPtr<nt_types::abi::Bitmap>)
    ) -> i32;
    fn GetDIBits(
        hdc: (crate::handle::HDc), bitmap: (crate::handle::HBitmap), start: u32, lines: u32,
        bits: (crate::ptr::GuestPtr<u8>), info: (crate::ptr::GuestPtr<crate::codec::InfoWithMasks>), usage: u32
    ) -> i32;
    fn CreateDIBSection(
        hdc: (crate::handle::HDc), info: (crate::ptr::GuestPtr<crate::codec::InfoWithMasks>), usage: u32,
        bits: (crate::ptr::GuestPtr<crate::ptr::GuestPtr<u8>>), section: (guest_common::handle::Handle), offset: u32
    ) -> crate::handle::HBitmap;
    fn SelectObject(hdc: (crate::handle::HDc), object: (crate::handle::HBitmap)) -> crate::handle::HBitmap;
    fn DeleteObject(object: (guest_common::handle::Handle)) -> u32;
    fn GetTextFaceW(hdc: (crate::handle::HDc), count: i32, face: (crate::ptr::GuestPtr<u16>)) -> i32;
    fn GetTextMetricsW(
        hdc: (crate::handle::HDc), metrics: (crate::ptr::GuestPtr<nt_types::abi::TextMetricW>)
    ) -> u32;
    fn CreateRectRgn(left: i32, top: i32, right: i32, bottom: i32) -> crate::handle::HRgn;
    fn CreatePolygonRgn(
        points: (crate::ptr::GuestPtr<nt_types::abi::Point>), count: i32, mode: i32
    ) -> crate::handle::HRgn;
    fn CombineRgn(
        to: (crate::handle::HRgn), a: (crate::handle::HRgn), b: (crate::handle::HRgn), mode: i32
    ) -> i32;
    fn OffsetRgn(rgn: (crate::handle::HRgn), x: i32, y: i32) -> i32;
    fn EqualRgn(a: (crate::handle::HRgn), b: (crate::handle::HRgn)) -> u32;
    fn GetRgnBox(rgn: (crate::handle::HRgn), out: (crate::ptr::GuestPtr<nt_types::abi::Rect>)) -> i32;
    fn GetRegionData(rgn: (crate::handle::HRgn), size: u32, data: (crate::ptr::GuestPtr<u8>)) -> u32;
    fn ExtCreateRegion(
        xform: (crate::ptr::GuestPtr<nt_types::abi::XForm>), size: u32, data: (crate::ptr::GuestPtr<u8>)
    ) -> crate::handle::HRgn;
}

guest_common::imports! { "minwine_user32", raw_user32;
    fn GetDC(hwnd: (crate::handle::Hwnd)) -> crate::handle::HDc;
    fn ReleaseDC(hwnd: (crate::handle::Hwnd), hdc: (crate::handle::HDc)) -> i32;
    fn GetIconInfo(icon: (crate::handle::HIcon), info: (crate::ptr::GuestPtr<nt_types::abi::IconInfo>)) -> u32;
}

guest_common::process_heap!(RtlAllocateHeap, RtlFreeHeap);
