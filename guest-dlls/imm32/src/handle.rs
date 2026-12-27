//! The handles of imm32's functions as types of their own (D1354).

pub(crate) use guest_common::hwnd::Hwnd;
use nt_types::{SPtr, wide_s};

guest_common::handle_types! {
    /// An `HIMC`: an input context, which the host keeps (D417). What can be
    /// done with one is in `context.rs`. Whether it is live is the host's to
    /// say, at each call.
    HImc;
}

/// An `HKL`: a keyboard layout. It widens with its sign, as user32's do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(transparent)]
pub struct Hkl(SPtr);

impl Hkl {
    pub(crate) const fn wide(self) -> u64 {
        wide_s(self.0)
    }
}
