//! Functions imported from our ntdll.dll, kernelbase.dll, combase.dll and user32.dll, through the
//! import libraries guest-build generates from their `exports.def`.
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

imports! { "minwine_ntdll", raw_ntdll;
    fn RtlAcquireSRWLockExclusive(lock: u64) -> ();
    fn RtlReleaseSRWLockExclusive(lock: u64) -> ();
}

imports! { "minwine_kernelbase", raw_kernelbase;
    fn GlobalFree(h: u64) -> u64;
    fn DeleteFileW(name: u64) -> u32;
    fn TlsAlloc() -> u32;
    fn TlsGetValue(i: u32) -> u64;
    fn TlsSetValue(i: u32, v: u64) -> u32;
    fn GetLastError() -> u32;
    fn SetLastError(e: u32) -> ();
}

imports! { "minwine_combase", raw_combase;
    fn CoInitializeEx(reserved: u64, flags: u32) -> u32;
    fn CoUninitialize() -> ();
    fn CoTaskMemFree(p: u64) -> ();
    fn CoGetApartmentType(ty: u64, qualifier: u64) -> u32;
}

imports! { "minwine_user32", raw_user32;
    fn GetWindowLongPtrW(hwnd: u64, index: i32) -> u64;
    fn GetPropW(hwnd: u64, name: u64) -> u64;
    fn SetPropW(hwnd: u64, name: u64, value: u64) -> u32;
    fn RemovePropW(hwnd: u64, name: u64) -> u64;
}
