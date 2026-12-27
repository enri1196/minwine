//! The C++ exception glue both vcruntime DLLs share (M8b Task 14, D165,
//! D168): the frame handler's two phases, the catch callback's steps and
//! the guarded caller's handler, each generic over the DLL's
//! [`Runtime`](crate::Runtime), which gives the thread block, `terminate`
//! and the two ntdll calls. The tables are decoded and matched by
//! `crt::cxxeh`; this file reads guest memory for it (checked: the
//! thread's stack, loaded images, the record and context the handler was
//! given) and calls guest code.
//!
//! Bad metadata is a fast fail (`FAST_FAIL_FATAL_APP_EXIT`): the handler
//! never continues a search past a table it could not read (D165).

use core::cell::Cell;
use core::marker::PhantomData;
use core::mem::{offset_of, size_of};

use crate::bad;
use crt::abi::{CatchRecord, ConsolidationParams, ThreadExceptionBlock};
use crt::cxxeh::chain::{self, Words};
use crt::cxxeh::fh3::FuncInfo;
use crt::cxxeh::frame::{self, Catch, Env, Exception, Frame, Search, Target};
use crt::cxxeh::throw::{CatchObject, Thrown, catch_object};
use crt::cxxeh::{self, Action, Image, Mem, Tables};
use guest_common::field;
use guest_common::ptr::{GuestImage, GuestPtr, GuestSlice, addr_of, copy, read_u32, read_u64, write_u64};
use nt_types::NtStatus;
use nt_types::abi::{Context, DispatcherContext, ExceptionRecord, Teb, disposition as disp};
use pe_core::image::{ImageHeaders, Infallibly};

use crate::Runtime;
use crate::ptr::{FAST_FAIL_FATAL_APP_EXIT, fast_fail, guarded_call};

// ------------------------------------------------------------ the record

/// `ConsolidationParams::tag`: minwine's consolidation record, and its
/// format.
pub const TAG: u64 = 0x4D57_4548_0000_0000;

/// How many parameters a consolidation record has (D168): the
/// [`ConsolidationParams`].
const PARAMS: u32 = (size_of::<ConsolidationParams>() / 8) as u32;

/// The `EXCEPTION_RECORD` at `record`.
fn record_at(record: u64) -> GuestPtr<ExceptionRecord> {
    GuestPtr::new(record)
}

/// The `DISPATCHER_CONTEXT` at `dc`.
fn dispatcher_at(dc: u64) -> GuestPtr<DispatcherContext> {
    GuestPtr::new(dc)
}

/// `ExceptionInformation[i]` of `record`.
pub fn param_of(record: u64, i: usize) -> u64 {
    GuestSlice::from(field!(record_at(record), ExceptionRecord.exception_information)).get(i)
}

/// The parameters of the consolidation record `record` (D168, D690).
fn params_of(record: u64) -> GuestPtr<ConsolidationParams> {
    field!(record_at(record), ExceptionRecord.exception_information).cast()
}

/// Where the consolidation callback's assembly reads `root` from the
/// record it gets in RCX.
#[doc(hidden)]
pub const ROOT_PARAM: usize =
    offset_of!(ExceptionRecord, exception_information) + offset_of!(ConsolidationParams, root);

const _: () = assert!(PARAMS as usize <= ExceptionRecord::MAXIMUM_PARAMETERS && ROOT_PARAM == 0x20 + 8 * 4);

pub fn is_cxx(record: u64) -> bool {
    let r = record_at(record);
    field!(r, ExceptionRecord.exception_code).read() == cxxeh::CXX_CODE
        && field!(r, ExceptionRecord.number_parameters).read() == cxxeh::CXX_PARAMETERS
        && (cxxeh::MAGIC_FIRST..=cxxeh::MAGIC_LAST).contains(&param_of(record, 0))
}

/// Is `record` one of our consolidation records?
fn is_ours(record: u64) -> bool {
    let r = record_at(record);
    field!(r, ExceptionRecord.exception_code).read() == NtStatus::UNWIND_CONSOLIDATE.to_raw()
        && field!(r, ExceptionRecord.number_parameters).read() >= PARAMS
        && field!(params_of(record), ConsolidationParams.tag).read() & !0xFF == TAG
}

/// [`crate::is_type_of`].
pub(crate) fn is_type_of(record: u64, td: u64) -> Option<bool> {
    if record == 0 || !is_cxx(record) || param_of(record, 2) == 0 {
        return None;
    }
    let thrown = Thrown::read(&Pointee, param_of(record, 1), param_of(record, 2), param_of(record, 3));
    Some(thrown.and_then(|t| t.is_a(&Pointee, td)).unwrap_or_else(bad))
}

/// The thrown object of a C++ exception record, 0 for any other.
fn object_of(record: u64) -> u64 {
    if record != 0 && is_cxx(record) { param_of(record, 1) } else { 0 }
}

// ------------------------------------------------------------ memory

/// Guest memory the engine may read: the thread's stack, any loaded image,
/// and the record and context it was given (D165's checked reads).
pub struct Guest<R> {
    stack: (u64, u64),
    trusted: [(u64, u64); 2],
    image: Cell<(u64, u64)>,
    runtime: PhantomData<fn() -> R>,
}

/// The base and size of the loaded image holding `addr`.
fn image_of<R: Runtime>(addr: u64) -> Option<(u64, u64)> {
    let mut base = 0u64;
    if R::rtl_pc_to_file_header(addr, addr_of(&mut base)) == 0 {
        return None;
    }
    let nt = base + u64::from(ImageHeaders::e_lfanew(&GuestImage, base).infallible());
    Some((base, u64::from(ImageHeaders::new(&GuestImage, nt).size_of_image().infallible())))
}

impl<R: Runtime> Guest<R> {
    pub fn new(record: u64, context: u64) -> Guest<R> {
        let t = guest_common::ptr::this_teb();
        let stack = (field!(t, Teb.stack_limit).read(), field!(t, Teb.stack_base).read());
        Guest {
            stack,
            trusted: [(record, size_of::<ExceptionRecord>() as u64), (context, size_of::<Context>() as u64)],
            image: Cell::new((0, 0)),
            runtime: PhantomData,
        }
    }

    fn readable(&self, addr: u64, end: u64) -> bool {
        let inside = |(b, n): (u64, u64)| n != 0 && addr >= b && end <= b + n;
        if (addr >= self.stack.0 && end <= self.stack.1) || self.trusted.iter().any(|&t| inside(t)) {
            return true;
        }
        if inside(self.image.get()) {
            return true;
        }
        match image_of::<R>(addr) {
            Some(i) => {
                self.image.set(i);
                inside(i)
            }
            None => false,
        }
    }
}

impl<R: Runtime> Mem for Guest<R> {
    fn read(&self, addr: u64, buf: &mut [u8]) -> bool {
        let Some(end) = addr.checked_add(buf.len() as u64) else { return false };
        if !self.readable(addr, end) {
            return false;
        }
        copy(buf.as_mut_ptr() as u64, addr, buf.len() as u64);
        true
    }
}

/// The memory a thrown pointer points to: the program's own pointer, read
/// under the guest-pointer contract (D14), as Windows does.
struct Pointee;

impl Mem for Pointee {
    fn read(&self, addr: u64, buf: &mut [u8]) -> bool {
        copy(buf.as_mut_ptr() as u64, addr, buf.len() as u64);
        true
    }
}

/// The chain's words: the records in callback frames and the block's
/// head (our own memory).
struct Records;

impl Words for Records {
    fn get(&self, addr: u64) -> cxxeh::Result<u64> {
        Ok(read_u64(addr))
    }

    fn set(&mut self, addr: u64, v: u64) -> cxxeh::Result<()> {
        write_u64(addr, v);
        Ok(())
    }
}

/// The calling thread's exception block (D168, D690).
fn block<R: Runtime>() -> GuestPtr<ThreadExceptionBlock> {
    GuestPtr::new(R::block())
}

/// The address of the chain's head, the block's `chain`.
fn head<R: Runtime>() -> u64 {
    field!(block::<R>(), ThreadExceptionBlock.chain).addr()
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

/// The catch record in the callback frame whose `EstablisherFrame` is
/// `frame`.
fn catch_record_at(frame: u64) -> GuestPtr<CatchRecord> {
    field!(GuestPtr::<CatchFrame>::new(frame), CatchFrame.record)
}

// ------------------------------------------------------------ the frame handler

/// The engine's environment for one frame.
struct FrameEnv<R> {
    mem: Guest<R>,
    dc: u64,
    collided: bool,
}

impl<R: Runtime> Mem for FrameEnv<R> {
    fn read(&self, addr: u64, buf: &mut [u8]) -> bool {
        self.mem.read(addr, buf)
    }
}

impl<R: Runtime> Env for FrameEnv<R> {
    fn record_state(&self, frame: u64) -> Option<i32> {
        chain::state(&Records, head::<R>(), frame).unwrap_or_else(bad)
    }

    fn consume_records(&mut self, frame: u64) {
        chain::consume(&mut Records, head::<R>(), frame).unwrap_or_else(bad)
    }

    fn collided_state(&self) -> Option<i32> {
        if !self.collided {
            return None;
        }
        // ScopeIndex is language-handler scratch, copied by ntdll on a
        // collision (D208). Zero means no action has started; encode -1
        // as 1 so the final action is also skipped when it collides.
        let index = field!(dispatcher_at(self.dc), DispatcherContext.scope_index).read();
        frame::decode_unwind_state(index).unwrap_or_else(bad)
    }

    fn save_unwind_state(&mut self, state: i32) {
        let index = frame::encode_unwind_state(state).unwrap_or_else(bad);
        field!(dispatcher_at(self.dc), DispatcherContext.scope_index).write(index);
    }

    fn call_action(&mut self, action: Action, root: u64) {
        match action {
            Action::None => {}
            Action::Funclet(f) => {
                guarded_call(f, 0, root, 0);
            }
            Action::DtorObject(f, off) => {
                guarded_call(f, root.wrapping_add(off as i64 as u64), 0, 0);
            }
            Action::DtorPointer(f, off) => {
                let object = GuestPtr::<u64>::new(root.wrapping_add(off as i64 as u64)).read();
                guarded_call(f, object, 0, 0);
            }
        }
    }
}

/// The exception a search is for, with a rethrow replaced by the current
/// exception: (its record, what it is).
fn exception_of<R: Runtime>(mem: &Guest<R>, record: u64) -> (u64, Exception) {
    if !is_cxx(record) {
        return (record, Exception::Other);
    }
    let mut r = record;
    if param_of(r, 2) == 0 {
        // `throw;` (D165): the current exception, or terminate.
        r = field!(block::<R>(), ThreadExceptionBlock.current).read();
        if r == 0 {
            R::terminate();
        }
        if !is_cxx(r) {
            return (r, Exception::Other);
        }
    }
    let thrown = Thrown::read(mem, param_of(r, 1), param_of(r, 2), param_of(r, 3)).unwrap_or_else(bad);
    (r, Exception::Cxx(thrown))
}

/// The search and unwind phases for one frame of either format (FH3 here,
/// FH4 in vcruntime140_1 with the same steps).
pub fn handle<R: Runtime, T: Tables>(
    t: &T,
    image: Image,
    record: u64,
    frame: u64,
    context: u64,
    dc: u64,
    format: u64,
) -> u32 {
    let flags = field!(record_at(record), ExceptionRecord.exception_flags).read();
    let mut env =
        FrameEnv { mem: Guest::<R>::new(record, context), dc, collided: flags & ExceptionRecord::COLLIDED_UNWIND != 0 };
    let d = dispatcher_at(dc);
    let entry = field!(d, DispatcherContext.function_entry).read();
    let f = Frame {
        pc: field!(d, DispatcherContext.control_pc).read(),
        establisher: frame,
        function_start: image.base + read_u32(entry) as u64,
    };
    if flags & ExceptionRecord::UNWIND != 0 {
        let target = if flags & ExceptionRecord::TARGET_UNWIND == 0 {
            Target::PassThrough
        } else if is_ours(record) && field!(params_of(record), ConsolidationParams.target).read() == frame {
            Target::State(field!(params_of(record), ConsolidationParams.state).read() as i64 as i32)
        } else {
            Target::Ip(field!(d, DispatcherContext.target_ip).read())
        };
        // D796: `__uncaught_exceptions` counts the frames whose unwind
        // actions run for a thrown C++ exception: to a catch block (our
        // consolidation record over the C++ record) or to an SEH handler
        // (the C++ record itself). A longjmp or an SEH exception is not a
        // thrown exception (Learn's `uncaught_exception`). An action that
        // leaves by a C++ exception terminates (the guarded caller), so
        // the count is restored on every return.
        let thrown =
            is_cxx(record) || (is_ours(record) && is_cxx(field!(params_of(record), ConsolidationParams.record).read()));
        let unwinding = field!(block::<R>(), ThreadExceptionBlock.unwinding);
        if thrown {
            unwinding.write(unwinding.read().wrapping_add(1));
        }
        frame::unwind(&mut env, t, &f, target).unwrap_or_else(bad);
        if thrown {
            unwinding.write(unwinding.read().saturating_sub(1));
        }
        return disp::CONTINUE_SEARCH;
    }
    if !is_cxx(record) && t.try_count() != 0 && !t.ehs() {
        crate::translate::<R>(field!(record_at(record), ExceptionRecord.exception_code).read(), record, context);
    }
    if R::EMPTY_THROW_PASSES
        && is_cxx(record)
        && param_of(record, 2) == 0
        && field!(block::<R>(), ThreadExceptionBlock.current).read() == 0
    {
        return disp::CONTINUE_SEARCH;
    }
    let (exc_record, exc) = exception_of(&env.mem, record);
    match frame::search(&env, t, &f, &exc).unwrap_or_else(bad) {
        Search::ContinueSearch => disp::CONTINUE_SEARCH,
        Search::Terminate => R::terminate(),
        Search::Catch(c) => {
            catch::<R>(&c, image, exc_record, context, dc, format);
            disp::CONTINUE_SEARCH
        }
    }
}

/// The FH3 frame handler, `__CxxFrameHandler3` (D165).
pub fn frame_handler3<R: Runtime>(record: u64, frame: u64, context: u64, dc: u64) -> u32 {
    let mem = Guest::<R>::new(record, context);
    let d = dispatcher_at(dc);
    let image = Image::from_headers(&mem, field!(d, DispatcherContext.image_base).read()).unwrap_or_else(bad);
    let rva = read_u32(field!(d, DispatcherContext.handler_data).read());
    let fi = FuncInfo::read(&mem, image, rva).unwrap_or_else(bad);
    handle::<R, _>(&fi, image, record, frame, context, dc, 3)
}

/// `_CxxThrowException(object, info)`: raise the C++ exception (D165) with
/// `raise`, ntdll's `RtlRaiseException`; `(NULL, NULL)` is `throw;`.
pub fn throw<R: Runtime>(object: u64, info: u64, raise: impl FnOnce(u64)) -> ! {
    let mut base = 0u64;
    if info != 0 {
        R::rtl_pc_to_file_header(info, addr_of(&mut base));
    }
    let mut r = ExceptionRecord {
        exception_code: cxxeh::CXX_CODE,
        exception_flags: ExceptionRecord::NONCONTINUABLE,
        number_parameters: cxxeh::CXX_PARAMETERS,
        ..ExceptionRecord::default()
    };
    r.exception_information[..4].copy_from_slice(&[cxxeh::MAGIC_FIRST, object, info, base]);
    raise(addr_of(&mut r));
    fast_fail(FAST_FAIL_FATAL_APP_EXIT)
}

/// Unwind to the catch: `RtlUnwindEx` with a consolidation record whose
/// callback runs the catch block (D165, D168). Does not return.
fn catch<R: Runtime>(c: &Catch, image: Image, exc_record: u64, context: u64, dc: u64, format: u64) {
    let mut r = ExceptionRecord {
        exception_code: NtStatus::UNWIND_CONSOLIDATE.to_raw(),
        exception_flags: ExceptionRecord::NONCONTINUABLE,
        number_parameters: PARAMS,
        ..ExceptionRecord::default()
    };
    let record = GuestPtr::of(&mut r).addr();
    params_of(record).write(ConsolidationParams {
        callback: crate::ptr::catch_callback(),
        tag: TAG | format,
        record: exc_record,
        target: c.target_frame,
        root: c.root_frame,
        funclet: c.funclet,
        slot: c.catch_object.unwrap_or(0),
        catchable: c.catchable.map_or(0, |ct| ct.address),
        adjectives: c.adjectives as u64,
        state: c.state as i64 as u64,
        continuation: c.continuation.unwrap_or(0),
        image: image.base,
        context,
        format,
    });
    let d = dispatcher_at(dc);
    let pc = field!(d, DispatcherContext.control_pc).read();
    let history = field!(d, DispatcherContext.history_table).read();
    let walk = field!(d, DispatcherContext.context_record).read();
    R::rtl_unwind_ex(c.target_frame, pc, record, 0, walk, history);
    fast_fail(FAST_FAIL_FATAL_APP_EXIT)
}

// ------------------------------------------------------------ the catch callback

/// The handler of the guarded caller's frame: a C++ exception leaving a
/// copy constructor, destructor or unwind action terminates (D165).
#[doc(hidden)]
pub extern "system" fn guard_handler<R: Runtime>(record: u64, _frame: u64, _context: u64, _dc: u64) -> u32 {
    let r = record_at(record);
    if field!(r, ExceptionRecord.exception_flags).read() & ExceptionRecord::UNWIND == 0
        && field!(r, ExceptionRecord.exception_code).read() == cxxeh::CXX_CODE
    {
        R::terminate();
    }
    disp::CONTINUE_SEARCH
}

/// Destroy the exception object of the C++ exception `record` (none for
/// any other).
fn destroy<R: Runtime>(record: u64) {
    if record == 0 || !is_cxx(record) || param_of(record, 2) == 0 {
        return;
    }
    let mem = Guest::<R>::new(record, 0);
    let t = Thrown::read(&mem, param_of(record, 1), param_of(record, 2), param_of(record, 3)).unwrap_or_else(bad);
    if t.destructor != 0 {
        guarded_call(t.destructor, t.object, 0, 0);
    }
}

/// Before the catch block: build the catch object, push the catch record
/// at `slot`, make the exception current. Returns the funclet.
#[doc(hidden)]
pub extern "system" fn catch_enter<R: Runtime>(crec: u64, slot: u64) -> u64 {
    let p = params_of(crec);
    let exc = field!(p, ConsolidationParams.record).read();
    let (dst, ct) = (field!(p, ConsolidationParams.slot).read(), field!(p, ConsolidationParams.catchable).read());
    if dst != 0 && ct != 0 && is_cxx(exc) {
        let mem = Guest::<R>::new(exc, 0);
        let thrown = Thrown::read(&mem, param_of(exc, 1), param_of(exc, 2), param_of(exc, 3)).unwrap_or_else(bad);
        let ct = (0..thrown.count)
            .map(|i| thrown.catchable(&mem, i).unwrap_or_else(bad))
            .find(|c| c.address == ct)
            .unwrap_or_else(|| fast_fail(FAST_FAIL_FATAL_APP_EXIT));
        let adjectives = field!(p, ConsolidationParams.adjectives).read() as u32;
        let plan = catch_object(&mem, &Pointee, adjectives, &ct, thrown.object).unwrap_or_else(bad);
        match plan {
            CatchObject::None => {}
            CatchObject::Store(v) => write_u64(dst, v),
            CatchObject::Copy { src, len } => copy(dst, src, len),
            CatchObject::Construct { copy, src, virtual_base } => {
                guarded_call(copy, dst, src, virtual_base as u64);
            }
        }
    }
    // Field by field, in this order (D690).
    let b = block::<R>();
    let (current, current_context) = (field!(b, ThreadExceptionBlock.current), field!(b, ThreadExceptionBlock.context));
    let rec = GuestPtr::<CatchRecord>::new(slot);
    field!(rec, CatchRecord.target).write(field!(p, ConsolidationParams.target).read());
    field!(rec, CatchRecord.state).write(field!(p, ConsolidationParams.state).read());
    field!(rec, CatchRecord.record).write(exc);
    field!(rec, CatchRecord.previous).write(current.read());
    field!(rec, CatchRecord.previous_context).write(current_context.read());
    field!(rec, CatchRecord.status).write(chain::ACTIVE);
    field!(rec, CatchRecord.object).write(object_of(exc));
    chain::push(&mut Records, field!(b, ThreadExceptionBlock.chain).addr(), slot).unwrap_or_else(bad);
    current.write(exc);
    current_context.write(field!(p, ConsolidationParams.context).read());
    field!(p, ConsolidationParams.funclet).read()
}

/// After the catch block returned `ret`: pop the record, restore the
/// previous exception, destroy this one, and check the continuation.
#[doc(hidden)]
pub extern "system" fn catch_leave<R: Runtime>(ret: u64, slot: u64, crec: u64) -> u64 {
    let b = block::<R>();
    let rec = GuestPtr::<CatchRecord>::new(slot);
    chain::pop(&mut Records, field!(b, ThreadExceptionBlock.chain).addr(), slot).unwrap_or_else(bad);
    field!(b, ThreadExceptionBlock.current).write(field!(rec, CatchRecord.previous).read());
    field!(b, ThreadExceptionBlock.context).write(field!(rec, CatchRecord.previous_context).read());
    field!(rec, CatchRecord.status).write(0);
    destroy::<R>(field!(rec, CatchRecord.record).read());
    let mem = Guest::<R>::new(0, 0);
    let p = params_of(crec);
    let image = Image::from_headers(&mem, field!(p, ConsolidationParams.image).read()).unwrap_or_else(bad);
    let listed = match field!(p, ConsolidationParams.continuation).read() {
        0 => None,
        c => Some(c),
    };
    let fh4 = field!(p, ConsolidationParams.format).read() == 4;
    frame::continuation(&mem, fh4, &image, ret, listed).unwrap_or_else(bad)
}

/// The handler of the callback's frame: an exception leaves the catch
/// block (D168). Mark the record unwound, restore the previous exception,
/// and destroy this one unless the same object is rethrown.
#[doc(hidden)]
pub extern "system" fn catch_unwind_handler<R: Runtime>(record: u64, frame: u64, _context: u64, _dc: u64) -> u32 {
    if field!(record_at(record), ExceptionRecord.exception_flags).read() & ExceptionRecord::UNWIND == 0 {
        return disp::CONTINUE_SEARCH;
    }
    let rec = catch_record_at(frame);
    let status = field!(rec, CatchRecord.status);
    if status.read() != chain::ACTIVE {
        return disp::CONTINUE_SEARCH;
    }
    status.write(chain::UNWOUND);
    let b = block::<R>();
    field!(b, ThreadExceptionBlock.current).write(field!(rec, CatchRecord.previous).read());
    field!(b, ThreadExceptionBlock.context).write(field!(rec, CatchRecord.previous_context).read());
    let leaving =
        if is_ours(record) { object_of(field!(params_of(record), ConsolidationParams.record).read()) } else { 0 };
    let own = field!(rec, CatchRecord.object).read();
    if own == 0 || leaving != own {
        destroy::<R>(field!(rec, CatchRecord.record).read());
    }
    disp::CONTINUE_SEARCH
}
