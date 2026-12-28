//! Functions imported from our ntdll.dll and kernelbase.dll, through the
//! import libraries guest-build generates from their `exports.def`.
//!
//! Each import gets a safe wrapper of the same name: the arguments are
//! integers, handles and guest pointers. On a host `cargo check` there is
//! nothing to link, so the wrappers are compiled to a fail-fast there.

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn RtlAllocateHeap(heap: Ptr, flags: u32, size: Ptr) -> Ptr as wide;
    fn RtlFreeHeap(heap: Ptr, flags: u32, ptr: Ptr) -> u8;
    fn RtlAcquireSRWLockShared(lock: Ptr) -> ();
    fn RtlReleaseSRWLockShared(lock: Ptr) -> ();
    fn RtlAcquireSRWLockExclusive(lock: Ptr) -> ();
    fn RtlReleaseSRWLockExclusive(lock: Ptr) -> ();
}

guest_common::imports! { "minwine_kernelbase", raw_kernelbase;
    fn CreateFileW(
        name: (crate::ptr::GuestPtr<u16>), access: u32, share: u32,
        sa: (crate::ptr::GuestPtr<nt_types::abi::SecurityAttributes>), disposition: u32, flags: u32,
        template: (crate::handle::Handle),
    ) -> crate::handle::Handle;
    fn CloseHandle(handle: (crate::handle::Handle)) -> u32;
    fn MultiByteToWideChar(
        cp: u32, flags: u32, src: (crate::ptr::GuestPtr<u8>), src_len: i32, dst: (crate::ptr::GuestPtr<u16>),
        dst_len: i32,
    ) -> i32;
    fn WideCharToMultiByte(
        cp: u32, flags: u32, src: (crate::ptr::GuestPtr<u16>), src_len: i32, dst: (crate::ptr::GuestPtr<u8>),
        dst_len: i32, default: (crate::ptr::GuestPtr<u8>), used_default: (crate::ptr::GuestPtr<u32>),
    ) -> i32;
    fn GetLastError() -> u32;
    fn GetCurrentThreadId() -> u32;
    fn ReadFile(
        file: (crate::handle::Handle), buf: (crate::ptr::GuestPtr<u8>), len: u32, read: (crate::ptr::GuestPtr<u32>),
        overlapped: Ptr,
    ) -> u32;
    fn WriteFile(
        file: (crate::handle::Handle), buf: (crate::ptr::GuestPtr<u8>), len: u32,
        written: (crate::ptr::GuestPtr<u32>), overlapped: Ptr,
    ) -> u32;
    fn GetFileSizeEx(file: (crate::handle::Handle), size: (crate::ptr::GuestPtr<i64>)) -> u32;
    fn SetFilePointerEx(
        file: (crate::handle::Handle), distance: i64, new: (crate::ptr::GuestPtr<i64>), method: u32,
    ) -> u32;
    fn GetFileAttributesExW(
        name: (crate::ptr::GuestPtr<u16>), level: u32,
        info: (crate::ptr::GuestPtr<nt_types::abi::Win32FileAttributeData>),
    ) -> u32;
    fn GetFullPathNameW(
        name: (crate::ptr::GuestPtr<u16>), len: u32, buf: (crate::ptr::GuestPtr<u16>),
        file_part: (crate::ptr::GuestPtr<crate::ptr::GuestPtr<u16>>),
    ) -> u32;
    fn MoveFileExW(from: (crate::ptr::GuestPtr<u16>), to: (crate::ptr::GuestPtr<u16>), flags: u32) -> u32;
    fn CopyFileW(from: (crate::ptr::GuestPtr<u16>), to: (crate::ptr::GuestPtr<u16>), fail_if_exists: u32) -> u32;
    fn DeleteFileW(name: (crate::ptr::GuestPtr<u16>)) -> u32;
    fn CreateDirectoryW(
        name: (crate::ptr::GuestPtr<u16>), sa: (crate::ptr::GuestPtr<nt_types::abi::SecurityAttributes>),
    ) -> u32;
    fn RemoveDirectoryW(name: (crate::ptr::GuestPtr<u16>)) -> u32;
    fn FindFirstFileW(
        name: (crate::ptr::GuestPtr<u16>), data: (crate::ptr::GuestPtr<nt_types::abi::Win32FindDataW>),
    ) -> crate::handle::Handle;
    fn FindNextFileW(
        search: (crate::handle::Handle), data: (crate::ptr::GuestPtr<nt_types::abi::Win32FindDataW>),
    ) -> u32;
    fn FindClose(search: (crate::handle::Handle)) -> u32;
    fn GetFileVersionInfoSizeExW(
        flags: u32, name: (crate::ptr::GuestPtr<u16>), handle: (crate::ptr::GuestPtr<u32>),
    ) -> u32;
    fn GetFileVersionInfoExW(
        flags: u32, name: (crate::ptr::GuestPtr<u16>), handle: u32, len: u32, data: (crate::ptr::GuestPtr<u8>),
    ) -> u32;
    fn VerQueryValueW(
        block: (crate::ptr::GuestPtr<u8>), sub_block: (crate::ptr::GuestPtr<u16>),
        buf: (crate::ptr::GuestPtr<crate::ptr::GuestPtr<u8>>), len: (crate::ptr::GuestPtr<u32>),
    ) -> u32;
    fn Wow64DisableWow64FsRedirection(old: (crate::ptr::GuestPtr<crate::handle::RedirectionState>)) -> u32;
    fn Wow64RevertWow64FsRedirection(old: (crate::handle::RedirectionState)) -> u32;
    fn GetWindowsDirectoryW(buf: (crate::ptr::GuestPtr<u16>), size: u32) -> u32;
    fn GetLocalTime(time: (crate::ptr::GuestPtr<nt_types::abi::SystemTime>)) -> ();
    fn LoadLibraryExW(
        name: (crate::ptr::GuestPtr<u16>), file: (crate::handle::Handle), flags: u32,
    ) -> crate::handle::HModule;
    fn GetProcAddress(module: (crate::handle::HModule), name: (crate::ptr::GuestPtr<u8>)) -> Ptr as wide;
    fn FreeLibrary(module: (crate::handle::HModule)) -> u32;
    fn CreatePipe(
        read: (crate::ptr::GuestPtr<crate::handle::Handle>), write: (crate::ptr::GuestPtr<crate::handle::Handle>),
        sa: (crate::ptr::GuestPtr<nt_types::abi::SecurityAttributes>), size: u32,
    ) -> u32;
    fn SetHandleInformation(handle: (crate::handle::Handle), mask: u32, flags: u32) -> u32;
    fn CreateProcessW(
        application: (crate::ptr::GuestPtr<u16>), command_line: (crate::ptr::GuestPtr<u16>),
        process_sa: (crate::ptr::GuestPtr<nt_types::abi::SecurityAttributes>),
        thread_sa: (crate::ptr::GuestPtr<nt_types::abi::SecurityAttributes>), inherit: u32, flags: u32,
        environment: (crate::ptr::GuestPtr<u16>), directory: (crate::ptr::GuestPtr<u16>),
        startup: (crate::ptr::GuestPtr<nt_types::abi::StartupInfoW>),
        info: (crate::ptr::GuestPtr<nt_types::abi::ProcessInformation>),
    ) -> u32;
    fn WaitForSingleObject(handle: (crate::handle::Handle), ms: u32) -> u32;
    fn GetExitCodeProcess(process: (crate::handle::Handle), code: (crate::ptr::GuestPtr<u32>)) -> u32;
    fn GetEnvironmentStringsW() -> crate::ptr::GuestPtr<u16>;
    fn FreeEnvironmentStringsW(block: (crate::ptr::GuestPtr<u16>)) -> u32;
    fn GetNativeSystemInfo(info: (crate::ptr::GuestPtr<nt_types::abi::SystemInfo>)) -> ();
    fn GetVersionExW(info: (crate::ptr::GuestPtr<nt_types::abi::OsVersionInfoExW>)) -> u32;
    fn GetUserDefaultLCID() -> u32;
    fn GetSystemDefaultUILanguage() -> u16;
    fn OpenProcessToken(
        process: (crate::handle::Handle), access: u32, token: (crate::ptr::GuestPtr<crate::handle::Handle>),
    ) -> u32;
    fn GetTokenInformation(
        token: (crate::handle::Handle), class: u32, info: (crate::ptr::GuestPtr<u8>), length: u32,
        ret: (crate::ptr::GuestPtr<u32>),
    ) -> u32;
    fn RegOpenKeyExW(
        key: (crate::handle::Handle), sub_key: (crate::ptr::GuestPtr<u16>), options: u32, sam: u32,
        out: (crate::ptr::GuestPtr<crate::handle::Handle>),
    ) -> u32;
    fn RegCreateKeyExW(
        key: (crate::handle::Handle), sub_key: (crate::ptr::GuestPtr<u16>), reserved: u32,
        class: (crate::ptr::GuestPtr<u16>), options: u32, sam: u32,
        sa: (crate::ptr::GuestPtr<nt_types::abi::SecurityAttributes>),
        out: (crate::ptr::GuestPtr<crate::handle::Handle>), disposition: (crate::ptr::GuestPtr<u32>),
    ) -> u32;
    fn RegCloseKey(key: (crate::handle::Handle)) -> u32;
    fn RegQueryValueExW(
        key: (crate::handle::Handle), name: (crate::ptr::GuestPtr<u16>), reserved: Ptr,
        ty: (crate::ptr::GuestPtr<u32>), data: (crate::ptr::GuestPtr<u8>), len: (crate::ptr::GuestPtr<u32>),
    ) -> u32;
    fn RegSetValueExW(
        key: (crate::handle::Handle), name: (crate::ptr::GuestPtr<u16>), reserved: u32, ty: u32,
        data: (crate::ptr::GuestPtr<u8>), len: u32,
    ) -> u32;
    fn RegDeleteValueW(key: (crate::handle::Handle), name: (crate::ptr::GuestPtr<u16>)) -> u32;
    fn RegDeleteTreeW(key: (crate::handle::Handle), sub_key: (crate::ptr::GuestPtr<u16>)) -> u32;
    fn RegDeleteKeyExW(
        key: (crate::handle::Handle), sub_key: (crate::ptr::GuestPtr<u16>), sam: u32, reserved: u32,
    ) -> u32;
    fn RegEnumKeyExW(
        key: (crate::handle::Handle), index: u32, name: (crate::ptr::GuestPtr<u16>),
        len: (crate::ptr::GuestPtr<u32>), reserved: Ptr, class: (crate::ptr::GuestPtr<u16>),
        class_len: (crate::ptr::GuestPtr<u32>), time: (crate::ptr::GuestPtr<nt_types::abi::FileTime>),
    ) -> u32;
    fn RegEnumValueW(
        key: (crate::handle::Handle), index: u32, name: (crate::ptr::GuestPtr<u16>),
        len: (crate::ptr::GuestPtr<u32>), reserved: Ptr, ty: (crate::ptr::GuestPtr<u32>),
        data: (crate::ptr::GuestPtr<u8>), data_len: (crate::ptr::GuestPtr<u32>),
    ) -> u32;
}

// msi.dll's ProcessHeap over the two heap imports above (D682 item 2): its
// handle objects, records' strings and the host's answers.
guest_common::process_heap!(RtlAllocateHeap, RtlFreeHeap);

// `RwLock`, for what is held across a file or a pipe operation (D1335).
guest_common::srw_locks!(
    RtlAcquireSRWLockExclusive,
    RtlReleaseSRWLockExclusive,
    RtlAcquireSRWLockShared,
    RtlReleaseSRWLockShared
);
