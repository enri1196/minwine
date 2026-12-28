//! Functions imported from our ntdll.dll and kernelbase.dll, through the import
//! libraries guest-build generates from their `exports.def` (D1324, D1467).
//!
//! Each import gets a safe wrapper of the same name. On a host `cargo check` there
//! is nothing to link, so the wrappers are compiled to a fail-fast there.
//!
//! The functions of the heaps and those that find a late import take numbers:
//! guest-common's macros make the owners and the calls out of them.

guest_common::imports! { "minwine_kernelbase", raw_kernelbase;
    fn CloseHandle(h: (crate::handle::Handle)) -> u32;
    fn CompareStringA(
        lcid: u32, flags: u32, a: (crate::ptr::GuestPtr<u8>), a_len: i32, b: (crate::ptr::GuestPtr<u8>), b_len: i32,
    ) -> i32;
    fn CompareStringW(
        lcid: u32, flags: u32, a: (crate::ptr::GuestPtr<u16>), a_len: i32, b: (crate::ptr::GuestPtr<u16>), b_len: i32,
    ) -> i32;
    fn CreateFileMappingW(
        file: (crate::handle::Handle), sa: (crate::ptr::GuestPtr<nt_types::abi::SecurityAttributes>), protect: u32,
        hi: u32, lo: u32, name: (crate::ptr::GuestPtr<u16>),
    ) -> crate::handle::Handle;
    fn DuplicateHandle(
        from: (crate::handle::Handle), handle: (crate::handle::Handle), to: (crate::handle::Handle),
        out: (crate::ptr::GuestPtr<crate::handle::Handle>), access: u32, inherit: u32, options: u32,
    ) -> u32;
    fn FileTimeToLocalFileTime(
        time: (crate::ptr::GuestPtr<nt_types::abi::FileTime>), local: (crate::ptr::GuestPtr<nt_types::abi::FileTime>),
    ) -> u32;
    fn FileTimeToSystemTime(
        time: (crate::ptr::GuestPtr<nt_types::abi::FileTime>),
        system: (crate::ptr::GuestPtr<nt_types::abi::SystemTime>),
    ) -> u32;
    fn FindClose(find: (crate::handle::FindHandle)) -> u32;
    fn FindFirstFileW(
        name: (crate::ptr::GuestPtr<u16>), data: (crate::ptr::GuestPtr<nt_types::abi::Win32FindDataW>),
    ) -> crate::handle::FindHandle;
    fn FindNextFileW(
        find: (crate::handle::FindHandle), data: (crate::ptr::GuestPtr<nt_types::abi::Win32FindDataW>),
    ) -> u32;
    fn FormatMessageA(
        flags: u32, source: (crate::ptr::GuestPtr<u8>), id: u32, language: u32,
        made: (crate::ptr::GuestPtr<crate::ptr::GuestPtr<u8>>), size: u32,
        args: (crate::ptr::GuestPtr<crate::ptr::GuestPtr<u8>>),
    ) -> u32;
    fn FormatMessageW(
        flags: u32, source: (crate::ptr::GuestPtr<u16>), id: u32, language: u32,
        made: (crate::ptr::GuestPtr<crate::ptr::GuestPtr<u16>>), size: u32,
        args: (crate::ptr::GuestPtr<crate::ptr::GuestPtr<u8>>),
    ) -> u32;
    fn GetACP() -> u32;
    fn GetCurrentProcessId() -> u32;
    fn GetDateFormatW(
        lcid: u32, flags: u32, time: (crate::ptr::GuestPtr<nt_types::abi::SystemTime>),
        picture: (crate::ptr::GuestPtr<u16>), buf: (crate::ptr::GuestPtr<u16>), cch: i32,
    ) -> i32;
    fn GetEnvironmentVariableW(name: (crate::ptr::GuestPtr<u16>), buf: (crate::ptr::GuestPtr<u16>), size: u32) -> u32;
    fn GetFileAttributesA(name: (crate::ptr::GuestPtr<u8>)) -> u32;
    fn GetFileAttributesW(name: (crate::ptr::GuestPtr<u16>)) -> u32;
    fn GetFileVersionInfoSizeW(name: (crate::ptr::GuestPtr<u16>), handle: (crate::ptr::GuestPtr<u32>)) -> u32;
    fn GetFileVersionInfoW(
        name: (crate::ptr::GuestPtr<u16>), handle: u32, size: u32, data: (crate::ptr::GuestPtr<u8>),
    ) -> u32;
    fn GetLastError() -> crate::handle::Win32;
    fn GetLocaleInfoW(lcid: u32, what: u32, buf: (crate::ptr::GuestPtr<u16>), cch: i32) -> i32;
    fn GetModuleFileNameW(module: (crate::handle::HModule), buf: (crate::ptr::GuestPtr<u16>), size: u32) -> u32;
    fn GetProcAddress(module: Ptr, name: Ptr) -> Ptr as wide;
    fn GetSystemDirectoryW(buf: (crate::ptr::GuestPtr<u16>), size: u32) -> u32;
    fn GetSystemTimeAsFileTime(time: (crate::ptr::GuestPtr<nt_types::abi::FileTime>)) -> ();
    fn GetTimeFormatW(
        lcid: u32, flags: u32, time: (crate::ptr::GuestPtr<nt_types::abi::SystemTime>),
        picture: (crate::ptr::GuestPtr<u16>), buf: (crate::ptr::GuestPtr<u16>), cch: i32,
    ) -> i32;
    fn GetVersionExW(info: (crate::ptr::GuestPtr<nt_types::abi::OsVersionInfoExW>)) -> u32;
    fn GetWindowsDirectoryW(buf: (crate::ptr::GuestPtr<u16>), size: u32) -> u32;
    fn IsDBCSLeadByte(b: u8) -> u32;
    fn LoadLibraryExW(name: Ptr, file: SPtr, flags: u32) -> Ptr as wide;
    fn LoadStringW(module: (crate::handle::HModule), id: u32, buf: (crate::ptr::GuestPtr<u16>), cch: i32) -> i32;
    fn LocalAlloc(flags: u32, size: Ptr) -> Ptr as wide;
    fn LocalFree(mem: Ptr) -> Ptr as wide;
    fn MapViewOfFile(
        section: (crate::handle::Handle), access: u32, hi: u32, lo: u32, size: Ptr,
    ) -> crate::ptr::GuestPtr<u8>;
    fn MultiByteToWideChar(
        cp: u32, flags: u32, src: (crate::ptr::GuestPtr<u8>), len: i32, dst: (crate::ptr::GuestPtr<u16>), room: i32,
    ) -> i32;
    fn OpenProcess(access: u32, inherit: u32, pid: u32) -> crate::handle::Handle;
    fn PathIsUNCW(path: (crate::ptr::GuestPtr<u16>)) -> u32;
    fn RegCloseKey(key: (crate::handle::HKey)) -> crate::handle::Win32;
    fn RegCreateKeyExW(
        key: (crate::handle::HKey), sub: (crate::ptr::GuestPtr<u16>), reserved: u32,
        class: (crate::ptr::GuestPtr<u16>), options: u32, sam: u32,
        sa: (crate::ptr::GuestPtr<nt_types::abi::SecurityAttributes>),
        out: (crate::ptr::GuestPtr<crate::handle::HKey>), how: (crate::ptr::GuestPtr<u32>),
    ) -> crate::handle::Win32;
    fn RegEnumKeyExW(
        key: (crate::handle::HKey), index: u32, name: (crate::ptr::GuestPtr<u16>), cch: (crate::ptr::GuestPtr<u32>),
        reserved: (crate::ptr::GuestPtr<u32>), class: (crate::ptr::GuestPtr<u16>),
        cch_class: (crate::ptr::GuestPtr<u32>), time: (crate::ptr::GuestPtr<nt_types::abi::FileTime>),
    ) -> crate::handle::Win32;
    fn RegEnumValueA(
        key: (crate::handle::HKey), index: u32, name: (crate::ptr::GuestPtr<u8>), cch: (crate::ptr::GuestPtr<u32>),
        reserved: (crate::ptr::GuestPtr<u32>), kind: (crate::ptr::GuestPtr<u32>), data: (crate::ptr::GuestPtr<u8>),
        size: (crate::ptr::GuestPtr<u32>),
    ) -> crate::handle::Win32;
    fn RegEnumValueW(
        key: (crate::handle::HKey), index: u32, name: (crate::ptr::GuestPtr<u16>), cch: (crate::ptr::GuestPtr<u32>),
        reserved: (crate::ptr::GuestPtr<u32>), kind: (crate::ptr::GuestPtr<u32>), data: (crate::ptr::GuestPtr<u8>),
        size: (crate::ptr::GuestPtr<u32>),
    ) -> crate::handle::Win32;
    fn RegGetValueW(
        key: (crate::handle::HKey), sub: (crate::ptr::GuestPtr<u16>), name: (crate::ptr::GuestPtr<u16>), flags: u32,
        kind: (crate::ptr::GuestPtr<u32>), data: (crate::ptr::GuestPtr<u8>), size: (crate::ptr::GuestPtr<u32>),
    ) -> crate::handle::Win32;
    fn RegOpenKeyExW(
        key: (crate::handle::HKey), sub: (crate::ptr::GuestPtr<u16>), options: u32, sam: u32,
        out: (crate::ptr::GuestPtr<crate::handle::HKey>),
    ) -> crate::handle::Win32;
    fn RegQueryInfoKeyA(
        key: (crate::handle::HKey), class: (crate::ptr::GuestPtr<u8>), cch_class: (crate::ptr::GuestPtr<u32>),
        reserved: (crate::ptr::GuestPtr<u32>), keys: (crate::ptr::GuestPtr<u32>), key_len: (crate::ptr::GuestPtr<u32>),
        class_len: (crate::ptr::GuestPtr<u32>), values: (crate::ptr::GuestPtr<u32>),
        value_len: (crate::ptr::GuestPtr<u32>), data_len: (crate::ptr::GuestPtr<u32>),
        descriptor: (crate::ptr::GuestPtr<u32>), time: (crate::ptr::GuestPtr<nt_types::abi::FileTime>),
    ) -> crate::handle::Win32;
    fn RegQueryInfoKeyW(
        key: (crate::handle::HKey), class: (crate::ptr::GuestPtr<u16>), cch_class: (crate::ptr::GuestPtr<u32>),
        reserved: (crate::ptr::GuestPtr<u32>), keys: (crate::ptr::GuestPtr<u32>), key_len: (crate::ptr::GuestPtr<u32>),
        class_len: (crate::ptr::GuestPtr<u32>), values: (crate::ptr::GuestPtr<u32>),
        value_len: (crate::ptr::GuestPtr<u32>), data_len: (crate::ptr::GuestPtr<u32>),
        descriptor: (crate::ptr::GuestPtr<u32>), time: (crate::ptr::GuestPtr<nt_types::abi::FileTime>),
    ) -> crate::handle::Win32;
    fn SHLoadIndirectString(
        from: (crate::ptr::GuestPtr<u16>), to: (crate::ptr::GuestPtr<u16>), cch: u32,
        reserved: (crate::ptr::GuestPtr<u32>),
    ) -> u32;
    fn SHRegGetBoolUSValueW(
        path: (crate::ptr::GuestPtr<u16>), name: (crate::ptr::GuestPtr<u16>), ignore: u32, default: u32,
    ) -> u32;
    fn SHRegOpenUSKeyW(
        path: (crate::ptr::GuestPtr<u16>), sam: u32, relative: (crate::handle::HUsKey),
        out: (crate::ptr::GuestPtr<crate::handle::HUsKey>), ignore: u32,
    ) -> crate::handle::Win32;
    fn SHRegSetUSValueW(
        path: (crate::ptr::GuestPtr<u16>), name: (crate::ptr::GuestPtr<u16>), kind: u32,
        data: (crate::ptr::GuestPtr<u8>), size: u32, flags: u32,
    ) -> crate::handle::Win32;
    fn SearchPathW(
        path: (crate::ptr::GuestPtr<u16>), name: (crate::ptr::GuestPtr<u16>), ext: (crate::ptr::GuestPtr<u16>),
        units: u32, buffer: (crate::ptr::GuestPtr<u16>), part: (crate::ptr::GuestPtr<crate::ptr::GuestPtr<u16>>),
    ) -> u32;
    fn WideCharToMultiByte(
        cp: u32, flags: u32, src: (crate::ptr::GuestPtr<u16>), len: i32, dst: (crate::ptr::GuestPtr<u8>), room: i32,
        default: (crate::ptr::GuestPtr<u8>), used_default: (crate::ptr::GuestPtr<u32>),
    ) -> i32;
    fn minwine_uskey_adopt(
        key: (crate::handle::HUsKey), root: (crate::handle::HKey), opened: (crate::handle::HKey),
    ) -> crate::handle::Win32;
    fn minwine_uskey_read(
        key: (crate::handle::HUsKey), keys: (crate::ptr::GuestPtr<crate::uskey::Pair>),
        path: (crate::ptr::GuestPtr<u16>), length: (crate::ptr::GuestPtr<u32>),
    ) -> crate::handle::Win32;
    fn SetFileAttributesW(name: (crate::ptr::GuestPtr<u16>), attributes: u32) -> u32;
    fn SetLastError(e: (crate::handle::Win32)) -> ();
    fn StrCmpIW(a: (crate::ptr::GuestPtr<u16>), b: (crate::ptr::GuestPtr<u16>)) -> i32;
    fn StrIsIntlEqualA(case: u32, a: (crate::ptr::GuestPtr<u8>), b: (crate::ptr::GuestPtr<u8>), n: i32) -> u32;
    fn StrIsIntlEqualW(case: u32, a: (crate::ptr::GuestPtr<u16>), b: (crate::ptr::GuestPtr<u16>), n: i32) -> u32;
    fn UnmapViewOfFile(view: (crate::ptr::GuestPtr<u8>)) -> u32;
    fn VerQueryValueW(
        block: (crate::ptr::GuestPtr<u8>), sub: (crate::ptr::GuestPtr<u16>),
        out: (crate::ptr::GuestPtr<crate::ptr::GuestPtr<u16>>), len: (crate::ptr::GuestPtr<u32>),
    ) -> u32;
}

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn RtlAcquireSRWLockExclusive(lock: Ptr) -> ();
    fn RtlAcquireSRWLockShared(lock: Ptr) -> ();
    fn RtlAllocateHeap(heap: Ptr, flags: u32, size: Ptr) -> Ptr as wide;
    fn RtlDowncaseUnicodeChar(c: u16) -> u16;
    fn RtlFreeHeap(heap: Ptr, flags: u32, ptr: Ptr) -> u8;
    fn RtlGetVersion(info: (crate::ptr::GuestPtr<nt_types::abi::OsVersionInfoExW>)) -> nt_types::NtStatus;
    fn RtlReleaseSRWLockExclusive(lock: Ptr) -> ();
    fn RtlReleaseSRWLockShared(lock: Ptr) -> ();
    fn RtlUpcaseUnicodeChar(c: u16) -> u16;
}

guest_common::process_heap!(RtlAllocateHeap, RtlFreeHeap);
// The text that FormatMessage makes.
guest_common::local_mem!(LocalAlloc, LocalFree);
// The texts and lists that the program frees with COM's function (D1324).
guest_common::co_task_mem!(crate::late::CoTaskMemAlloc, crate::late::CoTaskMemFree);
guest_common::srw_locks!(
    RtlAcquireSRWLockExclusive,
    RtlReleaseSRWLockExclusive,
    RtlAcquireSRWLockShared,
    RtlReleaseSRWLockShared
);
