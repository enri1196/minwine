//! [`Handle`]: a kernel object's handle as a type of its own (D1336).

use nt_types::{SPtr, narrow, wide_s};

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
