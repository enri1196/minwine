//! The C++ exception glue both vcruntime DLLs share (M8b Task 14, D165,
//! D168), as a crate they depend on (D682 item 5) instead of source each
//! compiled by `#[path]`. ucrtbase and msvcrt have their own instances (D913,
//! D1329).
//!
//! - [`eh`]: the frame handler's two phases, the catch callback's steps and
//!   the guarded caller's handler, generic over the DLL's [`Runtime`]: the
//!   thread exception block and `terminate` are vcruntime140's own, and
//!   vcruntime140_1 reaches them through vcruntime140's exports.
//! - [`eh32`]: the same for 32-bit code (D1150), whose exceptions work
//!   another way.
//! - [`record`] and [`state`]: an exception's record and the thread's
//!   exception state, for both.
//! - [`rtti`]: `dynamic_cast` and `typeid`.
//! - `ptr`: the SEH assembly of the guarded caller and the consolidation
//!   callback. Each DLL emits its own copy with [`assembly!`], naming its
//!   runtime, so the assembly's handlers are that runtime's.

#![no_std]

#[cfg(not(target_arch = "x86"))]
pub mod eh;
#[cfg(target_arch = "x86")]
pub mod eh32;
mod ptr;
pub mod record;
pub mod rtti;
pub mod state;

use core::ffi::c_void;

use crt::abi::{ThreadExceptionBlock, ThrowInfo, TypeDescriptor};
use crt::cxxeh::Mem;
use guest_common::handle::HModule;
use guest_common::ptr::{FnPtr, GuestPtr, copy};
use nt_types::abi::{ExceptionPointers, ExceptionRecord};

pub use ptr::{FAST_FAIL_FATAL_APP_EXIT, fast_fail};
pub use record::Raised;
use record::Throw;

/// The `CONTEXT` of the program's own code.
#[cfg(not(target_arch = "x86"))]
pub use nt_types::abi::Context;
#[cfg(target_arch = "x86")]
pub use nt_types::abi::Context32 as Context;

/// Machine code of the program, which only its address is known of: a
/// funclet, a destructor, the place where a catch block continues. It is
/// called by [`ptr`]'s assembly, since each kind has a convention of its own.
#[derive(Debug)]
pub enum Code {}

/// A function's stack frame, by the address its handler and its funclets know
/// it by: `EstablisherFrame` on x64, EBP on x86.
#[derive(Debug)]
pub enum StackFrame {}

/// `UNWIND_HISTORY_TABLE`, which is only passed on.
#[derive(Debug)]
pub enum UnwindHistoryTable {}

/// `EXCEPTION_DISPOSITION` (`excpt.h`): what a frame's handler answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum Disposition {
    ContinueSearch = nt_types::abi::disposition::CONTINUE_SEARCH,
}

#[cfg(target_arch = "x86")]
impl guest_common::ptr::Arg32 for Disposition {}

/// Which code of the program a guarded call runs, by what an exception that
/// leaves it does (native run C2, D1462). A structured one passes, but out of a
/// copy constructor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
enum Guards {
    /// An unwind action: a C++ exception terminates, a current exception by
    /// then. After any other the thread no longer counts the frame.
    Action = 1,
    /// The copy constructor of a `catch (T t)`: any exception ends the process
    /// ([`Runtime::copy_failed`]).
    CatchObject,
    /// The destructor of a caught exception's object: a C++ exception
    /// terminates as out of an unwind action. On x86 it passes, and the call is
    /// not guarded.
    #[cfg(not(target_arch = "x86"))]
    Exception,
}

/// `_se_translator_function` (`eh.h`).
pub type SeTranslator = extern "C" fn(u32, GuestPtr<ExceptionPointers>);

/// What the glue needs from the DLL it is linked into.
pub trait Runtime: 'static {
    /// The calling thread's exception block (D168): the current exception
    /// record, its context, and the head of the catch-record chain.
    fn block() -> GuestPtr<ThreadExceptionBlock>;
    /// `terminate()`.
    fn terminate() -> !;
    /// End the process after an exception out of the copy constructor of a
    /// `catch (T t)`: `abort()`, `terminate()` in msvcrt (native runs C2 and C3,
    /// D1462).
    fn copy_failed() -> !;
    /// A `throw;` with nothing to throw again goes on to the next frame, unhandled in
    /// the end, instead of to `terminate` (msvcrt; native run 52106714478, D1418).
    const EMPTY_THROW_PASSES: bool = false;
    /// The calling thread's `_set_se_translator` function, NULL for none: only
    /// ucrtbase exports it (D1271).
    fn se_translator() -> FnPtr<SeTranslator> {
        FnPtr::null()
    }
    /// ntdll's `RtlUnwindEx`.
    #[cfg(not(target_arch = "x86"))]
    fn rtl_unwind_ex(
        frame: GuestPtr<StackFrame>,
        target_ip: GuestPtr<Code>,
        record: GuestPtr<ExceptionRecord>,
        return_value: u64,
        context: GuestPtr<Context>,
        history: GuestPtr<UnwindHistoryTable>,
    );
    /// ntdll's `RtlPcToFileHeader`: the image that holds `address`, NULL for
    /// none, also into `base`.
    #[cfg(not(target_arch = "x86"))]
    fn rtl_pc_to_file_header(address: GuestPtr<c_void>, base: GuestPtr<HModule>) -> HModule;
    /// ntdll's `RtlUnwind` to the registration `frame`, the frames inside it
    /// told of the exception `record`; it comes back to the caller.
    #[cfg(target_arch = "x86")]
    fn rtl_unwind(frame: GuestPtr<eh32::Registration>, record: GuestPtr<ExceptionRecord>);
}

/// The program's memory, read under the guest-pointer contract (D14), as
/// Windows reads it: its own code names what is read by address.
#[derive(Clone, Copy, Debug)]
pub struct Program;

impl Mem for Program {
    fn read(&self, addr: u64, buf: &mut [u8]) -> bool {
        copy(buf.as_mut_ptr() as u64, addr, buf.len() as u64);
        true
    }
}

/// `_CxxThrowException(object, info)`: raise the C++ exception (D165) with
/// `raise`, ntdll's `RtlRaiseException`; `(NULL, NULL)` is `throw;`.
pub fn throw<R: Runtime>(
    object: GuestPtr<c_void>,
    info: GuestPtr<ThrowInfo>,
    raise: impl FnOnce(GuestPtr<ExceptionRecord>),
) -> ! {
    #[cfg_attr(target_arch = "x86", expect(unused_mut))]
    let mut image = HModule::NULL;
    #[cfg(not(target_arch = "x86"))]
    if !info.is_null() {
        R::rtl_pc_to_file_header(info.cast(), GuestPtr::of(&mut image));
    }
    let mut record = Throw { object, info, image }.to_record();
    raise(GuestPtr::of(&mut record));
    fast_fail(FAST_FAIL_FATAL_APP_EXIT)
}

/// Call the thread's `_set_se_translator` function, if there is one, for the
/// structured `exception` that reached a function with `try` blocks compiled
/// with `/EHa` (D1271, Learn "_set_se_translator"). What it throws is a new
/// exception, dispatched from here, which the same `try` blocks may catch; it
/// does not come back then. A breakpoint is a debugger's and is not translated
/// (inferred).
fn translate<R: Runtime>(exception: Raised, context: GuestPtr<Context>) {
    const BREAKPOINT: u32 = 0x8000_0003;
    let Some(translator) = R::se_translator().get() else { return };
    let code = exception.code();
    if code != BREAKPOINT {
        let mut pointers =
            ExceptionPointers { exception_record: exception.record().arg(), context_record: context.arg() };
        translator.call((code, GuestPtr::of(&mut pointers)));
    }
}

/// `_is_exception_typeof`'s test (D1271): whether a handler of type `wanted`
/// could catch what `exception` throws; `None` for a `throw;` and for what is
/// no C++ exception (D1402).
pub fn is_type_of(exception: Raised, wanted: GuestPtr<TypeDescriptor>) -> Option<bool> {
    let throw = exception.throw().filter(|t| !t.is_rethrow())?;
    #[cfg(target_arch = "x86")]
    return Some(eh32::thrown(throw).is_a(&Program, wanted.arg()).unwrap_or_else(bad));
    #[cfg(not(target_arch = "x86"))]
    Some(eh::thrown(&Program, throw).is_a(&Program, wanted.addr()).unwrap_or_else(bad))
}

/// End the process on bad metadata (D165).
pub fn bad<T>(_: crt::cxxeh::Error) -> T {
    fast_fail(FAST_FAIL_FATAL_APP_EXIT)
}
