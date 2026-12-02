//! Functions imported from our ntdll.dll and kernelbase.dll, through the
//! import libraries guest-build generates from their `exports.def`.
//!
//! Each import gets a safe wrapper of the same name: the arguments are
//! integers and guest pointers (numbers). On a host `cargo check` there is
//! nothing to link, so the wrappers are compiled to a fail-fast there.

macro_rules! imports {
    ($lib:literal, $raw:ident; $( fn $name:ident($($arg:ident: $ty:ty),* $(,)?) -> $ret:ty; )*) => {
        #[cfg(windows)]
        mod $raw {
            #[link(name = $lib, kind = "dylib")]
            unsafe extern "system" {
                $( pub fn $name($($arg: $ty),*) -> $ret; )*
            }
        }
        $(
            #[allow(clippy::too_many_arguments, dead_code)]
            pub fn $name($($arg: $ty),*) -> $ret {
                #[cfg(windows)]
                {
                    // SAFETY: an export of our own DLL with this exact
                    // signature (see its source); every argument is a
                    // plain integer or a guest pointer passed through.
                    unsafe { $raw::$name($($arg),*) }
                }
                #[cfg(not(windows))]
                {
                    let _ = ($($arg,)*);
                    guest_common::rt::fail_fast(nt_types::NtStatus::NOT_IMPLEMENTED)
                }
            }
        )*
    };
}

imports! { "minwine_ntdll", raw_ntdll;
    fn RtlAllocateHeap(heap: u64, flags: u32, size: u64) -> u64;
    fn RtlFreeHeap(heap: u64, flags: u32, ptr: u64) -> u8;
    fn RtlReAllocateHeap(heap: u64, flags: u32, ptr: u64, size: u64) -> u64;
    fn RtlSizeHeap(heap: u64, flags: u32, ptr: u64) -> u64;
    fn RtlValidateHeap(heap: u64, flags: u32, ptr: u64) -> u8;
    fn RtlAcquireSRWLockExclusive(lock: u64) -> ();
    fn RtlReleaseSRWLockExclusive(lock: u64) -> ();
    fn RtlUnwindEx(frame: u64, ip: u64, record: u64, value: u64, context: u64, history: u64) -> ();
}

imports! { "minwine_kernelbase", raw_kernelbase;
    fn GetProcessHeap() -> u64;
    fn GetLastError() -> u32;
    fn SetLastError(e: u32) -> ();
    fn TlsAlloc() -> u32;
    fn TlsGetValue(i: u32) -> u64;
    fn TlsSetValue(i: u32, v: u64) -> u32;
    fn GetCurrentThreadId() -> u32;
    fn GetCurrentProcessId() -> u32;
    fn CreateThread(sa: u64, stack: u64, start: u64, param: u64, flags: u32, tid: u64) -> u64;
    fn CreateEventW(sa: u64, manual: u32, initial: u32, name: u64) -> u64;
    fn SetEvent(h: u64) -> u32;
    fn ResetEvent(h: u64) -> u32;
    fn CloseHandle(h: u64) -> u32;
    fn WaitForSingleObject(h: u64, ms: u32) -> u32;
    fn WaitForMultipleObjectsEx(count: u32, handles: u64, all: u32, ms: u32, alertable: u32) -> u32;
    fn Sleep(ms: u32) -> ();
    fn GetTickCount64() -> u64;
    fn LoadLibraryExW(name: u64, file: u64, flags: u32) -> u64;
    fn GetProcAddress(module: u64, name: u64) -> u64;
    fn GetModuleHandleW(name: u64) -> u64;
    fn FreeLibrary(module: u64) -> u32;
    fn RegOpenKeyExW(key: u64, sub: u64, options: u32, sam: u32, out: u64) -> u32;
    fn RegQueryValueExW(key: u64, name: u64, reserved: u64, ty: u64, data: u64, size: u64) -> u32;
    fn RegCloseKey(key: u64) -> u32;
    fn ExpandEnvironmentStringsW(src: u64, dst: u64, size: u32) -> u32;
    fn FindActCtxSectionGuid(flags: u32, ext: u64, section: u32, guid: u64, data: u64) -> u32;
    fn FindActCtxSectionStringW(flags: u32, ext: u64, section: u32, key: u64, data: u64) -> u32;
    fn RaiseFailFastException(record: u64, context: u64, flags: u32) -> ();
    fn GlobalAlloc(flags: u32, size: u64) -> u64;
    fn GlobalReAlloc(h: u64, size: u64, flags: u32) -> u64;
    fn GlobalSize(h: u64) -> u64;
    fn GlobalLock(h: u64) -> u64;
    fn GlobalUnlock(h: u64) -> u32;
    fn GlobalFree(h: u64) -> u64;
}

guest_common::process_heap!(RtlAllocateHeap, RtlFreeHeap);
guest_common::global_mem!(GlobalAlloc, GlobalReAlloc, GlobalFree);
