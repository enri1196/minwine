//! Functions imported from our ntdll.dll and kernelbase.dll, through the
//! import libraries guest-build generates from their `exports.def` (the
//! pattern of combase's imports). On a host `cargo check` there is nothing
//! to link, so the wrappers are compiled to a fail-fast there.

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn RtlAllocateHeap(heap: Ptr, flags: u32, size: Ptr) -> Ptr as wide;
    fn RtlFreeHeap(heap: Ptr, flags: u32, ptr: Ptr) -> u8;
    fn RtlNtStatusToDosError(status: u32) -> u32;
    fn NtTestAlert() -> u32;
    fn RtlAcquireSRWLockExclusive(lock: Ptr) -> ();
    fn RtlReleaseSRWLockExclusive(lock: Ptr) -> ();
    fn RtlImpersonateSelf(level: u32) -> u32;
    fn NtOpenProcessToken(process: SPtr, access: u32, token: Ptr) -> u32;
    fn NtClose(h: SPtr) -> u32;
    fn RtlNewSecurityObject(parent: Ptr, creator: Ptr, out: Ptr, container: u8, token: Ptr, mapping: Ptr) -> u32;
    fn RtlMakeSelfRelativeSD(descriptor: Ptr, out: Ptr, length: Ptr) -> u32;
    fn RtlQuerySecurityObject(object: Ptr, info: u32, out: Ptr, length: u32, need: Ptr) -> u32;
    fn RtlSetSecurityObject(info: u32, change: Ptr, object: Ptr, mapping: Ptr, token: Ptr) -> u32;
    fn NtTerminateProcess(process: SPtr, status: u32) -> u32;
    fn NtQueryInformationToken(token: SPtr, class: u32, out: Ptr, length: u32, need: Ptr) -> u32;
    fn NtCreateDirectoryObject(out: Ptr, access: u32, oa: Ptr) -> u32;
    fn NtOpenDirectoryObject(out: Ptr, access: u32, oa: Ptr) -> u32;
    fn NtQueryDirectoryObject(
        h: SPtr, out: Ptr, length: u32, single: u8, restart: u8, context: Ptr, need: Ptr
    ) -> u32;
    fn NtCreateEvent(out: Ptr, access: u32, oa: Ptr, kind: u32, initial: u8) -> u32;
    fn NtOpenEvent(out: Ptr, access: u32, oa: Ptr) -> u32;
    fn NtQueryObject(h: SPtr, class: u32, out: Ptr, length: u32, need: Ptr) -> u32;
}

#[cfg(not(target_arch = "x86"))]
guest_common::imports! { "minwine_ntdll", raw_ntdll_x64;
    fn RtlUnwindEx(frame: u64, ip: u64, record: u64, value: u64, context: u64, history: u64) -> ();
}

// x86 has no RtlUnwindEx (D1131).
#[cfg(target_arch = "x86")]
guest_common::imports! { "minwine_ntdll", raw_ntdll_x86;
    fn RtlUnwind(frame: Ptr, ip: Ptr, record: Ptr, value: Ptr) -> ();
}

guest_common::imports! { "minwine_kernelbase", raw_kernelbase;
    fn GetProcessHeap() -> Ptr as wide;
    fn GetStartupInfoW(info: Ptr) -> ();
    fn OpenProcess(access: u32, inherit: u32, pid: u32) -> SPtr as wide_s;
    fn OpenThread(access: u32, inherit: u32, tid: u32) -> SPtr as wide_s;
    fn GetSystemPowerStatus(out: Ptr) -> u32;
    fn SetHandleInformation(h: SPtr, mask: u32, flags: u32) -> u32;
    fn GetHandleInformation(h: SPtr, flags: Ptr) -> u32;
    fn GetProcessId(process: SPtr) -> u32;
    fn QueryFullProcessImageNameW(process: SPtr, flags: u32, out: Ptr, size: Ptr) -> u32;
    fn SetEvent(h: SPtr) -> u32;
    fn WaitForMultipleObjects(count: u32, handles: Ptr, all: u32, ms: u32) -> u32;
    fn CloseHandle(h: SPtr) -> u32;
    fn CreateFileMappingW(file: SPtr, sa: Ptr, protect: u32, hi: u32, lo: u32, name: Ptr) -> SPtr as wide_s;
    fn MapViewOfFile(section: SPtr, access: u32, hi: u32, lo: u32, size: Ptr) -> Ptr as wide;
    fn UnmapViewOfFile(address: Ptr) -> u32;
    fn TerminateProcess(process: SPtr, code: u32) -> u32;
    fn CreateEventW(attributes: Ptr, manual: u32, initial: u32, name: Ptr) -> SPtr as wide_s;
    fn CreateFileW(name: Ptr, access: u32, share: u32, sa: Ptr, disposition: u32, flags: u32, template: SPtr) -> SPtr as wide_s;
    fn ReadFile(h: SPtr, buffer: Ptr, size: u32, read: Ptr, overlapped: Ptr) -> u32;
    fn GetFileSizeEx(h: SPtr, size: Ptr) -> u32;
    fn FindFirstFileW(name: Ptr, data: Ptr) -> SPtr as wide_s;
    fn FindNextFileW(find: SPtr, data: Ptr) -> u32;
    fn FindClose(find: SPtr) -> u32;
    fn GetLogicalDrives() -> u32;
    fn GetCurrentDirectoryW(size: u32, out: Ptr) -> u32;
    fn SetCurrentDirectoryW(path: Ptr) -> u32;
    fn GetCurrentProcessId() -> u32;
    fn GetCurrentThreadId() -> u32;
    fn GetTickCount() -> u32;
    fn GetSystemTimePreciseAsFileTime(time: Ptr) -> ();
    fn FindResourceW(module: Ptr, name: Ptr, ty: Ptr) -> Ptr as wide;
    fn EnumResourceNamesW(module: Ptr, ty: Ptr, each: Ptr, param: SPtr) -> u32;
    fn LoadLibraryExW(name: Ptr, file: SPtr, flags: u32) -> Ptr as wide;
    fn FreeLibrary(module: Ptr) -> u32;
    fn LoadResource(module: Ptr, res: Ptr) -> Ptr as wide;
    fn LockResource(data: Ptr) -> Ptr as wide;
    fn SizeofResource(module: Ptr, res: Ptr) -> u32;
    fn GlobalAlloc(flags: u32, size: Ptr) -> Ptr as wide;
    fn GlobalLock(h: Ptr) -> Ptr as wide;
    fn GlobalUnlock(h: Ptr) -> u32;
    fn GlobalFree(h: Ptr) -> Ptr as wide;
    fn GlobalSize(h: Ptr) -> Ptr as wide;
    fn GlobalFlags(h: Ptr) -> u32;
    fn LocalAlloc(flags: u32, size: Ptr) -> Ptr as wide;
    fn LocalReAlloc(h: Ptr, size: Ptr, flags: u32) -> Ptr as wide;
    fn LocalLock(h: Ptr) -> Ptr as wide;
    fn LocalUnlock(h: Ptr) -> u32;
    fn LocalFree(h: Ptr) -> Ptr as wide;
    fn LocalSize(h: Ptr) -> Ptr as wide;
    fn CompareStringW(locale: u32, flags: u32, a: Ptr, na: i32, b: Ptr, nb: i32) -> i32;
    fn GetCPInfo(cp: u32, info: Ptr) -> u32;
    fn GetModuleHandleW(name: Ptr) -> Ptr as wide;
    fn GetProcAddress(module: Ptr, name: Ptr) -> Ptr as wide;
    fn GetModuleFileNameW(module: Ptr, out: Ptr, size: u32) -> u32;
    fn GetUserDefaultLCID() -> u32;
    fn MultiByteToWideChar(cp: u32, flags: u32, src: Ptr, len: i32, dst: Ptr, dstlen: i32) -> i32;
    fn WideCharToMultiByte(cp: u32, flags: u32, src: Ptr, len: i32, dst: Ptr, dstlen: i32, def: Ptr, used: Ptr) -> i32;
}

// user32.dll's ProcessHeap, SecretHeap and HeapBlock over ntdll's heap,
// and its owners for the global and local blocks it hands out or takes
// back (D682 items 1 and 2).
guest_common::process_heap!(RtlAllocateHeap, RtlFreeHeap);
guest_common::global_mem!(GlobalAlloc, GlobalFree);
guest_common::local_mem!(LocalAlloc, LocalReAlloc, LocalFree);
