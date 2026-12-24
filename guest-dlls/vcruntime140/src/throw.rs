//! `_CxxThrowException`, `__CxxFrameHandler3` (M8b Task 14, D165) and
//! `__CxxLongjmpUnwind` (D1150).

use nt_types::Ptr;

use crate::imports;
use crate::state::Vcr;

/// `EXCEPTION_DISPOSITION __CxxFrameHandler3(EXCEPTION_RECORD *, void *EstablisherFrame,
/// CONTEXT *, DISPATCHER_CONTEXT *)`: the FH3 frame handler (D165). The x86
/// one is assembly (`vcruntime_eh::assembly!`, D1150).
#[cfg(not(target_arch = "x86"))]
#[unsafe(no_mangle)]
pub extern "system" fn __CxxFrameHandler3(record: u64, frame: u64, context: u64, dc: u64) -> u32 {
    vcruntime_eh::eh::frame_handler3::<Vcr>(record, frame, context, dc)
}

/// `void _CxxThrowException(void *object, _ThrowInfo *info)`: raise the C++
/// exception (D165); `(NULL, NULL)` is `throw;`.
///
/// On x86 its symbol is `__CxxThrowException@8`, and the linker would take
/// the plain name exported for ucrtbase's import; the export there is the
/// label below (D1150).
#[cfg_attr(not(target_arch = "x86"), unsafe(no_mangle))]
#[allow(non_snake_case)]
pub extern "system" fn _CxxThrowException(object: Ptr, info: Ptr) -> ! {
    #[cfg(target_arch = "x86")]
    vcruntime_eh::eh32::throw(object, info, imports::RtlRaiseException);
    #[cfg(not(target_arch = "x86"))]
    vcruntime_eh::eh::throw::<Vcr>(object, info, imports::RtlRaiseException)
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
pub extern "system" fn __CxxLongjmpUnwind(buffer: Ptr) {
    vcruntime_eh::eh32::longjmp_unwind::<Vcr>(buffer);
}
