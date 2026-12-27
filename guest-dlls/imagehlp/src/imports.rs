//! Functions imported from our kernelbase.dll, through the import library
//! guest-build generates from its `exports.def`.
//!
//! Each import gets a safe wrapper of the same name: the arguments are
//! integers, handles and guest pointers. On a host `cargo check` there is
//! nothing to link, so the wrappers are compiled to a fail-fast there.

guest_common::imports! { "minwine_kernelbase", raw_kernelbase;
    fn GetFileSizeEx(file: (crate::handle::FileHandle), size: (crate::ptr::GuestPtr<u64>)) -> u32;
    fn ReadFile(
        file: (crate::handle::FileHandle), buffer: (crate::ptr::GuestPtr<u8>), len: u32,
        read: (crate::ptr::GuestPtr<u32>), overlapped: Ptr,
    ) -> u32;
    fn CreateFileMappingW(
        file: (crate::handle::FileHandle), sa: Ptr, protect: u32, size_high: u32, size_low: u32,
        name: (crate::ptr::GuestPtr<u16>),
    ) -> (crate::handle::Handle);
    fn MapViewOfFile(
        section: (crate::handle::Handle), access: u32, offset_high: u32, offset_low: u32, size: Ptr,
    ) -> (crate::ptr::GuestPtr<u8>);
    fn UnmapViewOfFile(view: (crate::ptr::GuestPtr<u8>)) -> u32;
    fn CloseHandle(handle: (crate::handle::Handle)) -> u32;
    fn ReadProcessMemory(
        process: (crate::handle::Handle), from: (crate::ptr::GuestPtr<u8>), to: (crate::ptr::GuestPtr<u8>), size: Ptr,
        read: (crate::ptr::GuestPtr<usize>),
    ) -> u32;
}
