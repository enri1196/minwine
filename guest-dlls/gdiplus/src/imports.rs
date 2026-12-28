//! Functions imported from our ntdll.dll, kernelbase.dll and gdi32.dll,
//! through the import libraries guest-build generates from their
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
}

guest_common::process_heap!(RtlAllocateHeap, RtlFreeHeap);
