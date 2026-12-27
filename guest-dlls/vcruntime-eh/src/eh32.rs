//! The C++ exception glue of 32-bit code (WoW64, D1150), generic over the
//! DLL's [`Runtime`](crate::Runtime): the frame handler of the x86
//! compilers, the catch blocks it runs, and `__CxxLongjmpUnwind`. The tables
//! are decoded and matched by `crt::cxxeh::x86`.
//!
//! A function's registration `{next, handler, state}` sits just below its
//! saved EBP, with the ESP a catch continues at in the word below it. Its
//! handler is a stub of the program that loads the function's `FuncInfo` into
//! EAX and jumps to the DLL's `__CxxFrameHandler3`, whose entry
//! ([`assembly!`](crate::assembly)) passes it on to [`frame_handler`].
//!
//! While a catch block runs, a [`Running`] of ours heads the chain: its
//! handler ([`catch_handler`]) searches the try blocks written in the catch
//! block, and ends the catch when an exception, a `longjmp` or another unwind
//! leaves it. A copy constructor and an unwind action run behind a registration
//! that looks after the exceptions leaving them ([`guarded`]).
//!
//! An exception object lives until the last catch that handles it ends, which
//! a [`Running`] further out on the chain may be (D1460).
//!
//! The tables are read under the guest-pointer contract (D14): the program's
//! own code names them by address, in no image the handler is told of.

use core::ffi::c_void;
use core::iter::successors;

use crt::abi;
use crt::cxxeh;
use crt::cxxeh::throw::CatchObject;
use crt::cxxeh::x86::{self, FuncInfo, Search, Thrown32};
use guest_common::field;
use guest_common::ptr::{FnPtr, GuestPtr, copy, frame32};
use nt_types::abi::{ExceptionRecord, Teb};

use crate::record::{Raised, Throw};
use crate::state::{Current, ThreadState, Unwinding};
use crate::{Code, Context, Disposition, Guards, Program, Runtime, StackFrame, bad};

/// `EXCEPTION_DISPOSITION handler(PEXCEPTION_RECORD, PVOID frame, PCONTEXT,
/// PVOID dispatcher)`, `__cdecl`.
type Handler = extern "C" fn(
    GuestPtr<ExceptionRecord>,
    GuestPtr<Registration>,
    GuestPtr<Context>,
    GuestPtr<c_void>,
) -> Disposition;

/// `EXCEPTION_REGISTRATION_RECORD`: an entry of the chain `fs:[0]` heads, from
/// the innermost frame outwards.
#[repr(C)]
pub struct Registration {
    next: GuestPtr<Registration>,
    handler: FnPtr<Handler>,
}

/// `fs:[0]`.
fn chain() -> GuestPtr<GuestPtr<Registration>> {
    let teb: GuestPtr<Teb> = guest_common::ptr::this_teb();
    field!(teb, Teb.exception_list).cast()
}

/// The registration of a function with C++ exception handling.
#[repr(C)]
pub struct Function {
    registration: Registration,
    state: i32,
}

/// A function on the stack, by its registration.
#[derive(Clone, Copy)]
struct Frame(GuestPtr<Function>);

impl Frame {
    fn ebp(self) -> GuestPtr<StackFrame> {
        self.0.add(1).cast()
    }

    /// Where it keeps the ESP its catch blocks continue at.
    fn saved_esp(self) -> GuestPtr<u32> {
        GuestPtr::new(self.0.addr() - size_of::<u32>() as u64)
    }

    fn state(self) -> GuestPtr<i32> {
        field!(self.0, Function.state)
    }

    /// Run its unwind actions from its state down to `target`. Each action runs
    /// with the state after it, so an unwind out of one does not repeat it.
    fn unwind_to<R: Runtime>(self, f: &FuncInfo, target: i32) {
        let _counted = Unwinding::begin(ThreadState::of::<R>());
        let current = self.state();
        loop {
            let s = current.read();
            if s <= target {
                break;
            }
            let (to, action) = f.unwind_entry(&Program, s).unwrap_or_else(bad);
            current.write(to);
            if action != 0 {
                guarded::<R>(Guards::Action, || {
                    frame32::call(action, self.ebp().arg());
                });
            }
        }
    }
}

/// Whether `f` was compiled with `/EHs`: what [`FuncInfo::translates`] denies of
/// a function with a `try` block.
fn is_ehs(f: &FuncInfo) -> bool {
    let mut with_try = *f;
    with_try.try_count = 1;
    !with_try.translates()
}

/// The object and the `ThrowInfo` of `throw`, checked.
pub(crate) fn thrown(throw: Throw) -> Thrown32 {
    Thrown32::read(&Program, throw.object.arg(), throw.info.arg()).unwrap_or_else(bad)
}

/// The object thrown by the exception `raised`, `None` for any other than a
/// C++ one and for a `throw;`.
fn thrown_by(raised: Raised) -> Option<Thrown32> {
    raised.throw().filter(|t| !t.is_rethrow()).map(thrown)
}

// ------------------------------------------------------------ guarded calls

/// A registration that looks after the exceptions leaving a call.
#[repr(C)]
struct Guard {
    registration: Registration,
    /// The [`Guards`].
    guards: u32,
}

/// Run `call`, code of the program, and look after the exceptions that leave it
/// (D165) as `guards` says.
fn guarded<R: Runtime>(guards: Guards, call: impl FnOnce()) {
    let next = chain().read();
    let mut guard = Guard {
        registration: Registration { next, handler: FnPtr::of(guard_handler::<R> as Handler) },
        guards: guards as u32,
    };
    chain().write(GuestPtr::of(&mut guard).cast());
    call();
    chain().write(next);
}

/// The handler of a [`Guard`]. An unwind action left by a structured exception
/// or a `longjmp` is not coming back to [`Frame::unwind_to`], which would have
/// ended the count (D1460).
extern "C" fn guard_handler<R: Runtime>(
    record: GuestPtr<ExceptionRecord>,
    registration: GuestPtr<Registration>,
    context: GuestPtr<Context>,
    _dispatcher: GuestPtr<c_void>,
) -> Disposition {
    let raised = Raised::at(record);
    let guards = field!(registration.cast::<Guard>(), Guard.guards).read();
    if raised.is_unwind() {
        if guards == Guards::Action as u32 {
            ThreadState::of::<R>().stop_unwinding();
        }
    } else if guards == Guards::CatchObject as u32 {
        if !R::COPY_FAILS_AT_ONCE {
            // The constructor's own frames end first.
            R::rtl_unwind(registration, record);
        }
        R::copy_failed();
    } else if raised.code() == cxxeh::CXX_CODE {
        ThreadState::of::<R>().terminate_for::<R>(raised, context);
    }
    Disposition::ContinueSearch
}

// ------------------------------------------------------------ the frame handler

/// The handler of a function's registration, with its `FuncInfo` (from EAX).
#[doc(hidden)]
pub extern "C" fn frame_handler<R: Runtime>(
    record: GuestPtr<ExceptionRecord>,
    function: GuestPtr<Function>,
    context: GuestPtr<Context>,
    _dispatcher: GuestPtr<c_void>,
    info: GuestPtr<abi::FuncInfo>,
) -> Disposition {
    let f = FuncInfo::read(&Program, info.arg()).unwrap_or_else(bad);
    let (raised, frame) = (Raised::at(record), Frame(function));
    if raised.is_unwind() {
        if !is_ehs(&f) || raised.unwinds_ehs() {
            frame.unwind_to::<R>(&f, -1);
        }
        return Disposition::ContinueSearch;
    }
    search::<R>(raised, context, Place { frame, info, inside: None, registration: function.cast() }, &f)
}

/// A registration being searched: the function's, or that of one of its
/// catches running.
#[derive(Clone, Copy)]
struct Place {
    frame: Frame,
    info: GuestPtr<abi::FuncInfo>,
    /// The try block whose catch is running.
    inside: Option<u32>,
    registration: GuestPtr<Registration>,
}

/// The search phase of one registration. Does not return for a catch.
fn search<R: Runtime>(raised: Raised, context: GuestPtr<Context>, at: Place, f: &FuncInfo) -> Disposition {
    let mut exception = raised;
    let throw = raised.throw();
    if throw.is_some_and(Throw::is_rethrow) {
        // `throw;` (D165): the current exception. With none it goes on to the
        // next frame, unhandled in the end (native runs C3 and C4, D1462).
        exception = ThreadState::of::<R>().current().exception;
        if exception.is_none() {
            return Disposition::ContinueSearch;
        }
    }
    if throw.is_none() && f.translates() {
        crate::translate::<R>(raised, context);
    }
    let t = thrown_by(exception);
    match x86::search(&Program, f, at.frame.state().read(), at.inside, t.as_ref()).unwrap_or_else(bad) {
        Search::ContinueSearch => Disposition::ContinueSearch,
        Search::Terminate => R::terminate(),
        Search::Catch(c) => run_catch::<R>(&c, exception, context, at, f),
    }
}

// ------------------------------------------------------------ a catch block

/// A catch block running: its registration, heading the chain meanwhile, and
/// what to put back when it ends.
#[repr(C)]
struct Running {
    registration: Registration,
    function: GuestPtr<Function>,
    info: GuestPtr<abi::FuncInfo>,
    try_index: u32,
    /// The function's [`saved_esp`](Frame::saved_esp), which a try block in
    /// the catch block changes.
    esp: u32,
    /// The exception caught, and the current one before it.
    exception: GuestPtr<ExceptionRecord>,
    previous: GuestPtr<ExceptionRecord>,
    previous_context: GuestPtr<Context>,
}

/// A [`Running`] on the stack.
#[derive(Clone, Copy)]
struct Catching(GuestPtr<Running>);

impl Catching {
    fn exception(self) -> Raised {
        Raised::at(field!(self.0, Running.exception).read())
    }

    /// The current exception outside it.
    fn previous(self) -> Current {
        Current {
            exception: Raised::at(field!(self.0, Running.previous).read()),
            context: field!(self.0, Running.previous_context).read(),
        }
    }

    fn handler(self) -> FnPtr<Handler> {
        field!(self.0.cast::<Registration>(), Registration.handler).read()
    }

    /// The catches of this runtime that run outside it: the entries of the
    /// chain with the same handler. An entry is further up the stack than the
    /// one before it, up to the stack's end.
    fn outer(self) -> impl Iterator<Item = Catching> {
        let end = field!(guest_common::ptr::this_teb(), Teb.stack_base).read();
        let next = move |at: &GuestPtr<Registration>| {
            let next = field!(*at, Registration.next).read();
            (next.addr() > at.addr() && next.addr() < nt_types::wide(end)).then_some(next)
        };
        let handler = self.handler();
        successors(next(&self.0.cast()), next).map(|r| Catching(r.cast())).filter(move |c| c.handler() == handler)
    }

    /// Whether a catch outside it handles the same object: an object rethrown
    /// in a catch block and caught there again.
    fn shares_object(self) -> bool {
        self.exception().object().is_some_and(|o| self.outer().any(|c| c.exception().object() == Some(o)))
    }

    /// The catch is over: destroy the exception's object, unless an outer
    /// catch still has it. A C++ exception may leave its destructor (native run
    /// C2, D1462).
    fn release_object<R: Runtime>(self) {
        if self.shares_object() {
            return;
        }
        if let Some(t) = thrown_by(self.exception())
            && t.destructor != 0
        {
            frame32::call_this(t.destructor, t.object, &[]);
        }
    }
}

/// Unwind to the function, build the catch object, run the catch block, end
/// the exception and go on in the function.
fn run_catch<R: Runtime>(c: &x86::Catch, exception: Raised, context: GuestPtr<Context>, at: Place, f: &FuncInfo) -> ! {
    // The frames inside, told of the exception that ends them.
    R::rtl_unwind(at.registration, exception.record());
    let flags = field!(exception.record(), ExceptionRecord.exception_flags);
    flags.write(flags.read() & !ExceptionRecord::UNWIND);
    let frame = at.frame;
    frame.unwind_to::<R>(f, c.low);
    frame.state().write(c.state);
    if let Some((offset, object)) = c.object {
        let slot = GuestPtr::<c_void>::new(frame.ebp().arg().wrapping_add_signed(offset).into());
        match object {
            CatchObject::None => {}
            CatchObject::Store(v) => slot.cast::<u32>().write(v as u32),
            CatchObject::Copy { src, len } => copy(slot.addr(), src, len),
            CatchObject::Construct { copy, src, virtual_base } => guarded::<R>(Guards::CatchObject, || {
                // `T(const T &)`, and whether to construct the virtual bases.
                let args = [src as u32, 1];
                frame32::call_this(copy as u32, slot.arg(), if virtual_base { &args } else { &args[..1] });
            }),
        }
    }
    let state = ThreadState::of::<R>();
    let outside = state.current();
    let next = chain().read();
    let mut running = Running {
        registration: Registration { next, handler: FnPtr::of(catch_handler::<R> as Handler) },
        function: frame.0,
        info: at.info,
        try_index: c.try_index,
        esp: frame.saved_esp().read(),
        exception: exception.record(),
        previous: outside.exception.record(),
        previous_context: outside.context,
    };
    let catching = Catching(GuestPtr::of(&mut running));
    state.set_current(Current { exception, context });
    chain().write(catching.0.cast());
    let continuation = GuestPtr::<Code>::new(frame32::call(c.funclet, frame.ebp().arg()).into());
    chain().write(next);
    let esp = field!(catching.0, Running.esp).read();
    frame.saved_esp().write(esp);
    state.set_current(catching.previous());
    catching.release_object::<R>();
    frame32::enter(continuation.arg(), frame.ebp().arg(), esp)
}

/// The handler of a [`Running`].
extern "C" fn catch_handler<R: Runtime>(
    record: GuestPtr<ExceptionRecord>,
    registration: GuestPtr<Registration>,
    context: GuestPtr<Context>,
    _dispatcher: GuestPtr<c_void>,
) -> Disposition {
    let running = registration.cast::<Running>();
    let raised = Raised::at(record);
    let frame = Frame(field!(running, Running.function).read());
    if !raised.is_unwind() {
        let info = field!(running, Running.info).read();
        let inside = Some(field!(running, Running.try_index).read());
        let f = FuncInfo::read(&Program, info.arg()).unwrap_or_else(bad);
        return search::<R>(raised, context, Place { frame, info, inside, registration }, &f);
    }
    // The catch ends. A rethrown object lives on.
    let catching = Catching(running);
    frame.saved_esp().write(field!(running, Running.esp).read());
    ThreadState::of::<R>().set_current(catching.previous());
    if raised.object() != catching.exception().object() {
        catching.release_object::<R>();
    }
    Disposition::ContinueSearch
}

// ------------------------------------------------------------ longjmp

/// `_JUMP_BUFFER` (`setjmp.h`, x86), as `_setjmp3` fills it for a function with
/// C++ exception handling.
#[repr(C)]
pub struct JumpBuffer {
    /// EBP, EBX, EDI, ESI, ESP and EIP.
    pub registers: [u32; 6],
    /// `Registration`.
    pub function: GuestPtr<Function>,
    /// `TryLevel`: the state it called `setjmp` in.
    pub state: i32,
    pub cookie: u32,
    /// `UnwindFunc`: `__CxxLongjmpUnwind`.
    pub unwind: u32,
    /// `UnwindData[0]`.
    pub info: GuestPtr<abi::FuncInfo>,
    pub unwind_data: [u32; 5],
}

const _: () = assert!(
    size_of::<JumpBuffer>() == 64
        && core::mem::offset_of!(JumpBuffer, function) == 24
        && core::mem::offset_of!(JumpBuffer, state) == 28
        && core::mem::offset_of!(JumpBuffer, info) == 40
);

/// `__CxxLongjmpUnwind(jmp_buf)`, the unwind function `_setjmp3` keeps for a
/// function with C++ exception handling: its actions down to the state it
/// called `setjmp` in.
pub fn longjmp_unwind<R: Runtime>(buffer: GuestPtr<JumpBuffer>) {
    let f = FuncInfo::read(&Program, field!(buffer, JumpBuffer.info).read().arg()).unwrap_or_else(bad);
    let frame = Frame(field!(buffer, JumpBuffer.function).read());
    frame.unwind_to::<R>(&f, field!(buffer, JumpBuffer.state).read());
}
