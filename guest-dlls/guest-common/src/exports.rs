//! [`exports!`](crate::exports!) and [`exports_aw!`](crate::exports_aw!):
//! Win32 exports whose bodies work on `u64` addresses (M11, D1324), the
//! counterpart of [`imports!`](crate::imports!). Parameter types are single
//! tokens.

/// `exports! { /// doc
/// fn Name(a: Ptr, n: u32) -> u32 { … } … }`: each function an export of the
/// `system` convention. A parameter typed `Ptr` or `SPtr` (D1127) is
/// pointer-sized in the export and a `u64` in the body.
#[macro_export]
macro_rules! exports {
    ($( $(#[$m:meta])* fn $name:ident($($arg:ident: $ty:tt),* $(,)?) -> $ret:tt $body:block )*) => { $(
        $(#[$m])*
        #[unsafe(no_mangle)]
        #[allow(clippy::too_many_arguments)]
        pub extern "system" fn $name($($arg: $crate::exports!(@abi $ty)),*) -> $ret {
            $( $crate::exports!(@let $ty, $arg); )*
            $body
        }
    )* };
    (@abi Ptr) => { $crate::nt_types::Ptr };
    (@abi SPtr) => { $crate::nt_types::SPtr };
    (@abi $t:tt) => { $t };
    (@let Ptr, $a:ident) => { let $a = $crate::nt_types::wide($a); };
    (@let SPtr, $a:ident) => { let $a = $crate::nt_types::wide_s($a); };
    (@let $t:tt, $a:ident) => {};
}

/// The same for the A and W forms of one function: `fn NameA/NameW(a: Ptr;
/// wide) -> u32 { … }` is both, with `wide` true in the W form's body.
#[macro_export]
macro_rules! exports_aw {
    ($( $(#[$m:meta])* fn $a:ident/$w:ident($($arg:ident: $ty:tt),* ; $wide:ident) -> $ret:tt $body:block )*) => { $(
        $crate::exports! {
            $(#[$m])*
            fn $a($($arg: $ty),*) -> $ret { let $wide = false; $body }
            $(#[$m])*
            fn $w($($arg: $ty),*) -> $ret { let $wide = true; $body }
        }
    )* };
}
