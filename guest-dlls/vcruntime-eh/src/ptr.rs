//! The vcruntime DLLs' assembly (D165, D168) and the calls into it: the
//! guarded caller of copy constructors, destructors and unwind actions,
//! the consolidation callback that runs a catch block, and `__fastfail`.
//!
//! The assembly's SEH handlers are [`eh`](crate::eh)'s, instantiated for
//! the DLL's [`Runtime`](crate::Runtime), so each DLL emits its own copy
//! with [`assembly!`](crate::assembly) (a `global_asm!` cannot name a
//! generic function from a library). The calls below link to that copy.

#[cfg(not(target_arch = "x86"))]
use guest_common::ptr::GuestPtr;
#[cfg(all(windows, target_arch = "x86_64"))]
use nt_types::abi::ExceptionRecord;

#[cfg(not(target_arch = "x86"))]
use crate::{Code, Guards};

/// Emit the guarded caller and the consolidation callback into the DLL,
/// their frames' handlers instantiated for the runtime `$rt`. Once per DLL
/// that links this crate; without it, the DLL does not link.
#[macro_export]
macro_rules! assembly {
    ($rt:ty) => {
        // `__CxxFrameHandler3(record, frame, context, dc)` (cdecl), the x86
        // one (D1150): the function's `FuncInfo` is in EAX and goes to the
        // handler as its fifth argument. Tables of every version have the
        // same reader, so the two older names are the same function.
        #[cfg(all(windows, target_arch = "x86"))]
        core::arch::global_asm!(
            r#"
    .text
    .globl ___CxxFrameHandler
    .globl ___CxxFrameHandler2
    .globl ___CxxFrameHandler3
    .p2align 4
___CxxFrameHandler:
___CxxFrameHandler2:
___CxxFrameHandler3:
    push eax
    push dword ptr [esp + 20]
    push dword ptr [esp + 20]
    push dword ptr [esp + 20]
    push dword ptr [esp + 20]
    call {handler}
    add esp, 20
    ret

    .section .drectve,"yni"
    .ascii " -export:__CxxFrameHandler"
    .ascii " -export:__CxxFrameHandler2"
    .ascii " -export:__CxxFrameHandler3"
    .text
"#,
            handler = sym $crate::eh32::frame_handler::<$rt>,
        );
        #[cfg(all(windows, target_arch = "x86_64"))]
        core::arch::global_asm!(
            r#"
    .text

    // minwine_vcr_guarded_call(f, a, b, c, guards): f(a, b, c). The frame is
    // a `GuardFrame`, which keeps `guards`: what its handler does with an
    // exception that leaves f (D165, D1460, D1462). It may unwind to
    // minwine_vcr_copy_failed.
    .globl minwine_vcr_guarded_call
    .def minwine_vcr_guarded_call; .scl 2; .type 32; .endef
    .p2align 4
minwine_vcr_guarded_call:
    .seh_proc minwine_vcr_guarded_call
    .seh_handler {guard}, @except, @unwind
    sub rsp, {guard_frame}
    .seh_stackalloc {guard_frame}
    .seh_endprologue
    mov eax, [rsp + {guard_frame} + 0x28]
    mov [rsp + {guards}], eax
    mov rax, rcx
    mov rcx, rdx
    mov rdx, r8
    mov r8, r9
    call rax
    nop
    add rsp, {guard_frame}
    ret
    .globl minwine_vcr_copy_failed
minwine_vcr_copy_failed:
    call {copy_failed}
    int3
    .seh_endproc

    // void *minwine_vcr_catch(EXCEPTION_RECORD *consolidation): the
    // STATUS_UNWIND_CONSOLIDATE callback (D168). Its frame is a
    // `CatchFrame`, which holds the catch record (D690); the frame's
    // handler sees an exception leave the catch block. The funclet gets
    // the record's `root` parameter in RDX.
    .globl minwine_vcr_catch
    .def minwine_vcr_catch; .scl 2; .type 32; .endef
    .p2align 4
minwine_vcr_catch:
    .seh_proc minwine_vcr_catch
    .seh_handler {unwound}, @unwind
    push rbx
    .seh_pushreg rbx
    sub rsp, {frame}
    .seh_stackalloc {frame}
    .seh_endprologue
    mov rbx, rcx
    lea rdx, [rsp + {catch_record}]
    call {enter}
    mov rdx, [rbx + {root}]
    xor ecx, ecx
    call rax
    mov rcx, rax
    lea rdx, [rsp + {catch_record}]
    mov r8, rbx
    call {leave}
    add rsp, {frame}
    pop rbx
    ret
    .seh_endproc
"#,
            guard = sym $crate::eh::guard_handler::<$rt>,
            guard_frame = const ::core::mem::size_of::<$crate::eh::GuardFrame>(),
            guards = const ::core::mem::offset_of!($crate::eh::GuardFrame, guards),
            copy_failed = sym <$rt as $crate::Runtime>::copy_failed,
            unwound = sym $crate::eh::catch_unwind_handler::<$rt>,
            enter = sym $crate::eh::catch_enter::<$rt>,
            leave = sym $crate::eh::catch_leave::<$rt>,
            frame = const ::core::mem::size_of::<$crate::eh::CatchFrame>(),
            catch_record = const ::core::mem::offset_of!($crate::eh::CatchFrame, record),
            root = const $crate::eh::ROOT_PARAM,
        );
    };
}

#[cfg(all(windows, target_arch = "x86_64"))]
unsafe extern "system" {
    fn minwine_vcr_guarded_call(f: GuestPtr<Code>, a: u64, b: u64, c: u64, guards: Guards);
    fn minwine_vcr_copy_failed();
    fn minwine_vcr_catch(record: GuestPtr<ExceptionRecord>) -> GuestPtr<Code>;
}

/// Call guest code `f` with `args` in a frame whose handler looks after the
/// exceptions that leave it (D165), as `guards` says.
#[cfg(not(target_arch = "x86"))]
pub(crate) fn guarded_call(f: GuestPtr<Code>, args: [u64; 3], guards: Guards) {
    #[cfg(windows)]
    {
        let [a, b, c] = args;
        // SAFETY: the stub calls `f` with the Win64 convention and three
        // arguments; `f` is a copy constructor, destructor or unwind action
        // the program's checked tables name, called under the guest-pointer
        // contract.
        unsafe { minwine_vcr_guarded_call(f, a, b, c, guards) }
    }
    #[cfg(not(windows))]
    {
        let _ = (f, args, guards);
        fast_fail(FAST_FAIL_FATAL_APP_EXIT)
    }
}

/// Where the guarded call of a copy constructor goes on when an exception left
/// it: in its frame, at a call of [`Runtime::copy_failed`](crate::Runtime).
#[cfg(not(target_arch = "x86"))]
pub(crate) fn copy_failed() -> GuestPtr<Code> {
    #[cfg(windows)]
    {
        GuestPtr::new(minwine_vcr_copy_failed as unsafe extern "system" fn() as usize as u64)
    }
    #[cfg(not(windows))]
    {
        GuestPtr::null()
    }
}

/// The consolidation callback.
#[cfg(not(target_arch = "x86"))]
pub(crate) fn catch_callback() -> GuestPtr<Code> {
    #[cfg(windows)]
    {
        GuestPtr::new(
            minwine_vcr_catch as unsafe extern "system" fn(GuestPtr<ExceptionRecord>) -> GuestPtr<Code> as usize as u64,
        )
    }
    #[cfg(not(windows))]
    {
        GuestPtr::null()
    }
}

/// `FAST_FAIL_FATAL_APP_EXIT`.
pub const FAST_FAIL_FATAL_APP_EXIT: u32 = 7;

/// `__fastfail(code)`: `int 0x29`, which ends the process with
/// `STATUS_STACK_BUFFER_OVERRUN` past every handler.
pub fn fast_fail(code: u32) -> ! {
    // SAFETY: `int 0x29` with the code in ECX is the fast-fail request; it
    // does not return.
    unsafe { core::arch::asm!("int 0x29", in("ecx") code, options(noreturn, nomem, nostack)) }
}
