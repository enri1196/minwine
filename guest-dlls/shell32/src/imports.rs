//! Functions imported from our ntdll.dll, kernelbase.dll, combase.dll and user32.dll, through the import libraries
//! guest-build generates from their `exports.def`.
//!
//! Each import gets a safe wrapper of the same name: the arguments are
//! integers and guest pointers (numbers). On a host `cargo check` there is
//! nothing to link, so the wrappers are compiled to a fail-fast there.

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn NtQueryKey(key: SPtr, class: u32, buf: Ptr, len: u32, result: Ptr) -> u32;
    fn NtAllocateVirtualMemory(process: SPtr, base: Ptr, zero_bits: Ptr, size: Ptr, kind: u32, protect: u32) -> u32;
    fn NtFreeVirtualMemory(process: SPtr, base: Ptr, size: Ptr, kind: u32) -> u32;
}

guest_common::imports! { "minwine_kernelbase", raw_kernelbase;
    fn RegOpenKeyExW(key: SPtr, sub: Ptr, options: u32, sam: u32, out: Ptr) -> u32;
    fn RegCreateKeyExW(key: SPtr, sub: Ptr, reserved: u32, class: Ptr, options: u32, sam: u32, sa: Ptr, out: Ptr, disp: Ptr) -> u32;
    fn CreateWellKnownSid(ty: u32, domain: Ptr, sid: Ptr, size: Ptr) -> u32;
    fn CheckTokenMembership(token: SPtr, sid: Ptr, member: Ptr) -> u32;
    fn RegOpenCurrentUser(sam: u32, out: Ptr) -> u32;
    fn RegCloseKey(key: SPtr) -> u32;
    fn RegGetValueW(key: SPtr, sub: Ptr, name: Ptr, flags: u32, ty: Ptr, data: Ptr, size: Ptr) -> u32;
    fn RegSetValueExW(key: SPtr, name: Ptr, reserved: u32, ty: u32, data: Ptr, size: u32) -> u32;
    fn ExpandEnvironmentStringsW(src: Ptr, dst: Ptr, size: u32) -> u32;
    fn GetEnvironmentVariableW(name: Ptr, buf: Ptr, size: u32) -> u32;
    fn GetFileAttributesW(name: Ptr) -> u32;
    fn SetFileAttributesW(name: Ptr, attributes: u32) -> u32;
    fn RemoveDirectoryW(name: Ptr) -> u32;
    fn MoveFileExW(from: Ptr, to: Ptr, flags: u32) -> u32;
    fn CopyFileW(from: Ptr, to: Ptr, fail_if_exists: u32) -> u32;
    fn CreateDirectoryW(name: Ptr, sa: Ptr) -> u32;
    fn GetWindowsDirectoryW(buf: Ptr, size: u32) -> u32;
    fn FindFirstFileW(name: Ptr, data: Ptr) -> u64;
    fn FindFirstFileA(name: Ptr, data: Ptr) -> u64;
    fn FindNextFileW(h: SPtr, data: Ptr) -> u32;
    fn FindClose(h: SPtr) -> u32;
    fn GetFileAttributesExW(name: Ptr, level: u32, info: Ptr) -> u32;
    fn GetFullPathNameW(name: Ptr, len: u32, buf: Ptr, file_part: Ptr) -> u32;
    fn CreateFileW(name: Ptr, access: u32, share: u32, sa: Ptr, disposition: u32, flags: u32, template: SPtr) -> u64;
    fn WriteFile(h: SPtr, buf: Ptr, len: u32, done: Ptr, overlapped: Ptr) -> u32;
    fn ReadFile(h: SPtr, buf: Ptr, len: u32, done: Ptr, overlapped: Ptr) -> u32;
    fn CloseHandle(h: SPtr) -> u32;
    fn DeleteFileW(name: Ptr) -> u32;
    fn GetDriveTypeW(root: Ptr) -> u32;
    fn GetCurrentDirectoryW(size: u32, buf: Ptr) -> u32;
    fn SearchPathW(path: Ptr, name: Ptr, ext: Ptr, size: u32, buf: Ptr, file_part: Ptr) -> u32;
    fn CreateProcessW(app: Ptr, line: Ptr, process: Ptr, thread: Ptr, inherit: u32, flags: u32, env: Ptr, dir: Ptr, si: Ptr, pi: Ptr) -> u32;
    fn InitializeProcThreadAttributeList(list: Ptr, count: u32, flags: u32, size: Ptr) -> u32;
    fn UpdateProcThreadAttribute(list: Ptr, flags: u32, attribute: Ptr, value: Ptr, size: Ptr, previous: Ptr, ret: Ptr) -> u32;
    fn GetVolumeInformationW(root: Ptr, name: Ptr, name_size: u32, serial: Ptr, max_comp: Ptr, flags: Ptr, fs: Ptr, fs_size: u32) -> u32;
    fn GetACP() -> u32;
    fn LoadLibraryExW(name: Ptr, file: SPtr, flags: u32) -> u64;
    fn GetProcAddress(module: Ptr, name: Ptr) -> u64;
    fn GetLastError() -> u32;
    fn SetLastError(e: u32) -> ();
    fn WideCharToMultiByte(cp: u32, flags: u32, src: Ptr, len: i32, dst: Ptr, cap: i32, default: Ptr, used: Ptr) -> i32;
    fn MultiByteToWideChar(cp: u32, flags: u32, src: Ptr, len: i32, dst: Ptr, cap: i32) -> i32;
    fn GlobalLock(mem: Ptr) -> u64;
    fn GlobalUnlock(mem: Ptr) -> u32;
    fn GlobalSize(mem: Ptr) -> u64;
    fn GlobalFree(mem: Ptr) -> u64;
    fn LocalAlloc(flags: u32, size: Ptr) -> u64;
    fn LocalFree(mem: Ptr) -> u64;
}

guest_common::imports! { "minwine_combase", raw_combase;
    fn CoTaskMemAlloc(size: Ptr) -> u64;
    fn CoTaskMemFree(p: Ptr) -> ();
    fn PropVariantCopy(dst: Ptr, src: Ptr) -> u32;
    fn PropVariantClear(v: Ptr) -> u32;
    fn CoGetMalloc(context: u32, out: Ptr) -> u32;
    fn CoGetApartmentType(ty: Ptr, qualifier: Ptr) -> u32;
}

guest_common::imports! { "minwine_user32", raw_user32;
    fn IsWindow(hwnd: SPtr) -> u32;
    fn MessageBoxW(owner: SPtr, text: Ptr, caption: Ptr, kind: u32) -> i32;
    fn PrivateExtractIconsW(file: Ptr, index: i32, cx: i32, cy: i32, icons: Ptr, ids: Ptr, count: u32, flags: u32) -> u32;
}

// The `LongPtr` forms are exports of the 64-bit user32 only; the 32-bit one's
// `Long` forms move a pointer (D1109).
#[cfg(not(target_arch = "x86"))]
guest_common::imports! { "minwine_user32", raw_user32_long;
    fn GetWindowLongPtrW(hwnd: u64, index: i32) -> u64;
    fn SetWindowLongPtrW(hwnd: u64, index: i32, value: u64) -> u64;
}

#[cfg(target_arch = "x86")]
guest_common::imports! { "minwine_user32", raw_user32_long;
    fn GetWindowLongW(hwnd: SPtr, index: i32) -> u32;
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

// shell32.dll's owners for the blocks it hands out or takes back (D682
// item 1): ID lists, items and strings in COM task memory, the HDROP
// (GlobalFree), and a LocalAlloc scratch.
guest_common::co_task_mem!(CoTaskMemAlloc, CoTaskMemFree);
guest_common::local_mem!(LocalAlloc, LocalFree);
guest_common::global_mem!(free: GlobalFree);
// SHAddToRecentDocs' scratch: the path in the code page and the link's
// bytes, written as Rust slices before they reach the file (D748).
guest_common::virtual_memory!(NtAllocateVirtualMemory, NtFreeVirtualMemory);
