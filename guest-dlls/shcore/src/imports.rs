//! Functions imported from our kernelbase.dll, through the import library
//! guest-build generates from its `exports.def` (D435).
//!
//! Each import gets a safe wrapper of the same name: the arguments are
//! integers and guest pointers (numbers). On a host `cargo check` there is
//! nothing to link, so the wrappers are compiled to a fail-fast there.

guest_common::imports! { "minwine_kernelbase", raw_kernelbase;
    fn LocalAlloc(flags: u32, size: u64) -> u64;
    fn LocalFree(mem: u64) -> u64;
    fn GetModuleFileNameW(module: u64, buf: u64, size: u32) -> u32;
    fn SetLastError(e: u32) -> ();
}

// shcore.dll's LocalBlock for the blocks it hands out (D673 item 1).
guest_common::local_mem!(LocalAlloc, LocalFree);
