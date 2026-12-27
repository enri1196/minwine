//! A catch block from the unwind that reaches it to its end (D165, D168): the
//! consolidation record, the callback's frame with its catch record, and what
//! the callback does before and after the block.
//!
//! An exception object lives until the last catch that handles it ends
//! ([except.throw] of the C++ standard). `try { throw; } catch (...) {}` in a
//! catch block makes a second one for the same object, whose end leaves the
//! object to the first (D1460).

use core::ffi::c_void;
use core::iter::successors;
use core::mem::{offset_of, size_of};

use crt::abi::{CatchRecord, CatchableType, ConsolidationParams};
use crt::cxxeh::chain::{self, Words};
use crt::cxxeh::frame::{self, Catch};
use crt::cxxeh::throw::{CatchObject, catch_object};
use crt::cxxeh::{self, Image};
use guest_common::field;
use guest_common::handle::HModule;
use guest_common::ptr::{GuestPtr, copy, read_u64, write_u64};
use nt_types::NtStatus;
use nt_types::abi::{Context, ExceptionRecord, Teb};

use super::{Dispatch, Guarded, Guest, thrown};
use crate::record::Raised;
use crate::state::{Current, ThreadState};
use crate::{Code, Disposition, FAST_FAIL_FATAL_APP_EXIT, Guards, Program, Runtime, StackFrame, bad, fast_fail};

/// `ConsolidationParams::tag`: minwine's consolidation record, with its
/// [`Format`] in the low byte.
const TAG: u64 = 0x4D57_4548_0000_0000;

/// How many parameters a consolidation record has (D168): the
/// [`ConsolidationParams`].
const PARAMS: u32 = (size_of::<ConsolidationParams>() / 8) as u32;

/// Where the consolidation callback's assembly reads `root` from the
/// record it gets in RCX.
#[doc(hidden)]
pub const ROOT_PARAM: usize =
    offset_of!(ExceptionRecord, exception_information) + offset_of!(ConsolidationParams, root);

const _: () = assert!(PARAMS as usize <= ExceptionRecord::MAXIMUM_PARAMETERS && ROOT_PARAM == 0x20 + 8 * 4);

/// Which of the compiler's two formats a function's tables have.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Format {
    Fh3 = 3,
    Fh4 = 4,
}

/// The unwind to a catch block: what our `STATUS_UNWIND_CONSOLIDATE` record
/// says (D168, D690).
#[derive(Clone, Copy, Debug)]
pub(super) struct Consolidation {
    /// The exception caught, and its context.
    pub exception: Raised,
    context: GuestPtr<Context>,
    /// The frame the unwind stops at, and the state it has while the catch
    /// block runs.
    pub target: GuestPtr<StackFrame>,
    pub state: i32,
    /// The frame that funclets get in RDX.
    root: GuestPtr<StackFrame>,
    funclet: GuestPtr<Code>,
    /// Where the catch object goes, NULL for none, and the type it is caught
    /// as.
    slot: GuestPtr<c_void>,
    catchable: GuestPtr<CatchableType>,
    adjectives: u32,
    /// Where an FH4 catch block continues.
    continuation: Option<u64>,
    /// The target's image.
    image: HModule,
    format: Format,
}

/// The parameters of the consolidation record `record`.
fn params_of(record: GuestPtr<ExceptionRecord>) -> GuestPtr<ConsolidationParams> {
    field!(record, ExceptionRecord.exception_information).cast()
}

impl Consolidation {
    /// What `raised` says if it is one of our records.
    pub fn of(raised: Raised) -> Option<Consolidation> {
        if raised.code() != NtStatus::UNWIND_CONSOLIDATE.to_raw() || raised.parameter_count() < PARAMS {
            return None;
        }
        let p = params_of(raised.record()).read();
        if p.tag & !0xFF != TAG {
            return None;
        }
        Some(Consolidation {
            exception: Raised::at(GuestPtr::new(p.record)),
            context: GuestPtr::new(p.context),
            target: GuestPtr::new(p.target),
            state: p.state as i64 as i32,
            root: GuestPtr::new(p.root),
            funclet: GuestPtr::new(p.funclet),
            slot: GuestPtr::new(p.slot),
            catchable: GuestPtr::new(p.catchable),
            adjectives: p.adjectives as u32,
            continuation: (p.continuation != 0).then_some(p.continuation),
            image: HModule::from_wide(p.image),
            format: if p.format == Format::Fh4 as u64 { Format::Fh4 } else { Format::Fh3 },
        })
    }

    /// The record the callback was called with, which is one of ours.
    fn own(record: GuestPtr<ExceptionRecord>) -> Consolidation {
        Consolidation::of(Raised::at(record)).unwrap_or_else(|| fast_fail(FAST_FAIL_FATAL_APP_EXIT))
    }

    fn to_record(self) -> ExceptionRecord {
        let mut r = ExceptionRecord {
            exception_code: NtStatus::UNWIND_CONSOLIDATE.to_raw(),
            exception_flags: ExceptionRecord::NONCONTINUABLE,
            number_parameters: PARAMS,
            ..ExceptionRecord::default()
        };
        params_of(GuestPtr::of(&mut r)).write(ConsolidationParams {
            callback: crate::ptr::catch_callback().addr(),
            tag: TAG | self.format as u64,
            record: self.exception.record().addr(),
            target: self.target.addr(),
            root: self.root.addr(),
            funclet: self.funclet.addr(),
            slot: self.slot.addr(),
            catchable: self.catchable.addr(),
            adjectives: self.adjectives.into(),
            state: self.state as i64 as u64,
            continuation: self.continuation.unwrap_or(0),
            image: self.image.wide(),
            context: self.context.addr(),
            format: self.format as u64,
        });
        r
    }

    /// Build the catch object in its slot.
    fn build_object<R: Runtime>(&self) {
        let Some(throw) = self.exception.throw() else { return };
        if self.slot.is_null() || self.catchable.is_null() {
            return;
        }
        let mem = Guest::<R>::new(self.exception, GuestPtr::null());
        let thrown = thrown(&mem, throw);
        let ct = (0..thrown.count)
            .map(|i| thrown.catchable(&mem, i).unwrap_or_else(bad))
            .find(|c| c.address == self.catchable.addr())
            .unwrap_or_else(|| fast_fail(FAST_FAIL_FATAL_APP_EXIT));
        match catch_object(&mem, &Program, self.adjectives, &ct, thrown.object).unwrap_or_else(bad) {
            CatchObject::None => {}
            CatchObject::Store(v) => self.slot.cast::<u64>().write(v),
            CatchObject::Copy { src, len } => copy(self.slot.addr(), src, len),
            CatchObject::Construct { copy, src, virtual_base } => Guarded::CopyConstructor {
                code: GuestPtr::new(copy),
                object: self.slot,
                from: GuestPtr::new(src),
                virtual_base,
            }
            .run(Guards::CatchObject),
        }
    }
}

/// Unwind to the catch `c` of `exception`: `RtlUnwindEx` with a consolidation
/// record whose callback runs the catch block (D165, D168). Does not return.
pub(super) fn unwind_to<R: Runtime>(c: &Catch, image: Image, exception: Raised, d: &Dispatch, format: Format) -> ! {
    let mut record = Consolidation {
        exception,
        context: d.context,
        target: GuestPtr::new(c.target_frame),
        state: c.state,
        root: GuestPtr::new(c.root_frame),
        funclet: GuestPtr::new(c.funclet),
        slot: GuestPtr::new(c.catch_object.unwrap_or(0)),
        catchable: GuestPtr::new(c.catchable.map_or(0, |ct| ct.address)),
        adjectives: c.adjectives,
        continuation: c.continuation,
        image: HModule::from_wide(image.base),
        format,
    }
    .to_record();
    let (walk, history) = (d.walk_context(), d.history());
    R::rtl_unwind_ex(GuestPtr::new(c.target_frame), d.control_pc(), GuestPtr::of(&mut record), 0, walk, history);
    fast_fail(FAST_FAIL_FATAL_APP_EXIT)
}

/// The consolidation callback's frame (D168): the outgoing calls' home
/// space, then the catch record. Its `EstablisherFrame` is its RSP after
/// the prologue (`push rbx`, then this size), which keeps RSP 16-byte
/// aligned at its calls.
#[doc(hidden)]
#[repr(C)]
pub struct CatchFrame {
    pub home: [u64; 4],
    pub record: CatchRecord,
}

// Today's frame: the record at RSP + 0x20, 0x60 bytes allocated.
const _: () = assert!(
    size_of::<CatchFrame>() == 0x60
        && offset_of!(CatchFrame, record) == 0x20
        && size_of::<CatchFrame>().is_multiple_of(16)
);

/// The chain's words: the records in callback frames and the block's
/// head (our own memory).
pub(super) struct Records;

impl Words for Records {
    fn get(&self, addr: u64) -> cxxeh::Result<u64> {
        Ok(read_u64(addr))
    }

    fn set(&mut self, addr: u64, v: u64) -> cxxeh::Result<()> {
        write_u64(addr, v);
        Ok(())
    }
}

/// A catch block's record, in the frame of the callback that runs it.
#[derive(Clone, Copy)]
struct Catching(GuestPtr<CatchRecord>);

impl Catching {
    /// The exception it handles.
    fn exception(self) -> Raised {
        Raised::at(GuestPtr::new(field!(self.0, CatchRecord.record).read()))
    }

    /// The object of a C++ one.
    fn object(self) -> Option<GuestPtr<c_void>> {
        let object = GuestPtr::new(field!(self.0, CatchRecord.object).read());
        (!object.is_null()).then_some(object)
    }

    /// The current exception outside it.
    fn previous(self) -> Current {
        Current {
            exception: Raised::at(GuestPtr::new(field!(self.0, CatchRecord.previous).read())),
            context: GuestPtr::new(field!(self.0, CatchRecord.previous_context).read()),
        }
    }

    /// Whether the catch block is running.
    fn is_active(self) -> bool {
        field!(self.0, CatchRecord.status).read() == chain::ACTIVE
    }

    fn set_status(self, status: u64) {
        field!(self.0, CatchRecord.status).write(status);
    }

    /// Start the catch of `c` in the thread `state`, field by field in this
    /// order (D690).
    fn push(self, c: &Consolidation, state: ThreadState) {
        let outside = state.current();
        field!(self.0, CatchRecord.target).write(c.target.addr());
        field!(self.0, CatchRecord.state).write(c.state as i64 as u64);
        field!(self.0, CatchRecord.record).write(c.exception.record().addr());
        field!(self.0, CatchRecord.previous).write(outside.exception.record().addr());
        field!(self.0, CatchRecord.previous_context).write(outside.context.addr());
        self.set_status(chain::ACTIVE);
        field!(self.0, CatchRecord.object).write(c.exception.object().map_or(0, GuestPtr::addr));
        chain::push(&mut Records, state.chain(), self.0.addr()).unwrap_or_else(bad);
        state.set_current(Current { exception: c.exception, context: c.context });
    }

    /// The records of the catches outside it, from the innermost. Each is
    /// further up the stack than the one before it, up to the stack's end: a
    /// block left by a `longjmp` that does not unwind stays on the chain, and
    /// its record holds anything by then.
    fn outer(self) -> impl Iterator<Item = Catching> {
        let end = field!(guest_common::ptr::this_teb(), Teb.stack_base).read();
        let next = move |c: &Catching| {
            let next = field!(c.0, CatchRecord.next).read();
            (next > c.0.addr() && next < nt_types::wide(end)).then(|| Catching(GuestPtr::new(next)))
        };
        successors(next(&self), next).take(chain::MAX_RECORDS as usize)
    }

    /// Whether a catch outside it, still running, handles the same object: an
    /// object rethrown in a catch block and caught there again.
    fn shares_object(self) -> bool {
        self.object().is_some_and(|o| self.outer().any(|c| c.is_active() && c.object() == Some(o)))
    }

    /// The catch is over: destroy the exception's object, unless an outer
    /// catch still has it.
    fn release_object<R: Runtime>(self) {
        if self.shares_object() {
            return;
        }
        let exception = self.exception();
        let Some(throw) = exception.throw().filter(|t| !t.is_rethrow()) else { return };
        let mem = Guest::<R>::new(exception, GuestPtr::null());
        let thrown = thrown(&mem, throw);
        if thrown.destructor != 0 {
            Guarded::Destructor { code: GuestPtr::new(thrown.destructor), object: throw.object }.run(Guards::Exception);
        }
    }
}

/// Before the catch block: build the catch object, push the catch record
/// at `slot`, make the exception current. Returns the funclet.
#[doc(hidden)]
pub extern "system" fn catch_enter<R: Runtime>(
    record: GuestPtr<ExceptionRecord>,
    slot: GuestPtr<CatchRecord>,
) -> GuestPtr<Code> {
    let c = Consolidation::own(record);
    let catching = Catching(slot);
    // An unwind out of a copy constructor must not take what is on the stack for
    // a running catch (D1460).
    catching.set_status(0);
    c.build_object::<R>();
    catching.push(&c, ThreadState::of::<R>());
    c.funclet
}

/// After the catch block returned `ret`: pop the record, destroy the exception,
/// which is still the current one (native run C2, D1462), restore the previous
/// one, and check the continuation.
#[doc(hidden)]
pub extern "system" fn catch_leave<R: Runtime>(
    ret: GuestPtr<Code>,
    slot: GuestPtr<CatchRecord>,
    record: GuestPtr<ExceptionRecord>,
) -> GuestPtr<Code> {
    let state = ThreadState::of::<R>();
    let catching = Catching(slot);
    chain::pop(&mut Records, state.chain(), slot.addr()).unwrap_or_else(bad);
    catching.set_status(0);
    catching.release_object::<R>();
    state.set_current(catching.previous());
    let mem = Guest::<R>::new(Raised::at(GuestPtr::null()), GuestPtr::null());
    let c = Consolidation::own(record);
    let image = Image::from_headers(&mem, c.image.wide()).unwrap_or_else(bad);
    GuestPtr::new(
        frame::continuation(&mem, c.format == Format::Fh4, &image, ret.addr(), c.continuation).unwrap_or_else(bad),
    )
}

/// The handler of the callback's frame: an exception leaves the catch
/// block (D168). Mark the record unwound, destroy the exception, unless the same
/// object is rethrown, and restore the previous one.
#[doc(hidden)]
pub extern "system" fn catch_unwind_handler<R: Runtime>(
    record: GuestPtr<ExceptionRecord>,
    frame: GuestPtr<CatchFrame>,
    _context: GuestPtr<Context>,
    _dispatcher: GuestPtr<c_void>,
) -> Disposition {
    let raised = Raised::at(record);
    let catching = Catching(field!(frame, CatchFrame.record));
    if !raised.is_unwind() || !catching.is_active() {
        return Disposition::ContinueSearch;
    }
    catching.set_status(chain::UNWOUND);
    let leaving = Consolidation::of(raised).and_then(|c| c.exception.object());
    if leaving.is_none() || leaving != catching.object() {
        catching.release_object::<R>();
    }
    ThreadState::of::<R>().set_current(catching.previous());
    Disposition::ContinueSearch
}
