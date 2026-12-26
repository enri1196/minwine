//! What the cores import from ntdll.dll and kernelbase.dll
//! themselves (D1329): both DLLs that link this crate import them, through
//! the libraries guest-build generates from their `exports.def`.

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn RtlAllocateHeap(heap: Ptr, flags: u32, size: Ptr) -> u64;
    fn RtlFreeHeap(heap: Ptr, flags: u32, ptr: Ptr) -> u8;
    fn RtlReAllocateHeap(heap: Ptr, flags: u32, ptr: Ptr, size: Ptr) -> u64;
    fn RtlSizeHeap(heap: Ptr, flags: u32, ptr: Ptr) -> u64;
    fn RtlValidateHeap(heap: Ptr, flags: u32, block: Ptr) -> u8;
    fn RtlInitializeCriticalSection(cs: Ptr) -> u32;
    fn RtlEnterCriticalSection(cs: Ptr) -> u32;
    fn RtlLeaveCriticalSection(cs: Ptr) -> u32;
}

guest_common::imports! { "minwine_kernelbase", raw_kernelbase;
    fn GetSystemTimeAsFileTime(time: Ptr) -> ();
    fn GetLocalTime(time: Ptr) -> ();
    fn SetLocalTime(time: Ptr) -> u32;
    fn GetTimeZoneInformation(tzi: Ptr) -> u32;
    fn GetLastError() -> u32;
    fn WideCharToMultiByte(cp: u32, flags: u32, src: Ptr, n: i32, dst: Ptr, size: i32, default: Ptr, used: Ptr) -> i32;
    fn MultiByteToWideChar(cp: u32, flags: u32, src: Ptr, n: i32, dst: Ptr, size: i32) -> i32;
    fn SetLastError(code: u32) -> u32;
    fn FindFirstFileW(name: Ptr, data: Ptr) -> u64;
    fn FindNextFileW(h: SPtr, data: Ptr) -> u32;
    fn FindClose(h: SPtr) -> u32;
    fn GetModuleFileNameW(module: Ptr, buffer: Ptr, size: u32) -> u32;
    fn GetEnvironmentStringsW() -> u64;
    fn FreeEnvironmentStringsW(block: Ptr) -> u32;
    fn SetEnvironmentVariableA(name: Ptr, value: Ptr) -> u32;
    fn SetEnvironmentVariableW(name: Ptr, value: Ptr) -> u32;
    fn GetFileAttributesW(name: Ptr) -> u32;
    fn CreateProcessW(
        app: Ptr,
        cmd: Ptr,
        pa: Ptr,
        ta: Ptr,
        inherit: u32,
        flags: u32,
        env: Ptr,
        cwd: Ptr,
        si: Ptr,
        pi: Ptr,
    ) -> u32;
    fn WaitForSingleObject(h: SPtr, ms: u32) -> u32;
    fn GetExitCodeProcess(h: SPtr, code: Ptr) -> u32;
    fn CloseHandle(h: SPtr) -> u32;
    fn GetProcessHeap() -> u64;
    fn HeapWalk(heap: SPtr, entry: Ptr) -> u32;
    fn CreateThread(sa: Ptr, stack: Ptr, start: Ptr, parameter: Ptr, flags: u32, tid: Ptr) -> u64;
    fn ResumeThread(h: SPtr) -> u32;
    fn ExitThread(code: u32) -> !;
    fn CreateFileW(name: Ptr, access: u32, share: u32, sa: Ptr, disposition: u32, flags: u32, template: Ptr) -> u64;
    fn GetConsoleCP() -> u32;
    fn GetConsoleMode(h: SPtr, mode: Ptr) -> u32;
    fn GetCurrentDirectoryW(n: u32, buffer: Ptr) -> u32;
    fn GetCurrentProcessId() -> u32;
    fn GetCurrentThreadId() -> u32;
    fn GetDiskFreeSpaceW(root: Ptr, spc: Ptr, bps: Ptr, free: Ptr, total: Ptr) -> u32;
    fn GetDriveTypeW(root: Ptr) -> u32;
    fn GetFullPathNameW(name: Ptr, n: u32, buffer: Ptr, file_part: Ptr) -> u32;
    fn GetNumberOfConsoleInputEvents(h: SPtr, n: Ptr) -> u32;
    fn GetTempPathW(n: u32, buffer: Ptr) -> u32;
    fn PeekConsoleInputW(h: SPtr, records: Ptr, n: u32, read: Ptr) -> u32;
    fn ReadConsoleA(h: SPtr, buffer: Ptr, n: u32, read: Ptr, control: Ptr) -> u32;
    fn ReadConsoleInputW(h: SPtr, records: Ptr, n: u32, read: Ptr) -> u32;
    fn ReadConsoleW(h: SPtr, buffer: Ptr, n: u32, read: Ptr, control: Ptr) -> u32;
    fn SetConsoleMode(h: SPtr, mode: u32) -> u32;
    fn SetCurrentDirectoryW(name: Ptr) -> u32;
    fn WriteConsoleW(h: SPtr, buffer: Ptr, n: u32, written: Ptr, reserved: Ptr) -> u32;
}

// Scratch blocks of the process heap (D682 item 2).
guest_common::process_heap!(RtlAllocateHeap, RtlReAllocateHeap, RtlFreeHeap);
