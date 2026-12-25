//! The exports over cores of `crt-text`: each call passes `Vc`, msvcrt in its
//! own locale.

/// Exports over cores that take the C runtime first: `name => core(arguments)
/// -> result;`.
macro_rules! text {
    ($($name:ident => $core:ident($($a:ident: $t:tt),*) $(-> $r:ty)?;)*) => {$(
        #[doc = concat!("`", stringify!($name), "`")]
        #[unsafe(no_mangle)]
        pub extern "C" fn $name($($a: $t),*) $(-> $r)? {
            $core(Vc $(, crt_text::arg!($t, $a))*)
        }
    )*};
}

/// [`text`] with a last argument `_locale_t`, which the function does not
/// read.
macro_rules! text_l {
    ($($name:ident => $core:ident($($a:ident: $t:tt),*) $(-> $r:ty)?;)*) => {$(
        #[doc = concat!("`", stringify!($name), "`")]
        #[unsafe(no_mangle)]
        pub extern "C" fn $name($($a: $t,)* _locale: Ptr) $(-> $r)? {
            $core(Vc $(, crt_text::arg!($t, $a))*)
        }
    )*};
}
