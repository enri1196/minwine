//! Functions imported from our ntdll.dll and kernelbase.dll, through the
//! import libraries guest-build generates from their `exports.def` (D505
//! item 1).
//!
//! Each import gets a safe wrapper of the same name: the arguments are
//! integers, handles and guest pointers. On a host `cargo check` there is
//! nothing to link, so the wrappers are compiled to a fail-fast there.

guest_common::imports! { "minwine_ntdll", raw_ntdll;
    fn RtlAllocateHeap(heap: Ptr, flags: u32, size: Ptr) -> Ptr as wide;
    fn RtlFreeHeap(heap: Ptr, flags: u32, block: Ptr) -> u32;
    fn RtlAcquireSRWLockShared(lock: Ptr) -> ();
    fn RtlReleaseSRWLockShared(lock: Ptr) -> ();
    fn RtlAcquireSRWLockExclusive(lock: Ptr) -> ();
    fn RtlReleaseSRWLockExclusive(lock: Ptr) -> ();
    fn RtlWaitOnAddress(
        address: (crate::ptr::GuestPtr<u32>),
        compare: (crate::ptr::GuestPtr<u32>),
        size: Ptr,
        timeout: (crate::ptr::GuestPtr<i64>),
    ) -> u32;
    fn RtlWakeAddressAll(address: (crate::ptr::GuestPtr<u32>)) -> ();
    fn RtlGetInterruptTimePrecise(counter: (crate::ptr::GuestPtr<i64>)) -> u64;
    fn NtSetTimerResolution(desired: u32, set: u8, current: (crate::ptr::GuestPtr<u32>)) -> u32;
}

guest_common::imports! { "minwine_kernelbase", raw_kernelbase;
    fn CreateThread(
        attributes: Ptr, stack: Ptr, start: Ptr, param: Ptr, flags: u32, tid: (crate::ptr::GuestPtr<u32>),
    ) -> SPtr as wide_s;
    fn ResumeThread(thread: (crate::Handle)) -> u32;
    fn SetThreadPriority(thread: (crate::Handle), priority: i32) -> u32;
    fn GetCurrentThreadId() -> u32;
    fn GetModuleHandleExW(flags: u32, name: Ptr, out: (crate::ptr::GuestPtr<crate::handle::HModule>)) -> u32;
    fn LoadLibraryW(name: (crate::ptr::GuestPtr<u16>)) -> Ptr as wide;
    fn GetProcAddress(module: (crate::handle::HModule), name: (crate::ptr::GuestPtr<u8>)) -> Ptr as wide;
    fn CreateEventW(attributes: Ptr, manual: u32, initial: u32, name: Ptr) -> SPtr as wide_s;
    fn CreateWaitableTimerExW(attributes: Ptr, name: Ptr, flags: u32, access: u32) -> SPtr as wide_s;
    fn SetWaitableTimer(
        timer: (crate::Handle), due: (crate::ptr::GuestPtr<i64>), period: i32, routine: Ptr, arg: Ptr, resume: u32,
    ) -> u32;
    fn WaitForSingleObject(handle: (crate::Handle), ms: u32) -> u32;
    fn WaitForMultipleObjects(count: u32, handles: (crate::ptr::GuestPtr<crate::Handle>), all: u32, ms: u32) -> u32;
    fn SetEvent(event: (crate::Handle)) -> u32;
    fn PulseEvent(event: (crate::Handle)) -> u32;
    fn CloseHandle(handle: (crate::Handle)) -> u32;
    fn Sleep(ms: u32) -> ();
    fn ResetEvent(event: (crate::Handle)) -> u32;
    fn MultiByteToWideChar(
        page: u32, flags: u32, src: (crate::ptr::GuestPtr<u8>), n: i32, dst: (crate::ptr::GuestPtr<u16>), units: i32,
    ) -> i32;
    fn SearchPathW(
        path: (crate::ptr::GuestPtr<u16>), name: (crate::ptr::GuestPtr<u16>), ext: (crate::ptr::GuestPtr<u16>),
        units: u32, buffer: (crate::ptr::GuestPtr<u16>), part: (crate::ptr::GuestPtr<crate::ptr::GuestPtr<u16>>),
    ) -> u32;
    fn CreateFileW(
        name: (crate::ptr::GuestPtr<u16>), access: u32, share: u32, attributes: Ptr, disposition: u32, flags: u32,
        template: (crate::Handle),
    ) -> SPtr as wide_s;
    fn GetFileSizeEx(file: (crate::Handle), size: (crate::ptr::GuestPtr<u64>)) -> u32;
    fn ReadFile(
        file: (crate::Handle), buffer: (crate::ptr::GuestPtr<u8>), n: u32, read: (crate::ptr::GuestPtr<u32>),
        overlapped: Ptr,
    ) -> u32;
    fn GetModuleFileNameW(module: (crate::handle::HModule), buffer: (crate::ptr::GuestPtr<u16>), units: u32) -> u32;
    fn FindResourceW(
        module: (crate::handle::HModule), name: (crate::ptr::GuestPtr<u16>), kind: (crate::ptr::GuestPtr<u16>),
    ) -> Ptr as wide;
    fn LoadResource(module: (crate::handle::HModule), info: (crate::handle::HResource)) -> Ptr as wide;
    fn LockResource(data: (crate::handle::HGlobal)) -> Ptr as wide;
    fn SizeofResource(module: (crate::handle::HModule), info: (crate::handle::HResource)) -> u32;
    fn RegOpenKeyExW(
        key: (crate::Handle), sub: (crate::ptr::GuestPtr<u16>), options: u32, access: u32,
        out: (crate::ptr::GuestPtr<crate::Handle>),
    ) -> u32;
    fn RegQueryValueExW(
        key: (crate::Handle), name: (crate::ptr::GuestPtr<u16>), reserved: Ptr, kind: (crate::ptr::GuestPtr<u32>),
        data: (crate::ptr::GuestPtr<u8>), size: (crate::ptr::GuestPtr<u32>),
    ) -> u32;
    fn RegCloseKey(key: (crate::Handle)) -> u32;
    fn ExpandEnvironmentStringsW(
        src: (crate::ptr::GuestPtr<u16>), dst: (crate::ptr::GuestPtr<u16>), units: u32,
    ) -> u32;
    fn WideCharToMultiByte(
        page: u32, flags: u32, src: (crate::ptr::GuestPtr<u16>), n: i32, dst: (crate::ptr::GuestPtr<u8>), bytes: i32,
        default: (crate::ptr::GuestPtr<u8>), used: (crate::ptr::GuestPtr<u32>),
    ) -> i32;
    fn WriteFile(
        file: (crate::Handle), buffer: (crate::ptr::GuestPtr<u8>), n: u32, written: (crate::ptr::GuestPtr<u32>),
        overlapped: Ptr,
    ) -> u32;
    fn SetFilePointer(file: (crate::Handle), distance: i32, high: (crate::ptr::GuestPtr<i32>), method: u32) -> u32;
    fn DeleteFileW(name: (crate::ptr::GuestPtr<u16>)) -> u32;
    fn MoveFileW(old: (crate::ptr::GuestPtr<u16>), new: (crate::ptr::GuestPtr<u16>)) -> u32;
    fn GetFileAttributesW(name: (crate::ptr::GuestPtr<u16>)) -> u32;
    fn GetFullPathNameW(
        name: (crate::ptr::GuestPtr<u16>), units: u32, buffer: (crate::ptr::GuestPtr<u16>),
        part: (crate::ptr::GuestPtr<crate::ptr::GuestPtr<u16>>),
    ) -> u32;
    fn GetTempPathW(units: u32, buffer: (crate::ptr::GuestPtr<u16>)) -> u32;
    fn GetTempFileNameW(
        path: (crate::ptr::GuestPtr<u16>), prefix: (crate::ptr::GuestPtr<u16>), unique: u32,
        buffer: (crate::ptr::GuestPtr<u16>),
    ) -> u32;
    fn GlobalAlloc(flags: u32, bytes: Ptr) -> Ptr as wide;
    fn GlobalReAlloc(block: Ptr, bytes: Ptr, flags: u32) -> Ptr as wide;
    fn GlobalFree(block: Ptr) -> Ptr as wide;
    fn GlobalHandle(address: (crate::ptr::GuestPtr<u8>)) -> Ptr as wide;
    fn GlobalLock(block: (crate::handle::HGlobal)) -> Ptr as wide;
    fn GlobalUnlock(block: (crate::handle::HGlobal)) -> u32;
}

guest_common::process_heap!(RtlAllocateHeap, RtlFreeHeap);
guest_common::global_mem!(GlobalAlloc, GlobalReAlloc, GlobalFree);
guest_common::srw_locks!(
    RtlAcquireSRWLockExclusive,
    RtlReleaseSRWLockExclusive,
    RtlAcquireSRWLockShared,
    RtlReleaseSRWLockShared
);
