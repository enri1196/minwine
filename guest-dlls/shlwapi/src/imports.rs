//! Functions imported from our kernelbase.dll, through the import library
//! guest-build generates from its `exports.def`.
//!
//! Each import gets a safe wrapper of the same name: the arguments are
//! integers and guest pointers (numbers). On a host `cargo check` there is
//! nothing to link, so the wrappers are compiled to a fail-fast there.

guest_common::imports! { "minwine_kernelbase", raw_kernelbase;
    fn GetFileAttributesW(name: Ptr) -> u32;
    fn GetFileAttributesA(name: Ptr) -> u32;
    fn GetLastError() -> u32;
    fn GetVersionExW(info: Ptr) -> u32;
    fn SetLastError(e: u32) -> ();
    fn MultiByteToWideChar(cp: u32, flags: u32, src: Ptr, len: i32, dst: Ptr, dstlen: i32) -> i32;
    fn PathIsUNCW(path: Ptr) -> u32;
    fn PathIsUNCA(path: Ptr) -> u32;
    fn RegOpenKeyExW(key: SPtr, sub: Ptr, options: u32, sam: u32, out: Ptr) -> u32;
    fn RegCloseKey(key: SPtr) -> u32;
    fn RegGetValueW(key: SPtr, sub: Ptr, name: Ptr, flags: u32, ty: Ptr, data: Ptr, size: Ptr) -> u32;
}
