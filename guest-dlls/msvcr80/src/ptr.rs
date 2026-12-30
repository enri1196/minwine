//! The object the assembler makes.

use guest_common::ptr::GuestPtr;

use crate::exception::Vftable;

unsafe extern "C" {
    static minwine_std_exception_vftable: Vftable;
}

/// `std::exception::vftable` (`exception.rs`).
pub fn exception_vftable() -> GuestPtr<Vftable> {
    GuestPtr::new(&raw const minwine_std_exception_vftable as u64) // raw-address: an object that the assembler makes
}
