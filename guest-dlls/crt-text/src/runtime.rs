//! What the functions beyond text need of a C runtime (D1329): the state of
//! `_matherr`, the clock, the environment, child processes and signals that
//! ucrtbase and msvcrt each keep for themselves.

use crt::calendar::Tm;
use crt::fdinherit::Entry;
use guest_common::handle::{HModule, Handle};
use guest_common::ptr::{FnPtr, GuestPtr};
use guest_common::sync::CriticalSectionStorage;
use nt_types::abi::ExceptionPointers;

use crate::Crt;
use crate::clock::ZoneSlots;
use crate::environ::{self, EnvUnit, Environment};
use crate::math::MathErr;
use crate::signal::ThreadHandlers;

/// A C runtime's state, as its runtime functions need it.
pub trait Runtime: Crt {
    /// The C runtime of before Visual Studio 2015, msvcrt. Where Learn is silent
    /// its answers differ in `_ecvt`, `_fcvt` and `_gcvt`, `asctime`, `_tzset`,
    /// `_Gettnames`, the aligned blocks and the errors of `exp`, `atan` and
    /// `tanh`; all of that is known only from Wine (D1329).
    const LEGACY: bool = false;

    /// `__setusermatherr`'s function, NULL for none.
    fn user_matherr(self) -> FnPtr<MathErr>;

    /// The time zone's variables.
    fn zone_slots(self) -> ZoneSlots;
    /// This thread's `tm`, and its `asctime` and `_wasctime` texts.
    fn tm_buf(self) -> GuestPtr<Tm>;
    fn asctime_buf(self) -> GuestPtr<u8>;
    fn wasctime_buf(self) -> GuestPtr<u16>;

    /// This thread's `_ecvt` and `_fcvt` digits: 352 bytes.
    fn cvt_buf(self) -> GuestPtr<[u8; 352]>;

    /// Resize a block of [`Crt::alloc`], or allocate for NULL; NULL, with `errno`, when there is no room.
    fn realloc(self, block: GuestPtr<u8>, size: usize) -> GuestPtr<u8>;

    /// `_environ` and `_wenviron`.
    fn environment(self) -> Environment;
    /// Held while the environment's tables are read or changed.
    fn environment_lock(self) -> &'static CriticalSectionStorage;
    /// Make the table of a width if there is none; whether there is one now.
    /// The caller holds the lock.
    fn make_environment<U: EnvUnit>(self) -> bool {
        environ::make_from_os::<U>(self)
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
    /// thread `_beginthread` made, or NULL.
    fn thread_handle() -> GuestPtr<Handle>;
    /// This thread's slot for the DLL its function is in, which
    /// `_beginthreadex` and `_beginthread` keep loaded until it ends; NULL in a
    /// runtime that does not, msvcrt (native runs C2 and C4, D1461).
    fn thread_module() -> GuestPtr<HModule> {
        GuestPtr::null()
    }
    /// This thread's handlers of the signals that its own exceptions raise.
    fn thread_signals(self) -> GuestPtr<ThreadHandlers>;
    /// This thread's `_fpecode` and `_pxcptinfoptrs`.
    fn fpecode(self) -> GuestPtr<i32>;
    fn exception_pointers(self) -> GuestPtr<GuestPtr<ExceptionPointers>>;
}
