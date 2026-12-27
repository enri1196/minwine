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
    fn RtlRaiseException(record: Ptr) -> ();
    fn RtlPcToFileHeader(pc: Ptr, base: Ptr) -> u64;
    fn RtlAllocateHeap(heap: Ptr, flags: u32, size: Ptr) -> u64;
    fn RtlFreeHeap(heap: Ptr, flags: u32, ptr: Ptr) -> u8;
    fn RtlReAllocateHeap(heap: Ptr, flags: u32, ptr: Ptr, size: Ptr) -> u64;
    fn RtlSizeHeap(heap: Ptr, flags: u32, ptr: Ptr) -> u64;
    fn RtlInitializeCriticalSection(cs: Ptr) -> u32;
    fn RtlEnterCriticalSection(cs: Ptr) -> u32;
    fn RtlLeaveCriticalSection(cs: Ptr) -> u32;
    fn RtlValidateHeap(heap: Ptr, flags: u32, block: Ptr) -> u8;
    fn RtlInterlockedFlushSList(list: (guest_common::ptr::GuestPtr<guest_common::typeinfo::NameList>)) -> guest_common::ptr::GuestPtr<guest_common::typeinfo::NameNode>;
    fn RtlInterlockedPushEntrySList(list: (guest_common::ptr::GuestPtr<guest_common::typeinfo::NameList>), node: (guest_common::ptr::GuestPtr<guest_common::typeinfo::NameNode>)) -> guest_common::ptr::GuestPtr<guest_common::typeinfo::NameNode>;
}

// D913: ucrtbase's own C++ exception functions unwind with these.
#[cfg(not(target_arch = "x86"))]
guest_common::imports! { "minwine_ntdll", raw_ntdll64;
    fn RtlUnwindEx(frame: Ptr, target_ip: Ptr, record: Ptr, retval: Ptr, context: Ptr, history: Ptr) -> ();
}
#[cfg(target_arch = "x86")]
guest_common::imports! { "minwine_ntdll", raw_ntdll32;
    fn RtlUnwind(frame: Ptr, target_ip: Ptr, record: Ptr, retval: Ptr) -> ();
}

guest_common::imports! { "minwine_kernelbase", raw_kernelbase;
    fn GetSystemTimeAsFileTime(time: Ptr) -> ();
    fn GetCurrentThreadId() -> u32;
    fn GetProcessHeap() -> u64;
    fn GetLastError() -> u32;
    fn SetLastError(code: u32) -> u32;
    fn GetStdHandle(which: u32) -> u64;
    fn GetStartupInfoW(si: Ptr) -> ();
    fn GetFileType(h: SPtr) -> u32;
    fn WriteFile(h: SPtr, buffer: Ptr, n: u32, written: Ptr, ov: Ptr) -> u32;
    fn ReadFile(h: SPtr, buffer: Ptr, n: u32, read: Ptr, ov: Ptr) -> u32;
    fn SetFilePointerEx(h: SPtr, distance: i64, new: Ptr, method: u32) -> u32;
    fn FlushFileBuffers(h: SPtr) -> u32;
    fn CloseHandle(h: SPtr) -> u32;
    fn CreateFileW(name: Ptr, access: u32, share: u32, sa: Ptr, disposition: u32, flags: u32, template: Ptr) -> u64;
    fn FindFirstFileW(name: Ptr, data: Ptr) -> u64;
    fn FindNextFileW(h: SPtr, data: Ptr) -> u32;
    fn FindClose(h: SPtr) -> u32;
    fn GetCommandLineA() -> u64;
    fn GetCommandLineW() -> u64;
    fn GetEnvironmentStringsW() -> u64;
    fn FreeEnvironmentStringsW(block: Ptr) -> u32;
    fn SetEnvironmentVariableA(name: Ptr, value: Ptr) -> u32;
    fn SetEnvironmentVariableW(name: Ptr, value: Ptr) -> u32;
    fn WideCharToMultiByte(cp: u32, flags: u32, src: Ptr, n: i32, dst: Ptr, size: i32, default: Ptr, used: Ptr) -> i32;
    fn MultiByteToWideChar(cp: u32, flags: u32, src: Ptr, n: i32, dst: Ptr, size: i32) -> i32;
    fn ExitProcess(code: u32) -> u32;
    fn FlsAlloc(callback: Ptr) -> u32;
    fn FlsGetValue(index: u32) -> u64;
    fn FlsSetValue(index: u32, value: Ptr) -> u32;
    fn CreateThread(sa: Ptr, stack: Ptr, start: Ptr, parameter: Ptr, flags: u32, tid: Ptr) -> u64;
    fn ExitThread(code: u32) -> !;
    fn ResumeThread(h: SPtr) -> u32;
    fn DeleteFileW(name: Ptr) -> u32;
    fn GetCurrentDirectoryW(n: u32, buffer: Ptr) -> u32;
    fn GetFullPathNameW(name: Ptr, n: u32, buffer: Ptr, file_part: Ptr) -> u32;
    fn GetDriveTypeW(root: Ptr) -> u32;
    fn GetFileAttributesW(name: Ptr) -> u32;
    fn GetFileAttributesExW(name: Ptr, level: u32, info: Ptr) -> u32;
    fn GetFileInformationByHandle(h: SPtr, info: Ptr) -> u32;
    fn SetFileTime(h: SPtr, creation: Ptr, access: Ptr, write: Ptr) -> u32;
    fn SetEndOfFile(h: SPtr) -> u32;
    fn GetTimeZoneInformation(tzi: Ptr) -> u32;
    fn GetCurrentProcessId() -> u32;
    fn GetCurrentProcess() -> u64;
    fn DuplicateHandle(sp: Ptr, h: SPtr, tp: Ptr, out: Ptr, access: u32, inherit: u32, options: u32) -> u32;
    fn CreateDirectoryW(name: Ptr, sa: Ptr) -> u32;
    fn RemoveDirectoryW(name: Ptr) -> u32;
    fn SetFileAttributesW(name: Ptr, attributes: u32) -> u32;
    fn LockFile(h: SPtr, low: u32, high: u32, nlow: u32, nhigh: u32) -> u32;
    fn UnlockFile(h: SPtr, low: u32, high: u32, nlow: u32, nhigh: u32) -> u32;
    fn Sleep(ms: u32) -> ();
    fn SetErrorMode(mode: u32) -> u32;
    fn GetModuleFileNameW(module: Ptr, buffer: Ptr, size: u32) -> u32;
    fn QueryPerformanceCounter(counter: Ptr) -> u32;
    fn QueryPerformanceFrequency(frequency: Ptr) -> u32;
    fn MoveFileExW(existing: Ptr, new: Ptr, flags: u32) -> u32;
    fn GetACP() -> u32;
    fn GetOEMCP() -> u32;
    fn GetConsoleMode(h: SPtr, mode: Ptr) -> u32;
    fn SetConsoleMode(h: SPtr, mode: u32) -> u32;
    fn GetConsoleCP() -> u32;
    fn ReadConsoleInputW(h: SPtr, records: Ptr, n: u32, read: Ptr) -> u32;
    fn PeekConsoleInputW(h: SPtr, records: Ptr, n: u32, read: Ptr) -> u32;
    fn GetNumberOfConsoleInputEvents(h: SPtr, n: Ptr) -> u32;
    fn ReadConsoleA(h: SPtr, buffer: Ptr, n: u32, read: Ptr, control: Ptr) -> u32;
    fn ReadConsoleW(h: SPtr, buffer: Ptr, n: u32, read: Ptr, control: Ptr) -> u32;
    fn WriteConsoleW(h: SPtr, buffer: Ptr, n: u32, written: Ptr, reserved: Ptr) -> u32;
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
    fn CreatePipe(read: Ptr, write: Ptr, sa: Ptr, size: u32) -> u32;
    fn LoadLibraryA(name: Ptr) -> u64;
    fn FreeLibrary(module: Ptr) -> u32;
    fn GetProcAddress(module: Ptr, name: Ptr) -> u64;
    // D893: the directory, disk and local-clock calls of slice 3 group 2.
    fn SetCurrentDirectoryW(name: Ptr) -> u32;
    fn GetDiskFreeSpaceW(root: Ptr, spc: Ptr, bps: Ptr, free: Ptr, total: Ptr) -> u32;
    fn GetLogicalDrives() -> u32;
    fn GetLocalTime(st: Ptr) -> ();
    fn SetLocalTime(st: Ptr) -> u32;
    fn HeapWalk(heap: SPtr, entry: Ptr) -> u32;
    fn GetTempPathW(n: u32, buffer: Ptr) -> u32;
    fn GetTempFileNameW(dir: Ptr, prefix: Ptr, unique: u32, name: Ptr) -> u32;
}

// ucrtbase.dll's ProcessHeap, SecretHeap and HeapBlock over ntdll's heap
// (D682 item 2), for its own state; malloc stays the allocator it
// implements (heap.rs).
guest_common::process_heap!(RtlAllocateHeap, RtlFreeHeap);
