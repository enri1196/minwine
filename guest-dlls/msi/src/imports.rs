//! Functions imported from our ntdll.dll and kernelbase.dll, through the
//! import libraries guest-build generates from their `exports.def`.
//!
//! Each import gets a safe wrapper of the same name: the arguments are
//! integers and guest pointers (numbers). On a host `cargo check` there is
//! nothing to link, so the wrappers are compiled to a fail-fast there.

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn RtlAllocateHeap(heap: u64, flags: u32, size: u64) -> u64;
    fn RtlFreeHeap(heap: u64, flags: u32, ptr: u64) -> u8;
}

guest_common::imports! { "minwine_kernelbase", raw_kernelbase;
    fn CreateFileW(name: u64, access: u32, share: u32, sa: u64, disposition: u32, flags: u32, template: u64) -> u64;
    fn CloseHandle(handle: u64) -> u32;
    fn MultiByteToWideChar(cp: u32, flags: u32, src: u64, src_len: i32, dst: u64, dst_len: i32) -> i32;
    fn WideCharToMultiByte(
        cp: u32,
        flags: u32,
        src: u64,
        src_len: i32,
        dst: u64,
        dst_len: i32,
        default: u64,
        used_default: u64,
    ) -> i32;
    fn GetLastError() -> u32;
    fn ReadFile(file: u64, buf: u64, len: u32, read: u64, overlapped: u64) -> u32;
    fn WriteFile(file: u64, buf: u64, len: u32, written: u64, overlapped: u64) -> u32;
    fn GetFileSizeEx(file: u64, size: u64) -> u32;
    fn SetFilePointerEx(file: u64, distance: i64, new: u64, method: u32) -> u32;
    fn GetFileAttributesExW(name: u64, level: u32, info: u64) -> u32;
    fn GetFullPathNameW(name: u64, len: u32, buf: u64, file_part: u64) -> u32;
    fn MoveFileExW(from: u64, to: u64, flags: u32) -> u32;
    fn CopyFileW(from: u64, to: u64, fail_if_exists: u32) -> u32;
    fn DeleteFileW(name: u64) -> u32;
    fn CreateDirectoryW(name: u64, sa: u64) -> u32;
    fn RemoveDirectoryW(name: u64) -> u32;
    fn FindFirstFileW(name: u64, data: u64) -> u64;
    fn FindNextFileW(find: u64, data: u64) -> u32;
    fn FindClose(find: u64) -> u32;
    fn GetFileVersionInfoSizeExW(flags: u32, name: u64, handle: u64) -> u32;
    fn GetFileVersionInfoExW(flags: u32, name: u64, handle: u32, len: u32, data: u64) -> u32;
    fn VerQueryValueW(block: u64, sub_block: u64, buf: u64, len: u64) -> u32;
    fn GetLocalTime(time: u64) -> ();
    fn LoadLibraryExW(name: u64, file: u64, flags: u32) -> u64;
    fn GetProcAddress(module: u64, name: u64) -> u64;
    fn FreeLibrary(module: u64) -> u32;
    fn CreateProcessW(
        application: u64,
        command_line: u64,
        process_sa: u64,
        thread_sa: u64,
        inherit: u32,
        flags: u32,
        environment: u64,
        directory: u64,
        startup: u64,
        info: u64,
    ) -> u32;
    fn WaitForSingleObject(handle: u64, ms: u32) -> u32;
    fn GetExitCodeProcess(process: u64, code: u64) -> u32;
    fn GetEnvironmentStringsW() -> u64;
    fn FreeEnvironmentStringsW(block: u64) -> u32;
    fn GetNativeSystemInfo(info: u64) -> ();
    fn GetVersionExW(info: u64) -> u32;
    fn GetUserDefaultLCID() -> u32;
    fn GetSystemDefaultUILanguage() -> u16;
    fn OpenProcessToken(process: u64, access: u32, token: u64) -> u32;
    fn GetTokenInformation(token: u64, class: u32, info: u64, length: u32, ret: u64) -> u32;
    fn RegOpenKeyExW(key: u64, sub_key: u64, options: u32, sam: u32, out: u64) -> u32;
    fn RegCreateKeyExW(
        key: u64,
        sub_key: u64,
        reserved: u32,
        class: u64,
        options: u32,
        sam: u32,
        sa: u64,
        out: u64,
        disposition: u64,
    ) -> u32;
    fn RegCloseKey(key: u64) -> u32;
    fn RegQueryValueExW(key: u64, name: u64, reserved: u64, ty: u64, data: u64, len: u64) -> u32;
    fn RegSetValueExW(key: u64, name: u64, reserved: u32, ty: u32, data: u64, len: u32) -> u32;
    fn RegDeleteValueW(key: u64, name: u64) -> u32;
    fn RegDeleteTreeW(key: u64, sub_key: u64) -> u32;
    fn RegDeleteKeyExW(key: u64, sub_key: u64, sam: u32, reserved: u32) -> u32;
    fn RegEnumKeyExW(key: u64, index: u32, name: u64, len: u64, reserved: u64, class: u64, class_len: u64, time: u64) -> u32;
    fn RegEnumValueW(key: u64, index: u32, name: u64, len: u64, reserved: u64, ty: u64, data: u64, data_len: u64) -> u32;
}

// msi.dll's ProcessHeap over the two heap imports above (D682 item 2): its
// handle objects, records' strings and the host's answers.
guest_common::process_heap!(RtlAllocateHeap, RtlFreeHeap);
