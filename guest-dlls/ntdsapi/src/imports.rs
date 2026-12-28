//! Functions imported from our ntdll.dll and kernelbase.dll, through the
//! import libraries guest-build generates from their `exports.def`.

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn RtlAllocateHeap(heap: Ptr, flags: u32, size: Ptr) -> Ptr as wide;
    fn RtlReAllocateHeap(heap: Ptr, flags: u32, ptr: Ptr, size: Ptr) -> Ptr as wide;
    fn RtlFreeHeap(heap: Ptr, flags: u32, ptr: Ptr) -> u8;
}

guest_common::imports! { "minwine_kernelbase", raw_kernelbase;
    fn GetComputerNameA(buffer: (guest_common::ptr::GuestPtr<u8>), size: (guest_common::ptr::GuestPtr<u32>)) -> u32;
    fn GetComputerNameExA(
        format: u32,
        buffer: (guest_common::ptr::GuestPtr<u8>),
        size: (guest_common::ptr::GuestPtr<u32>),
    ) -> u32;
}

guest_common::process_heap!(RtlAllocateHeap, RtlReAllocateHeap, RtlFreeHeap);
