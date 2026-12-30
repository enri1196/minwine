//! `_CxxThrowException`, `__CxxFrameHandler3` (M8b Task 14, D165) and
//! `__CxxLongjmpUnwind` (D1150).

use core::ffi::c_void;

use crt::abi::ThrowInfo;
use guest_common::ptr::GuestPtr;

use crate::imports;
use crate::state::Vcr;

/// `EXCEPTION_DISPOSITION __CxxFrameHandler3(EXCEPTION_RECORD *, void *EstablisherFrame,
/// CONTEXT *, DISPATCHER_CONTEXT *)`: the FH3 frame handler (D165). The x86
/// one is assembly (`vcruntime_eh::assembly!`, D1150).
#[cfg(not(target_arch = "x86"))]
#[unsafe(no_mangle)]
pub extern "system" fn __CxxFrameHandler3(
    record: GuestPtr<nt_types::abi::ExceptionRecord>,
    frame: GuestPtr<vcruntime_eh::StackFrame>,
    context: GuestPtr<vcruntime_eh::Context>,
    dispatcher: GuestPtr<nt_types::abi::DispatcherContext>,
) -> vcruntime_eh::Disposition {
    use vcruntime_eh::eh::{Dispatch, frame_handler3};
    frame_handler3::<Vcr>(&Dispatch::new(record, frame, context, dispatcher))
}

/// `EXCEPTION_DISPOSITION __C_specific_handler_noexcept(EXCEPTION_RECORD *, void
/// *EstablisherFrame, CONTEXT *, DISPATCHER_CONTEXT *)` (D1640): the handler of a
/// `noexcept` function with `__try` in it. It is `__C_specific_handler`, but
/// an exception that finds no handler there does not go on to the caller: the
/// program ends through `terminate`. An unwind that passes goes on.
#[cfg(not(target_arch = "x86"))]
#[unsafe(no_mangle)]
pub extern "system" fn __C_specific_handler_noexcept(
    record: GuestPtr<nt_types::abi::ExceptionRecord>,
    frame: GuestPtr<vcruntime_eh::StackFrame>,
    context: GuestPtr<vcruntime_eh::Context>,
    dispatcher: GuestPtr<nt_types::abi::DispatcherContext>,
) -> u32 {
    use nt_types::abi::ExceptionRecord;
    let flags = guest_common::field!(record, ExceptionRecord.exception_flags).read();
    let answer = imports::__C_specific_handler(record, frame, context, dispatcher);
    if flags & ExceptionRecord::UNWIND == 0 && answer == nt_types::abi::disposition::CONTINUE_SEARCH {
        crate::state::terminate();
    }
    answer
}

/// `void _CxxThrowException(void *object, _ThrowInfo *info)`: raise the C++
/// exception (D165); `(NULL, NULL)` is `throw;`.
///
/// On x86 its symbol is `__CxxThrowException@8`, and the linker would take
/// the plain name exported for ucrtbase's import; the export there is the
/// label below (D1150).
#[cfg_attr(not(target_arch = "x86"), unsafe(no_mangle))]
#[allow(non_snake_case)]
pub extern "system" fn _CxxThrowException(object: GuestPtr<c_void>, info: GuestPtr<ThrowInfo>) -> ! {
    vcruntime_eh::throw::<Vcr>(object, info, imports::RtlRaiseException)
}

#[cfg(all(windows, target_arch = "x86"))]
core::arch::global_asm!(
    "    .text",
    "    .globl _own_CxxThrowException",
    "    .def _own_CxxThrowException; .scl 2; .type 32; .endef",
    "_own_CxxThrowException:",
    "    jmp {throw}",
    "    .section .drectve,\"yni\"",
    "    .ascii \" -export:_CxxThrowException=own_CxxThrowException\"",
    "    .text",
    throw = sym _CxxThrowException,
);

/// `void __stdcall __CxxLongjmpUnwind(_JUMP_BUFFER *)` (D1150): what
/// `longjmp` calls for a function with C++ exception handling.
#[cfg(target_arch = "x86")]
#[unsafe(no_mangle)]
pub extern "system" fn __CxxLongjmpUnwind(buffer: GuestPtr<vcruntime_eh::eh32::JumpBuffer>) {
    vcruntime_eh::eh32::longjmp_unwind::<Vcr>(buffer);
}
