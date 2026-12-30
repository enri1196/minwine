//! Functions imported from our ntdll.dll: the open of a device's hardware key
//! (D825), and the process heap and the SRW locks for the sets (D1359); and from
//! our kernelbase.dll, for INF files and cabinets (D1629). On a host
//! `cargo check` there is nothing to link, so the wrappers are compiled to a
//! fail-fast there.

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn RtlAllocateHeap(heap: SPtr, flags: u32, size: Ptr) -> Ptr as wide;
    fn RtlFreeHeap(heap: SPtr, flags: u32, ptr: Ptr) -> u8;
    fn RtlAcquireSRWLockShared(lock: Ptr) -> ();
    fn RtlReleaseSRWLockShared(lock: Ptr) -> ();
    fn RtlAcquireSRWLockExclusive(lock: Ptr) -> ();
    fn RtlReleaseSRWLockExclusive(lock: Ptr) -> ();
    fn NtOpenKey(
        key: (crate::ptr::GuestPtr<crate::set::HKey>), access: u32,
        oa: (crate::ptr::GuestPtr<nt_types::abi::ObjectAttributes>),
    ) -> u32;
}

guest_common::imports! { "minwine_kernelbase", raw_kernelbase;
    fn CloseHandle(handle: (guest_common::handle::Handle)) -> u32;
    fn CopyFileW(from: (crate::ptr::GuestPtr<u16>), to: (crate::ptr::GuestPtr<u16>), only_new: u32) -> u32;
    fn CreateDirectoryW(name: (crate::ptr::GuestPtr<u16>), security: (crate::ptr::GuestPtr<u8>)) -> u32;
    fn CreateFileW(
        name: (crate::ptr::GuestPtr<u16>), access: u32, share: u32, security: (crate::ptr::GuestPtr<u8>),
        disposition: u32, flags: u32, template: (guest_common::handle::Handle),
    ) -> guest_common::handle::FileHandle;
    fn DeleteFileW(name: (crate::ptr::GuestPtr<u16>)) -> u32;
    fn DosDateTimeToFileTime(date: u16, time: u16, to: (crate::ptr::GuestPtr<nt_types::abi::FileTime>)) -> u32;
    fn GetEnvironmentVariableW(
        name: (crate::ptr::GuestPtr<u16>), to: (crate::ptr::GuestPtr<u16>), room: u32,
    ) -> u32;
    fn GetFileAttributesW(name: (crate::ptr::GuestPtr<u16>)) -> u32;
    fn GetFileSizeEx(file: (guest_common::handle::FileHandle), size: (crate::ptr::GuestPtr<u64>)) -> u32;
    fn GetFileVersionInfoSizeW(name: (crate::ptr::GuestPtr<u16>), handle: (crate::ptr::GuestPtr<u32>)) -> u32;
    fn GetFileVersionInfoW(
        name: (crate::ptr::GuestPtr<u16>), handle: u32, len: u32, to: (crate::ptr::GuestPtr<u8>),
    ) -> u32;
    fn GetFullPathNameW(
        name: (crate::ptr::GuestPtr<u16>), room: u32, to: (crate::ptr::GuestPtr<u16>),
        file: (crate::ptr::GuestPtr<crate::ptr::GuestPtr<u16>>),
    ) -> u32;
    fn GetSystemDirectoryW(to: (crate::ptr::GuestPtr<u16>), room: u32) -> u32;
    fn GetSystemWindowsDirectoryW(to: (crate::ptr::GuestPtr<u16>), room: u32) -> u32;
    fn GetTempFileNameW(
        folder: (crate::ptr::GuestPtr<u16>), prefix: (crate::ptr::GuestPtr<u16>), number: u32,
        to: (crate::ptr::GuestPtr<u16>),
    ) -> u32;
    fn GetTempPathW(room: u32, to: (crate::ptr::GuestPtr<u16>)) -> u32;
    fn GetUserDefaultLangID() -> u16;
    fn LocalFileTimeToFileTime(
        from: (crate::ptr::GuestPtr<nt_types::abi::FileTime>), to: (crate::ptr::GuestPtr<nt_types::abi::FileTime>),
    ) -> u32;
    fn MoveFileExW(from: (crate::ptr::GuestPtr<u16>), to: (crate::ptr::GuestPtr<u16>), flags: u32) -> u32;
    fn MultiByteToWideChar(
        page: u32, flags: u32, from: (crate::ptr::GuestPtr<u8>), len: i32, to: (crate::ptr::GuestPtr<u16>), room: i32,
    ) -> i32;
    fn ReadFile(
        file: (guest_common::handle::FileHandle), to: (crate::ptr::GuestPtr<u8>), len: u32,
        read: (crate::ptr::GuestPtr<u32>), overlapped: (crate::ptr::GuestPtr<u8>),
    ) -> u32;
    fn RegCloseKey(key: (crate::set::HKey)) -> u32;
    fn RegCreateKeyExW(
        key: (crate::set::HKey), name: (crate::ptr::GuestPtr<u16>), reserved: u32, class: (crate::ptr::GuestPtr<u16>),
        options: u32, access: u32, security: (crate::ptr::GuestPtr<u8>), to: (crate::ptr::GuestPtr<crate::set::HKey>),
        what: (crate::ptr::GuestPtr<u32>),
    ) -> u32;
    fn RegDeleteKeyExW(
        key: (crate::set::HKey), name: (crate::ptr::GuestPtr<u16>), access: u32, reserved: u32,
    ) -> u32;
    fn RegDeleteTreeW(key: (crate::set::HKey), name: (crate::ptr::GuestPtr<u16>)) -> u32;
    fn RegDeleteValueW(key: (crate::set::HKey), name: (crate::ptr::GuestPtr<u16>)) -> u32;
    fn RegOpenKeyExW(
        key: (crate::set::HKey), name: (crate::ptr::GuestPtr<u16>), options: u32, access: u32,
        to: (crate::ptr::GuestPtr<crate::set::HKey>),
    ) -> u32;
    fn RegQueryValueExW(
        key: (crate::set::HKey), name: (crate::ptr::GuestPtr<u16>), reserved: (crate::ptr::GuestPtr<u32>),
        kind: (crate::ptr::GuestPtr<u32>), to: (crate::ptr::GuestPtr<u8>), len: (crate::ptr::GuestPtr<u32>),
    ) -> u32;
    fn RegSetValueExW(
        key: (crate::set::HKey), name: (crate::ptr::GuestPtr<u16>), reserved: u32, kind: u32,
        from: (crate::ptr::GuestPtr<u8>), len: u32,
    ) -> u32;
    fn SetFileAttributesW(name: (crate::ptr::GuestPtr<u16>), attributes: u32) -> u32;
    fn SetFileTime(
        file: (guest_common::handle::FileHandle), created: (crate::ptr::GuestPtr<nt_types::abi::FileTime>),
        read: (crate::ptr::GuestPtr<nt_types::abi::FileTime>), written: (crate::ptr::GuestPtr<nt_types::abi::FileTime>),
    ) -> u32;
    fn VerQueryValueW(
        from: (crate::ptr::GuestPtr<u8>), what: (crate::ptr::GuestPtr<u16>),
        to: (crate::ptr::GuestPtr<crate::ptr::GuestPtr<nt_types::abi::VsFixedFileInfo>>), len: (crate::ptr::GuestPtr<u32>),
    ) -> u32;
    fn WideCharToMultiByte(
        page: u32, flags: u32, from: (crate::ptr::GuestPtr<u16>), len: i32, to: (crate::ptr::GuestPtr<u8>), room: i32,
        default: (crate::ptr::GuestPtr<u8>), used: (crate::ptr::GuestPtr<u32>),
    ) -> i32;
    fn WriteFile(
        file: (guest_common::handle::FileHandle), from: (crate::ptr::GuestPtr<u8>), len: u32,
        written: (crate::ptr::GuestPtr<u32>), overlapped: (crate::ptr::GuestPtr<u8>),
    ) -> u32;
}

guest_common::process_heap!(RtlAllocateHeap, RtlFreeHeap);
guest_common::srw_locks!(
    RtlAcquireSRWLockExclusive,
    RtlReleaseSRWLockExclusive,
    RtlAcquireSRWLockShared,
    RtlReleaseSRWLockShared
);
