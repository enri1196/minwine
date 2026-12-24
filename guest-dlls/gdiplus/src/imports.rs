//! Functions imported from our ntdll.dll, kernelbase.dll and gdi32.dll,
//! through the import libraries guest-build generates from their
//! `exports.def`.
//!
//! Each import gets a safe wrapper of the same name: the arguments are
//! integers and guest pointers (numbers). On a host `cargo check` there is
//! nothing to link, so the wrappers are compiled to a fail-fast there.

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn RtlAllocateHeap(heap: Ptr, flags: u32, size: Ptr) -> u64;
    fn RtlFreeHeap(heap: Ptr, flags: u32, ptr: Ptr) -> u8;
    fn RtlMultiByteToUnicodeN(dst: Ptr, dst_bytes: u32, written: Ptr, src: Ptr, src_bytes: u32) -> u32;
}

guest_common::imports! { "minwine_kernelbase", raw_kernelbase;
    fn CreateFileW(name: Ptr, access: u32, share: u32, sa: Ptr, disposition: u32, flags: u32, template: Ptr) -> u64;
    fn WriteFile(file: SPtr, buffer: Ptr, len: u32, written: Ptr, overlapped: Ptr) -> u32;
    fn CloseHandle(handle: SPtr) -> u32;
}

guest_common::imports! { "minwine_gdi32", raw_gdi32;
    fn CreateCompatibleDC(hdc: SPtr) -> u64;
    fn DeleteDC(hdc: SPtr) -> u32;
    fn GetDeviceCaps(hdc: SPtr, index: i32) -> i32;
    fn GetObjectW(object: Ptr, size: i32, out: Ptr) -> i32;
    fn GetDIBits(hdc: SPtr, bitmap: Ptr, start: u32, lines: u32, bits: Ptr, info: Ptr, usage: u32) -> i32;
}

guest_common::process_heap!(RtlAllocateHeap, RtlFreeHeap);
