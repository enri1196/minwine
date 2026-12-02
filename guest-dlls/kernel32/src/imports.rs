//! Functions imported from our kernelbase.dll, through the import library
//! guest-build generates from its `exports.def` (the pattern of user32's
//! imports). On a host `cargo check` there is nothing to link, so the
//! wrappers are compiled to a fail-fast there.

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
    fn NtFsControlFile(
        file: u64,
        event: u64,
        apc: u64,
        context: u64,
        iosb: u64,
        code: u32,
        input: u64,
        input_length: u32,
        output: u64,
        output_length: u32,
    ) -> u32;
    fn RtlNtStatusToDosError(status: u32) -> u32;
}

imports! { "minwine_kernelbase", raw_kernelbase;
    fn CreateWaitableTimerExW(sa: u64, name: u64, flags: u32, access: u32) -> u64;
    fn OpenWaitableTimerW(access: u32, inherit: u32, name: u64) -> u64;
    fn MultiByteToWideChar(cp: u32, flags: u32, src: u64, len: i32, dst: u64, dstlen: i32) -> i32;
    fn GetProcessHeap() -> u64;
    fn HeapAlloc(heap: u64, flags: u32, size: u64) -> u64;
    fn HeapFree(heap: u64, flags: u32, ptr: u64) -> u32;
    fn SetLastError(e: u32) -> ();
    fn EnumUILanguagesW(proc_: u64, flags: u32, lparam: u64) -> u32;
    fn EnumLanguageGroupLocalesW(proc_: u64, group: u32, flags: u32, lparam: u64) -> u32;
    fn FindResourceExW(module: u64, kind: u64, name: u64, lang: u16) -> u64;
    fn LoadResource(module: u64, res: u64) -> u64;
    fn SizeofResource(module: u64, res: u64) -> u32;
}
