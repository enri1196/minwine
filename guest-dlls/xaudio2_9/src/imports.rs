//! Functions imported from our ntdll.dll and kernelbase.dll, through the
//! import libraries guest-build generates from their `exports.def` (D505
//! item 1).
//!
//! Each import gets a safe wrapper of the same name: the arguments are
//! integers, handles and guest pointers. On a host `cargo check` there is
//! nothing to link, so the wrappers are compiled to a fail-fast there.

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn RtlAllocateHeap(heap: Ptr, flags: u32, size: Ptr) -> Ptr as wide;
    fn RtlReAllocateHeap(heap: Ptr, flags: u32, block: Ptr, size: Ptr) -> Ptr as wide;
    fn RtlFreeHeap(heap: Ptr, flags: u32, block: Ptr) -> u32;
    fn RtlInitializeCriticalSection(section: Ptr) -> u32;
    fn RtlEnterCriticalSection(section: Ptr) -> u32;
    fn RtlLeaveCriticalSection(section: Ptr) -> u32;
    fn RtlDeleteCriticalSection(section: Ptr) -> u32;
    fn RtlAcquireSRWLockExclusive(lock: Ptr) -> ();
    fn RtlReleaseSRWLockExclusive(lock: Ptr) -> ();
    fn RtlAcquireSRWLockShared(lock: Ptr) -> ();
    fn RtlReleaseSRWLockShared(lock: Ptr) -> ();
    fn RtlQueryPerformanceCounter(counter: (crate::ptr::GuestPtr<i64>)) -> u8;
    fn RtlQueryPerformanceFrequency(frequency: (crate::ptr::GuestPtr<i64>)) -> u8;
    fn NtQueryVirtualMemory(process: SPtr, address: Ptr, class: u32, info: Ptr, length: Ptr, returned: Ptr) -> u32;
    fn RtlWaitOnAddress(
        address: (crate::ptr::GuestPtr<u32>),
        compare: (crate::ptr::GuestPtr<u32>),
        size: Ptr,
        timeout: (crate::ptr::GuestPtr<i64>),
    ) -> u32;
    fn RtlWakeAddressAll(address: (crate::ptr::GuestPtr<u32>)) -> ();
}

guest_common::imports! { "minwine_kernelbase", raw_kernelbase;
    fn CreateThread(attributes: Ptr, stack: Ptr, start: Ptr, param: Ptr, flags: u32, tid: Ptr) -> SPtr as wide_s;
    fn SetThreadPriority(thread: (crate::Handle), priority: i32) -> u32;
    fn GetCurrentThreadId() -> u32;
    fn GetModuleHandleExW(flags: u32, name: Ptr, out: (crate::ptr::GuestPtr<nt_types::Ptr>)) -> u32;
    fn LoadLibraryW(name: (crate::ptr::GuestPtr<u16>)) -> Ptr as wide;
    fn GetProcAddress(module: Ptr, name: (crate::ptr::GuestPtr<u8>)) -> Ptr as wide;
    fn CreateEventW(attributes: Ptr, manual: u32, initial: u32, name: Ptr) -> SPtr as wide_s;
    fn WaitForSingleObject(handle: (crate::Handle), ms: u32) -> u32;
    fn WaitForMultipleObjects(count: u32, handles: (crate::ptr::GuestPtr<crate::Handle>), all: u32, ms: u32) -> u32;
    fn SetEvent(event: (crate::Handle)) -> u32;
    fn CloseHandle(handle: (crate::Handle)) -> u32;
}

guest_common::process_heap!(RtlAllocateHeap, RtlReAllocateHeap, RtlFreeHeap);
guest_common::guest_mutex!(
    RtlInitializeCriticalSection,
    RtlEnterCriticalSection,
    RtlLeaveCriticalSection,
    RtlDeleteCriticalSection
);

/// The slim lock and what it guards, in a module of its own: `srw_locks!`
/// makes a `GuestMutex` too, and this DLL's is the critical section above,
/// which its owner may take again.
mod slim {
    guest_common::srw_locks!(
        super::RtlAcquireSRWLockExclusive,
        super::RtlReleaseSRWLockExclusive,
        super::RtlAcquireSRWLockShared,
        super::RtlReleaseSRWLockShared
    );
}
pub use guest_common::sync::SpinLock;
pub use slim::RwLock;
