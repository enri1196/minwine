//! Functions imported from our ntdll.dll and kernelbase.dll, through the
//! import libraries guest-build generates from their `exports.def`.
//!
//! Each import gets a safe wrapper of the same name: the arguments are
//! integers and guest pointers (numbers). On a host `cargo check` there is
//! nothing to link, so the wrappers are compiled to a fail-fast there.

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn RtlAllocateHeap(heap: Ptr, flags: u32, size: Ptr) -> u64;
    fn RtlFreeHeap(heap: Ptr, flags: u32, ptr: Ptr) -> u8;
}

guest_common::imports! { "minwine_kernelbase", raw_kernelbase;
    fn CreateFileW(name: Ptr, access: u32, share: u32, sa: Ptr, disposition: u32, flags: u32, template: Ptr) -> u64;
    fn CloseHandle(handle: SPtr) -> u32;
    fn MultiByteToWideChar(cp: u32, flags: u32, src: Ptr, src_len: i32, dst: Ptr, dst_len: i32) -> i32;
    fn WideCharToMultiByte(
        cp: u32,
        flags: u32,
        src: Ptr,
        src_len: i32,
        dst: Ptr,
        dst_len: i32,
        default: Ptr,
        used_default: Ptr,
    ) -> i32;
    fn GetLastError() -> u32;
    fn ReadFile(file: SPtr, buf: Ptr, len: u32, read: Ptr, overlapped: Ptr) -> u32;
    fn WriteFile(file: SPtr, buf: Ptr, len: u32, written: Ptr, overlapped: Ptr) -> u32;
    fn GetFileSizeEx(file: SPtr, size: Ptr) -> u32;
    fn SetFilePointerEx(file: SPtr, distance: i64, new: Ptr, method: u32) -> u32;
    fn GetFileAttributesExW(name: Ptr, level: u32, info: Ptr) -> u32;
    fn GetFullPathNameW(name: Ptr, len: u32, buf: Ptr, file_part: Ptr) -> u32;
    fn MoveFileExW(from: Ptr, to: Ptr, flags: u32) -> u32;
    fn CopyFileW(from: Ptr, to: Ptr, fail_if_exists: u32) -> u32;
    fn DeleteFileW(name: Ptr) -> u32;
    fn CreateDirectoryW(name: Ptr, sa: Ptr) -> u32;
    fn RemoveDirectoryW(name: Ptr) -> u32;
    fn FindFirstFileW(name: Ptr, data: Ptr) -> u64;
    fn FindNextFileW(find: Ptr, data: Ptr) -> u32;
    fn FindClose(find: Ptr) -> u32;
    fn GetFileVersionInfoSizeExW(flags: u32, name: Ptr, handle: SPtr) -> u32;
    fn GetFileVersionInfoExW(flags: u32, name: Ptr, handle: u32, len: u32, data: Ptr) -> u32;
    fn VerQueryValueW(block: Ptr, sub_block: Ptr, buf: Ptr, len: Ptr) -> u32;
    fn Wow64DisableWow64FsRedirection(old: Ptr) -> u32;
    fn Wow64RevertWow64FsRedirection(old: Ptr) -> u32;
    fn GetWindowsDirectoryW(buf: Ptr, size: u32) -> u32;
    fn GetLocalTime(time: Ptr) -> ();
    fn LoadLibraryExW(name: Ptr, file: SPtr, flags: u32) -> u64;
    fn GetProcAddress(module: Ptr, name: Ptr) -> u64;
    fn FreeLibrary(module: Ptr) -> u32;
    fn CreatePipe(read: Ptr, write: Ptr, sa: Ptr, size: u32) -> u32;
    fn SetHandleInformation(handle: SPtr, mask: u32, flags: u32) -> u32;
    fn CreateProcessW(
        application: Ptr,
        command_line: Ptr,
        process_sa: Ptr,
        thread_sa: Ptr,
        inherit: u32,
        flags: u32,
        environment: Ptr,
        directory: Ptr,
        startup: Ptr,
        info: Ptr,
    ) -> u32;
    fn WaitForSingleObject(handle: SPtr, ms: u32) -> u32;
    fn GetExitCodeProcess(process: SPtr, code: Ptr) -> u32;
    fn GetEnvironmentStringsW() -> u64;
    fn FreeEnvironmentStringsW(block: Ptr) -> u32;
    fn GetNativeSystemInfo(info: Ptr) -> ();
    fn GetVersionExW(info: Ptr) -> u32;
    fn GetUserDefaultLCID() -> u32;
    fn GetSystemDefaultUILanguage() -> u16;
    fn OpenProcessToken(process: SPtr, access: u32, token: SPtr) -> u32;
    fn GetTokenInformation(token: SPtr, class: u32, info: Ptr, length: u32, ret: Ptr) -> u32;
    fn RegOpenKeyExW(key: SPtr, sub_key: Ptr, options: u32, sam: u32, out: Ptr) -> u32;
    fn RegCreateKeyExW(
        key: SPtr,
        sub_key: Ptr,
        reserved: u32,
        class: Ptr,
        options: u32,
        sam: u32,
        sa: Ptr,
        out: Ptr,
        disposition: Ptr,
    ) -> u32;
    fn RegCloseKey(key: SPtr) -> u32;
    fn RegQueryValueExW(key: SPtr, name: Ptr, reserved: Ptr, ty: Ptr, data: Ptr, len: Ptr) -> u32;
    fn RegSetValueExW(key: SPtr, name: Ptr, reserved: u32, ty: u32, data: Ptr, len: u32) -> u32;
    fn RegDeleteValueW(key: SPtr, name: Ptr) -> u32;
    fn RegDeleteTreeW(key: SPtr, sub_key: Ptr) -> u32;
    fn RegDeleteKeyExW(key: SPtr, sub_key: Ptr, sam: u32, reserved: u32) -> u32;
    fn RegEnumKeyExW(key: SPtr, index: u32, name: Ptr, len: Ptr, reserved: Ptr, class: Ptr, class_len: Ptr, time: Ptr) -> u32;
    fn RegEnumValueW(key: SPtr, index: u32, name: Ptr, len: Ptr, reserved: Ptr, ty: Ptr, data: Ptr, data_len: Ptr) -> u32;
}

// msi.dll's ProcessHeap over the two heap imports above (D682 item 2): its
// handle objects, records' strings and the host's answers.
guest_common::process_heap!(RtlAllocateHeap, RtlFreeHeap);
