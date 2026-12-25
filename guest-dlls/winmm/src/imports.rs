//! Functions imported from our ntdll.dll and kernelbase.dll, through the
//! import libraries guest-build generates from their `exports.def` (D505
//! item 1).
//!
//! Each import gets a safe wrapper of the same name: the arguments are
//! integers and guest pointers (numbers). On a host `cargo check` there is
//! nothing to link, so the wrappers are compiled to a fail-fast there.

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn RtlAllocateHeap(heap: Ptr, flags: u32, size: Ptr) -> u64;
    fn RtlFreeHeap(heap: Ptr, flags: u32, block: Ptr) -> u32;
    fn RtlAcquireSRWLockExclusive(lock: Ptr) -> ();
    fn RtlReleaseSRWLockExclusive(lock: Ptr) -> ();
    fn RtlWaitOnAddress(address: Ptr, compare: Ptr, size: Ptr, timeout: Ptr) -> u32;
    fn RtlWakeAddressAll(address: Ptr) -> ();
    fn RtlGetInterruptTimePrecise(counter: Ptr) -> u64;
    fn NtSetTimerResolution(desired: u32, set: u8, current: Ptr) -> u32;
}

guest_common::imports! { "minwine_kernelbase", raw_kernelbase;
    fn CreateThread(attributes: Ptr, stack: Ptr, start: Ptr, param: Ptr, flags: u32, tid: Ptr) -> u64;
    fn ResumeThread(thread: Ptr) -> u32;
    fn SetThreadPriority(thread: Ptr, priority: i32) -> u32;
    fn GetCurrentThreadId() -> u32;
    fn GetModuleHandleExW(flags: u32, name: Ptr, out: Ptr) -> u32;
    fn LoadLibraryW(name: Ptr) -> u64;
    fn GetProcAddress(module: Ptr, name: Ptr) -> u64;
    fn CreateEventW(attributes: Ptr, manual: u32, initial: u32, name: Ptr) -> u64;
    fn CreateWaitableTimerExW(attributes: Ptr, name: Ptr, flags: u32, access: u32) -> u64;
    fn SetWaitableTimer(timer: Ptr, due: Ptr, period: i32, routine: Ptr, arg: Ptr, resume: u32) -> u32;
    fn WaitForSingleObject(handle: Ptr, ms: u32) -> u32;
    fn WaitForMultipleObjects(count: u32, handles: Ptr, all: u32, ms: u32) -> u32;
    fn SetEvent(handle: Ptr) -> u32;
    fn PulseEvent(handle: Ptr) -> u32;
    fn CloseHandle(handle: Ptr) -> u32;
    fn Sleep(ms: u32) -> ();
    fn ResetEvent(handle: Ptr) -> u32;
    fn MultiByteToWideChar(page: u32, flags: u32, src: Ptr, n: i32, dst: Ptr, units: i32) -> i32;
    fn SearchPathW(path: Ptr, name: Ptr, ext: Ptr, units: u32, buffer: Ptr, part: Ptr) -> u32;
    fn CreateFileW(name: Ptr, access: u32, share: u32, attributes: Ptr, disposition: u32, flags: u32, template: Ptr) -> u64;
    fn GetFileSizeEx(file: Ptr, size: Ptr) -> u32;
    fn ReadFile(file: Ptr, buffer: Ptr, n: u32, read: Ptr, overlapped: Ptr) -> u32;
    fn GetModuleFileNameW(module: Ptr, buffer: Ptr, units: u32) -> u32;
    fn FindResourceW(module: Ptr, name: Ptr, kind: Ptr) -> u64;
    fn LoadResource(module: Ptr, info: Ptr) -> u64;
    fn LockResource(data: Ptr) -> u64;
    fn SizeofResource(module: Ptr, info: Ptr) -> u32;
    fn RegOpenKeyExW(key: Ptr, sub: Ptr, options: u32, access: u32, out: Ptr) -> u32;
    fn RegQueryValueExW(key: Ptr, name: Ptr, reserved: Ptr, kind: Ptr, data: Ptr, size: Ptr) -> u32;
    fn RegCloseKey(key: Ptr) -> u32;
    fn ExpandEnvironmentStringsW(src: Ptr, dst: Ptr, units: u32) -> u32;
    fn WideCharToMultiByte(page: u32, flags: u32, src: Ptr, n: i32, dst: Ptr, bytes: i32, default: Ptr, used: Ptr) -> i32;
    fn WriteFile(file: Ptr, buffer: Ptr, n: u32, written: Ptr, overlapped: Ptr) -> u32;
    fn SetFilePointer(file: Ptr, distance: i32, high: Ptr, method: u32) -> u32;
    fn DeleteFileW(name: Ptr) -> u32;
    fn MoveFileW(old: Ptr, new: Ptr) -> u32;
    fn GetFileAttributesW(name: Ptr) -> u32;
    fn GetFullPathNameW(name: Ptr, units: u32, buffer: Ptr, part: Ptr) -> u32;
    fn GetTempPathW(units: u32, buffer: Ptr) -> u32;
    fn GetTempFileNameW(path: Ptr, prefix: Ptr, unique: u32, buffer: Ptr) -> u32;
    fn GlobalAlloc(flags: u32, bytes: Ptr) -> u64;
    fn GlobalReAlloc(block: Ptr, bytes: Ptr, flags: u32) -> u64;
    fn GlobalFree(block: Ptr) -> u64;
    fn GlobalHandle(address: Ptr) -> u64;
    fn GlobalLock(block: Ptr) -> u64;
    fn GlobalUnlock(block: Ptr) -> u32;
}

guest_common::process_heap!(RtlAllocateHeap, RtlFreeHeap);
guest_common::global_mem!(GlobalAlloc, GlobalReAlloc, GlobalFree);
