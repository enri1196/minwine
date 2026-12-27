//! Functions imported from our ntdll.dll, kernelbase.dll and combase.dll, through the
//! import libraries guest-build generates from their `exports.def`.
//!
//! Each import gets a safe wrapper of the same name: the arguments are
//! integers and guest pointers (numbers). On a host `cargo check` there is
//! nothing to link, so the wrappers are compiled to a fail-fast there.

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn RtlAllocateHeap(heap: Ptr, flags: u32, size: Ptr) -> u64;
    fn RtlReAllocateHeap(heap: Ptr, flags: u32, block: Ptr, size: Ptr) -> u64;
    fn RtlFreeHeap(heap: Ptr, flags: u32, ptr: Ptr) -> u8;
}

guest_common::imports! { "minwine_kernelbase", raw_kernelbase;
    fn GetProcessHeap() -> u64;
    fn GetLastError() -> u32;
    fn CompareStringW(lcid: u32, flags: u32, a: Ptr, an: i32, b: Ptr, bn: i32) -> i32;
    fn GetCalendarInfoW(lcid: u32, calendar: u32, what: u32, buf: Ptr, n: i32, value: Ptr) -> i32;
    fn GetCurrencyFormatW(lcid: u32, flags: u32, value: Ptr, fmt: Ptr, buf: Ptr, n: i32) -> i32;
    fn GetNumberFormatW(lcid: u32, flags: u32, value: Ptr, fmt: Ptr, buf: Ptr, n: i32) -> i32;
    fn LCMapStringW(lcid: u32, flags: u32, src: Ptr, sn: i32, dst: Ptr, dn: i32) -> i32;
    fn GetLocalTime(st: Ptr) -> ();
    fn GetLocaleInfoW(lcid: u32, what: u32, buf: Ptr, n: i32) -> i32;
    fn IsValidLocale(lcid: u32, flags: u32) -> u32;
    fn CloseHandle(h: SPtr) -> u32;
    fn CreateFileW(name: Ptr, access: u32, share: u32, sa: Ptr, how: u32, flags: u32, like: SPtr) -> u64;
    fn GetFileSizeEx(h: SPtr, out: Ptr) -> u32;
    fn GetModuleFileNameW(module: Ptr, buf: Ptr, n: u32) -> u32;
    fn GetModuleHandleW(name: Ptr) -> u64;
    fn MultiByteToWideChar(cp: u32, flags: u32, a: Ptr, an: i32, w: Ptr, wn: i32) -> i32;
    fn ReadFile(h: SPtr, buf: Ptr, n: u32, done: Ptr, ov: Ptr) -> u32;
    fn RegCloseKey(key: SPtr) -> i32;
    fn RegCreateKeyExW(
        key: SPtr, name: Ptr, reserved: u32, class: Ptr, options: u32, access: u32, sa: Ptr, out: Ptr, how: Ptr,
    ) -> i32;
    fn RegDeleteTreeW(key: SPtr, name: Ptr) -> i32;
    fn RegSetValueExW(key: SPtr, name: Ptr, reserved: u32, kind: u32, data: Ptr, n: u32) -> i32;
    fn WriteFile(h: SPtr, buf: Ptr, n: u32, done: Ptr, ov: Ptr) -> u32;
    fn FindResourceW(module: Ptr, name: Ptr, kind: Ptr) -> u64;
    fn FreeLibrary(module: Ptr) -> u32;
    fn GetFileAttributesW(name: Ptr) -> u32;
    fn GetFullPathNameW(name: Ptr, n: u32, buf: Ptr, file: Ptr) -> u32;
    fn GetSystemDirectoryW(buf: Ptr, n: u32) -> u32;
    fn LoadResource(module: Ptr, resource: Ptr) -> u64;
    fn LockResource(resource: Ptr) -> u64;
    fn RegEnumKeyExW(
        key: SPtr, i: u32, name: Ptr, n: Ptr, reserved: Ptr, class: Ptr, class_n: Ptr, time: Ptr,
    ) -> i32;
    fn RegOpenKeyExW(key: SPtr, name: Ptr, options: u32, access: u32, out: Ptr) -> i32;
    fn RegQueryValueExW(key: SPtr, name: Ptr, reserved: Ptr, kind: Ptr, data: Ptr, n: Ptr) -> i32;
    fn SearchPathW(path: Ptr, name: Ptr, extension: Ptr, n: u32, buf: Ptr, file: Ptr) -> u32;
    fn SizeofResource(module: Ptr, resource: Ptr) -> u32;
    fn GetProcAddress(module: Ptr, name: Ptr) -> u64;
    fn LoadLibraryExW(name: Ptr, file: Ptr, flags: u32) -> u64;
    fn WideCharToMultiByte(cp: u32, flags: u32, w: Ptr, wn: i32, a: Ptr, an: i32, default: Ptr, used: Ptr) -> i32;
}

// combase's `GetErrorInfo`, `SetErrorInfo` and `CreateErrorInfo` are
// reached by `lib.rs`'s import-form entries, which jump through
// `__imp_<name>`.
guest_common::imports! { "minwine_combase", raw_combase;
    fn CoCreateInstance(clsid: Ptr, outer: Ptr, context: u32, iid: Ptr, out: Ptr) -> u32;
    fn CoTaskMemAlloc(n: Ptr) -> u64;
    fn CoTaskMemFree(p: Ptr) -> ();
    fn GetErrorInfo(reserved: u32, out: Ptr) -> u32;
    fn SetErrorInfo(reserved: u32, info: Ptr) -> u32;
    fn CreateStreamOnHGlobal(h: SPtr, own: u32, out: Ptr) -> u32;
}

guest_common::process_heap!(RtlAllocateHeap, RtlReAllocateHeap, RtlFreeHeap);
guest_common::co_task_mem!(CoTaskMemAlloc, CoTaskMemFree);
