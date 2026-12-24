//! Functions imported from our kernelbase.dll, through the import library
//! guest-build generates from its `exports.def`.
//!
//! Each import gets a safe wrapper of the same name: the arguments are
//! integers and guest pointers (numbers). On a host `cargo check` there is
//! nothing to link, so the wrappers are compiled to a fail-fast there.

guest_common::imports! { "minwine_kernelbase", raw_kernelbase;
    fn GetFileSizeEx(file: SPtr, size: Ptr) -> u32;
    fn SetFilePointerEx(file: SPtr, distance: i64, new_position: Ptr, method: u32) -> u32;
    fn ReadFile(file: SPtr, buffer: Ptr, len: u32, read: Ptr, overlapped: Ptr) -> u32;
}
