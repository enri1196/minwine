//! Functions imported from our ntdll.dll and kernelbase.dll, through the
//! import libraries guest-build generates from their `exports.def`.
//!
//! Each import gets a safe wrapper of the same name: the arguments are
//! integers and guest pointers (numbers). On a host `cargo check` there is
//! nothing to link, so the wrappers are compiled to a fail-fast there.

guest_common::imports! { "minwine_kernelbase", raw_kernelbase;
    fn CloseHandle(h: SPtr) -> u32;
    fn CreateFileMappingW(file: SPtr, sa: Ptr, protect: u32, hi: u32, lo: u32, name: Ptr) -> SPtr as wide_s;
    fn DuplicateHandle(from: SPtr, h: SPtr, to: SPtr, out: Ptr, access: u32, inherit: u32, options: u32) -> u32;
    fn GetCurrentProcessId() -> u32;
    fn MapViewOfFile(section: SPtr, access: u32, hi: u32, lo: u32, size: Ptr) -> Ptr as wide;
    fn OpenProcess(access: u32, inherit: u32, pid: u32) -> SPtr as wide_s;
    fn UnmapViewOfFile(view: Ptr) -> u32;
    fn GetFileAttributesW(name: Ptr) -> u32;
    fn GetFileAttributesA(name: Ptr) -> u32;
    fn GetLastError() -> u32;
    fn GetVersionExW(info: Ptr) -> u32;
    fn SetLastError(e: u32) -> ();
    fn MultiByteToWideChar(cp: u32, flags: u32, src: Ptr, len: i32, dst: Ptr, dstlen: i32) -> i32;
    fn PathIsUNCW(path: Ptr) -> u32;
    fn PathIsUNCA(path: Ptr) -> u32;
    fn RegOpenKeyExW(key: SPtr, sub: Ptr, options: u32, sam: u32, out: Ptr) -> u32;
    fn RegCloseKey(key: SPtr) -> u32;
    fn RegGetValueW(key: SPtr, sub: Ptr, name: Ptr, flags: u32, ty: Ptr, data: Ptr, size: Ptr) -> u32;
    fn GetLocaleInfoW(lcid: u32, lctype: u32, buf: Ptr, cch: i32) -> i32;
    fn WideCharToMultiByte(cp: u32, flags: u32, src: Ptr, len: i32, dst: Ptr, cap: i32, default: Ptr, used: Ptr) -> i32;
    fn LoadLibraryExW(name: Ptr, file: SPtr, flags: u32) -> Ptr as wide;
    fn GetProcAddress(module: Ptr, name: Ptr) -> Ptr as wide;
    fn SetFileAttributesW(name: Ptr, attributes: u32) -> u32;
    fn SetFileAttributesA(name: Ptr, attributes: u32) -> u32;
    fn GetSystemDirectoryW(buf: Ptr, size: u32) -> u32;
    fn GetWindowsDirectoryW(buf: Ptr, size: u32) -> u32;
    fn GetEnvironmentVariableW(name: Ptr, buf: Ptr, size: u32) -> u32;
    fn FindFirstFileW(name: Ptr, data: Ptr) -> SPtr as wide_s;
    fn FindNextFileW(h: SPtr, data: Ptr) -> u32;
    fn FindClose(h: SPtr) -> u32;
    fn LCMapStringW(lcid: u32, flags: u32, src: Ptr, n: i32, dst: Ptr, cap: i32) -> i32;
    fn StrCmpIW(a: Ptr, b: Ptr) -> i32;
    fn RegCreateKeyExW(key: SPtr, sub: Ptr, reserved: u32, class: Ptr, options: u32, sam: u32, attributes: Ptr, out: Ptr, how: Ptr) -> u32;
    fn RegEnumValueA(key: SPtr, index: u32, name: Ptr, cch: Ptr, reserved: Ptr, kind: Ptr, data: Ptr, size: Ptr) -> u32;
    fn RegEnumValueW(key: SPtr, index: u32, name: Ptr, cch: Ptr, reserved: Ptr, kind: Ptr, data: Ptr, size: Ptr) -> u32;
    fn RegQueryInfoKeyA(key: SPtr, class: Ptr, cch_class: Ptr, reserved: Ptr, keys: Ptr, key_len: Ptr, class_len: Ptr, values: Ptr, value_len: Ptr, data_len: Ptr, descriptor: Ptr, time: Ptr) -> u32;
    fn RegQueryInfoKeyW(key: SPtr, class: Ptr, cch_class: Ptr, reserved: Ptr, keys: Ptr, key_len: Ptr, class_len: Ptr, values: Ptr, value_len: Ptr, data_len: Ptr, descriptor: Ptr, time: Ptr) -> u32;
    fn RegEnumKeyExW(key: SPtr, index: u32, name: Ptr, cch: Ptr, reserved: Ptr, class: Ptr, cch_class: Ptr, time: Ptr) -> u32;
    fn SearchPathW(path: Ptr, name: Ptr, ext: Ptr, units: u32, buffer: Ptr, part: Ptr) -> u32;
    fn GetFileVersionInfoSizeW(name: Ptr, handle: Ptr) -> u32;
    fn GetFileVersionInfoW(name: Ptr, handle: u32, size: u32, data: Ptr) -> u32;
    fn VerQueryValueW(block: Ptr, sub: Ptr, out: Ptr, len: Ptr) -> u32;
    fn SHLoadIndirectString(from: Ptr, to: Ptr, cch: u32, reserved: Ptr) -> u32;
    fn FileTimeToLocalFileTime(time: Ptr, local: Ptr) -> u32;
    fn FileTimeToSystemTime(time: Ptr, system: Ptr) -> u32;
    fn FormatMessageA(flags: u32, source: Ptr, id: u32, language: u32, buffer: Ptr, size: u32, args: Ptr) -> u32;
    fn FormatMessageW(flags: u32, source: Ptr, id: u32, language: u32, buffer: Ptr, size: u32, args: Ptr) -> u32;
    fn GetDateFormatW(lcid: u32, flags: u32, time: Ptr, picture: Ptr, buf: Ptr, cch: i32) -> i32;
    fn GetTimeFormatW(lcid: u32, flags: u32, time: Ptr, picture: Ptr, buf: Ptr, cch: i32) -> i32;
    fn GetSystemTimeAsFileTime(time: Ptr) -> ();
    fn LoadStringW(module: Ptr, id: u32, buf: Ptr, cch: i32) -> i32;
    fn LocalAlloc(flags: u32, size: Ptr) -> Ptr as wide;
    fn LocalFree(p: Ptr) -> Ptr as wide;
    fn SHRegGetBoolUSValueW(path: Ptr, name: Ptr, ignore: u32, default: u32) -> u32;
    fn SHRegOpenUSKeyW(path: Ptr, sam: u32, relative: SPtr, out: Ptr, ignore: u32) -> u32;
    fn SHRegSetUSValueW(path: Ptr, name: Ptr, kind: u32, data: Ptr, size: u32, flags: u32) -> u32;
    fn StrChrIA(t: Ptr, c: u16) -> Ptr as wide;
    fn StrChrIW(t: Ptr, c: u16) -> Ptr as wide;
    fn StrIsIntlEqualA(case: u32, a: Ptr, b: Ptr, n: i32) -> u32;
    fn StrIsIntlEqualW(case: u32, a: Ptr, b: Ptr, n: i32) -> u32;
}

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn RtlAllocateHeap(heap: SPtr, flags: u32, size: Ptr) -> Ptr as wide;
    fn RtlFreeHeap(heap: SPtr, flags: u32, ptr: Ptr) -> u8;
    fn RtlGetVersion(info: Ptr) -> i32;
}

guest_common::process_heap!(RtlAllocateHeap, RtlFreeHeap);
guest_common::local_mem!(LocalAlloc, LocalFree);
guest_common::co_task_mem!(crate::late::CoTaskMemAlloc, crate::late::CoTaskMemFree);

/// `INVALID_HANDLE_VALUE` as a function returns it: 32 bits in 32-bit code.
pub const INVALID_HANDLE: u64 = u64::MAX;
