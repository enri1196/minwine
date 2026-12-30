//! Functions imported from our ntdll.dll and kernelbase.dll, through the
//! import libraries guest-build generates from their `exports.def`.

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn RtlAllocateHeap(heap: Ptr, flags: u32, size: Ptr) -> Ptr as wide;
    fn RtlFreeHeap(heap: Ptr, flags: u32, block: Ptr) -> u32;
    fn RtlAcquireSRWLockExclusive(lock: Ptr) -> ();
    fn RtlReleaseSRWLockExclusive(lock: Ptr) -> ();
    fn RtlAcquireSRWLockShared(lock: Ptr) -> ();
    fn RtlReleaseSRWLockShared(lock: Ptr) -> ();
    fn RtlImageDirectoryEntryToData(
        base: (crate::HModule), mapped: u8, entry: u16, size: (crate::GuestPtr<u32>),
    ) -> (crate::GuestPtr<u8>);
    fn RtlImageNtHeader(base: (crate::HModule)) -> (crate::GuestPtr<u8>);
    fn RtlImageRvaToVa(
        headers: (crate::GuestPtr<u8>), base: (crate::HModule), rva: u32, last: (crate::GuestPtr<u8>),
    ) -> (crate::GuestPtr<u8>);
}

guest_common::imports! { "minwine_kernelbase", raw_kernelbase;
    fn ExitProcess(code: u32) -> ();
    fn FreeLibrary(module: (crate::HModule)) -> u32;
    fn GetCommandLineW() -> (crate::GuestPtr<u16>);
    fn GetCurrentProcess() -> (crate::Handle);
    fn GetFileAttributesW(path: (crate::GuestPtr<u16>)) -> u32;
    fn GetModuleFileNameW(module: (crate::HModule), path: (crate::GuestPtr<u16>), units: u32) -> u32;
    fn GetModuleHandleW(name: (crate::GuestPtr<u16>)) -> (crate::HModule);
    fn GetProcAddress(module: (crate::HModule), name: (crate::GuestPtr<u8>)) -> (crate::GuestPtr<u8>);
    fn GetSystemWindowsDirectoryW(path: (crate::GuestPtr<u16>), units: u32) -> u32;
    fn LoadLibraryExW(name: (crate::GuestPtr<u16>), file: (crate::Handle), flags: u32) -> (crate::HModule);
    fn TerminateProcess(process: (crate::Handle), code: u32) -> u32;
    fn VirtualAlloc(at: (crate::GuestPtr<u8>), size: usize, kind: u32, protect: u32) -> (crate::GuestPtr<u8>);
    fn VirtualProtect(at: (crate::GuestPtr<u8>), size: usize, new: u32, old: (crate::GuestPtr<u32>)) -> u32;
}

guest_common::process_heap!(RtlAllocateHeap, RtlFreeHeap);
guest_common::srw_locks!(
    RtlAcquireSRWLockExclusive,
    RtlReleaseSRWLockExclusive,
    RtlAcquireSRWLockShared,
    RtlReleaseSRWLockShared
);

/// Memory of `size` bytes for code, which stays for the rest of the process;
/// NULL for none.
pub fn code_pages(size: usize) -> crate::GuestPtr<u8> {
    use nt_types::memory::{MEM_COMMIT, MEM_RESERVE, PAGE_EXECUTE_READWRITE};
    VirtualAlloc(crate::GuestPtr::null(), size, MEM_COMMIT | MEM_RESERVE, PAGE_EXECUTE_READWRITE)
}
