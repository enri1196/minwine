//! Functions imported from our ntdll.dll and kernelbase.dll, through the
//! import libraries guest-build generates from their `exports.def`.

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn RtlAllocateHeap(heap: u64, flags: u32, size: u64) -> u64;
    fn RtlFreeHeap(heap: u64, flags: u32, ptr: u64) -> u8;
}

guest_common::imports! { "minwine_kernelbase", raw_kernelbase;
    fn GetComputerNameA(buffer: u64, size: u64) -> u32;
    fn GetComputerNameExA(format: u32, buffer: u64, size: u64) -> u32;
}

guest_common::process_heap!(RtlAllocateHeap, RtlFreeHeap);
