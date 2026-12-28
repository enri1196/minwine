//! Functions imported from our ntdll.dll, kernelbase.dll and combase.dll,
//! through the import libraries guest-build generates from their
//! `exports.def`.

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn RtlAllocateHeap(heap: Ptr, flags: u32, size: Ptr) -> Ptr as wide;
    fn RtlFreeHeap(heap: Ptr, flags: u32, block: Ptr) -> u32;
}

guest_common::imports! { "minwine_kernelbase", raw_kernelbase;
    fn CloseHandle(object: (crate::Handle)) -> u32;
    fn CompareStringOrdinal(
        a: (crate::GuestPtr<u16>), a_len: i32, b: (crate::GuestPtr<u16>), b_len: i32, ignore_case: u32,
    ) -> i32;
    fn CreateMutexW(
        security: (crate::GuestPtr<crate::SecurityAttributes>), owned: u32, name: (crate::GuestPtr<u16>),
    ) -> crate::Handle;
    fn FindResourceExW(
        module: (crate::HModule), ty: (crate::GuestPtr<u16>), name: (crate::GuestPtr<u16>), language: u32,
    ) -> Ptr as wide;
    fn FreeLibrary(module: (crate::HModule)) -> u32;
    fn LoadLibraryExW(name: (crate::GuestPtr<u16>), file: (crate::Handle), flags: u32) -> Ptr as wide;
    fn RegCloseKey(key: (crate::Handle)) -> crate::error::Win32;
    fn RegCreateKeyExW(
        key: (crate::Handle), sub: (crate::GuestPtr<u16>), reserved: u32, class: (crate::GuestPtr<u16>), options: u32,
        access: u32, security: (crate::GuestPtr<crate::SecurityAttributes>), out: (crate::GuestPtr<crate::Handle>),
        disposition: (crate::GuestPtr<u32>),
    ) -> crate::error::Win32;
    fn RegDeleteKeyExW(
        key: (crate::Handle), sub: (crate::GuestPtr<u16>), access: u32, reserved: u32,
    ) -> crate::error::Win32;
    fn RegEnumKeyExW(
        key: (crate::Handle), index: u32, name: (crate::GuestPtr<u16>), units: (crate::GuestPtr<u32>),
        reserved: (crate::GuestPtr<u32>), class: (crate::GuestPtr<u16>), class_units: (crate::GuestPtr<u32>),
        written: (crate::GuestPtr<u64>),
    ) -> crate::error::Win32;
    fn RegGetValueW(
        key: (crate::Handle), sub: (crate::GuestPtr<u16>), name: (crate::GuestPtr<u16>), flags: u32,
        ty: (crate::GuestPtr<u32>), data: (crate::GuestPtr<u16>), bytes: (crate::GuestPtr<u32>),
    ) -> crate::error::Win32;
    fn RegOpenKeyExW(
        key: (crate::Handle), sub: (crate::GuestPtr<u16>), options: u32, access: u32,
        out: (crate::GuestPtr<crate::Handle>),
    ) -> crate::error::Win32;
    fn RegSetValueExW(
        key: (crate::Handle), name: (crate::GuestPtr<u16>), reserved: u32, ty: u32, data: (crate::GuestPtr<u16>),
        bytes: u32,
    ) -> crate::error::Win32;
    fn ReleaseMutex(mutex: (crate::Handle)) -> u32;
    fn WaitForSingleObject(object: (crate::Handle), ms: u32) -> u32;
}

guest_common::imports! { "minwine_combase", raw_combase;
    fn CoCreateGuid(out: (crate::GuestPtr<crate::Guid>)) -> crate::error::HResult;
    fn IIDFromString(text: (crate::GuestPtr<u16>), out: (crate::GuestPtr<crate::Guid>)) -> crate::error::HResult;
    fn StringFromGUID2(id: (crate::GuestPtr<crate::Guid>), out: (crate::GuestPtr<u16>), units: i32) -> i32;
}

guest_common::process_heap!(RtlAllocateHeap, RtlFreeHeap);
