//! Functions imported from our ntdll.dll and kernelbase.dll, through the
//! import libraries guest-build generates from their `exports.def`.
//!
//! Each import gets a safe wrapper of the same name. On a host `cargo check`
//! there is nothing to link, so the wrappers are compiled to a fail-fast there.
//!
//! The heap's functions take numbers: `process_heap!` and `global_mem!` make
//! the owners of blocks out of them.

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn RtlAllocateHeap(heap: Ptr, flags: u32, size: Ptr) -> Ptr as wide;
    fn RtlFreeHeap(heap: Ptr, flags: u32, ptr: Ptr) -> u8;
    fn RtlReAllocateHeap(heap: SPtr, flags: u32, ptr: Ptr, size: Ptr) -> Ptr as wide;
    fn RtlSizeHeap(heap: SPtr, flags: u32, ptr: Ptr) -> Ptr as wide;
    fn RtlValidateHeap(heap: SPtr, flags: u32, ptr: Ptr) -> u8;
    fn RtlAcquireSRWLockExclusive(lock: Ptr) -> ();
    fn RtlReleaseSRWLockExclusive(lock: Ptr) -> ();
    fn RtlAcquireSRWLockShared(lock: Ptr) -> ();
    fn RtlReleaseSRWLockShared(lock: Ptr) -> ();
}

#[cfg(not(target_arch = "x86"))]
guest_common::imports! { "minwine_ntdll", raw_ntdll_x64;
    fn RtlUnwindEx(
        frame: Ptr, target: Ptr, record: (crate::ptr::GuestPtr<nt_types::abi::ExceptionRecord>), value: Ptr,
        context: Ptr, history: Ptr,
    ) -> ();
}

// x86 has no RtlUnwindEx (D1131).
#[cfg(target_arch = "x86")]
guest_common::imports! { "minwine_ntdll", raw_ntdll_x86;
    fn RtlUnwind(
        frame: Ptr, target: Ptr, record: (crate::ptr::GuestPtr<nt_types::abi::ExceptionRecord>), value: Ptr,
    ) -> ();
}

guest_common::imports! { "minwine_kernelbase", raw_kernelbase;
    fn GetProcessHeap() -> Ptr as wide;
    fn GetLastError() -> u32;
    fn SetLastError(e: u32) -> ();
    fn TlsAlloc() -> u32;
    fn TlsGetValue(slot: u32) -> crate::ptr::GuestPtr<crate::base::ThreadState>;
    fn TlsSetValue(slot: u32, state: (crate::ptr::GuestPtr<crate::base::ThreadState>)) -> u32;
    fn GetCurrentThreadId() -> u32;
    fn GetCurrentProcessId() -> u32;
    fn CreateThread(
        sa: (crate::ptr::GuestPtr<nt_types::abi::SecurityAttributes>), stack: Ptr, start: (crate::call::Start),
        param: (crate::ptr::GuestPtr<guest_common::com::IUnknown>), flags: u32, tid: (crate::ptr::GuestPtr<u32>),
    ) -> crate::handle::Handle;
    fn CreateEventW(
        sa: (crate::ptr::GuestPtr<nt_types::abi::SecurityAttributes>), manual: u32, initial: u32,
        name: (crate::ptr::GuestPtr<u16>),
    ) -> crate::handle::Handle;
    fn SetEvent(event: (crate::handle::Handle)) -> u32;
    fn CloseHandle(h: (crate::handle::Handle)) -> u32;
    fn WaitForSingleObject(h: (crate::handle::Handle), ms: u32) -> u32;
    fn WaitForMultipleObjectsEx(
        count: u32, handles: (crate::ptr::GuestPtr<crate::handle::Handle>), all: u32, ms: u32, alertable: u32,
    ) -> u32;
    fn Sleep(ms: u32) -> ();
    fn GetTickCount64() -> u64;
    fn GetSystemTimeAsFileTime(out: (crate::ptr::GuestPtr<u64>)) -> ();
    fn LoadLibraryExW(
        name: (crate::ptr::GuestPtr<u16>), file: (crate::handle::Handle), flags: u32,
    ) -> crate::handle::HModule;
    // `handle::export` gives the address its type.
    fn GetProcAddress(module: (crate::handle::HModule), name: (crate::ptr::GuestPtr<u8>)) -> Ptr as wide;
    fn GetModuleHandleW(name: (crate::ptr::GuestPtr<u16>)) -> crate::handle::HModule;
    fn FreeLibrary(module: (crate::handle::HModule)) -> u32;
    fn RegOpenKeyExW(
        key: (crate::handle::HKey), sub: (crate::ptr::GuestPtr<u16>), options: u32, sam: u32,
        out: (crate::ptr::GuestPtr<crate::handle::HKey>),
    ) -> u32;
    fn RegQueryValueExW(
        key: (crate::handle::HKey), name: (crate::ptr::GuestPtr<u16>), reserved: (crate::ptr::GuestPtr<u32>),
        kind: (crate::ptr::GuestPtr<u32>), data: (crate::ptr::GuestPtr<u8>), size: (crate::ptr::GuestPtr<u32>),
    ) -> u32;
    fn RegCloseKey(key: (crate::handle::HKey)) -> u32;
    fn ExpandEnvironmentStringsW(
        from: (crate::ptr::GuestPtr<u16>), to: (crate::ptr::GuestPtr<u16>), size: u32,
    ) -> u32;
    fn FindActCtxSectionGuid(
        flags: u32, extension: (crate::ptr::GuestPtr<guest_common::com::Guid>), section: u32,
        guid: (crate::ptr::GuestPtr<guest_common::com::Guid>),
        data: (crate::ptr::GuestPtr<nt_types::abi::ActCtxSectionKeyedData>),
    ) -> u32;
    fn FindActCtxSectionStringW(
        flags: u32, extension: (crate::ptr::GuestPtr<guest_common::com::Guid>), section: u32,
        name: (crate::ptr::GuestPtr<u16>), data: (crate::ptr::GuestPtr<nt_types::abi::ActCtxSectionKeyedData>),
    ) -> u32;
    fn RaiseFailFastException(record: Ptr, context: Ptr, flags: u32) -> ();
    fn GlobalAlloc(flags: u32, size: Ptr) -> Ptr as wide;
    fn GlobalReAlloc(h: Ptr, size: Ptr, flags: u32) -> Ptr as wide;
    fn GlobalSize(h: (crate::handle::HGlobal)) -> Ptr as wide;
    fn GlobalLock(h: (crate::handle::HGlobal)) -> Ptr as wide;
    fn GlobalUnlock(h: (crate::handle::HGlobal)) -> u32;
    fn GlobalFree(h: Ptr) -> Ptr as wide;
}

guest_common::process_heap!(RtlAllocateHeap, RtlFreeHeap);
guest_common::global_mem!(GlobalAlloc, GlobalReAlloc, GlobalFree);
guest_common::srw_locks!(
    RtlAcquireSRWLockExclusive,
    RtlReleaseSRWLockExclusive,
    RtlAcquireSRWLockShared,
    RtlReleaseSRWLockShared
);
