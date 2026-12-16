//! Functions imported from our ntdll.dll, through the import library
//! guest-build generates from its `exports.def` (user32's pattern). On a
//! host `cargo check` there is nothing to link, so the wrappers are
//! compiled to a fail-fast there.

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn NtAllocateVirtualMemory(process: u64, base: u64, zero_bits: u64, size: u64, kind: u32, protect: u32) -> u32;
    fn NtFreeVirtualMemory(process: u64, base: u64, size: u64, kind: u32) -> u32;
    fn RtlAllocateHeap(heap: u64, flags: u32, size: u64) -> u64;
    fn RtlFreeHeap(heap: u64, flags: u32, p: u64) -> u32;
    fn RtlMultiByteToUnicodeN(dst: u64, dst_bytes: u32, written: u64, src: u64, src_bytes: u32) -> u32;
    fn RtlUnicodeToMultiByteN(dst: u64, dst_bytes: u32, written: u64, src: u64, src_bytes: u32) -> u32;
    fn RtlDosPathNameToNtPathName_U(name: u64, nt: u64, file_part: u64, relative: u64) -> u8;
    fn RtlFreeUnicodeString(s: u64) -> ();
    fn NtOpenFile(handle: u64, access: u32, attributes: u64, iosb: u64, share: u32, options: u32) -> u32;
    fn NtQueryInformationFile(file: u64, iosb: u64, info: u64, length: u32, class: u32) -> u32;
    fn NtReadFile(file: u64, event: u64, apc: u64, context: u64, iosb: u64, buffer: u64, length: u32, offset: u64, key: u64) -> u32;
    fn NtClose(handle: u64) -> u32;
    fn NtMapViewOfSection(section: u64, process: u64, base: u64, zero_bits: u64, commit: u64, offset: u64, size: u64, inherit: u32, allocation: u32, protect: u32) -> u32;
    fn NtUnmapViewOfSection(process: u64, base: u64) -> u32;
    fn NtQuerySystemInformation(class: u32, info: u64, length: u32, returned: u64) -> u32;
    fn LdrLoadDll(path: u64, flags: u64, name: u64, handle: u64) -> u32;
    fn LdrGetProcedureAddress(module: u64, name: u64, ordinal: u32, address: u64) -> u32;
    fn RtlNtStatusToDosError(status: u32) -> u32;
}

// gdi32.dll's ProcessHeap, SecretHeap and HeapBlock over ntdll's heap, and
// its VirtualRegion (D682 items 1 and 2).
guest_common::process_heap!(RtlAllocateHeap, RtlFreeHeap);
guest_common::virtual_memory!(NtAllocateVirtualMemory, NtFreeVirtualMemory);
