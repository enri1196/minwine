//! [`imports!`](crate::imports!): the one definition of the safe wrappers
//! each DLL's `imports.rs` declares over its imports from another of
//! minwine's DLLs (D682). Its `unsafe` call is why it lives in a file of
//! this name (check-guest-unsafe).

/// A DLL's imports from another of minwine's DLLs, through the import
/// library guest-build generates from that DLL's `exports.def` (a function
/// missing there is a link error): `imports! { "lib", raw; fn Name(a: u64)
/// -> u32; … }`, `raw` naming the module of the `extern` block (one per
/// invocation in a file).
///
/// Each import gets a safe wrapper of the same name: the arguments are
/// integers and guest pointers (numbers) passed through, and the callee,
/// our own export, validates nothing the broker does not (plan §8). On a
/// host `cargo check` there is nothing to link, so the wrappers fail fast
/// there. This is the one copy of what each DLL's `imports.rs` defined
/// for itself (D682).
///
/// A parameter typed `Ptr` or `SPtr` (D1127) is pointer-sized in the
/// export: its wrapper takes a `u64` and narrows it, so callers pass the
/// `u64` they compute with on both targets. Parameter types are single
/// tokens; a longer one goes in parentheses, with its full path:
/// `out: (crate::GuestPtr<crate::Guid>)`.
///
/// A result that is pointer-sized and wanted as a `u64` is `-> Ptr as wide` or, for
/// a handle, `-> SPtr as wide_s` (D1444). `-> u64` is for the functions that return
/// 64 bits in 32-bit code too: there it reads EDX, which nobody has set.
#[macro_export]
macro_rules! imports {
    ($lib:literal, $raw:ident; $($fns:tt)*) => {
        $crate::imports!(@emit "system", $lib, $raw; $($fns)*);
    };
    // The C runtimes' functions, `__cdecl` (D1150): the same convention as
    // the others' but on x86.
    (cdecl $lib:literal, $raw:ident; $($fns:tt)*) => {
        $crate::imports!(@emit "C", $lib, $raw; $($fns)*);
    };
    (@emit $abi:literal, $lib:literal, $raw:ident;
        $( fn $name:ident($($arg:ident: $ty:tt),* $(,)?) -> $ret:ty $(as $widen:ident)?; )*) => {
        #[cfg(windows)]
        mod $raw {
            #![allow(unused_parens)]
            #[allow(unused_imports)]
            use $crate::nt_types::{Ptr, SPtr};
            #[link(name = $lib, kind = "dylib")]
            unsafe extern $abi {
                $( pub fn $name($($arg: $ty),*) -> $ret; )*
            }
        }
        $(
            #[allow(clippy::too_many_arguments, clippy::unused_unit, unused_parens)]
            pub fn $name($($arg: $crate::imports!(@outer $ty)),*) -> $crate::imports!(@result $ret $(as $widen)?) {
                #[cfg(windows)]
                {
                    // SAFETY: an export of our own DLL with this exact
                    // signature (see its source); every argument is a
                    // plain integer or a guest pointer passed through.
                    $( $crate::nt_types::$widen )? (unsafe { $raw::$name($($crate::imports!(@inner $ty, $arg)),*) })
                }
                #[cfg(not(windows))]
                {
                    let _ = ($($arg,)*);
                    $crate::rt::fail_fast($crate::nt_types::NtStatus::NOT_IMPLEMENTED)
                }
            }
        )*
    };
    (@result $ret:ty) => { $ret };
    (@result $ret:ty as $widen:ident) => { u64 };
    (@outer Ptr) => { u64 };
    (@outer SPtr) => { u64 };
    (@outer $t:tt) => { $t };
    (@inner Ptr, $a:ident) => { $crate::nt_types::narrow($a) };
    (@inner SPtr, $a:ident) => { $crate::nt_types::narrow($a) };
    (@inner $t:tt, $a:ident) => { $a };
}
