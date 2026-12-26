//! What the functions beyond text need of a C runtime (D1329): the state of
//! `_matherr`, the clock, the environment, child processes and signals that
//! ucrtbase and msvcrt each keep for themselves.

use crt::fdinherit::Entry;
use guest_common::ptr::GuestPtr;
use guest_common::sync::AtomicPointer;

use crate::Crt;
use crate::clock::ZoneSlots;

/// A C runtime's state, as its runtime functions need it.
pub trait Runtime: Crt {
    /// The C runtime of before Visual Studio 2015, msvcrt. Where Learn is silent
    /// its answers differ in `_ecvt`, `_fcvt` and `_gcvt`, `asctime`, `_tzset`,
    /// `_Gettnames`, the aligned blocks and the errors of `exp`, `atan` and
    /// `tanh`; all of that is known only from Wine (D1329).
    const LEGACY: bool = false;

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

    /// This thread's `_ecvt` and `_fcvt` digits: 352 bytes.
    fn cvt_buf(self) -> u64;

    /// Give a block of [`Crt::alloc`] back; 0 is none.
    fn release(self, block: u64);
    /// Resize one, or allocate for 0; 0, with `errno`, when there is no room.
    fn realloc(self, block: u64, size: u64) -> u64;

    /// `_environ` or `_wenviron`: the table of a width, 0 before it is made.
    fn env_slot(self, wide: bool) -> &'static AtomicPointer;
    /// Make the table of a width if there is none: 0, or -1.
    fn make_environment(self, wide: bool) -> i32;
    /// Free a table or a string of it that a change replaced.
    fn drop_environment(self, block: u64) {
        self.release(block);
    }

    /// The code page of narrow file names and command lines.
    fn file_codepage(self) -> u32;
    /// How many descriptors there are, open or not.
    fn descriptors(self) -> usize;
    /// Descriptor `fd` as a child gets it, if it does.
    fn inherited(self, fd: usize) -> Option<Entry>;
    /// Write what every stream holds.
    fn flush_all(self);
    /// End the process as `_exit` does.
    fn exit_now(self, code: i32) -> !;
    /// End it as `abort` does.
    fn abort(self) -> !;

    /// This thread's slot for the handle `_endthread` closes: the one of a
    /// thread `_beginthread` made, or 0.
    fn thread_handle() -> GuestPtr<u64>;
    /// This thread's `_fpecode` and `_pxcptinfoptrs`.
    fn fpecode(self) -> GuestPtr<i32>;
    fn exception_pointers(self) -> GuestPtr<u64>;
}
