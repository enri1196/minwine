//! Functions imported from our ntdll.dll, kernelbase.dll, user32.dll,
//! gdi32.dll, combase.dll, shell32.dll and winspool.drv, through the import
//! libraries guest-build generates from their `exports.def` (D753 §2).
//!
//! Each import gets a safe wrapper of the same name: the arguments are
//! integers, handles and guest pointers. On a host `cargo check` there is
//! nothing to link, so the wrappers are compiled to a fail-fast there.

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn RtlAllocateHeap(heap: Ptr, flags: u32, size: Ptr) -> Ptr as wide;
    fn RtlFreeHeap(heap: Ptr, flags: u32, ptr: Ptr) -> u8;
    fn RtlRaiseStatus(status: u32) -> ();
}

guest_common::imports! { "minwine_kernelbase", raw_kernelbase;
    fn FindFirstFileW(
        name: (crate::ptr::GuestPtr<u16>), data: (crate::ptr::GuestPtr<nt_types::abi::Win32FindDataW>),
    ) -> crate::handle::Handle;
    fn FindNextFileW(h: (crate::handle::Handle), data: (crate::ptr::GuestPtr<nt_types::abi::Win32FindDataW>)) -> u32;
    fn FindClose(h: (crate::handle::Handle)) -> u32;
    fn GetFileAttributesW(name: (crate::ptr::GuestPtr<u16>)) -> u32;
    fn CreateDirectoryW(
        name: (crate::ptr::GuestPtr<u16>), security: (crate::ptr::GuestPtr<nt_types::abi::SecurityAttributes>),
    ) -> u32;
    fn LoadLibraryExW(
        name: (crate::ptr::GuestPtr<u16>), file: (crate::handle::Handle), flags: u32,
    ) -> crate::handle::HModule;
    fn GetProcAddress(module: (crate::handle::HModule), name: (crate::ptr::GuestPtr<u8>)) -> nt_types::Ptr;
    fn GetCurrentDirectoryW(len: u32, buf: (crate::ptr::GuestPtr<u16>)) -> u32;
    fn SetCurrentDirectoryW(name: (crate::ptr::GuestPtr<u16>)) -> u32;
    fn GetLogicalDrives() -> u32;
    fn TlsAlloc() -> u32;
    fn TlsFree(index: u32) -> u32;
    fn TlsGetValue(index: u32) -> Ptr as wide;
    fn TlsSetValue(index: u32, value: Ptr) -> u32;
    fn MultiByteToWideChar(
        cp: u32, flags: u32, src: (crate::ptr::GuestPtr<u8>), len: i32, dst: (crate::ptr::GuestPtr<u16>),
        dstlen: i32,
    ) -> i32;
    fn WideCharToMultiByte(
        cp: u32, flags: u32, src: (crate::ptr::GuestPtr<u16>), len: i32, dst: (crate::ptr::GuestPtr<u8>),
        dstlen: i32, def: (crate::ptr::GuestPtr<u8>), used: (crate::ptr::GuestPtr<u32>),
    ) -> i32;
}

guest_common::imports! { "minwine_user32", raw_user32;
    fn DialogBoxIndirectParamW(
        inst: (crate::handle::HModule), tpl: (crate::ptr::GuestPtr<nt_types::abi::DlgTemplate>),
        owner: (crate::handle::Hwnd), proc: (crate::modal::DlgProc), param: (guest_common::message::LParam),
    ) -> nt_types::SPtr;
    fn CreateDialogIndirectParamW(
        inst: (crate::handle::HModule), tpl: (crate::ptr::GuestPtr<nt_types::abi::DlgTemplate>),
        owner: (crate::handle::Hwnd), proc: (crate::modal::DlgProc), param: (guest_common::message::LParam),
    ) -> crate::handle::Hwnd;
    fn EndDialog(hwnd: (crate::handle::Hwnd), result: SPtr) -> u32;
    fn GetDlgItem(hwnd: (crate::handle::Hwnd), id: i32) -> crate::handle::Hwnd;
    fn SendMessageW(
        hwnd: (crate::handle::Hwnd), msg: u32, wp: (guest_common::message::WParam),
        lp: (guest_common::message::LParam),
    ) -> nt_types::SPtr;
    fn SetWindowTextW(hwnd: (crate::handle::Hwnd), text: (crate::ptr::GuestPtr<u16>)) -> u32;
    fn GetWindowTextW(hwnd: (crate::handle::Hwnd), buf: (crate::ptr::GuestPtr<u16>), len: i32) -> i32;
    fn GetWindowTextLengthW(hwnd: (crate::handle::Hwnd)) -> i32;
    fn GetPropW(hwnd: (crate::handle::Hwnd), name: (crate::ptr::GuestPtr<u16>)) -> crate::handle::Handle;
    fn SetPropW(hwnd: (crate::handle::Hwnd), name: (crate::ptr::GuestPtr<u16>), value: (crate::handle::Handle)) -> u32;
    fn RemovePropW(hwnd: (crate::handle::Hwnd), name: (crate::ptr::GuestPtr<u16>)) -> crate::handle::Handle;
    fn MessageBoxW(
        owner: (crate::handle::Hwnd), text: (crate::ptr::GuestPtr<u16>), caption: (crate::ptr::GuestPtr<u16>),
        flags: u32,
    ) -> i32;
    fn RegisterWindowMessageW(name: (crate::ptr::GuestPtr<u16>)) -> u32;
    fn InvalidateRect(
        hwnd: (crate::handle::Hwnd), rect: (crate::ptr::GuestPtr<nt_types::abi::Rect>), erase: u32,
    ) -> u32;
    fn FillRect(
        hdc: (crate::handle::HDc), rect: (crate::ptr::GuestPtr<nt_types::abi::Rect>), brush: (crate::handle::HBrush),
    ) -> i32;
    fn DrawFocusRect(hdc: (crate::handle::HDc), rect: (crate::ptr::GuestPtr<nt_types::abi::Rect>)) -> u32;
    fn DrawEdge(
        hdc: (crate::handle::HDc), rect: (crate::ptr::GuestPtr<nt_types::abi::Rect>), edge: u32, flags: u32,
    ) -> u32;
    fn DrawTextW(
        hdc: (crate::handle::HDc), text: (crate::ptr::GuestPtr<u16>), len: i32,
        rect: (crate::ptr::GuestPtr<nt_types::abi::Rect>), format: u32,
    ) -> i32;
    fn GetClientRect(hwnd: (crate::handle::Hwnd), rect: (crate::ptr::GuestPtr<nt_types::abi::Rect>)) -> u32;
    fn GetWindowRect(hwnd: (crate::handle::Hwnd), rect: (crate::ptr::GuestPtr<nt_types::abi::Rect>)) -> u32;
    fn MapDialogRect(hwnd: (crate::handle::Hwnd), rect: (crate::ptr::GuestPtr<nt_types::abi::Rect>)) -> u32;
    fn SetWindowPos(
        hwnd: (crate::handle::Hwnd), after: (crate::handle::Hwnd), x: i32, y: i32, cx: i32, cy: i32, flags: u32,
    ) -> u32;
    fn ShowWindow(hwnd: (crate::handle::Hwnd), cmd: i32) -> u32;
    fn EnableWindow(hwnd: (crate::handle::Hwnd), enable: u32) -> u32;
    fn IsWindow(hwnd: (crate::handle::Hwnd)) -> u32;
    fn SetFocus(hwnd: (crate::handle::Hwnd)) -> crate::handle::Hwnd;
    fn GetDC(hwnd: (crate::handle::Hwnd)) -> crate::handle::HDc;
    fn ReleaseDC(hwnd: (crate::handle::Hwnd), hdc: (crate::handle::HDc)) -> i32;
    fn GetSysColor(index: i32) -> u32;
    fn GetSysColorBrush(index: i32) -> crate::handle::HBrush;
    fn SystemParametersInfoW(
        action: u32, param: u32, pv: (crate::ptr::GuestPtr<nt_types::abi::NonClientMetricsW>), ini: u32,
    ) -> u32;
    fn GetMessagePos() -> u32;
    fn ScreenToClient(hwnd: (crate::handle::Hwnd), pt: (crate::ptr::GuestPtr<nt_types::abi::Point>)) -> u32;
}

// The `LongPtr` forms are exports of the 64-bit user32 only; the 32-bit one's
// `Long` forms move a pointer (D1127).
#[cfg(not(target_arch = "x86"))]
guest_common::imports! { "minwine_user32", raw_user32_long;
    fn GetWindowLongPtrW(hwnd: (crate::handle::Hwnd), index: i32) -> nt_types::SPtr;
    fn SetWindowLongPtrW(hwnd: (crate::handle::Hwnd), index: i32, value: SPtr) -> nt_types::SPtr;
}
#[cfg(target_arch = "x86")]
guest_common::imports! { "minwine_user32", raw_user32_long;
    fn GetWindowLongW(hwnd: (crate::handle::Hwnd), index: i32) -> nt_types::SPtr;
    fn SetWindowLongW(hwnd: (crate::handle::Hwnd), index: i32, value: SPtr) -> nt_types::SPtr;
}
#[cfg(target_arch = "x86")]
pub use {GetWindowLongW as GetWindowLongPtrW, SetWindowLongW as SetWindowLongPtrW};

guest_common::imports! { "minwine_gdi32", raw_gdi32;
    fn EnumFontFamiliesExW(
        hdc: (crate::handle::HDc), logfont: (crate::ptr::GuestPtr<nt_types::abi::LogFontW>),
        proc: (crate::font::FontProc), param: (guest_common::message::LParam), flags: u32,
    ) -> i32;
    fn CreateFontIndirectW(logfont: (crate::ptr::GuestPtr<nt_types::abi::LogFontW>)) -> crate::handle::HFont;
    fn CreateSolidBrush(color: u32) -> crate::handle::HBrush;
    fn DeleteObject(obj: (crate::handle::HGdiObj)) -> u32;
    fn SelectObject(hdc: (crate::handle::HDc), obj: (crate::handle::HGdiObj)) -> crate::handle::HGdiObj;
    fn SetTextColor(hdc: (crate::handle::HDc), color: u32) -> u32;
    fn SetBkMode(hdc: (crate::handle::HDc), mode: i32) -> i32;
    fn GetDeviceCaps(hdc: (crate::handle::HDc), index: i32) -> i32;
}

guest_common::imports! { "minwine_combase", raw_combase;
    fn CoTaskMemAlloc(size: Ptr) -> Ptr as wide;
    fn CoTaskMemFree(ptr: Ptr) -> ();
}

guest_common::imports! { "minwine_shell32", raw_shell32;
    fn SHGetFolderPathW(
        hwnd: (crate::handle::Hwnd), csidl: i32, token: (crate::handle::Handle), flags: u32,
        path: (crate::ptr::GuestPtr<u16>),
    ) -> u32;
    fn SHGetFolderLocation(
        hwnd: (crate::handle::Hwnd), csidl: i32, token: (crate::handle::Handle), reserved: u32,
        out: (crate::ptr::GuestPtr<crate::handle::Pidl>),
    ) -> u32;
    fn SHGetPathFromIDListW(list: (crate::handle::Pidl), path: (crate::ptr::GuestPtr<u16>)) -> u32;
    fn ILCreateFromPathW(path: (crate::ptr::GuestPtr<u16>)) -> crate::handle::Pidl;
    fn ILGetSize(list: (crate::handle::Pidl)) -> u32;
    fn ILFree(list: (crate::handle::Pidl)) -> ();
}

guest_common::imports! { "minwine_winspool", raw_winspool;
    fn GetDefaultPrinterW(buffer: (crate::ptr::GuestPtr<u16>), size: (crate::ptr::GuestPtr<u32>)) -> u32;
    fn EnumPrintersW(
        flags: u32, name: (crate::ptr::GuestPtr<u16>), level: u32, buffer: (crate::ptr::GuestPtr<u8>), size: u32,
        needed: (crate::ptr::GuestPtr<u32>), returned: (crate::ptr::GuestPtr<u32>),
    ) -> u32;
}

guest_common::process_heap!(RtlAllocateHeap, RtlFreeHeap);
guest_common::co_task_mem!(CoTaskMemAlloc, CoTaskMemFree);
