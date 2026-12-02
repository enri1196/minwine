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
    fn GetCurrentThreadId() -> u32;
    fn GetTickCount() -> u32;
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
    fn RegisterClassExW(class: u64) -> u16;
    fn CreateWindowExW(ex: u32, class: u64, title: u64, style: u32, x: i32, y: i32, cx: i32, cy: i32, parent: u64, menu: u64, instance: u64, param: u64) -> u64;
    fn DestroyWindow(hwnd: u64) -> u32;
    fn DefWindowProcW(hwnd: u64, msg: u32, wp: u64, lp: u64) -> u64;
    fn SetCapture(hwnd: u64) -> u64;
    fn ReleaseCapture() -> u32;
    fn PeekMessageW(msg: u64, hwnd: u64, min: u32, max: u32, remove: u32) -> u32;
    fn MsgWaitForMultipleObjects(count: u32, handles: u64, all: u32, ms: u32, mask: u32) -> u32;
    fn GetKeyState(vk: i32) -> i16;
    fn GetCursorPos(pt: u64) -> u32;
    fn TranslateMessage(msg: u64) -> u32;
    fn DispatchMessageW(msg: u64) -> u64;
    fn PostQuitMessage(code: i32) -> ();
    fn WindowFromPoint(pt: u64) -> u64;
    fn GetAncestor(hwnd: u64, flags: u32) -> u64;
    fn GetDesktopWindow() -> u64;
    fn GetWindowThreadProcessId(hwnd: u64, pid: u64) -> u32;
    fn RegisterClipboardFormatW(name: u64) -> u32;
}

guest_common::global_mem!(free: GlobalFree);
guest_common::co_task_mem!(free: CoTaskMemFree);
