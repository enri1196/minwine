//! Functions imported from our ntdll.dll, through the import library
//! guest-build generates from its `exports.def`. bcrypt.dll imports nothing
//! else (D569 item 1).
//!
//! Each import gets a safe wrapper of the same name: the arguments are
//! integers, handles and guest pointers. On a host `cargo check` there is
//! nothing to link, so the wrappers are compiled to a fail-fast there.

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn RtlAllocateHeap(heap: SPtr, flags: u32, size: Ptr) -> Ptr as wide;
    fn RtlFreeHeap(heap: SPtr, flags: u32, ptr: Ptr) -> u8;
    fn RtlSizeHeap(heap: SPtr, flags: u32, ptr: Ptr) -> Ptr as wide;
    fn RtlRaiseStatus(status: u32) -> ();
    fn NtOpenFile(
        handle: (crate::ptr::GuestPtr<crate::handle::Handle>), access: u32, oa: (crate::ptr::GuestPtr<nt_types::abi::ObjectAttributes>),
        iosb: (crate::ptr::GuestPtr<nt_types::abi::IoStatusBlock>), share: u32, options: u32,
    ) -> u32;
    fn NtClose(handle: (crate::handle::Handle)) -> u32;
    fn NtYieldExecution() -> u32;
    fn NtDeviceIoControlFile(
        file: (crate::handle::Handle), event: (crate::handle::Handle), apc_routine: Ptr, apc_context: Ptr,
        iosb: (crate::ptr::GuestPtr<nt_types::abi::IoStatusBlock>), code: u32, input: (crate::ptr::GuestPtr<u8>), input_length: u32,
        output: (crate::ptr::GuestPtr<u8>), output_length: u32,
    ) -> u32;
    fn NtOpenKey(
        key: (crate::ptr::GuestPtr<crate::handle::Handle>), access: u32, oa: (crate::ptr::GuestPtr<nt_types::abi::ObjectAttributes>),
    ) -> u32;
    fn NtQueryValueKey(
        key: (crate::handle::Handle), name: (crate::ptr::GuestPtr<nt_types::abi::UnicodeString>), class: u32,
        info: (crate::ptr::GuestPtr<u8>), length: u32, result: (crate::ptr::GuestPtr<u32>),
    ) -> u32;
    fn NtCreateKey(
        key: (crate::ptr::GuestPtr<crate::handle::Handle>), access: u32, oa: (crate::ptr::GuestPtr<nt_types::abi::ObjectAttributes>),
        title_index: u32, class: (crate::ptr::GuestPtr<nt_types::abi::UnicodeString>), options: u32,
        disposition: (crate::ptr::GuestPtr<u32>),
    ) -> u32;
    fn NtEnumerateKey(
        key: (crate::handle::Handle), index: u32, class: u32, info: (crate::ptr::GuestPtr<u8>), length: u32,
        result: (crate::ptr::GuestPtr<u32>),
    ) -> u32;
    fn NtQueryKey(
        key: (crate::handle::Handle), class: u32, info: (crate::ptr::GuestPtr<u8>), length: u32,
        result: (crate::ptr::GuestPtr<u32>),
    ) -> u32;
    fn NtSetValueKey(
        key: (crate::handle::Handle), name: (crate::ptr::GuestPtr<nt_types::abi::UnicodeString>), title_index: u32, ty: u32,
        data: (crate::ptr::GuestPtr<u8>), size: u32,
    ) -> u32;
    fn NtDeleteValueKey(key: (crate::handle::Handle), name: (crate::ptr::GuestPtr<nt_types::abi::UnicodeString>)) -> u32;
    fn NtDeleteKey(key: (crate::handle::Handle)) -> u32;
    fn NtEnumerateValueKey(
        key: (crate::handle::Handle), index: u32, class: u32, info: (crate::ptr::GuestPtr<u8>), length: u32,
        result: (crate::ptr::GuestPtr<u32>),
    ) -> u32;
    fn NtCreateEvent(
        handle: (crate::ptr::GuestPtr<crate::handle::Handle>), access: u32, oa: (crate::ptr::GuestPtr<nt_types::abi::ObjectAttributes>),
        event_type: u32, initial: u8,
    ) -> u32;
    fn NtSetEvent(handle: (crate::handle::Handle), previous: (crate::ptr::GuestPtr<u32>)) -> u32;
    fn NtNotifyChangeKey(
        key: (crate::handle::Handle), event: (crate::handle::Handle), apc_routine: Ptr, apc_context: Ptr,
        io_status: (crate::ptr::GuestPtr<nt_types::abi::IoStatusBlock>), filter: u32, watch_tree: u8,
        buffer: (crate::ptr::GuestPtr<u8>), size: u32, asynchronous: u8,
    ) -> u32;
    fn NtWaitForSingleObject(handle: (crate::handle::Handle), alertable: u8, timeout: (crate::ptr::GuestPtr<i64>)) -> u32;
    fn NtWaitForMultipleObjects(
        count: u32, handles: (crate::ptr::GuestPtr<crate::handle::Handle>), wait_type: u32, alertable: u8,
        timeout: (crate::ptr::GuestPtr<i64>),
    ) -> u32;
    fn NtCreateThreadEx(
        handle: (crate::ptr::GuestPtr<crate::handle::Handle>), access: u32, oa: (crate::ptr::GuestPtr<nt_types::abi::ObjectAttributes>),
        process: (crate::handle::Handle), start: Ptr, argument: Ptr, flags: u32, zero_bits: Ptr, stack_size: Ptr,
        max_stack_size: Ptr, attributes: Ptr,
    ) -> u32;
    fn NtCreateMutant(
        handle: (crate::ptr::GuestPtr<crate::handle::Handle>), access: u32, oa: (crate::ptr::GuestPtr<nt_types::abi::ObjectAttributes>), owner: u8,
    ) -> u32;
    fn NtCreateSemaphore(
        handle: (crate::ptr::GuestPtr<crate::handle::Handle>), access: u32, oa: (crate::ptr::GuestPtr<nt_types::abi::ObjectAttributes>),
        initial: i32, maximum: i32,
    ) -> u32;
    fn NtReleaseSemaphore(handle: (crate::handle::Handle), count: i32, previous: (crate::ptr::GuestPtr<u32>)) -> u32;
    fn NtQuerySemaphore(
        handle: (crate::handle::Handle), class: u32, info: (crate::ptr::GuestPtr<[u32; 2]>), length: u32,
        result: (crate::ptr::GuestPtr<u32>),
    ) -> u32;
    fn NtReleaseMutant(handle: (crate::handle::Handle), previous: (crate::ptr::GuestPtr<u32>)) -> u32;
    fn LdrLoadDll(
        path: (crate::ptr::GuestPtr<u16>), characteristics: (crate::ptr::GuestPtr<u32>), name: (crate::ptr::GuestPtr<nt_types::abi::UnicodeString>),
        module: (crate::ptr::GuestPtr<crate::handle::HModule>),
    ) -> u32;
    fn LdrGetProcedureAddress(
        module: (crate::handle::HModule), name: (crate::ptr::GuestPtr<nt_types::abi::AnsiString>), ordinal: u32,
        address: (crate::ptr::GuestPtr<nt_types::Ptr>),
    ) -> u32;
    fn LdrUnloadDll(module: (crate::handle::HModule)) -> u32;
}

// bcrypt.dll's ProcessHeap, SecretHeap and HeapBlock over the two heap
// imports above (D682 item 2).
guest_common::process_heap!(RtlAllocateHeap, RtlFreeHeap);
