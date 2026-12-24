//! Functions imported from our ntdll.dll, kernelbase.dll, combase.dll and user32.dll, through the
//! import libraries guest-build generates from their `exports.def`.
//!
//! Each import gets a safe wrapper of the same name: the arguments are
//! integers and guest pointers (numbers). On a host `cargo check` there is
//! nothing to link, so the wrappers are compiled to a fail-fast there.

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn RtlAcquireSRWLockExclusive(lock: Ptr) -> ();
    fn RtlReleaseSRWLockExclusive(lock: Ptr) -> ();
}

guest_common::imports! { "minwine_kernelbase", raw_kernelbase;
    fn GlobalFree(h: Ptr) -> u64;
    fn DeleteFileW(name: Ptr) -> u32;
    fn TlsAlloc() -> u32;
    fn TlsGetValue(i: u32) -> u64;
    fn TlsSetValue(i: u32, v: Ptr) -> u32;
    fn GetLastError() -> u32;
    fn SetLastError(e: u32) -> ();
    fn GetCurrentThreadId() -> u32;
    fn GetTickCount() -> u32;
}

guest_common::imports! { "minwine_combase", raw_combase;
    fn CoInitializeEx(reserved: Ptr, flags: u32) -> u32;
    fn CoUninitialize() -> ();
    fn CoTaskMemFree(p: Ptr) -> ();
    fn CoGetApartmentType(ty: Ptr, qualifier: Ptr) -> u32;
}

guest_common::imports! { "minwine_user32", raw_user32;
    fn GetPropW(hwnd: SPtr, name: Ptr) -> u64;
    fn SetPropW(hwnd: SPtr, name: Ptr, value: SPtr) -> u32;
    fn RemovePropW(hwnd: SPtr, name: Ptr) -> u64;
    fn RegisterClassExW(class: Ptr) -> u16;
    fn CreateWindowExW(ex: u32, class: Ptr, title: Ptr, style: u32, x: i32, y: i32, cx: i32, cy: i32, parent: SPtr, menu: SPtr, instance: Ptr, param: Ptr) -> u64;
    fn DestroyWindow(hwnd: SPtr) -> u32;
    fn DefWindowProcW(hwnd: SPtr, msg: u32, wp: Ptr, lp: SPtr) -> u64;
    fn SetCapture(hwnd: SPtr) -> u64;
    fn ReleaseCapture() -> u32;
    fn PeekMessageW(msg: Ptr, hwnd: SPtr, min: u32, max: u32, remove: u32) -> u32;
    fn MsgWaitForMultipleObjects(count: u32, handles: Ptr, all: u32, ms: u32, mask: u32) -> u32;
    fn GetKeyState(vk: i32) -> i16;
    fn GetCursorPos(pt: Ptr) -> u32;
    fn TranslateMessage(msg: Ptr) -> u32;
    fn DispatchMessageW(msg: Ptr) -> u64;
    fn PostQuitMessage(code: i32) -> ();
    fn WindowFromPoint(pt: u64) -> u64;
    fn GetAncestor(hwnd: SPtr, flags: u32) -> u64;
    fn GetDesktopWindow() -> u64;
    fn GetWindowThreadProcessId(hwnd: SPtr, pid: Ptr) -> u32;
}

// The `LongPtr` forms are exports of the 64-bit user32 only; the 32-bit one's
// `Long` forms move a pointer (D1127).
#[cfg(not(target_arch = "x86"))]
guest_common::imports! { "minwine_user32", raw_user32_long;
    fn GetWindowLongPtrW(hwnd: u64, index: i32) -> u64;
}

#[cfg(target_arch = "x86")]
guest_common::imports! { "minwine_user32", raw_user32_long;
    fn GetWindowLongW(hwnd: SPtr, index: i32) -> u32;
}

#[cfg(target_arch = "x86")]
pub fn GetWindowLongPtrW(hwnd: u64, index: i32) -> u64 {
    u64::from(GetWindowLongW(hwnd, index))
}

guest_common::global_mem!(free: GlobalFree);
guest_common::co_task_mem!(free: CoTaskMemFree);
