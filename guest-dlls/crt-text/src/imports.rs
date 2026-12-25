//! Functions imported from our ntdll.dll and kernelbase.dll, through the
//! import libraries guest-build generates from their `exports.def` (each
//! DLL that links this crate lists both in its `build.rs`).
//!
//! Each import gets a safe wrapper of the same name: the arguments are
//! integers and guest pointers (numbers). On a host `cargo check` there is
//! nothing to link, so the wrappers are compiled to a fail-fast there.

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn RtlInitializeCriticalSection(cs: Ptr) -> u32;
    fn RtlEnterCriticalSection(cs: Ptr) -> u32;
    fn RtlLeaveCriticalSection(cs: Ptr) -> u32;
}

guest_common::imports! { "minwine_kernelbase", raw_kernelbase;
    fn CloseHandle(h: SPtr) -> u32;
    fn CreateFileW(name: Ptr, access: u32, share: u32, sa: Ptr, disposition: u32, flags: u32, template: Ptr) -> u64;
    fn FindClose(h: SPtr) -> u32;
    fn FindFirstFileW(name: Ptr, data: Ptr) -> u64;
    fn FindNextFileW(h: SPtr, data: Ptr) -> u32;
    fn GetConsoleCP() -> u32;
    fn GetConsoleMode(h: SPtr, mode: Ptr) -> u32;
    fn GetCurrentDirectoryW(n: u32, buffer: Ptr) -> u32;
    fn GetCurrentProcessId() -> u32;
    fn GetCurrentThreadId() -> u32;
    fn GetDiskFreeSpaceW(root: Ptr, spc: Ptr, bps: Ptr, free: Ptr, total: Ptr) -> u32;
    fn GetDriveTypeW(root: Ptr) -> u32;
    fn GetFileAttributesW(name: Ptr) -> u32;
    fn GetFullPathNameW(name: Ptr, n: u32, buffer: Ptr, file_part: Ptr) -> u32;
    fn GetLastError() -> u32;
    fn GetNumberOfConsoleInputEvents(h: SPtr, n: Ptr) -> u32;
    fn GetTempPathW(n: u32, buffer: Ptr) -> u32;
    fn MultiByteToWideChar(cp: u32, flags: u32, src: Ptr, n: i32, dst: Ptr, size: i32) -> i32;
    fn PeekConsoleInputW(h: SPtr, records: Ptr, n: u32, read: Ptr) -> u32;
    fn ReadConsoleA(h: SPtr, buffer: Ptr, n: u32, read: Ptr, control: Ptr) -> u32;
    fn ReadConsoleInputW(h: SPtr, records: Ptr, n: u32, read: Ptr) -> u32;
    fn ReadConsoleW(h: SPtr, buffer: Ptr, n: u32, read: Ptr, control: Ptr) -> u32;
    fn SetConsoleMode(h: SPtr, mode: u32) -> u32;
    fn SetCurrentDirectoryW(name: Ptr) -> u32;
    fn WideCharToMultiByte(cp: u32, flags: u32, src: Ptr, n: i32, dst: Ptr, size: i32, default: Ptr, used: Ptr) -> i32;
    fn WriteConsoleW(h: SPtr, buffer: Ptr, n: u32, written: Ptr, reserved: Ptr) -> u32;
}
