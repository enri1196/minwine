//! Functions imported from our ntdll.dll and kernelbase.dll, through the
//! import libraries guest-build generates from their `exports.def` (a
//! function missing there is a link error). msvcrt reaches the Win32 layer
//! through kernelbase, as ucrtbase does (D103).
//!
//! Each import gets a safe wrapper of the same name, whose arguments say what
//! they point at (D1464). Those the functions shared with ucrtbase.dll need too
//! are `crt_text`'s. On a host `cargo check` there is nothing to link, so the
//! wrappers are compiled to a fail-fast there.

pub use crt_text::imports::{
    GetCommandLineA, GetCommandLineW, GetCurrentProcessId, GetFileAttributesW, GetFileType, GetLastError, GetLocalTime,
    GetProcessHeap, GetStartupInfoW, GetStdHandle, HeapBlock, MultiByteToWideChar, ProcessHeap,
    RtlEnterCriticalSection, RtlInitializeCriticalSection, RtlLeaveCriticalSection, SetLastError, Sleep, WriteFile,
};

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn RtlAllocateHeap(heap: (guest_common::handle::Handle), flags: u32, size: usize) -> guest_common::ptr::GuestPtr<u8>;
    fn RtlFreeHeap(heap: (guest_common::handle::Handle), flags: u32, block: (guest_common::ptr::GuestPtr<u8>)) -> u8;
    fn RtlReAllocateHeap(heap: (guest_common::handle::Handle), flags: u32, block: (guest_common::ptr::GuestPtr<u8>), size: usize) -> guest_common::ptr::GuestPtr<u8>;
    fn RtlDeleteCriticalSection(cs: (guest_common::ptr::GuestPtr<nt_types::abi::RtlCriticalSection>)) -> u32;
    fn RtlRaiseException(record: (guest_common::ptr::GuestPtr<nt_types::abi::ExceptionRecord>)) -> ();
}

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
    fn HeapCompact(heap: (guest_common::handle::Handle), flags: u32) -> usize;
    fn FlsAlloc(callback: (guest_common::ptr::FnPtr<crate::errno::FreeBlock>)) -> u32;
    fn FlsFree(index: u32) -> u32;
    fn FlsGetValue(index: u32) -> guest_common::ptr::GuestPtr<crate::errno::Ptd>;
    fn FlsSetValue(index: u32, value: (guest_common::ptr::GuestPtr<crate::errno::Ptd>)) -> u32;
    fn GetVersionExW(info: (guest_common::ptr::GuestPtr<nt_types::abi::OsVersionInfoExW>)) -> u32;
    fn GetEnvironmentVariableW(
        name: (guest_common::ptr::GuestPtr<u16>),
        value: (guest_common::ptr::GuestPtr<u16>),
        n: u32,
    ) -> u32;
    fn ExitProcess(code: u32) -> !;
    fn GetACP() -> u32;
    fn GetOEMCP() -> u32;
    fn LCMapStringW(
        lcid: u32,
        flags: u32,
        src: (guest_common::ptr::GuestPtr<u16>),
        n: i32,
        dst: (guest_common::ptr::GuestPtr<u16>),
        size: i32,
    ) -> i32;
    fn LCMapStringEx(
        name: (guest_common::ptr::GuestPtr<u16>),
        flags: u32,
        src: (guest_common::ptr::GuestPtr<u16>),
        n: i32,
        dst: (guest_common::ptr::GuestPtr<u16>),
        size: i32,
        version: (guest_common::ptr::GuestPtr<core::ffi::c_void>),
        reserved: (guest_common::ptr::GuestPtr<core::ffi::c_void>),
        sort: isize,
    ) -> i32;
    fn RaiseException(code: u32, flags: u32, n: u32, args: (guest_common::ptr::GuestPtr<usize>)) -> ();
    fn QueryPerformanceCounter(counter: (guest_common::ptr::GuestPtr<i64>)) -> u32;
    fn QueryPerformanceFrequency(frequency: (guest_common::ptr::GuestPtr<i64>)) -> u32;
}
