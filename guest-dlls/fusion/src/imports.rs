//! Functions imported from our ntdll.dll and kernelbase.dll, through the
//! import libraries guest-build generates from their `exports.def`.

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn RtlAllocateHeap(heap: Ptr, flags: u32, size: Ptr) -> Ptr as wide;
    fn RtlFreeHeap(heap: Ptr, flags: u32, block: Ptr) -> u32;
    fn RtlAcquireSRWLockExclusive(lock: Ptr) -> ();
    fn RtlReleaseSRWLockExclusive(lock: Ptr) -> ();
    fn RtlAcquireSRWLockShared(lock: Ptr) -> ();
    fn RtlReleaseSRWLockShared(lock: Ptr) -> ();
}

guest_common::imports! { "minwine_kernelbase", raw_kernelbase;
    fn CloseHandle(object: (crate::Handle)) -> u32;
    fn CopyFileW(from: (crate::GuestPtr<u16>), to: (crate::GuestPtr<u16>), only_new: u32) -> u32;
    fn CreateDirectoryW(name: (crate::GuestPtr<u16>), security: (crate::GuestPtr<u8>)) -> u32;
    fn CreateFileW(
        name: (crate::GuestPtr<u16>), access: u32, share: u32, security: (crate::GuestPtr<u8>), disposition: u32,
        flags: u32, template: (crate::Handle),
    ) -> crate::FileHandle;
    fn DeleteFileW(name: (crate::GuestPtr<u16>)) -> u32;
    fn FindClose(search: (crate::Handle)) -> u32;
    fn FindFirstFileW(
        name: (crate::GuestPtr<u16>), data: (crate::GuestPtr<nt_types::abi::Win32FindDataW>),
    ) -> crate::Handle;
    fn FindNextFileW(search: (crate::Handle), data: (crate::GuestPtr<nt_types::abi::Win32FindDataW>)) -> u32;
    fn GetFileAttributesW(name: (crate::GuestPtr<u16>)) -> u32;
    fn GetFileSizeEx(file: (crate::FileHandle), size: (crate::GuestPtr<u64>)) -> u32;
    fn GetFileVersionInfoSizeW(name: (crate::GuestPtr<u16>), handle: (crate::GuestPtr<u32>)) -> u32;
    fn GetFileVersionInfoW(
        name: (crate::GuestPtr<u16>), handle: u32, len: u32, to: (crate::GuestPtr<u8>),
    ) -> u32;
    fn GetSystemWindowsDirectoryW(to: (crate::GuestPtr<u16>), room: u32) -> u32;
    fn ReadFile(
        file: (crate::FileHandle), to: (crate::GuestPtr<u8>), len: u32, read: (crate::GuestPtr<u32>),
        overlapped: (crate::GuestPtr<u8>),
    ) -> u32;
    fn RemoveDirectoryW(name: (crate::GuestPtr<u16>)) -> u32;
    fn VerQueryValueW(
        from: (crate::GuestPtr<u8>), what: (crate::GuestPtr<u16>), to: (crate::GuestPtr<nt_types::Ptr>),
        len: (crate::GuestPtr<u32>),
    ) -> u32;
}

guest_common::process_heap!(RtlAllocateHeap, RtlFreeHeap);
guest_common::srw_locks!(
    RtlAcquireSRWLockExclusive,
    RtlReleaseSRWLockExclusive,
    RtlAcquireSRWLockShared,
    RtlReleaseSRWLockShared
);
