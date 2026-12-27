//! [`Address`]: the `DWORD64` that dbghelp's 64-bit functions take and give
//! for an address, in both widths.

use guest_common::handle::HModule;

use crate::ptr::GuestPtr;

/// An address as `dbghelp.h` writes one: 64 bits in a 32-bit program too,
/// where not each value is an address the program has.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(transparent)]
pub struct Address(u64);

impl Address {
    /// No address.
    pub const NULL: Address = Address(0);

    pub const fn new(at: u64) -> Address {
        Address(at)
    }

    pub const fn get(self) -> u64 {
        self.0
    }

    /// The place in the program's memory; `None` for a number that no pointer
    /// of the program holds. C code that converts a 32-bit pointer to 64 bits
    /// may extend its sign: that is the same place.
    pub const fn place(self) -> Option<GuestPtr<u8>> {
        #[cfg(target_arch = "x86")]
        if self.0 >> 32 != 0 && self.0 >> 31 != 0x1_FFFF_FFFF {
            return None;
        }
        Some(GuestPtr::new(self.0))
    }
}

impl From<HModule> for Address {
    fn from(m: HModule) -> Address {
        Address(m.wide())
    }
}
