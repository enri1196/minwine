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
    fn RtlAcquireSRWLockShared(lock: Ptr) -> ();
    fn RtlReleaseSRWLockShared(lock: Ptr) -> ();
    fn RtlWaitOnAddress(address: Ptr, compare: Ptr, size: Ptr, timeout: Ptr) -> u32;
    fn RtlWakeAddressAll(address: Ptr) -> ();
}

guest_common::imports! { "minwine_kernelbase", raw_kernelbase;
    fn CreateThread(attributes: Ptr, stack: Ptr, start: Ptr, param: Ptr, flags: u32, tid: Ptr) -> u64;
    fn ResumeThread(thread: SPtr) -> u32;
    fn SetThreadPriority(thread: SPtr, priority: i32) -> u32;
    fn GetCurrentThreadId() -> u32;
    fn GetModuleHandleExW(flags: u32, name: Ptr, out: Ptr) -> u32;
    fn LoadLibraryW(name: Ptr) -> u64;
    fn GetProcAddress(module: Ptr, name: Ptr) -> u64;
    fn CreateEventW(attributes: Ptr, manual: u32, initial: u32, name: Ptr) -> u64;
    fn WaitForSingleObject(handle: SPtr, ms: u32) -> u32;
    fn WaitForMultipleObjects(count: u32, handles: Ptr, all: u32, ms: u32) -> u32;
    fn SetEvent(handle: SPtr) -> u32;
    fn CloseHandle(handle: SPtr) -> u32;
}

guest_common::process_heap!(RtlAllocateHeap, RtlFreeHeap);
