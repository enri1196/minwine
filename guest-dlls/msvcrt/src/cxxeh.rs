//! msvcrt's own C++ exceptions and casts (D1329): the glue vcruntime140 and
//! ucrtbase use (`vcruntime_eh`, D165, D168, D913) over msvcrt's exception
//! block, `terminate` and `_set_se_translator`, and `crt::cxxeh`. The ABI is
//! one (the record, `_ThrowInfo`, the function tables), so either runtime's
//! handler catches the other's throw; a `throw;` finds the current exception
//! of the handler that caught it.
//!
//! The functions a program sets with C++ names (`set_terminate` and its kin)
//! are exported under those names only, as Windows' msvcrt has them.

use core::ffi::c_void;

use crt::abi::{ThreadExceptionBlock, ThrowInfo, TypeDescriptor};
use guest_common::field;
use guest_common::ptr::{FnPtr, GuestPtr, cdecl};
use nt_types::Ptr;
use nt_types::abi::ExceptionRecord;

use vcruntime_eh::Runtime;

use crate::errno::{self, Ptd};
use crate::imports;

/// msvcrt's runtime for the shared glue.
pub struct Vcrt;

fn block() -> GuestPtr<ThreadExceptionBlock> {
    field!(errno::ptd(), Ptd.cxx)
}

impl Runtime for Vcrt {
    fn block() -> GuestPtr<ThreadExceptionBlock> {
        block()
    }
    /// No exception is uncaught any longer then (native run C3, D1462).
    fn terminate() -> ! {
        field!(block(), ThreadExceptionBlock.unwinding).write(0);
        terminate()
    }
    fn copy_failed() -> ! {
        Vcrt::terminate()
    }
    #[cfg(target_arch = "x86")]
    const COPY_FAILS_AT_ONCE: bool = true;
    fn se_translator() -> FnPtr<vcruntime_eh::SeTranslator> {
        FnPtr::new(field!(errno::ptd(), Ptd.se_translator).read())
    }
    #[cfg(target_arch = "x86")]
    fn rtl_unwind(frame: GuestPtr<vcruntime_eh::eh32::Registration>, record: GuestPtr<ExceptionRecord>) {
        imports::RtlUnwind(frame.addr(), 0, record.addr(), 0)
    }
    #[cfg(not(target_arch = "x86"))]
    fn rtl_unwind_ex(
        frame: GuestPtr<vcruntime_eh::StackFrame>,
        target_ip: GuestPtr<vcruntime_eh::Code>,
        record: GuestPtr<ExceptionRecord>,
        return_value: u64,
        context: GuestPtr<vcruntime_eh::Context>,
        history: GuestPtr<vcruntime_eh::UnwindHistoryTable>,
    ) {
        imports::RtlUnwindEx(
            frame.addr(),
            target_ip.addr(),
            record.addr(),
            return_value,
            context.addr(),
            history.addr(),
        )
    }
    #[cfg(not(target_arch = "x86"))]
    fn rtl_pc_to_file_header(
        address: GuestPtr<c_void>,
        base: GuestPtr<guest_common::handle::HModule>,
    ) -> guest_common::handle::HModule {
        guest_common::handle::HModule::from_wide(imports::RtlPcToFileHeader(address.addr(), base.addr()))
    }
}

/// The frame handler (D165) under the names of three generations of
/// compilers, whose tables have one reader. The x86 ones are assembly
/// (`vcruntime_eh::assembly!`, D1150).
#[cfg(not(target_arch = "x86"))]
#[unsafe(no_mangle)]
pub extern "system" fn __CxxFrameHandler3(
    record: GuestPtr<ExceptionRecord>,
    frame: GuestPtr<vcruntime_eh::StackFrame>,
    context: GuestPtr<vcruntime_eh::Context>,
    dispatcher: GuestPtr<nt_types::abi::DispatcherContext>,
) -> vcruntime_eh::Disposition {
    use vcruntime_eh::eh::{Dispatch, frame_handler3};
    frame_handler3::<Vcrt>(&Dispatch::new(record, frame, context, dispatcher))
}

/// [`__CxxFrameHandler3`]'s older name.
#[cfg(not(target_arch = "x86"))]
#[unsafe(no_mangle)]
pub extern "system" fn __CxxFrameHandler2(
    record: GuestPtr<ExceptionRecord>,
    frame: GuestPtr<vcruntime_eh::StackFrame>,
    context: GuestPtr<vcruntime_eh::Context>,
    dispatcher: GuestPtr<nt_types::abi::DispatcherContext>,
) -> vcruntime_eh::Disposition {
    __CxxFrameHandler3(record, frame, context, dispatcher)
}

/// [`__CxxFrameHandler3`]'s oldest name, what the DLLs of Visual C++ 6 to
/// 2003 and Windows' own import.
#[cfg(not(target_arch = "x86"))]
#[unsafe(no_mangle)]
pub extern "system" fn __CxxFrameHandler(
    record: GuestPtr<ExceptionRecord>,
    frame: GuestPtr<vcruntime_eh::StackFrame>,
    context: GuestPtr<vcruntime_eh::Context>,
    dispatcher: GuestPtr<nt_types::abi::DispatcherContext>,
) -> vcruntime_eh::Disposition {
    __CxxFrameHandler3(record, frame, context, dispatcher)
}

/// `void _CxxThrowException(void *object, _ThrowInfo *info)`: raise the
/// C++ exception (D165); `(NULL, NULL)` is `throw;`.
#[unsafe(no_mangle)]
pub extern "system" fn _CxxThrowException(object: GuestPtr<c_void>, info: GuestPtr<ThrowInfo>) -> ! {
    vcruntime_eh::throw::<Vcrt>(object, info, |record| imports::RtlRaiseException(record.addr()))
}

/// `void __stdcall __CxxLongjmpUnwind(_JUMP_BUFFER *)` (D1150): what
/// `longjmp` calls for a function with C++ exception handling.
#[cfg(target_arch = "x86")]
#[unsafe(no_mangle)]
pub extern "system" fn __CxxLongjmpUnwind(buffer: GuestPtr<vcruntime_eh::eh32::JumpBuffer>) {
    vcruntime_eh::eh32::longjmp_unwind::<Vcrt>(buffer);
}

/// `bool __uncaught_exception(void)`: whether frames' unwind actions run on
/// this thread for a C++ exception msvcrt's handler dispatches (D796).
#[unsafe(no_mangle)]
pub extern "C" fn __uncaught_exception() -> u8 {
    u8::from(field!(block(), ThreadExceptionBlock.unwinding).read() != 0)
}

/// `PVOID __RTDynamicCast(PVOID inptr, LONG VfDelta, PVOID SrcType, PVOID
/// TargetType, BOOL isReference)`: see [`vcruntime_eh::rtti`].
#[unsafe(no_mangle)]
pub extern "C" fn __RTDynamicCast(
    object: GuestPtr<c_void>,
    vf_delta: i32,
    source: GuestPtr<TypeDescriptor>,
    target: GuestPtr<TypeDescriptor>,
    is_reference: i32,
) -> GuestPtr<c_void> {
    vcruntime_eh::rtti::dynamic_cast(object, vf_delta, source, target, is_reference != 0)
}

/// `PVOID __RTtypeid(PVOID inptr)`: see [`vcruntime_eh::rtti`].
#[unsafe(no_mangle)]
pub extern "C" fn __RTtypeid(object: GuestPtr<c_void>) -> GuestPtr<TypeDescriptor> {
    vcruntime_eh::rtti::type_id(object)
}

/// `PVOID __RTCastToVoid(PVOID inptr)`: `dynamic_cast<void *>`.
#[unsafe(no_mangle)]
pub extern "C" fn __RTCastToVoid(object: GuestPtr<c_void>) -> GuestPtr<c_void> {
    vcruntime_eh::rtti::cast_to_void(object)
}

// ------------------------------------------------------------- the thread's handlers

fn replace(slot: GuestPtr<u64>, function: Ptr) -> u64 {
    let old = slot.read();
    slot.write(nt_types::wide(function));
    old
}

/// `terminate_handler set_terminate(terminate_handler)`: the calling
/// thread's (Learn: each thread keeps its own); the previous one, NULL for
/// the default.
extern "C" fn set_terminate(function: Ptr) -> u64 {
    replace(field!(errno::ptd(), Ptd.terminate), function)
}

/// `terminate_handler _get_terminate(void)`
#[unsafe(no_mangle)]
pub extern "C" fn _get_terminate() -> u64 {
    field!(errno::ptd(), Ptd.terminate).read()
}

/// `void terminate(void)`: the thread's handler, then `abort` if it returns
/// or there is none (Learn, "terminate (CRT)").
extern "C" fn terminate() -> ! {
    let handler = _get_terminate();
    if handler != 0 {
        cdecl::call0(handler);
    }
    crate::utility::abort()
}

/// `unexpected_handler set_unexpected(unexpected_handler)`
extern "C" fn set_unexpected(function: Ptr) -> u64 {
    replace(field!(block(), ThreadExceptionBlock.unexpected), function)
}

/// `unexpected_handler _get_unexpected(void)`
#[unsafe(no_mangle)]
pub extern "C" fn _get_unexpected() -> u64 {
    field!(block(), ThreadExceptionBlock.unexpected).read()
}

/// `void unexpected(void)`: the thread's `set_unexpected` handler, then
/// `terminate` (Learn, "unexpected (CRT)").
extern "C" fn unexpected() -> ! {
    let handler = _get_unexpected();
    if handler != 0 {
        cdecl::call0(handler);
    }
    terminate()
}

/// `_se_translator_function _set_se_translator(_se_translator_function)`:
/// the calling thread's function for a structured exception that reaches a
/// `try` block compiled with `/EHa` (Learn, "_set_se_translator").
pub extern "C" fn set_se_translator(function: Ptr) -> u64 {
    replace(field!(errno::ptd(), Ptd.se_translator), function)
}

cxx_name!("minwine_set_terminate", set_terminate);
cxx_name!("minwine_terminate", terminate);
cxx_name!("minwine_set_unexpected", set_unexpected);
cxx_name!("minwine_unexpected", unexpected);
