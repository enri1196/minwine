//! Functions imported from bcryptprimitives.dll, ntdll.dll and
//! kernelbase.dll, through the import libraries guest-build generates from
//! their `exports.def`.

guest_common::imports! { "minwine_bcryptprimitives", raw_bcryptprimitives;
    fn ProcessPrng(data: Ptr, len: Ptr) -> u32;
}

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn RtlAllocateHeap(heap: Ptr, flags: u32, size: Ptr) -> u64;
    fn RtlFreeHeap(heap: Ptr, flags: u32, ptr: Ptr) -> u8;
    fn RtlUnwindEx(frame: Ptr, target: Ptr, record: Ptr, retval: Ptr, context: Ptr, history: Ptr) -> u64;
    fn NtFsControlFile(file: SPtr, event: SPtr, apc: Ptr, apc_context: Ptr, iosb: Ptr, code: u32, input: Ptr, input_len: u32, output: Ptr, output_len: u32) -> u32;
}

guest_common::imports! { "minwine_kernelbase", raw_kernelbase;
    fn CreateNamedPipeW(name: Ptr, open_mode: u32, pipe_mode: u32, max: u32, out_size: u32, in_size: u32, timeout: u32, sa: Ptr) -> u64;
    fn ConnectNamedPipe(pipe: Ptr, overlapped: Ptr) -> u32;
    fn CreateFileW(name: Ptr, access: u32, share: u32, sa: Ptr, disposition: u32, flags: u32, template: Ptr) -> u64;
    fn WaitNamedPipeW(name: Ptr, timeout: u32) -> u32;
    fn ReadFile(file: SPtr, buf: Ptr, len: u32, read: Ptr, overlapped: Ptr) -> u32;
    fn WriteFile(file: SPtr, buf: Ptr, len: u32, written: Ptr, overlapped: Ptr) -> u32;
    fn CloseHandle(h: SPtr) -> u32;
    fn CreateThread(sa: Ptr, stack: Ptr, start: Ptr, param: Ptr, flags: u32, tid: Ptr) -> u64;
    fn CreateEventW(sa: Ptr, manual: u32, initial: u32, name: Ptr) -> u64;
    fn SetEvent(h: SPtr) -> u32;
    fn ResetEvent(h: SPtr) -> u32;
    fn WaitForSingleObject(h: SPtr, ms: u32) -> u32;
    fn GetCurrentThreadId() -> u32;
    fn GetLastError() -> u32;
    fn Sleep(ms: u32) -> ();
    fn RaiseException(code: u32, flags: u32, count: u32, args: Ptr) -> ();
}

// rpcrt4's ProcessHeap: its binding, server and connection state, and the
// strings it hands out (RpcStringFree frees them).
guest_common::process_heap!(RtlAllocateHeap, RtlFreeHeap);
