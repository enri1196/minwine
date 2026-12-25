//! Functions imported from our ntdll.dll, kernelbase.dll and combase.dll, through the
//! import libraries guest-build generates from their `exports.def`.
//!
//! Each import gets a safe wrapper of the same name: the arguments are
//! integers and guest pointers (numbers). On a host `cargo check` there is
//! nothing to link, so the wrappers are compiled to a fail-fast there.

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn RtlAllocateHeap(heap: Ptr, flags: u32, size: Ptr) -> u64;
    fn RtlReAllocateHeap(heap: Ptr, flags: u32, block: Ptr, size: Ptr) -> u64;
    fn RtlFreeHeap(heap: Ptr, flags: u32, ptr: Ptr) -> u8;
}

guest_common::imports! { "minwine_kernelbase", raw_kernelbase;
    fn GetProcessHeap() -> u64;
    fn GetLastError() -> u32;
    fn CompareStringW(lcid: u32, flags: u32, a: Ptr, an: i32, b: Ptr, bn: i32) -> i32;
    fn GetCalendarInfoW(lcid: u32, calendar: u32, what: u32, buf: Ptr, n: i32, value: Ptr) -> i32;
    fn GetCurrencyFormatW(lcid: u32, flags: u32, value: Ptr, fmt: Ptr, buf: Ptr, n: i32) -> i32;
    fn GetNumberFormatW(lcid: u32, flags: u32, value: Ptr, fmt: Ptr, buf: Ptr, n: i32) -> i32;
    fn LCMapStringW(lcid: u32, flags: u32, src: Ptr, sn: i32, dst: Ptr, dn: i32) -> i32;
    fn GetLocalTime(st: Ptr) -> ();
    fn GetLocaleInfoW(lcid: u32, what: u32, buf: Ptr, n: i32) -> i32;
    fn IsValidLocale(lcid: u32, flags: u32) -> u32;
    fn GetProcAddress(module: Ptr, name: Ptr) -> u64;
    fn LoadLibraryExW(name: Ptr, file: Ptr, flags: u32) -> u64;
    fn WideCharToMultiByte(cp: u32, flags: u32, w: Ptr, wn: i32, a: Ptr, an: i32, default: Ptr, used: Ptr) -> i32;
}

// combase's `GetErrorInfo`, `SetErrorInfo` and `CreateErrorInfo` are
// reached by `lib.rs`'s import-form entries, which jump through
// `__imp_<name>`; this empty block links the import library.
guest_common::imports! { "minwine_combase", raw_combase;
}

guest_common::process_heap!(RtlAllocateHeap, RtlReAllocateHeap, RtlFreeHeap);
