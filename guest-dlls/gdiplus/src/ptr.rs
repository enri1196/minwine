//! gdiplus's guest-pointer boundary: guest_common's helpers, and the `Pod`
//! impls of gdiplus's own objects (`objects.rs`), which live in process-heap
//! blocks and are copied in and out through `GuestPtr`.

pub(crate) use guest_common::ptr::*;

// SAFETY: `#[repr(C)]`: two `u32`s, an `f32`, a `u32` and an
// `nt_types::window::GpTarget` (Pod: integers and an `f32`), 72 bytes with
// no implicit padding (objects.rs asserts it); every bit pattern of each
// field is a value.
unsafe impl Pod for crate::objects::Graphics {}

// SAFETY: `#[repr(C)]`: four `u32`s, an `i64` and two `u64`s, 40 bytes
// with no implicit padding (objects.rs asserts it); every bit pattern of
// each field is a value.
unsafe impl Pod for crate::objects::Image {}

// SAFETY: `#[repr(C)]`: two `u32`s, 8 bytes; every bit pattern is a value.
unsafe impl Pod for crate::objects::Brush {}

// SAFETY: `#[repr(C)]`: two `u32`s, an `f32` and a `u32`, 16 bytes; every
// bit pattern of each field is a value.
unsafe impl Pod for crate::objects::Pen {}

// SAFETY: `#[repr(C)]`: two `u32`s and an `nt_types::abi::LogFontW` (Pod:
// integers and a `[u16; 32]`), 100 bytes with no implicit padding
// (objects.rs asserts it); every bit pattern of each field is a value.
unsafe impl Pod for crate::objects::Font {}

// SAFETY: `#[repr(C)]`: six `u32`s, 24 bytes; every bit pattern is a
// value.
unsafe impl Pod for crate::objects::Format {}
