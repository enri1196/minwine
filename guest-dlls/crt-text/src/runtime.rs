//! What the functions beyond text need of a C runtime (D1329): the state of
//! `_matherr`, the clock, the environment, child processes and signals that
//! ucrtbase and msvcrt each keep for themselves.

use guest_common::ptr::GuestPtr;

use crate::Crt;

/// A C runtime's state, as its runtime functions need it.
pub trait Runtime: Crt {
    /// `__setusermatherr`'s function, 0 for none.
    fn user_matherr(self) -> u64;
    /// This thread's `_doserrno`.
    fn doserrno(self) -> GuestPtr<u32>;
}
