//! Functions imported from bcryptprimitives.dll, ntdll.dll and
//! kernelbase.dll, through the import libraries guest-build generates from
//! their `exports.def`.

guest_common::imports! { "minwine_bcryptprimitives", raw_bcryptprimitives;
    fn ProcessPrng(data: u64, len: u64) -> u32;
}

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn RtlAllocateHeap(heap: u64, flags: u32, size: u64) -> u64;
    fn RtlFreeHeap(heap: u64, flags: u32, ptr: u64) -> u8;
    fn RtlUnwindEx(frame: u64, target: u64, record: u64, retval: u64, context: u64, history: u64) -> u64;
    fn NtFsControlFile(file: u64, event: u64, apc: u64, apc_context: u64, iosb: u64, code: u32, input: u64, input_len: u32, output: u64, output_len: u32) -> u32;
}

guest_common::imports! { "minwine_kernelbase", raw_kernelbase;
    fn CreateNamedPipeW(name: u64, open_mode: u32, pipe_mode: u32, max: u32, out_size: u32, in_size: u32, timeout: u32, sa: u64) -> u64;
    fn ConnectNamedPipe(pipe: u64, overlapped: u64) -> u32;
    fn CreateFileW(name: u64, access: u32, share: u32, sa: u64, disposition: u32, flags: u32, template: u64) -> u64;
    fn WaitNamedPipeW(name: u64, timeout: u32) -> u32;
    fn ReadFile(file: u64, buf: u64, len: u32, read: u64, overlapped: u64) -> u32;
    fn WriteFile(file: u64, buf: u64, len: u32, written: u64, overlapped: u64) -> u32;
    fn CloseHandle(h: u64) -> u32;
    fn CreateThread(sa: u64, stack: u64, start: u64, param: u64, flags: u32, tid: u64) -> u64;
    fn CreateEventW(sa: u64, manual: u32, initial: u32, name: u64) -> u64;
    fn SetEvent(h: u64) -> u32;
    fn ResetEvent(h: u64) -> u32;
    fn WaitForSingleObject(h: u64, ms: u32) -> u32;
    fn GetCurrentThreadId() -> u32;
    fn GetLastError() -> u32;
    fn Sleep(ms: u32) -> ();
    fn RaiseException(code: u32, flags: u32, count: u32, args: u64) -> ();
}

// rpcrt4's ProcessHeap: its binding, server and connection state, and the
// strings it hands out (RpcStringFree frees them).
guest_common::process_heap!(RtlAllocateHeap, RtlFreeHeap);
