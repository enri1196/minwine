//! Functions imported from our ntdll.dll, kernelbase.dll and combase.dll, through the
//! import libraries guest-build generates from their `exports.def`.
//!
//! Each import gets a safe wrapper of the same name: the arguments are
//! integers and guest pointers (numbers). On a host `cargo check` there is
//! nothing to link, so the wrappers are compiled to a fail-fast there.

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn RtlAllocateHeap(heap: Ptr, flags: u32, size: Ptr) -> u64;
    fn RtlFreeHeap(heap: Ptr, flags: u32, ptr: Ptr) -> u8;
}

guest_common::imports! { "minwine_kernelbase", raw_kernelbase;
    fn GetProcessHeap() -> u64;
    fn GetLastError() -> u32;
    fn CompareStringW(lcid: u32, flags: u32, a: Ptr, an: i32, b: Ptr, bn: i32) -> i32;
    fn GetDateFormatW(lcid: u32, flags: u32, st: Ptr, fmt: Ptr, buf: Ptr, cch: i32) -> i32;
    fn GetTimeFormatW(lcid: u32, flags: u32, st: Ptr, fmt: Ptr, buf: Ptr, cch: i32) -> i32;
}

// combase's `GetErrorInfo`, `SetErrorInfo` and `CreateErrorInfo` are
// reached by `lib.rs`'s import-form entries, which jump through
// `__imp_<name>`; this empty block links the import library.
guest_common::imports! { "minwine_combase", raw_combase;
}

guest_common::process_heap!(RtlAllocateHeap, RtlFreeHeap);
