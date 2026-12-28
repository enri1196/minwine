//! Functions imported from our ntdll.dll, kernelbase.dll, combase.dll and user32.dll, through the
//! import libraries guest-build generates from their `exports.def`.
//!
//! Each import gets a safe wrapper of the same name. On a host `cargo check` there is
//! nothing to link, so the wrappers are compiled to a fail-fast there.

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn RtlAcquireSRWLockExclusive(lock: Ptr) -> ();
    fn RtlReleaseSRWLockExclusive(lock: Ptr) -> ();
    fn RtlAcquireSRWLockShared(lock: Ptr) -> ();
    fn RtlReleaseSRWLockShared(lock: Ptr) -> ();
    fn RtlAllocateHeap(heap: Ptr, flags: u32, size: Ptr) -> Ptr as wide;
    fn RtlReAllocateHeap(heap: Ptr, flags: u32, block: Ptr, size: Ptr) -> Ptr as wide;
    fn RtlFreeHeap(heap: Ptr, flags: u32, block: Ptr) -> u32;
    fn RtlGetNtVersionNumbers(major: (crate::ptr::GuestPtr<u32>), minor: (crate::ptr::GuestPtr<u32>), build: (crate::ptr::GuestPtr<u32>)) -> ();
}

guest_common::imports! { "minwine_kernelbase", raw_kernelbase;
    fn GlobalAlloc(flags: u32, size: Ptr) -> Ptr as wide;
    fn GlobalReAlloc(h: Ptr, size: Ptr, flags: u32) -> Ptr as wide;
    fn GlobalFree(h: Ptr) -> Ptr as wide;
    fn GlobalLock(h: (crate::handle::HGlobal)) -> crate::ptr::GuestPtr<u8>;
    fn GlobalUnlock(h: (crate::handle::HGlobal)) -> u32;
    fn GlobalSize(h: (crate::handle::HGlobal)) -> Ptr as wide;
    fn CloseHandle(h: (guest_common::handle::Handle)) -> u32;
    fn CreateFileW(name: (crate::ptr::GuestPtr<u16>), access: u32, share: u32, security: (crate::ptr::GuestPtr<nt_types::abi::SecurityAttributes>), disposition: u32, attributes: u32, template: (guest_common::handle::FileHandle)) -> guest_common::handle::FileHandle;
    fn FlushFileBuffers(h: (guest_common::handle::FileHandle)) -> u32;
    fn LockFileEx(h: (guest_common::handle::FileHandle), flags: u32, reserved: u32, len_lo: u32, len_hi: u32, at: (crate::ptr::GuestPtr<nt_types::abi::Overlapped>)) -> u32;
    fn UnlockFileEx(h: (guest_common::handle::FileHandle), reserved: u32, len_lo: u32, len_hi: u32, at: (crate::ptr::GuestPtr<nt_types::abi::Overlapped>)) -> u32;
    fn GetFileSizeEx(h: (guest_common::handle::FileHandle), size: (crate::ptr::GuestPtr<u64>)) -> u32;
    fn GetFileTime(h: (guest_common::handle::FileHandle), created: (crate::ptr::GuestPtr<u64>), accessed: (crate::ptr::GuestPtr<u64>), written: (crate::ptr::GuestPtr<u64>)) -> u32;
    fn GetFullPathNameW(name: (crate::ptr::GuestPtr<u16>), n: u32, buf: (crate::ptr::GuestPtr<u16>), part: (crate::ptr::GuestPtr<crate::ptr::GuestPtr<u16>>)) -> u32;
    fn GetSystemTimeAsFileTime(out: (crate::ptr::GuestPtr<u64>)) -> ();
    fn GetTempFileNameW(dir: (crate::ptr::GuestPtr<u16>), prefix: (crate::ptr::GuestPtr<u16>), unique: u32, out: (crate::ptr::GuestPtr<u16>)) -> u32;
    fn GetTempPathW(n: u32, buf: (crate::ptr::GuestPtr<u16>)) -> u32;
    fn ReadFile(h: (guest_common::handle::FileHandle), buf: (crate::ptr::GuestPtr<u8>), n: u32, got: (crate::ptr::GuestPtr<u32>), at: (crate::ptr::GuestPtr<nt_types::abi::Overlapped>)) -> u32;
    fn SetEndOfFile(h: (guest_common::handle::FileHandle)) -> u32;
    fn SetFilePointerEx(h: (guest_common::handle::FileHandle), to: u64, now: (crate::ptr::GuestPtr<u64>), method: u32) -> u32;
    fn SetFileTime(h: (guest_common::handle::FileHandle), created: (crate::ptr::GuestPtr<u64>), accessed: (crate::ptr::GuestPtr<u64>), written: (crate::ptr::GuestPtr<u64>)) -> u32;
    fn GetACP() -> u32;
    fn GetProcAddress(module: (guest_common::handle::HModule), name: (crate::ptr::GuestPtr<u8>)) -> Ptr as wide;
    fn GetUserDefaultLCID() -> u32;
    fn RaiseException(code: u32, flags: u32, n: u32, args: (crate::ptr::GuestPtr<nt_types::Ptr>)) -> ();
    fn LoadLibraryExW(name: (crate::ptr::GuestPtr<u16>), file: (guest_common::handle::Handle), flags: u32) -> guest_common::handle::HModule;
    fn FreeLibrary(module: (guest_common::handle::HModule)) -> u32;
    fn MultiByteToWideChar(cp: u32, flags: u32, s: (crate::ptr::GuestPtr<u8>), n: i32, out: (crate::ptr::GuestPtr<u16>), room: i32) -> i32;
    fn WideCharToMultiByte(cp: u32, flags: u32, s: (crate::ptr::GuestPtr<u16>), n: i32, out: (crate::ptr::GuestPtr<u8>), room: i32, default: (crate::ptr::GuestPtr<u8>), used: (crate::ptr::GuestPtr<u32>)) -> i32;
    fn WriteFile(h: (guest_common::handle::FileHandle), buf: (crate::ptr::GuestPtr<u8>), n: u32, done: (crate::ptr::GuestPtr<u32>), at: (crate::ptr::GuestPtr<nt_types::abi::Overlapped>)) -> u32;
    fn DeleteFileW(name: (crate::ptr::GuestPtr<u16>)) -> u32;
    fn ExpandEnvironmentStringsW(from: (crate::ptr::GuestPtr<u16>), to: (crate::ptr::GuestPtr<u16>), n: u32) -> u32;
    fn TlsAlloc() -> u32;
    fn TlsGetValue(i: u32) -> Ptr as wide;
    fn TlsSetValue(i: u32, v: Ptr) -> u32;
    fn GetLastError() -> u32;
    fn SetLastError(e: u32) -> ();
    fn GetCurrentThreadId() -> u32;
    fn GetTickCount() -> u32;
    fn GetThreadLocale() -> u32;
    fn GetFileAttributesW(name: (crate::ptr::GuestPtr<u16>)) -> u32;
    fn RegCloseKey(key: (crate::handle::HKey)) -> u32;
    fn RegCreateKeyExW(key: (crate::handle::HKey), sub: (crate::ptr::GuestPtr<u16>), reserved: u32, class: (crate::ptr::GuestPtr<u16>), options: u32, access: u32, security: (crate::ptr::GuestPtr<nt_types::abi::SecurityAttributes>), out: (crate::ptr::GuestPtr<crate::handle::HKey>), how: (crate::ptr::GuestPtr<u32>)) -> u32;
    fn RegDeleteTreeW(key: (crate::handle::HKey), sub: (crate::ptr::GuestPtr<u16>)) -> u32;
    fn RegEnumKeyExW(key: (crate::handle::HKey), i: u32, name: (crate::ptr::GuestPtr<u16>), n: (crate::ptr::GuestPtr<u32>), reserved: (crate::ptr::GuestPtr<u32>), class: (crate::ptr::GuestPtr<u16>), class_n: (crate::ptr::GuestPtr<u32>), time: (crate::ptr::GuestPtr<nt_types::abi::FileTime>)) -> u32;
    fn RegOpenKeyExW(key: (crate::handle::HKey), sub: (crate::ptr::GuestPtr<u16>), options: u32, access: u32, out: (crate::ptr::GuestPtr<crate::handle::HKey>)) -> u32;
    fn RegQueryValueExW(key: (crate::handle::HKey), name: (crate::ptr::GuestPtr<u16>), reserved: (crate::ptr::GuestPtr<u32>), kind: (crate::ptr::GuestPtr<u32>), data: (crate::ptr::GuestPtr<u8>), n: (crate::ptr::GuestPtr<u32>)) -> u32;
    fn RegSetValueExW(key: (crate::handle::HKey), name: (crate::ptr::GuestPtr<u16>), reserved: u32, kind: u32, data: (crate::ptr::GuestPtr<u8>), n: u32) -> u32;
}

guest_common::imports! { "minwine_combase", raw_combase;
    fn CoInitializeEx(reserved: (crate::ptr::GuestPtr<u8>), flags: u32) -> u32;
    fn CoUninitialize() -> ();
    fn CoTaskMemAlloc(n: Ptr) -> Ptr as wide;
    fn CoTaskMemRealloc(p: Ptr, n: Ptr) -> Ptr as wide;
    fn CoTaskMemFree(p: Ptr) -> ();
    fn PropVariantClear(v: (crate::ptr::GuestPtr<nt_types::abi::PropVariant>)) -> u32;
    fn ProgIDFromCLSID(clsid: (crate::ptr::GuestPtr<guest_common::com::Guid>), out: (crate::ptr::GuestPtr<crate::ptr::GuestPtr<u16>>)) -> u32;
    fn CoGetApartmentType(kind: (crate::ptr::GuestPtr<i32>), qualifier: (crate::ptr::GuestPtr<u32>)) -> u32;
    fn CLSIDFromString(s: (crate::ptr::GuestPtr<u16>), out: (crate::ptr::GuestPtr<guest_common::com::Guid>)) -> u32;
    fn CoCreateInstance(clsid: (crate::ptr::GuestPtr<guest_common::com::Guid>), outer: (crate::ptr::GuestPtr<guest_common::com::IUnknown>), context: u32, iid: (crate::ptr::GuestPtr<guest_common::com::Guid>), out: (crate::ptr::GuestPtr<crate::ptr::GuestPtr<guest_common::com::IUnknown>>)) -> u32;
    fn CoCreateInstanceEx(clsid: (crate::ptr::GuestPtr<guest_common::com::Guid>), outer: (crate::ptr::GuestPtr<guest_common::com::IUnknown>), context: u32, server: (crate::ptr::GuestPtr<crate::parse::ServerInfo>), n: u32, results: (crate::ptr::GuestPtr<nt_types::abi::MultiQi>)) -> u32;
    fn CoGetClassObject(clsid: (crate::ptr::GuestPtr<guest_common::com::Guid>), context: u32, server: (crate::ptr::GuestPtr<crate::parse::ServerInfo>), iid: (crate::ptr::GuestPtr<guest_common::com::Guid>), out: (crate::ptr::GuestPtr<crate::ptr::GuestPtr<guest_common::com::IUnknown>>)) -> u32;
    fn CoMarshalInterface(stream: (crate::ptr::GuestPtr<guest_common::com::IStream>), iid: (crate::ptr::GuestPtr<guest_common::com::Guid>), object: (crate::ptr::GuestPtr<guest_common::com::IUnknown>), context: u32, dest: (crate::ptr::GuestPtr<u8>), flags: u32) -> u32;
    fn CoUnmarshalInterface(stream: (crate::ptr::GuestPtr<guest_common::com::IStream>), iid: (crate::ptr::GuestPtr<guest_common::com::Guid>), out: (crate::ptr::GuestPtr<crate::ptr::GuestPtr<guest_common::com::IUnknown>>)) -> u32;
    fn CoLockObjectExternal(object: (crate::ptr::GuestPtr<guest_common::com::IUnknown>), lock: u32, last_closes: u32) -> u32;
    fn CreateStreamOnHGlobal(h: (crate::handle::HGlobal), free: u32, out: (crate::ptr::GuestPtr<crate::ptr::GuestPtr<guest_common::com::IStream>>)) -> u32;
}

guest_common::imports! { "minwine_user32", raw_user32;
    fn GetClipboardFormatNameW(format: u32, buf: (crate::ptr::GuestPtr<u16>), n: i32) -> i32;
    fn RegisterClipboardFormatW(name: (crate::ptr::GuestPtr<u16>)) -> u32;
    fn GetPropW(hwnd: (crate::handle::Hwnd), name: (crate::ptr::GuestPtr<u16>)) -> crate::handle::Handle;
    fn SetPropW(hwnd: (crate::handle::Hwnd), name: (crate::ptr::GuestPtr<u16>), value: (crate::handle::Handle)) -> u32;
    fn RemovePropW(hwnd: (crate::handle::Hwnd), name: (crate::ptr::GuestPtr<u16>)) -> crate::handle::Handle;
    fn RegisterClassExW(class: (crate::ptr::GuestPtr<nt_types::abi::WndClassExW>)) -> u16;
    fn CreateWindowExW(ex: u32, class: (crate::ptr::GuestPtr<u16>), title: (crate::ptr::GuestPtr<u16>), style: u32, x: i32, y: i32, cx: i32, cy: i32, parent: (crate::handle::Hwnd), menu: (crate::handle::HMenu), instance: (crate::handle::HModule), param: (crate::ptr::GuestPtr<u8>)) -> crate::handle::Hwnd;
    fn DestroyWindow(hwnd: (crate::handle::Hwnd)) -> u32;
    fn DefWindowProcW(hwnd: (crate::handle::Hwnd), msg: u32, wp: (guest_common::message::WParam), lp: (guest_common::message::LParam)) -> guest_common::message::LResult;
    fn SetCapture(hwnd: (crate::handle::Hwnd)) -> crate::handle::Hwnd;
    fn ReleaseCapture() -> u32;
    fn PeekMessageW(msg: (crate::ptr::GuestPtr<nt_types::abi::Msg>), hwnd: (crate::handle::Hwnd), min: u32, max: u32, remove: u32) -> u32;
    fn MsgWaitForMultipleObjects(count: u32, handles: (crate::ptr::GuestPtr<crate::handle::Handle>), all: u32, ms: u32, mask: u32) -> u32;
    fn GetDC(hwnd: (crate::handle::Hwnd)) -> crate::handle::HDc;
    fn ReleaseDC(hwnd: (crate::handle::Hwnd), dc: (crate::handle::HDc)) -> i32;
    fn GetKeyState(vk: i32) -> i16;
    fn GetCursorPos(pt: (crate::ptr::GuestPtr<nt_types::abi::Point>)) -> u32;
    fn TranslateMessage(msg: (crate::ptr::GuestPtr<nt_types::abi::Msg>)) -> u32;
    fn DispatchMessageW(msg: (crate::ptr::GuestPtr<nt_types::abi::Msg>)) -> guest_common::message::LResult;
    fn PostQuitMessage(code: i32) -> ();
    fn WindowFromPoint(pt: (nt_types::abi::Point)) -> crate::handle::Hwnd;
    fn GetAncestor(hwnd: (crate::handle::Hwnd), flags: u32) -> crate::handle::Hwnd;
    fn GetDesktopWindow() -> crate::handle::Hwnd;
    fn GetWindowThreadProcessId(hwnd: (crate::handle::Hwnd), pid: (crate::ptr::GuestPtr<u32>)) -> u32;
    fn CallWindowProcW(proc: (crate::ptr::FnPtr<crate::handle::WndProc>), hwnd: (crate::handle::Hwnd), msg: u32, wp: (guest_common::message::WParam), lp: (guest_common::message::LParam)) -> guest_common::message::LResult;
    fn CloseClipboard() -> u32;
    fn CopyAcceleratorTableW(table: (crate::handle::HAccel), entries: (crate::ptr::GuestPtr<nt_types::abi::Accel>), n: i32) -> i32;
    fn EmptyClipboard() -> u32;
    fn EnumClipboardFormats(last: u32) -> u32;
    fn GetClipboardData(format: u32) -> crate::handle::HData;
    fn GetClipboardOwner() -> crate::handle::Hwnd;
    fn GetIconInfo(icon: (crate::handle::HIcon), info: (crate::ptr::GuestPtr<nt_types::abi::IconInfo>)) -> u32;
    fn DestroyIcon(icon: (crate::handle::HIcon)) -> u32;
    fn DrawIconEx(dc: (crate::handle::HDc), x: i32, y: i32, icon: (crate::handle::HIcon), cx: i32, cy: i32, step: u32, brush: (crate::handle::HBrush), flags: u32) -> u32;
    fn GetSystemMetrics(what: i32) -> i32;
    fn LoadIconW(module: (crate::handle::HModule), name: (crate::ptr::GuestPtr<u16>)) -> crate::handle::HIcon;
    fn PrivateExtractIconsW(file: (crate::ptr::GuestPtr<u16>), index: i32, cx: i32, cy: i32, icons: (crate::ptr::GuestPtr<crate::handle::HIcon>), ids: (crate::ptr::GuestPtr<u32>), n: u32, flags: u32) -> u32;
    fn SystemParametersInfoW(action: u32, param: u32, p: (crate::ptr::GuestPtr<u8>), change: u32) -> u32;
    fn GetSubMenu(menu: (crate::handle::HMenu), i: i32) -> crate::handle::HMenu;
    fn OpenClipboard(hwnd: (crate::handle::Hwnd)) -> u32;
    fn SendMessageW(hwnd: (crate::handle::Hwnd), msg: u32, wp: (guest_common::message::WParam), lp: (guest_common::message::LParam)) -> guest_common::message::LResult;
    fn SetClipboardData(format: u32, h: (crate::handle::HData)) -> crate::handle::HData;
}

// ole32 has only the window's procedure (`GWLP_WNDPROC`) from these, so that
// is their type here. The `LongPtr` forms are exports of the 64-bit user32 only; the 32-bit one's
// `Long` forms move a pointer (D1127).
#[cfg(not(target_arch = "x86"))]
guest_common::imports! { "minwine_user32", raw_user32_long;
    fn GetWindowLongPtrW(hwnd: (crate::handle::Hwnd), index: i32) -> crate::ptr::FnPtr<crate::handle::WndProc>;
    fn SetWindowLongPtrW(hwnd: (crate::handle::Hwnd), index: i32, value: (crate::ptr::FnPtr<crate::handle::WndProc>)) -> crate::ptr::FnPtr<crate::handle::WndProc>;
}

#[cfg(target_arch = "x86")]
guest_common::imports! { "minwine_user32", raw_user32_long;
    fn GetWindowLongW(hwnd: (crate::handle::Hwnd), index: i32) -> crate::ptr::FnPtr<crate::handle::WndProc>;
    fn SetWindowLongW(hwnd: (crate::handle::Hwnd), index: i32, value: (crate::ptr::FnPtr<crate::handle::WndProc>)) -> crate::ptr::FnPtr<crate::handle::WndProc>;
}

#[cfg(target_arch = "x86")]
pub use {GetWindowLongW as GetWindowLongPtrW, SetWindowLongW as SetWindowLongPtrW};

guest_common::process_heap!(RtlAllocateHeap, RtlReAllocateHeap, RtlFreeHeap);
guest_common::global_mem!(GlobalAlloc, GlobalReAlloc, GlobalFree);
guest_common::co_task_mem!(CoTaskMemAlloc, CoTaskMemRealloc, CoTaskMemFree);
guest_common::srw_locks!(
    RtlAcquireSRWLockExclusive,
    RtlReleaseSRWLockExclusive,
    RtlAcquireSRWLockShared,
    RtlReleaseSRWLockShared
);
