//! Functions imported from our kernelbase.dll, through the import library
//! guest-build generates from its `exports.def` (D435).
//!
//! Each import gets a safe wrapper of the same name: the arguments are
//! integers and guest pointers (numbers). On a host `cargo check` there is
//! nothing to link, so the wrappers are compiled to a fail-fast there.

guest_common::imports! { "minwine_kernelbase", raw_kernelbase;
    fn AcquireSRWLockExclusive(lock: Ptr) -> ();
    fn CloseHandle(h: SPtr) -> u32;
    fn CreateEventW(sa: Ptr, manual: u32, initial: u32, name: Ptr) -> SPtr as wide_s;
    fn CreateFileW(name: Ptr, access: u32, share: u32, sa: Ptr, creation: u32, flags: u32, template: SPtr) -> SPtr as wide_s;
    fn CreateThread(sa: Ptr, stack: Ptr, start: Ptr, parameter: Ptr, flags: u32, tid: Ptr) -> SPtr as wide_s;
    fn FreeLibrary(module: Ptr) -> u32;
    fn FreeLibraryAndExitThread(module: Ptr, code: u32) -> ();
    fn GetACP() -> u32;
    fn GetCurrentThreadId() -> u32;
    fn GetFileSizeEx(file: SPtr, size: Ptr) -> u32;
    fn GetFileTime(file: SPtr, created: Ptr, accessed: Ptr, written: Ptr) -> u32;
    fn GetModuleHandleExW(flags: u32, name: Ptr, out: Ptr) -> u32;
    fn GetModuleHandleW(name: Ptr) -> Ptr as wide;
    fn IsDBCSLeadByte(b: u8) -> u32;
    fn LocalAlloc(flags: u32, size: Ptr) -> Ptr as wide;
    fn LocalFree(mem: Ptr) -> Ptr as wide;
    fn GetModuleFileNameW(module: Ptr, buf: Ptr, size: u32) -> u32;
    fn SetLastError(e: u32) -> ();
    fn LoadLibraryExW(name: Ptr, file: SPtr, flags: u32) -> Ptr as wide;
    fn GetProcAddress(module: Ptr, name: Ptr) -> Ptr as wide;
    fn MultiByteToWideChar(cp: u32, flags: u32, src: Ptr, len: i32, dst: Ptr, dstlen: i32) -> i32;
    fn PathUnExpandEnvStringsW(path: Ptr, buf: Ptr, cch: u32) -> u32;
    fn ReadFile(file: SPtr, buf: Ptr, len: u32, done: Ptr, overlapped: Ptr) -> u32;
    fn RegCloseKey(key: SPtr) -> u32;
    fn RegCopyTreeW(from: SPtr, sub: Ptr, to: SPtr) -> u32;
    fn RegCreateKeyExW(key: SPtr, sub: Ptr, reserved: u32, class: Ptr, options: u32, sam: u32, sa: Ptr, out: Ptr, disposition: Ptr) -> u32;
    fn RegDeleteKeyExA(key: SPtr, sub: Ptr, sam: u32, reserved: u32) -> u32;
    fn RegDeleteKeyExW(key: SPtr, sub: Ptr, sam: u32, reserved: u32) -> u32;
    fn RegDeleteKeyValueA(key: SPtr, sub: Ptr, name: Ptr) -> u32;
    fn RegDeleteKeyValueW(key: SPtr, sub: Ptr, name: Ptr) -> u32;
    fn RegDeleteTreeA(key: SPtr, sub: Ptr) -> u32;
    fn RegDeleteTreeW(key: SPtr, sub: Ptr) -> u32;
    fn RegEnumKeyExA(key: SPtr, index: u32, name: Ptr, cch: Ptr, reserved: Ptr, class: Ptr, cch_class: Ptr, time: Ptr) -> u32;
    fn RegEnumKeyExW(key: SPtr, index: u32, name: Ptr, cch: Ptr, reserved: Ptr, class: Ptr, cch_class: Ptr, time: Ptr) -> u32;
    fn RegEnumValueA(key: SPtr, index: u32, name: Ptr, cch: Ptr, reserved: Ptr, kind: Ptr, data: Ptr, size: Ptr) -> u32;
    fn RegEnumValueW(key: SPtr, index: u32, name: Ptr, cch: Ptr, reserved: Ptr, kind: Ptr, data: Ptr, size: Ptr) -> u32;
    fn RegGetValueA(key: SPtr, sub: Ptr, name: Ptr, flags: u32, kind: Ptr, data: Ptr, size: Ptr) -> u32;
    fn RegGetValueW(key: SPtr, sub: Ptr, name: Ptr, flags: u32, kind: Ptr, data: Ptr, size: Ptr) -> u32;
    fn RegOpenKeyExA(key: SPtr, sub: Ptr, options: u32, sam: u32, out: Ptr) -> u32;
    fn RegOpenKeyExW(key: SPtr, sub: Ptr, options: u32, sam: u32, out: Ptr) -> u32;
    fn RegQueryInfoKeyA(key: SPtr, class: Ptr, cch_class: Ptr, reserved: Ptr, keys: Ptr, key_len: Ptr, class_len: Ptr, values: Ptr, value_len: Ptr, data_len: Ptr, descriptor: Ptr, time: Ptr) -> u32;
    fn RegQueryInfoKeyW(key: SPtr, class: Ptr, cch_class: Ptr, reserved: Ptr, keys: Ptr, key_len: Ptr, class_len: Ptr, values: Ptr, value_len: Ptr, data_len: Ptr, descriptor: Ptr, time: Ptr) -> u32;
    fn RegQueryValueExW(key: SPtr, name: Ptr, reserved: Ptr, kind: Ptr, data: Ptr, size: Ptr) -> u32;
    fn RegSetKeyValueA(key: SPtr, sub: Ptr, name: Ptr, kind: u32, data: Ptr, size: u32) -> u32;
    fn RegSetKeyValueW(key: SPtr, sub: Ptr, name: Ptr, kind: u32, data: Ptr, size: u32) -> u32;
    fn RegSetValueExW(key: SPtr, name: Ptr, reserved: u32, kind: u32, data: Ptr, size: u32) -> u32;
    fn ReleaseSRWLockExclusive(lock: Ptr) -> ();
    fn SetEvent(event: SPtr) -> u32;
    fn SetFileInformationByHandle(file: SPtr, class: u32, info: Ptr, size: u32) -> u32;
    fn StrToIntW(text: Ptr) -> i32;
    fn TlsAlloc() -> u32;
    fn TlsFree(index: u32) -> u32;
    fn TlsGetValue(index: u32) -> Ptr as wide;
    fn TlsSetValue(index: u32, value: Ptr) -> u32;
    fn WaitForMultipleObjects(count: u32, handles: Ptr, all: u32, ms: u32) -> u32;
    fn WideCharToMultiByte(cp: u32, flags: u32, src: Ptr, len: i32, dst: Ptr, dstlen: i32, default: Ptr, used: Ptr) -> i32;
    fn WriteFile(file: SPtr, buf: Ptr, len: u32, done: Ptr, overlapped: Ptr) -> u32;
    fn lstrlenW(text: Ptr) -> i32;
}

// shcore.dll's LocalBlock for the blocks it hands out (D682 item 1).
guest_common::local_mem!(LocalAlloc, LocalFree);
// COM's task memory, for the blocks whose user frees them (D1324).
guest_common::co_task_mem!(crate::late::CoTaskMemAlloc, crate::late::CoTaskMemFree);
