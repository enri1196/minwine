//! Functions imported from bcryptprimitives.dll, ntdll.dll and
//! kernelbase.dll, through the import libraries guest-build generates from
//! their `exports.def`.

guest_common::imports! { "minwine_bcryptprimitives", raw_bcryptprimitives;
    fn ProcessPrng(data: (crate::ptr::GuestPtr<u8>), len: Ptr) -> u32;
}

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn RtlAllocateHeap(heap: Ptr, flags: u32, size: Ptr) -> Ptr as wide;
    fn RtlFreeHeap(heap: Ptr, flags: u32, ptr: Ptr) -> u8;
    fn RtlUnwindEx(
        frame: Ptr, target: Ptr, record: (crate::ptr::GuestPtr<nt_types::abi::ExceptionRecord>), retval: Ptr,
        context: Ptr, history: Ptr,
    ) -> ();
    fn RtlAcquireSRWLockShared(lock: Ptr) -> ();
    fn RtlReleaseSRWLockShared(lock: Ptr) -> ();
    fn RtlAcquireSRWLockExclusive(lock: Ptr) -> ();
    fn RtlReleaseSRWLockExclusive(lock: Ptr) -> ();
    fn NtFsControlFile(
        file: (crate::handle::Handle), event: (crate::handle::Handle), apc: Ptr, apc_context: Ptr,
        iosb: (crate::ptr::GuestPtr<[u64; 2]>), code: u32, input: (crate::ptr::GuestPtr<u8>), input_len: u32,
        output: (crate::ptr::GuestPtr<u8>), output_len: u32,
    ) -> u32;
}

guest_common::imports! { "minwine_kernelbase", raw_kernelbase;
    fn CreateNamedPipeW(
        name: (crate::ptr::GuestPtr<u16>), open_mode: u32, pipe_mode: u32, max: u32, out_size: u32, in_size: u32,
        timeout: u32, sa: (crate::ptr::GuestPtr<nt_types::abi::SecurityAttributes>),
    ) -> crate::handle::Handle;
    fn ConnectNamedPipe(pipe: (crate::handle::Handle), overlapped: Ptr) -> u32;
    fn CreateFileW(
        name: (crate::ptr::GuestPtr<u16>), access: u32, share: u32,
        sa: (crate::ptr::GuestPtr<nt_types::abi::SecurityAttributes>), disposition: u32, flags: u32,
        template: (crate::handle::Handle),
    ) -> crate::handle::Handle;
    fn WaitNamedPipeW(name: (crate::ptr::GuestPtr<u16>), timeout: u32) -> u32;
    fn ReadFile(
        file: (crate::handle::Handle), buf: (crate::ptr::GuestPtr<u8>), len: u32, read: (crate::ptr::GuestPtr<u32>),
        overlapped: Ptr,
    ) -> u32;
    fn WriteFile(
        file: (crate::handle::Handle), buf: (crate::ptr::GuestPtr<u8>), len: u32,
        written: (crate::ptr::GuestPtr<u32>), overlapped: Ptr,
    ) -> u32;
    fn CloseHandle(h: (crate::handle::Handle)) -> u32;
    fn CreateThread(
        sa: (crate::ptr::GuestPtr<nt_types::abi::SecurityAttributes>), stack: Ptr, start: Ptr, param: Ptr, flags: u32,
        tid: (crate::ptr::GuestPtr<u32>),
    ) -> crate::handle::Handle;
    fn CreateEventW(
        sa: (crate::ptr::GuestPtr<nt_types::abi::SecurityAttributes>), manual: u32, initial: u32,
        name: (crate::ptr::GuestPtr<u16>),
    ) -> crate::handle::Handle;
    fn SetEvent(h: (crate::handle::Handle)) -> u32;
    fn WaitForSingleObject(h: (crate::handle::Handle), ms: u32) -> u32;
    fn GetCurrentThreadId() -> u32;
    fn GetLastError() -> u32;
    fn RaiseException(code: u32, flags: u32, count: u32, args: (crate::ptr::GuestPtr<usize>)) -> ();
}

// rpcrt4's ProcessHeap: its binding, server and connection state, and the
// strings it hands out (RpcStringFree frees them).
guest_common::process_heap!(RtlAllocateHeap, RtlFreeHeap);

// Its RwLock, for the server's state.
guest_common::srw_locks!(
    RtlAcquireSRWLockExclusive,
    RtlReleaseSRWLockExclusive,
    RtlAcquireSRWLockShared,
    RtlReleaseSRWLockShared
);
