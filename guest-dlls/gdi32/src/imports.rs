//! Functions imported from our ntdll.dll, through the import library
//! guest-build generates from its `exports.def` (user32's pattern). On a
//! host `cargo check` there is nothing to link, so the wrappers are
//! compiled to a fail-fast there.

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn NtAllocateVirtualMemory(process: SPtr, base: Ptr, zero_bits: Ptr, size: Ptr, kind: u32, protect: u32) -> u32;
    fn NtFreeVirtualMemory(process: SPtr, base: Ptr, size: Ptr, kind: u32) -> u32;
    fn RtlAllocateHeap(heap: Ptr, flags: u32, size: Ptr) -> Ptr as wide;
    fn RtlFreeHeap(heap: Ptr, flags: u32, p: Ptr) -> u32;
}

guest_common::imports! { "minwine_ntdll", raw_typed;
    fn RtlMultiByteToUnicodeN(dst: (crate::ptr::GuestPtr<u16>), dst_bytes: u32, written: (crate::ptr::GuestPtr<u32>), src: (crate::ptr::GuestPtr<u8>), src_bytes: u32) -> u32;
    fn RtlUnicodeToMultiByteN(dst: (crate::ptr::GuestPtr<u8>), dst_bytes: u32, written: (crate::ptr::GuestPtr<u32>), src: (crate::ptr::GuestPtr<u16>), src_bytes: u32) -> u32;
    fn RtlDosPathNameToNtPathName_U(name: (crate::ptr::GuestPtr<u16>), nt: (crate::ptr::GuestPtr<nt_types::abi::UnicodeString>), file_part: (crate::ptr::GuestPtr<u8>), relative: (crate::ptr::GuestPtr<u8>)) -> u8;
    fn RtlFreeUnicodeString(s: (crate::ptr::GuestPtr<nt_types::abi::UnicodeString>)) -> ();
    fn NtCreateFile(handle: (crate::ptr::GuestPtr<guest_common::handle::Handle>), access: u32, oa: (crate::ptr::GuestPtr<nt_types::abi::ObjectAttributes>), iosb: (crate::ptr::GuestPtr<nt_types::abi::IoStatusBlock>), alloc: Ptr, attrs: u32, share: u32, disposition: u32, options: u32, ea: Ptr, ea_len: u32) -> u32;
    fn NtOpenFile(handle: (crate::ptr::GuestPtr<guest_common::handle::Handle>), access: u32, oa: (crate::ptr::GuestPtr<nt_types::abi::ObjectAttributes>), iosb: (crate::ptr::GuestPtr<nt_types::abi::IoStatusBlock>), share: u32, options: u32) -> u32;
    fn NtWriteFile(file: (guest_common::handle::Handle), event: SPtr, apc: Ptr, ctx: Ptr, iosb: (crate::ptr::GuestPtr<nt_types::abi::IoStatusBlock>), buffer: (crate::ptr::GuestPtr<u8>), length: u32, offset: Ptr, key: Ptr) -> u32;
    fn NtQueryInformationFile(file: (guest_common::handle::Handle), iosb: (crate::ptr::GuestPtr<nt_types::abi::IoStatusBlock>), info: (crate::ptr::GuestPtr<[u64; 3]>), length: u32, class: u32) -> u32;
    fn NtReadFile(file: (guest_common::handle::Handle), event: SPtr, apc: Ptr, context: Ptr, iosb: (crate::ptr::GuestPtr<nt_types::abi::IoStatusBlock>), buffer: (crate::ptr::GuestPtr<u8>), length: u32, offset: Ptr, key: Ptr) -> u32;
    fn NtClose(handle: (guest_common::handle::Handle)) -> u32;
    fn NtCreateEvent(handle: (crate::ptr::GuestPtr<guest_common::handle::Handle>), access: u32, oa: (crate::ptr::GuestPtr<nt_types::abi::ObjectAttributes>), kind: u32, signaled: u32) -> u32;
    fn NtWaitForSingleObject(handle: (guest_common::handle::Handle), alertable: u32, timeout: (crate::ptr::GuestPtr<i64>)) -> u32;
    fn NtQuerySystemTime(time: (crate::ptr::GuestPtr<i64>)) -> u32;
    fn NtMapViewOfSection(section: (guest_common::handle::Handle), process: (guest_common::handle::Handle), base: (crate::ptr::GuestPtr<crate::ptr::GuestPtr<u8>>), zero_bits: Ptr, commit: Ptr, offset: (crate::ptr::GuestPtr<i64>), size: (crate::ptr::GuestPtr<usize>), inherit: u32, allocation: u32, protect: u32) -> u32;
    fn NtUnmapViewOfSection(process: (guest_common::handle::Handle), base: (crate::ptr::GuestPtr<u8>)) -> u32;
    fn NtReadVirtualMemory(process: (guest_common::handle::Handle), from: (crate::ptr::GuestPtr<u8>), to: (crate::ptr::GuestPtr<u8>), length: Ptr, read: (crate::ptr::GuestPtr<usize>)) -> u32;
    fn NtWriteVirtualMemory(process: (guest_common::handle::Handle), to: (crate::ptr::GuestPtr<u8>), from: (crate::ptr::GuestPtr<u8>), length: Ptr, written: (crate::ptr::GuestPtr<usize>)) -> u32;
    fn NtQuerySystemInformation(class: u32, info: (crate::ptr::GuestPtr<nt_types::abi::SystemBasicInformation>), length: u32, returned: (crate::ptr::GuestPtr<u32>)) -> u32;
    fn LdrLoadDll(path: (crate::ptr::GuestPtr<u16>), flags: (crate::ptr::GuestPtr<u32>), name: (crate::ptr::GuestPtr<nt_types::abi::UnicodeString>), module: (crate::ptr::GuestPtr<crate::ptr::GuestPtr<u8>>)) -> u32;
    fn LdrGetProcedureAddress(module: (crate::ptr::GuestPtr<u8>), name: (crate::ptr::GuestPtr<nt_types::abi::AnsiString>), ordinal: u32, address: (crate::ptr::GuestPtr<crate::ptr::GuestPtr<u8>>)) -> u32;
    fn RtlNtStatusToDosError(status: u32) -> (guest_common::win32::Win32);
}

// gdi32.dll's ProcessHeap, SecretHeap and HeapBlock over ntdll's heap, and
// its VirtualRegion (D682 items 1 and 2).
guest_common::process_heap!(RtlAllocateHeap, RtlFreeHeap);
guest_common::virtual_memory!(NtAllocateVirtualMemory, NtFreeVirtualMemory);
