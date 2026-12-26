//! [`WParam`] and [`LParam`]: the two parameters of a window message as types
//! of their own (D1344). What each one carries is the message's to say: a
//! number, a handle or an address.

use nt_types::{Ptr, SPtr, narrow, wide, wide_s};

use crate::hwnd::Hwnd;
use crate::ptr::GuestPtr;

/// A message's `WPARAM`. A number widens without its sign (D1127).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(transparent)]
pub struct WParam(Ptr);

impl WParam {
    pub const ZERO: WParam = WParam(0);

    pub const fn number(n: u64) -> WParam {
        WParam(narrow(n))
    }

    pub const fn window(h: Hwnd) -> WParam {
        WParam(narrow(h.wide()))
    }

    pub const fn wide(self) -> u64 {
        wide(self.0)
    }

    /// `LOWORD(wParam)`: `WM_COMMAND`'s control ID.
    pub const fn low(self) -> u16 {
        self.0 as u16
    }

    /// `HIWORD(wParam)`: `WM_COMMAND`'s notification code.
    pub const fn high(self) -> u16 {
        (self.0 >> 16) as u16
    }
}

/// A message's `LPARAM`. A number widens with its sign (D1127).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(transparent)]
pub struct LParam(SPtr);

impl LParam {
    pub const ZERO: LParam = LParam(0);

    pub const fn number(n: u64) -> LParam {
        LParam(narrow(n))
    }

    /// The address `p`.
    pub const fn at<T>(p: GuestPtr<T>) -> LParam {
        LParam(narrow(p.addr()))
    }

    /// The address it carries, of what the message says.
    pub const fn ptr<T>(self) -> GuestPtr<T> {
        GuestPtr::new(wide_s(self.0))
    }

    pub const fn wide(self) -> u64 {
        wide_s(self.0)
    }

    pub const fn is_zero(self) -> bool {
        self.0 == 0
    }
}

#[cfg(target_arch = "x86")]
impl crate::ptr::Arg32 for WParam {}
#[cfg(target_arch = "x86")]
impl crate::ptr::Arg32 for LParam {}
