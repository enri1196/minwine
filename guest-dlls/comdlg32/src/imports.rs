//! Functions imported from our ntdll.dll, kernelbase.dll, user32.dll,
//! gdi32.dll, combase.dll, shell32.dll and winspool.drv, through the import
//! libraries guest-build generates from their `exports.def` (D753 §2).
//!
//! Each import gets a safe wrapper of the same name: the arguments are
//! integers and guest pointers (numbers). On a host `cargo check` there is
//! nothing to link, so the wrappers are compiled to a fail-fast there.

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn RtlAllocateHeap(heap: Ptr, flags: u32, size: Ptr) -> u64;
    fn RtlFreeHeap(heap: Ptr, flags: u32, ptr: Ptr) -> u8;
    fn RtlRaiseStatus(status: u32) -> ();
}

guest_common::imports! { "minwine_kernelbase", raw_kernelbase;
    fn FindFirstFileW(name: Ptr, data: Ptr) -> u64;
    fn FindNextFileW(h: SPtr, data: Ptr) -> u32;
    fn FindClose(h: SPtr) -> u32;
    fn GetFileAttributesW(name: Ptr) -> u32;
    fn CreateDirectoryW(name: Ptr, security: Ptr) -> u32;
    fn LoadLibraryExW(name: Ptr, file: SPtr, flags: u32) -> u64;
    fn GetProcAddress(module: Ptr, name: Ptr) -> u64;
    fn GetCurrentDirectoryW(len: u32, buf: Ptr) -> u32;
    fn SetCurrentDirectoryW(name: Ptr) -> u32;
    fn GetLogicalDrives() -> u32;
    fn TlsAlloc() -> u32;
    fn TlsFree(index: u32) -> u32;
    fn TlsGetValue(index: u32) -> u64;
    fn TlsSetValue(index: u32, value: Ptr) -> u32;
    fn MultiByteToWideChar(cp: u32, flags: u32, src: Ptr, len: i32, dst: Ptr, dstlen: i32) -> i32;
    fn WideCharToMultiByte(cp: u32, flags: u32, src: Ptr, len: i32, dst: Ptr, dstlen: i32, def: Ptr, used: Ptr) -> i32;
}

guest_common::imports! { "minwine_user32", raw_user32;
    fn DialogBoxIndirectParamW(inst: Ptr, tpl: Ptr, owner: SPtr, proc: Ptr, param: SPtr) -> i64;
    fn CreateDialogIndirectParamW(inst: Ptr, tpl: Ptr, owner: SPtr, proc: Ptr, param: SPtr) -> u64;
    fn EndDialog(hwnd: SPtr, result: SPtr) -> u32;
    fn DestroyWindow(hwnd: SPtr) -> u32;
    fn GetDlgItem(hwnd: SPtr, id: i32) -> u64;
    fn GetDlgCtrlID(hwnd: SPtr) -> i32;
    fn SendMessageW(hwnd: SPtr, msg: u32, wp: Ptr, lp: SPtr) -> u64;
    fn PostMessageW(hwnd: SPtr, msg: u32, wp: Ptr, lp: SPtr) -> u32;
    fn SetWindowTextW(hwnd: SPtr, text: Ptr) -> u32;
    fn GetWindowTextW(hwnd: SPtr, buf: Ptr, len: i32) -> i32;
    fn GetWindowTextLengthW(hwnd: SPtr) -> i32;
    fn GetPropW(hwnd: SPtr, name: Ptr) -> u64;
    fn SetPropW(hwnd: SPtr, name: Ptr, value: SPtr) -> u32;
    fn RemovePropW(hwnd: SPtr, name: Ptr) -> u64;
    fn GetWindowLongW(hwnd: SPtr, index: i32) -> u32;
    fn SetWindowLongW(hwnd: SPtr, index: i32, value: u32) -> u32;
    fn MessageBoxW(owner: SPtr, text: Ptr, caption: Ptr, flags: u32) -> i32;
    fn RegisterWindowMessageW(name: Ptr) -> u32;
    fn InvalidateRect(hwnd: SPtr, rect: Ptr, erase: u32) -> u32;
    fn BeginPaint(hwnd: SPtr, ps: Ptr) -> u64;
    fn EndPaint(hwnd: SPtr, ps: Ptr) -> u32;
    fn FillRect(hdc: SPtr, rect: Ptr, brush: SPtr) -> i32;
    fn FrameRect(hdc: SPtr, rect: Ptr, brush: SPtr) -> i32;
    fn DrawFocusRect(hdc: SPtr, rect: Ptr) -> u32;
    fn DrawEdge(hdc: SPtr, rect: Ptr, edge: u32, flags: u32) -> u32;
    fn DrawTextW(hdc: SPtr, text: Ptr, len: i32, rect: Ptr, format: u32) -> i32;
    fn GetClientRect(hwnd: SPtr, rect: Ptr) -> u32;
    fn GetWindowRect(hwnd: SPtr, rect: Ptr) -> u32;
    fn MapWindowPoints(from: SPtr, to: SPtr, pts: Ptr, n: u32) -> i32;
    fn MapDialogRect(hwnd: SPtr, rect: Ptr) -> u32;
    fn SetWindowPos(hwnd: SPtr, after: SPtr, x: i32, y: i32, cx: i32, cy: i32, flags: u32) -> u32;
    fn ShowWindow(hwnd: SPtr, cmd: i32) -> u32;
    fn EnableWindow(hwnd: SPtr, enable: u32) -> u32;
    fn IsWindowEnabled(hwnd: SPtr) -> u32;
    fn IsWindowVisible(hwnd: SPtr) -> u32;
    fn IsWindow(hwnd: SPtr) -> u32;
    fn SetFocus(hwnd: SPtr) -> u64;
    fn SetCapture(hwnd: SPtr) -> u64;
    fn ReleaseCapture() -> u32;
    fn GetDC(hwnd: SPtr) -> u64;
    fn ReleaseDC(hwnd: SPtr, hdc: SPtr) -> i32;
    fn GetSysColor(index: i32) -> u32;
    fn GetSysColorBrush(index: i32) -> u64;
    fn GetDpiForSystem() -> u32;
    fn SystemParametersInfoW(action: u32, param: u32, pv: Ptr, ini: u32) -> u32;
    fn CallWindowProcW(prev: Ptr, hwnd: SPtr, msg: u32, wp: Ptr, lp: SPtr) -> u64;
    fn GetMessagePos() -> u32;
    fn ScreenToClient(hwnd: SPtr, pt: Ptr) -> u32;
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
    fn EnumFontFamiliesExW(hdc: SPtr, logfont: Ptr, proc: Ptr, param: SPtr, flags: u32) -> i32;
    fn CreateFontIndirectW(logfont: Ptr) -> u64;
    fn CreateSolidBrush(color: u32) -> u64;
    fn DeleteObject(obj: Ptr) -> u32;
    fn SelectObject(hdc: SPtr, obj: Ptr) -> u64;
    fn SetTextColor(hdc: SPtr, color: u32) -> u32;
    fn SetBkMode(hdc: SPtr, mode: i32) -> i32;
    fn GetDeviceCaps(hdc: SPtr, index: i32) -> i32;
}

guest_common::imports! { "minwine_combase", raw_combase;
    fn CoTaskMemAlloc(size: Ptr) -> u64;
    fn CoTaskMemFree(ptr: Ptr) -> ();
}

guest_common::imports! { "minwine_shell32", raw_shell32;
    fn SHCreateItemFromParsingName(path: Ptr, bc: Ptr, riid: Ptr, out: Ptr) -> u32;
    fn SHGetFolderPathW(hwnd: SPtr, csidl: i32, token: SPtr, flags: u32, path: Ptr) -> u32;
    fn SHGetFolderLocation(hwnd: SPtr, csidl: i32, token: SPtr, reserved: u32, out: Ptr) -> u32;
    fn SHGetPathFromIDListW(list: Ptr, path: Ptr) -> u32;
    fn ILCreateFromPathW(path: Ptr) -> nt_types::Ptr;
    fn ILGetSize(list: Ptr) -> u32;
    fn ILFree(list: Ptr) -> ();
}

guest_common::imports! { "minwine_winspool", raw_winspool;
    fn GetDefaultPrinterW(buffer: Ptr, size: Ptr) -> u32;
    fn EnumPrintersW(flags: u32, name: Ptr, level: u32, buffer: Ptr, size: u32, needed: Ptr, returned: Ptr) -> u32;
}

guest_common::process_heap!(RtlAllocateHeap, RtlFreeHeap);
guest_common::co_task_mem!(CoTaskMemAlloc, CoTaskMemFree);
