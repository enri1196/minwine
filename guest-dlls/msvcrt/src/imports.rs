//! Functions imported from our ntdll.dll and kernelbase.dll, through the
//! import libraries guest-build generates from their `exports.def` (a
//! function missing there is a link error). msvcrt reaches the Win32 layer
//! through kernelbase, as ucrtbase does (D103).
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
            #[allow(clippy::too_many_arguments)]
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
    fn RtlInitializeCriticalSection(cs: u64) -> u32;
    fn RtlDeleteCriticalSection(cs: u64) -> u32;
    fn RtlEnterCriticalSection(cs: u64) -> u32;
    fn RtlLeaveCriticalSection(cs: u64) -> u32;
}

imports! { "minwine_kernelbase", raw_kernelbase;
    fn GetProcessHeap() -> u64;
    fn GetLastError() -> u32;
    fn SetLastError(code: u32) -> u32;
    fn FlsAlloc(callback: u64) -> u32;
    fn FlsFree(index: u32) -> u32;
    fn FlsGetValue(index: u32) -> u64;
    fn FlsSetValue(index: u32, value: u64) -> u32;
    fn GetStdHandle(which: u32) -> u64;
    fn WriteFile(h: u64, buffer: u64, n: u32, written: u64, ov: u64) -> u32;
    fn GetCommandLineA() -> u64;
    fn GetEnvironmentStringsW() -> u64;
    fn FreeEnvironmentStringsW(block: u64) -> u32;
    fn WideCharToMultiByte(cp: u32, flags: u32, src: u64, n: i32, dst: u64, size: i32, default: u64, used: u64) -> i32;
    fn ExitProcess(code: u32) -> u32;
}
