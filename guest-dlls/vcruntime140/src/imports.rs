//! Functions imported from our ntdll.dll, ucrtbase.dll (D103, D166) and
//! kernelbase.dll (D1640),
//! through the import libraries guest-build generates from their
//! `exports.def`. Each import gets a safe wrapper of the same name, whose
//! arguments say what they point at (D1460). On a host `cargo check`
//! there is nothing to link, so the wrappers fail fast there.

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn RtlRaiseException(record: (guest_common::ptr::GuestPtr<nt_types::abi::ExceptionRecord>)) -> ();
    fn RtlFlsAlloc(callback: (guest_common::ptr::FnPtr<crate::state::FreeBlock>), index: (guest_common::ptr::GuestPtr<u32>)) -> u32;
    fn RtlFlsFree(index: u32) -> u32;
    fn RtlFlsGetValue(index: u32, value: (guest_common::ptr::GuestPtr<guest_common::ptr::GuestPtr<crt::abi::ThreadExceptionBlock>>)) -> u32;
    fn RtlFlsSetValue(index: u32, value: (guest_common::ptr::GuestPtr<crt::abi::ThreadExceptionBlock>)) -> u32;
    fn RtlAllocateHeap(heap: Ptr, flags: u32, size: Ptr) -> Ptr as wide;
    fn RtlFreeHeap(heap: Ptr, flags: u32, ptr: Ptr) -> u8;
    fn RtlInterlockedFlushSList(head: (guest_common::ptr::GuestPtr<crate::rtti::NameList>)) -> guest_common::ptr::GuestPtr<crate::rtti::NameNode>;
    fn RtlInterlockedPushEntrySList(head: (guest_common::ptr::GuestPtr<crate::rtti::NameList>), entry: (guest_common::ptr::GuestPtr<crate::rtti::NameNode>)) -> guest_common::ptr::GuestPtr<crate::rtti::NameNode>;
}

#[cfg(not(target_arch = "x86"))]
guest_common::imports! { "minwine_ntdll", raw_ntdll64;
    fn RtlUnwindEx(
        frame: (guest_common::ptr::GuestPtr<vcruntime_eh::StackFrame>),
        target_ip: (guest_common::ptr::GuestPtr<vcruntime_eh::Code>),
        record: (guest_common::ptr::GuestPtr<nt_types::abi::ExceptionRecord>),
        return_value: u64,
        context: (guest_common::ptr::GuestPtr<vcruntime_eh::Context>),
        history: (guest_common::ptr::GuestPtr<vcruntime_eh::UnwindHistoryTable>),
    ) -> ();
    fn __C_specific_handler(
        record: (guest_common::ptr::GuestPtr<nt_types::abi::ExceptionRecord>),
        frame: (guest_common::ptr::GuestPtr<vcruntime_eh::StackFrame>),
        context: (guest_common::ptr::GuestPtr<vcruntime_eh::Context>),
        dispatcher: (guest_common::ptr::GuestPtr<nt_types::abi::DispatcherContext>),
    ) -> u32;
    fn RtlPcToFileHeader(
        address: (guest_common::ptr::GuestPtr<core::ffi::c_void>), base: (guest_common::ptr::GuestPtr<guest_common::handle::HModule>),
    ) -> guest_common::handle::HModule;
}

#[cfg(target_arch = "x86")]
guest_common::imports! { "minwine_ntdll", raw_ntdll32;
    fn RtlUnwind(
        frame: (guest_common::ptr::GuestPtr<vcruntime_eh::eh32::Registration>),
        target_ip: (guest_common::ptr::GuestPtr<vcruntime_eh::Code>),
        record: (guest_common::ptr::GuestPtr<nt_types::abi::ExceptionRecord>),
        return_value: u32,
    ) -> ();
}

guest_common::imports! { cdecl "minwine_ucrtbase", raw_ucrtbase;
    fn terminate() -> ();
    fn abort() -> ();
    fn malloc(size: usize) -> guest_common::ptr::GuestPtr<core::ffi::c_void>;
    fn free(block: (guest_common::ptr::GuestPtr<core::ffi::c_void>)) -> ();
}

guest_common::imports! { "minwine_kernelbase", raw_kernelbase;
    fn GetModuleFileNameW(
        module: (guest_common::handle::HModule), name: (guest_common::ptr::GuestPtr<u16>), size: u32,
    ) -> u32;
    fn LoadLibraryExW(
        name: (guest_common::ptr::GuestPtr<u16>), file: (guest_common::handle::Handle), flags: u32,
    ) -> guest_common::handle::HModule;
    fn InitializeCriticalSectionEx(
        section: (guest_common::ptr::GuestPtr<core::ffi::c_void>), spins: u32, flags: u32,
    ) -> u32;
}

// vcruntime140.dll's ProcessHeap, SecretHeap and HeapBlock over ntdll's
// heap (D682 item 2).
guest_common::process_heap!(RtlAllocateHeap, RtlFreeHeap);
