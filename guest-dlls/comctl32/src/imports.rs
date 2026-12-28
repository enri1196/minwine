//! Functions imported from our ntdll.dll, kernelbase.dll, user32.dll and
//! gdi32.dll, through the import libraries guest-build generates from
//! their `exports.def`.
//!
//! Each import gets a safe wrapper of the same name, whose arguments and result
//! have the types of what they are (D1348). On a host `cargo check` there is
//! nothing to link, so the wrappers are compiled to a fail-fast there.

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn RtlAllocateHeap(heap: Ptr, flags: u32, size: Ptr) -> Ptr as wide;
    fn RtlFreeHeap(heap: Ptr, flags: u32, ptr: Ptr) -> u8;
    fn RtlAcquireSRWLockExclusive(lock: Ptr) -> ();
    fn RtlReleaseSRWLockExclusive(lock: Ptr) -> ();
    fn RtlAcquireSRWLockShared(lock: Ptr) -> ();
    fn RtlReleaseSRWLockShared(lock: Ptr) -> ();
}

guest_common::imports! { "minwine_kernelbase", raw_kernelbase;
    fn GetCurrentActCtx(handle: (crate::ptr::GuestPtr<crate::handle::HActCtx>)) -> u32;
    fn ReleaseActCtx(handle: (crate::handle::HActCtx)) -> ();
    fn FindActCtxSectionStringW(
        flags: u32, ext: (crate::ptr::GuestPtr<nt_types::abi::Guid>), section: u32, key: (crate::ptr::GuestPtr<u16>),
        data: (crate::ptr::GuestPtr<nt_types::abi::ActCtxSectionKeyedData>)
    ) -> u32;
    fn GetCurrentThreadId() -> u32;
    fn GetTickCount() -> u32;
    fn CreateFileW(
        name: (crate::ptr::GuestPtr<u16>), access: u32, share: u32, sa: (crate::ptr::GuestPtr<u8>), disposition: u32,
        flags: u32, template: (crate::handle::Handle)
    ) -> crate::handle::Handle;
    fn ReadFile(
        file: (crate::handle::Handle), buffer: (crate::ptr::GuestPtr<u8>), len: u32, read: (crate::ptr::GuestPtr<u32>),
        overlapped: (crate::ptr::GuestPtr<u8>)
    ) -> u32;
    fn GetFileSizeEx(file: (crate::handle::Handle), size: (crate::ptr::GuestPtr<u64>)) -> u32;
    fn CloseHandle(handle: (crate::handle::Handle)) -> u32;
    fn FindResourceW(
        module: (crate::handle::HModule), name: (crate::ptr::GuestPtr<u16>), ty: (crate::ptr::GuestPtr<u16>)
    ) -> crate::handle::HRes;
    fn LoadResource(module: (crate::handle::HModule), res: (crate::handle::HRes)) -> crate::handle::HResData;
    fn LockResource(data: (crate::handle::HResData)) -> crate::ptr::GuestPtr<u8>;
    fn SizeofResource(module: (crate::handle::HModule), res: (crate::handle::HRes)) -> u32;
    fn GetModuleFileNameW(module: (crate::handle::HModule), buf: (crate::ptr::GuestPtr<u16>), len: u32) -> u32;
    fn MultiByteToWideChar(
        cp: u32, flags: u32, src: (crate::ptr::GuestPtr<u8>), len: i32, dst: (crate::ptr::GuestPtr<u16>), dstlen: i32
    ) -> i32;
    fn GetLocaleInfoW(locale: u32, ty: u32, buf: (crate::ptr::GuestPtr<u16>), len: i32) -> i32;
    fn lstrcmpiW(a: (crate::ptr::GuestPtr<u16>), b: (crate::ptr::GuestPtr<u16>)) -> i32;
    fn WideCharToMultiByte(
        cp: u32, flags: u32, src: (crate::ptr::GuestPtr<u16>), len: i32, dst: (crate::ptr::GuestPtr<u8>), dstlen: i32,
        def: (crate::ptr::GuestPtr<u8>), used: (crate::ptr::GuestPtr<u32>)
    ) -> i32;
}

guest_common::imports! { "minwine_user32", raw_user32;
    fn CreateIconIndirect(info: (crate::ptr::GuestPtr<nt_types::abi::IconInfo>)) -> crate::handle::HIcon;
    fn DrawIconEx(
        hdc: (crate::handle::HDc), x: i32, y: i32, icon: (crate::handle::HIcon), cx: i32, cy: i32, step: u32,
        brush: (crate::handle::HBrush), flags: u32
    ) -> u32;
    fn GetWindowDC(hwnd: (crate::handle::Hwnd)) -> crate::handle::HDc;
    fn ReleaseDC(hwnd: (crate::handle::Hwnd), hdc: (crate::handle::HDc)) -> i32;
    fn IsWindow(hwnd: (crate::handle::Hwnd)) -> u32;
    fn GetPropW(hwnd: (crate::handle::Hwnd), name: (crate::ptr::GuestPtr<u16>)) -> crate::ptr::GuestPtr<u8>;
    fn SetPropW(
        hwnd: (crate::handle::Hwnd), name: (crate::ptr::GuestPtr<u16>), data: (crate::ptr::GuestPtr<u8>)
    ) -> u32;
    fn RemovePropW(hwnd: (crate::handle::Hwnd), name: (crate::ptr::GuestPtr<u16>)) -> crate::ptr::GuestPtr<u8>;
    fn GetWindowLongW(hwnd: (crate::handle::Hwnd), index: i32) -> u32;
    fn CallWindowProcW(
        prev: (crate::window::WndProc), hwnd: (crate::handle::Hwnd), msg: u32, wp: (guest_common::message::WParam),
        lp: (guest_common::message::LParam)
    ) -> guest_common::message::LResult;
    fn DefWindowProcW(
        hwnd: (crate::handle::Hwnd), msg: u32, wp: (guest_common::message::WParam), lp: (guest_common::message::LParam)
    ) -> guest_common::message::LResult;
    fn GetWindowThreadProcessId(hwnd: (crate::handle::Hwnd), pid: (crate::ptr::GuestPtr<u32>)) -> u32;
    fn LoadIconW(module: (crate::handle::HModule), name: (crate::ptr::GuestPtr<u16>)) -> crate::handle::HIcon;
    fn CopyImage(h: (crate::handle::Handle), ty: u32, cx: i32, cy: i32, flags: u32) -> crate::handle::Handle;
    fn CreateIconFromResourceEx(
        bits: (crate::ptr::GuestPtr<u8>), size: u32, icon: u32, version: u32, cx: i32, cy: i32, flags: u32
    ) -> crate::handle::HIcon;
    fn LoadStringW(module: (crate::handle::HModule), id: u32, buf: (crate::ptr::GuestPtr<u16>), len: i32) -> i32;
    fn DialogBoxIndirectParamW(
        inst: (crate::handle::HModule), tpl: (crate::ptr::GuestPtr<u8>), owner: (crate::handle::Hwnd),
        proc: (crate::window::DlgProc), param: (guest_common::message::LParam)
    ) -> nt_types::SPtr;
    fn EndDialog(hwnd: (crate::handle::Hwnd), result: SPtr) -> u32;
    fn SendMessageW(
        hwnd: (crate::handle::Hwnd), msg: u32, wp: (guest_common::message::WParam), lp: (guest_common::message::LParam)
    ) -> guest_common::message::LResult;
    fn GetDlgItem(hwnd: (crate::handle::Hwnd), id: i32) -> crate::handle::Hwnd;
    fn SetWindowPos(
        hwnd: (crate::handle::Hwnd), after: (crate::handle::Hwnd), x: i32, y: i32, cx: i32, cy: i32, flags: u32
    ) -> u32;
    fn GetDC(hwnd: (crate::handle::Hwnd)) -> crate::handle::HDc;
    fn DrawTextW(
        hdc: (crate::handle::HDc), text: (crate::ptr::GuestPtr<u16>), len: i32,
        rect: (crate::ptr::GuestPtr<nt_types::abi::Rect>), format: u32
    ) -> i32;
    fn SystemParametersInfoW(action: u32, param: u32, pv: (crate::ptr::GuestPtr<u8>), ini: u32) -> u32;
    fn GetDpiForSystem() -> u32;
    fn AdjustWindowRectEx(rect: (crate::ptr::GuestPtr<nt_types::abi::Rect>), style: u32, menu: u32, ex: u32) -> u32;
    fn GetWindowRect(hwnd: (crate::handle::Hwnd), rect: (crate::ptr::GuestPtr<nt_types::abi::Rect>)) -> u32;
    fn IsWindowVisible(hwnd: (crate::handle::Hwnd)) -> u32;
    fn EnableWindow(hwnd: (crate::handle::Hwnd), enable: u32) -> u32;
    fn IsWindowEnabled(hwnd: (crate::handle::Hwnd)) -> u32;
    fn MapDialogRect(hwnd: (crate::handle::Hwnd), rect: (crate::ptr::GuestPtr<nt_types::abi::Rect>)) -> u32;
    fn SetWindowTextW(hwnd: (crate::handle::Hwnd), text: (crate::ptr::GuestPtr<u16>)) -> u32;
    fn SetTimer(hwnd: (crate::handle::Hwnd), id: Ptr, ms: u32, proc: Ptr) -> Ptr as wide;
    fn KillTimer(hwnd: (crate::handle::Hwnd), id: Ptr) -> u32;
    fn GetSysColorBrush(index: i32) -> crate::handle::HBrush;
    fn GetSystemMenu(hwnd: (crate::handle::Hwnd), revert: u32) -> crate::handle::HMenu;
    fn EnableMenuItem(menu: (crate::handle::HMenu), item: u32, flags: u32) -> u32;
    fn InvalidateRect(
        hwnd: (crate::handle::Hwnd), rect: (crate::ptr::GuestPtr<nt_types::abi::Rect>), erase: u32
    ) -> u32;
    fn RegisterClassExW(class: (crate::ptr::GuestPtr<nt_types::abi::WndClassExW>)) -> u16;
    fn UnregisterClassW(name: (crate::ptr::GuestPtr<u16>), inst: (crate::handle::HModule)) -> u32;
    fn BeginPaint(
        hwnd: (crate::handle::Hwnd), ps: (crate::ptr::GuestPtr<nt_types::abi::PaintStruct>)
    ) -> crate::handle::HDc;
    fn EndPaint(hwnd: (crate::handle::Hwnd), ps: (crate::ptr::GuestPtr<nt_types::abi::PaintStruct>)) -> u32;
    fn FillRect(
        hdc: (crate::handle::HDc), rect: (crate::ptr::GuestPtr<nt_types::abi::Rect>), brush: (crate::handle::HBrush)
    ) -> i32;
    fn FrameRect(
        hdc: (crate::handle::HDc), rect: (crate::ptr::GuestPtr<nt_types::abi::Rect>), brush: (crate::handle::HBrush)
    ) -> i32;
    fn DrawEdge(
        hdc: (crate::handle::HDc), rect: (crate::ptr::GuestPtr<nt_types::abi::Rect>), edge: u32, flags: u32
    ) -> u32;
    fn DrawFrameControl(
        hdc: (crate::handle::HDc), rect: (crate::ptr::GuestPtr<nt_types::abi::Rect>), ty: u32, state: u32
    ) -> u32;
    fn DrawFocusRect(hdc: (crate::handle::HDc), rect: (crate::ptr::GuestPtr<nt_types::abi::Rect>)) -> u32;
    fn GetClientRect(hwnd: (crate::handle::Hwnd), rect: (crate::ptr::GuestPtr<nt_types::abi::Rect>)) -> u32;
    fn GetParent(hwnd: (crate::handle::Hwnd)) -> crate::handle::Hwnd;
    fn SetParent(hwnd: (crate::handle::Hwnd), parent: (crate::handle::Hwnd)) -> crate::handle::Hwnd;
    fn GetAncestor(hwnd: (crate::handle::Hwnd), flags: u32) -> crate::handle::Hwnd;
    fn SetCapture(hwnd: (crate::handle::Hwnd)) -> crate::handle::Hwnd;
    fn ReleaseCapture() -> u32;
    fn GetCapture() -> crate::handle::Hwnd;
    fn TrackMouseEvent(tme: (crate::ptr::GuestPtr<nt_types::abi::TrackMouseEvent>)) -> u32;
    fn ScreenToClient(hwnd: (crate::handle::Hwnd), pt: (crate::ptr::GuestPtr<nt_types::abi::Point>)) -> u32;
    fn ClientToScreen(hwnd: (crate::handle::Hwnd), pt: (crate::ptr::GuestPtr<nt_types::abi::Point>)) -> u32;
    fn MapWindowPoints(
        from: (crate::handle::Hwnd), to: (crate::handle::Hwnd), pts: (crate::ptr::GuestPtr<nt_types::abi::Point>),
        n: u32
    ) -> i32;
    fn GetCursorPos(pt: (crate::ptr::GuestPtr<nt_types::abi::Point>)) -> u32;
    fn GetMessagePos() -> u32;
    fn MoveWindow(hwnd: (crate::handle::Hwnd), x: i32, y: i32, cx: i32, cy: i32, repaint: u32) -> u32;
    fn ShowWindow(hwnd: (crate::handle::Hwnd), cmd: i32) -> u32;
    fn CreateWindowExW(
        ex: u32, class: (crate::ptr::GuestPtr<u16>), name: (crate::ptr::GuestPtr<u16>), style: u32, x: i32, y: i32,
        cx: i32, cy: i32, parent: (crate::handle::Hwnd), menu: (crate::handle::HMenu), inst: (crate::handle::HModule),
        param: (crate::ptr::GuestPtr<u8>)
    ) -> crate::handle::Hwnd;
    fn DestroyWindow(hwnd: (crate::handle::Hwnd)) -> u32;
    fn GetSysColor(index: i32) -> u32;
    fn GetSystemMetrics(index: i32) -> i32;
    fn SetFocus(hwnd: (crate::handle::Hwnd)) -> crate::handle::Hwnd;
    fn GetFocus() -> crate::handle::Hwnd;
    fn GetDoubleClickTime() -> u32;
    fn GetKeyState(key: i32) -> i16;
    fn PostMessageW(
        hwnd: (crate::handle::Hwnd), msg: u32, wp: (guest_common::message::WParam), lp: (guest_common::message::LParam)
    ) -> u32;
    fn GetDlgCtrlID(hwnd: (crate::handle::Hwnd)) -> i32;
    fn IsWindowUnicode(hwnd: (crate::handle::Hwnd)) -> u32;
    fn UpdateWindow(hwnd: (crate::handle::Hwnd)) -> u32;
    fn MonitorFromPoint(pt: u64, flags: u32) -> crate::handle::HMonitor;
    fn GetMonitorInfoW(
        monitor: (crate::handle::HMonitor), info: (crate::ptr::GuestPtr<nt_types::abi::MonitorInfo>)
    ) -> u32;
    fn WindowFromPoint(pt: u64) -> crate::handle::Hwnd;
    fn IsChild(parent: (crate::handle::Hwnd), hwnd: (crate::handle::Hwnd)) -> u32;
    fn LoadCursorW(inst: (crate::handle::HModule), name: (crate::ptr::GuestPtr<u16>)) -> crate::handle::HCursor;
    fn SetCursor(cursor: (crate::handle::HCursor)) -> crate::handle::HCursor;
    fn GetScrollInfo(
        hwnd: (crate::handle::Hwnd), bar: i32, info: (crate::ptr::GuestPtr<nt_types::abi::ScrollInfo>)
    ) -> u32;
    fn GetWindow(hwnd: (crate::handle::Hwnd), cmd: u32) -> crate::handle::Hwnd;
    fn GetClassNameW(hwnd: (crate::handle::Hwnd), buf: (crate::ptr::GuestPtr<u16>), len: i32) -> i32;
    fn CreateCaret(hwnd: (crate::handle::Hwnd), bitmap: (crate::handle::HBitmap), cx: i32, cy: i32) -> u32;
    fn DestroyCaret() -> u32;
    fn SetCaretPos(x: i32, y: i32) -> u32;
    fn ShowCaret(hwnd: (crate::handle::Hwnd)) -> u32;
    fn GetKeyNameTextW(lparam: i32, buf: (crate::ptr::GuestPtr<u16>), len: i32) -> i32;
    fn MapVirtualKeyW(code: u32, ty: u32) -> u32;
    fn SetScrollInfo(
        hwnd: (crate::handle::Hwnd), bar: i32, info: (crate::ptr::GuestPtr<nt_types::abi::ScrollInfo>), redraw: u32
    ) -> i32;
}

// The `LongPtr` forms are exports of the 64-bit user32 only; the 32-bit one's
// `Long` forms move a pointer (D1127).
#[cfg(not(target_arch = "x86"))]
guest_common::imports! { "minwine_user32", raw_user32_long;
    fn GetWindowLongPtrW(hwnd: (crate::handle::Hwnd), index: i32) -> SPtr as wide_s;
    fn SetWindowLongPtrW(hwnd: (crate::handle::Hwnd), index: i32, value: u64) -> SPtr as wide_s;
}

#[cfg(target_arch = "x86")]
guest_common::imports! { "minwine_user32", raw_user32_long;
    fn SetWindowLongW(hwnd: (crate::handle::Hwnd), index: i32, value: u32) -> u32;
}

#[cfg(target_arch = "x86")]
pub fn GetWindowLongPtrW(hwnd: crate::handle::Hwnd, index: i32) -> u64 {
    u64::from(GetWindowLongW(hwnd, index))
}

#[cfg(target_arch = "x86")]
pub fn SetWindowLongPtrW(hwnd: crate::handle::Hwnd, index: i32, value: u64) -> u64 {
    u64::from(SetWindowLongW(hwnd, index, value as u32))
}

guest_common::imports! { "minwine_gdi32", raw_gdi32;
    fn CreateCompatibleDC(hdc: (crate::handle::HDc)) -> crate::handle::HDc;
    fn CreateCompatibleBitmap(hdc: (crate::handle::HDc), cx: i32, cy: i32) -> crate::handle::HBitmap;
    fn CreateBitmap(
        cx: i32, cy: i32, planes: u32, bpp: u32, bits: (crate::ptr::GuestPtr<u8>)
    ) -> crate::handle::HBitmap;
    fn CreateDIBSection(
        hdc: (crate::handle::HDc), info: (crate::ptr::GuestPtr<nt_types::abi::BitmapInfoHeader>), usage: u32,
        bits: (crate::ptr::GuestPtr<crate::ptr::GuestPtr<u8>>), section: (crate::handle::Handle), offset: u32
    ) -> crate::handle::HBitmap;
    fn DeleteDC(hdc: (crate::handle::HDc)) -> u32;
    fn DeleteObject(object: (crate::handle::HGdiObj)) -> u32;
    fn SelectObject(hdc: (crate::handle::HDc), object: (crate::handle::HGdiObj)) -> crate::handle::HGdiObj;
    fn GetObjectW(object: (crate::handle::HGdiObj), size: i32, buffer: (crate::ptr::GuestPtr<u8>)) -> i32;
    fn BitBlt(
        dst: (crate::handle::HDc), x: i32, y: i32, cx: i32, cy: i32, src: (crate::handle::HDc), sx: i32, sy: i32,
        rop: u32
    ) -> u32;
    fn PatBlt(hdc: (crate::handle::HDc), x: i32, y: i32, cx: i32, cy: i32, rop: u32) -> u32;
    fn CreateFontIndirectW(lf: (crate::ptr::GuestPtr<nt_types::abi::LogFontW>)) -> crate::handle::HFont;
    fn GetTextMetricsW(hdc: (crate::handle::HDc), tm: (crate::ptr::GuestPtr<nt_types::abi::TextMetricW>)) -> u32;
    fn GetTextExtentPoint32W(
        hdc: (crate::handle::HDc), text: (crate::ptr::GuestPtr<u16>), len: i32,
        size: (crate::ptr::GuestPtr<nt_types::abi::Size>)
    ) -> u32;
    fn SetTextColor(hdc: (crate::handle::HDc), color: u32) -> u32;
    fn SetBkMode(hdc: (crate::handle::HDc), mode: i32) -> i32;
    fn SetBkColor(hdc: (crate::handle::HDc), color: u32) -> u32;
    fn GetStockObject(index: i32) -> crate::handle::HGdiObj;
    fn CreateSolidBrush(color: u32) -> crate::handle::HBrush;
    fn CreatePen(style: i32, width: i32, color: u32) -> crate::handle::HPen;
    fn MoveToEx(hdc: (crate::handle::HDc), x: i32, y: i32, pt: (crate::ptr::GuestPtr<nt_types::abi::Point>)) -> u32;
    fn LineTo(hdc: (crate::handle::HDc), x: i32, y: i32) -> u32;
    fn Polygon(hdc: (crate::handle::HDc), pts: (crate::ptr::GuestPtr<nt_types::abi::Point>), n: i32) -> u32;
    fn SaveDC(hdc: (crate::handle::HDc)) -> i32;
    fn RestoreDC(hdc: (crate::handle::HDc), saved: i32) -> u32;
    fn IntersectClipRect(hdc: (crate::handle::HDc), l: i32, t: i32, r: i32, b: i32) -> i32;
    fn OffsetWindowOrgEx(
        hdc: (crate::handle::HDc), x: i32, y: i32, pt: (crate::ptr::GuestPtr<nt_types::abi::Point>)
    ) -> u32;
    fn CreatePatternBrush(bitmap: (crate::handle::HBitmap)) -> crate::handle::HBrush;
    fn ExtTextOutW(
        hdc: (crate::handle::HDc), x: i32, y: i32, options: u32, rect: (crate::ptr::GuestPtr<nt_types::abi::Rect>),
        text: (crate::ptr::GuestPtr<u16>), n: u32, dx: (crate::ptr::GuestPtr<i32>)
    ) -> u32;
}

// comctl32.dll's ProcessHeap, SecretHeap and HeapBlock over ntdll's heap
// (D682 item 2).
guest_common::process_heap!(RtlAllocateHeap, RtlFreeHeap);

guest_common::srw_locks!(
    RtlAcquireSRWLockExclusive,
    RtlReleaseSRWLockExclusive,
    RtlAcquireSRWLockShared,
    RtlReleaseSRWLockShared
);
