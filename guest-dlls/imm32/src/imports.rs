//! Functions imported from our ntdll.dll, kernelbase.dll and user32.dll,
//! through the import libraries guest-build generates from their
//! `exports.def`.
//!
//! Each import gets a safe wrapper of the same name: the arguments are
//! integers and guest pointers (numbers). On a host `cargo check` there is
//! nothing to link, so the wrappers are compiled to a fail-fast there.

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn RtlAllocateHeap(heap: u64, flags: u32, size: u64) -> u64;
    fn RtlFreeHeap(heap: u64, flags: u32, ptr: u64) -> u8;
}

guest_common::imports! { "minwine_kernelbase", raw_kernelbase;
    fn MultiByteToWideChar(cp: u32, flags: u32, src: u64, n: i32, dst: u64, cap: i32) -> i32;
    fn WideCharToMultiByte(cp: u32, flags: u32, src: u64, n: i32, dst: u64, cap: i32, def: u64, used: u64) -> i32;
}

guest_common::imports! { "minwine_user32", raw_user32;
    fn SendMessageW(hwnd: u64, message: u32, wparam: u64, lparam: u64) -> u64;
    fn GetFocus() -> u64;
    fn IsChild(parent: u64, hwnd: u64) -> u32;
}

// imm32.dll's ProcessHeap, SecretHeap and HeapBlock over ntdll's heap
// (D673 item 2).
guest_common::process_heap!(RtlAllocateHeap, RtlFreeHeap);
