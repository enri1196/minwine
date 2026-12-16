//! Functions imported from our ntdll.dll and kernelbase.dll, through the
//! import libraries guest-build generates from their `exports.def` (a
//! function missing there is a link error). ucrtbase reaches the Win32
//! layer through kernelbase, as Windows' ucrtbase does through the
//! `api-ms-win-core-*` sets (D103).
//!
//! Each import gets a safe wrapper of the same name: the arguments are
//! integers and guest pointers (numbers). On a host `cargo check` there is
//! nothing to link, so the wrappers are compiled to a fail-fast there.

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn RtlRaiseException(record: u64) -> ();
    // D913: ucrtbase's own C++ exception functions.
    fn RtlUnwindEx(frame: u64, target_ip: u64, record: u64, retval: u64, context: u64, history: u64) -> ();
    fn RtlPcToFileHeader(pc: u64, base: u64) -> u64;
    fn RtlAllocateHeap(heap: u64, flags: u32, size: u64) -> u64;
    fn RtlFreeHeap(heap: u64, flags: u32, ptr: u64) -> u8;
    fn RtlReAllocateHeap(heap: u64, flags: u32, ptr: u64, size: u64) -> u64;
    fn RtlSizeHeap(heap: u64, flags: u32, ptr: u64) -> u64;
    fn RtlInitializeCriticalSection(cs: u64) -> u32;
    fn RtlEnterCriticalSection(cs: u64) -> u32;
    fn RtlLeaveCriticalSection(cs: u64) -> u32;
    fn RtlValidateHeap(heap: u64, flags: u32, block: u64) -> u8;
    fn RtlInterlockedFlushSList(header: u64) -> u64;
    fn RtlInterlockedPushEntrySList(head: u64, entry: u64) -> u64;
}

guest_common::imports! { "minwine_kernelbase", raw_kernelbase;
    fn GetSystemTimeAsFileTime(time: u64) -> ();
    fn GetCurrentThreadId() -> u32;
    fn GetProcessHeap() -> u64;
    fn GetLastError() -> u32;
    fn SetLastError(code: u32) -> u32;
    fn GetStdHandle(which: u32) -> u64;
    fn GetStartupInfoW(si: u64) -> ();
    fn GetFileType(h: u64) -> u32;
    fn WriteFile(h: u64, buffer: u64, n: u32, written: u64, ov: u64) -> u32;
    fn ReadFile(h: u64, buffer: u64, n: u32, read: u64, ov: u64) -> u32;
    fn SetFilePointerEx(h: u64, distance: i64, new: u64, method: u32) -> u32;
    fn FlushFileBuffers(h: u64) -> u32;
    fn CloseHandle(h: u64) -> u32;
    fn CreateFileW(name: u64, access: u32, share: u32, sa: u64, disposition: u32, flags: u32, template: u64) -> u64;
    fn FindFirstFileW(name: u64, data: u64) -> u64;
    fn FindNextFileW(h: u64, data: u64) -> u32;
    fn FindClose(h: u64) -> u32;
    fn GetCommandLineA() -> u64;
    fn GetCommandLineW() -> u64;
    fn GetEnvironmentStringsW() -> u64;
    fn FreeEnvironmentStringsW(block: u64) -> u32;
    fn SetEnvironmentVariableA(name: u64, value: u64) -> u32;
    fn SetEnvironmentVariableW(name: u64, value: u64) -> u32;
    fn WideCharToMultiByte(cp: u32, flags: u32, src: u64, n: i32, dst: u64, size: i32, default: u64, used: u64) -> i32;
    fn MultiByteToWideChar(cp: u32, flags: u32, src: u64, n: i32, dst: u64, size: i32) -> i32;
    fn ExitProcess(code: u32) -> u32;
    fn FlsAlloc(callback: u64) -> u32;
    fn FlsGetValue(index: u32) -> u64;
    fn FlsSetValue(index: u32, value: u64) -> u32;
    fn CreateThread(sa: u64, stack: u64, start: u64, parameter: u64, flags: u32, tid: u64) -> u64;
    fn ExitThread(code: u32) -> !;
    fn ResumeThread(h: u64) -> u32;
    fn DeleteFileW(name: u64) -> u32;
    fn GetCurrentDirectoryW(n: u32, buffer: u64) -> u32;
    fn GetFullPathNameW(name: u64, n: u32, buffer: u64, file_part: u64) -> u32;
    fn GetDriveTypeW(root: u64) -> u32;
    fn GetFileAttributesW(name: u64) -> u32;
    fn GetFileAttributesExW(name: u64, level: u32, info: u64) -> u32;
    fn GetFileInformationByHandle(h: u64, info: u64) -> u32;
    fn SetFileTime(h: u64, creation: u64, access: u64, write: u64) -> u32;
    fn SetEndOfFile(h: u64) -> u32;
    fn GetTimeZoneInformation(tzi: u64) -> u32;
    fn GetCurrentProcessId() -> u32;
    fn GetCurrentProcess() -> u64;
    fn DuplicateHandle(sp: u64, h: u64, tp: u64, out: u64, access: u32, inherit: u32, options: u32) -> u32;
    fn CreateDirectoryW(name: u64, sa: u64) -> u32;
    fn RemoveDirectoryW(name: u64) -> u32;
    fn SetFileAttributesW(name: u64, attributes: u32) -> u32;
    fn LockFile(h: u64, low: u32, high: u32, nlow: u32, nhigh: u32) -> u32;
    fn UnlockFile(h: u64, low: u32, high: u32, nlow: u32, nhigh: u32) -> u32;
    fn Sleep(ms: u32) -> ();
    fn SetErrorMode(mode: u32) -> u32;
    fn GetModuleFileNameW(module: u64, buffer: u64, size: u32) -> u32;
    fn QueryPerformanceCounter(counter: u64) -> u32;
    fn QueryPerformanceFrequency(frequency: u64) -> u32;
    fn MoveFileExW(existing: u64, new: u64, flags: u32) -> u32;
    fn GetACP() -> u32;
    fn GetOEMCP() -> u32;
    fn GetConsoleMode(h: u64, mode: u64) -> u32;
    fn SetConsoleMode(h: u64, mode: u32) -> u32;
    fn GetConsoleCP() -> u32;
    fn ReadConsoleInputW(h: u64, records: u64, n: u32, read: u64) -> u32;
    fn PeekConsoleInputW(h: u64, records: u64, n: u32, read: u64) -> u32;
    fn GetNumberOfConsoleInputEvents(h: u64, n: u64) -> u32;
    fn ReadConsoleA(h: u64, buffer: u64, n: u32, read: u64, control: u64) -> u32;
    fn ReadConsoleW(h: u64, buffer: u64, n: u32, read: u64, control: u64) -> u32;
    fn WriteConsoleW(h: u64, buffer: u64, n: u32, written: u64, reserved: u64) -> u32;
    fn CreateProcessW(
        app: u64,
        cmd: u64,
        pa: u64,
        ta: u64,
        inherit: u32,
        flags: u32,
        env: u64,
        cwd: u64,
        si: u64,
        pi: u64,
    ) -> u32;
    fn WaitForSingleObject(h: u64, ms: u32) -> u32;
    fn GetExitCodeProcess(h: u64, code: u64) -> u32;
    fn CreatePipe(read: u64, write: u64, sa: u64, size: u32) -> u32;
    fn LoadLibraryA(name: u64) -> u64;
    fn FreeLibrary(module: u64) -> u32;
    fn GetProcAddress(module: u64, name: u64) -> u64;
    // D893: the directory, disk and local-clock calls of slice 3 group 2.
    fn SetCurrentDirectoryW(name: u64) -> u32;
    fn GetDiskFreeSpaceW(root: u64, spc: u64, bps: u64, free: u64, total: u64) -> u32;
    fn GetLogicalDrives() -> u32;
    fn GetLocalTime(st: u64) -> ();
    fn SetLocalTime(st: u64) -> u32;
    fn GetTempPathW(n: u32, buffer: u64) -> u32;
    fn GetTempFileNameW(dir: u64, prefix: u64, unique: u32, name: u64) -> u32;
}

// ucrtbase.dll's ProcessHeap, SecretHeap and HeapBlock over ntdll's heap
// (D682 item 2), for its own state; malloc stays the allocator it
// implements (heap.rs).
guest_common::process_heap!(RtlAllocateHeap, RtlFreeHeap);
