//! Functions imported from our ntdll.dll, kernelbase.dll, user32.dll,
//! gdi32.dll, combase.dll, shell32.dll and winspool.drv, through the import
//! libraries guest-build generates from their `exports.def` (D753 §2).
//!
//! Each import gets a safe wrapper of the same name: the arguments are
//! integers and guest pointers (numbers). On a host `cargo check` there is
//! nothing to link, so the wrappers are compiled to a fail-fast there.

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn RtlAllocateHeap(heap: u64, flags: u32, size: u64) -> u64;
    fn RtlFreeHeap(heap: u64, flags: u32, ptr: u64) -> u8;
    fn RtlRaiseStatus(status: u32) -> ();
}

guest_common::imports! { "minwine_kernelbase", raw_kernelbase;
    fn FindFirstFileW(name: u64, data: u64) -> u64;
    fn FindNextFileW(h: u64, data: u64) -> u32;
    fn FindClose(h: u64) -> u32;
    fn GetFileAttributesW(name: u64) -> u32;
    fn GetCurrentDirectoryW(len: u32, buf: u64) -> u32;
    fn SetCurrentDirectoryW(name: u64) -> u32;
    fn GetLogicalDrives() -> u32;
    fn TlsAlloc() -> u32;
    fn TlsFree(index: u32) -> u32;
    fn TlsGetValue(index: u32) -> u64;
    fn TlsSetValue(index: u32, value: u64) -> u32;
    fn MultiByteToWideChar(cp: u32, flags: u32, src: u64, len: i32, dst: u64, dstlen: i32) -> i32;
    fn WideCharToMultiByte(cp: u32, flags: u32, src: u64, len: i32, dst: u64, dstlen: i32, def: u64, used: u64) -> i32;
}

guest_common::imports! { "minwine_user32", raw_user32;
    fn DialogBoxIndirectParamW(inst: u64, tpl: u64, owner: u64, proc: u64, param: u64) -> i64;
    fn CreateDialogIndirectParamW(inst: u64, tpl: u64, owner: u64, proc: u64, param: u64) -> u64;
    fn EndDialog(hwnd: u64, result: i64) -> u32;
    fn DestroyWindow(hwnd: u64) -> u32;
    fn GetDlgItem(hwnd: u64, id: i32) -> u64;
    fn GetDlgCtrlID(hwnd: u64) -> i32;
    fn SendMessageW(hwnd: u64, msg: u32, wp: u64, lp: u64) -> u64;
    fn PostMessageW(hwnd: u64, msg: u32, wp: u64, lp: u64) -> u32;
    fn SetWindowTextW(hwnd: u64, text: u64) -> u32;
    fn GetWindowTextW(hwnd: u64, buf: u64, len: i32) -> i32;
    fn GetWindowTextLengthW(hwnd: u64) -> i32;
    fn GetWindowLongPtrW(hwnd: u64, index: i32) -> u64;
    fn SetWindowLongPtrW(hwnd: u64, index: i32, value: u64) -> u64;
    fn GetPropW(hwnd: u64, name: u64) -> u64;
    fn SetPropW(hwnd: u64, name: u64, value: u64) -> u32;
    fn RemovePropW(hwnd: u64, name: u64) -> u64;
    fn GetWindowLongW(hwnd: u64, index: i32) -> u32;
    fn SetWindowLongW(hwnd: u64, index: i32, value: u32) -> u32;
    fn MessageBoxW(owner: u64, text: u64, caption: u64, flags: u32) -> i32;
    fn RegisterWindowMessageW(name: u64) -> u32;
    fn InvalidateRect(hwnd: u64, rect: u64, erase: u32) -> u32;
    fn BeginPaint(hwnd: u64, ps: u64) -> u64;
    fn EndPaint(hwnd: u64, ps: u64) -> u32;
    fn FillRect(hdc: u64, rect: u64, brush: u64) -> i32;
    fn FrameRect(hdc: u64, rect: u64, brush: u64) -> i32;
    fn DrawFocusRect(hdc: u64, rect: u64) -> u32;
    fn DrawEdge(hdc: u64, rect: u64, edge: u32, flags: u32) -> u32;
    fn DrawTextW(hdc: u64, text: u64, len: i32, rect: u64, format: u32) -> i32;
    fn GetClientRect(hwnd: u64, rect: u64) -> u32;
    fn GetWindowRect(hwnd: u64, rect: u64) -> u32;
    fn MapWindowPoints(from: u64, to: u64, pts: u64, n: u32) -> i32;
    fn MapDialogRect(hwnd: u64, rect: u64) -> u32;
    fn SetWindowPos(hwnd: u64, after: u64, x: i32, y: i32, cx: i32, cy: i32, flags: u32) -> u32;
    fn ShowWindow(hwnd: u64, cmd: i32) -> u32;
    fn EnableWindow(hwnd: u64, enable: u32) -> u32;
    fn IsWindowEnabled(hwnd: u64) -> u32;
    fn IsWindowVisible(hwnd: u64) -> u32;
    fn IsWindow(hwnd: u64) -> u32;
    fn SetFocus(hwnd: u64) -> u64;
    fn SetCapture(hwnd: u64) -> u64;
    fn ReleaseCapture() -> u32;
    fn GetDC(hwnd: u64) -> u64;
    fn ReleaseDC(hwnd: u64, hdc: u64) -> i32;
    fn GetSysColor(index: i32) -> u32;
    fn GetSysColorBrush(index: i32) -> u64;
    fn GetDpiForSystem() -> u32;
    fn SystemParametersInfoW(action: u32, param: u32, pv: u64, ini: u32) -> u32;
    fn CallWindowProcW(prev: u64, hwnd: u64, msg: u32, wp: u64, lp: u64) -> u64;
    fn GetMessagePos() -> u32;
    fn ScreenToClient(hwnd: u64, pt: u64) -> u32;
}

guest_common::imports! { "minwine_gdi32", raw_gdi32;
    fn EnumFontFamiliesExW(hdc: u64, logfont: u64, proc: u64, param: u64, flags: u32) -> i32;
    fn CreateFontIndirectW(logfont: u64) -> u64;
    fn CreateSolidBrush(color: u32) -> u64;
    fn DeleteObject(obj: u64) -> u32;
    fn SelectObject(hdc: u64, obj: u64) -> u64;
    fn SetTextColor(hdc: u64, color: u32) -> u32;
    fn SetBkMode(hdc: u64, mode: i32) -> i32;
    fn GetDeviceCaps(hdc: u64, index: i32) -> i32;
}

guest_common::imports! { "minwine_combase", raw_combase;
    fn CoTaskMemAlloc(size: u64) -> u64;
    fn CoTaskMemFree(ptr: u64) -> ();
}

guest_common::imports! { "minwine_shell32", raw_shell32;
    fn SHCreateItemFromParsingName(path: u64, bc: u64, riid: u64, out: u64) -> u32;
    fn SHGetFolderPathW(hwnd: u64, csidl: i32, token: u64, flags: u32, path: u64) -> u32;
}

guest_common::imports! { "minwine_winspool", raw_winspool;
    fn GetDefaultPrinterW(buffer: u64, size: u64) -> u32;
    fn EnumPrintersW(flags: u32, name: u64, level: u32, buffer: u64, size: u32, needed: u64, returned: u64) -> u32;
}

guest_common::process_heap!(RtlAllocateHeap, RtlFreeHeap);
guest_common::co_task_mem!(CoTaskMemAlloc, CoTaskMemFree);
