//! Functions imported from our ntdll.dll, kernelbase.dll and combase.dll,
//! through the import libraries guest-build generates from their
//! `exports.def` (D479).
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
    fn RtlFreeHeap(heap: u64, flags: u32, ptr: u64) -> u8;
    fn RtlAcquireSRWLockShared(lock: u64) -> ();
    fn RtlReleaseSRWLockShared(lock: u64) -> ();
    fn RtlAcquireSRWLockExclusive(lock: u64) -> ();
    fn RtlReleaseSRWLockExclusive(lock: u64) -> ();
}

imports! { "minwine_kernelbase", raw_kernelbase;
    fn CreateThread(attributes: u64, stack: u64, start: u64, param: u64, flags: u32, tid: u64) -> u64;
    fn CreateEventW(attributes: u64, manual: u32, initial: u32, name: u64) -> u64;
    fn WaitForSingleObject(handle: u64, ms: u32) -> u32;
    fn GetModuleHandleExW(flags: u32, name: u64, out: u64) -> u32;
    fn CloseHandle(handle: u64) -> u32;
    fn SetEvent(handle: u64) -> u32;
    fn GetModuleFileNameW(module: u64, buffer: u64, size: u32) -> u32;
    fn GetCurrentProcessId() -> u32;
}

imports! { "minwine_combase", raw_combase;
    fn CoTaskMemAlloc(size: u64) -> u64;
    fn CoTaskMemFree(ptr: u64) -> ();
    fn CoCreateFreeThreadedMarshaler(outer: u64, out: u64) -> u32;
    fn CoInitializeEx(reserved: u64, coinit: u32) -> u32;
    fn CoUninitialize() -> ();
    fn minwine_com_internal_thread() -> ();
    fn CoCreateGuid(guid: u64) -> u32;
}

guest_common::process_heap!(RtlAllocateHeap, RtlFreeHeap);
guest_common::co_task_mem!(CoTaskMemAlloc, CoTaskMemFree);
