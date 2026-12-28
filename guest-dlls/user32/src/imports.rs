//! Functions imported from our ntdll.dll and kernelbase.dll, through the
//! import libraries guest-build generates from their `exports.def`.
//!
//! Each import gets a safe wrapper of the same name. On a host `cargo check`
//! there is nothing to link, so the wrappers are compiled to a fail-fast there.

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn RtlAllocateHeap(heap: Ptr, flags: u32, size: Ptr) -> Ptr as wide; // raw-address: guest-common's process_heap! passes numbers
    fn RtlFreeHeap(heap: Ptr, flags: u32, ptr: Ptr) -> u8; // raw-address: guest-common's process_heap! passes numbers
    fn RtlNtStatusToDosError(status: u32) -> u32;
    fn NtTestAlert() -> u32;
    fn RtlAcquireSRWLockExclusive(lock: Ptr) -> ();
    fn RtlReleaseSRWLockExclusive(lock: Ptr) -> ();
    fn NtTerminateProcess(process: (crate::handle::Handle), status: u32) -> u32;
    fn NtQueryVirtualMemory(
        process: (crate::handle::Handle), at: (crate::ptr::GuestPtr<u8>), class: u32,
        out: (crate::ptr::GuestPtr<u8>), length: Ptr, need: (crate::ptr::GuestPtr<nt_types::Ptr>),
    ) -> u32;
}

#[cfg(not(target_arch = "x86"))]
guest_common::imports! { "minwine_ntdll", raw_ntdll_x64;
    fn RtlUnwindEx(frame: Ptr, ip: Ptr, record: Ptr, value: Ptr, context: Ptr, history: Ptr) -> ();
}

// x86 has no RtlUnwindEx (D1131).
#[cfg(target_arch = "x86")]
guest_common::imports! { "minwine_ntdll", raw_ntdll_x86;
    fn RtlUnwind(frame: Ptr, ip: Ptr, record: Ptr, value: Ptr) -> ();
}

guest_common::imports! { "minwine_kernelbase", raw_kernelbase;
    fn GetProcessHeap() -> Ptr as wide;
    fn GetStartupInfoW(info: (crate::ptr::GuestPtr<nt_types::abi::StartupInfoW>)) -> ();
    fn OpenProcess(access: u32, inherit: u32, pid: u32) -> crate::handle::Handle;
    fn OpenThread(access: u32, inherit: u32, tid: u32) -> crate::handle::Handle;
    fn GetProcessId(process: (crate::handle::Handle)) -> u32;
    fn CloseHandle(h: (crate::handle::Handle)) -> u32;
    fn CreateFileMappingW(
        file: (crate::handle::Handle), sa: (crate::ptr::GuestPtr<nt_types::abi::SecurityAttributes>), protect: u32,
        hi: u32, lo: u32, name: (crate::ptr::GuestPtr<u16>),
    ) -> crate::handle::Handle;
    fn MapViewOfFile(
        section: (crate::handle::Handle), access: u32, hi: u32, lo: u32, size: Ptr,
    ) -> crate::ptr::GuestPtr<u32>;
    fn UnmapViewOfFile(address: (crate::ptr::GuestPtr<u32>)) -> u32;
    fn TerminateProcess(process: (crate::handle::Handle), code: u32) -> u32;
    fn GetCurrentProcessId() -> u32;
    fn GetCurrentThreadId() -> u32;
    fn GetTickCount() -> u32;
    fn GetSystemTimePreciseAsFileTime(time: (crate::ptr::GuestPtr<nt_types::abi::FileTime>)) -> ();
    fn GetCPInfo(cp: u32, info: (crate::ptr::GuestPtr<nt_types::abi::CpInfo>)) -> u32;
    fn GetModuleHandleW(name: (crate::ptr::GuestPtr<u16>)) -> crate::handle::HModule;
    fn GetProcAddress(module: (crate::handle::HModule), name: (crate::ptr::GuestPtr<u8>)) -> crate::ptr::GuestPtr<u8>;
    fn GetModuleFileNameW(module: (crate::handle::HModule), out: (crate::ptr::GuestPtr<u16>), size: u32) -> u32;
    fn GlobalAlloc(flags: u32, size: Ptr) -> Ptr as wide; // raw-address: guest-common's global_mem! passes numbers
    fn GlobalFree(h: Ptr) -> Ptr as wide; // raw-address: guest-common's global_mem! passes numbers
    fn GlobalLock(h: (crate::handle::HGlobal)) -> crate::ptr::GuestPtr<u8>;
    fn GlobalUnlock(h: (crate::handle::HGlobal)) -> u32;
    fn GlobalSize(h: (crate::handle::HGlobal)) -> Ptr as wide;
    fn MultiByteToWideChar(
        cp: u32, flags: u32, a: (crate::ptr::GuestPtr<u8>), an: i32, w: (crate::ptr::GuestPtr<u16>), wn: i32,
    ) -> i32;
    fn WideCharToMultiByte(
        cp: u32, flags: u32, w: (crate::ptr::GuestPtr<u16>), wn: i32, a: (crate::ptr::GuestPtr<u8>), an: i32,
        default: (crate::ptr::GuestPtr<u8>), used: (crate::ptr::GuestPtr<u32>),
    ) -> i32;
}

// user32.dll's ProcessHeap, SecretHeap and HeapBlock over ntdll's heap, and its owner
// for the global blocks it hands out or takes back (D682 items 1 and 2).
guest_common::process_heap!(RtlAllocateHeap, RtlFreeHeap);
guest_common::global_mem!(GlobalAlloc, GlobalFree);
