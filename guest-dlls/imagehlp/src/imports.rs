//! Functions imported from our kernelbase.dll, through the import library
//! guest-build generates from its `exports.def`.
//!
//! Each import gets a safe wrapper of the same name: the arguments are
//! integers and guest pointers (numbers). On a host `cargo check` there is
//! nothing to link, so the wrappers are compiled to a fail-fast there.

guest_common::imports! { "minwine_kernelbase", raw_kernelbase;
    fn GetFileSizeEx(file: u64, size: u64) -> u32;
    fn SetFilePointerEx(file: u64, distance: i64, new_position: u64, method: u32) -> u32;
    fn ReadFile(file: u64, buffer: u64, len: u32, read: u64, overlapped: u64) -> u32;
}
