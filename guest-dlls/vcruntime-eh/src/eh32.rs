//! The C++ exception glue of 32-bit code (WoW64, D1150), generic over the
//! DLL's [`Runtime`](crate::Runtime): the frame handler of the x86
//! compilers, the catch blocks it runs, and `_CxxThrowException`. The tables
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
//! leaves it. A copy constructor, a destructor and an unwind action run
//! behind a registration whose handler terminates on a C++ exception
//! ([`guarded`]).
//!
//! The tables are read under the guest-pointer contract (D14): the program's
//! own code names them by address, in no image the handler is told of.

use crate::bad;
use crt::abi::ThreadExceptionBlock;
use crt::cxxeh::throw::CatchObject;
use crt::cxxeh::x86::{self, FuncInfo, Search, Thrown32};
use crt::cxxeh::{self, Mem};
use guest_common::field;
use guest_common::ptr::{GuestPtr, addr_of, copy, frame32, read_u32, write_u32};
use nt_types::abi::{ExceptionRecord, Teb, disposition as disp};

use crate::Runtime;
use crate::ptr::{FAST_FAIL_FATAL_APP_EXIT, fast_fail};

/// The program's memory.
struct Memory;

impl Mem for Memory {
    fn read(&self, addr: u64, buf: &mut [u8]) -> bool {
        copy(buf.as_mut_ptr() as u64, addr, buf.len() as u64);
        true
    }
}

/// The registration of a function with C++ exception handling.
#[repr(C)]
struct Function {
    next: u32,
    handler: u32,
    state: i32,
}

/// The function's EBP.
fn ebp(function: u32) -> u32 {
    function + size_of::<Function>() as u32
}

/// Where the function keeps the ESP its catch blocks continue at.
fn saved_esp(function: u32) -> u64 {
    u64::from(function) - 4
}

fn state(function: u32) -> GuestPtr<i32> {
    field!(GuestPtr::<Function>::new(function.into()), Function.state)
}

/// `fs:[0]`.
fn chain() -> GuestPtr<u32> {
    let teb: GuestPtr<Teb> = guest_common::ptr::this_teb();
    field!(teb, Teb.exception_list)
}

fn block<R: Runtime>() -> GuestPtr<ThreadExceptionBlock> {
    GuestPtr::new(R::block())
}

fn record_at(record: u32) -> ExceptionRecord {
    GuestPtr::<ExceptionRecord>::new(record.into()).read()
}

fn is_cxx(r: &ExceptionRecord) -> bool {
    r.exception_code == cxxeh::CXX_CODE
        && r.number_parameters == x86::CXX_PARAMETERS
        && (cxxeh::MAGIC_FIRST..=cxxeh::MAGIC_LAST).contains(&r.exception_information[0].into())
}

/// The object thrown by the exception `record`, `None` for any other than a
/// C++ one and for a `throw;` (no `ThrowInfo`).
fn thrown(record: u32) -> Option<Thrown32> {
    if record == 0 {
        return None;
    }
    let r = record_at(record);
    let [_, object, info, ..] = r.exception_information;
    if !is_cxx(&r) || info == 0 {
        return None;
    }
    Some(Thrown32::read(&Memory, object, info).unwrap_or_else(bad))
}

/// [`crate::is_type_of`].
pub(crate) fn is_type_of(record: u32, td: u32) -> Option<bool> {
    if record == 0 || !is_cxx(&record_at(record)) {
        return None;
    }
    thrown(record).map(|t| t.is_a(&Memory, td).unwrap_or_else(bad))
}

// ------------------------------------------------------------ guarded calls

/// A registration whose handler terminates on a C++ exception.
#[repr(C)]
struct Guard {
    next: u32,
    handler: u32,
}

/// Run `call`, a copy constructor, destructor or unwind action of the
/// program: a C++ exception leaving it terminates (D165).
fn guarded<R: Runtime>(call: impl FnOnce()) {
    let mut guard = Guard { next: chain().read(), handler: guard_handler::<R> as Handler as usize as u32 };
    chain().write(addr_of(&mut guard) as u32);
    call();
    chain().write(guard.next);
}

/// `EXCEPTION_DISPOSITION handler(PEXCEPTION_RECORD, PVOID frame, PCONTEXT,
/// PVOID dispatcher)`, `__cdecl`.
type Handler = extern "C" fn(u32, u32, u32, u32) -> u32;

extern "C" fn guard_handler<R: Runtime>(record: u32, _frame: u32, _context: u32, _dc: u32) -> u32 {
    let r = record_at(record);
    if r.exception_flags & ExceptionRecord::UNWIND == 0 && r.exception_code == cxxeh::CXX_CODE {
        R::terminate();
    }
    disp::CONTINUE_SEARCH
}

/// Destroy the object of the C++ exception `record` (none for any other).
fn destroy<R: Runtime>(record: u32) {
    if let Some(t) = thrown(record)
        && t.destructor != 0
    {
        guarded::<R>(|| {
            frame32::call_this(t.destructor, t.object, &[]);
        });
    }
}

// ------------------------------------------------------------ the frame handler

/// Run the function's unwind actions from its state down to `target`,
/// counting it as unwinding for a thrown exception (`cxx`, D796). Each action
/// runs with the state after it, so an unwind out of one does not repeat it.
fn unwind_to<R: Runtime>(function: u32, f: &FuncInfo, target: i32, cxx: bool) {
    let unwinding = field!(block::<R>(), ThreadExceptionBlock.unwinding);
    if cxx {
        unwinding.write(unwinding.read().wrapping_add(1));
    }
    let current = state(function);
    loop {
        let s = current.read();
        if s <= target {
            break;
        }
        let (to, action) = f.unwind_entry(&Memory, s).unwrap_or_else(bad);
        current.write(to);
        if action != 0 {
            guarded::<R>(|| {
                frame32::call(action, ebp(function));
            });
        }
    }
    if cxx {
        unwinding.write(unwinding.read().saturating_sub(1));
    }
}

/// The handler of a function's registration, with its `FuncInfo` (from EAX).
#[doc(hidden)]
pub extern "C" fn frame_handler<R: Runtime>(record: u32, function: u32, context: u32, _dc: u32, info: u32) -> u32 {
    let f = FuncInfo::read(&Memory, info).unwrap_or_else(bad);
    let r = record_at(record);
    if r.exception_flags & ExceptionRecord::UNWIND != 0 {
        unwind_to::<R>(function, &f, -1, is_cxx(&r));
        return disp::CONTINUE_SEARCH;
    }
    search::<R>(record, context, Place { function, info, inside: None, registration: function }, &f)
}

/// A registration being searched: the function's, or that of one of its
/// catches running.
#[derive(Clone, Copy)]
struct Place {
    function: u32,
    info: u32,
    /// The try block whose catch is running.
    inside: Option<u32>,
    registration: u32,
}

/// The search phase of one registration. Does not return for a catch.
fn search<R: Runtime>(record: u32, context: u32, at: Place, f: &FuncInfo) -> u32 {
    let r = record_at(record);
    let mut exception = record;
    if is_cxx(&r) && r.exception_information[2] == 0 {
        // `throw;` (D165): the current exception, or terminate.
        exception = field!(block::<R>(), ThreadExceptionBlock.current).read() as u32;
        if exception == 0 {
            if R::EMPTY_THROW_PASSES {
                return disp::CONTINUE_SEARCH;
            }
            R::terminate();
        }
    }
    if !is_cxx(&r) && f.translates() {
        crate::translate::<R>(r.exception_code, record.into(), context.into());
    }
    let t = thrown(exception);
    match x86::search(&Memory, f, state(at.function).read(), at.inside, t.as_ref()).unwrap_or_else(bad) {
        Search::ContinueSearch => disp::CONTINUE_SEARCH,
        Search::Terminate => R::terminate(),
        Search::Catch(c) => run_catch::<R>(&c, exception, context, at, f),
    }
}

/// A catch block running: its registration, heading the chain meanwhile, and
/// what to put back when it ends.
#[repr(C)]
struct Running {
    next: u32,
    handler: u32,
    function: u32,
    info: u32,
    try_index: u32,
    /// The function's [`saved_esp`], which a try block in the catch block
    /// changes.
    esp: u32,
    /// The exception caught, and the current one before it.
    exception: u32,
    previous: u32,
    previous_context: u32,
}

/// The thread's current exception and its context.
fn set_current<R: Runtime>(record: u32, context: u32) {
    let b = block::<R>();
    field!(b, ThreadExceptionBlock.current).write(record.into());
    field!(b, ThreadExceptionBlock.context).write(context.into());
}

/// Unwind to the function, build the catch object, run the catch block, end
/// the exception and go on in the function.
fn run_catch<R: Runtime>(c: &x86::Catch, exception: u32, context: u32, at: Place, f: &FuncInfo) -> ! {
    // The frames inside, told of the exception that ends them.
    R::rtl_unwind(at.registration, exception);
    let flags = field!(GuestPtr::<ExceptionRecord>::new(exception.into()), ExceptionRecord.exception_flags);
    flags.write(flags.read() & !ExceptionRecord::UNWIND);
    unwind_to::<R>(at.function, f, c.low, is_cxx(&record_at(exception)));
    state(at.function).write(c.state);
    if let Some((offset, object)) = c.object {
        let slot = ebp(at.function).wrapping_add_signed(offset);
        match object {
            CatchObject::None => {}
            CatchObject::Store(v) => {
                write_u32(slot.into(), v as u32);
            }
            CatchObject::Copy { src, len } => copy(slot.into(), src, len),
            CatchObject::Construct { copy, src, virtual_base } => guarded::<R>(|| {
                // `T(const T &)`, and whether to construct the virtual bases.
                let args = [src as u32, 1];
                frame32::call_this(copy as u32, slot, if virtual_base { &args } else { &args[..1] });
            }),
        }
    }
    let b = block::<R>();
    let mut running = Running {
        next: chain().read(),
        handler: catch_handler::<R> as Handler as usize as u32,
        function: at.function,
        info: at.info,
        try_index: c.try_index,
        esp: read_u32(saved_esp(at.function)),
        exception,
        previous: field!(b, ThreadExceptionBlock.current).read() as u32,
        previous_context: field!(b, ThreadExceptionBlock.context).read() as u32,
    };
    set_current::<R>(exception, context);
    chain().write(addr_of(&mut running) as u32);
    let continuation = frame32::call(c.funclet, ebp(at.function));
    chain().write(running.next);
    write_u32(saved_esp(at.function), running.esp);
    set_current::<R>(running.previous, running.previous_context);
    destroy::<R>(exception);
    frame32::enter(continuation, ebp(at.function), running.esp)
}

/// The handler of a [`Running`].
extern "C" fn catch_handler<R: Runtime>(record: u32, registration: u32, context: u32, _dc: u32) -> u32 {
    let running = GuestPtr::<Running>::new(registration.into());
    let function = field!(running, Running.function).read();
    let r = record_at(record);
    if r.exception_flags & ExceptionRecord::UNWIND == 0 {
        let (info, inside) = (field!(running, Running.info).read(), field!(running, Running.try_index).read());
        let f = FuncInfo::read(&Memory, info).unwrap_or_else(bad);
        return search::<R>(record, context, Place { function, info, inside: Some(inside), registration }, &f);
    }
    // The catch ends. A rethrown object lives on.
    write_u32(saved_esp(function), field!(running, Running.esp).read());
    set_current::<R>(field!(running, Running.previous).read(), field!(running, Running.previous_context).read());
    let own = field!(running, Running.exception).read();
    if thrown(record).map(|t| t.object) != thrown(own).map(|t| t.object) {
        destroy::<R>(own);
    }
    disp::CONTINUE_SEARCH
}

// ------------------------------------------------------------ the exports' cores

/// `_CxxThrowException(object, info)`: raise the C++ exception with `raise`,
/// ntdll's `RtlRaiseException`; `(NULL, NULL)` is `throw;`.
pub fn throw(object: u32, info: u32, raise: impl FnOnce(u64)) -> ! {
    let mut r = ExceptionRecord {
        exception_code: cxxeh::CXX_CODE,
        exception_flags: ExceptionRecord::NONCONTINUABLE,
        number_parameters: x86::CXX_PARAMETERS,
        ..ExceptionRecord::default()
    };
    r.exception_information[..3].copy_from_slice(&[cxxeh::MAGIC_FIRST as u32, object, info]);
    raise(addr_of(&mut r));
    fast_fail(FAST_FAIL_FATAL_APP_EXIT)
}

/// `__CxxLongjmpUnwind(jmp_buf)`, the unwind function `_setjmp3` keeps for a
/// function with C++ exception handling: its actions down to the state it
/// called `setjmp` in. The buffer has the registration at 24, the state at 28
/// and the `FuncInfo` at 40 (`_JUMP_BUFFER`).
pub fn longjmp_unwind<R: Runtime>(buffer: u32) {
    let words = GuestPtr::<u32>::new(buffer.into());
    let f = FuncInfo::read(&Memory, words.add(10).read()).unwrap_or_else(bad);
    unwind_to::<R>(words.add(6).read(), &f, words.add(7).read() as i32, false);
}
