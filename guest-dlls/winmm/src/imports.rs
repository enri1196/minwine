//! Functions imported from our ntdll.dll and kernelbase.dll, through the
//! import libraries guest-build generates from their `exports.def` (D505
//! item 1).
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
            #[allow(clippy::too_many_arguments, dead_code, clippy::unused_unit)]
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
    fn RtlFreeHeap(heap: u64, flags: u32, block: u64) -> u32;
    fn RtlAcquireSRWLockExclusive(lock: u64) -> ();
    fn RtlReleaseSRWLockExclusive(lock: u64) -> ();
    fn RtlWaitOnAddress(address: u64, compare: u64, size: u64, timeout: u64) -> u32;
    fn RtlWakeAddressAll(address: u64) -> ();
    fn RtlGetInterruptTimePrecise(counter: u64) -> u64;
    fn NtSetTimerResolution(desired: u32, set: u8, current: u64) -> u32;
}

imports! { "minwine_kernelbase", raw_kernelbase;
    fn CreateThread(attributes: u64, stack: u64, start: u64, param: u64, flags: u32, tid: u64) -> u64;
    fn ResumeThread(thread: u64) -> u32;
    fn SetThreadPriority(thread: u64, priority: i32) -> u32;
    fn GetCurrentThreadId() -> u32;
    fn GetModuleHandleExW(flags: u32, name: u64, out: u64) -> u32;
    fn LoadLibraryW(name: u64) -> u64;
    fn GetProcAddress(module: u64, name: u64) -> u64;
    fn CreateEventW(attributes: u64, manual: u32, initial: u32, name: u64) -> u64;
    fn CreateWaitableTimerExW(attributes: u64, name: u64, flags: u32, access: u32) -> u64;
    fn SetWaitableTimer(timer: u64, due: u64, period: i32, routine: u64, arg: u64, resume: u32) -> u32;
    fn WaitForSingleObject(handle: u64, ms: u32) -> u32;
    fn WaitForMultipleObjects(count: u32, handles: u64, all: u32, ms: u32) -> u32;
    fn SetEvent(handle: u64) -> u32;
    fn PulseEvent(handle: u64) -> u32;
    fn CloseHandle(handle: u64) -> u32;
    fn Sleep(ms: u32) -> ();
    fn ResetEvent(handle: u64) -> u32;
    fn MultiByteToWideChar(page: u32, flags: u32, src: u64, n: i32, dst: u64, units: i32) -> i32;
    fn SearchPathW(path: u64, name: u64, ext: u64, units: u32, buffer: u64, part: u64) -> u32;
    fn CreateFileW(name: u64, access: u32, share: u32, attributes: u64, disposition: u32, flags: u32, template: u64) -> u64;
    fn GetFileSizeEx(file: u64, size: u64) -> u32;
    fn ReadFile(file: u64, buffer: u64, n: u32, read: u64, overlapped: u64) -> u32;
    fn GetModuleFileNameW(module: u64, buffer: u64, units: u32) -> u32;
    fn FindResourceW(module: u64, name: u64, kind: u64) -> u64;
    fn LoadResource(module: u64, info: u64) -> u64;
    fn LockResource(data: u64) -> u64;
    fn SizeofResource(module: u64, info: u64) -> u32;
    fn RegOpenKeyExW(key: u64, sub: u64, options: u32, access: u32, out: u64) -> u32;
    fn RegQueryValueExW(key: u64, name: u64, reserved: u64, kind: u64, data: u64, size: u64) -> u32;
    fn RegCloseKey(key: u64) -> u32;
    fn ExpandEnvironmentStringsW(src: u64, dst: u64, units: u32) -> u32;
}

guest_common::process_heap!(RtlAllocateHeap, RtlFreeHeap);
