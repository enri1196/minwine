//! Functions imported from our ntdll.dll, kernelbase.dll, combase.dll and user32.dll, through the
//! import libraries guest-build generates from their `exports.def`.
//!
//! Each import gets a safe wrapper of the same name: the arguments are
//! integers and guest pointers (numbers). On a host `cargo check` there is
//! nothing to link, so the wrappers are compiled to a fail-fast there.

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn RtlAcquireSRWLockExclusive(lock: Ptr) -> ();
    fn RtlReleaseSRWLockExclusive(lock: Ptr) -> ();
    fn RtlAcquireSRWLockShared(lock: Ptr) -> ();
    fn RtlReleaseSRWLockShared(lock: Ptr) -> ();
    fn RtlAllocateHeap(heap: Ptr, flags: u32, size: Ptr) -> u64;
    fn RtlReAllocateHeap(heap: Ptr, flags: u32, block: Ptr, size: Ptr) -> u64;
    fn RtlFreeHeap(heap: Ptr, flags: u32, block: Ptr) -> u32;
    fn RtlGetNtVersionNumbers(major: (crate::ptr::GuestPtr<u32>), minor: (crate::ptr::GuestPtr<u32>), build: (crate::ptr::GuestPtr<u32>)) -> ();
}

guest_common::imports! { "minwine_kernelbase", raw_kernelbase;
    fn GlobalAlloc(flags: u32, size: Ptr) -> u64;
    fn GlobalReAlloc(h: Ptr, size: Ptr, flags: u32) -> u64;
    fn GlobalFree(h: Ptr) -> u64;
    fn GlobalLock(h: (crate::handle::HGlobal)) -> crate::ptr::GuestPtr<u8>;
    fn GlobalUnlock(h: (crate::handle::HGlobal)) -> u32;
    fn GlobalSize(h: (crate::handle::HGlobal)) -> u64;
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
    fn GetModuleHandleW(name: Ptr) -> u64;
    fn GetProcAddress(module: (guest_common::handle::HModule), name: (crate::ptr::GuestPtr<u8>)) -> u64;
    fn GetUserDefaultLCID() -> u32;
    fn RaiseException(code: u32, flags: u32, n: u32, args: (crate::ptr::GuestPtr<nt_types::Ptr>)) -> ();
    fn LoadLibraryExW(name: (crate::ptr::GuestPtr<u16>), file: (guest_common::handle::Handle), flags: u32) -> guest_common::handle::HModule;
    fn FreeLibrary(module: Ptr) -> u32;
    fn MultiByteToWideChar(cp: u32, flags: u32, s: (crate::ptr::GuestPtr<u8>), n: i32, out: (crate::ptr::GuestPtr<u16>), room: i32) -> i32;
    fn WideCharToMultiByte(cp: u32, flags: u32, s: (crate::ptr::GuestPtr<u16>), n: i32, out: (crate::ptr::GuestPtr<u8>), room: i32, default: (crate::ptr::GuestPtr<u8>), used: (crate::ptr::GuestPtr<u32>)) -> i32;
    fn WriteFile(h: (guest_common::handle::FileHandle), buf: (crate::ptr::GuestPtr<u8>), n: u32, done: (crate::ptr::GuestPtr<u32>), at: (crate::ptr::GuestPtr<nt_types::abi::Overlapped>)) -> u32;
    fn DeleteFileW(name: (crate::ptr::GuestPtr<u16>)) -> u32;
    fn ExpandEnvironmentStringsW(from: Ptr, to: Ptr, n: u32) -> u32;
    fn TlsAlloc() -> u32;
    fn TlsGetValue(i: u32) -> u64;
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
    fn CoInitializeEx(reserved: Ptr, flags: u32) -> u32;
    fn CoUninitialize() -> ();
    fn CoTaskMemAlloc(n: Ptr) -> u64;
    fn CoTaskMemRealloc(p: Ptr, n: Ptr) -> u64;
    fn CoTaskMemFree(p: Ptr) -> ();
    fn PropVariantClear(v: (crate::ptr::GuestPtr<nt_types::abi::PropVariant>)) -> u32;
    fn ProgIDFromCLSID(clsid: (crate::ptr::GuestPtr<guest_common::com::Guid>), out: (crate::ptr::GuestPtr<crate::ptr::GuestPtr<u16>>)) -> u32;
    fn CoGetApartmentType(ty: Ptr, qualifier: Ptr) -> u32;
    fn CLSIDFromString(s: (crate::ptr::GuestPtr<u16>), out: (crate::ptr::GuestPtr<guest_common::com::Guid>)) -> u32;
    fn CoCreateInstance(clsid: (crate::ptr::GuestPtr<guest_common::com::Guid>), outer: (crate::ptr::GuestPtr<guest_common::com::IUnknown>), context: u32, iid: (crate::ptr::GuestPtr<guest_common::com::Guid>), out: (crate::ptr::GuestPtr<crate::ptr::GuestPtr<guest_common::com::IUnknown>>)) -> u32;
    fn CoCreateInstanceEx(clsid: (crate::ptr::GuestPtr<guest_common::com::Guid>), outer: (crate::ptr::GuestPtr<guest_common::com::IUnknown>), context: u32, server: (crate::ptr::GuestPtr<crate::parse::ServerInfo>), n: u32, results: (crate::ptr::GuestPtr<nt_types::abi::MultiQi>)) -> u32;
    fn CoGetClassObject(clsid: (crate::ptr::GuestPtr<guest_common::com::Guid>), context: u32, server: (crate::ptr::GuestPtr<crate::parse::ServerInfo>), iid: (crate::ptr::GuestPtr<guest_common::com::Guid>), out: (crate::ptr::GuestPtr<crate::ptr::GuestPtr<guest_common::com::IUnknown>>)) -> u32;
    fn CoMarshalInterface(stream: (crate::ptr::GuestPtr<guest_common::com::IStream>), iid: (crate::ptr::GuestPtr<guest_common::com::Guid>), object: (crate::ptr::GuestPtr<guest_common::com::IUnknown>), context: u32, dest: (crate::ptr::GuestPtr<u8>), flags: u32) -> u32;
    fn CoUnmarshalInterface(stream: (crate::ptr::GuestPtr<guest_common::com::IStream>), iid: (crate::ptr::GuestPtr<guest_common::com::Guid>), out: (crate::ptr::GuestPtr<crate::ptr::GuestPtr<guest_common::com::IUnknown>>)) -> u32;
    fn CoLockObjectExternal(unk: Ptr, lock: u32, last_releases: u32) -> u32;
    fn CreateStreamOnHGlobal(h: (crate::handle::HGlobal), free: u32, out: (crate::ptr::GuestPtr<crate::ptr::GuestPtr<guest_common::com::IStream>>)) -> u32;
}

guest_common::imports! { "minwine_user32", raw_user32;
    fn GetClipboardFormatNameW(format: u32, buf: (crate::ptr::GuestPtr<u16>), n: i32) -> i32;
    fn RegisterClipboardFormatW(name: (crate::ptr::GuestPtr<u16>)) -> u32;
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
    fn GetDC(hwnd: SPtr) -> u64;
    fn ReleaseDC(hwnd: SPtr, dc: Ptr) -> i32;
    fn GetKeyState(vk: i32) -> i16;
    fn GetCursorPos(pt: Ptr) -> u32;
    fn TranslateMessage(msg: Ptr) -> u32;
    fn DispatchMessageW(msg: Ptr) -> u64;
    fn PostQuitMessage(code: i32) -> ();
    fn WindowFromPoint(pt: u64) -> u64;
    fn GetAncestor(hwnd: SPtr, flags: u32) -> u64;
    fn GetDesktopWindow() -> u64;
    fn GetWindowThreadProcessId(hwnd: SPtr, pid: Ptr) -> u32;
    fn CallWindowProcW(proc: Ptr, hwnd: SPtr, msg: u32, wp: Ptr, lp: SPtr) -> u64;
    fn CloseClipboard() -> u32;
    fn CopyAcceleratorTableW(table: SPtr, entries: Ptr, n: i32) -> i32;
    fn EmptyClipboard() -> u32;
    fn EnumClipboardFormats(last: u32) -> u32;
    fn GetClipboardData(format: u32) -> u64;
    fn GetClipboardOwner() -> u64;
    fn GetIconInfo(icon: SPtr, info: Ptr) -> u32;
    fn DestroyIcon(icon: SPtr) -> u32;
    fn DrawIconEx(dc: SPtr, x: i32, y: i32, icon: SPtr, cx: i32, cy: i32, step: u32, brush: SPtr, flags: u32) -> u32;
    fn GetSystemMetrics(what: i32) -> i32;
    fn LoadIconW(module: Ptr, name: Ptr) -> u64;
    fn PrivateExtractIconsW(file: Ptr, index: i32, cx: i32, cy: i32, icons: Ptr, ids: Ptr, n: u32, flags: u32) -> u32;
    fn SystemParametersInfoW(action: u32, param: u32, p: Ptr, change: u32) -> u32;
    fn GetSubMenu(menu: SPtr, i: i32) -> u64;
    fn OpenClipboard(hwnd: SPtr) -> u32;
    fn SendMessageW(hwnd: SPtr, msg: u32, wp: Ptr, lp: SPtr) -> u64;
    fn SetClipboardData(format: u32, h: SPtr) -> u64;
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
    fn GetWindowLongW(hwnd: SPtr, index: i32) -> u32;
    fn SetWindowLongW(hwnd: SPtr, index: i32, value: i32) -> u32;
}

#[cfg(target_arch = "x86")]
pub fn GetWindowLongPtrW(hwnd: u64, index: i32) -> u64 {
    u64::from(GetWindowLongW(hwnd, index))
}

#[cfg(target_arch = "x86")]
pub fn SetWindowLongPtrW(hwnd: u64, index: i32, value: u64) -> u64 {
    u64::from(SetWindowLongW(hwnd, index, value as i32))
}

guest_common::process_heap!(RtlAllocateHeap, RtlReAllocateHeap, RtlFreeHeap);
guest_common::global_mem!(GlobalAlloc, GlobalReAlloc, GlobalFree);
guest_common::co_task_mem!(CoTaskMemAlloc, CoTaskMemRealloc, CoTaskMemFree);
guest_common::srw_locks!(
    RtlAcquireSRWLockExclusive,
    RtlReleaseSRWLockExclusive,
    RtlAcquireSRWLockShared,
    RtlReleaseSRWLockShared
);
