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
    fn GetCurrentActCtx(handle: u64) -> u32;
    fn ReleaseActCtx(handle: u64) -> ();
    fn FindActCtxSectionStringW(flags: u32, ext: u64, section: u32, key: u64, data: u64) -> u32;
    fn GetCurrentThreadId() -> u32;
    fn GetTickCount() -> u32;
    fn CreateFileW(name: u64, access: u32, share: u32, sa: u64, disposition: u32, flags: u32, template: u64) -> u64;
    fn ReadFile(file: u64, buffer: u64, len: u32, read: u64, overlapped: u64) -> u32;
    fn GetFileSizeEx(file: u64, size: u64) -> u32;
    fn CloseHandle(handle: u64) -> u32;
    fn FindResourceW(module: u64, name: u64, ty: u64) -> u64;
    fn LoadResource(module: u64, res: u64) -> u64;
    fn LockResource(data: u64) -> u64;
    fn SizeofResource(module: u64, res: u64) -> u32;
    fn GetModuleFileNameW(module: u64, buf: u64, len: u32) -> u32;
    fn MultiByteToWideChar(cp: u32, flags: u32, src: u64, len: i32, dst: u64, dstlen: i32) -> i32;
    fn WideCharToMultiByte(cp: u32, flags: u32, src: u64, len: i32, dst: u64, dstlen: i32, def: u64, used: u64) -> i32;
}

imports! { "minwine_user32", raw_user32;
    fn CreateIconIndirect(info: u64) -> u64;
    fn DrawIconEx(hdc: u64, x: i32, y: i32, icon: u64, cx: i32, cy: i32, step: u32, brush: u64, flags: u32) -> u32;
    fn GetWindowDC(hwnd: u64) -> u64;
    fn ReleaseDC(hwnd: u64, hdc: u64) -> i32;
    fn IsWindow(hwnd: u64) -> u32;
    fn GetPropW(hwnd: u64, name: u64) -> u64;
    fn SetPropW(hwnd: u64, name: u64, data: u64) -> u32;
    fn RemovePropW(hwnd: u64, name: u64) -> u64;
    fn GetWindowLongPtrW(hwnd: u64, index: i32) -> u64;
    fn SetWindowLongPtrW(hwnd: u64, index: i32, value: u64) -> u64;
    fn GetWindowLongW(hwnd: u64, index: i32) -> u32;
    fn CallWindowProcW(prev: u64, hwnd: u64, msg: u32, wp: u64, lp: u64) -> u64;
    fn DefWindowProcW(hwnd: u64, msg: u32, wp: u64, lp: u64) -> u64;
    fn GetWindowThreadProcessId(hwnd: u64, pid: u64) -> u32;
    fn LoadIconW(module: u64, name: u64) -> u64;
    fn CopyImage(h: u64, ty: u32, cx: i32, cy: i32, flags: u32) -> u64;
    fn CreateIconFromResourceEx(bits: u64, size: u32, icon: u32, version: u32, cx: i32, cy: i32, flags: u32) -> u64;
    fn LoadStringW(module: u64, id: u32, buf: u64, len: i32) -> i32;
    fn DialogBoxIndirectParamW(inst: u64, tpl: u64, owner: u64, proc: u64, param: u64) -> i64;
    fn EndDialog(hwnd: u64, result: i64) -> u32;
    fn SendMessageW(hwnd: u64, msg: u32, wp: u64, lp: u64) -> u64;
    fn GetDlgItem(hwnd: u64, id: i32) -> u64;
    fn SetWindowPos(hwnd: u64, after: u64, x: i32, y: i32, cx: i32, cy: i32, flags: u32) -> u32;
    fn GetDC(hwnd: u64) -> u64;
    fn DrawTextW(hdc: u64, text: u64, len: i32, rect: u64, format: u32) -> i32;
    fn SystemParametersInfoW(action: u32, param: u32, pv: u64, ini: u32) -> u32;
    fn GetDpiForSystem() -> u32;
    fn AdjustWindowRectEx(rect: u64, style: u32, menu: u32, ex: u32) -> u32;
    fn GetWindowRect(hwnd: u64, rect: u64) -> u32;
    fn IsWindowVisible(hwnd: u64) -> u32;
    fn EnableWindow(hwnd: u64, enable: u32) -> u32;
    fn IsWindowEnabled(hwnd: u64) -> u32;
    fn MapDialogRect(hwnd: u64, rect: u64) -> u32;
    fn SetWindowTextW(hwnd: u64, text: u64) -> u32;
    fn SetTimer(hwnd: u64, id: u64, ms: u32, proc: u64) -> u64;
    fn KillTimer(hwnd: u64, id: u64) -> u32;
    fn GetSysColorBrush(index: i32) -> u64;
    fn GetSystemMenu(hwnd: u64, revert: u32) -> u64;
    fn EnableMenuItem(menu: u64, item: u32, flags: u32) -> u32;
    fn InvalidateRect(hwnd: u64, rect: u64, erase: u32) -> u32;
    fn RegisterClassExW(class: u64) -> u16;
    fn BeginPaint(hwnd: u64, ps: u64) -> u64;
    fn EndPaint(hwnd: u64, ps: u64) -> u32;
    fn FillRect(hdc: u64, rect: u64, brush: u64) -> i32;
    fn FrameRect(hdc: u64, rect: u64, brush: u64) -> i32;
    fn DrawEdge(hdc: u64, rect: u64, edge: u32, flags: u32) -> u32;
    fn DrawFrameControl(hdc: u64, rect: u64, ty: u32, state: u32) -> u32;
    fn DrawFocusRect(hdc: u64, rect: u64) -> u32;
    fn GetClientRect(hwnd: u64, rect: u64) -> u32;
    fn GetParent(hwnd: u64) -> u64;
    fn SetParent(hwnd: u64, parent: u64) -> u64;
    fn GetAncestor(hwnd: u64, flags: u32) -> u64;
    fn SetCapture(hwnd: u64) -> u64;
    fn ReleaseCapture() -> u32;
    fn GetCapture() -> u64;
    fn TrackMouseEvent(tme: u64) -> u32;
    fn ScreenToClient(hwnd: u64, pt: u64) -> u32;
    fn ClientToScreen(hwnd: u64, pt: u64) -> u32;
    fn MapWindowPoints(from: u64, to: u64, pts: u64, n: u32) -> i32;
    fn GetCursorPos(pt: u64) -> u32;
    fn GetMessagePos() -> u32;
    fn MoveWindow(hwnd: u64, x: i32, y: i32, cx: i32, cy: i32, repaint: u32) -> u32;
    fn ShowWindow(hwnd: u64, cmd: i32) -> u32;
    fn CreateWindowExW(ex: u32, class: u64, name: u64, style: u32, x: i32, y: i32, cx: i32, cy: i32, parent: u64, menu: u64, inst: u64, param: u64) -> u64;
    fn DestroyWindow(hwnd: u64) -> u32;
    fn GetSysColor(index: i32) -> u32;
    fn GetSystemMetrics(index: i32) -> i32;
    fn SetFocus(hwnd: u64) -> u64;
    fn GetFocus() -> u64;
    fn GetDoubleClickTime() -> u32;
    fn GetKeyState(key: i32) -> i16;
    fn PostMessageW(hwnd: u64, msg: u32, wp: u64, lp: u64) -> u32;
    fn GetDlgCtrlID(hwnd: u64) -> i32;
    fn IsWindowUnicode(hwnd: u64) -> u32;
    fn UpdateWindow(hwnd: u64) -> u32;
    fn MonitorFromPoint(pt: u64, flags: u32) -> u64;
    fn GetMonitorInfoW(monitor: u64, info: u64) -> u32;
    fn WindowFromPoint(pt: u64) -> u64;
    fn IsChild(parent: u64, hwnd: u64) -> u32;
    fn LoadCursorW(inst: u64, name: u64) -> u64;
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
    fn CreateFontIndirectW(lf: u64) -> u64;
    fn GetTextMetricsW(hdc: u64, tm: u64) -> u32;
    fn GetTextExtentPoint32W(hdc: u64, text: u64, len: i32, size: u64) -> u32;
    fn SetTextColor(hdc: u64, color: u32) -> u32;
    fn SetBkMode(hdc: u64, mode: i32) -> i32;
    fn SetBkColor(hdc: u64, color: u32) -> u32;
    fn GetStockObject(index: i32) -> u64;
    fn CreateSolidBrush(color: u32) -> u64;
    fn CreatePen(style: i32, width: i32, color: u32) -> u64;
    fn MoveToEx(hdc: u64, x: i32, y: i32, pt: u64) -> u32;
    fn LineTo(hdc: u64, x: i32, y: i32) -> u32;
    fn Polygon(hdc: u64, pts: u64, n: i32) -> u32;
    fn SaveDC(hdc: u64) -> i32;
    fn RestoreDC(hdc: u64, saved: i32) -> u32;
    fn IntersectClipRect(hdc: u64, l: i32, t: i32, r: i32, b: i32) -> i32;
    fn OffsetWindowOrgEx(hdc: u64, x: i32, y: i32, pt: u64) -> u32;
    fn CreatePatternBrush(bitmap: u64) -> u64;
    fn ExtTextOutW(hdc: u64, x: i32, y: i32, options: u32, rect: u64, text: u64, n: u32, dx: u64) -> u32;
}

// comctl32.dll's ProcessHeap, SecretHeap and HeapBlock over ntdll's heap
// (D673 item 2).
guest_common::process_heap!(RtlAllocateHeap, RtlFreeHeap);
