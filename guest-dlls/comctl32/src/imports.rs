//! Functions imported from our ntdll.dll, kernelbase.dll, user32.dll and
//! gdi32.dll, through the import libraries guest-build generates from
//! their `exports.def`.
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
    fn RtlAllocateHeap(heap: u64, flags: u32, size: u64) -> u64;
    fn RtlFreeHeap(heap: u64, flags: u32, ptr: u64) -> u8;
    fn RtlAcquireSRWLockExclusive(lock: u64) -> ();
    fn RtlReleaseSRWLockExclusive(lock: u64) -> ();
}

imports! { "minwine_kernelbase", raw_kernelbase;
    fn GetProcessHeap() -> u64;
    fn GetCurrentActCtx(handle: u64) -> u32;
    fn ReleaseActCtx(handle: u64) -> ();
    fn FindActCtxSectionStringW(flags: u32, ext: u64, section: u32, key: u64, data: u64) -> u32;
}

imports! { "minwine_user32", raw_user32;
    fn CreateIconIndirect(info: u64) -> u64;
    fn DrawIconEx(hdc: u64, x: i32, y: i32, icon: u64, cx: i32, cy: i32, step: u32, brush: u64, flags: u32) -> u32;
    fn GetWindowDC(hwnd: u64) -> u64;
    fn ReleaseDC(hwnd: u64, hdc: u64) -> i32;
    fn IsWindow(hwnd: u64) -> u32;
}

imports! { "minwine_gdi32", raw_gdi32;
    fn CreateCompatibleDC(hdc: u64) -> u64;
    fn CreateCompatibleBitmap(hdc: u64, cx: i32, cy: i32) -> u64;
    fn CreateBitmap(cx: i32, cy: i32, planes: u32, bpp: u32, bits: u64) -> u64;
    fn CreateDIBSection(hdc: u64, info: u64, usage: u32, bits: u64, section: u64, offset: u32) -> u64;
    fn DeleteDC(hdc: u64) -> u32;
    fn DeleteObject(object: u64) -> u32;
    fn SelectObject(hdc: u64, object: u64) -> u64;
    fn GetObjectW(object: u64, size: i32, buffer: u64) -> i32;
    fn BitBlt(dst: u64, x: i32, y: i32, cx: i32, cy: i32, src: u64, sx: i32, sy: i32, rop: u32) -> u32;
    fn PatBlt(hdc: u64, x: i32, y: i32, cx: i32, cy: i32, rop: u32) -> u32;
}
