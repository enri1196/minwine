//! [`imports!`](crate::imports!): the one definition of the safe wrappers
//! each DLL's `imports.rs` declares over its imports from another of
//! minwine's DLLs (D673). Its `unsafe` call is why it lives in a file of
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
/// for itself (D673).
#[macro_export]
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
                    $crate::rt::fail_fast($crate::nt_types::NtStatus::NOT_IMPLEMENTED)
                }
            }
        )*
    };
}
