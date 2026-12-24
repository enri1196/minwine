//! Functions imported from our ntdll.dll and kernelbase.dll, through the
//! import libraries guest-build generates from their `exports.def` (the
//! pattern of combase's imports). On a host `cargo check` there is nothing
//! to link, so the wrappers are compiled to a fail-fast there.

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn RtlAllocateHeap(heap: u64, flags: u32, size: u64) -> u64;
    fn RtlFreeHeap(heap: u64, flags: u32, ptr: u64) -> u8;
    fn RtlUnwindEx(frame: u64, ip: u64, record: u64, value: u64, context: u64, history: u64) -> ();
    fn RtlNtStatusToDosError(status: u32) -> u32;
    fn NtTestAlert() -> u32;
    fn NtTerminateProcess(process: u64, status: u32) -> u32;
}

guest_common::imports! { "minwine_kernelbase", raw_kernelbase;
    fn GetProcessHeap() -> u64;
    fn OpenProcess(access: u32, inherit: u32, pid: u32) -> u64;
    fn CloseHandle(h: u64) -> u32;
    fn CreateEventW(attributes: u64, manual: u32, initial: u32, name: u64) -> u64;
    fn CreateFileW(name: u64, access: u32, share: u32, sa: u64, disposition: u32, flags: u32, template: u64) -> u64;
    fn ReadFile(h: u64, buffer: u64, size: u32, read: u64, overlapped: u64) -> u32;
    fn GetFileSizeEx(h: u64, size: u64) -> u32;
    fn GetCurrentProcessId() -> u32;
    fn GetCurrentThreadId() -> u32;
    fn GetTickCount() -> u32;
    fn FindResourceW(module: u64, name: u64, ty: u64) -> u64;
    fn LoadResource(module: u64, res: u64) -> u64;
    fn LockResource(data: u64) -> u64;
    fn SizeofResource(module: u64, res: u64) -> u32;
    fn GlobalAlloc(flags: u32, size: u64) -> u64;
    fn GlobalLock(h: u64) -> u64;
    fn GlobalUnlock(h: u64) -> u32;
    fn GlobalFree(h: u64) -> u64;
    fn GlobalSize(h: u64) -> u64;
    fn GlobalFlags(h: u64) -> u32;
    fn LocalAlloc(flags: u32, size: u64) -> u64;
    fn LocalReAlloc(h: u64, size: u64, flags: u32) -> u64;
    fn LocalLock(h: u64) -> u64;
    fn LocalUnlock(h: u64) -> u32;
    fn LocalFree(h: u64) -> u64;
    fn LocalSize(h: u64) -> u64;
    fn CompareStringW(locale: u32, flags: u32, a: u64, na: i32, b: u64, nb: i32) -> i32;
    fn GetCPInfo(cp: u32, info: u64) -> u32;
    fn GetModuleFileNameW(module: u64, out: u64, size: u32) -> u32;
    fn GetUserDefaultLCID() -> u32;
    fn MultiByteToWideChar(cp: u32, flags: u32, src: u64, len: i32, dst: u64, dstlen: i32) -> i32;
    fn WideCharToMultiByte(cp: u32, flags: u32, src: u64, len: i32, dst: u64, dstlen: i32, def: u64, used: u64) -> i32;
}

// user32.dll's ProcessHeap, SecretHeap and HeapBlock over ntdll's heap,
// and its owners for the global and local blocks it hands out or takes
// back (D682 items 1 and 2).
guest_common::process_heap!(RtlAllocateHeap, RtlFreeHeap);
guest_common::global_mem!(GlobalAlloc, GlobalFree);
guest_common::local_mem!(LocalAlloc, LocalReAlloc, LocalFree);
