//! comctl32's guest-pointer boundary: guest_common's helpers, and the
//! `Pod` impls of comctl32's own item types, which the controls' item
//! stores (`ctl.rs` `Items`) copy in and out of their items blocks, and of
//! the image lists' block (`imagelist.rs` `ListBlock`).

pub(crate) use guest_common::ptr::*;

// SAFETY: `#[repr(C)]`: a `u32`, a named `u32` hole, `u64`s and an
// `nt_types::abi::Rect` (four `i32`s), 64 bytes with no implicit padding
// (tooltip.rs asserts it); every bit pattern of each field is a value.
unsafe impl Pod for crate::tooltip::Tool {}

// SAFETY: `#[repr(C)]`: two `u32`s, three `u64`s and a `[u64; 2]`, 48
// bytes with no implicit padding (status.rs asserts it); every bit
// pattern of each field is a value.
unsafe impl Pod for crate::status::Part {}

// SAFETY: `#[repr(C)]`: a `u64`, an `i32`, a `u32` and an
// `nt_types::abi::Rect` (four `i32`s), 32 bytes with no implicit padding
// (tab.rs asserts it); every bit pattern of each field is a value.
unsafe impl Pod for crate::tab::Tab {}

// SAFETY: `#[repr(C)]`: an `i32`, a `u32`, two `u8`s, a `[u8; 6]`, three
// `u64`s, a `u32`, an `nt_types::abi::Rect` (four `i32`s) and a `u32`, 64
// bytes with no implicit padding (toolbar.rs asserts it); every bit
// pattern of each field is a value.
unsafe impl Pod for crate::toolbar::Button {}

// SAFETY: `#[repr(C)]`: four `u32`s, a `u64`, an `i32`, a `u32`, a `u64`,
// eight `u32`s, a `u64`, two `u32`s, a `u64`, three `nt_types::abi::Rect`s
// (four `i32`s each) and two `u32`s, 152 bytes with no implicit padding
// (rebar.rs asserts it); every bit pattern of each field is a value.
unsafe impl Pod for crate::rebar::Band {}

// SAFETY: `#[repr(C)]`: three `u64`s, 24 bytes with no implicit padding
// (taskdialog.rs asserts it); every bit pattern of each field is a value.
unsafe impl Pod for crate::taskdialog::ButtonEntry {}

// SAFETY: `#[repr(C)]`: thirteen `u64`s, 104 bytes with no padding
// (imagelist.rs asserts it); every bit pattern of each field is a value.
unsafe impl Pod for crate::imagelist::ListBlock {}

// SAFETY: `#[repr(C)]`: `u32`s, `i32`s and two `u64`s, 72 bytes with no
// implicit padding (treeview.rs asserts it); every bit pattern of each field
// is a value.
unsafe impl Pod for crate::treeview::Item {}

// SAFETY: `#[repr(C)]`: four `u64`s and four `i32`s, 48 bytes with no
// implicit padding (header.rs asserts it); every bit pattern of each field is
// a value.
unsafe impl Pod for crate::header::Item {}

// SAFETY: `#[repr(C)]`: three `u64`s, `u32`s and `i32`s, 48 bytes with no
// implicit padding (listview.rs asserts it); every bit pattern of each field
// is a value.
unsafe impl Pod for crate::listview::Item {}

// SAFETY: `#[repr(C)]`: a `u64`, an `i32` and a `u32`, 16 bytes with no
// implicit padding (listview.rs asserts it); every bit pattern of each field
// is a value.
unsafe impl Pod for crate::listview::Sub {}

// SAFETY: `#[repr(C)]`: two `u64`s, four `i32`s and two `u32`s, 40 bytes with
// no implicit padding (comboex.rs asserts it); every bit pattern of each field
// is a value.
unsafe impl Pod for crate::comboex::Item {}
