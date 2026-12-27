//! The exports over cores of `crt-text`: each call passes `Vc`, msvcrt in its
//! own locale; and the entries of C++ functions.

/// Exports over cores that take the C runtime first: `name => core(arguments)
/// -> result;`.
macro_rules! text {
    ($($(#[$doc:meta])* $name:ident => $core:ident($($a:ident: $t:tt $(<$g:ty>)?),*) $(-> $r:ty)?;)*) => {$(
        #[doc = concat!("`", stringify!($name), "`")]
        $(#[$doc])*
        #[unsafe(no_mangle)]
        pub extern "C" fn $name($($a: $t $(<$g>)?),*) $(-> $r)? {
            $core(Vc $(, crt_text::arg!($t $(<$g>)?, $a))*)
        }
    )*};
}

/// [`text`] with a last argument `_locale_t`, which the function does not
/// read.
macro_rules! text_l {
    ($($name:ident => $core:ident($($a:ident: $t:tt $(<$g:ty>)?),*) $(-> $r:ty)?;)*) => {$(
        #[doc = concat!("`", stringify!($name), "`")]
        #[unsafe(no_mangle)]
        pub extern "C" fn $name($($a: $t $(<$g>)?,)* _locale: crt_text::locale::LocalePtr) $(-> $r)? {
            $core(Vc $(, crt_text::arg!($t $(<$g>)?, $a))*)
        }
    )*};
}

/// A symbol `$label` for `exports.def` to export under a C++ name: it jumps
/// to the function `$to`, whose own name is not exported.
macro_rules! cxx_name {
    ($label:literal, $to:path) => {
        #[cfg(all(windows, not(target_arch = "x86")))]
        core::arch::global_asm!(concat!(".globl ", $label), concat!($label, ":"), "jmp {to}", to = sym $to);
        #[cfg(all(windows, target_arch = "x86"))]
        core::arch::global_asm!(
            concat!(".globl _", $label),
            concat!(".def _", $label, "; .scl 2; .type 32; .endef"),
            concat!("_", $label, ":"),
            "jmp {to}",
            to = sym $to,
        );
        // The host's clippy sees no symbol, and so no use.
        #[cfg(not(windows))]
        const _: fn() = || {
            let _ = $to;
        };
    };
}
