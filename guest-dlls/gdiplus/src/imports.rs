//! Functions imported from our ntdll.dll, kernelbase.dll and gdi32.dll,
//! through the import libraries guest-build generates from their
//! `exports.def`.
//!
//! Each import gets a safe wrapper of the same name: the arguments are
//! integers and guest pointers (numbers). On a host `cargo check` there is
//! nothing to link, so the wrappers are compiled to a fail-fast there.

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn RtlAllocateHeap(heap: u64, flags: u32, size: u64) -> u64;
    fn RtlFreeHeap(heap: u64, flags: u32, ptr: u64) -> u8;
    fn RtlMultiByteToUnicodeN(dst: u64, dst_bytes: u32, written: u64, src: u64, src_bytes: u32) -> u32;
}

guest_common::imports! { "minwine_kernelbase", raw_kernelbase;
    fn CreateFileW(name: u64, access: u32, share: u32, sa: u64, disposition: u32, flags: u32, template: u64) -> u64;
    fn WriteFile(file: u64, buffer: u64, len: u32, written: u64, overlapped: u64) -> u32;
    fn CloseHandle(handle: u64) -> u32;
}

guest_common::imports! { "minwine_gdi32", raw_gdi32;
    fn CreateCompatibleDC(hdc: u64) -> u64;
    fn DeleteDC(hdc: u64) -> u32;
    fn GetDeviceCaps(hdc: u64, index: i32) -> i32;
    fn GetObjectW(object: u64, size: i32, out: u64) -> i32;
    fn GetDIBits(hdc: u64, bitmap: u64, start: u32, lines: u32, bits: u64, info: u64, usage: u32) -> i32;
}

guest_common::process_heap!(RtlAllocateHeap, RtlFreeHeap);
