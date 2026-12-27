//! Functions imported from our ntdll.dll and kernelbase.dll, through the
//! import libraries guest-build generates from their `exports.def`.
//!
//! Each import gets a safe wrapper of the same name: the arguments are
//! integers and guest pointers (numbers). On a host `cargo check` there is
//! nothing to link, so the wrappers are compiled to a fail-fast there.

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn RtlAllocateHeap(heap: Ptr, flags: u32, size: Ptr) -> u64;
    fn RtlFreeHeap(heap: Ptr, flags: u32, ptr: Ptr) -> u8;
    fn RtlReAllocateHeap(heap: SPtr, flags: u32, ptr: Ptr, size: Ptr) -> u64;
    fn RtlSizeHeap(heap: SPtr, flags: u32, ptr: Ptr) -> u64;
    fn RtlValidateHeap(heap: SPtr, flags: u32, ptr: Ptr) -> u8;
    fn RtlAcquireSRWLockExclusive(lock: Ptr) -> ();
    fn RtlReleaseSRWLockExclusive(lock: Ptr) -> ();
    fn RtlAcquireSRWLockShared(lock: Ptr) -> ();
    fn RtlReleaseSRWLockShared(lock: Ptr) -> ();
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
    fn GetProcessHeap() -> u64;
    fn GetLastError() -> u32;
    fn SetLastError(e: u32) -> ();
    fn TlsAlloc() -> u32;
    fn TlsGetValue(i: u32) -> u64;
    fn TlsSetValue(i: u32, v: Ptr) -> u32;
    fn GetCurrentThreadId() -> u32;
    fn GetCurrentProcessId() -> u32;
    fn CreateThread(sa: Ptr, stack: Ptr, start: Ptr, param: Ptr, flags: u32, tid: Ptr) -> u64;
    fn CreateEventW(sa: Ptr, manual: u32, initial: u32, name: Ptr) -> u64;
    fn SetEvent(h: SPtr) -> u32;
    fn ResetEvent(h: SPtr) -> u32;
    fn CloseHandle(h: SPtr) -> u32;
    fn WaitForSingleObject(h: SPtr, ms: u32) -> u32;
    fn WaitForMultipleObjectsEx(count: u32, handles: Ptr, all: u32, ms: u32, alertable: u32) -> u32;
    fn Sleep(ms: u32) -> ();
    fn GetTickCount64() -> u64;
    fn GetSystemTimeAsFileTime(out: Ptr) -> ();
    fn LoadLibraryExW(name: Ptr, file: SPtr, flags: u32) -> u64;
    fn GetProcAddress(module: Ptr, name: Ptr) -> u64;
    fn GetModuleHandleW(name: Ptr) -> u64;
    fn FreeLibrary(module: Ptr) -> u32;
    fn RegOpenKeyExW(key: SPtr, sub: Ptr, options: u32, sam: u32, out: Ptr) -> u32;
    fn RegQueryValueExW(key: SPtr, name: Ptr, reserved: Ptr, ty: Ptr, data: Ptr, size: Ptr) -> u32;
    fn RegCloseKey(key: SPtr) -> u32;
    fn ExpandEnvironmentStringsW(src: Ptr, dst: Ptr, size: u32) -> u32;
    fn FindActCtxSectionGuid(flags: u32, ext: Ptr, section: u32, guid: Ptr, data: Ptr) -> u32;
    fn FindActCtxSectionStringW(flags: u32, ext: Ptr, section: u32, key: Ptr, data: Ptr) -> u32;
    fn RaiseFailFastException(record: Ptr, context: Ptr, flags: u32) -> ();
    fn GlobalAlloc(flags: u32, size: Ptr) -> u64;
    fn GlobalReAlloc(h: Ptr, size: Ptr, flags: u32) -> u64;
    fn GlobalSize(h: (crate::handle::HGlobal)) -> u64;
    fn GlobalLock(h: (crate::handle::HGlobal)) -> u64;
    fn GlobalUnlock(h: (crate::handle::HGlobal)) -> u32;
    fn GlobalFree(h: Ptr) -> u64;
}

guest_common::process_heap!(RtlAllocateHeap, RtlFreeHeap);
guest_common::global_mem!(GlobalAlloc, GlobalReAlloc, GlobalFree);
guest_common::srw_locks!(
    RtlAcquireSRWLockExclusive,
    RtlReleaseSRWLockExclusive,
    RtlAcquireSRWLockShared,
    RtlReleaseSRWLockShared
);
