//! Functions imported from our ntdll.dll and kernelbase.dll, through the
//! import libraries guest-build generates from their `exports.def` (a
//! function missing there is a link error). ucrtbase reaches the Win32
//! layer through kernelbase, as Windows' ucrtbase does through the
//! `api-ms-win-core-*` sets (D103).
//!
//! Each import gets a safe wrapper of the same name, whose arguments say what
//! they point at (D1463). Those the functions shared with msvcrt.dll need too
//! are `crt_text`'s. On a host `cargo check` there is nothing to link, so the
//! wrappers are compiled to a fail-fast there.

pub use crt_text::imports::{
    GetCommandLineA, GetCommandLineW, GetFileAttributesW, GetFileType, GetLastError, GetLocalTime, GetLogicalDrives,
    GetProcessHeap, GetStartupInfoW, GetStdHandle, HeapBlock, MultiByteToWideChar, ProcessHeap,
    RtlInitializeCriticalSection, RtlLeaveCriticalSection, RtlSizeHeap, SetLastError,
};

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn RtlRaiseException(record: (guest_common::ptr::GuestPtr<nt_types::abi::ExceptionRecord>)) -> ();
    fn RtlAllocateHeap(heap: (guest_common::handle::Handle), flags: u32, size: usize) -> guest_common::ptr::GuestPtr<u8>;
    fn RtlFreeHeap(heap: (guest_common::handle::Handle), flags: u32, block: (guest_common::ptr::GuestPtr<u8>)) -> u8;
    fn RtlReAllocateHeap(heap: (guest_common::handle::Handle), flags: u32, block: (guest_common::ptr::GuestPtr<u8>), size: usize) -> guest_common::ptr::GuestPtr<u8>;
    fn RtlInterlockedFlushSList(list: (guest_common::ptr::GuestPtr<guest_common::typeinfo::NameList>)) -> guest_common::ptr::GuestPtr<guest_common::typeinfo::NameNode>;
    fn RtlInterlockedPushEntrySList(
        list: (guest_common::ptr::GuestPtr<guest_common::typeinfo::NameList>),
        node: (guest_common::ptr::GuestPtr<guest_common::typeinfo::NameNode>),
    ) -> guest_common::ptr::GuestPtr<guest_common::typeinfo::NameNode>;
}

// D913: ucrtbase's own C++ exception functions unwind with these.
#[cfg(not(target_arch = "x86"))]
guest_common::imports! { "minwine_ntdll", raw_ntdll64;
    fn RtlUnwindEx(
        frame: (guest_common::ptr::GuestPtr<vcruntime_eh::StackFrame>),
        target_ip: (guest_common::ptr::GuestPtr<vcruntime_eh::Code>),
        record: (guest_common::ptr::GuestPtr<nt_types::abi::ExceptionRecord>),
        return_value: u64,
        context: (guest_common::ptr::GuestPtr<vcruntime_eh::Context>),
        history: (guest_common::ptr::GuestPtr<vcruntime_eh::UnwindHistoryTable>),
    ) -> ();
    fn RtlPcToFileHeader(
        address: (guest_common::ptr::GuestPtr<core::ffi::c_void>),
        base: (guest_common::ptr::GuestPtr<guest_common::handle::HModule>),
    ) -> guest_common::handle::HModule;
}
#[cfg(target_arch = "x86")]
guest_common::imports! { "minwine_ntdll", raw_ntdll32;
    fn RtlUnwind(
        frame: (guest_common::ptr::GuestPtr<vcruntime_eh::eh32::Registration>),
        target_ip: (guest_common::ptr::GuestPtr<vcruntime_eh::Code>),
        record: (guest_common::ptr::GuestPtr<nt_types::abi::ExceptionRecord>),
        return_value: u32,
    ) -> ();
}

guest_common::imports! { "minwine_kernelbase", raw_kernelbase;
    fn ExitProcess(code: u32) -> !;
    fn FlsAlloc(callback: (guest_common::ptr::FnPtr<crate::errno::FreeBlock>)) -> u32;
    fn FlsFree(index: u32) -> u32;
    fn FlsGetValue(index: u32) -> guest_common::ptr::GuestPtr<crate::errno::Ptd>;
    fn FlsSetValue(index: u32, value: (guest_common::ptr::GuestPtr<crate::errno::Ptd>)) -> u32;
    fn GetSystemTimeAsFileTime(time: (guest_common::ptr::GuestPtr<nt_types::abi::FileTime>)) -> ();
    fn QueryPerformanceCounter(counter: (guest_common::ptr::GuestPtr<i64>)) -> u32;
    fn QueryPerformanceFrequency(frequency: (guest_common::ptr::GuestPtr<i64>)) -> u32;
    fn Sleep(ms: u32) -> ();
    fn SetErrorMode(mode: u32) -> u32;
    fn GetCurrentProcessId() -> u32;
    fn GetCurrentThreadId() -> u32;
    fn GetACP() -> u32;
    fn GetOEMCP() -> u32;
    fn LoadLibraryA(name: (guest_common::ptr::GuestPtr<u8>)) -> guest_common::handle::HModule;
    fn FreeLibrary(module: (guest_common::handle::HModule)) -> u32;
    fn GetProcAddress(
        module: (guest_common::handle::HModule),
        name: (guest_common::ptr::GuestPtr<u8>),
    ) -> guest_common::ptr::FnPtr<crate::process::LibraryFunction>;
}
