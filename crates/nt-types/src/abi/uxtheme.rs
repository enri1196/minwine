//! The visual styles' structures (D688 rule 5): `uxtheme.h`, on x64, which
//! uxtheme's buffered painting and animation take. `RECT` (`windef.h`),
//! which they point to, is in `user.rs`.
//!
//! Each size and offset is a literal from the SDK header, cross-checked
//! against the offsets uxtheme read by hand before (named at each struct)
//! and with `offsetof` against mingw-w64's headers. Neither has a hole.

crate::abi_struct! {
    #[layout(size = 24, no_padding, plain)]
    /// `BP_PAINTPARAMS`. Before: uxtheme `BeginBufferedAnimation` read
    /// `cbSize` at 0, `prcExclude` at 8 and `pBlendFunction` at 16;
    /// `controls::theme::PAINT_PARAMS_SIZE` (24), the `cbSize` it checks,
    /// is this struct's size.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct BpPaintParams {
        pub cb_size: u32 = 0,
        pub flags: u32 = 4,
        /// `const RECT *prcExclude`.
        pub exclude: u64 = 8,
        /// `const BLENDFUNCTION *pBlendFunction`.
        pub blend_function: u64 = 16,
    }
}

crate::abi_struct! {
    #[layout(size = 16, no_padding, plain)]
    /// `BP_ANIMATIONPARAMS`. Before: uxtheme `BeginBufferedAnimation` read
    /// `cbSize` at 0 and `dwDuration` at 12;
    /// `controls::theme::ANIMATION_PARAMS_SIZE` (16), the `cbSize` it
    /// checks, is this struct's size.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct BpAnimationParams {
        pub cb_size: u32 = 0,
        pub flags: u32 = 4,
        /// `BP_ANIMATIONSTYLE`.
        pub style: u32 = 8,
        pub duration: u32 = 12,
    }
}
