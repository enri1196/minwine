//! Functions imported from our ntdll.dll and kernelbase.dll, through the
//! import libraries guest-build generates from their `exports.def` (D505
//! item 1).
//!
//! Each import gets a safe wrapper of the same name: the arguments are
//! integers and guest pointers (numbers). On a host `cargo check` there is
//! nothing to link, so the wrappers are compiled to a fail-fast there.

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn RtlAllocateHeap(heap: u64, flags: u32, size: u64) -> u64;
    fn RtlFreeHeap(heap: u64, flags: u32, block: u64) -> u32;
    fn RtlAcquireSRWLockExclusive(lock: u64) -> ();
    fn RtlReleaseSRWLockExclusive(lock: u64) -> ();
    fn RtlAcquireSRWLockShared(lock: u64) -> ();
    fn RtlReleaseSRWLockShared(lock: u64) -> ();
    fn RtlWaitOnAddress(address: u64, compare: u64, size: u64, timeout: u64) -> u32;
    fn RtlWakeAddressAll(address: u64) -> ();
}

guest_common::imports! { "minwine_kernelbase", raw_kernelbase;
    fn CreateThread(attributes: u64, stack: u64, start: u64, param: u64, flags: u32, tid: u64) -> u64;
    fn ResumeThread(thread: u64) -> u32;
    fn SetThreadPriority(thread: u64, priority: i32) -> u32;
    fn GetCurrentThreadId() -> u32;
    fn GetModuleHandleExW(flags: u32, name: u64, out: u64) -> u32;
    fn LoadLibraryW(name: u64) -> u64;
    fn GetProcAddress(module: u64, name: u64) -> u64;
    fn CreateEventW(attributes: u64, manual: u32, initial: u32, name: u64) -> u64;
    fn WaitForSingleObject(handle: u64, ms: u32) -> u32;
    fn WaitForMultipleObjects(count: u32, handles: u64, all: u32, ms: u32) -> u32;
    fn SetEvent(handle: u64) -> u32;
    fn CloseHandle(handle: u64) -> u32;
}

guest_common::process_heap!(RtlAllocateHeap, RtlFreeHeap);
