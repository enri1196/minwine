//! Functions imported from our ntdll.dll, kernelbase.dll and combase.dll,
//! through the import libraries guest-build generates from their
//! `exports.def`.

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn RtlAllocateHeap(heap: Ptr, flags: u32, size: Ptr) -> u64;
    fn RtlFreeHeap(heap: Ptr, flags: u32, block: Ptr) -> u32;
}

guest_common::imports! { "minwine_kernelbase", raw_kernelbase;
    fn CompareStringOrdinal(a: Ptr, a_len: i32, b: Ptr, b_len: i32, ignore_case: u32) -> i32;
    fn FindResourceExW(module: Ptr, ty: Ptr, name: Ptr, language: u32) -> u64;
    fn FreeLibrary(module: Ptr) -> u32;
    fn GetLastError() -> u32;
    fn LoadLibraryExW(name: Ptr, file: SPtr, flags: u32) -> u64;
    fn RegCloseKey(key: SPtr) -> u32;
    fn RegCreateKeyExW(key: SPtr, sub: Ptr, reserved: u32, class: Ptr, options: u32, sam: u32, sa: Ptr, out: Ptr, disp: Ptr) -> u32;
    fn RegDeleteKeyExW(key: SPtr, sub: Ptr, sam: u32, reserved: u32) -> u32;
    fn RegEnumKeyExW(key: SPtr, index: u32, name: Ptr, cch: Ptr, reserved: Ptr, class: Ptr, cch_class: Ptr, time: Ptr) -> u32;
    fn RegGetValueW(key: SPtr, sub: Ptr, name: Ptr, flags: u32, ty: Ptr, data: Ptr, size: Ptr) -> u32;
    fn RegOpenKeyExW(key: SPtr, sub: Ptr, options: u32, sam: u32, out: Ptr) -> u32;
    fn RegSetValueExW(key: SPtr, name: Ptr, reserved: u32, ty: u32, data: Ptr, size: u32) -> u32;
}

guest_common::imports! { "minwine_combase", raw_combase;
    fn CoCreateGuid(out: Ptr) -> u32;
    fn IIDFromString(text: Ptr, out: Ptr) -> u32;
    fn StringFromGUID2(id: Ptr, out: Ptr, cch: i32) -> i32;
}

guest_common::process_heap!(RtlAllocateHeap, RtlFreeHeap);
