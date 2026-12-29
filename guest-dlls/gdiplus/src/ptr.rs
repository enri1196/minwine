//! gdiplus's guest-pointer boundary: guest_common's helpers, and the `Pod`
//! impls of gdiplus's own objects (`objects.rs`), which live in process-heap
//! blocks and are copied in and out through `GuestPtr`.

pub(crate) use guest_common::ptr::*;

use crate::objects::{
    Argb, Block, Brush, Collection, Family, Font, Format, Gp, Graphics, Image, ImageAttributes, Lock, MatrixObject,
    Object, Pen, PixelFormat, Region, Saved, Texture, Unit,
};

// SAFETY: `#[repr(C)]`: an `nt_types::window::GpTarget` (Pod: integers and
// `f32`s), `f32`s, a `Unit` (Pod), `u32`s, a `GuestPtr` and handles; every bit
// pattern of each field is a value.
unsafe impl Pod for Graphics {}

// SAFETY: `#[repr(C)]`: a `GuestPtr`, `u32`s, a `Unit`, an `f32` and a
// `GpTarget`, each Pod.
unsafe impl Pod for Saved {}

// SAFETY: `#[repr(C)]`: a `PixelFormat`, `u32`s, an `i64`, `f32`s, `GuestPtr`s
// and a `Lock` (Pod); every bit pattern of each field is a value.
unsafe impl Pod for Image {}

// SAFETY: `#[repr(C)]`: `u32`s and a `GuestPtr`.
unsafe impl Pod for Lock {}

// SAFETY: `#[repr(C)]`: an `nt_types::window::GpFamily` (Pod: integers) and a
// `u32`.
unsafe impl Pod for Family {}

// SAFETY: `#[repr(C)]`: a `GuestPtr` and a `u32`.
unsafe impl Pod for Collection {}

// SAFETY: `#[repr(C)]`: `u32`s, `Argb`s and `f32`s.
unsafe impl Pod for ImageAttributes {}

// SAFETY: `#[repr(transparent)]` over six `f32`s.
unsafe impl Pod for MatrixObject {}

// SAFETY: `#[repr(transparent)]` over a handle, an integer.
unsafe impl Pod for Region {}

// SAFETY: `#[repr(C)]`: an `Argb`, a `Gp` and a `Texture`, each Pod.
unsafe impl Pod for Brush {}

// SAFETY: `#[repr(C)]`: `f32`s and a `u32`.
unsafe impl Pod for Texture {}

// SAFETY: `#[repr(C)]`: an `Argb`, an `f32` and a `Unit` (Pod); every bit
// pattern of each field is a value.
unsafe impl Pod for Pen {}

// SAFETY: `#[repr(C)]`: a `LogFontW` and a `GpFamily` (Pod), a `u32`, an `f32`
// and a `Unit`; every bit pattern of each field is a value.
unsafe impl Pod for Font {}

// SAFETY: `#[repr(C)]`: `u32`s; every bit pattern is a value.
unsafe impl Pod for Format {}

// SAFETY: a `#[repr(transparent)]` `u32`, whatever it stands for.
unsafe impl Pod for Argb {}

// SAFETY: as for `Argb`.
unsafe impl Pod for PixelFormat {}

// SAFETY: as for `Argb`.
unsafe impl Pod for Unit {}

// SAFETY: `#[repr(C)]`: a `u32` and an object, which is `Pod`.
unsafe impl<T: Object> Pod for Block<T> {}

// SAFETY: a `#[repr(transparent)]` `GuestPtr`: any address is a value.
unsafe impl<T: Object> Pod for Gp<T> {}

// SAFETY: a `#[repr(transparent)]` handle, an integer of a pointer's width:
// any one is a value.
unsafe impl Pod for crate::handle::HDc {}

// SAFETY: as for `HDc`.
unsafe impl Pod for crate::handle::HBitmap {}

// SAFETY: as for `HDc`.
unsafe impl Pod for crate::handle::HRgn {}
