//! Functions imported from our ntdll.dll and ucrtbase.dll (D103, D166),
//! through the import libraries guest-build generates from their
//! `exports.def`. Each import gets a safe wrapper of the same name: the
//! arguments are integers and guest pointers. On a host `cargo check`
//! there is nothing to link, so the wrappers fail fast there.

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
            #[allow(clippy::too_many_arguments, clippy::unused_unit)]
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
    fn RtlRaiseException(record: u64) -> ();
    fn RtlUnwindEx(frame: u64, target_ip: u64, record: u64, retval: u64, context: u64, history: u64) -> ();
    fn RtlPcToFileHeader(pc: u64, base: u64) -> u64;
    fn RtlFlsAlloc(callback: u64, index: u64) -> u32;
    fn RtlFlsGetValue(index: u32, value: u64) -> u32;
    fn RtlFlsSetValue(index: u32, value: u64) -> u32;
    fn RtlAllocateHeap(heap: u64, flags: u32, size: u64) -> u64;
    fn RtlFreeHeap(heap: u64, flags: u32, ptr: u64) -> u8;
}

// ucrtbase's are `extern "C"`, which is the same convention on x64.
imports! { "minwine_ucrtbase", raw_ucrtbase;
    fn terminate() -> ();
    fn abort() -> ();
    fn malloc(size: u64) -> u64;
    fn free(ptr: u64) -> ();
}

// vcruntime140.dll's ProcessHeap, SecretHeap and HeapBlock over ntdll's
// heap (D673 item 2).
guest_common::process_heap!(RtlAllocateHeap, RtlFreeHeap);
