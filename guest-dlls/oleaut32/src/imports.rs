//! Functions imported from our ntdll.dll, kernelbase.dll and combase.dll, through the
//! import libraries guest-build generates from their `exports.def`.
//!
//! Each import gets a safe wrapper of the same name. On a host `cargo check`
//! there is nothing to link, so the wrappers are compiled to a fail-fast there.

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn RtlAllocateHeap(heap: Ptr, flags: u32, size: Ptr) -> Ptr as wide; // raw-address: guest-common's process_heap! passes numbers
    fn RtlReAllocateHeap(heap: Ptr, flags: u32, block: Ptr, size: Ptr) -> Ptr as wide; // raw-address: guest-common's process_heap! passes numbers
    fn RtlFreeHeap(heap: Ptr, flags: u32, ptr: Ptr) -> u8; // raw-address: guest-common's process_heap! passes numbers
    fn RtlAcquireSRWLockExclusive(lock: Ptr) -> ();
    fn RtlReleaseSRWLockExclusive(lock: Ptr) -> ();
    fn RtlAcquireSRWLockShared(lock: Ptr) -> ();
    fn RtlReleaseSRWLockShared(lock: Ptr) -> ();
}

guest_common::imports! { "minwine_kernelbase", raw_kernelbase;
    fn GetProcessHeap() -> Ptr as wide;
    fn GetLastError() -> u32;
    fn CompareStringW(
        lcid: u32, flags: u32, a: (crate::ptr::GuestPtr<u16>), an: i32, b: (crate::ptr::GuestPtr<u16>), bn: i32,
    ) -> i32;
    fn CompareStringOrdinal(
        a: (crate::ptr::GuestPtr<u16>), an: i32, b: (crate::ptr::GuestPtr<u16>), bn: i32, any_case: u32,
    ) -> i32;
    fn GetCalendarInfoW(
        lcid: u32, calendar: u32, what: u32, buf: (crate::ptr::GuestPtr<u16>), n: i32,
        value: (crate::ptr::GuestPtr<u32>),
    ) -> i32;
    fn GetCurrencyFormatW(
        lcid: u32, flags: u32, value: (crate::ptr::GuestPtr<u16>),
        fmt: (crate::ptr::GuestPtr<nt_types::abi::CurrencyFmtW>), buf: (crate::ptr::GuestPtr<u16>), n: i32,
    ) -> i32;
    fn GetNumberFormatW(
        lcid: u32, flags: u32, value: (crate::ptr::GuestPtr<u16>),
        fmt: (crate::ptr::GuestPtr<nt_types::abi::NumberFmtW>), buf: (crate::ptr::GuestPtr<u16>), n: i32,
    ) -> i32;
    fn LCMapStringW(
        lcid: u32, flags: u32, src: (crate::ptr::GuestPtr<u16>), sn: i32, dst: (crate::ptr::GuestPtr<u16>), dn: i32,
    ) -> i32;
    fn GetLocalTime(st: (crate::ptr::GuestPtr<nt_types::abi::SystemTime>)) -> ();
    fn GetLocaleInfoW(lcid: u32, what: u32, buf: (crate::ptr::GuestPtr<u16>), n: i32) -> i32;
    fn IsValidLocale(lcid: u32, flags: u32) -> u32;
    fn CloseHandle(h: (crate::handle::Handle)) -> u32;
    fn CreateFileW(
        name: (crate::ptr::GuestPtr<u16>), access: u32, share: u32,
        sa: (crate::ptr::GuestPtr<nt_types::abi::SecurityAttributes>), how: u32, flags: u32,
        like: (crate::handle::FileHandle),
    ) -> crate::handle::FileHandle;
    fn GetFileSizeEx(h: (crate::handle::FileHandle), out: (crate::ptr::GuestPtr<u64>)) -> u32;
    fn MultiByteToWideChar(
        cp: u32, flags: u32, a: (crate::ptr::GuestPtr<u8>), an: i32, w: (crate::ptr::GuestPtr<u16>), wn: i32,
    ) -> i32;
    fn ReadFile(
        h: (crate::handle::FileHandle), buf: (crate::ptr::GuestPtr<u8>), n: u32, done: (crate::ptr::GuestPtr<u32>),
        ov: (crate::ptr::GuestPtr<nt_types::abi::Overlapped>),
    ) -> u32;
    fn RegCloseKey(key: (crate::handle::HKey)) -> u32;
    fn RegCreateKeyExW(
        key: (crate::handle::HKey), name: (crate::ptr::GuestPtr<u16>), reserved: u32,
        class: (crate::ptr::GuestPtr<u16>), options: u32, access: u32,
        sa: (crate::ptr::GuestPtr<nt_types::abi::SecurityAttributes>),
        out: (crate::ptr::GuestPtr<crate::handle::HKey>), how: (crate::ptr::GuestPtr<u32>),
    ) -> u32;
    fn RegDeleteTreeW(key: (crate::handle::HKey), name: (crate::ptr::GuestPtr<u16>)) -> u32;
    fn RegSetValueExW(
        key: (crate::handle::HKey), name: (crate::ptr::GuestPtr<u16>), reserved: u32, kind: u32,
        data: (crate::ptr::GuestPtr<u8>), n: u32,
    ) -> u32;
    fn WriteFile(
        h: (crate::handle::FileHandle), buf: (crate::ptr::GuestPtr<u8>), n: u32, done: (crate::ptr::GuestPtr<u32>),
        ov: (crate::ptr::GuestPtr<nt_types::abi::Overlapped>),
    ) -> u32;
    fn FindResourceW(
        module: (crate::handle::HModule), name: (crate::ptr::GuestPtr<u16>), kind: (crate::ptr::GuestPtr<u16>),
    ) -> crate::handle::HRsrc;
    fn FreeLibrary(module: (crate::handle::HModule)) -> u32;
    fn GetFileAttributesW(name: (crate::ptr::GuestPtr<u16>)) -> u32;
    fn GetFullPathNameW(
        name: (crate::ptr::GuestPtr<u16>), n: u32, buf: (crate::ptr::GuestPtr<u16>),
        file: (crate::ptr::GuestPtr<crate::ptr::GuestPtr<u16>>),
    ) -> u32;
    fn GetSystemDirectoryW(buf: (crate::ptr::GuestPtr<u16>), n: u32) -> u32;
    fn LoadResource(module: (crate::handle::HModule), resource: (crate::handle::HRsrc)) -> crate::handle::HResData;
    fn LockResource(resource: (crate::handle::HResData)) -> crate::ptr::GuestPtr<u8>;
    fn RegEnumKeyExW(
        key: (crate::handle::HKey), i: u32, name: (crate::ptr::GuestPtr<u16>), n: (crate::ptr::GuestPtr<u32>),
        reserved: (crate::ptr::GuestPtr<u32>), class: (crate::ptr::GuestPtr<u16>),
        class_n: (crate::ptr::GuestPtr<u32>), time: (crate::ptr::GuestPtr<nt_types::abi::FileTime>),
    ) -> u32;
    fn RegOpenKeyExW(
        key: (crate::handle::HKey), name: (crate::ptr::GuestPtr<u16>), options: u32, access: u32,
        out: (crate::ptr::GuestPtr<crate::handle::HKey>),
    ) -> u32;
    fn RegQueryValueExW(
        key: (crate::handle::HKey), name: (crate::ptr::GuestPtr<u16>), reserved: (crate::ptr::GuestPtr<u32>),
        kind: (crate::ptr::GuestPtr<u32>), data: (crate::ptr::GuestPtr<u8>), n: (crate::ptr::GuestPtr<u32>),
    ) -> u32;
    fn SearchPathW(
        path: (crate::ptr::GuestPtr<u16>), name: (crate::ptr::GuestPtr<u16>), extension: (crate::ptr::GuestPtr<u16>),
        n: u32, buf: (crate::ptr::GuestPtr<u16>), file: (crate::ptr::GuestPtr<crate::ptr::GuestPtr<u16>>),
    ) -> u32;
    fn SizeofResource(module: (crate::handle::HModule), resource: (crate::handle::HRsrc)) -> u32;
    fn GetProcAddress(module: (crate::handle::HModule), name: (crate::ptr::GuestPtr<u8>)) -> crate::ptr::GuestPtr<crate::ptr::Code>;
    fn LoadLibraryExW(
        name: (crate::ptr::GuestPtr<u16>), file: (crate::handle::Handle), flags: u32,
    ) -> crate::handle::HModule;
    fn WideCharToMultiByte(
        cp: u32, flags: u32, w: (crate::ptr::GuestPtr<u16>), wn: i32, a: (crate::ptr::GuestPtr<u8>), an: i32,
        default: (crate::ptr::GuestPtr<u8>), used: (crate::ptr::GuestPtr<u32>),
    ) -> i32;
}

// combase's `GetErrorInfo`, `SetErrorInfo` and `CreateErrorInfo` are
// reached by `lib.rs`'s import-form entries, which jump through
// `__imp_<name>`.
guest_common::imports! { "minwine_combase", raw_combase;
    fn CoCreateInstance(
        clsid: (crate::ptr::GuestPtr<guest_common::com::Guid>),
        outer: (crate::ptr::GuestPtr<guest_common::com::IUnknown>), context: u32,
        iid: (crate::ptr::GuestPtr<guest_common::com::Guid>),
        out: (crate::ptr::GuestPtr<crate::ptr::GuestPtr<guest_common::com::IUnknown>>),
    ) -> u32;
    fn CoTaskMemAlloc(n: Ptr) -> Ptr as wide;
    fn CoTaskMemFree(p: Ptr) -> ();
    fn GetErrorInfo(
        reserved: u32, out: (crate::ptr::GuestPtr<crate::ptr::GuestPtr<guest_common::com::IErrorInfo>>),
    ) -> u32;
    fn SetErrorInfo(reserved: u32, info: (crate::ptr::GuestPtr<guest_common::com::IErrorInfo>)) -> u32;
    fn CreateStreamOnHGlobal(
        h: (crate::handle::HGlobal), own: u32,
        out: (crate::ptr::GuestPtr<crate::ptr::GuestPtr<guest_common::com::IStream>>),
    ) -> u32;
}

guest_common::process_heap!(RtlAllocateHeap, RtlReAllocateHeap, RtlFreeHeap);
guest_common::co_task_mem!(CoTaskMemAlloc, CoTaskMemFree);
guest_common::srw_locks!(
    RtlAcquireSRWLockExclusive,
    RtlReleaseSRWLockExclusive,
    RtlAcquireSRWLockShared,
    RtlReleaseSRWLockShared
);
