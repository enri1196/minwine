//! Functions imported from our ntdll.dll, kernelbase.dll, combase.dll and user32.dll, through the import libraries
//! guest-build generates from their `exports.def`.
//!
//! Each import gets a safe wrapper of the same name: the arguments are
//! integers and guest pointers (numbers). On a host `cargo check` there is
//! nothing to link, so the wrappers are compiled to a fail-fast there.

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn NtQueryKey(key: u64, class: u32, buf: u64, len: u32, result: u64) -> u32;
    fn NtAllocateVirtualMemory(process: u64, base: u64, zero_bits: u64, size: u64, kind: u32, protect: u32) -> u32;
    fn NtFreeVirtualMemory(process: u64, base: u64, size: u64, kind: u32) -> u32;
}

guest_common::imports! { "minwine_kernelbase", raw_kernelbase;
    fn RegOpenKeyExW(key: u64, sub: u64, options: u32, sam: u32, out: u64) -> u32;
    fn RegCreateKeyExW(key: u64, sub: u64, reserved: u32, class: u64, options: u32, sam: u32, sa: u64, out: u64, disp: u64) -> u32;
    fn RegOpenCurrentUser(sam: u32, out: u64) -> u32;
    fn RegCloseKey(key: u64) -> u32;
    fn RegGetValueW(key: u64, sub: u64, name: u64, flags: u32, ty: u64, data: u64, size: u64) -> u32;
    fn RegSetValueExW(key: u64, name: u64, reserved: u32, ty: u32, data: u64, size: u32) -> u32;
    fn ExpandEnvironmentStringsW(src: u64, dst: u64, size: u32) -> u32;
    fn GetEnvironmentVariableW(name: u64, buf: u64, size: u32) -> u32;
    fn GetFileAttributesW(name: u64) -> u32;
    fn CreateDirectoryW(name: u64, sa: u64) -> u32;
    fn GetWindowsDirectoryW(buf: u64, size: u32) -> u32;
    fn FindFirstFileW(name: u64, data: u64) -> u64;
    fn FindNextFileW(h: u64, data: u64) -> u32;
    fn FindClose(h: u64) -> u32;
    fn GetFileAttributesExW(name: u64, level: u32, info: u64) -> u32;
    fn GetFullPathNameW(name: u64, len: u32, buf: u64, file_part: u64) -> u32;
    fn CreateFileW(name: u64, access: u32, share: u32, sa: u64, disposition: u32, flags: u32, template: u64) -> u64;
    fn WriteFile(h: u64, buf: u64, len: u32, done: u64, overlapped: u64) -> u32;
    fn ReadFile(h: u64, buf: u64, len: u32, done: u64, overlapped: u64) -> u32;
    fn CloseHandle(h: u64) -> u32;
    fn DeleteFileW(name: u64) -> u32;
    fn GetDriveTypeW(root: u64) -> u32;
    fn GetVolumeInformationW(root: u64, name: u64, name_size: u32, serial: u64, max_comp: u64, flags: u64, fs: u64, fs_size: u32) -> u32;
    fn GetACP() -> u32;
    fn GetLastError() -> u32;
    fn SetLastError(e: u32) -> ();
    fn WideCharToMultiByte(cp: u32, flags: u32, src: u64, len: i32, dst: u64, cap: i32, default: u64, used: u64) -> i32;
    fn MultiByteToWideChar(cp: u32, flags: u32, src: u64, len: i32, dst: u64, cap: i32) -> i32;
    fn GlobalLock(mem: u64) -> u64;
    fn GlobalUnlock(mem: u64) -> u32;
    fn GlobalSize(mem: u64) -> u64;
    fn GlobalFree(mem: u64) -> u64;
    fn LocalAlloc(flags: u32, size: u64) -> u64;
    fn LocalFree(mem: u64) -> u64;
}

guest_common::imports! { "minwine_combase", raw_combase;
    fn CoTaskMemAlloc(size: u64) -> u64;
    fn CoTaskMemFree(p: u64) -> ();
    fn CoGetApartmentType(ty: u64, qualifier: u64) -> u32;
}

guest_common::imports! { "minwine_user32", raw_user32;
    fn IsWindow(hwnd: u64) -> u32;
    fn GetWindowLongPtrW(hwnd: u64, index: i32) -> u64;
    fn SetWindowLongPtrW(hwnd: u64, index: i32, value: u64) -> u64;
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
