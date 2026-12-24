//! Functions imported from our ntdll.dll, kernelbase.dll, user32.dll and
//! gdi32.dll, through the import libraries guest-build generates from their
//! `exports.def`.
//!
//! Each import gets a safe wrapper of the same name: the arguments are
//! integers and guest pointers (numbers). On a host `cargo check` there is
//! nothing to link, so the wrappers are compiled to a fail-fast there.

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn RtlAllocateHeap(heap: Ptr, flags: u32, size: Ptr) -> u64;
    fn RtlFreeHeap(heap: Ptr, flags: u32, ptr: Ptr) -> u8;
}

guest_common::imports! { "minwine_kernelbase", raw_kernelbase;
    fn MultiByteToWideChar(cp: u32, flags: u32, src: Ptr, len: i32, dst: Ptr, dstlen: i32) -> i32;
    fn WideCharToMultiByte(cp: u32, flags: u32, src: Ptr, len: i32, dst: Ptr, dstlen: i32, def: Ptr, used: Ptr) -> i32;
    fn CompareStringOrdinal(a: Ptr, na: i32, b: Ptr, nb: i32, ignore: u32) -> i32;
}

guest_common::imports! { "minwine_user32", raw_user32;
    fn RegisterClassExW(class: Ptr) -> u16;
    fn UnregisterClassW(name: Ptr, instance: Ptr) -> u32;
    fn GetClassInfoExW(instance: Ptr, name: Ptr, class: Ptr) -> u32;
    fn GetClassNameW(hwnd: SPtr, name: Ptr, len: i32) -> i32;
    fn LoadCursorW(instance: Ptr, name: Ptr) -> u64;
    fn CallWindowProcW(prev: Ptr, hwnd: SPtr, msg: u32, wp: Ptr, lp: SPtr) -> u64;
    fn DefWindowProcW(hwnd: SPtr, msg: u32, wp: Ptr, lp: SPtr) -> u64;
    fn SendMessageW(hwnd: SPtr, msg: u32, wp: Ptr, lp: SPtr) -> u64;
    fn GetWindowLongW(hwnd: SPtr, index: i32) -> u32;
    fn SetWindowLongW(hwnd: SPtr, index: i32, value: u32) -> u32;
    fn GetParent(hwnd: SPtr) -> u64;
    fn GetDlgCtrlID(hwnd: SPtr) -> i32;
    fn GetClientRect(hwnd: SPtr, rect: Ptr) -> u32;
    fn GetSysColor(index: i32) -> u32;
    fn GetDC(hwnd: SPtr) -> u64;
    fn ReleaseDC(hwnd: SPtr, hdc: SPtr) -> i32;
    fn GetFocus() -> u64;
    fn ShowScrollBar(hwnd: SPtr, bar: i32, show: u32) -> u32;
    fn IsClipboardFormatAvailable(format: u32) -> u32;
}

// The `LongPtr` forms are exports of the 64-bit user32 only; the 32-bit one's
// `Long` forms move a pointer (D1127).
#[cfg(not(target_arch = "x86"))]
guest_common::imports! { "minwine_user32", raw_user32_long;
    fn GetWindowLongPtrW(hwnd: u64, index: i32) -> u64;
    fn SetWindowLongPtrW(hwnd: u64, index: i32, value: u64) -> u64;
}

#[cfg(target_arch = "x86")]
pub fn GetWindowLongPtrW(hwnd: u64, index: i32) -> u64 {
    u64::from(GetWindowLongW(hwnd, index))
}

#[cfg(target_arch = "x86")]
pub fn SetWindowLongPtrW(hwnd: u64, index: i32, value: u64) -> u64 {
    u64::from(SetWindowLongW(hwnd, index, value as u32))
}

guest_common::imports! { "minwine_gdi32", raw_gdi32;
    fn CreateFontIndirectW(logfont: Ptr) -> u64;
    fn DeleteObject(obj: Ptr) -> u32;
    fn GetObjectW(object: SPtr, size: i32, buffer: Ptr) -> i32;
    fn GetStockObject(index: i32) -> u64;
    fn GetDeviceCaps(hdc: SPtr, index: i32) -> i32;
}

// riched20.dll's ProcessHeap, SecretHeap and HeapBlock over ntdll's heap
// (D682 item 2).
guest_common::process_heap!(RtlAllocateHeap, RtlFreeHeap);
