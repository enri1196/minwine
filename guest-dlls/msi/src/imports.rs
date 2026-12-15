//! Functions imported from our ntdll.dll and kernelbase.dll, through the
//! import libraries guest-build generates from their `exports.def`.
//!
//! Each import gets a safe wrapper of the same name: the arguments are
//! integers and guest pointers (numbers). On a host `cargo check` there is
//! nothing to link, so the wrappers are compiled to a fail-fast there.

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn RtlAllocateHeap(heap: u64, flags: u32, size: u64) -> u64;
    fn RtlFreeHeap(heap: u64, flags: u32, ptr: u64) -> u8;
}

guest_common::imports! { "minwine_kernelbase", raw_kernelbase;
    fn CreateFileW(name: u64, access: u32, share: u32, sa: u64, disposition: u32, flags: u32, template: u64) -> u64;
    fn CloseHandle(handle: u64) -> u32;
    fn MultiByteToWideChar(cp: u32, flags: u32, src: u64, src_len: i32, dst: u64, dst_len: i32) -> i32;
    fn WideCharToMultiByte(
        cp: u32,
        flags: u32,
        src: u64,
        src_len: i32,
        dst: u64,
        dst_len: i32,
        default: u64,
        used_default: u64,
    ) -> i32;
}

// msi.dll's ProcessHeap over the two heap imports above (D682 item 2): its
// handle objects, records' strings and the host's answers.
guest_common::process_heap!(RtlAllocateHeap, RtlFreeHeap);
