//! What the functions beyond text need of a C runtime (D1329): the state of
//! `_matherr`, the clock, the environment, child processes and signals that
//! ucrtbase and msvcrt each keep for themselves.

use guest_common::ptr::GuestPtr;

use crate::Crt;
use crate::clock::ZoneSlots;

/// A C runtime's state, as its runtime functions need it.
pub trait Runtime: Crt {
    /// `__setusermatherr`'s function, 0 for none.
    fn user_matherr(self) -> u64;
    /// This thread's `_doserrno`.
    fn doserrno(self) -> GuestPtr<u32>;
    /// Record the operating system's error `os` in `_doserrno` and `errno`.
    fn set_os_error(self, os: u32);

    /// The time zone's variables.
    fn zone_slots(self) -> ZoneSlots;
    /// The value of the variable `name` in the runtime's narrow environment,
    /// 0 for none.
    fn getenv(self, name: u64) -> u64;
    /// This thread's `tm`, and its `asctime` and `_wasctime` texts.
    fn tm_buf(self) -> u64;
    fn asctime_buf(self) -> u64;
    fn wasctime_buf(self) -> u64;
}
