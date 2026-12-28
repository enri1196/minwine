//! Functions imported from our ntdll.dll, kernelbase.dll and combase.dll,
//! through the import libraries guest-build generates from their
//! `exports.def` (D479).
//!
//! Each import gets a safe wrapper of the same name: the arguments are
//! integers and guest pointers (numbers). On a host `cargo check` there is
//! nothing to link, so the wrappers are compiled to a fail-fast there.

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn RtlAllocateHeap(heap: Ptr, flags: u32, size: Ptr) -> Ptr as wide;
    fn RtlFreeHeap(heap: Ptr, flags: u32, ptr: Ptr) -> u8;
    fn RtlAcquireSRWLockShared(lock: Ptr) -> ();
    fn RtlReleaseSRWLockShared(lock: Ptr) -> ();
    fn RtlAcquireSRWLockExclusive(lock: Ptr) -> ();
    fn RtlReleaseSRWLockExclusive(lock: Ptr) -> ();
}

guest_common::imports! { "minwine_kernelbase", raw_kernelbase;
    fn CreateThread(attributes: Ptr, stack: Ptr, start: Ptr, param: Ptr, flags: u32, tid: Ptr) -> SPtr as wide_s;
    fn CreateEventW(attributes: Ptr, manual: u32, initial: u32, name: Ptr) -> SPtr as wide_s;
    fn WaitForSingleObject(handle: Ptr, ms: u32) -> u32;
    fn GetModuleHandleExW(flags: u32, name: Ptr, out: (crate::ptr::GuestPtr<nt_types::Ptr>)) -> u32;
    fn CloseHandle(handle: Ptr) -> u32;
    fn SetEvent(handle: Ptr) -> u32;
    fn GetModuleFileNameW(module: Ptr, buffer: (crate::ptr::GuestPtr<u16>), size: u32) -> u32;
    fn GetCurrentProcessId() -> u32;
}

guest_common::imports! { "minwine_combase", raw_combase;
    fn CoTaskMemAlloc(size: Ptr) -> Ptr as wide;
    fn CoTaskMemFree(ptr: Ptr) -> ();
    fn CoCreateFreeThreadedMarshaler(outer: (crate::Unknown), out: (crate::ptr::GuestPtr<crate::Unknown>)) -> u32;
    fn CoInitializeEx(reserved: Ptr, coinit: u32) -> u32;
    fn CoUninitialize() -> ();
    fn minwine_com_internal_thread() -> ();
    fn CoCreateGuid(guid: (crate::ptr::GuestPtr<crate::Guid>)) -> u32;
}

guest_common::process_heap!(RtlAllocateHeap, RtlFreeHeap);
guest_common::co_task_mem!(CoTaskMemAlloc, CoTaskMemFree);
guest_common::srw_locks!(
    RtlAcquireSRWLockExclusive,
    RtlReleaseSRWLockExclusive,
    RtlAcquireSRWLockShared,
    RtlReleaseSRWLockShared
);
