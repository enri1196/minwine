//! [`Hwnd`]: a window handle as a type of its own (D1330).

use nt_types::{SPtr, narrow, wide_s};

/// A window handle. It has the pointer-sized storage a program passes, so
/// it can stand in a callback's signature, and it knows that a handle widens
/// with its sign (D1127): no caller chooses between `wide` and `wide_s`.
/// Whether it names a window is the host's to say.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(transparent)]
pub struct Hwnd(SPtr);

impl Hwnd {
    pub const NULL: Hwnd = Hwnd(0);

    /// An export's `HWND` parameter.
    #[inline(always)]
    pub const fn new(h: SPtr) -> Self {
        Hwnd(h)
    }

    /// A handle in the `u64` form the host and shared code use.
    #[inline(always)]
    pub const fn from_wide(h: u64) -> Self {
        Hwnd(narrow(h))
    }

    /// The `u64` form.
    #[inline(always)]
    pub const fn wide(self) -> u64 {
        wide_s(self.0)
    }

    /// The pointer-sized form, for an export that still takes an [`SPtr`].
    #[inline(always)]
    pub const fn raw(self) -> SPtr {
        self.0
    }

    #[inline(always)]
    pub const fn is_null(self) -> bool {
        self.0 == 0
    }
}

#[cfg(target_arch = "x86")]
impl crate::ptr::Arg32 for Hwnd {}

impl crate::com::Arg for Hwnd {
    type Passed = Hwnd;
    fn pass(self) -> Hwnd {
        self
    }
    fn take(passed: Hwnd) -> Hwnd {
        passed
    }
}
