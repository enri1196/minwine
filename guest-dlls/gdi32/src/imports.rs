//! Functions imported from our ntdll.dll, through the import library
//! guest-build generates from its `exports.def` (user32's pattern). On a
//! host `cargo check` there is nothing to link, so the wrappers are
//! compiled to a fail-fast there.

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
    fn NtAllocateVirtualMemory(process: u64, base: u64, zero_bits: u64, size: u64, kind: u32, protect: u32) -> u32;
    fn NtFreeVirtualMemory(process: u64, base: u64, size: u64, kind: u32) -> u32;
    fn RtlAllocateHeap(heap: u64, flags: u32, size: u64) -> u64;
    fn RtlFreeHeap(heap: u64, flags: u32, p: u64) -> u32;
    fn RtlMultiByteToUnicodeN(dst: u64, dst_bytes: u32, written: u64, src: u64, src_bytes: u32) -> u32;
    fn RtlUnicodeToMultiByteN(dst: u64, dst_bytes: u32, written: u64, src: u64, src_bytes: u32) -> u32;
    fn RtlDosPathNameToNtPathName_U(name: u64, nt: u64, file_part: u64, relative: u64) -> u8;
    fn RtlFreeUnicodeString(s: u64) -> ();
    fn NtOpenFile(handle: u64, access: u32, attributes: u64, iosb: u64, share: u32, options: u32) -> u32;
    fn NtQueryInformationFile(file: u64, iosb: u64, info: u64, length: u32, class: u32) -> u32;
    fn NtReadFile(file: u64, event: u64, apc: u64, context: u64, iosb: u64, buffer: u64, length: u32, offset: u64, key: u64) -> u32;
    fn NtClose(handle: u64) -> u32;
}

// gdi32.dll's ProcessHeap, SecretHeap and HeapBlock over ntdll's heap, and
// its VirtualRegion (D673 items 1 and 2).
guest_common::process_heap!(RtlAllocateHeap, RtlFreeHeap);
guest_common::virtual_memory!(NtAllocateVirtualMemory, NtFreeVirtualMemory);
