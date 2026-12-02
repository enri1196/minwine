//! Functions imported from our ntdll.dll, kernelbase.dll, combase.dll and user32.dll, through the import libraries
//! guest-build generates from their `exports.def`.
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
    fn NtQueryKey(key: u64, class: u32, buf: u64, len: u32, result: u64) -> u32;
}

imports! { "minwine_kernelbase", raw_kernelbase;
    fn RegOpenKeyExW(key: u64, sub: u64, options: u32, sam: u32, out: u64) -> u32;
    fn RegCreateKeyExW(key: u64, sub: u64, reserved: u32, class: u64, options: u32, sam: u32, sa: u64, out: u64, disp: u64) -> u32;
    fn RegOpenCurrentUser(sam: u32, out: u64) -> u32;
    fn RegCloseKey(key: u64) -> u32;
    fn RegGetValueW(key: u64, sub: u64, name: u64, flags: u32, ty: u64, data: u64, size: u64) -> u32;
    fn RegSetValueExW(key: u64, name: u64, reserved: u32, ty: u32, data: u64, size: u32) -> u32;
    fn ExpandEnvironmentStringsW(src: u64, dst: u64, size: u32) -> u32;
    fn GetEnvironmentVariableW(name: u64, buf: u64, size: u32) -> u32;
    fn GetFileAttributesW(name: u64) -> u32;
    fn CreateDirectoryW(name: u64, sa: u64) -> u32;
    fn GetWindowsDirectoryW(buf: u64, size: u32) -> u32;
    fn FindFirstFileW(name: u64, data: u64) -> u64;
    fn FindClose(h: u64) -> u32;
    fn GetLastError() -> u32;
    fn SetLastError(e: u32) -> ();
    fn WideCharToMultiByte(cp: u32, flags: u32, src: u64, len: i32, dst: u64, cap: i32, default: u64, used: u64) -> i32;
    fn MultiByteToWideChar(cp: u32, flags: u32, src: u64, len: i32, dst: u64, cap: i32) -> i32;
    fn GlobalLock(mem: u64) -> u64;
    fn GlobalUnlock(mem: u64) -> u32;
    fn GlobalSize(mem: u64) -> u64;
    fn GlobalFree(mem: u64) -> u64;
    fn LocalAlloc(flags: u32, size: u64) -> u64;
    fn LocalFree(mem: u64) -> u64;
}

imports! { "minwine_combase", raw_combase;
    fn CoTaskMemAlloc(size: u64) -> u64;
    fn CoTaskMemFree(p: u64) -> ();
    fn CoGetApartmentType(ty: u64, qualifier: u64) -> u32;
}

imports! { "minwine_user32", raw_user32;
    fn IsWindow(hwnd: u64) -> u32;
    fn GetWindowLongPtrW(hwnd: u64, index: i32) -> u64;
    fn SetWindowLongPtrW(hwnd: u64, index: i32, value: u64) -> u64;
}

// shell32.dll's owners for the blocks it hands out or takes back (D673
// item 1): ID lists, items and strings in COM task memory, the HDROP
// (GlobalFree), and a LocalAlloc scratch.
guest_common::co_task_mem!(CoTaskMemAlloc, CoTaskMemFree);
guest_common::local_mem!(LocalAlloc, LocalFree);
guest_common::global_mem!(free: GlobalFree);
