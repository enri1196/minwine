//! What the cores import from ntdll.dll and kernelbase.dll
//! themselves (D1329): both DLLs that link this crate import them, through
//! the libraries guest-build generates from their `exports.def`.

use core::ffi::c_void;

use guest_common::ptr::{FnPtr, GuestPtr};

/// `INPUT_RECORD`, as its five words.
pub type InputRecord = [u32; 5];

/// The start routine of `CreateThread`.
pub type ThreadProc = FnPtr<extern "system" fn(GuestPtr<c_void>) -> u32>;

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn RtlAllocateHeap(heap: Ptr, flags: u32, size: Ptr) -> Ptr as wide;
    fn RtlFreeHeap(heap: Ptr, flags: u32, ptr: Ptr) -> u8;
    fn RtlReAllocateHeap(heap: Ptr, flags: u32, ptr: Ptr, size: Ptr) -> Ptr as wide;
    fn RtlSizeHeap(heap: (guest_common::handle::Handle), flags: u32, block: (guest_common::ptr::GuestPtr<u8>)) -> usize;
    fn RtlValidateHeap(heap: (guest_common::handle::Handle), flags: u32, block: (guest_common::ptr::GuestPtr<u8>)) -> u8;
    fn RtlInitializeCriticalSection(cs: (guest_common::ptr::GuestPtr<nt_types::abi::RtlCriticalSection>)) -> u32;
    fn RtlEnterCriticalSection(cs: (guest_common::ptr::GuestPtr<nt_types::abi::RtlCriticalSection>)) -> u32;
    fn RtlLeaveCriticalSection(cs: (guest_common::ptr::GuestPtr<nt_types::abi::RtlCriticalSection>)) -> u32;
}

guest_common::imports! { "minwine_kernelbase", raw_kernelbase;
    fn GetSystemTimeAsFileTime(time: (guest_common::ptr::GuestPtr<nt_types::abi::FileTime>)) -> ();
    fn GetLocalTime(time: (guest_common::ptr::GuestPtr<nt_types::abi::SystemTime>)) -> ();
    fn SetLocalTime(time: (guest_common::ptr::GuestPtr<nt_types::abi::SystemTime>)) -> u32;
    fn GetTimeZoneInformation(tzi: (guest_common::ptr::GuestPtr<nt_types::abi::TimeZoneInformation>)) -> u32;
    fn GetLastError() -> u32;
    fn WideCharToMultiByte(
        cp: u32,
        flags: u32,
        src: (guest_common::ptr::GuestPtr<u16>),
        n: i32,
        dst: (guest_common::ptr::GuestPtr<u8>),
        size: i32,
        default: (guest_common::ptr::GuestPtr<u8>),
        used: (guest_common::ptr::GuestPtr<i32>),
    ) -> i32;
    fn MultiByteToWideChar(
        cp: u32,
        flags: u32,
        src: (guest_common::ptr::GuestPtr<u8>),
        n: i32,
        dst: (guest_common::ptr::GuestPtr<u16>),
        size: i32,
    ) -> i32;
    fn SetLastError(code: u32) -> u32;
    fn FindFirstFileW(
        name: (guest_common::ptr::GuestPtr<u16>),
        data: (guest_common::ptr::GuestPtr<nt_types::abi::Win32FindDataW>),
    ) -> guest_common::handle::Handle;
    fn FindNextFileW(
        h: (guest_common::handle::Handle),
        data: (guest_common::ptr::GuestPtr<nt_types::abi::Win32FindDataW>),
    ) -> u32;
    fn FindClose(h: (guest_common::handle::Handle)) -> u32;
    fn GetCommandLineA() -> guest_common::ptr::GuestPtr<u8>;
    fn GetCommandLineW() -> guest_common::ptr::GuestPtr<u16>;
    fn GetModuleFileNameW(
        module: (guest_common::handle::HModule),
        buffer: (guest_common::ptr::GuestPtr<u16>),
        size: u32,
    ) -> u32;
    fn GetModuleHandleExW(
        flags: u32,
        name: (guest_common::ptr::GuestPtr<u16>),
        module: (guest_common::ptr::GuestPtr<guest_common::handle::HModule>),
    ) -> u32;
    fn FreeLibrary(module: (guest_common::handle::HModule)) -> u32;
    fn FreeLibraryAndExitThread(module: (guest_common::handle::HModule), code: u32) -> !;
    fn GetEnvironmentStringsW() -> guest_common::ptr::GuestPtr<u16>;
    fn FreeEnvironmentStringsW(block: (guest_common::ptr::GuestPtr<u16>)) -> u32;
    fn SetEnvironmentVariableA(
        name: (guest_common::ptr::GuestPtr<u8>),
        value: (guest_common::ptr::GuestPtr<u8>),
    ) -> u32;
    fn SetEnvironmentVariableW(
        name: (guest_common::ptr::GuestPtr<u16>),
        value: (guest_common::ptr::GuestPtr<u16>),
    ) -> u32;
    fn GetFileAttributesW(name: (guest_common::ptr::GuestPtr<u16>)) -> u32;
    fn CreateProcessW(
        app: (guest_common::ptr::GuestPtr<u16>),
        cmd: (guest_common::ptr::GuestPtr<u16>),
        pa: (guest_common::ptr::GuestPtr<nt_types::abi::SecurityAttributes>),
        ta: (guest_common::ptr::GuestPtr<nt_types::abi::SecurityAttributes>),
        inherit: u32,
        flags: u32,
        env: (guest_common::ptr::GuestPtr<u16>),
        cwd: (guest_common::ptr::GuestPtr<u16>),
        si: (guest_common::ptr::GuestPtr<nt_types::abi::StartupInfoW>),
        pi: (guest_common::ptr::GuestPtr<nt_types::abi::ProcessInformation>),
    ) -> u32;
    fn WaitForSingleObject(h: (guest_common::handle::Handle), ms: u32) -> u32;
    fn GetExitCodeProcess(h: (guest_common::handle::Handle), code: (guest_common::ptr::GuestPtr<u32>)) -> u32;
    fn CloseHandle(h: (guest_common::handle::Handle)) -> u32;
    fn GetProcessHeap() -> guest_common::handle::Handle;
    fn HeapWalk(
        heap: (guest_common::handle::Handle),
        entry: (guest_common::ptr::GuestPtr<nt_types::abi::ProcessHeapEntry>),
    ) -> u32;
    fn CreateThread(
        sa: (guest_common::ptr::GuestPtr<nt_types::abi::SecurityAttributes>),
        stack: usize,
        start: (crate::imports::ThreadProc),
        parameter: (guest_common::ptr::GuestPtr<core::ffi::c_void>),
        flags: u32,
        tid: (guest_common::ptr::GuestPtr<u32>),
    ) -> guest_common::handle::Handle;
    fn ResumeThread(h: (guest_common::handle::Handle)) -> u32;
    fn ExitThread(code: u32) -> !;
    fn CreateFileW(
        name: (guest_common::ptr::GuestPtr<u16>),
        access: u32,
        share: u32,
        sa: (guest_common::ptr::GuestPtr<nt_types::abi::SecurityAttributes>),
        disposition: u32,
        flags: u32,
        template: (guest_common::handle::Handle),
    ) -> guest_common::handle::Handle;
    fn GetConsoleCP() -> u32;
    fn GetConsoleMode(h: (guest_common::handle::Handle), mode: (guest_common::ptr::GuestPtr<u32>)) -> u32;
    fn GetCurrentDirectoryW(n: u32, buffer: (guest_common::ptr::GuestPtr<u16>)) -> u32;
    fn GetCurrentProcessId() -> u32;
    fn GetCurrentThreadId() -> u32;
    fn GetDiskFreeSpaceW(
        root: (guest_common::ptr::GuestPtr<u16>),
        spc: (guest_common::ptr::GuestPtr<u32>),
        bps: (guest_common::ptr::GuestPtr<u32>),
        free: (guest_common::ptr::GuestPtr<u32>),
        total: (guest_common::ptr::GuestPtr<u32>),
    ) -> u32;
    fn GetDriveTypeW(root: (guest_common::ptr::GuestPtr<u16>)) -> u32;
    fn GetFullPathNameW(
        name: (guest_common::ptr::GuestPtr<u16>),
        n: u32,
        buffer: (guest_common::ptr::GuestPtr<u16>),
        file_part: (guest_common::ptr::GuestPtr<guest_common::ptr::GuestPtr<u16>>),
    ) -> u32;
    fn GetNumberOfConsoleInputEvents(
        h: (guest_common::handle::Handle),
        n: (guest_common::ptr::GuestPtr<u32>),
    ) -> u32;
    fn GetTempPathW(n: u32, buffer: (guest_common::ptr::GuestPtr<u16>)) -> u32;
    fn PeekConsoleInputW(
        h: (guest_common::handle::Handle),
        records: (guest_common::ptr::GuestPtr<crate::imports::InputRecord>),
        n: u32,
        read: (guest_common::ptr::GuestPtr<u32>),
    ) -> u32;
    fn ReadConsoleA(
        h: (guest_common::handle::Handle),
        buffer: (guest_common::ptr::GuestPtr<u8>),
        n: u32,
        read: (guest_common::ptr::GuestPtr<u32>),
        control: (guest_common::ptr::GuestPtr<core::ffi::c_void>),
    ) -> u32;
    fn ReadConsoleInputW(
        h: (guest_common::handle::Handle),
        records: (guest_common::ptr::GuestPtr<crate::imports::InputRecord>),
        n: u32,
        read: (guest_common::ptr::GuestPtr<u32>),
    ) -> u32;
    fn ReadConsoleW(
        h: (guest_common::handle::Handle),
        buffer: (guest_common::ptr::GuestPtr<u16>),
        n: u32,
        read: (guest_common::ptr::GuestPtr<u32>),
        control: (guest_common::ptr::GuestPtr<core::ffi::c_void>),
    ) -> u32;
    fn SetConsoleMode(h: (guest_common::handle::Handle), mode: u32) -> u32;
    fn SetCurrentDirectoryW(name: (guest_common::ptr::GuestPtr<u16>)) -> u32;
    fn WriteConsoleW(
        h: (guest_common::handle::Handle),
        buffer: (guest_common::ptr::GuestPtr<u16>),
        n: u32,
        written: (guest_common::ptr::GuestPtr<u32>),
        reserved: (guest_common::ptr::GuestPtr<core::ffi::c_void>),
    ) -> u32;
}

// Scratch blocks of the process heap (D682 item 2).
guest_common::process_heap!(RtlAllocateHeap, RtlReAllocateHeap, RtlFreeHeap);
