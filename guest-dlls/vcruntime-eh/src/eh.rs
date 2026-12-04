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

use crt::cxxeh::chain::{self, Words};
use crt::cxxeh::frame::{self, Catch, Env, Exception, Frame, Search, Target};
use crt::cxxeh::throw::{CatchObject, Thrown, catch_object};
use crt::cxxeh::{self, Action, Image, Mem, Tables};
use guest_common::ptr::{GuestImage, addr_of, copy, read_u32, read_u64, write_u32, write_u64};
use nt_types::NtStatus;
use nt_types::layout::{dispatcher_context as dcx, disposition as disp, exception_record as er, teb};
use pe_core::image::{ImageHeaders, Infallibly};

use crate::Runtime;
use crate::ptr::{FAST_FAIL_FATAL_APP_EXIT, fast_fail, guarded_call};

// ------------------------------------------------------------ the record

/// The consolidation record's parameters (D168).
pub mod param {
    pub const CALLBACK: usize = 0;
    pub const TAG: usize = 1;
    pub const RECORD: usize = 2;
    pub const TARGET: usize = 3;
    pub const ROOT: usize = 4;
    pub const FUNCLET: usize = 5;
    pub const SLOT: usize = 6;
    pub const CATCHABLE: usize = 7;
    pub const ADJECTIVES: usize = 8;
    pub const STATE: usize = 9;
    pub const CONTINUATION: usize = 10;
    pub const IMAGE: usize = 11;
    pub const CONTEXT: usize = 12;
    pub const FORMAT: usize = 13;
    pub const COUNT: usize = 14;
}

/// `param::TAG`: minwine's consolidation record, and its format.
pub const TAG: u64 = 0x4D57_4548_0000_0000;

pub fn param_of(record: u64, i: usize) -> u64 {
    read_u64(record + (er::INFORMATION + 8 * i) as u64)
}

pub fn is_cxx(record: u64) -> bool {
    read_u32(record + er::CODE as u64) == cxxeh::CXX_CODE
        && read_u32(record + er::NUMBER_PARAMETERS as u64) == cxxeh::CXX_PARAMETERS
        && (cxxeh::MAGIC_FIRST..=cxxeh::MAGIC_LAST).contains(&param_of(record, 0))
}

/// Is `record` one of our consolidation records?
fn is_ours(record: u64) -> bool {
    read_u32(record + er::CODE as u64) == NtStatus::UNWIND_CONSOLIDATE.to_raw()
        && read_u32(record + er::NUMBER_PARAMETERS as u64) as usize >= param::COUNT
        && param_of(record, param::TAG) & !0xFF == TAG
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
        let t = guest_common::ptr::teb();
        let stack = (read_u64(t + teb::STACK_LIMIT as u64), read_u64(t + teb::STACK_BASE as u64));
        Guest {
            stack,
            trusted: [(record, er::SIZE as u64), (context, 0x4D0)],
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

/// End the process on bad metadata (D165).
pub fn bad<T>(_: cxxeh::Error) -> T {
    fast_fail(FAST_FAIL_FATAL_APP_EXIT)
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

fn head<R: Runtime>() -> u64 {
    R::block() + 16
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
        let index = read_u32(self.dc + dcx::SCOPE_INDEX as u64);
        frame::decode_unwind_state(index).unwrap_or_else(bad)
    }

    fn save_unwind_state(&mut self, state: i32) {
        write_u32(self.dc + dcx::SCOPE_INDEX as u64, frame::encode_unwind_state(state).unwrap_or_else(bad));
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
                guarded_call(f, read_u64(root.wrapping_add(off as i64 as u64)), 0, 0);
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
        r = read_u64(R::block());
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
    let flags = read_u32(record + er::FLAGS as u64);
    let mut env = FrameEnv { mem: Guest::<R>::new(record, context), dc, collided: flags & er::COLLIDED_UNWIND != 0 };
    let entry = read_u64(dc + dcx::FUNCTION_ENTRY as u64);
    let f = Frame {
        pc: read_u64(dc + dcx::CONTROL_PC as u64),
        establisher: frame,
        function_start: image.base + read_u32(entry) as u64,
    };
    if flags & er::UNWIND != 0 {
        let target = if flags & er::TARGET_UNWIND == 0 {
            Target::PassThrough
        } else if is_ours(record) && param_of(record, param::TARGET) == frame {
            Target::State(param_of(record, param::STATE) as i64 as i32)
        } else {
            Target::Ip(read_u64(dc + dcx::TARGET_IP as u64))
        };
        frame::unwind(&mut env, t, &f, target).unwrap_or_else(bad);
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

/// Unwind to the catch: `RtlUnwindEx` with a consolidation record whose
/// callback runs the catch block (D165, D168). Does not return.
fn catch<R: Runtime>(c: &Catch, image: Image, exc_record: u64, context: u64, dc: u64, format: u64) {
    let mut r = [0u64; er::SIZE / 8];
    r[0] = NtStatus::UNWIND_CONSOLIDATE.to_raw() as u64 | (er::NONCONTINUABLE as u64) << 32;
    r[er::NUMBER_PARAMETERS / 8] = param::COUNT as u64;
    let p = |r: &mut [u64; er::SIZE / 8], i: usize, v: u64| r[er::INFORMATION / 8 + i] = v;
    p(&mut r, param::CALLBACK, crate::ptr::catch_callback());
    p(&mut r, param::TAG, TAG | format);
    p(&mut r, param::RECORD, exc_record);
    p(&mut r, param::TARGET, c.target_frame);
    p(&mut r, param::ROOT, c.root_frame);
    p(&mut r, param::FUNCLET, c.funclet);
    p(&mut r, param::SLOT, c.catch_object.unwrap_or(0));
    p(&mut r, param::CATCHABLE, c.catchable.map_or(0, |ct| ct.address));
    p(&mut r, param::ADJECTIVES, c.adjectives as u64);
    p(&mut r, param::STATE, c.state as i64 as u64);
    p(&mut r, param::CONTINUATION, c.continuation.unwrap_or(0));
    p(&mut r, param::IMAGE, image.base);
    p(&mut r, param::CONTEXT, context);
    p(&mut r, param::FORMAT, format);
    let pc = read_u64(dc + dcx::CONTROL_PC as u64);
    let history = read_u64(dc + dcx::HISTORY_TABLE as u64);
    let walk = read_u64(dc + dcx::CONTEXT_RECORD as u64);
    R::rtl_unwind_ex(c.target_frame, pc, addr_of(&mut r), 0, walk, history);
    fast_fail(FAST_FAIL_FATAL_APP_EXIT)
}

// ------------------------------------------------------------ the catch callback

/// The handler of the guarded caller's frame: a C++ exception leaving a
/// copy constructor, destructor or unwind action terminates (D165).
#[doc(hidden)]
pub extern "system" fn guard_handler<R: Runtime>(record: u64, _frame: u64, _context: u64, _dc: u64) -> u32 {
    if read_u32(record + er::FLAGS as u64) & er::UNWIND == 0 && read_u32(record + er::CODE as u64) == cxxeh::CXX_CODE {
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
    let p = |i| param_of(crec, i);
    let exc = p(param::RECORD);
    let (dst, ct) = (p(param::SLOT), p(param::CATCHABLE));
    if dst != 0 && ct != 0 && is_cxx(exc) {
        let mem = Guest::<R>::new(exc, 0);
        let thrown = Thrown::read(&mem, param_of(exc, 1), param_of(exc, 2), param_of(exc, 3)).unwrap_or_else(bad);
        let ct = (0..thrown.count)
            .map(|i| thrown.catchable(&mem, i).unwrap_or_else(bad))
            .find(|c| c.address == ct)
            .unwrap_or_else(|| fast_fail(FAST_FAIL_FATAL_APP_EXIT));
        let plan = catch_object(&mem, &Pointee, p(param::ADJECTIVES) as u32, &ct, thrown.object).unwrap_or_else(bad);
        match plan {
            CatchObject::None => {}
            CatchObject::Store(v) => write_u64(dst, v),
            CatchObject::Copy { src, len } => copy(dst, src, len),
            CatchObject::Construct { copy, src, virtual_base } => {
                guarded_call(copy, dst, src, virtual_base as u64);
            }
        }
    }
    let b = R::block();
    let f = |off: u64, v: u64| write_u64(slot + off, v);
    f(chain::field::TARGET, p(param::TARGET));
    f(chain::field::STATE, p(param::STATE));
    f(chain::field::RECORD, exc);
    f(chain::field::PREVIOUS, read_u64(b));
    f(chain::field::PREVIOUS_CONTEXT, read_u64(b + 8));
    f(chain::field::STATUS, chain::ACTIVE);
    f(chain::field::OBJECT, object_of(exc));
    chain::push(&mut Records, b + 16, slot).unwrap_or_else(bad);
    write_u64(b, exc);
    write_u64(b + 8, p(param::CONTEXT));
    p(param::FUNCLET)
}

/// After the catch block returned `ret`: pop the record, restore the
/// previous exception, destroy this one, and check the continuation.
#[doc(hidden)]
pub extern "system" fn catch_leave<R: Runtime>(ret: u64, slot: u64, crec: u64) -> u64 {
    let b = R::block();
    chain::pop(&mut Records, b + 16, slot).unwrap_or_else(bad);
    write_u64(b, read_u64(slot + chain::field::PREVIOUS));
    write_u64(b + 8, read_u64(slot + chain::field::PREVIOUS_CONTEXT));
    write_u64(slot + chain::field::STATUS, 0);
    destroy::<R>(read_u64(slot + chain::field::RECORD));
    let mem = Guest::<R>::new(0, 0);
    let image = Image::from_headers(&mem, param_of(crec, param::IMAGE)).unwrap_or_else(bad);
    let listed = match param_of(crec, param::CONTINUATION) {
        0 => None,
        c => Some(c),
    };
    let fh4 = param_of(crec, param::FORMAT) == 4;
    frame::continuation(&mem, fh4, &image, ret, listed).unwrap_or_else(bad)
}

/// The handler of the callback's frame: an exception leaves the catch
/// block (D168). Mark the record unwound, restore the previous exception,
/// and destroy this one unless the same object is rethrown.
#[doc(hidden)]
pub extern "system" fn catch_unwind_handler<R: Runtime>(record: u64, frame: u64, _context: u64, _dc: u64) -> u32 {
    if read_u32(record + er::FLAGS as u64) & er::UNWIND == 0 {
        return disp::CONTINUE_SEARCH;
    }
    let slot = frame + 0x20;
    if read_u64(slot + chain::field::STATUS) != chain::ACTIVE {
        return disp::CONTINUE_SEARCH;
    }
    write_u64(slot + chain::field::STATUS, chain::UNWOUND);
    let b = R::block();
    write_u64(b, read_u64(slot + chain::field::PREVIOUS));
    write_u64(b + 8, read_u64(slot + chain::field::PREVIOUS_CONTEXT));
    let leaving = if is_ours(record) { object_of(param_of(record, param::RECORD)) } else { 0 };
    let own = read_u64(slot + chain::field::OBJECT);
    if own == 0 || leaving != own {
        destroy::<R>(read_u64(slot + chain::field::RECORD));
    }
    disp::CONTINUE_SEARCH
}
