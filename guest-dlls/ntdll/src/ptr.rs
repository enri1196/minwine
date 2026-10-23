//! Raw guest memory for ntdll: the helpers moved to `guest_common::ptr` in
//! M4, so every guest DLL shares them (the guest-pointer contract, D14, is
//! documented there).

pub use guest_common::ptr::*;
