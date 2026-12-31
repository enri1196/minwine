//! Functions imported from our ntdll.dll and kernelbase.dll, through the
//! import libraries guest-build generates from their `exports.def`.
//!
//! Each import gets a safe wrapper of the same name: the arguments are
//! integers, handles and guest pointers. On a host `cargo check` there is
//! nothing to link, so the wrappers are compiled to a fail-fast there.

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn RtlAllocateHeap(heap: Ptr, flags: u32, size: Ptr) -> Ptr as wide;
    fn RtlFreeHeap(heap: Ptr, flags: u32, ptr: Ptr) -> u8;
    fn NtCreateEvent(
        handle: (crate::ptr::GuestPtr<crate::handle::Handle>), access: u32, oa: Ptr, event_type: u32, initial: u8,
    ) -> (nt_types::NtStatus);
    fn NtSetEvent(
        handle: (crate::handle::Handle), previous: (crate::ptr::GuestPtr<i32>),
    ) -> (nt_types::NtStatus);
    fn NtResetEvent(
        handle: (crate::handle::Handle), previous: (crate::ptr::GuestPtr<i32>),
    ) -> (nt_types::NtStatus);
    // D1454: whether two handles are of one socket.
    fn NtCompareObjects(
        first: (crate::handle::Handle), second: (crate::handle::Handle),
    ) -> (nt_types::NtStatus);
    fn NtClose(handle: (crate::handle::Handle)) -> (nt_types::NtStatus);
    fn NtWaitForMultipleObjects(
        count: u32, handles: (crate::ptr::GuestPtr<crate::handle::Handle>), wait_type: u32, alertable: u8,
        timeout: (crate::ptr::GuestPtr<i64>),
    ) -> (nt_types::NtStatus);
    fn NtDuplicateObject(
        source_process: (crate::handle::Handle), source: (crate::handle::Handle),
        target_process: (crate::handle::Handle), target: (crate::ptr::GuestPtr<crate::handle::Handle>),
        access: u32, attributes: u32, options: u32,
    ) -> (nt_types::NtStatus);
    // D1441: a lookup's or an overlapped call's end, written into memory that
    // the program may have freed since.
    fn NtWriteVirtualMemory(
        process: (crate::handle::Handle), base: (crate::ptr::GuestPtr<u8>), buffer: (crate::ptr::GuestPtr<u8>),
        size: Ptr, written: (crate::ptr::GuestPtr<nt_types::Ptr>),
    ) -> (nt_types::NtStatus);
    fn NtReadVirtualMemory(
        process: (crate::handle::Handle), base: (crate::ptr::GuestPtr<u8>), buffer: (crate::ptr::GuestPtr<u8>),
        size: Ptr, read: (crate::ptr::GuestPtr<nt_types::Ptr>),
    ) -> (nt_types::NtStatus);
    // D1441: a completion routine's APC, and the waits for the overlapped calls.
    fn NtQueueApcThread(
        thread: (crate::handle::Handle), apc: (crate::ptr::FnPtr<crate::completion::Apc>),
        a1: (crate::ptr::FnPtr<crate::completion::Routine>), a2: (crate::ptr::GuestPtr<nt_types::abi::Overlapped>), a3: (crate::error::WsaError),
    ) -> (nt_types::NtStatus);
    fn RtlWaitOnAddress(address: Ptr, compare: (crate::ptr::GuestPtr<u32>), size: Ptr, timeout: (crate::ptr::GuestPtr<i64>)) -> u32;
    fn RtlWakeAddressAll(address: Ptr) -> ();
    fn RtlAcquireSRWLockExclusive(lock: Ptr) -> ();
    fn RtlReleaseSRWLockExclusive(lock: Ptr) -> ();
    fn RtlAcquireSRWLockShared(lock: Ptr) -> ();
    fn RtlReleaseSRWLockShared(lock: Ptr) -> ();
}

guest_common::imports! { "minwine_kernelbase", raw_kernelbase;
    fn TlsAlloc() -> u32;
    fn TlsFree(i: u32) -> u32;
    fn TlsGetValue(i: u32) -> Ptr as wide;
    fn TlsSetValue(i: u32, v: Ptr) -> u32;
    fn GetCurrentProcessId() -> u32;
    // D914: a thread of this DLL's own, and `WSAGetOverlappedResult`'s wait.
    fn CreateThread(
        attributes: Ptr, stack: Ptr, start: (crate::ptr::FnPtr<crate::kernel::Start>), argument: Ptr, flags: u32, id: (crate::ptr::GuestPtr<u32>),
    ) -> (crate::handle::Handle);
    fn WaitForSingleObject(handle: (crate::handle::Handle), ms: u32) -> u32;
    // D1325: the time limit of the connect calls.
    fn GetTickCount64() -> u64;
    fn GetCurrentThreadStackLimits(
        low: (crate::ptr::GuestPtr<nt_types::Ptr>), high: (crate::ptr::GuestPtr<nt_types::Ptr>),
    ) -> ();
    // D1203: user32's functions for the window messages, and the DLL kept
    // loaded while its threads run.
    fn LoadLibraryExW(
        name: (crate::ptr::GuestPtr<u16>), file: (crate::handle::Handle), flags: u32,
    ) -> (crate::handle::HModule);
    fn GetProcAddress(module: (crate::handle::HModule), name: (crate::ptr::GuestPtr<u8>)) -> Ptr as wide;
    fn GetModuleHandleExW(
        flags: u32, name: (crate::ptr::GuestPtr<u16>), module: (crate::ptr::GuestPtr<crate::handle::HModule>),
    ) -> u32;
    // D1453, private: `CancelIo` and `CancelIoEx` reach the overlapped calls.
    fn minwine_cancel_on_socket(cancel: (crate::ptr::FnPtr<crate::pending::Cancel>)) -> ();
}

// ws2_32.dll's ProcessHeap and HeapBlock over the two heap imports above
// (D682 item 2): its scratch buffers, per-thread blocks and the addrinfo
// nodes the program frees with freeaddrinfo.
guest_common::process_heap!(RtlAllocateHeap, RtlFreeHeap);

guest_common::srw_locks!(
    RtlAcquireSRWLockExclusive,
    RtlReleaseSRWLockExclusive,
    RtlAcquireSRWLockShared,
    RtlReleaseSRWLockShared
);
