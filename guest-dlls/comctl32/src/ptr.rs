//! comctl32's guest-pointer boundary: guest_common's helpers, and the
//! `Pod` impls of comctl32's own item types, which the controls' item
//! stores (`ctl.rs` `Items`) copy in and out of their items blocks, and of
//! the image lists' block (`imagelist.rs` `ListBlock`).

pub(crate) use guest_common::ptr::*;

// SAFETY: a `u64`, whatever it stands for.
unsafe impl<T> Pod for crate::block::Slot<T> {}

// SAFETY: a `#[repr(transparent)]` pointer-sized number, whatever it stands
// for.
unsafe impl Pod for crate::handle::HIcon {}

// Every bit pattern of a field below is a value: a `Slot`, a number, or an
// `nt_types::abi::Rect` (four `i32`s).

// SAFETY: `#[repr(C)]`: four `Slot`s, 32 bytes
// with no padding (ctl.rs asserts it).
unsafe impl Pod for crate::ctl::ControlCommon {}

// SAFETY: `#[repr(C)]`: three `Slot`s, 24 bytes
// with no padding (subclass.rs asserts it).
unsafe impl Pod for crate::subclass::Entry {}

// SAFETY: `#[repr(C)]`: five `Slot`s, two `u32`s and a `Rect`, 64 bytes
// with no padding (tooltip.rs asserts it).
unsafe impl Pod for crate::tooltip::Tool {}

// SAFETY: `#[repr(C)]`: three `Slot`s, an `i32`, a `u32` and a `[u64; 2]`, 48 bytes
// with no padding (status.rs asserts it).
unsafe impl Pod for crate::status::Part {}

// SAFETY: `#[repr(C)]`: a `Slot`, an `i32`, a `u32` and a `Rect`, 32 bytes
// with no padding (tab.rs asserts it).
unsafe impl Pod for crate::tab::Tab {}

// SAFETY: `#[repr(C)]`: three `Slot`s, an `i32`, three `u32`s, two `u8`s,
// a `[u8; 6]` and a `Rect`, 64 bytes
// with no padding (toolbar.rs asserts it).
unsafe impl Pod for crate::toolbar::Button {}

// SAFETY: `#[repr(C)]`: four `Slot`s, an `i32`, seventeen `u32`s and three
// `Rect`s, 152 bytes
// with no padding (rebar.rs asserts it).
unsafe impl Pod for crate::rebar::Band {}

// SAFETY: `#[repr(C)]`: three `Slot`s, 24 bytes
// with no padding (taskdialog.rs asserts it).
unsafe impl Pod for crate::taskdialog::ButtonEntry {}

// SAFETY: `#[repr(C)]`: eleven `Slot`s, a `u64` and two `u32`s, 104 bytes
// with no padding (imagelist.rs asserts it).
unsafe impl Pod for crate::imagelist::ListBlock {}

// SAFETY: `#[repr(C)]`: two `Slot`s, nine `u32`s and five `i32`s, 72 bytes
// with no padding (treeview.rs asserts it).
unsafe impl Pod for crate::treeview::Item {}

// SAFETY: `#[repr(C)]`: three `Slot`s, a `u64` and four `i32`s, 48 bytes
// with no padding (header.rs asserts it).
unsafe impl Pod for crate::header::Item {}

// SAFETY: `#[repr(C)]`: three `Slot`s, three `u32`s and three `i32`s, 48 bytes
// with no padding (listview.rs asserts it).
unsafe impl Pod for crate::listview::Item {}

// SAFETY: `#[repr(C)]`: a `Slot`, an `i32` and a `u32`, 16 bytes
// with no padding (listview.rs asserts it).
unsafe impl Pod for crate::listview::Sub {}

// SAFETY: `#[repr(C)]`: two `Slot`s, four `i32`s and two `u32`s, 40 bytes
// with no padding (comboex.rs asserts it).
unsafe impl Pod for crate::comboex::Item {}
