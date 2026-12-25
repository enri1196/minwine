//! Functions imported from our ntdll.dll, kernelbase.dll, user32.dll and
//! gdi32.dll, through the import libraries guest-build generates from
//! their `exports.def`.
//!
//! Each import gets a safe wrapper of the same name: the arguments are
//! integers and guest pointers (numbers). On a host `cargo check` there is
//! nothing to link, so the wrappers are compiled to a fail-fast there.

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn RtlAllocateHeap(heap: Ptr, flags: u32, size: Ptr) -> u64;
    fn RtlFreeHeap(heap: Ptr, flags: u32, ptr: Ptr) -> u8;
    fn RtlAcquireSRWLockExclusive(lock: Ptr) -> ();
    fn RtlReleaseSRWLockExclusive(lock: Ptr) -> ();
}

guest_common::imports! { "minwine_kernelbase", raw_kernelbase;
    fn GetCurrentActCtx(handle: Ptr) -> u32;
    fn ReleaseActCtx(handle: SPtr) -> ();
    fn FindActCtxSectionStringW(flags: u32, ext: Ptr, section: u32, key: Ptr, data: Ptr) -> u32;
    fn GetCurrentThreadId() -> u32;
    fn GetTickCount() -> u32;
    fn CreateFileW(name: Ptr, access: u32, share: u32, sa: Ptr, disposition: u32, flags: u32, template: SPtr) -> u64;
    fn ReadFile(file: SPtr, buffer: Ptr, len: u32, read: Ptr, overlapped: Ptr) -> u32;
    fn GetFileSizeEx(file: SPtr, size: Ptr) -> u32;
    fn CloseHandle(handle: SPtr) -> u32;
    fn FindResourceW(module: Ptr, name: Ptr, ty: Ptr) -> u64;
    fn LoadResource(module: Ptr, res: Ptr) -> u64;
    fn LockResource(data: Ptr) -> u64;
    fn SizeofResource(module: Ptr, res: Ptr) -> u32;
    fn GetModuleFileNameW(module: Ptr, buf: Ptr, len: u32) -> u32;
    fn MultiByteToWideChar(cp: u32, flags: u32, src: Ptr, len: i32, dst: Ptr, dstlen: i32) -> i32;
    fn GetLocaleInfoW(locale: u32, ty: u32, buf: Ptr, len: i32) -> i32;
    fn lstrcmpiW(a: Ptr, b: Ptr) -> i32;
    fn WideCharToMultiByte(cp: u32, flags: u32, src: Ptr, len: i32, dst: Ptr, dstlen: i32, def: Ptr, used: Ptr) -> i32;
}

guest_common::imports! { "minwine_user32", raw_user32;
    fn CreateIconIndirect(info: Ptr) -> u64;
    fn DrawIconEx(hdc: SPtr, x: i32, y: i32, icon: SPtr, cx: i32, cy: i32, step: u32, brush: SPtr, flags: u32) -> u32;
    fn GetWindowDC(hwnd: SPtr) -> u64;
    fn ReleaseDC(hwnd: SPtr, hdc: SPtr) -> i32;
    fn IsWindow(hwnd: SPtr) -> u32;
    fn GetPropW(hwnd: SPtr, name: Ptr) -> u64;
    fn SetPropW(hwnd: SPtr, name: Ptr, data: SPtr) -> u32;
    fn RemovePropW(hwnd: SPtr, name: Ptr) -> u64;
    fn GetWindowLongW(hwnd: SPtr, index: i32) -> u32;
    fn CallWindowProcW(prev: Ptr, hwnd: SPtr, msg: u32, wp: Ptr, lp: SPtr) -> u64;
    fn DefWindowProcW(hwnd: SPtr, msg: u32, wp: Ptr, lp: SPtr) -> u64;
    fn GetWindowThreadProcessId(hwnd: SPtr, pid: Ptr) -> u32;
    fn LoadIconW(module: Ptr, name: Ptr) -> u64;
    fn CopyImage(h: SPtr, ty: u32, cx: i32, cy: i32, flags: u32) -> u64;
    fn CreateIconFromResourceEx(bits: Ptr, size: u32, icon: u32, version: u32, cx: i32, cy: i32, flags: u32) -> u64;
    fn LoadStringW(module: Ptr, id: u32, buf: Ptr, len: i32) -> i32;
    fn DialogBoxIndirectParamW(inst: Ptr, tpl: Ptr, owner: SPtr, proc: Ptr, param: SPtr) -> i64;
    fn EndDialog(hwnd: SPtr, result: SPtr) -> u32;
    fn SendMessageW(hwnd: SPtr, msg: u32, wp: Ptr, lp: SPtr) -> u64;
    fn GetDlgItem(hwnd: SPtr, id: i32) -> u64;
    fn SetWindowPos(hwnd: SPtr, after: SPtr, x: i32, y: i32, cx: i32, cy: i32, flags: u32) -> u32;
    fn GetDC(hwnd: SPtr) -> u64;
    fn DrawTextW(hdc: SPtr, text: Ptr, len: i32, rect: Ptr, format: u32) -> i32;
    fn SystemParametersInfoW(action: u32, param: u32, pv: Ptr, ini: u32) -> u32;
    fn GetDpiForSystem() -> u32;
    fn AdjustWindowRectEx(rect: Ptr, style: u32, menu: u32, ex: u32) -> u32;
    fn GetWindowRect(hwnd: SPtr, rect: Ptr) -> u32;
    fn IsWindowVisible(hwnd: SPtr) -> u32;
    fn EnableWindow(hwnd: SPtr, enable: u32) -> u32;
    fn IsWindowEnabled(hwnd: SPtr) -> u32;
    fn MapDialogRect(hwnd: SPtr, rect: Ptr) -> u32;
    fn SetWindowTextW(hwnd: SPtr, text: Ptr) -> u32;
    fn SetTimer(hwnd: SPtr, id: Ptr, ms: u32, proc: Ptr) -> u64;
    fn KillTimer(hwnd: SPtr, id: Ptr) -> u32;
    fn GetSysColorBrush(index: i32) -> u64;
    fn GetSystemMenu(hwnd: SPtr, revert: u32) -> u64;
    fn EnableMenuItem(menu: SPtr, item: u32, flags: u32) -> u32;
    fn InvalidateRect(hwnd: SPtr, rect: Ptr, erase: u32) -> u32;
    fn RegisterClassExW(class: Ptr) -> u16;
    fn UnregisterClassW(name: Ptr, inst: Ptr) -> u32;
    fn BeginPaint(hwnd: SPtr, ps: Ptr) -> u64;
    fn EndPaint(hwnd: SPtr, ps: Ptr) -> u32;
    fn FillRect(hdc: SPtr, rect: Ptr, brush: SPtr) -> i32;
    fn FrameRect(hdc: SPtr, rect: Ptr, brush: SPtr) -> i32;
    fn DrawEdge(hdc: SPtr, rect: Ptr, edge: u32, flags: u32) -> u32;
    fn DrawFrameControl(hdc: SPtr, rect: Ptr, ty: u32, state: u32) -> u32;
    fn DrawFocusRect(hdc: SPtr, rect: Ptr) -> u32;
    fn GetClientRect(hwnd: SPtr, rect: Ptr) -> u32;
    fn GetParent(hwnd: SPtr) -> u64;
    fn SetParent(hwnd: SPtr, parent: SPtr) -> u64;
    fn GetAncestor(hwnd: SPtr, flags: u32) -> u64;
    fn SetCapture(hwnd: SPtr) -> u64;
    fn ReleaseCapture() -> u32;
    fn GetCapture() -> u64;
    fn TrackMouseEvent(tme: Ptr) -> u32;
    fn ScreenToClient(hwnd: SPtr, pt: Ptr) -> u32;
    fn ClientToScreen(hwnd: SPtr, pt: Ptr) -> u32;
    fn MapWindowPoints(from: SPtr, to: SPtr, pts: Ptr, n: u32) -> i32;
    fn GetCursorPos(pt: Ptr) -> u32;
    fn GetMessagePos() -> u32;
    fn MoveWindow(hwnd: SPtr, x: i32, y: i32, cx: i32, cy: i32, repaint: u32) -> u32;
    fn ShowWindow(hwnd: SPtr, cmd: i32) -> u32;
    fn CreateWindowExW(ex: u32, class: Ptr, name: Ptr, style: u32, x: i32, y: i32, cx: i32, cy: i32, parent: SPtr, menu: SPtr, inst: Ptr, param: Ptr) -> u64;
    fn DestroyWindow(hwnd: SPtr) -> u32;
    fn GetSysColor(index: i32) -> u32;
    fn GetSystemMetrics(index: i32) -> i32;
    fn SetFocus(hwnd: SPtr) -> u64;
    fn GetFocus() -> u64;
    fn GetDoubleClickTime() -> u32;
    fn GetKeyState(key: i32) -> i16;
    fn PostMessageW(hwnd: SPtr, msg: u32, wp: Ptr, lp: SPtr) -> u32;
    fn GetDlgCtrlID(hwnd: SPtr) -> i32;
    fn IsWindowUnicode(hwnd: SPtr) -> u32;
    fn UpdateWindow(hwnd: SPtr) -> u32;
    fn MonitorFromPoint(pt: u64, flags: u32) -> u64;
    fn GetMonitorInfoW(monitor: SPtr, info: Ptr) -> u32;
    fn WindowFromPoint(pt: u64) -> u64;
    fn IsChild(parent: SPtr, hwnd: SPtr) -> u32;
    fn LoadCursorW(inst: Ptr, name: Ptr) -> u64;
    fn SetCursor(cursor: SPtr) -> u64;
    fn GetScrollInfo(hwnd: SPtr, bar: i32, info: Ptr) -> u32;
    fn GetWindow(hwnd: SPtr, cmd: u32) -> u64;
    fn GetClassNameW(hwnd: SPtr, buf: Ptr, len: i32) -> i32;
    fn CreateCaret(hwnd: SPtr, bitmap: SPtr, cx: i32, cy: i32) -> u32;
    fn DestroyCaret() -> u32;
    fn SetCaretPos(x: i32, y: i32) -> u32;
    fn ShowCaret(hwnd: SPtr) -> u32;
    fn GetKeyNameTextW(lparam: i32, buf: Ptr, len: i32) -> i32;
    fn MapVirtualKeyW(code: u32, ty: u32) -> u32;
    fn SetScrollInfo(hwnd: SPtr, bar: i32, info: Ptr, redraw: u32) -> i32;
}

// The `LongPtr` forms are exports of the 64-bit user32 only; the 32-bit one's
// `Long` forms move a pointer (D1127).
#[cfg(not(target_arch = "x86"))]
guest_common::imports! { "minwine_user32", raw_user32_long;
    fn GetWindowLongPtrW(hwnd: u64, index: i32) -> u64;
    fn SetWindowLongPtrW(hwnd: u64, index: i32, value: u64) -> u64;
}

#[cfg(target_arch = "x86")]
guest_common::imports! { "minwine_user32", raw_user32_long;
    fn SetWindowLongW(hwnd: SPtr, index: i32, value: u32) -> u32;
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
    fn CreateCompatibleDC(hdc: SPtr) -> u64;
    fn CreateCompatibleBitmap(hdc: SPtr, cx: i32, cy: i32) -> u64;
    fn CreateBitmap(cx: i32, cy: i32, planes: u32, bpp: u32, bits: Ptr) -> u64;
    fn CreateDIBSection(hdc: SPtr, info: Ptr, usage: u32, bits: Ptr, section: SPtr, offset: u32) -> u64;
    fn DeleteDC(hdc: SPtr) -> u32;
    fn DeleteObject(object: Ptr) -> u32;
    fn SelectObject(hdc: SPtr, object: Ptr) -> u64;
    fn GetObjectW(object: SPtr, size: i32, buffer: Ptr) -> i32;
    fn BitBlt(dst: SPtr, x: i32, y: i32, cx: i32, cy: i32, src: SPtr, sx: i32, sy: i32, rop: u32) -> u32;
    fn PatBlt(hdc: SPtr, x: i32, y: i32, cx: i32, cy: i32, rop: u32) -> u32;
    fn CreateFontIndirectW(lf: Ptr) -> u64;
    fn GetTextMetricsW(hdc: SPtr, tm: Ptr) -> u32;
    fn GetTextExtentPoint32W(hdc: SPtr, text: Ptr, len: i32, size: Ptr) -> u32;
    fn SetTextColor(hdc: SPtr, color: u32) -> u32;
    fn SetBkMode(hdc: SPtr, mode: i32) -> i32;
    fn SetBkColor(hdc: SPtr, color: u32) -> u32;
    fn GetStockObject(index: i32) -> u64;
    fn CreateSolidBrush(color: u32) -> u64;
    fn CreatePen(style: i32, width: i32, color: u32) -> u64;
    fn MoveToEx(hdc: SPtr, x: i32, y: i32, pt: Ptr) -> u32;
    fn LineTo(hdc: SPtr, x: i32, y: i32) -> u32;
    fn Polygon(hdc: SPtr, pts: Ptr, n: i32) -> u32;
    fn SaveDC(hdc: SPtr) -> i32;
    fn RestoreDC(hdc: SPtr, saved: i32) -> u32;
    fn IntersectClipRect(hdc: SPtr, l: i32, t: i32, r: i32, b: i32) -> i32;
    fn OffsetWindowOrgEx(hdc: SPtr, x: i32, y: i32, pt: Ptr) -> u32;
    fn CreatePatternBrush(bitmap: SPtr) -> u64;
    fn ExtTextOutW(hdc: SPtr, x: i32, y: i32, options: u32, rect: Ptr, text: Ptr, n: u32, dx: Ptr) -> u32;
}

// comctl32.dll's ProcessHeap, SecretHeap and HeapBlock over ntdll's heap
// (D682 item 2).
guest_common::process_heap!(RtlAllocateHeap, RtlFreeHeap);
