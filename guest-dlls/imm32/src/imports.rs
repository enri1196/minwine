//! Functions imported from our ntdll.dll, kernelbase.dll and user32.dll,
//! through the import libraries guest-build generates from their
//! `exports.def`.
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
}

imports! { "minwine_kernelbase", raw_kernelbase;
    fn MultiByteToWideChar(cp: u32, flags: u32, src: u64, n: i32, dst: u64, cap: i32) -> i32;
    fn WideCharToMultiByte(cp: u32, flags: u32, src: u64, n: i32, dst: u64, cap: i32, def: u64, used: u64) -> i32;
}

imports! { "minwine_user32", raw_user32;
    fn SendMessageW(hwnd: u64, message: u32, wparam: u64, lparam: u64) -> u64;
    fn GetFocus() -> u64;
    fn IsChild(parent: u64, hwnd: u64) -> u32;
}

// imm32.dll's ProcessHeap, SecretHeap and HeapBlock over ntdll's heap
// (D673 item 2).
guest_common::process_heap!(RtlAllocateHeap, RtlFreeHeap);
