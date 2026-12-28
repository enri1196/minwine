//! Functions imported from our ntdll.dll and kernelbase.dll, through the
//! import libraries guest-build generates from their `exports.def` (each
//! DLL that links this crate lists both in its `build.rs`).
//!
//! Each import gets a safe wrapper of the same name: the arguments are
//! integers, a module's handle and guest pointers. On a host `cargo check` there is
//! nothing to link, so the wrappers are compiled to a fail-fast there.

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn RtlAllocateHeap(heap: Ptr, flags: u32, size: Ptr) -> Ptr as wide;
    fn RtlFreeHeap(heap: Ptr, flags: u32, ptr: Ptr) -> u8;
    fn RtlPcToFileHeader(pc: (crate::HModule), base: (crate::ptr::GuestPtr<crate::HModule>)) -> Ptr as wide;
}

guest_common::imports! { "minwine_kernelbase", raw_kernelbase;
    fn MultiByteToWideChar(
        cp: u32,
        flags: u32,
        src: (crate::ptr::GuestPtr<u8>),
        n: i32,
        dst: (crate::ptr::GuestPtr<u16>),
        size: i32,
    ) -> i32;
}

guest_common::process_heap!(RtlAllocateHeap, RtlFreeHeap);
