//! Functions imported from our ntdll.dll, through the import library
//! guest-build generates from its `exports.def`. bcrypt.dll imports nothing
//! else (D569 item 1).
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
    fn RtlRaiseStatus(status: u32) -> ();
    fn NtOpenFile(handle: u64, access: u32, oa: u64, iosb: u64, share: u32, options: u32) -> u32;
    fn NtClose(handle: u64) -> u32;
    fn NtYieldExecution() -> u32;
    fn NtDeviceIoControlFile(
        file: u64,
        event: u64,
        apc_routine: u64,
        apc_context: u64,
        iosb: u64,
        code: u32,
        input: u64,
        input_length: u32,
        output: u64,
        output_length: u32,
    ) -> u32;
    fn NtOpenKey(key: u64, access: u32, oa: u64) -> u32;
    fn NtQueryValueKey(key: u64, name: u64, class: u32, info: u64, length: u32, result: u64) -> u32;
    fn NtCreateKey(key: u64, access: u32, oa: u64, title_index: u32, class: u64, options: u32, disposition: u64) -> u32;
    fn NtEnumerateKey(key: u64, index: u32, class: u32, info: u64, length: u32, result: u64) -> u32;
    fn NtSetValueKey(key: u64, name: u64, title_index: u32, ty: u32, data: u64, size: u32) -> u32;
    fn NtDeleteValueKey(key: u64, name: u64) -> u32;
    fn NtDeleteKey(key: u64) -> u32;
}
