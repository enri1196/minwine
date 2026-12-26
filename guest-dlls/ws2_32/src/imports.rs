//! Functions imported from our ntdll.dll and kernelbase.dll, through the
//! import libraries guest-build generates from their `exports.def`.
//!
//! Each import gets a safe wrapper of the same name: the arguments are
//! integers and guest pointers (numbers). On a host `cargo check` there is
//! nothing to link, so the wrappers are compiled to a fail-fast there.

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn RtlAllocateHeap(heap: Ptr, flags: u32, size: Ptr) -> u64;
    fn RtlFreeHeap(heap: Ptr, flags: u32, ptr: Ptr) -> u8;
    fn NtCreateEvent(handle: Ptr, access: u32, oa: Ptr, event_type: u32, initial: u8) -> u32;
    fn NtSetEvent(handle: SPtr, previous: Ptr) -> u32;
    fn NtResetEvent(handle: SPtr, previous: Ptr) -> u32;
    fn NtClose(handle: SPtr) -> u32;
    fn NtWaitForMultipleObjects(count: u32, handles: Ptr, wait_type: u32, alertable: u8, timeout: Ptr) -> u32;
    fn NtDuplicateObject(
        source_process: SPtr,
        source: SPtr,
        target_process: SPtr,
        target: Ptr,
        access: u32,
        attributes: u32,
        options: u32,
    ) -> u32;
}

guest_common::imports! { "minwine_kernelbase", raw_kernelbase;
    fn TlsAlloc() -> u32;
    fn TlsGetValue(i: u32) -> u64;
    fn TlsSetValue(i: u32, v: Ptr) -> u32;
    fn GetCurrentProcessId() -> u32;
    // D914: an overlapped call's worker thread, its completion routine's
    // APC, and `WSAGetOverlappedResult`'s wait.
    fn CreateThread(attributes: Ptr, stack: Ptr, start: Ptr, param: Ptr, flags: u32, tid: Ptr) -> u64;
    fn QueueUserAPC(routine: Ptr, thread: SPtr, data: Ptr) -> u32;
    fn WaitForSingleObject(handle: SPtr, ms: u32) -> u32;
    // D1325: the time limit of the connect calls, and the module kept loaded
    // while a lookup's thread runs.
    fn GetTickCount64() -> u64;
    // D1203: user32's functions for the window messages, and the DLL kept
    // loaded while its threads run.
    fn LoadLibraryExW(name: Ptr, file: SPtr, flags: u32) -> u64;
    fn GetProcAddress(module: Ptr, name: Ptr) -> u64;
    fn GetModuleHandleExW(flags: u32, name: Ptr, module: Ptr) -> u32;
}

// ws2_32.dll's ProcessHeap and HeapBlock over the two heap imports above
// (D682 item 2): its scratch buffers, per-thread blocks and the addrinfo
// nodes the program frees with freeaddrinfo.
guest_common::process_heap!(RtlAllocateHeap, RtlFreeHeap);
