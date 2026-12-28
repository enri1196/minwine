//! Functions imported from our ntdll.dll and kernelbase.dll, through the import
//! libraries guest-build generates from their `exports.def` (D435, D1466).
//!
//! Each import gets a safe wrapper of the same name. On a host `cargo check` there
//! is nothing to link, so the wrappers are compiled to a fail-fast there.
//!
//! The functions of the heaps and those that find a late import take numbers:
//! guest-common's macros make the owners and the calls out of them.

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn NtWriteVirtualMemory(
        process: (crate::handle::Handle), to: (crate::ptr::GuestPtr<u32>), from: (crate::ptr::GuestPtr<u32>), size: Ptr,
        written: (crate::ptr::GuestPtr<usize>),
    ) -> nt_types::NtStatus;
    fn RtlAcquireSRWLockExclusive(lock: Ptr) -> ();
    fn RtlAcquireSRWLockShared(lock: Ptr) -> ();
    fn RtlAllocateHeap(heap: Ptr, flags: u32, size: Ptr) -> Ptr as wide;
    fn RtlFreeHeap(heap: Ptr, flags: u32, ptr: Ptr) -> u8;
    fn RtlReleaseSRWLockExclusive(lock: Ptr) -> ();
    fn RtlReleaseSRWLockShared(lock: Ptr) -> ();
}

guest_common::imports! { "minwine_kernelbase", raw_kernelbase;
    fn CloseHandle(h: (crate::handle::Handle)) -> u32;
    fn CreateEventW(
        sa: (crate::ptr::GuestPtr<nt_types::abi::SecurityAttributes>), manual: u32, initial: u32,
        name: (crate::ptr::GuestPtr<u16>),
    ) -> crate::handle::Handle;
    fn CreateFileW(
        name: (crate::ptr::GuestPtr<u16>), access: u32, share: u32,
        sa: (crate::ptr::GuestPtr<nt_types::abi::SecurityAttributes>), creation: u32, flags: u32,
        template: (crate::handle::FileHandle),
    ) -> crate::handle::FileHandle;
    fn CreateThread(
        sa: (crate::ptr::GuestPtr<nt_types::abi::SecurityAttributes>), stack: Ptr,
        start: (crate::ptr::FnPtr<crate::thread::Main>), start_info: (crate::ptr::GuestPtr<crate::thread::Start>),
        flags: u32, tid: (crate::ptr::GuestPtr<u32>),
    ) -> crate::handle::Handle;
    fn FreeLibrary(module: (crate::handle::HModule)) -> u32;
    fn FreeLibraryAndExitThread(module: (crate::handle::HModule), code: u32) -> ();
    fn GetACP() -> u32;
    fn GetCurrentProcessId() -> u32;
    fn GetCurrentThreadId() -> u32;
    fn GetFileInformationByHandle(
        file: (crate::handle::FileHandle), info: (crate::ptr::GuestPtr<nt_types::abi::ByHandleFileInformation>),
    ) -> u32;
    fn GetFileSizeEx(file: (crate::handle::FileHandle), size: (crate::ptr::GuestPtr<u64>)) -> u32;
    fn GetLastError() -> crate::handle::Win32;
    fn GetModuleFileNameW(module: (crate::handle::HModule), buf: (crate::ptr::GuestPtr<u16>), size: u32) -> u32;
    fn GetModuleHandleExW(
        flags: u32, name: (crate::ptr::GuestPtr<u8>), out: (crate::ptr::GuestPtr<crate::handle::HModule>),
    ) -> u32;
    fn GetModuleHandleW(name: (crate::ptr::GuestPtr<u16>)) -> crate::handle::HModule;
    fn GetProcAddress(module: Ptr, name: Ptr) -> Ptr as wide;
    fn GetProcessId(process: (crate::handle::Handle)) -> u32;
    fn IsDBCSLeadByte(b: u8) -> u32;
    fn LoadLibraryExW(name: Ptr, file: SPtr, flags: u32) -> Ptr as wide;
    fn LocalAlloc(flags: u32, size: Ptr) -> Ptr as wide;
    fn LocalFree(mem: Ptr) -> Ptr as wide;
    fn LockFileEx(
        file: (crate::handle::FileHandle), flags: u32, reserved: u32, len_low: u32, len_high: u32,
        place: (crate::ptr::GuestPtr<nt_types::abi::Overlapped>),
    ) -> u32;
    fn MultiByteToWideChar(
        cp: u32, flags: u32, src: (crate::ptr::GuestPtr<u8>), len: i32, dst: (crate::ptr::GuestPtr<u16>), room: i32,
    ) -> i32;
    fn PathUnExpandEnvStringsW(path: (crate::ptr::GuestPtr<u16>), buf: (crate::ptr::GuestPtr<u16>), cch: u32) -> u32;
    fn ReadFile(
        file: (crate::handle::FileHandle), buf: (crate::ptr::GuestPtr<u8>), len: u32, done: (crate::ptr::GuestPtr<u32>),
        place: (crate::ptr::GuestPtr<nt_types::abi::Overlapped>),
    ) -> u32;
    fn RegCloseKey(key: (crate::handle::HKey)) -> crate::handle::Win32;
    fn RegCopyTreeW(
        from: (crate::handle::HKey), sub: (crate::ptr::GuestPtr<u16>), to: (crate::handle::HKey),
    ) -> crate::handle::Win32;
    fn RegCreateKeyExW(
        key: (crate::handle::HKey), sub: (crate::ptr::GuestPtr<u16>), reserved: u32, class: (crate::ptr::GuestPtr<u16>),
        options: u32, sam: u32, sa: (crate::ptr::GuestPtr<nt_types::abi::SecurityAttributes>),
        out: (crate::ptr::GuestPtr<crate::handle::HKey>), disposition: (crate::ptr::GuestPtr<u32>),
    ) -> crate::handle::Win32;
    fn RegDeleteKeyExA(
        key: (crate::handle::HKey), sub: (crate::ptr::GuestPtr<u8>), sam: u32, reserved: u32,
    ) -> crate::handle::Win32;
    fn RegDeleteKeyValueA(
        key: (crate::handle::HKey), sub: (crate::ptr::GuestPtr<u8>), name: (crate::ptr::GuestPtr<u8>),
    ) -> crate::handle::Win32;
    fn RegDeleteTreeA(key: (crate::handle::HKey), sub: (crate::ptr::GuestPtr<u8>)) -> crate::handle::Win32;
    fn RegEnumKeyExA(
        key: (crate::handle::HKey), index: u32, name: (crate::ptr::GuestPtr<u8>), cch: (crate::ptr::GuestPtr<u32>),
        reserved: (crate::ptr::GuestPtr<u32>), class: (crate::ptr::GuestPtr<u8>),
        cch_class: (crate::ptr::GuestPtr<u32>), time: (crate::ptr::GuestPtr<nt_types::abi::FileTime>),
    ) -> crate::handle::Win32;
    fn RegEnumValueA(
        key: (crate::handle::HKey), index: u32, name: (crate::ptr::GuestPtr<u8>), cch: (crate::ptr::GuestPtr<u32>),
        reserved: (crate::ptr::GuestPtr<u32>), kind: (crate::ptr::GuestPtr<u32>), data: (crate::ptr::GuestPtr<u8>),
        size: (crate::ptr::GuestPtr<u32>),
    ) -> crate::handle::Win32;
    fn RegGetValueA(
        key: (crate::handle::HKey), sub: (crate::ptr::GuestPtr<u8>), name: (crate::ptr::GuestPtr<u8>), flags: u32,
        kind: (crate::ptr::GuestPtr<u32>), data: (crate::ptr::GuestPtr<u8>), size: (crate::ptr::GuestPtr<u32>),
    ) -> crate::handle::Win32;
    fn RegOpenKeyExA(
        key: (crate::handle::HKey), sub: (crate::ptr::GuestPtr<u8>), options: u32, sam: u32,
        out: (crate::ptr::GuestPtr<crate::handle::HKey>),
    ) -> crate::handle::Win32;
    fn RegQueryInfoKeyA(
        key: (crate::handle::HKey), class: (crate::ptr::GuestPtr<u8>), cch_class: (crate::ptr::GuestPtr<u32>),
        reserved: (crate::ptr::GuestPtr<u32>), keys: (crate::ptr::GuestPtr<u32>), key_len: (crate::ptr::GuestPtr<u32>),
        class_len: (crate::ptr::GuestPtr<u32>), values: (crate::ptr::GuestPtr<u32>),
        value_len: (crate::ptr::GuestPtr<u32>), data_len: (crate::ptr::GuestPtr<u32>),
        descriptor: (crate::ptr::GuestPtr<u32>), time: (crate::ptr::GuestPtr<nt_types::abi::FileTime>),
    ) -> crate::handle::Win32;
    fn RegSetKeyValueA(
        key: (crate::handle::HKey), sub: (crate::ptr::GuestPtr<u8>), name: (crate::ptr::GuestPtr<u8>), kind: u32,
        data: (crate::ptr::GuestPtr<u8>), size: u32,
    ) -> crate::handle::Win32;
    fn RegDeleteKeyExW(
        key: (crate::handle::HKey), sub: (crate::ptr::GuestPtr<u16>), sam: u32, reserved: u32,
    ) -> crate::handle::Win32;
    fn RegDeleteKeyValueW(
        key: (crate::handle::HKey), sub: (crate::ptr::GuestPtr<u16>), name: (crate::ptr::GuestPtr<u16>),
    ) -> crate::handle::Win32;
    fn RegDeleteTreeW(key: (crate::handle::HKey), sub: (crate::ptr::GuestPtr<u16>)) -> crate::handle::Win32;
    fn RegDeleteValueW(key: (crate::handle::HKey), name: (crate::ptr::GuestPtr<u16>)) -> crate::handle::Win32;
    fn RegEnumKeyExW(
        key: (crate::handle::HKey), index: u32, name: (crate::ptr::GuestPtr<u16>), cch: (crate::ptr::GuestPtr<u32>),
        reserved: (crate::ptr::GuestPtr<u32>), class: (crate::ptr::GuestPtr<u16>),
        cch_class: (crate::ptr::GuestPtr<u32>), time: (crate::ptr::GuestPtr<nt_types::abi::FileTime>),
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
    fn RegQueryInfoKeyW(
        key: (crate::handle::HKey), class: (crate::ptr::GuestPtr<u16>), cch_class: (crate::ptr::GuestPtr<u32>),
        reserved: (crate::ptr::GuestPtr<u32>), keys: (crate::ptr::GuestPtr<u32>), key_len: (crate::ptr::GuestPtr<u32>),
        class_len: (crate::ptr::GuestPtr<u32>), values: (crate::ptr::GuestPtr<u32>),
        value_len: (crate::ptr::GuestPtr<u32>), data_len: (crate::ptr::GuestPtr<u32>),
        descriptor: (crate::ptr::GuestPtr<u32>), time: (crate::ptr::GuestPtr<nt_types::abi::FileTime>),
    ) -> crate::handle::Win32;
    fn RegQueryValueExW(
        key: (crate::handle::HKey), name: (crate::ptr::GuestPtr<u16>), reserved: (crate::ptr::GuestPtr<u32>),
        kind: (crate::ptr::GuestPtr<u32>), data: (crate::ptr::GuestPtr<u8>), size: (crate::ptr::GuestPtr<u32>),
    ) -> crate::handle::Win32;
    fn RegSetKeyValueW(
        key: (crate::handle::HKey), sub: (crate::ptr::GuestPtr<u16>), name: (crate::ptr::GuestPtr<u16>), kind: u32,
        data: (crate::ptr::GuestPtr<u8>), size: u32,
    ) -> crate::handle::Win32;
    fn RegSetValueExW(
        key: (crate::handle::HKey), name: (crate::ptr::GuestPtr<u16>), reserved: u32, kind: u32,
        data: (crate::ptr::GuestPtr<u8>), size: u32,
    ) -> crate::handle::Win32;
    fn SetEvent(event: (crate::handle::Handle)) -> u32;
    fn SetFileInformationByHandle(
        file: (crate::handle::FileHandle), class: u32, info: (crate::ptr::GuestPtr<u64>), size: u32,
    ) -> u32;
    fn SetLastError(e: (crate::handle::Win32)) -> ();
    fn StrToIntW(text: (crate::ptr::GuestPtr<u16>)) -> i32;
    fn TlsAlloc() -> u32;
    fn TlsFree(index: u32) -> u32;
    fn TlsGetValue(index: u32) -> crate::ptr::GuestPtr<guest_common::com::IUnknown>;
    fn TlsSetValue(index: u32, object: (crate::ptr::GuestPtr<guest_common::com::IUnknown>)) -> u32;
    fn UnlockFileEx(
        file: (crate::handle::FileHandle), reserved: u32, len_low: u32, len_high: u32,
        place: (crate::ptr::GuestPtr<nt_types::abi::Overlapped>),
    ) -> u32;
    fn WaitForMultipleObjects(
        count: u32, handles: (crate::ptr::GuestPtr<crate::handle::Handle>), all: u32, ms: u32,
    ) -> u32;
    fn WideCharToMultiByte(
        cp: u32, flags: u32, src: (crate::ptr::GuestPtr<u16>), len: i32, dst: (crate::ptr::GuestPtr<u8>), room: i32,
        default: (crate::ptr::GuestPtr<u8>), used: (crate::ptr::GuestPtr<u32>),
    ) -> i32;
    fn WriteFile(
        file: (crate::handle::FileHandle), buf: (crate::ptr::GuestPtr<u8>), len: u32, done: (crate::ptr::GuestPtr<u32>),
        place: (crate::ptr::GuestPtr<nt_types::abi::Overlapped>),
    ) -> u32;
}

guest_common::process_heap!(RtlAllocateHeap, RtlFreeHeap);
// The block of CommandLineToArgvW, which the program frees (D682 item 1).
guest_common::local_mem!(LocalAlloc, LocalFree);
// The texts that the program frees with COM's function (D1324).
guest_common::co_task_mem!(crate::late::CoTaskMemAlloc, crate::late::CoTaskMemFree);
guest_common::srw_locks!(
    RtlAcquireSRWLockExclusive,
    RtlReleaseSRWLockExclusive,
    RtlAcquireSRWLockShared,
    RtlReleaseSRWLockShared
);
