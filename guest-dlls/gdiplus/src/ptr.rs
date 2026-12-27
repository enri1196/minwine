//! gdiplus's guest-pointer boundary: guest_common's helpers, and the `Pod`
//! impls of gdiplus's own objects (`objects.rs`), which live in process-heap
//! blocks and are copied in and out through `GuestPtr`.

pub(crate) use guest_common::ptr::*;

use crate::objects::{Argb, Block, Brush, Font, Format, Gp, Graphics, Image, Object, Pen, PixelFormat, Unit};

// SAFETY: `#[repr(C)]`: an `nt_types::window::GpTarget` (Pod: integers and
// `f32`s), an `f32`, a `Unit` (Pod) and a `u32`; every bit pattern of each field
// is a value.
unsafe impl Pod for Graphics {}

// SAFETY: `#[repr(C)]`: a `PixelFormat`, `u32`s, an `i64` and two `GuestPtr`s
// (Pod); every bit pattern of each field is a value.
unsafe impl Pod for Image {}

// SAFETY: a `#[repr(transparent)]` `Argb` (Pod).
unsafe impl Pod for Brush {}

// SAFETY: `#[repr(C)]`: an `Argb`, an `f32` and a `Unit` (Pod); every bit
// pattern of each field is a value.
unsafe impl Pod for Pen {}

// SAFETY: a `#[repr(transparent)]` `nt_types::abi::LogFontW` (Pod).
unsafe impl Pod for Font {}

// SAFETY: `#[repr(C)]`: five `u32`s; every bit pattern is a value.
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
