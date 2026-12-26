//! [`Handle`]: a kernel object's handle as a type of its own (D1336), and
//! [`HModule`], a loaded module's (D1339).

use nt_types::{Ptr, SPtr, narrow, wide, wide_s};

/// A `HANDLE`: a kernel object of this process, or a pseudo-handle. It has
/// the pointer-sized storage a program passes and widens with its sign
/// (D1127), as [`Hwnd`](crate::hwnd::Hwnd) does. It does not own the object:
/// dropping it closes nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(transparent)]
pub struct Handle(SPtr);

impl Handle {
    /// No handle.
    pub const NULL: Handle = Handle(0);

    /// A handle in the `u64` form that some imports return.
    pub const fn from_wide(h: u64) -> Handle {
        Handle(narrow(h))
    }

    /// The `u64` form.
    pub const fn wide(self) -> u64 {
        wide_s(self.0)
    }

    pub const fn is_null(self) -> bool {
        self.0 == 0
    }
}

#[cfg(target_arch = "x86")]
impl crate::ptr::Arg32 for Handle {}

impl crate::com::Arg for Handle {
    type Passed = Handle;
    fn pass(self) -> Handle {
        self
    }
}

/// An `HMODULE` or `HINSTANCE`: the address of a loaded module's image, or
/// NULL, which most functions take as the executable. It is no kernel object's
/// handle, and it widens as an address does.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(transparent)]
pub struct HModule(Ptr);

impl HModule {
    pub const NULL: HModule = HModule(0);

    /// A module in the `u64` form that some imports return.
    pub const fn from_wide(h: u64) -> HModule {
        HModule(narrow(h))
    }

    /// The `u64` form.
    pub const fn wide(self) -> u64 {
        wide(self.0)
    }

    pub const fn is_null(self) -> bool {
        self.0 == 0
    }
}

#[cfg(target_arch = "x86")]
impl crate::ptr::Arg32 for HModule {}
