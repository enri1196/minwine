//! Functions imported from our ntdll.dll and kernelbase.dll, through the
//! import libraries guest-build generates from their `exports.def` (a
//! function missing there is a link error). msvcrt reaches the Win32 layer
//! through kernelbase, as ucrtbase does (D103).
//!
//! Each import gets a safe wrapper of the same name: the arguments are
//! integers and guest pointers (numbers). On a host `cargo check` there is
//! nothing to link, so the wrappers are compiled to a fail-fast there.

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn RtlAllocateHeap(heap: Ptr, flags: u32, size: Ptr) -> Ptr as wide;
    fn RtlFreeHeap(heap: Ptr, flags: u32, ptr: Ptr) -> u8;
    fn RtlReAllocateHeap(heap: Ptr, flags: u32, ptr: Ptr, size: Ptr) -> Ptr as wide;
    fn RtlSizeHeap(heap: Ptr, flags: u32, ptr: Ptr) -> Ptr as wide;
    fn RtlInitializeCriticalSection(cs: Ptr) -> u32;
    fn RtlDeleteCriticalSection(cs: Ptr) -> u32;
    fn RtlEnterCriticalSection(cs: Ptr) -> u32;
    fn RtlLeaveCriticalSection(cs: Ptr) -> u32;
    fn RtlTryEnterCriticalSection(cs: Ptr) -> u8;
    fn RtlRaiseException(record: Ptr) -> ();
    fn RtlPcToFileHeader(pc: Ptr, base: Ptr) -> Ptr as wide;
}

#[cfg(not(target_arch = "x86"))]
guest_common::imports! { "minwine_ntdll", raw_ntdll64;
    fn RtlUnwindEx(frame: Ptr, target_ip: Ptr, record: Ptr, retval: Ptr, context: Ptr, history: Ptr) -> ();
}
#[cfg(target_arch = "x86")]
guest_common::imports! { "minwine_ntdll", raw_ntdll32;
    fn RtlUnwind(frame: Ptr, target_ip: Ptr, record: Ptr, retval: Ptr) -> ();
}

guest_common::imports! { "minwine_kernelbase", raw_kernelbase;
    fn GetProcessHeap() -> Ptr as wide;
    fn HeapCompact(heap: SPtr, flags: u32) -> Ptr as wide;
    fn GetCurrentProcessId() -> u32;
    fn GetLastError() -> u32;
    fn SetLastError(code: u32) -> u32;
    fn FlsAlloc(callback: Ptr) -> u32;
    fn FlsFree(index: u32) -> u32;
    fn FlsGetValue(index: u32) -> Ptr as wide;
    fn FlsSetValue(index: u32, value: Ptr) -> u32;
    fn GetStartupInfoW(si: Ptr) -> ();
    fn GetStdHandle(which: u32) -> SPtr as wide_s;
    fn WriteFile(h: SPtr, buffer: Ptr, n: u32, written: Ptr, ov: Ptr) -> u32;
    fn GetCommandLineA() -> Ptr as wide;
    fn GetCommandLineW() -> Ptr as wide;
    fn GetVersionExW(info: Ptr) -> u32;
    fn GetEnvironmentVariableW(name: Ptr, value: Ptr, n: u32) -> u32;
    fn GetEnvironmentStringsW() -> Ptr as wide;
    fn FreeEnvironmentStringsW(block: Ptr) -> u32;
    fn WideCharToMultiByte(cp: u32, flags: u32, src: Ptr, n: i32, dst: Ptr, size: i32, default: Ptr, used: Ptr) -> i32;
    fn ExitProcess(code: u32) -> u32;
    fn GetLocalTime(out: Ptr) -> u32;
    fn GetACP() -> u32;
    fn GetOEMCP() -> u32;
    fn LCMapStringW(lcid: u32, flags: u32, src: Ptr, n: i32, dst: Ptr, size: i32) -> i32;
    fn LCMapStringEx(name: Ptr, flags: u32, src: Ptr, n: i32, dst: Ptr, size: i32, version: Ptr, reserved: Ptr, sort: SPtr) -> i32;
    fn RaiseException(code: u32, flags: u32, n: u32, args: Ptr) -> ();
    fn MultiByteToWideChar(cp: u32, flags: u32, src: Ptr, n: i32, dst: Ptr, size: i32) -> i32;
    fn CreateFileW(name: Ptr, access: u32, share: u32, sa: Ptr, disposition: u32, flags: u32, template: Ptr) -> SPtr as wide_s;
    fn CloseHandle(h: SPtr) -> u32;
    fn FlushFileBuffers(h: SPtr) -> u32;
    fn ReadFile(h: SPtr, buffer: Ptr, n: u32, read: Ptr, ov: Ptr) -> u32;
    fn SetFilePointerEx(h: SPtr, distance: i64, new_position: Ptr, method: u32) -> u32;
    fn GetFileType(h: SPtr) -> u32;
    fn GetFileInformationByHandle(h: SPtr, info: Ptr) -> u32;
    fn DuplicateHandle(sp: Ptr, h: SPtr, tp: Ptr, target: Ptr, access: u32, inherit: u32, options: u32) -> u32;
    fn GetCurrentProcess() -> SPtr as wide_s;
    fn DeleteFileW(name: Ptr) -> u32;
    fn MoveFileExW(from: Ptr, to: Ptr, flags: u32) -> u32;
    fn CreateDirectoryW(name: Ptr, sa: Ptr) -> u32;
    fn RemoveDirectoryW(name: Ptr) -> u32;
    fn SetCurrentDirectoryW(name: Ptr) -> u32;
    fn GetCurrentDirectoryW(n: u32, buffer: Ptr) -> u32;
    fn GetFullPathNameW(name: Ptr, n: u32, buffer: Ptr, file_part: Ptr) -> u32;
    fn GetFileAttributesW(name: Ptr) -> u32;
    fn GetFileAttributesExW(name: Ptr, level: u32, info: Ptr) -> u32;
    fn SetFileAttributesW(name: Ptr, attributes: u32) -> u32;
    fn SetFileTime(h: SPtr, creation: Ptr, access: Ptr, write: Ptr) -> u32;
    fn GetSystemTimeAsFileTime(time: Ptr) -> ();
    fn GetTempFileNameW(path: Ptr, prefix: Ptr, unique: u32, name: Ptr) -> u32;
    fn QueryPerformanceCounter(counter: Ptr) -> u32;
    fn QueryPerformanceFrequency(frequency: Ptr) -> u32;
    fn CreateThread(sa: Ptr, stack: Ptr, start: Ptr, parameter: Ptr, flags: u32, tid: Ptr) -> SPtr as wide_s;
    fn ExitThread(code: u32) -> !;
    fn GetTimeZoneInformation(tzi: Ptr) -> u32;
    fn CreatePipe(read: Ptr, write: Ptr, sa: Ptr, size: u32) -> u32;
    fn LockFile(h: SPtr, low: u32, high: u32, n_low: u32, n_high: u32) -> u32;
    fn UnlockFile(h: SPtr, low: u32, high: u32, n_low: u32, n_high: u32) -> u32;
    fn SetEndOfFile(h: SPtr) -> u32;
    fn Sleep(ms: u32) -> ();
    fn SetEnvironmentVariableW(name: Ptr, value: Ptr) -> u32;
}
