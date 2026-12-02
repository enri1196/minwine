//! Functions imported from our kernelbase.dll, through the import library
//! guest-build generates from its `exports.def` (D435).
//!
//! Each import gets a safe wrapper of the same name: the arguments are
//! integers and guest pointers (numbers). On a host `cargo check` there is
//! nothing to link, so the wrappers are compiled to a fail-fast there.

macro_rules! imports {
    ($lib:literal, $raw:ident; $( fn $name:ident($($arg:ident: $ty:ty),* $(,)?) -> $ret:ty; )*) => {
        #[cfg(windows)]
        mod $raw {
            #[link(name = $lib, kind = "dylib")]
            unsafe extern "system" {
                $( pub fn $name($($arg: $ty),*) -> $ret; )*
            }
        }
        $(
            #[allow(clippy::too_many_arguments, dead_code)]
            pub fn $name($($arg: $ty),*) -> $ret {
                #[cfg(windows)]
                {
                    // SAFETY: an export of our own DLL with this exact
                    // signature (see its source); every argument is a
                    // plain integer or a guest pointer passed through.
                    unsafe { $raw::$name($($arg),*) }
                }
                #[cfg(not(windows))]
                {
                    let _ = ($($arg,)*);
                    guest_common::rt::fail_fast(nt_types::NtStatus::NOT_IMPLEMENTED)
                }
            }
        )*
    };
}

imports! { "minwine_kernelbase", raw_kernelbase;
    fn LocalAlloc(flags: u32, size: u64) -> u64;
    fn LocalFree(mem: u64) -> u64;
    fn GetModuleFileNameW(module: u64, buf: u64, size: u32) -> u32;
    fn SetLastError(e: u32) -> ();
}

// shcore.dll's LocalBlock for the blocks it hands out (D673 item 1).
guest_common::local_mem!(LocalAlloc, LocalFree);
