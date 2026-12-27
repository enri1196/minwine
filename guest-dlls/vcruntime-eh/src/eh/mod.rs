//! The C++ exception glue both vcruntime DLLs share (M8b Task 14, D165,
//! D168): the frame handler's two phases, the catch callback's steps and
//! the guarded caller's handler, each generic over the DLL's
//! [`Runtime`](crate::Runtime), which gives the thread block, `terminate`
//! and the two ntdll calls. The tables are decoded and matched by
//! `crt::cxxeh`; [`memory`] reads guest memory for it (checked: the
//! thread's stack, loaded images, the record and context the handler was
//! given), and [`Guarded`] calls guest code.
//!
//! Bad metadata is a fast fail (`FAST_FAIL_FATAL_APP_EXIT`): the handler
//! never continues a search past a table it could not read (D165).

mod catching;
mod memory;

use core::ffi::c_void;
use core::mem::{offset_of, size_of};

use crt::cxxeh::chain;
use crt::cxxeh::fh3::FuncInfo;
use crt::cxxeh::frame::{self, Env, Exception, Frame, Search, Target};
use crt::cxxeh::throw::Thrown;
use crt::cxxeh::{self, Action, Image, Mem, Tables};
use guest_common::field;
use guest_common::ptr::GuestPtr;
use nt_types::abi::{Context, DispatcherContext, ExceptionRecord, RuntimeFunction};

pub use catching::{CatchFrame, Format, ROOT_PARAM, catch_enter, catch_leave, catch_unwind_handler};
pub use memory::Guest;

use catching::{Consolidation, Records};

use crate::record::{Raised, Throw};
use crate::state::{ThreadState, Unwinding};
use crate::{Code, Disposition, Runtime, StackFrame, UnwindHistoryTable, bad};

/// The object and the `ThrowInfo` of `throw`, checked.
pub(crate) fn thrown(mem: &impl Mem, throw: Throw) -> Thrown {
    Thrown::read(mem, throw.object.addr(), throw.info.addr(), throw.image.wide()).unwrap_or_else(bad)
}

// ------------------------------------------------------------ guarded calls

/// Code of the program that no C++ exception may leave (D165), with what it
/// is called with.
#[derive(Clone, Copy, Debug)]
enum Guarded {
    /// `~T()`.
    Destructor { code: GuestPtr<Code>, object: GuestPtr<c_void> },
    /// `T(const T &)`, told to construct the virtual bases too if the type has
    /// some.
    CopyConstructor { code: GuestPtr<Code>, object: GuestPtr<c_void>, from: GuestPtr<c_void>, virtual_base: bool },
    /// An unwind action that is a funclet of the function in `frame`.
    Cleanup { code: GuestPtr<Code>, frame: GuestPtr<StackFrame> },
}

impl Guarded {
    /// Call it, for a frame `unwinding` for a thrown exception if it is.
    fn run(self, unwinding: Option<&Unwinding>) {
        let (code, args) = match self {
            Guarded::Destructor { code, object } => (code, [object.addr(), 0, 0]),
            Guarded::CopyConstructor { code, object, from, virtual_base } => {
                (code, [object.addr(), from.addr(), virtual_base.into()])
            }
            Guarded::Cleanup { code, frame } => (code, [0, frame.addr(), 0]),
        };
        crate::ptr::guarded_call(code, args, unwinding.is_some());
    }
}

/// The guarded caller's frame: the call's home space, then whether the thread
/// counts the frame it unwinds (D1460). Its `EstablisherFrame` is its RSP after
/// the prologue, whose size this is.
#[doc(hidden)]
#[repr(C)]
pub struct GuardFrame {
    pub home: [u64; 4],
    pub counted: u64,
}

// The return address is above it, so RSP is 16-byte aligned at the call.
const _: () = assert!(size_of::<GuardFrame>() == 0x28 && offset_of!(GuardFrame, counted) == 0x20);

/// The handler of the guarded caller's frame: a C++ exception leaving a
/// copy constructor, destructor or unwind action terminates (D165). A
/// structured one or a `longjmp` may leave it: then it is not coming back to
/// [`handle`], which would have ended the count (D1460).
#[doc(hidden)]
pub extern "system" fn guard_handler<R: Runtime>(
    record: GuestPtr<ExceptionRecord>,
    frame: GuestPtr<GuardFrame>,
    _context: GuestPtr<Context>,
    _dispatcher: GuestPtr<DispatcherContext>,
) -> Disposition {
    let raised = Raised::at(record);
    if raised.is_unwind() {
        if field!(frame, GuardFrame.counted).read() != 0 {
            ThreadState::of::<R>().stop_unwinding();
        }
    } else if raised.code() == cxxeh::CXX_CODE {
        R::terminate();
    }
    Disposition::ContinueSearch
}

// ------------------------------------------------------------ the frame handler

/// What ntdll calls a frame's handler with.
#[derive(Clone, Copy, Debug)]
pub struct Dispatch {
    pub exception: Raised,
    pub frame: GuestPtr<StackFrame>,
    pub context: GuestPtr<Context>,
    pub dispatcher: GuestPtr<DispatcherContext>,
}

impl Dispatch {
    pub fn new(
        record: GuestPtr<ExceptionRecord>,
        frame: GuestPtr<StackFrame>,
        context: GuestPtr<Context>,
        dispatcher: GuestPtr<DispatcherContext>,
    ) -> Dispatch {
        Dispatch { exception: Raised::at(record), frame, context, dispatcher }
    }

    /// The image the frame's function is in.
    pub fn image(&self, mem: &impl Mem) -> Image {
        Image::from_headers(mem, field!(self.dispatcher, DispatcherContext.image_base).read()).unwrap_or_else(bad)
    }

    /// The RVA of the function's tables, which its handler data is.
    pub fn tables(&self) -> u32 {
        GuestPtr::<u32>::new(field!(self.dispatcher, DispatcherContext.handler_data).read()).read()
    }

    /// Where the frame's function entry starts in `image`.
    pub fn function_start(&self, image: &Image) -> u64 {
        let entry = GuestPtr::new(field!(self.dispatcher, DispatcherContext.function_entry).read());
        image.base + u64::from(field!(entry, RuntimeFunction.begin_address).read())
    }

    fn control_pc(&self) -> GuestPtr<Code> {
        GuestPtr::new(field!(self.dispatcher, DispatcherContext.control_pc).read())
    }

    /// The context ntdll walks the stack with.
    fn walk_context(&self) -> GuestPtr<Context> {
        GuestPtr::new(field!(self.dispatcher, DispatcherContext.context_record).read())
    }

    fn history(&self) -> GuestPtr<UnwindHistoryTable> {
        GuestPtr::new(field!(self.dispatcher, DispatcherContext.history_table).read())
    }

    /// `ScopeIndex`, language-handler scratch that ntdll copies on a collision
    /// (D208).
    fn scope_index(&self) -> GuestPtr<u32> {
        field!(self.dispatcher, DispatcherContext.scope_index)
    }
}

/// The engine's environment for one frame.
struct FrameEnv<'a, R> {
    mem: Guest<R>,
    dispatch: &'a Dispatch,
    /// Set while the frame's actions run for a thrown exception.
    unwinding: Option<Unwinding>,
}

impl<R: Runtime> Mem for FrameEnv<'_, R> {
    fn read(&self, addr: u64, buf: &mut [u8]) -> bool {
        self.mem.read(addr, buf)
    }
}

impl<R: Runtime> Env for FrameEnv<'_, R> {
    fn record_state(&self, frame: u64) -> Option<i32> {
        chain::state(&Records, ThreadState::of::<R>().chain(), frame).unwrap_or_else(bad)
    }

    fn consume_records(&mut self, frame: u64) {
        chain::consume(&mut Records, ThreadState::of::<R>().chain(), frame).unwrap_or_else(bad)
    }

    fn collided_state(&self) -> Option<i32> {
        if self.dispatch.exception.flags() & ExceptionRecord::COLLIDED_UNWIND == 0 {
            return None;
        }
        // Zero means no action has started; encode -1 as 1 so the final
        // action is also skipped when it collides.
        frame::decode_unwind_state(self.dispatch.scope_index().read()).unwrap_or_else(bad)
    }

    fn save_unwind_state(&mut self, state: i32) {
        self.dispatch.scope_index().write(frame::encode_unwind_state(state).unwrap_or_else(bad));
    }

    fn call_action(&mut self, action: Action, root: u64) {
        let at = |offset: i32| GuestPtr::<c_void>::new(root.wrapping_add(offset as i64 as u64));
        let call = match action {
            Action::None => return,
            Action::Funclet(f) => Guarded::Cleanup { code: GuestPtr::new(f), frame: GuestPtr::new(root) },
            Action::DtorObject(f, offset) => Guarded::Destructor { code: GuestPtr::new(f), object: at(offset) },
            Action::DtorPointer(f, offset) => {
                Guarded::Destructor { code: GuestPtr::new(f), object: at(offset).cast::<GuestPtr<c_void>>().read() }
            }
        };
        call.run(self.unwinding.as_ref());
    }
}

/// The exception a search is for, with a rethrow replaced by the current
/// exception.
fn exception_of<R: Runtime>(mem: &Guest<R>, mut raised: Raised) -> (Raised, Exception) {
    if raised.throw().is_some_and(Throw::is_rethrow) {
        // `throw;` (D165): the current exception, or terminate.
        raised = ThreadState::of::<R>().current().exception;
        if raised.is_none() {
            R::terminate();
        }
    }
    let Some(throw) = raised.throw() else { return (raised, Exception::Other) };
    (raised, Exception::Cxx(thrown(mem, throw)))
}

/// The search and unwind phases for one frame of either format (FH3 here,
/// FH4 in vcruntime140_1 with the same steps).
pub fn handle<R: Runtime, T: Tables>(t: &T, image: Image, d: &Dispatch, format: Format) -> Disposition {
    let raised = d.exception;
    let mut env = FrameEnv { mem: Guest::<R>::new(raised, d.context), dispatch: d, unwinding: None };
    let f = Frame { pc: d.control_pc().addr(), establisher: d.frame.addr(), function_start: d.function_start(&image) };
    if raised.is_unwind() {
        let ours = Consolidation::of(raised);
        let target = match ours {
            _ if raised.flags() & ExceptionRecord::TARGET_UNWIND == 0 => Target::PassThrough,
            Some(c) if c.target == d.frame => Target::State(c.state),
            _ => Target::Ip(field!(d.dispatcher, DispatcherContext.target_ip).read()),
        };
        // D796: `__uncaught_exceptions` counts the frames whose unwind
        // actions run for a thrown C++ exception: to a catch block (our
        // consolidation record over the C++ record) or to an SEH handler
        // (the C++ record itself). A longjmp or an SEH exception is not a
        // thrown exception (Learn's `uncaught_exception`).
        if raised.is_cxx() || ours.is_some_and(|c| c.exception.is_cxx()) {
            env.unwinding = Some(Unwinding::begin(ThreadState::of::<R>()));
        }
        frame::unwind(&mut env, t, &f, target).unwrap_or_else(bad);
        return Disposition::ContinueSearch;
    }
    let throw = raised.throw();
    if throw.is_none() && t.try_count() != 0 && !t.ehs() {
        crate::translate::<R>(raised, d.context);
    }
    if R::EMPTY_THROW_PASSES
        && throw.is_some_and(Throw::is_rethrow)
        && ThreadState::of::<R>().current().exception.is_none()
    {
        return Disposition::ContinueSearch;
    }
    let (exception, kind) = exception_of(&env.mem, raised);
    match frame::search(&env, t, &f, &kind).unwrap_or_else(bad) {
        Search::ContinueSearch => Disposition::ContinueSearch,
        Search::Terminate => R::terminate(),
        Search::Catch(c) => catching::unwind_to::<R>(&c, image, exception, d, format),
    }
}

/// The FH3 frame handler, `__CxxFrameHandler3` (D165).
pub fn frame_handler3<R: Runtime>(d: &Dispatch) -> Disposition {
    let mem = Guest::<R>::new(d.exception, d.context);
    let image = d.image(&mem);
    let fi = FuncInfo::read(&mem, image, d.tables()).unwrap_or_else(bad);
    handle::<R, _>(&fi, image, d, Format::Fh3)
}
