//! The vcruntime DLLs' assembly (D165, D168) and the calls into it: the
//! guarded caller of copy constructors, destructors and unwind actions,
//! the consolidation callback that runs a catch block, and `__fastfail`.
//!
//! The assembly's SEH handlers are [`eh`](crate::eh)'s, instantiated for
//! the DLL's [`Runtime`](crate::Runtime), so each DLL emits its own copy
//! with [`assembly!`](crate::assembly) (a `global_asm!` cannot name a
//! generic function from a library). The calls below link to that copy.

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

    // u64 minwine_vcr_guarded_call(f, a, b, c): f(a, b, c). The frame's
    // handler terminates on a C++ exception leaving f (D165).
    .globl minwine_vcr_guarded_call
    .def minwine_vcr_guarded_call; .scl 2; .type 32; .endef
    .p2align 4
minwine_vcr_guarded_call:
    .seh_proc minwine_vcr_guarded_call
    .seh_handler {guard}, @except
    sub rsp, 0x28
    .seh_stackalloc 0x28
    .seh_endprologue
    mov rax, rcx
    mov rcx, rdx
    mov rdx, r8
    mov r8, r9
    call rax
    nop
    add rsp, 0x28
    ret
    .seh_endproc

    // u64 minwine_vcr_catch(EXCEPTION_RECORD *consolidation): the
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
    fn minwine_vcr_guarded_call(f: u64, a: u64, b: u64, c: u64) -> u64;
    fn minwine_vcr_catch(record: u64) -> u64;
}

/// Call guest code `f(a, b, c)` in a frame that terminates the process if
/// a C++ exception leaves it (D165).
#[cfg(not(target_arch = "x86"))]
pub fn guarded_call(f: u64, a: u64, b: u64, c: u64) -> u64 {
    #[cfg(windows)]
    {
        // SAFETY: the stub calls `f` with the Win64 convention and three
        // arguments; `f` is a copy constructor, destructor or unwind action
        // the program's checked tables name, called under the guest-pointer
        // contract.
        unsafe { minwine_vcr_guarded_call(f, a, b, c) }
    }
    #[cfg(not(windows))]
    {
        let _ = (f, a, b, c);
        fast_fail(FAST_FAIL_FATAL_APP_EXIT)
    }
}

/// The address of the consolidation callback.
#[cfg(not(target_arch = "x86"))]
pub fn catch_callback() -> u64 {
    #[cfg(windows)]
    {
        minwine_vcr_catch as unsafe extern "system" fn(u64) -> u64 as usize as u64
    }
    #[cfg(not(windows))]
    {
        0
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
