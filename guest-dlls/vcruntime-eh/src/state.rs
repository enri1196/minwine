//! The calling thread's exception state (D168, D690): its
//! [`ThreadExceptionBlock`] by what the words mean. A DLL's [`Runtime`] says
//! where the block is; everything else about it is here, for both widths.

use crt::abi::ThreadExceptionBlock;
use guest_common::field;
use guest_common::ptr::{FnPtr, GuestPtr};
use nt_types::abi::ExceptionRecord;

use crate::record::Raised;
use crate::{Context, Runtime};

/// `unexpected_handler` (`eh.h`).
pub type UnexpectedHandler = extern "C" fn();

/// The exception a catch block handles, and the context it was raised with.
#[derive(Clone, Copy, Debug)]
pub struct Current {
    pub exception: Raised,
    pub context: GuestPtr<Context>,
}

/// A thread's exception block. Its words are 64 bits wide on x86 too (D1150).
#[derive(Clone, Copy, Debug)]
pub struct ThreadState(GuestPtr<ThreadExceptionBlock>);

impl ThreadState {
    /// The calling thread's, of the runtime `R`.
    pub fn of<R: Runtime>() -> ThreadState {
        ThreadState(R::block())
    }

    /// The exception of the innermost running catch, `None` for none.
    pub fn current(self) -> Current {
        Current {
            exception: Raised::at(GuestPtr::new(field!(self.0, ThreadExceptionBlock.current).read())),
            context: GuestPtr::new(field!(self.0, ThreadExceptionBlock.context).read()),
        }
    }

    pub(crate) fn set_current(self, current: Current) {
        field!(self.0, ThreadExceptionBlock.current).write(current.exception.record().addr());
        field!(self.0, ThreadExceptionBlock.context).write(current.context.addr());
    }

    /// Where the current exception's record is, what `__current_exception`
    /// answers.
    pub fn current_slot(self) -> GuestPtr<GuestPtr<ExceptionRecord>> {
        field!(self.0, ThreadExceptionBlock.current).cast()
    }

    /// Where its context is, what `__current_exception_context` answers.
    pub fn context_slot(self) -> GuestPtr<GuestPtr<Context>> {
        field!(self.0, ThreadExceptionBlock.context).cast()
    }

    /// The address of the chain of catch records, for `crt::cxxeh::chain`.
    #[cfg(not(target_arch = "x86"))]
    pub(crate) fn chain(self) -> u64 {
        field!(self.0, ThreadExceptionBlock.chain).addr()
    }

    /// The thread's `set_unexpected` handler (D791).
    pub fn unexpected(self) -> FnPtr<UnexpectedHandler> {
        FnPtr::new(field!(self.0, ThreadExceptionBlock.unexpected).read())
    }

    /// Put `handler` in its place, and give the one before it.
    pub fn replace_unexpected(self, handler: FnPtr<UnexpectedHandler>) -> FnPtr<UnexpectedHandler> {
        let old = self.unexpected();
        field!(self.0, ThreadExceptionBlock.unexpected).write(handler.addr());
        old
    }

    /// `terminate()` for `exception`, which leaves code that no C++ exception may
    /// leave: it is the current one by then (native run C2, D1462).
    pub(crate) fn terminate_for<R: Runtime>(self, exception: Raised, context: GuestPtr<Context>) -> ! {
        self.set_current(Current { exception, context });
        R::terminate()
    }

    /// `__uncaught_exceptions()`: how many frames' unwind actions are running,
    /// for whatever they unwind (D796; D1462 for the last part).
    pub fn uncaught(self) -> u64 {
        field!(self.0, ThreadExceptionBlock.unwinding).read()
    }

    /// Where the low half of that count is, what ucrtbase's
    /// `__processing_throw` answers.
    pub fn uncaught_slot(self) -> GuestPtr<i32> {
        field!(self.0, ThreadExceptionBlock.unwinding).cast()
    }

    /// Take one from the count: the actions of a frame are done, or an
    /// exception or a `longjmp` left one of them for good.
    pub(crate) fn stop_unwinding(self) {
        field!(self.0, ThreadExceptionBlock.unwinding).write(self.uncaught().saturating_sub(1));
    }
}

/// A frame's unwind actions running, one in the thread's count until it is
/// dropped. An action that is left by something else than its end never comes
/// back to the drop: the handler of its guarded call takes the one from the
/// count then (D1460), which is why it asks for this.
#[derive(Debug)]
pub(crate) struct Unwinding(ThreadState);

impl Unwinding {
    pub(crate) fn begin(state: ThreadState) -> Unwinding {
        field!(state.0, ThreadExceptionBlock.unwinding).write(state.uncaught().wrapping_add(1));
        Unwinding(state)
    }
}

impl Drop for Unwinding {
    fn drop(&mut self) {
        self.0.stop_unwinding();
    }
}
