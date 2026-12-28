//! Functions imported from our ntdll.dll, through the import library
//! guest-build generates from its `exports.def` (user32's pattern). On a
//! host `cargo check` there is nothing to link, so the wrappers are
//! compiled to a fail-fast there.

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn NtAllocateVirtualMemory(process: SPtr, base: Ptr, zero_bits: Ptr, size: Ptr, kind: u32, protect: u32) -> u32;
    fn NtFreeVirtualMemory(process: SPtr, base: Ptr, size: Ptr, kind: u32) -> u32;
    fn RtlAllocateHeap(heap: Ptr, flags: u32, size: Ptr) -> Ptr as wide;
    fn RtlFreeHeap(heap: Ptr, flags: u32, p: Ptr) -> u32;
    fn RtlMultiByteToUnicodeN(dst: Ptr, dst_bytes: u32, written: Ptr, src: Ptr, src_bytes: u32) -> u32;
    fn RtlUnicodeToMultiByteN(dst: Ptr, dst_bytes: u32, written: Ptr, src: Ptr, src_bytes: u32) -> u32;
    fn RtlDosPathNameToNtPathName_U(name: Ptr, nt: Ptr, file_part: Ptr, relative: Ptr) -> u8;
    fn RtlFreeUnicodeString(s: Ptr) -> ();
    fn NtCreateFile(handle: Ptr, access: u32, oa: Ptr, iosb: Ptr, alloc: Ptr, attrs: u32, share: u32, disposition: u32, options: u32, ea: Ptr, ea_len: u32) -> u32;
    fn NtWriteFile(file: SPtr, event: SPtr, apc: Ptr, ctx: Ptr, iosb: Ptr, buffer: Ptr, length: u32, offset: Ptr, key: Ptr) -> u32;
    fn NtOpenFile(handle: Ptr, access: u32, attributes: Ptr, iosb: Ptr, share: u32, options: u32) -> u32;
    fn NtQueryInformationFile(file: SPtr, iosb: Ptr, info: Ptr, length: u32, class: u32) -> u32;
    fn NtReadFile(file: SPtr, event: SPtr, apc: Ptr, context: Ptr, iosb: Ptr, buffer: Ptr, length: u32, offset: Ptr, key: Ptr) -> u32;
    fn NtClose(handle: SPtr) -> u32;
    fn NtMapViewOfSection(section: SPtr, process: SPtr, base: Ptr, zero_bits: Ptr, commit: Ptr, offset: Ptr, size: Ptr, inherit: u32, allocation: u32, protect: u32) -> u32;
    fn NtUnmapViewOfSection(process: SPtr, base: Ptr) -> u32;
    fn NtQuerySystemInformation(class: u32, info: Ptr, length: u32, returned: Ptr) -> u32;
    fn LdrLoadDll(path: Ptr, flags: Ptr, name: Ptr, handle: Ptr) -> u32;
    fn LdrGetProcedureAddress(module: Ptr, name: Ptr, ordinal: u32, address: Ptr) -> u32;
    fn RtlNtStatusToDosError(status: u32) -> u32;
}

// gdi32.dll's ProcessHeap, SecretHeap and HeapBlock over ntdll's heap, and
// its VirtualRegion (D682 items 1 and 2).
guest_common::process_heap!(RtlAllocateHeap, RtlFreeHeap);
guest_common::virtual_memory!(NtAllocateVirtualMemory, NtFreeVirtualMemory);
