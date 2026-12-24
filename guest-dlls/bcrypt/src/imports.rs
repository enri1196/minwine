//! Functions imported from our ntdll.dll, through the import library
//! guest-build generates from its `exports.def`. bcrypt.dll imports nothing
//! else (D569 item 1).
//!
//! Each import gets a safe wrapper of the same name: the arguments are
//! integers and guest pointers (numbers). On a host `cargo check` there is
//! nothing to link, so the wrappers are compiled to a fail-fast there.

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn RtlAllocateHeap(heap: SPtr, flags: u32, size: Ptr) -> u64;
    fn RtlFreeHeap(heap: SPtr, flags: u32, ptr: Ptr) -> u8;
    fn RtlSizeHeap(heap: SPtr, flags: u32, ptr: Ptr) -> u64;
    fn RtlRaiseStatus(status: u32) -> ();
    fn NtOpenFile(handle: Ptr, access: u32, oa: Ptr, iosb: Ptr, share: u32, options: u32) -> u32;
    fn NtClose(handle: SPtr) -> u32;
    fn NtYieldExecution() -> u32;
    fn NtDeviceIoControlFile(file: SPtr, event: SPtr, apc_routine: Ptr, apc_context: Ptr, iosb: Ptr, code: u32, input: Ptr, input_length: u32, output: Ptr, output_length: u32) -> u32;
    fn NtOpenKey(key: Ptr, access: u32, oa: Ptr) -> u32;
    fn NtQueryValueKey(key: SPtr, name: Ptr, class: u32, info: Ptr, length: u32, result: Ptr) -> u32;
    fn NtCreateKey(key: Ptr, access: u32, oa: Ptr, title_index: u32, class: Ptr, options: u32, disposition: Ptr) -> u32;
    fn NtEnumerateKey(key: SPtr, index: u32, class: u32, info: Ptr, length: u32, result: Ptr) -> u32;
    fn NtQueryKey(key: SPtr, class: u32, info: Ptr, length: u32, result: Ptr) -> u32;
    fn NtSetValueKey(key: SPtr, name: Ptr, title_index: u32, ty: u32, data: Ptr, size: u32) -> u32;
    fn NtDeleteValueKey(key: SPtr, name: Ptr) -> u32;
    fn NtDeleteKey(key: SPtr) -> u32;
    fn NtEnumerateValueKey(key: SPtr, index: u32, class: u32, info: Ptr, length: u32, result: Ptr) -> u32;
    fn NtCreateEvent(handle: Ptr, access: u32, oa: Ptr, event_type: u32, initial: u8) -> u32;
    fn NtSetEvent(handle: SPtr, previous: Ptr) -> u32;
    fn NtNotifyChangeKey(key: SPtr, event: SPtr, apc_routine: Ptr, apc_context: Ptr, io_status: Ptr, filter: u32, watch_tree: u8, buffer: Ptr, size: u32, asynchronous: u8) -> u32;
    fn NtWaitForSingleObject(handle: SPtr, alertable: u8, timeout: Ptr) -> u32;
    fn NtWaitForMultipleObjects(count: u32, handles: Ptr, wait_type: u32, alertable: u8, timeout: Ptr) -> u32;
    fn NtCreateThreadEx(handle: Ptr, access: u32, oa: Ptr, process: SPtr, start: Ptr, argument: Ptr, flags: u32, zero_bits: Ptr, stack_size: Ptr, max_stack_size: Ptr, attributes: Ptr) -> u32;
    fn NtCreateMutant(handle: Ptr, access: u32, oa: Ptr, owner: u8) -> u32;
    fn NtReleaseMutant(handle: SPtr, previous: Ptr) -> u32;
    fn LdrLoadDll(path: Ptr, characteristics: Ptr, name: Ptr, handle: Ptr) -> u32;
    fn LdrGetProcedureAddress(module: Ptr, name: Ptr, ordinal: u32, address: Ptr) -> u32;
    fn LdrUnloadDll(handle: Ptr) -> u32;
}

// bcrypt.dll's ProcessHeap, SecretHeap and HeapBlock over the two heap
// imports above (D682 item 2).
guest_common::process_heap!(RtlAllocateHeap, RtlFreeHeap);
