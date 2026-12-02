//! Functions imported from our ntdll.dll and kernelbase.dll, through the
//! import libraries guest-build generates from their `exports.def`.
//! advapi32's registry functions of `api-ms-win-core-registry-l2` are built
//! on kernelbase's l1 ones, as Windows' are (D307).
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
    fn RtlNtStatusToDosError(status: u32) -> u32;
    fn RtlDosPathNameToNtPathName_U_WithStatus(name: u64, nt: u64, file_part: u64, rel: u64) -> u32;
    fn RtlFreeUnicodeString(s: u64) -> ();
    fn NtReplaceKey(new_file: u64, key: u64, old_file: u64) -> u32;
}

imports! { "minwine_kernelbase", raw_kernelbase;
    fn GetComputerNameW(out: u64, size: u64) -> u32;
    fn RegOpenKeyExW(key: u64, sub: u64, options: u32, sam: u32, out: u64) -> u32;
    fn RegCreateKeyExW(key: u64, sub: u64, reserved: u32, class: u64, options: u32, sam: u32, sa: u64, out: u64, disposition: u64) -> u32;
    fn RegCloseKey(key: u64) -> u32;
    fn RegDeleteKeyExW(key: u64, sub: u64, sam: u32, reserved: u32) -> u32;
    fn RegDeleteKeyExA(key: u64, sub: u64, sam: u32, reserved: u32) -> u32;
    fn RegEnumKeyExW(key: u64, index: u32, name: u64, cch: u64, reserved: u64, class: u64, cch_class: u64, time: u64) -> u32;
    fn RegEnumKeyExA(key: u64, index: u32, name: u64, cch: u64, reserved: u64, class: u64, cch_class: u64, time: u64) -> u32;
    fn RegQueryValueExW(key: u64, name: u64, reserved: u64, ty: u64, data: u64, size: u64) -> u32;
    fn RegQueryValueExA(key: u64, name: u64, reserved: u64, ty: u64, data: u64, size: u64) -> u32;
    fn RegSetValueExW(key: u64, name: u64, reserved: u32, ty: u32, data: u64, size: u32) -> u32;
    fn RegSetValueExA(key: u64, name: u64, reserved: u32, ty: u32, data: u64, size: u32) -> u32;
    fn RegQueryInfoKeyW(key: u64, class: u64, cch_class: u64, reserved: u64, subkeys: u64, max_sub: u64, max_class: u64, values: u64, max_name: u64, max_data: u64, sd: u64, time: u64) -> u32;
    fn RegCopyTreeW(src: u64, sub: u64, dst: u64) -> u32;
    fn RegSaveKeyExW(key: u64, file: u64, sa: u64, flags: u32) -> u32;
    fn RegSaveKeyExA(key: u64, file: u64, sa: u64, flags: u32) -> u32;
}

// advapi32.dll's ProcessHeap, SecretHeap and HeapBlock over ntdll's heap
// (D673 item 2).
guest_common::process_heap!(RtlAllocateHeap, RtlFreeHeap);
