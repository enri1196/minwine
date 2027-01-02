//! x64 exception handling (M7) and the parts that both widths share.
//!
//! - [`KiUserExceptionDispatcher`] (assembly): where the runtime resumes a
//!   thread whose guest code faulted, with the `CONTEXT` and
//!   `EXCEPTION_RECORD` on the stack (`docs/abi.md`). Its unwind
//!   information pushes the machine frame, so every unwinder walks from it
//!   to the faulting frame.
//! - Dispatch: the vectored handlers ([`crate::vectored`]), then the frame-based
//!   handlers (`rtl::except::dispatch`), then the vectored continue handlers. What
//!   nothing handles is the second chance: one `MinwineLog` line and
//!   `NtTerminateProcess(-1, code)`, as Windows without a debugger (D78).
//! - Raising (`RtlRaiseException`, `NtRaiseException`, `RtlRaiseStatus`),
//!   continuing (`RtlRestoreContext`, `NtContinue`: assembly that ends in
//!   `iretq`) and unwinding (`RtlUnwindEx`, `RtlUnwind`, `_local_unwind`,
//!   `longjmp`), with `_setjmp` in assembly (D80).
//! - Function lookup through `KiUserInvertedFunctionTable`, which the
//!   runtime's loader keeps (D77), while the process starts an image view
//!   mapped with `NtMapViewOfSection` (D981), then the dynamic tables
//!   ([`crate::functable`]).
//! - `__C_specific_handler` over `rtl::except::c_specific_handler`.
//! - The calling thread's context (`NtGetContextThread`,
//!   `NtSetContextThread`); any other thread's comes from the broker, and so do
//!   its own debug registers, which the host keeps (D1656).
//!
//! What the dispatcher reads may be gone or never have been there: an image
//! that another thread unloads, a table or a stack that the program broke. It
//! reads all of it with [`Tried`], whose fault is an answer and no second
//! exception, so the walk ends there (D1431).
//!
//! Calls into user code (D81): the handlers, filters, `__finally` blocks,
//! vectored handlers and function table callbacks. None is made while this
//! module holds a lock or anything else that must be released.

#[cfg(not(target_arch = "x86"))]
use core::ffi::c_void;
#[cfg(not(target_arch = "x86"))]
use core::mem::offset_of;
use core::mem::size_of;
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use guest_common::atomic::Atomic;
use guest_common::field;
#[cfg(not(target_arch = "x86"))]
use guest_common::handle::HModule;
use guest_common::handle::Handle;
use nt_types::NtStatus;
use nt_types::Sysno;
#[cfg(target_arch = "x86")]
use nt_types::abi::Context32;
#[cfg(not(target_arch = "x86"))]
use nt_types::abi::{
    ClientId, ExceptionFrame, InvertedFunctionTableEntry, JumpBuffer, KnonvolatileContextPointers, KuserSharedDataPage,
    MachineFrame, MemoryBasicInformation, Peb, ThreadBasicInformation, XmmSaveArea32,
};
use nt_types::abi::{ExceptionRecord, ProcessBasicInformation, Teb, TebActiveFrame, TebBlock, disposition as disp};
#[cfg(not(target_arch = "x86"))]
use nt_types::layout::{GUEST_END, GUEST_START, KUSER_SHARED_DATA};
#[cfg(not(target_arch = "x86"))]
use nt_types::sync::thread as th;
#[cfg(not(target_arch = "x86"))]
use rtl::except::{Dispatched, DispatcherContext, Env, HandlerCall, Lookup, ScopeEnv};
#[cfg(not(target_arch = "x86"))]
use rtl::stackwalk;
#[cfg(not(target_arch = "x86"))]
use rtl::unwind::{self, Context, Error, Memory, RuntimeFunction, UNW_FLAG_NHANDLER};

// The x86 half: SEH over the `fs:[0]` chain (D1131).
#[cfg(target_arch = "x86")]
pub use crate::except32::*;

#[cfg(not(target_arch = "x86"))]
use crate::functable;
use crate::ptr::{self, FnPtr, GuestPtr};
#[cfg(not(target_arch = "x86"))]
use crate::ptr::{GuestFn, GuestSlice};
#[cfg(not(target_arch = "x86"))]
use crate::vectored;
use crate::{debug, stubs};

// ------------------------------------------------------------ what a program's pointers point at

/// The registers of a thread of this width.
#[cfg(not(target_arch = "x86"))]
pub type ThreadContext = Context;
/// The registers of a thread of this width.
#[cfg(target_arch = "x86")]
pub type ThreadContext = Context32;

/// `EXCEPTION_POINTERS`: what a filter and a vectored handler get.
#[derive(Clone, Copy)]
#[repr(C)]
pub struct ExceptionPointers {
    pub(crate) record: GuestPtr<ExceptionRecord>,
    pub(crate) context: GuestPtr<ThreadContext>,
}

/// `PVECTORED_EXCEPTION_HANDLER`, and what `SetUnhandledExceptionFilter` takes.
pub type ExceptionFilter = extern "system" fn(GuestPtr<ExceptionPointers>) -> i32;

/// Marks a pointer to code that is no function to call: where a thread goes on, a PC.
#[derive(Debug)]
pub enum Code {}

/// Marks a pointer to the frame of a function on the stack, by which SEH knows it.
#[derive(Debug)]
pub enum StackFrame {}

/// `PEXCEPTION_ROUTINE`: the language handler of a frame, or one of ntdll's own frames'.
#[cfg(not(target_arch = "x86"))]
pub type FrameHandler = extern "system" fn(
    record: GuestPtr<ExceptionRecord>,
    frame: GuestPtr<StackFrame>,
    context: GuestPtr<Context>,
    dispatcher: GuestPtr<DispatcherContext>,
) -> u32;

// ------------------------------------------------------------ assembly

// The debugger entry points (D1010). DbgBreakPoint and DbgUserBreakPoint are
// `int3; ret`, as on Windows; programs (anti-debug code among them) look
// them up by name and patch their first byte. DbgUiRemoteBreakin is the
// start address of the thread a debugger injects: it breaks when the PEB
// says a debugger is attached, then ends its thread.
#[cfg(all(windows, not(target_arch = "x86")))]
core::arch::global_asm!(
    r#"
    .text
    .globl DbgBreakPoint
    .def DbgBreakPoint; .scl 2; .type 32; .endef
    .p2align 4
DbgBreakPoint:
    int3
    ret

    .globl DbgUserBreakPoint
    .def DbgUserBreakPoint; .scl 2; .type 32; .endef
    .p2align 4
DbgUserBreakPoint:
    int3
    ret

    .globl DbgUiRemoteBreakin
    .def DbgUiRemoteBreakin; .scl 2; .type 32; .endef
    .p2align 4
DbgUiRemoteBreakin:
    .seh_proc DbgUiRemoteBreakin
    sub rsp, 0x28
    .seh_stackalloc 0x28
    .seh_endprologue
    mov rax, qword ptr gs:[0x60]
    cmp byte ptr [rax + 2], 0
    je 1f
    // One that no debugger deals with ends here, not the process.
    lea rcx, [rip + DbgBreakPoint]
    call minwine_call_tls_callback
1:
    xor ecx, ecx
    call RtlExitUserThread
    ud2
    .seh_endproc

    .section .drectve,"yni"
    .ascii " -export:DbgBreakPoint -export:DbgUserBreakPoint -export:DbgUiRemoteBreakin"
    .text
"#
);

#[cfg(all(windows, not(target_arch = "x86")))]
core::arch::global_asm!(
    r#"
    .text

    // KiUserExceptionDispatcher: RSP points at the exception frame the
    // runtime wrote (ExceptionFrame, D698: the CONTEXT at 0, the
    // EXCEPTION_RECORD at 0x4F0, the machine frame at 0x590). The
    // CONTEXT's home slots are the shadow space.
    .globl KiUserExceptionDispatcher
    .def KiUserExceptionDispatcher; .scl 2; .type 32; .endef
    .p2align 4
KiUserExceptionDispatcher:
    .seh_proc KiUserExceptionDispatcher
    .seh_pushframe
    .seh_stackalloc {ef_machine_frame}
    .seh_endprologue
    cld
    lea rcx, [rsp + {ef_record}]
    mov rdx, rsp
    call {dispatch}
    ud2
    .seh_endproc

    // RtlCaptureContext(CONTEXT *): the caller's registers as of the return.
    .globl RtlCaptureContext
    .def RtlCaptureContext; .scl 2; .type 32; .endef
    .p2align 4
RtlCaptureContext:
    .seh_proc RtlCaptureContext
    pushfq
    .seh_stackalloc 8
    .seh_endprologue
    mov [rcx + {cx_rax}], rax
    mov [rcx + {cx_rcx}], rcx
    mov [rcx + {cx_rdx}], rdx
    mov [rcx + {cx_rbx}], rbx
    mov [rcx + {cx_rbp}], rbp
    mov [rcx + {cx_rsi}], rsi
    mov [rcx + {cx_rdi}], rdi
    mov [rcx + {cx_r8}], r8
    mov [rcx + {cx_r9}], r9
    mov [rcx + {cx_r10}], r10
    mov [rcx + {cx_r11}], r11
    mov [rcx + {cx_r12}], r12
    mov [rcx + {cx_r13}], r13
    mov [rcx + {cx_r14}], r14
    mov [rcx + {cx_r15}], r15
    mov word ptr [rcx + {cx_segcs}], cs
    mov word ptr [rcx + {cx_segds}], ds
    mov word ptr [rcx + {cx_seges}], es
    mov word ptr [rcx + {cx_segfs}], fs
    mov word ptr [rcx + {cx_seggs}], gs
    mov word ptr [rcx + {cx_segss}], ss
    fxsave [rcx + {cx_flt}]
    stmxcsr [rcx + {cx_mxcsr}]
    mov rax, [rsp]
    mov [rcx + {cx_eflags}], eax
    lea rax, [rsp + 16]
    mov [rcx + {cx_rsp}], rax
    mov rax, [rsp + 8]
    mov [rcx + {cx_rip}], rax
    mov dword ptr [rcx + {cx_flags}], {captured_flags}
    mov rax, [rcx + {cx_rax}]
    popfq
    ret
    .seh_endproc

    // RtlCaptureContext2: the legacy state only (D83).
    .globl RtlCaptureContext2
    .def RtlCaptureContext2; .scl 2; .type 32; .endef
RtlCaptureContext2:
    jmp RtlCaptureContext

    // minwine_load_context(const CONTEXT *): load everything and leave
    // with iretq, which sets RIP, RSP and RFLAGS at once and writes nothing
    // below the target RSP. The caller sanitized RFLAGS and MXCSR. The
    // `iretq` would fault with the program's NT (D1219).
    .globl minwine_load_context
    .def minwine_load_context; .scl 2; .type 32; .endef
    .p2align 4
minwine_load_context:
    pushfq
    and dword ptr [rsp], 0xFFFBBFFF
    popfq
    fxrstor [rcx + {cx_flt}]
    push {user_ss}
    push qword ptr [rcx + {cx_rsp}]
    mov eax, dword ptr [rcx + {cx_eflags}]
    push rax
    push {user_cs}
    push qword ptr [rcx + {cx_rip}]
    mov rax, [rcx + {cx_rax}]
    mov rdx, [rcx + {cx_rdx}]
    mov rbx, [rcx + {cx_rbx}]
    mov rbp, [rcx + {cx_rbp}]
    mov rsi, [rcx + {cx_rsi}]
    mov rdi, [rcx + {cx_rdi}]
    mov r8, [rcx + {cx_r8}]
    mov r9, [rcx + {cx_r9}]
    mov r10, [rcx + {cx_r10}]
    mov r11, [rcx + {cx_r11}]
    mov r12, [rcx + {cx_r12}]
    mov r13, [rcx + {cx_r13}]
    mov r14, [rcx + {cx_r14}]
    mov r15, [rcx + {cx_r15}]
    mov rcx, [rcx + {cx_rcx}]
    iretq

    // RtlpExecuteHandlerForException(record, frame, context, dispatcher,
    // handler): the frame is a HandlerFrame, whose dispatcher context slot
    // the frame's own handler reads on a nested exception.
    .globl minwine_execute_handler_for_exception
    .def minwine_execute_handler_for_exception; .scl 2; .type 32; .endef
    .p2align 4
minwine_execute_handler_for_exception:
    .seh_proc minwine_execute_handler_for_exception
    .seh_handler {nested}, @except
    sub rsp, {frame_size}
    .seh_stackalloc {frame_size}
    .seh_endprologue
    mov [rsp + {frame_dc}], r9
    call qword ptr [rsp + {frame_handler}]
    nop
    add rsp, {frame_size}
    ret
    .seh_endproc

    // RtlpExecuteHandlerForUnwind: the same, marking a collided unwind.
    .globl minwine_execute_handler_for_unwind
    .def minwine_execute_handler_for_unwind; .scl 2; .type 32; .endef
    .p2align 4
minwine_execute_handler_for_unwind:
    .seh_proc minwine_execute_handler_for_unwind
    .seh_handler {collided}, @unwind
    sub rsp, {frame_size}
    .seh_stackalloc {frame_size}
    .seh_endprologue
    mov [rsp + {frame_dc}], r9
    call qword ptr [rsp + {frame_handler}]
    nop
    add rsp, {frame_size}
    ret
    .seh_endproc

    // int _setjmp(jmp_buf, void *frame), _setjmpex: fill the _JUMP_BUFFER
    // (D80).
    .globl _setjmp
    .def _setjmp; .scl 2; .type 32; .endef
    .p2align 4
_setjmp:
    mov [rcx + {jb_frame}], rdx
    mov [rcx + {jb_rbx}], rbx
    lea rax, [rsp + 8]
    mov [rcx + {jb_rsp}], rax
    mov [rcx + {jb_rbp}], rbp
    mov [rcx + {jb_rsi}], rsi
    mov [rcx + {jb_rdi}], rdi
    mov [rcx + {jb_r12}], r12
    mov [rcx + {jb_r13}], r13
    mov [rcx + {jb_r14}], r14
    mov [rcx + {jb_r15}], r15
    mov rax, [rsp]
    mov [rcx + {jb_rip}], rax
    stmxcsr [rcx + {jb_mxcsr}]
    fnstcw [rcx + {jb_fpcsr}]
    mov word ptr [rcx + {jb_spare}], 0
    movdqu [rcx + {jb_xmm} + 0x00], xmm6
    movdqu [rcx + {jb_xmm} + 0x10], xmm7
    movdqu [rcx + {jb_xmm} + 0x20], xmm8
    movdqu [rcx + {jb_xmm} + 0x30], xmm9
    movdqu [rcx + {jb_xmm} + 0x40], xmm10
    movdqu [rcx + {jb_xmm} + 0x50], xmm11
    movdqu [rcx + {jb_xmm} + 0x60], xmm12
    movdqu [rcx + {jb_xmm} + 0x70], xmm13
    movdqu [rcx + {jb_xmm} + 0x80], xmm14
    movdqu [rcx + {jb_xmm} + 0x90], xmm15
    xor eax, eax
    ret

    .globl _setjmpex
    .def _setjmpex; .scl 2; .type 32; .endef
_setjmpex:
    jmp _setjmp

    // NTSTATUS RtlCopyMappedMemory(dst, src, length): a copy whose access
    // violation becomes the status. The frame's handler unwinds to the
    // label below with RAX = the exception code.
    .globl RtlCopyMappedMemory
    .def RtlCopyMappedMemory; .scl 2; .type 32; .endef
    .p2align 4
RtlCopyMappedMemory:
    .seh_proc RtlCopyMappedMemory
    .seh_handler {copy_handler}, @except
    push rdi
    .seh_pushreg rdi
    push rsi
    .seh_pushreg rsi
    sub rsp, 0x28
    .seh_stackalloc 0x28
    .seh_endprologue
    mov rdi, rcx
    mov rsi, rdx
    mov rcx, r8
    rep movsb
    xor eax, eax
    .globl minwine_copy_mapped_done
minwine_copy_mapped_done:
    cld
    add rsp, 0x28
    pop rsi
    pop rdi
    ret
    .seh_endproc

    // VOID minwine_call_tls_callback(Callback, DllHandle, Reason, Reserved):
    // the runtime's call of a TLS callback with DLL_THREAD_ATTACH (D981).
    // The frame's handler takes any exception the callback does not handle
    // and unwinds to the label below, so the callback ends there and the
    // thread goes on, as native runs 50464881772 and 50465955894 show.
    .globl minwine_call_tls_callback
    .def minwine_call_tls_callback; .scl 2; .type 32; .endef
    .p2align 4
minwine_call_tls_callback:
    .seh_proc minwine_call_tls_callback
    .seh_handler {tls_handler}, @except
    sub rsp, 0x28
    .seh_stackalloc 0x28
    .seh_endprologue
    mov rax, rcx
    mov rcx, rdx
    mov edx, r8d
    mov r8, r9
    call rax
    // Not an epilogue at the return address: the frame's handler is found
    // only for a PC in the body.
    nop
    .globl minwine_tls_callback_done
minwine_tls_callback_done:
    add rsp, 0x28
    ret
    .seh_endproc

    // minwine_consolidate(const CONTEXT *target, EXCEPTION_RECORD *record,
    // callback): RtlRestoreContext's call of a STATUS_UNWIND_CONSOLIDATE
    // callback (D168). The target CONTEXT is copied to [rsp + 0x20] and a
    // machine frame (its RIP and RSP; MachineFrame, RSP at +0x18) is
    // written past it, at [rsp + 0x4F8]. The
    // unwind codes restore the target's callee-saved registers from the
    // copy and RIP and RSP from the machine frame, so a walk from inside
    // the callback (a catch block) reaches the target frame next. They do
    // not describe the real return path: RBX keeps the entry RSP, and the
    // callback preserves it (Win64). Returns the callback's RAX.
    .globl minwine_consolidate
    .def minwine_consolidate; .scl 2; .type 32; .endef
    .p2align 4
minwine_consolidate:
    .seh_proc minwine_consolidate
    push rbx
    push rsi
    push rdi
    mov rbx, rsp
    and rsp, -16
    sub rsp, 0x28
    .seh_pushframe
    sub rsp, {consolidate_machine_frame}
    .seh_stackalloc {consolidate_machine_frame}
    .seh_savereg rbx, 0x20 + {cx_rbx}
    .seh_savereg rbp, 0x20 + {cx_rbp}
    .seh_savereg rsi, 0x20 + {cx_rsi}
    .seh_savereg rdi, 0x20 + {cx_rdi}
    .seh_savereg r12, 0x20 + {cx_r12}
    .seh_savereg r13, 0x20 + {cx_r13}
    .seh_savereg r14, 0x20 + {cx_r14}
    .seh_savereg r15, 0x20 + {cx_r15}
    .seh_savexmm xmm6, 0x20 + {cx_xmm0} + 6 * 16
    .seh_savexmm xmm7, 0x20 + {cx_xmm0} + 7 * 16
    .seh_savexmm xmm8, 0x20 + {cx_xmm0} + 8 * 16
    .seh_savexmm xmm9, 0x20 + {cx_xmm0} + 9 * 16
    .seh_savexmm xmm10, 0x20 + {cx_xmm0} + 10 * 16
    .seh_savexmm xmm11, 0x20 + {cx_xmm0} + 11 * 16
    .seh_savexmm xmm12, 0x20 + {cx_xmm0} + 12 * 16
    .seh_savexmm xmm13, 0x20 + {cx_xmm0} + 13 * 16
    .seh_savexmm xmm14, 0x20 + {cx_xmm0} + 14 * 16
    .seh_savexmm xmm15, 0x20 + {cx_xmm0} + 15 * 16
    .seh_endprologue
    mov r10, rdx
    mov r11, r8
    mov rsi, rcx
    lea rdi, [rsp + 0x20]
    mov ecx, {cx_size} / 8
    rep movsq
    mov rax, [rsp + 0x20 + {cx_rip}]
    mov [rsp + {consolidate_machine_frame} + {mf_rip}], rax
    mov rax, [rsp + 0x20 + {cx_rsp}]
    mov [rsp + {consolidate_machine_frame} + {mf_rsp}], rax
    mov rcx, r10
    call r11
    mov rsp, rbx
    pop rdi
    pop rsi
    pop rbx
    ret
    .seh_endproc

    // rustc exports only Rust items: export these as guest-build exports
    // forwarders (D12).
    .section .drectve,"yni"
    .ascii " -export:KiUserExceptionDispatcher -export:RtlCaptureContext -export:RtlCaptureContext2"
    .ascii " -export:_setjmp -export:_setjmpex -export:RtlCopyMappedMemory"
    .ascii " -export:minwine_call_tls_callback"
"#,
    dispatch = sym ki_user_exception_dispatcher,
    nested = sym nested_exception_handler,
    collided = sym collided_unwind_handler,
    copy_handler = sym copy_mapped_handler,
    tls_handler = sym tls_callback_handler,
    frame_size = const size_of::<HandlerFrame>(),
    frame_dc = const offset_of!(HandlerFrame, dispatcher_context),
    frame_handler = const HANDLER_ARGUMENT,
    // The CONTEXT (D688 rule 5: its offsets from nt_types::abi::Context).
    cx_flags = const offset_of!(Context, context_flags),
    cx_mxcsr = const offset_of!(Context, mx_csr),
    cx_segcs = const offset_of!(Context, seg_cs),
    cx_segds = const offset_of!(Context, seg_ds),
    cx_seges = const offset_of!(Context, seg_es),
    cx_segfs = const offset_of!(Context, seg_fs),
    cx_seggs = const offset_of!(Context, seg_gs),
    cx_segss = const offset_of!(Context, seg_ss),
    cx_eflags = const offset_of!(Context, eflags),
    cx_rax = const offset_of!(Context, rax),
    cx_rcx = const offset_of!(Context, rcx),
    cx_rdx = const offset_of!(Context, rdx),
    cx_rbx = const offset_of!(Context, rbx),
    cx_rsp = const offset_of!(Context, rsp),
    cx_rbp = const offset_of!(Context, rbp),
    cx_rsi = const offset_of!(Context, rsi),
    cx_rdi = const offset_of!(Context, rdi),
    cx_r8 = const offset_of!(Context, r8),
    cx_r9 = const offset_of!(Context, r9),
    cx_r10 = const offset_of!(Context, r10),
    cx_r11 = const offset_of!(Context, r11),
    cx_r12 = const offset_of!(Context, r12),
    cx_r13 = const offset_of!(Context, r13),
    cx_r14 = const offset_of!(Context, r14),
    cx_r15 = const offset_of!(Context, r15),
    cx_rip = const offset_of!(Context, rip),
    cx_flt = const offset_of!(Context, flt_save),
    cx_xmm0 = const CONTEXT_XMM0,
    cx_size = const size_of::<Context>(),
    captured_flags = const Context::FULL | Context::SEGMENTS,
    user_cs = const Context::USER_CS,
    user_ss = const Context::USER_SS,
    consolidate_machine_frame = const CONSOLIDATE_MACHINE_FRAME,
    mf_rip = const offset_of!(MachineFrame, rip),
    mf_rsp = const offset_of!(MachineFrame, rsp),
    ef_record = const offset_of!(ExceptionFrame, record),
    ef_machine_frame = const offset_of!(ExceptionFrame, machine_frame),
    // The _JUMP_BUFFER (nt_types::abi::JumpBuffer).
    jb_frame = const offset_of!(JumpBuffer, frame),
    jb_rbx = const offset_of!(JumpBuffer, rbx),
    jb_rsp = const offset_of!(JumpBuffer, rsp),
    jb_rbp = const offset_of!(JumpBuffer, rbp),
    jb_rsi = const offset_of!(JumpBuffer, rsi),
    jb_rdi = const offset_of!(JumpBuffer, rdi),
    jb_r12 = const offset_of!(JumpBuffer, r12),
    jb_r13 = const offset_of!(JumpBuffer, r13),
    jb_r14 = const offset_of!(JumpBuffer, r14),
    jb_r15 = const offset_of!(JumpBuffer, r15),
    jb_rip = const offset_of!(JumpBuffer, rip),
    jb_mxcsr = const offset_of!(JumpBuffer, mx_csr),
    jb_fpcsr = const offset_of!(JumpBuffer, fp_csr),
    jb_spare = const offset_of!(JumpBuffer, spare),
    jb_xmm = const offset_of!(JumpBuffer, xmm),
);

/// The frame of `minwine_execute_handler_for_exception` and `..._for_unwind`
/// (`RtlpExecuteHandlerFor*`), at its establisher frame: the handler call's
/// home slots, then the dispatcher context's address, where the frame's own
/// handler finds it on a nested exception or a collided unwind. ntdll's
/// own: the assembly takes its size and offsets from here as `const`
/// operands (today's 0x38 and 0x30), and the handlers read it with
/// `field!`. It is never built in Rust.
#[cfg(not(target_arch = "x86"))]
#[allow(dead_code)]
#[repr(C)]
struct HandlerFrame {
    /// The home slots of the handler's four arguments.
    home: [u64; 4],
    /// Unused: keeps the call 16-byte aligned.
    spare: [u64; 2],
    /// `r9`, the `DISPATCHER_CONTEXT` the handler was called with.
    dispatcher_context: GuestPtr<DispatcherContext>,
}

/// `Xmm0` in a `CONTEXT`: the union's `FltSave.XmmRegisters[0]`.
#[cfg(not(target_arch = "x86"))]
const CONTEXT_XMM0: usize = offset_of!(Context, flt_save) + offset_of!(XmmSaveArea32, xmm_registers);

/// `minwine_consolidate`'s allocation, and where its machine frame sits
/// (right above it): the home slots (0x20), the CONTEXT copy, and 8 bytes
/// that, with the 0x28 above, keep RSP 16-byte aligned at the call.
#[cfg(not(target_arch = "x86"))]
const CONSOLIDATE_MACHINE_FRAME: usize = 0x20 + size_of::<Context>() + 8;

// Today's literals, which the assembly had.
#[cfg(not(target_arch = "x86"))]
const _: () = assert!(CONTEXT_XMM0 == 0x1A0 && CONSOLIDATE_MACHINE_FRAME == 0x4F8 && size_of::<Context>() == 0x4D0);
#[cfg(not(target_arch = "x86"))]
const _: () =
    assert!(Context::FULL | Context::SEGMENTS == 0x10_000F && Context::USER_CS == 0x33 && Context::USER_SS == 0x2B);
#[cfg(not(target_arch = "x86"))]
const _: () = assert!(offset_of!(JumpBuffer, spare) == 0x5E && offset_of!(JumpBuffer, xmm) == 0x60);
#[cfg(not(target_arch = "x86"))]
const _: () = assert!(offset_of!(MachineFrame, rip) == 0 && offset_of!(MachineFrame, rsp) == 0x18);
// The dispatcher's frame: the CONTEXT at RSP (passed as RSP), the record
// and the machine frame above it.
#[cfg(not(target_arch = "x86"))]
const _: () = assert!(offset_of!(ExceptionFrame, context) == 0);
#[cfg(not(target_arch = "x86"))]
const _: () =
    assert!(offset_of!(ExceptionFrame, record) == 0x4F0 && offset_of!(ExceptionFrame, machine_frame) == 0x590);

/// The frame's fifth argument (`handler`) from its establisher frame: past
/// the frame, the return address and the caller's four home slots.
#[cfg(not(target_arch = "x86"))]
const HANDLER_ARGUMENT: usize = size_of::<HandlerFrame>() + 8 + 4 * 8;

// Today's offsets; RSP stays 16-byte aligned at the call (the entry RSP is
// 8 past a multiple of 16).
#[cfg(not(target_arch = "x86"))]
const _: () = assert!(size_of::<HandlerFrame>() == 0x38 && size_of::<HandlerFrame>() % 16 == 8);
#[cfg(not(target_arch = "x86"))]
const _: () = assert!(offset_of!(HandlerFrame, dispatcher_context) == 0x30 && HANDLER_ARGUMENT == 0x60);

// ------------------------------------------------------------ the inverted table

/// `KiUserInvertedFunctionTable` (D77, D699): the storage of an
/// `nt_types::abi::InvertedFunctionTable`, which the runtime writes and
/// the lookup reads (`rtl::unwind::lookup_image`) without a lock,
/// retrying while the epoch is odd or changes. Atomics, so no Rust
/// reference covers memory another thread writes; nothing here reads it
/// as the struct.
#[cfg(not(target_arch = "x86"))]
#[repr(C, align(8))]
pub struct InvertedFunctionTable([AtomicU32; TABLE_WORDS]);

/// The table's size in `u32`s (0x3010 bytes).
#[cfg(not(target_arch = "x86"))]
const TABLE_WORDS: usize = size_of::<nt_types::abi::InvertedFunctionTable>() / 4;
#[cfg(not(target_arch = "x86"))]
const _: () = assert!(TABLE_WORDS * 4 == 0x3010);
#[cfg(not(target_arch = "x86"))]
const _: () = assert!(core::mem::align_of::<nt_types::abi::InvertedFunctionTable>() == 8);

#[cfg(not(target_arch = "x86"))]
#[allow(non_upper_case_globals)]
#[unsafe(no_mangle)]
pub static KiUserInvertedFunctionTable: InvertedFunctionTable =
    InvertedFunctionTable([const { AtomicU32::new(0) }; TABLE_WORDS]);

#[cfg(not(target_arch = "x86"))]
impl InvertedFunctionTable {
    /// Odd while the runtime writes the table, and another number after it.
    fn epoch(&self) -> u32 {
        self.0[offset_of!(nt_types::abi::InvertedFunctionTable, epoch) / 4].load(Ordering::Acquire)
    }
}

/// Memory read as any other: the inverted table, and what the program gives
/// `RtlVirtualUnwind`, whose fault is the program's exception as on Windows.
#[cfg(not(target_arch = "x86"))]
struct Raw;

#[cfg(not(target_arch = "x86"))]
impl Memory for Raw {
    fn read(&self, addr: u64, buf: &mut [u8]) -> bool {
        ptr::copy(buf.as_mut_ptr() as u64, addr, buf.len() as u64);
        true
    }

    fn write(&mut self, addr: u64, buf: &[u8]) -> bool {
        ptr::copy(addr, buf.as_ptr() as u64, buf.len() as u64);
        true
    }

    fn load_acquire_u32(&self, addr: u64) -> Result<u32, Error> {
        Ok(ptr::load_u32(addr))
    }
}

/// Memory of which nobody knows whether it is there: a read or a write that
/// faults is `false`, and neither the program nor a debugger hears of it
/// ([`ptr::try_copy`]).
#[cfg(not(target_arch = "x86"))]
pub(crate) struct Tried;

#[cfg(not(target_arch = "x86"))]
impl Memory for Tried {
    fn read(&self, addr: u64, buf: &mut [u8]) -> bool {
        let from = GuestPtr::new(addr); // raw-address: rtl's walks have numbers for addresses.
        // A register's worth, as nearly all of them are.
        if let Ok(word) = <&mut [u8; 8]>::try_from(&mut *buf) {
            let v = ptr::try_load(from, ptr::LoadSize::Eight);
            *word = v.unwrap_or(0).to_le_bytes();
            return v.is_some();
        }
        ptr::try_copy(GuestPtr::new(buf.as_mut_ptr() as u64), from, buf.len()) // raw-address: a slice of this function's
    }

    fn write(&mut self, addr: u64, buf: &[u8]) -> bool {
        ptr::try_copy(GuestPtr::new(addr), GuestPtr::new(buf.as_ptr() as u64), buf.len()) // raw-address: as above.
    }
}

/// What lies in `[start, end)`, and nothing else.
#[cfg(not(target_arch = "x86"))]
struct Within {
    start: u64,
    end: u64,
}

#[cfg(not(target_arch = "x86"))]
impl Memory for Within {
    fn read(&self, addr: u64, buf: &mut [u8]) -> bool {
        let inside = addr >= self.start && addr.checked_add(buf.len() as u64).is_some_and(|e| e <= self.end);
        inside && Tried.read(addr, buf)
    }

    fn write(&mut self, _addr: u64, _buf: &[u8]) -> bool {
        false
    }
}

/// How often a lookup gives the processor away while the runtime writes the
/// inverted table: some ten seconds. Only a runtime that has stopped in the
/// middle takes that long.
#[cfg(not(target_arch = "x86"))]
const WRITER_WAITS: u32 = 10_000_000;

/// The image covering `pc`: its entry in the inverted function table, or,
/// while the process starts, an image view's (D981).
///
/// That no image covers `pc` counts only if the table was the same before
/// and after the search: a thread of the runtime that loses its processor
/// while it writes keeps it odd for longer than `lookup_image` tries, and a
/// function that is not found would be taken for a leaf (D1431).
#[cfg(not(target_arch = "x86"))]
fn image_entry(pc: u64) -> Option<InvertedFunctionTableEntry> {
    let table = &KiUserInvertedFunctionTable;
    for _ in 0..WRITER_WAITS {
        let before = table.epoch();
        if let Ok(Some(e)) = unwind::lookup_image(&Raw, table as *const InvertedFunctionTable as u64, pc) {
            return Some(e);
        }
        if before & 1 == 0 && table.epoch() == before {
            break;
        }
        guest_common::sync::yield_now();
    }
    start_up_view(pc)
}

// ------------------------------------------------------------ start-up views (D981)

/// Set until the first thread enters `RtlUserThreadStart` (thread.rs),
/// which the main thread does once the loader has initialized every module
/// and run the exe's TLS callbacks, before the exe's entry point; any other
/// thread waits for the loader lock until then (D981).
#[cfg(not(target_arch = "x86"))]
pub(crate) static PROCESS_STARTING: AtomicBool = AtomicBool::new(true);

/// `MEM_COMMIT`, `MEM_IMAGE`, `PAGE_GUARD`.
#[cfg(not(target_arch = "x86"))]
const MEM_COMMIT: u32 = 0x1000;
#[cfg(not(target_arch = "x86"))]
const MEM_IMAGE: u32 = 0x100_0000;
#[cfg(not(target_arch = "x86"))]
const PAGE_GUARD: u32 = 0x100;
/// The protections a read may go through: `PAGE_READONLY`, `_READWRITE`,
/// `_WRITECOPY`, `PAGE_EXECUTE_READ`, `_READWRITE`, `_WRITECOPY`.
#[cfg(not(target_arch = "x86"))]
const READABLE: u32 = 0x02 | 0x04 | 0x08 | 0x20 | 0x40 | 0x80;
/// Regions of one view followed at most (one per run of pages of one
/// protection; bounds the walk).
#[cfg(not(target_arch = "x86"))]
const MAX_VIEW_REGIONS: usize = 1024;

/// `NtQueryVirtualMemory(MemoryBasicInformation)` of `addr`.
#[cfg(not(target_arch = "x86"))]
fn region(addr: u64) -> Option<MemoryBasicInformation> {
    let addr = GuestPtr::new(addr); // raw-address: a place in the code
    let mut mbi = MemoryBasicInformation::default();
    let len = size_of::<MemoryBasicInformation>();
    let s = stubs::NtQueryVirtualMemory(
        Handle::CURRENT_PROCESS,
        addr,
        0,
        GuestPtr::of(&mut mbi).cast(),
        len,
        GuestPtr::null(),
    );
    (s == NtStatus::SUCCESS).then_some(mbi)
}

/// A committed region whose pages may be read.
#[cfg(not(target_arch = "x86"))]
fn readable_region(r: &MemoryBasicInformation) -> bool {
    r.state == MEM_COMMIT && r.protect & READABLE != 0 && r.protect & PAGE_GUARD == 0
}

/// While the process starts, the image view that covers `pc`: a
/// `MEM_IMAGE` allocation the loader does not list (a module it loaded is
/// in the inverted table, searched first), mapped with
/// `NtMapViewOfSection`, as an entry built from its own PE32+ headers and
/// exception directory. Native runs 50464881772 and 50465955894 of
/// `m11_mapdll_probe` (`map.preloader.tls`) show `RtlLookupFunctionEntry`
/// finding such a view's entry, with the view as image base, and
/// `RtlPcToFileHeader` the view, for a lookup in the exe's TLS callback;
/// in `main`, on a thread, or in a later `DLL_THREAD_ATTACH`, neither
/// finds it. Windows' mechanism is not documented and not observed (D981).
///
/// Nothing in the view is trusted: the memory manager gives its extent,
/// the headers are read only inside their readable region, the image must
/// lie inside the view's committed extent, and a table outside a readable
/// region is dropped (the view is still the image, without functions).
#[cfg(not(target_arch = "x86"))]
fn start_up_view(pc: u64) -> Option<InvertedFunctionTableEntry> {
    if !PROCESS_STARTING.load(Ordering::Acquire) || !(GUEST_START..GUEST_END).contains(&pc) {
        return None;
    }
    let at = region(pc)?;
    if at.type_ != MEM_IMAGE || at.state != MEM_COMMIT {
        return None;
    }
    let base = at.allocation_base;
    // The view's committed extent, region by region from its base.
    let mut end = base;
    for _ in 0..MAX_VIEW_REGIONS {
        let Some(q) = region(end) else { break };
        if q.allocation_base != base || q.state != MEM_COMMIT || q.type_ != MEM_IMAGE {
            break;
        }
        end = q.base_address.saturating_add(q.region_size);
    }
    let head = region(base).filter(readable_region)?;
    let headers = Within { start: base, end: head.base_address.saturating_add(head.region_size) };
    let mut e = stackwalk::image_entry(&headers, base)?;
    if u64::from(e.size_of_image) > end - base || !e.contains(pc) {
        return None;
    }
    if e.size_of_table != 0 {
        let table_end = e.function_table + u64::from(e.size_of_table);
        let fits = region(e.function_table)
            .filter(readable_region)
            .is_some_and(|r| table_end <= r.base_address.saturating_add(r.region_size));
        if !fits {
            e.function_table = 0;
            e.size_of_table = 0;
        }
    }
    Some(e)
}

/// Where `pc` lies: a function of an image or of a dynamic table, a leaf,
/// or host code (above the guest range). A PC below the guest range is a
/// leaf: a guest call or jump through a NULL or small pointer took it
/// there (M9 Task 41, native run r1 of m9_delayload_probe), and Windows
/// unwinds it by the return address at RSP.
#[cfg(not(target_arch = "x86"))]
pub(crate) fn lookup(pc: u64) -> Lookup {
    if pc < GUEST_START {
        return Lookup::Leaf;
    }
    if pc >= GUEST_END {
        return Lookup::Outside;
    }
    let Some(image) = image_entry(pc) else { return functable::lookup(pc).unwrap_or(Lookup::Leaf) };
    let count = image.size_of_table / size_of::<RuntimeFunction>() as u32;
    let table = GuestPtr::new(image.function_table); // raw-address: the inverted table's.
    match search(table, count, image.image_base, pc) {
        Some((entry_addr, entry)) => Lookup::Function { image_base: image.image_base, entry_addr, entry },
        None => Lookup::Leaf,
    }
}

/// The entry for `pc` in a sorted table, and its address: the one that it stands for, if it
/// stands for another.
#[cfg(not(target_arch = "x86"))]
pub(crate) fn search(
    table: GuestPtr<RuntimeFunction>,
    count: u32,
    base: u64,
    pc: u64,
) -> Option<(u64, RuntimeFunction)> {
    let offset = u32::try_from(pc.checked_sub(base)?).ok()?;
    let at = ptr::search_functions(table, count, offset)?;
    let entry = ptr::try_read(at)?;
    if entry.unwind_data & 1 == 0 {
        return Some((at.addr(), entry)); // raw-address: rtl's, both.
    }
    unwind::search_table(&Tried, at.addr(), 1, base, pc).ok()? // raw-address: `rtl` has numbers
}

// ------------------------------------------------------------ the walk

/// The dispatcher's view of memory and its calls into handlers.
#[cfg(not(target_arch = "x86"))]
struct Walk {
    /// The thread's stack: its limit and its base.
    stack: (u64, u64),
}

#[cfg(not(target_arch = "x86"))]
impl Walk {
    fn new() -> Walk {
        let t = ptr::this_teb();
        Walk { stack: (field!(t, Teb.stack_limit).read(), field!(t, Teb.stack_base).read()) }
    }
}

#[cfg(not(target_arch = "x86"))]
impl Memory for Walk {
    fn read(&self, addr: u64, buf: &mut [u8]) -> bool {
        Tried.read(addr, buf)
    }

    fn write(&mut self, addr: u64, buf: &[u8]) -> bool {
        Tried.write(addr, buf)
    }
}

#[cfg(not(target_arch = "x86"))]
impl Env for Walk {
    fn lookup(&self, pc: u64) -> Result<Lookup, Error> {
        Ok(lookup(pc))
    }

    fn stack_limits(&self) -> (u64, u64) {
        self.stack
    }

    fn outermost(&self, function: u64) -> bool {
        let function = GuestPtr::new(function); // raw-address: rtl's environment has numbers
        function == ptr::rtl_user_thread_start() || function == ptr::call_from_host()
    }

    fn call_handler(&mut self, call: HandlerCall<'_>) -> u32 {
        let walk = GuestPtr::of(call.walk);
        call.dc.context_record = walk.addr(); // raw-address: rtl's structures have numbers.
        ptr::execute_handler(
            call.unwinding,
            GuestPtr::new(call.record), // raw-address: `rtl` has numbers
            GuestPtr::new(call.frame),  // raw-address: `rtl` has numbers
            call.context.map_or(walk, GuestPtr::new),
            GuestPtr::of(call.dc),
            FnPtr::new(call.handler), // raw-address: `rtl` has numbers
        )
    }
}

/// Is the exception that `record` tells of an unwind's?
pub(crate) fn unwinding(record: GuestPtr<ExceptionRecord>) -> bool {
    field!(record, ExceptionRecord.exception_flags).read() & ExceptionRecord::UNWIND != 0
}

/// The handler of `RtlpExecuteHandlerForException`'s frame: an exception
/// raised inside a handler is nested. The new dispatch learns the frame of
/// the handler that raised it.
#[cfg(not(target_arch = "x86"))]
#[cfg_attr(not(windows), allow(dead_code))] // called from the assembly, which is Windows-only
extern "system" fn nested_exception_handler(
    record: GuestPtr<ExceptionRecord>,
    frame: GuestPtr<StackFrame>,
    _context: GuestPtr<Context>,
    dc: GuestPtr<DispatcherContext>,
) -> u32 {
    if unwinding(record) {
        return disp::CONTINUE_SEARCH;
    }
    let original = field!(frame.cast::<HandlerFrame>(), HandlerFrame.dispatcher_context).read();
    let establisher = field!(original, DispatcherContext.establisher_frame).read();
    field!(dc, DispatcherContext.establisher_frame).write(establisher);
    disp::NESTED_EXCEPTION
}

/// The handler of `RtlpExecuteHandlerForUnwind`'s frame: an unwind that
/// passes it collided with the unwind that called the handler. The new
/// unwind takes over the old one's dispatcher context, all but `TargetIp`.
#[cfg(not(target_arch = "x86"))]
#[cfg_attr(not(windows), allow(dead_code))] // called from the assembly, which is Windows-only
extern "system" fn collided_unwind_handler(
    record: GuestPtr<ExceptionRecord>,
    frame: GuestPtr<StackFrame>,
    _context: GuestPtr<Context>,
    dc: GuestPtr<DispatcherContext>,
) -> u32 {
    if !unwinding(record) {
        return disp::CONTINUE_SEARCH;
    }
    let original = field!(frame.cast::<HandlerFrame>(), HandlerFrame.dispatcher_context).read().read();
    dc.write(DispatcherContext { target_ip: field!(dc, DispatcherContext.target_ip).read(), ..original });
    disp::COLLIDED_UNWIND
}

// ------------------------------------------------------------ dispatch

/// `RtlDispatchException`: the vectored handlers, then the frames, then
/// the vectored continue handlers. True if the exception's context is to
/// be resumed.
#[cfg(not(target_arch = "x86"))]
fn dispatch_exception(record: GuestPtr<ExceptionRecord>, context: GuestPtr<Context>) -> bool {
    let e = ExceptionPointers { record, context };
    if vectored::handled(e) {
        return true;
    }
    let (r, c) = (record.addr(), context.addr()); // raw-address: `rtl` has numbers
    match rtl::except::dispatch(&mut Walk::new(), r, c) {
        Ok(Dispatched::Continue) => {
            vectored::continued(e);
            true
        }
        Ok(Dispatched::Unhandled) => false,
        Err(status) => raise_nested(status, record),
    }
}

/// Raise `status` as a noncontinuable exception whose record chains to
/// `record` (a bad disposition, continuing a noncontinuable exception, a
/// bad stack while unwinding).
pub(crate) fn raise_nested(status: NtStatus, record: GuestPtr<ExceptionRecord>) -> ! {
    let mut r = ExceptionRecord {
        exception_code: status.to_raw(),
        exception_flags: ExceptionRecord::NONCONTINUABLE,
        exception_record: nt_types::narrow(record.addr()), // raw-address: the ABI's.
        ..ExceptionRecord::default()
    };
    let r = GuestPtr::of(&mut r);
    RtlRaiseException(r);
    second_chance(r, GuestPtr::null())
}

/// Go on with the thread as `context` is now, which nobody needs after that.
#[cfg(not(target_arch = "x86"))]
fn resume(context: GuestPtr<Context>) -> ! {
    restore(context)
}

#[cfg(not(target_arch = "x86"))]
#[cfg_attr(not(windows), allow(dead_code))] // called from the assembly, which is Windows-only
extern "system" fn ki_user_exception_dispatcher(record: GuestPtr<ExceptionRecord>, context: GuestPtr<Context>) -> ! {
    if load_failed(record, context) {
        resume(context)
    }
    if debug::fault(record, context) || dispatch_exception(record, context) {
        take_debug_registers(context);
        resume(context)
    }
    second_chance(record, context)
}

/// An access violation in one of [`ptr::try_load`]'s or [`ptr::try_copy`]'s
/// accesses is its answer, not an exception: the thread goes on with `context`
/// as it is now.
#[cfg_attr(not(windows), allow(dead_code))] // called from the assembly, which is Windows-only
pub(crate) fn load_failed(record: GuestPtr<ExceptionRecord>, context: GuestPtr<ThreadContext>) -> bool {
    #[cfg(not(target_arch = "x86"))]
    let pc = field!(context, Context.rip);
    #[cfg(target_arch = "x86")]
    let pc = field!(context, Context32.eip);
    let Some(failed) = ptr::failed_load(nt_types::wide(pc.read())) else { return false }; // raw-address: a register
    let code = field!(record, ExceptionRecord.exception_code).read();
    let unreadable = [NtStatus::ACCESS_VIOLATION, NtStatus::IN_PAGE_ERROR].contains(&NtStatus(code));
    if unreadable {
        pc.write(nt_types::narrow(failed));
    }
    unreadable
}

/// Nothing handled the exception: log it (and its stack, when `context`
/// is not NULL) and end the process with its code (D78, D79, D843).
pub(crate) fn second_chance(record: GuestPtr<ExceptionRecord>, context: GuestPtr<ThreadContext>) -> ! {
    if debug::unhandled(record, context) {
        let _ = NtContinue(context, 0);
    }
    log_unhandled(record, context);
    stubs::NtTerminateProcess(Handle::CURRENT_PROCESS, NtStatus(exit_code(record)));
    guest_common::rt::fail_fast(NtStatus::INTERNAL_ERROR)
}

/// Set once an unhandled exception's stack report (D843) has started; the
/// process ends after it.
pub(crate) static REPORTING: AtomicBool = AtomicBool::new(false);
/// The code of the exception whose stack is reported.
static REPORTED_CODE: AtomicU32 = AtomicU32::new(0);

/// The status an unhandled exception ends the process with: its code, or,
/// once a stack report has started, the reported exception's code, so an
/// exception the report itself raises (a corrupt module list) does not
/// change the exit status (D843).
fn exit_code(record: GuestPtr<ExceptionRecord>) -> u32 {
    if REPORTING.load(Ordering::Acquire) {
        return REPORTED_CODE.load(Ordering::Acquire);
    }
    field!(record, ExceptionRecord.exception_code).read()
}

/// `unhandled exception 0x<code> at 0x<address>`, for an access violation
/// with what it did and where (D1227), through `MinwineLog`, then the stack of
/// `context` when it is not NULL (D843).
pub(crate) fn log_unhandled(record: GuestPtr<ExceptionRecord>, context: GuestPtr<ThreadContext>) {
    let r = record.read();
    let mut line = [0u8; 96];
    let mut n = 0;
    let mut text = |line: &mut [u8; 96], t: &[u8]| {
        line[n..n + t.len()].copy_from_slice(t);
        n += t.len();
    };
    text(&mut line, b"unhandled exception ");
    let mut hex = [0u8; 18];
    text(&mut line, format_hex(&mut hex, r.exception_code.into(), 8));
    text(&mut line, b" at ");
    text(&mut line, format_hex(&mut hex, nt_types::wide(r.exception_address), 1)); // raw-address: printed
    if r.exception_code == NtStatus::ACCESS_VIOLATION.to_raw() && r.number_parameters >= 2 {
        text(
            &mut line,
            match r.exception_information[0] {
                0 => b" reading ",
                1 => b" writing ",
                _ => b" executing ",
            },
        );
        text(&mut line, format_hex(&mut hex, nt_types::wide(r.exception_information[1]), 1)); // raw-address: a parameter of the exception
    }
    stubs::minwine_log(&line[..n]);
    if !context.is_null() {
        log_stack(r.exception_code, context);
    }
}

/// Give `f` the process and the calling thread's stack for a report. All of it
/// is read with [`Tried`].
#[cfg(not(target_arch = "x86"))]
fn report(f: impl FnOnce(&stackwalk::Process<'_, Tried>)) {
    let ldr = field!(ptr::peb(), Peb.ldr).read();
    let find = |pc: u64| Ok(lookup(pc));
    let module = |addr: u64| stackwalk::module_at(&Tried, ldr, addr);
    let stack_base = field!(ptr::this_teb(), Teb.stack_base).read();
    f(&stackwalk::Process { mem: &Tried, lookup: &find, module: &module, stack_base })
}

/// The registers and call stack of the unhandled exception's `context`,
/// through `MinwineLog` (D843). Only the first report of the
/// process runs: an exception it raises ends the process with the reported
/// code ([`exit_code`]).
#[cfg(not(target_arch = "x86"))]
fn log_stack(code: u32, context: GuestPtr<Context>) {
    if REPORTING.load(Ordering::Acquire) {
        stubs::minwine_log(b"call stack not shown: another report (D843) has started");
        return;
    }
    REPORTED_CODE.store(code, Ordering::Release);
    if REPORTING.swap(true, Ordering::AcqRel) {
        return;
    }
    let c = context.read();
    report(|p| stackwalk::report(p, &c, &mut |line| stubs::minwine_log(line)));
}

// ------------------------------------------------------------ exit report (D853)

/// Set once the process's exit report (D853) has started.
#[cfg(not(target_arch = "x86"))]
static EXIT_REPORTED: AtomicBool = AtomicBool::new(false);

/// Is the exit report (D853) wanted for a self-exit with `status`: the
/// runtime set the `MINWINE_EXIT_STACK` flag, the status is not 0, and
/// neither this report nor an unhandled exception's (D843) has run.
#[cfg(not(target_arch = "x86"))]
pub(crate) fn exit_stack_wanted(status: u32) -> bool {
    let page = GuestPtr::<KuserSharedDataPage>::new(KUSER_SHARED_DATA); // raw-address: a fixed address (docs/abi.md)
    stackwalk::exit_report_wanted(field!(page, KuserSharedDataPage.minwine_flags).read(), status)
        && !EXIT_REPORTED.load(Ordering::Acquire)
        && !REPORTING.load(Ordering::Acquire)
}

/// The exiting thread's call stack, through `MinwineLog` (D853). The caller is
/// the exiting export (`RtlExitUserProcess`, `NtTerminateProcess`), checked
/// [`exit_stack_wanted`] first and calls this before anything is torn
/// down; the walk starts here and skips this frame and the export's, so
/// frame 0 is the export's caller. Never inlined: the two frames skipped
/// must be there. Once per process.
#[cfg(not(target_arch = "x86"))]
#[inline(never)]
pub(crate) fn log_exit_stack(status: u32) {
    if EXIT_REPORTED.swap(true, Ordering::AcqRel) {
        return;
    }
    let c = ptr::here();
    report(|p| stackwalk::exit_report(p, &c, status, 2, &mut |line| stubs::minwine_log(line)));
}

// ------------------------------------------------------------ filter report (D854)

/// Set once the process's filter report (D854) has started.
#[cfg(not(target_arch = "x86"))]
static FILTER_REPORTED: AtomicBool = AtomicBool::new(false);

/// `VOID minwine_report_unhandled(PEXCEPTION_POINTERS ExceptionPointers)`:
/// minwine's private export (D854), which kernelbase's
/// `UnhandledExceptionFilter` calls before anything else. With the
/// `MINWINE_EXIT_STACK` flag set, the exception's record, the registers of
/// its context and the call stack from it, through `MinwineLog`
/// (`rtl::stackwalk::filter_report`), once per process; nothing otherwise,
/// and nothing once D843's report has started. A bad pointer ends the report
/// with a line, not a fault.
#[cfg(not(target_arch = "x86"))]
#[unsafe(no_mangle)]
pub extern "system" fn minwine_report_unhandled(pointers: GuestPtr<ExceptionPointers>) {
    let page = GuestPtr::<KuserSharedDataPage>::new(KUSER_SHARED_DATA); // raw-address: a fixed address (docs/abi.md)
    if !stackwalk::filter_report_wanted(field!(page, KuserSharedDataPage.minwine_flags).read())
        || REPORTING.load(Ordering::Acquire)
        || FILTER_REPORTED.swap(true, Ordering::AcqRel)
    {
        return;
    }
    // A number: rtl's.
    report(|p| stackwalk::filter_report(p, pointers.addr(), &mut |line| stubs::minwine_log(line))); // raw-address: `rtl` has numbers
}

/// Does `process` name this process: its pseudo handle, or a handle whose
/// process id is this one's? NULL (every thread but the caller's) does not.
pub(crate) fn is_this_process(process: Handle) -> bool {
    if process == Handle::CURRENT_PROCESS {
        return true;
    }
    if process.is_null() {
        return false;
    }
    let mut pbi = ProcessBasicInformation::default();
    let size = size_of::<ProcessBasicInformation>() as u32;
    let s = stubs::NtQueryInformationProcess(process, 0, GuestPtr::of(&mut pbi).cast(), size, GuestPtr::null());
    let own = field!(ptr::this_teb(), Teb.client_id).read().unique_process;
    s == NtStatus::SUCCESS && pbi.unique_process_id == own
}

/// `0x` and `v` in upper-case hex, at least `min` digits.
fn format_hex(buf: &mut [u8; 18], v: u64, min: usize) -> &[u8] {
    let digits = ((64 - v.leading_zeros() as usize).div_ceil(4)).max(min).min(16);
    buf[0] = b'0';
    buf[1] = b'x';
    for i in 0..digits {
        buf[2 + i] = b"0123456789ABCDEF"[(v >> (4 * (digits - 1 - i)) & 15) as usize];
    }
    &buf[..2 + digits]
}

/// Can the program's record and context be read? The calls that go to the
/// kernel on Windows return `STATUS_ACCESS_VIOLATION` if not (run A48).
pub(crate) fn readable(record: GuestPtr<ExceptionRecord>, context: GuestPtr<ThreadContext>) -> bool {
    // A record's parameters are there as far as it counts them.
    ptr::try_read(field!(record, ExceptionRecord.exception_code)).is_some()
        && ptr::try_read(field!(record, ExceptionRecord.number_parameters)).is_some()
        && ptr::can_read(context)
}

/// `NTSTATUS NtRaiseException(PEXCEPTION_RECORD ExceptionRecord, PCONTEXT ContextRecord,
/// BOOLEAN FirstChance)`: dispatch, or with `FirstChance` FALSE end the
/// process (D78).
#[cfg(not(target_arch = "x86"))]
#[unsafe(no_mangle)]
pub extern "system" fn NtRaiseException(
    record: GuestPtr<ExceptionRecord>,
    context: GuestPtr<Context>,
    first_chance: u8,
) -> NtStatus {
    body_NtRaiseException(record, context, first_chance)
}

/// `NtRaiseException` itself, which a raw `syscall` reaches whatever the export's
/// bytes hold (D1011).
#[cfg(not(target_arch = "x86"))]
#[allow(non_snake_case)]
#[inline(never)]
pub(crate) extern "system" fn raw_NtRaiseException(
    record: GuestPtr<ExceptionRecord>,
    context: GuestPtr<Context>,
    first_chance: u8,
) -> NtStatus {
    // A barrier, so this copy is not merged with the export (D1011).
    core::hint::black_box(());
    body_NtRaiseException(record, context, first_chance)
}

/// The body `NtRaiseException` and its raw entry share.
#[cfg(not(target_arch = "x86"))]
#[allow(non_snake_case)]
#[inline(always)]
fn body_NtRaiseException(record: GuestPtr<ExceptionRecord>, context: GuestPtr<Context>, first_chance: u8) -> NtStatus {
    if !readable(record, context) {
        return NtStatus::ACCESS_VIOLATION;
    }
    if first_chance != 0 && (debug::raised(record, context, true) || dispatch_exception(record, context)) {
        return go_on(context);
    }
    second_chance(record, context)
}

/// Unwind `c` from the function it is in to that function's caller; false in
/// host code, and if the stack or the function's unwind information cannot be
/// read.
#[cfg(not(target_arch = "x86"))]
fn unwind_to_caller(c: &mut Context) -> bool {
    match lookup(c.rip) {
        Lookup::Outside => false,
        Lookup::Leaf => {
            let Ok(rip) = unwind::read_u64(&Tried, c.rsp) else { return false };
            c.rip = rip;
            c.rsp += 8;
            true
        }
        Lookup::Function { image_base, entry, .. } => {
            unwind::virtual_unwind(&Tried, UNW_FLAG_NHANDLER, image_base, c.rip, entry, c, None).is_ok()
        }
    }
}

/// `VOID RtlRaiseException(PEXCEPTION_RECORD ExceptionRecord)`: dispatch
/// with the caller's context; the exception's address is the return
/// address. Returns if a handler continues execution.
#[cfg(not(target_arch = "x86"))]
#[unsafe(no_mangle)]
#[inline(never)]
pub extern "system" fn RtlRaiseException(record: GuestPtr<ExceptionRecord>) {
    let mut c = ptr::here();
    if !unwind_to_caller(&mut c) {
        second_chance(record, GuestPtr::null());
    }
    field!(record, ExceptionRecord.exception_address).write(c.rip);
    let context = GuestPtr::of(&mut c);
    if debug::raised(record, context, false) || dispatch_exception(record, context) {
        // A handler that continues execution returns to the caller from here,
        // which the compiler must not take for a call that never does: ntdll's
        // own callers would have no code after it.
        if core::hint::black_box(true) {
            take_debug_registers(context);
            resume(context)
        }
        return;
    }
    second_chance(record, context)
}

/// `VOID RtlRaiseStatus(NTSTATUS Status)`: a noncontinuable exception.
#[unsafe(no_mangle)]
pub extern "system" fn RtlRaiseStatus(status: NtStatus) {
    let mut r = ExceptionRecord {
        exception_code: status.to_raw(),
        exception_flags: ExceptionRecord::NONCONTINUABLE,
        ..ExceptionRecord::default()
    };
    RtlRaiseException(GuestPtr::of(&mut r));
}

/// `VOID RtlRaiseNoncontinuableException(PEXCEPTION_RECORD ExceptionRecord, PCONTEXT Context)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlRaiseNoncontinuableException(
    record: GuestPtr<ExceptionRecord>,
    context: GuestPtr<ThreadContext>,
) {
    let flags = field!(record, ExceptionRecord.exception_flags);
    flags.write(flags.read() | ExceptionRecord::NONCONTINUABLE);
    let _ = NtRaiseException(record, context, 1);
}

/// `NTSTATUS KiRaiseUserExceptionDispatcher(VOID)`: raise
/// `TEB.ExceptionCode`, as the kernel asks for an invalid handle closed
/// under a debugger.
#[cfg(not(target_arch = "x86"))]
#[unsafe(no_mangle)]
pub extern "system" fn KiRaiseUserExceptionDispatcher() -> u32 {
    let code = field!(ptr::this_teb(), Teb.exception_code).read();
    let mut r = ExceptionRecord { exception_code: code, ..ExceptionRecord::default() };
    RtlRaiseException(GuestPtr::of(&mut r));
    code
}

// ------------------------------------------------------------ continuing

/// EFLAGS bits a context may set: the arithmetic flags, TF, DF, AC, ID, and RF,
/// with which the thread runs the instruction it goes on at even if it has a
/// breakpoint there (D1656); IF and bit 1 are always set.
#[cfg(not(target_arch = "x86"))]
const EFLAGS_USER: u32 = 0x0024_0DD5 | Context::EFLAGS_TF | Context::EFLAGS_RF;
#[cfg(not(target_arch = "x86"))]
const EFLAGS_FIXED: u32 = 0x202;

/// Load `c`, after filling in the floating-point state if its flags lack
/// it and sanitizing what `iretq` and `fxrstor` would refuse, in place.
#[cfg(not(target_arch = "x86"))]
fn restore(c: GuestPtr<Context>) -> ! {
    let (flt_save, mx_csr) = (field!(c, Context.flt_save), field!(c, Context.mx_csr));
    if field!(c, Context.context_flags).read() & Context::FLOATING_POINT != Context::FLOATING_POINT {
        let now = ptr::here();
        flt_save.write(now.flt_save);
        mx_csr.write(now.mx_csr);
    }
    let eflags = field!(c, Context.eflags);
    eflags.write(eflags.read() & EFLAGS_USER | EFLAGS_FIXED);
    let mask = mx_csr.read() & 0xFFFF;
    mx_csr.write(mask);
    field!(flt_save, XmmSaveArea32.mx_csr).write(mask);
    ptr::load_context(c)
}

/// The registers of a `_JUMP_BUFFER` (D80), into `c`.
#[cfg(not(target_arch = "x86"))]
fn apply_jump_buffer(c: &mut Context, j: &JumpBuffer) {
    c.rbx = j.rbx;
    c.rsp = j.rsp;
    c.rbp = j.rbp;
    c.rsi = j.rsi;
    c.rdi = j.rdi;
    c.r12 = j.r12;
    c.r13 = j.r13;
    c.r14 = j.r14;
    c.r15 = j.r15;
    c.rip = j.rip;
    c.mx_csr = j.mx_csr;
    c.flt_save.control_word = j.fp_csr;
    for (n, x) in (6..16).zip(j.xmm) {
        c.set_xmm(n, x.part[0] as u128 | (x.part[1] as u128) << 64);
    }
}

/// A `STATUS_UNWIND_CONSOLIDATE` record's callback: it says where to continue.
#[cfg(not(target_arch = "x86"))]
pub(crate) type ConsolidateCallback = extern "system" fn(GuestPtr<ExceptionRecord>) -> GuestPtr<Code>;

/// `VOID RtlRestoreContext(PCONTEXT ContextRecord, PEXCEPTION_RECORD ExceptionRecord)`:
/// continue at the context, whose debug registers it leaves alone [inferred]. A `STATUS_LONGJUMP` record takes the
/// registers from its jump buffer; a `STATUS_UNWIND_CONSOLIDATE` record's
/// callback returns where to continue. The callback runs in
/// `minwine_consolidate`'s frame, whose unwind information leads to the
/// target context (D168).
#[cfg(not(target_arch = "x86"))]
#[unsafe(no_mangle)]
pub extern "system" fn RtlRestoreContext(context: GuestPtr<Context>, record: GuestPtr<ExceptionRecord>) -> ! {
    continue_for(&mut context.read(), record)
}

/// Continue at `c` as `record` says ([`RtlRestoreContext`]).
#[cfg(not(target_arch = "x86"))]
fn continue_for(c: &mut Context, record: GuestPtr<ExceptionRecord>) -> ! {
    if !record.is_null() && field!(record, ExceptionRecord.number_parameters).read() >= 1 {
        let code = NtStatus(field!(record, ExceptionRecord.exception_code).read());
        let info = GuestSlice::from(field!(record, ExceptionRecord.exception_information)).get(0);
        if code == NtStatus::LONGJUMP {
            apply_jump_buffer(c, &GuestPtr::<JumpBuffer>::new(info).read()); // raw-address: a parameter of the exception
        } else if code == NtStatus::UNWIND_CONSOLIDATE {
            // In a frame that unwinds to the target (D168), not directly.
            c.rip = ptr::consolidate(c, record, FnPtr::new(info)).addr(); // raw-address: a register.
        }
    }
    restore(GuestPtr::of(c))
}

/// `NTSTATUS NtContinue(PCONTEXT ContextRecord, BOOLEAN TestAlert)`: there
/// are no APCs, so the alert does nothing (D74, D78).
#[cfg(not(target_arch = "x86"))]
#[unsafe(no_mangle)]
pub extern "system" fn NtContinue(context: GuestPtr<Context>, _test_alert: u8) -> NtStatus {
    go_on(context)
}

/// `NtContinue` itself, which a raw `syscall` reaches whatever the export's
/// bytes hold (D1011).
#[cfg(not(target_arch = "x86"))]
#[allow(non_snake_case)]
#[inline(never)]
pub(crate) extern "system" fn raw_NtContinue(context: GuestPtr<Context>, _test_alert: u8) -> NtStatus {
    // A barrier, so this copy is not merged with the export (D1011).
    core::hint::black_box(());
    go_on(context)
}

/// What `NtContinue`, `NtContinueEx` and their raw entries do. The debug
/// registers are the context's too, if it says so [inferred] (D1656).
#[cfg(not(target_arch = "x86"))]
#[inline(always)]
fn go_on(context: GuestPtr<Context>) -> NtStatus {
    let Some(mut c) = ptr::try_read(context) else { return NtStatus::ACCESS_VIOLATION };
    take_debug_registers(GuestPtr::of(&mut c));
    restore(GuestPtr::of(&mut c))
}

/// `NTSTATUS NtContinueEx(PCONTEXT ContextRecord, PVOID ContinueArgument)`
#[cfg(not(target_arch = "x86"))]
#[unsafe(no_mangle)]
pub extern "system" fn NtContinueEx(context: GuestPtr<Context>, _argument: GuestPtr<c_void>) -> NtStatus {
    go_on(context)
}

/// `NtContinueEx` itself, which a raw `syscall` reaches whatever the export's
/// bytes hold (D1011).
#[cfg(not(target_arch = "x86"))]
#[allow(non_snake_case)]
#[inline(never)]
pub(crate) extern "system" fn raw_NtContinueEx(context: GuestPtr<Context>, _argument: GuestPtr<c_void>) -> NtStatus {
    // A barrier, so this copy is not merged with the export (D1011).
    core::hint::black_box(());
    go_on(context)
}

// ------------------------------------------------------------ unwinding

/// `VOID RtlUnwindEx(PVOID TargetFrame, PVOID TargetIp, PEXCEPTION_RECORD ExceptionRecord,
/// PVOID ReturnValue, PCONTEXT ContextRecord, PUNWIND_HISTORY_TABLE HistoryTable)`:
/// run the unwind handlers of every frame up to `TargetFrame`, then
/// continue there at `TargetIp` with RAX = `ReturnValue`. The walk starts
/// at this function's own frame; `ContextRecord` is not needed as scratch.
#[cfg(not(target_arch = "x86"))]
#[unsafe(no_mangle)]
#[inline(never)]
pub extern "system" fn RtlUnwindEx(
    frame: GuestPtr<StackFrame>,
    target_ip: GuestPtr<Code>,
    record: GuestPtr<ExceptionRecord>,
    retval: u64,
    _context: GuestPtr<Context>,
    _history: GuestPtr<c_void>,
) {
    let mut c = ptr::here();
    let mut local = ExceptionRecord::default();
    let record = if record.is_null() {
        local.exception_code = NtStatus::UNWIND.to_raw();
        local.exception_address = c.rip;
        GuestPtr::of(&mut local)
    } else {
        record
    };
    let (to, ip, why) = (frame.addr(), target_ip.addr(), record.addr()); // raw-address: rtl's.
    match rtl::except::unwind(&mut Walk::new(), to, ip, why, retval, &mut c) {
        Ok(()) => continue_for(&mut c, record),
        Err(status) => raise_nested(status, record),
    }
}

/// `VOID RtlUnwind(PVOID TargetFrame, PVOID TargetIp, PEXCEPTION_RECORD ExceptionRecord,
/// PVOID ReturnValue)`
#[cfg(not(target_arch = "x86"))]
#[unsafe(no_mangle)]
pub extern "system" fn RtlUnwind(
    frame: GuestPtr<StackFrame>,
    target_ip: GuestPtr<Code>,
    record: GuestPtr<ExceptionRecord>,
    retval: u64,
) {
    RtlUnwindEx(frame, target_ip, record, retval, GuestPtr::null(), GuestPtr::null());
}

/// `VOID _local_unwind(PVOID TargetFrame, PVOID TargetIp)`
#[cfg(not(target_arch = "x86"))]
#[unsafe(no_mangle)]
pub extern "system" fn _local_unwind(frame: GuestPtr<StackFrame>, target_ip: GuestPtr<Code>) {
    RtlUnwind(frame, target_ip, GuestPtr::null(), 0);
}

/// `void longjmp(jmp_buf env, int value)`: unwind to the `_setjmp` caller's
/// frame through every `__finally` in between, or with a `Frame` of zero
/// restore the buffer directly (D80). A value of 0 returns 1.
#[cfg(not(target_arch = "x86"))]
#[unsafe(no_mangle)]
pub extern "system" fn longjmp(buf: GuestPtr<JumpBuffer>, value: i32) -> ! {
    let value = if value == 0 { 1 } else { value } as u32 as u64;
    let j = buf.read();
    if j.frame != 0 {
        let mut r = ExceptionRecord {
            exception_code: NtStatus::LONGJUMP.to_raw(),
            number_parameters: 1,
            ..ExceptionRecord::default()
        };
        r.exception_information[0] = buf.addr(); // raw-address: the ABI's.
        // A number: the buffer has registers.
        RtlUnwind(GuestPtr::new(j.frame), GuestPtr::new(j.rip), GuestPtr::of(&mut r), value); // raw-address: the buffer has registers
    }
    let mut c = ptr::here();
    apply_jump_buffer(&mut c, &j);
    c.set_reg(unwind::RAX, value);
    restore(GuestPtr::of(&mut c))
}

/// `NTSTATUS RtlGuardCheckLongJumpTarget(PVOID PcValue, BOOL IsFastFail, PBOOL IsLongJumpTarget)`:
/// every target is valid; minwine does not enforce Control Flow Guard
/// (D83).
#[cfg(not(target_arch = "x86"))]
#[unsafe(no_mangle)]
pub extern "system" fn RtlGuardCheckLongJumpTarget(
    _pc: GuestPtr<Code>,
    _fast_fail: u32,
    is_target: GuestPtr<u32>,
) -> NtStatus {
    if !is_target.is_null() {
        is_target.write(1);
    }
    NtStatus::SUCCESS
}

// ------------------------------------------------------------ lookup and virtual unwind

/// `PRUNTIME_FUNCTION RtlLookupFunctionEntry(DWORD64 ControlPc, PDWORD64 ImageBase,
/// PUNWIND_HISTORY_TABLE HistoryTable)`: `ImageBase` stays as it is if neither an
/// image nor a dynamic table has the PC (run A48).
#[cfg(not(target_arch = "x86"))]
#[unsafe(no_mangle)]
pub extern "system" fn RtlLookupFunctionEntry(
    pc: u64,
    image_base: GuestPtr<u64>,
    _history: GuestPtr<c_void>,
) -> GuestPtr<RuntimeFunction> {
    if let Lookup::Function { image_base: base, entry_addr, .. } = lookup(pc) {
        image_base.write(base);
        return GuestPtr::new(entry_addr); // raw-address: rtl's.
    }
    if let Some(image) = image_entry(pc) {
        image_base.write(image.image_base);
    }
    GuestPtr::null()
}

/// `PRUNTIME_FUNCTION RtlLookupFunctionTable(DWORD64 ControlPc, PDWORD64 ImageBase, PULONG Length)`:
/// the table covering `pc` and its size in bytes; nothing is written without one (run A49).
#[cfg(not(target_arch = "x86"))]
#[unsafe(no_mangle)]
pub extern "system" fn RtlLookupFunctionTable(
    pc: u64,
    image_base: GuestPtr<u64>,
    length: GuestPtr<u32>,
) -> GuestPtr<RuntimeFunction> {
    let Some(e) = image_entry(pc) else { return GuestPtr::null() };
    image_base.write(e.image_base);
    length.write(e.size_of_table);
    GuestPtr::new(e.function_table) // raw-address: the inverted table's.
}

/// `PVOID RtlPcToFileHeader(PVOID PcValue, PVOID *BaseOfImage)`: through
/// the inverted table, without the loader lock (D77), and while the process
/// starts an image view's own headers (D981).
#[cfg(not(target_arch = "x86"))]
#[unsafe(no_mangle)]
pub extern "system" fn RtlPcToFileHeader(pc: GuestPtr<Code>, base: GuestPtr<HModule>) -> HModule {
    // A number: the inverted table has numbers.
    let b = image_entry(pc.addr()).map_or(HModule::NULL, |e| HModule::from_wide(e.image_base)); // raw-address: `rtl` has numbers
    base.write(b);
    b
}

/// The common part of `RtlVirtualUnwind` and `RtlVirtualUnwind2`. What cannot be
/// read raises, as on Windows (run A48), and then `context` is as it was.
#[cfg(not(target_arch = "x86"))]
fn virtual_unwind(
    handler_type: u32,
    image_base: u64,
    pc: u64,
    entry: GuestPtr<RuntimeFunction>,
    context: GuestPtr<Context>,
    pointers: GuestPtr<KnonvolatileContextPointers>,
) -> Result<unwind::Unwound, Error> {
    let mut c = context.read();
    let mut p = unwind::Pointers::default();
    let u = unwind::virtual_unwind(&Raw, handler_type, image_base, pc, entry.read(), &mut c, Some(&mut p))?;
    context.write(c);
    if !pointers.is_null() {
        // Only the registers found are written, each in its slot.
        let floating = GuestSlice::from(field!(pointers, KnonvolatileContextPointers.floating_context));
        let integer = GuestSlice::from(field!(pointers, KnonvolatileContextPointers.integer_context));
        for n in 0..16 {
            if p.xmm[n] != 0 {
                floating.set(n, p.xmm[n]);
            }
            if p.int[n] != 0 {
                integer.set(n, p.int[n]);
            }
        }
    }
    Ok(u)
}

/// The handler of an unwound frame, whose data's address goes to `data`; without a
/// handler nothing does (run A49).
#[cfg(not(target_arch = "x86"))]
fn give_handler(u: &unwind::Unwound, data: GuestPtr<GuestPtr<c_void>>) -> FnPtr<FrameHandler> {
    let Some(handler) = u.handler else { return FnPtr::null() };
    data.write(GuestPtr::new(u.handler_data)); // raw-address: rtl's.
    FnPtr::new(handler) // raw-address: `rtl` has numbers
}

/// `PEXCEPTION_ROUTINE RtlVirtualUnwind(ULONG HandlerType, ULONG64 ImageBase, ULONG64 ControlPc,
/// PRUNTIME_FUNCTION FunctionEntry, PCONTEXT ContextRecord, PVOID *HandlerData,
/// PULONG64 EstablisherFrame, PKNONVOLATILE_CONTEXT_POINTERS ContextPointers)`:
/// a bad table returns NULL and leaves the context alone.
#[cfg(not(target_arch = "x86"))]
#[unsafe(no_mangle)]
pub extern "system" fn RtlVirtualUnwind(
    handler_type: u32,
    image_base: u64,
    pc: u64,
    entry: GuestPtr<RuntimeFunction>,
    context: GuestPtr<Context>,
    handler_data: GuestPtr<GuestPtr<c_void>>,
    establisher: GuestPtr<u64>,
    pointers: GuestPtr<KnonvolatileContextPointers>,
) -> FnPtr<FrameHandler> {
    let Ok(u) = virtual_unwind(handler_type, image_base, pc, entry, context, pointers) else { return FnPtr::null() };
    establisher.write(u.establisher);
    give_handler(&u, handler_data)
}

/// `NTSTATUS RtlVirtualUnwind2(ULONG HandlerType, ULONG_PTR ImageBase, ULONG_PTR ControlPc,
/// PRUNTIME_FUNCTION FunctionEntry, PCONTEXT ContextRecord, PBOOLEAN MachineFrameUnwound,
/// PVOID *HandlerData, PULONG_PTR EstablisherFrame, PKNONVOLATILE_CONTEXT_POINTERS ContextPointers,
/// PULONG_PTR LowLimit, PULONG_PTR HighLimit, PEXCEPTION_ROUTINE *HandlerRoutine, ULONG UnwindFlags)`:
/// the limits, when given, bound the establisher frame.
#[cfg(not(target_arch = "x86"))]
#[unsafe(no_mangle)]
pub extern "system" fn RtlVirtualUnwind2(
    handler_type: u32,
    image_base: u64,
    pc: u64,
    entry: GuestPtr<RuntimeFunction>,
    context: GuestPtr<Context>,
    machine_frame: GuestPtr<u8>,
    handler_data: GuestPtr<GuestPtr<c_void>>,
    establisher: GuestPtr<u64>,
    pointers: GuestPtr<KnonvolatileContextPointers>,
    low: GuestPtr<u64>,
    high: GuestPtr<u64>,
    handler: GuestPtr<FnPtr<FrameHandler>>,
    _flags: u32,
) -> NtStatus {
    let Ok(u) = virtual_unwind(handler_type, image_base, pc, entry, context, pointers) else {
        return NtStatus::BAD_FUNCTION_TABLE;
    };
    if !low.is_null()
        && !high.is_null()
        && !((low.read()..high.read()).contains(&u.establisher) && u.establisher.is_multiple_of(8))
    {
        return NtStatus::BAD_STACK;
    }
    if !machine_frame.is_null() {
        machine_frame.write(u.machine_frame.into());
    }
    establisher.write(u.establisher);
    handler.write(give_handler(&u, handler_data));
    NtStatus::SUCCESS
}

// ------------------------------------------------------------ __C_specific_handler

/// `PEXCEPTION_FILTER`, `PTERMINATION_HANDLER`: the filter of an `__except` and the
/// block of a `__finally`, with the frame of their function.
#[cfg(not(target_arch = "x86"))]
type ScopeFilter = extern "system" fn(GuestPtr<ExceptionPointers>, GuestPtr<StackFrame>) -> i32;
#[cfg(not(target_arch = "x86"))]
type TerminationHandler = extern "system" fn(abnormal: u8, GuestPtr<StackFrame>);

#[cfg(not(target_arch = "x86"))]
struct Scopes;

#[cfg(not(target_arch = "x86"))]
impl Memory for Scopes {
    fn read(&self, addr: u64, buf: &mut [u8]) -> bool {
        Tried.read(addr, buf)
    }

    fn write(&mut self, addr: u64, buf: &[u8]) -> bool {
        Tried.write(addr, buf)
    }
}

// A number: rtl's walks have numbers for addresses.
#[cfg(not(target_arch = "x86"))]
impl ScopeEnv for Scopes {
    fn call_filter(&mut self, filter: u64, record: u64, context: u64, frame: u64) -> i32 {
        let mut e = ExceptionPointers { record: GuestPtr::new(record), context: GuestPtr::new(context) }; // raw-address: `ScopeEnv` has numbers
        GuestFn::<ScopeFilter>::new(filter).call((GuestPtr::of(&mut e), GuestPtr::new(frame))) // raw-address: `ScopeEnv` has numbers
    }

    fn call_termination(&mut self, handler: u64, frame: u64) {
        GuestFn::<TerminationHandler>::new(handler).call((1, GuestPtr::new(frame))); // raw-address: `ScopeEnv` has numbers
    }

    fn unwind(&mut self, frame: u64, target: u64, record: u64, retval: u64, context: u64, history: u64) {
        let (frame, target) = (GuestPtr::new(frame), GuestPtr::new(target)); // raw-address: `ScopeEnv` has numbers
        RtlUnwindEx(frame, target, GuestPtr::new(record), retval, GuestPtr::new(context), GuestPtr::new(history)) // raw-address: `ScopeEnv` has numbers
    }
}

/// `EXCEPTION_DISPOSITION __C_specific_handler(PEXCEPTION_RECORD ExceptionRecord,
/// PVOID EstablisherFrame, PCONTEXT ContextRecord, PDISPATCHER_CONTEXT DispatcherContext)`:
/// the scope tables of `__try`, `__except` and `__finally`.
#[cfg(not(target_arch = "x86"))]
#[unsafe(no_mangle)]
pub extern "system" fn __C_specific_handler(
    record: GuestPtr<ExceptionRecord>,
    frame: GuestPtr<StackFrame>,
    context: GuestPtr<Context>,
    dc: GuestPtr<DispatcherContext>,
) -> u32 {
    let (record, frame, context, dc) = (record.addr(), frame.addr(), context.addr(), dc.addr()); // raw-address: rtl's.
    rtl::except::c_specific_handler(&mut Scopes, record, frame, context, dc)
}

/// The handler of `RtlCopyMappedMemory`'s frame: an access violation in
/// the copy returns its code.
#[cfg(not(target_arch = "x86"))]
#[cfg_attr(not(windows), allow(dead_code))] // called from the assembly, which is Windows-only
extern "system" fn copy_mapped_handler(
    record: GuestPtr<ExceptionRecord>,
    frame: GuestPtr<StackFrame>,
    context: GuestPtr<Context>,
    _dc: GuestPtr<DispatcherContext>,
) -> u32 {
    let code = NtStatus(field!(record, ExceptionRecord.exception_code).read());
    if unwinding(record) || (code != NtStatus::ACCESS_VIOLATION && code != NtStatus::IN_PAGE_ERROR) {
        return disp::CONTINUE_SEARCH;
    }
    RtlUnwindEx(frame, ptr::copy_mapped_done(), record, code.to_raw().into(), context, GuestPtr::null());
    disp::CONTINUE_SEARCH
}

/// The handler of `minwine_call_tls_callback`'s frame (D981): an exception
/// a `DLL_THREAD_ATTACH` TLS callback does not handle ends the callback.
/// Native runs 50464881772 and 50465955894 (`main.map.threadattach.call`):
/// an access violation in such a callback that nothing handles reaches
/// neither the vectored nor the unhandled-exception filter, the callback
/// never returns, and the thread and the process go on (exit 0). That the
/// loader then calls the next module's callbacks is inferred. One
/// `MinwineLog` line says what was taken.
#[cfg(not(target_arch = "x86"))]
#[cfg_attr(not(windows), allow(dead_code))] // called from the assembly, which is Windows-only
extern "system" fn tls_callback_handler(
    record: GuestPtr<ExceptionRecord>,
    frame: GuestPtr<StackFrame>,
    context: GuestPtr<Context>,
    _dc: GuestPtr<DispatcherContext>,
) -> u32 {
    if unwinding(record) {
        return disp::CONTINUE_SEARCH;
    }
    let mut line = [0u8; 96];
    let mut n = 0;
    let mut hex = [0u8; 18];
    let code = field!(record, ExceptionRecord.exception_code).read();
    for part in [
        &b"exception "[..],
        format_hex(&mut hex, u64::from(code), 8),
        &b" in a DLL_THREAD_ATTACH TLS callback: the callback ends there (D981)"[..],
    ] {
        line[n..n + part.len()].copy_from_slice(part);
        n += part.len();
    }
    // A debugger's own breakpoint is no callback's (D1326).
    if !ptr::is_guarded_break(field!(record, ExceptionRecord.exception_address).read()) {
        stubs::minwine_log(&line[..n]);
    }
    RtlUnwindEx(frame, ptr::tls_callback_done(), record, 0, context, GuestPtr::null());
    disp::CONTINUE_SEARCH
}

// ------------------------------------------------------------ unhandled exceptions

static UNHANDLED_FILTER: Atomic<FnPtr<ExceptionFilter>> = Atomic::zero();

/// `VOID RtlSetUnhandledExceptionFilter(PRTL_UNHANDLED_EXCEPTION_FILTER UnhandledExceptionFilter)`:
/// the filter of every thread's outermost `__except` (D79); kernelbase
/// sets `UnhandledExceptionFilter`.
#[unsafe(no_mangle)]
pub extern "system" fn RtlSetUnhandledExceptionFilter(filter: FnPtr<ExceptionFilter>) {
    UNHANDLED_FILTER.store(filter);
}

/// The unhandled-exception filter's verdict on an exception
/// (kernelbase's `UnhandledExceptionFilter`, D79), or
/// `EXCEPTION_CONTINUE_SEARCH` when none is set or a stack report (D843)
/// has started, whose own exceptions end the process unfiltered.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn unhandled_filter(mut e: ExceptionPointers) -> i32 {
    match UNHANDLED_FILTER.load().get() {
        Some(filter) if !REPORTING.load(Ordering::Acquire) => filter.call((GuestPtr::of(&mut e),)),
        _ => disp::FILTER_CONTINUE_SEARCH,
    }
}

/// `LONG RtlUnhandledExceptionFilter(PEXCEPTION_POINTERS ExceptionPointers)`:
/// with no debugger, `EXCEPTION_CONTINUE_SEARCH`.
#[unsafe(no_mangle)]
pub extern "system" fn RtlUnhandledExceptionFilter(_pointers: GuestPtr<ExceptionPointers>) -> i32 {
    disp::FILTER_CONTINUE_SEARCH
}

/// `LONG RtlUnhandledExceptionFilter2(PEXCEPTION_POINTERS ExceptionPointers, ULONG Flags)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlUnhandledExceptionFilter2(_pointers: GuestPtr<ExceptionPointers>, _flags: u32) -> i32 {
    disp::FILTER_CONTINUE_SEARCH
}

/// What the frame of a thread's start (`RtlUserThreadStart`, D79) does with an
/// exception: the registered filter may continue execution; otherwise the
/// exception is logged and the process ends with its code, from the search phase:
/// nothing is unwound, so no `__finally` block runs, and there is no
/// `DLL_PROCESS_DETACH` (D84).
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn outermost(record: GuestPtr<ExceptionRecord>, context: GuestPtr<ThreadContext>) -> u32 {
    if unwinding(record) {
        return disp::CONTINUE_SEARCH;
    }
    if unhandled_filter(ExceptionPointers { record, context }) == disp::FILTER_CONTINUE_EXECUTION {
        return disp::CONTINUE_EXECUTION;
    }
    // D252: an APC dispatch frame is still on the stack (nothing unwinds it,
    // D84), so the APCs queued for it run before the process ends, as the
    // native run r6 showed. Nothing else runs: a plain thread's queue waits.
    if stubs::user_apc_frame_active() {
        stubs::run_user_apcs();
    }
    second_chance(record, context)
}

/// The handler of `RtlUserThreadStart`'s frame.
#[cfg(not(target_arch = "x86"))]
#[cfg_attr(not(windows), allow(dead_code))] // called from the assembly, which is Windows-only
pub(crate) extern "system" fn thread_start_handler(
    record: GuestPtr<ExceptionRecord>,
    _frame: GuestPtr<StackFrame>,
    context: GuestPtr<Context>,
    _dc: GuestPtr<DispatcherContext>,
) -> u32 {
    outermost(record, context)
}

// ------------------------------------------------------------ thread contexts

/// Does the calling thread have a debug register that is not 0? The host says
/// so in the TEB block (D1656), so that a thread without any asks for nothing.
fn has_debug_registers() -> bool {
    field!(ptr::this_teb().cast::<TebBlock>(), TebBlock.debug_registers).read() != 0
}

/// Ask the host for the calling thread's debug registers, or give it new ones:
/// a call with that part alone.
#[cold]
#[inline(never)]
fn own_debug_registers(nr: Sysno, dr: [u64; 6]) -> Result<[u64; 6], NtStatus> {
    let mut c = ThreadContext { context_flags: ThreadContext::DEBUG_REGISTERS, ..ThreadContext::default() };
    let [dr0, dr1, dr2, dr3, dr6, dr7] = dr.map(nt_types::narrow);
    (c.dr0, c.dr1, c.dr2, c.dr3, c.dr6, c.dr7) = (dr0, dr1, dr2, dr3, dr6, dr7);
    match stubs::own_context(nr, GuestPtr::of(&mut c)) {
        NtStatus::SUCCESS => Ok([c.dr0, c.dr1, c.dr2, c.dr3, c.dr6, c.dr7].map(nt_types::wide)),
        refused => Err(refused),
    }
}

/// Set them to `dr`, if that can change anything: `Dr6` alone does nothing for a
/// thread without breakpoints.
fn set_own_debug_registers(dr: [u64; 6]) -> Result<(), NtStatus> {
    let [dr0, dr1, dr2, dr3, _, dr7] = dr;
    if dr0 | dr1 | dr2 | dr3 | dr7 == 0 && !has_debug_registers() {
        return Ok(());
    }
    own_debug_registers(Sysno::NtSetContextThread, dr).map(|_| ())
}

/// The thread is about to go on with `context`: first with its debug registers,
/// if its flags name them. A program changes them so in a handler (D1656). If the
/// host refuses one the thread goes on without, and the log says so.
pub(crate) fn take_debug_registers(context: GuestPtr<ThreadContext>) {
    let flags = field!(context, ThreadContext.context_flags).read();
    if flags & ThreadContext::DEBUG_REGISTERS != ThreadContext::DEBUG_REGISTERS {
        return;
    }
    let dr = [
        field!(context, ThreadContext.dr0).read(),
        field!(context, ThreadContext.dr1).read(),
        field!(context, ThreadContext.dr2).read(),
        field!(context, ThreadContext.dr3).read(),
        field!(context, ThreadContext.dr6).read(),
        field!(context, ThreadContext.dr7).read(),
    ];
    let _ = set_own_debug_registers(dr.map(nt_types::wide));
}

/// Is `thread` the calling thread (D78)? `Err` is the status of a bad
/// handle.
#[cfg(not(target_arch = "x86"))]
fn is_current_thread(thread: Handle) -> Result<bool, NtStatus> {
    if thread == Handle::CURRENT_THREAD {
        return Ok(true);
    }
    let mut info = ThreadBasicInformation::default();
    let size = size_of::<ThreadBasicInformation>() as u32;
    let s = stubs::NtQueryInformationThread(
        thread,
        th::BASIC_INFORMATION,
        GuestPtr::of(&mut info).cast(),
        size,
        GuestPtr::null(),
    );
    if s != NtStatus::SUCCESS {
        return Err(s);
    }
    let me = field!(field!(ptr::this_teb(), Teb.client_id), ClientId.unique_thread).read();
    Ok(info.client_id.unique_thread == me)
}

/// `NTSTATUS NtGetContextThread(HANDLE ThreadHandle, PCONTEXT ThreadContext)`:
/// the calling thread's registers as of the return, the parts
/// `ContextFlags` asks for; its debug registers as the host has them (D1656).
/// Another thread's come from the broker (D792, D1106).
#[cfg(not(target_arch = "x86"))]
#[unsafe(no_mangle)]
#[inline(never)]
pub extern "system" fn NtGetContextThread(thread: Handle, context: GuestPtr<Context>) -> NtStatus {
    body_NtGetContextThread(thread, context)
}

/// `NtGetContextThread` itself, which a raw `syscall` reaches whatever the export's
/// bytes hold (D1011).
#[cfg(not(target_arch = "x86"))]
#[allow(non_snake_case)]
#[inline(never)]
pub(crate) extern "system" fn raw_NtGetContextThread(thread: Handle, context: GuestPtr<Context>) -> NtStatus {
    // A barrier, so this copy is not merged with the export (D1011).
    core::hint::black_box(());
    body_NtGetContextThread(thread, context)
}

/// The body `NtGetContextThread` and its raw entry share. Always inlined: the
/// registers are its caller's.
#[cfg(not(target_arch = "x86"))]
#[allow(non_snake_case)]
#[inline(always)]
fn body_NtGetContextThread(thread: Handle, context: GuestPtr<Context>) -> NtStatus {
    match is_current_thread(thread) {
        Ok(true) => {}
        Ok(false) => return stubs::context_thread(Sysno::NtGetContextThread, thread, context),
        Err(s) => return s,
    }
    let mut now = ptr::here();
    if !unwind_to_caller(&mut now) {
        return NtStatus::INTERNAL_ERROR;
    }
    now.set_reg(unwind::RAX, 0);
    let Some(mut out) = ptr::try_read(context) else { return NtStatus::ACCESS_VIOLATION };
    if Context::selects_debug_registers(out.context_flags) && has_debug_registers() {
        match own_debug_registers(Sysno::NtGetContextThread, [0; 6]) {
            Ok(dr) => now.set_debug_registers(dr),
            Err(s) => return s,
        }
    }
    out.copy_parts(&now, out.context_flags);
    if ptr::try_write(context, &mut out) { NtStatus::SUCCESS } else { NtStatus::ACCESS_VIOLATION }
}

/// `NTSTATUS NtSetContextThread(HANDLE ThreadHandle, PCONTEXT ThreadContext)`:
/// for the calling thread, continue with the parts `ContextFlags` gives
/// and the rest as of the return. Its debug registers go to the host first: if
/// that refuses a breakpoint, nothing changes, and the call is
/// `STATUS_NOT_SUPPORTED` (D1656). Another thread's go to the broker (D792,
/// D1106).
#[cfg(not(target_arch = "x86"))]
#[unsafe(no_mangle)]
#[inline(never)]
pub extern "system" fn NtSetContextThread(thread: Handle, context: GuestPtr<Context>) -> NtStatus {
    body_NtSetContextThread(thread, context)
}

/// `NtSetContextThread` itself, which a raw `syscall` reaches whatever the export's
/// bytes hold (D1011).
#[cfg(not(target_arch = "x86"))]
#[allow(non_snake_case)]
#[inline(never)]
pub(crate) extern "system" fn raw_NtSetContextThread(thread: Handle, context: GuestPtr<Context>) -> NtStatus {
    // A barrier, so this copy is not merged with the export (D1011).
    core::hint::black_box(());
    body_NtSetContextThread(thread, context)
}

/// The body `NtSetContextThread` and its raw entry share. Always inlined, as the
/// other one.
#[cfg(not(target_arch = "x86"))]
#[allow(non_snake_case)]
#[inline(always)]
fn body_NtSetContextThread(thread: Handle, context: GuestPtr<Context>) -> NtStatus {
    match is_current_thread(thread) {
        Ok(true) => {}
        Ok(false) => return stubs::context_thread(Sysno::NtSetContextThread, thread, context),
        Err(s) => return s,
    }
    let Some(given) = ptr::try_read(context) else { return NtStatus::ACCESS_VIOLATION };
    let flags = given.context_flags;
    let mut now = ptr::here();
    if !unwind_to_caller(&mut now) {
        return NtStatus::INTERNAL_ERROR;
    }
    if Context::selects_debug_registers(flags)
        && let Err(s) = set_own_debug_registers(given.debug_registers())
    {
        return s;
    }
    now.set_reg(unwind::RAX, 0);
    now.copy_parts(&given, Context::without_debug_registers(flags));
    now.context_flags = Context::FULL | Context::SEGMENTS;
    restore(GuestPtr::of(&mut now))
}

/// `VOID RtlInitializeContext(HANDLE Process, PCONTEXT Context, PVOID Parameter,
/// PVOID InitialPc, PVOID InitialSp)`: a fresh user-mode context.
#[cfg(not(target_arch = "x86"))]
#[unsafe(no_mangle)]
pub extern "system" fn RtlInitializeContext(
    _process: Handle,
    context: GuestPtr<Context>,
    parameter: GuestPtr<c_void>,
    pc: GuestPtr<Code>,
    sp: GuestPtr<StackFrame>,
) {
    let mut c = Context {
        context_flags: Context::FULL | Context::SEGMENTS,
        rcx: parameter.addr(), // raw-address: registers.
        rip: pc.addr(),        // raw-address: a register
        rsp: sp.addr(),        // raw-address: a register
        eflags: EFLAGS_FIXED,
        seg_cs: Context::USER_CS,
        seg_ss: Context::USER_SS,
        seg_ds: Context::USER_SS,
        seg_es: Context::USER_SS,
        seg_gs: Context::USER_SS,
        seg_fs: 0x53,
        mx_csr: Context::DEFAULT_MXCSR,
        ..Context::default()
    };
    c.flt_save.mx_csr = Context::DEFAULT_MXCSR;
    c.flt_save.control_word = Context::DEFAULT_FPU_CW;
    context.write(c);
}

// ------------------------------------------------------------ stack walks

/// The return addresses above the caller of a walk function, skipping
/// `skip`, into `out`; stops at host code, a bad frame or the stack's top.
#[cfg(not(target_arch = "x86"))]
fn walk_frames(c: &mut Context, mut skip: u32, out: &mut dyn FnMut(GuestPtr<Code>) -> bool) {
    let stack_base = field!(ptr::this_teb(), Teb.stack_base).read();
    for _ in 0..unwind::MAX_FRAMES {
        let rsp = c.rsp;
        let up = unwind_to_caller(c);
        if !up || c.rsp <= rsp || c.rsp > stack_base || !(GUEST_START..GUEST_END).contains(&c.rip) {
            return;
        }
        let pc = GuestPtr::new(c.rip); // raw-address: a register
        if skip > 0 {
            skip -= 1;
        } else if !out(pc) {
            return;
        }
    }
}

/// Up to `count` return addresses at `to`: how many, or 0 if one cannot be written
/// there (run A48), and their sum.
#[cfg(not(target_arch = "x86"))]
fn give_frames(c: &mut Context, skip: u32, count: u32, to: GuestPtr<GuestPtr<Code>>) -> (u32, u32) {
    let (mut n, mut sum, mut written) = (0, 0u32, true);
    if count != 0 {
        walk_frames(c, skip, &mut |mut pc| {
            written = ptr::try_give(to, n as usize, &mut pc);
            n += 1;
            sum = sum.wrapping_add(pc.addr() as u32); // raw-address: its low half.
            written && n < count
        });
    }
    if written { (n, sum) } else { (0, 0) }
}

/// `USHORT RtlCaptureStackBackTrace(ULONG FramesToSkip, ULONG FramesToCapture, PVOID *BackTrace,
/// PULONG BackTraceHash)`: the first entry is where the caller returns to;
/// the hash is the sum of the entries, and is not written without one (run A48).
#[cfg(not(target_arch = "x86"))]
#[unsafe(no_mangle)]
#[inline(never)]
pub extern "system" fn RtlCaptureStackBackTrace(
    skip: u32,
    count: u32,
    trace: GuestPtr<GuestPtr<Code>>,
    hash: GuestPtr<u32>,
) -> u16 {
    let (n, sum) = give_frames(&mut ptr::here(), skip, count.min(u16::MAX.into()), trace);
    if n != 0 && !hash.is_null() {
        hash.write(sum);
    }
    n as u16
}

/// `ULONG RtlWalkFrameChain(PVOID *Callers, ULONG Count, ULONG Flags)`:
/// user-mode frames only (`Flags` 0); anything else captures nothing.
#[cfg(not(target_arch = "x86"))]
#[unsafe(no_mangle)]
#[inline(never)]
pub extern "system" fn RtlWalkFrameChain(callers: GuestPtr<GuestPtr<Code>>, count: u32, flags: u32) -> u32 {
    if flags != 0 {
        return 0;
    }
    give_frames(&mut ptr::here(), 0, count, callers).0
}

/// `VOID RtlGetCallersAddress(PVOID *CallersAddress, PVOID *CallersCaller)`:
/// where the caller returns to, and where that function returns to.
#[cfg(not(target_arch = "x86"))]
#[unsafe(no_mangle)]
#[inline(never)]
pub extern "system" fn RtlGetCallersAddress(
    callers_address: GuestPtr<GuestPtr<Code>>,
    callers_caller: GuestPtr<GuestPtr<Code>>,
) {
    let mut found = [GuestPtr::null(); 2];
    let mut n = 0;
    walk_frames(&mut ptr::here(), 1, &mut |pc| {
        found[n] = pc;
        n += 1;
        n < 2
    });
    callers_address.write(found[0]);
    callers_caller.write(found[1]);
}

/// `TEB.ActiveFrame`, the head of the thread's `TEB_ACTIVE_FRAME` list.
fn active_frame() -> GuestPtr<GuestPtr<TebActiveFrame>> {
    field!(ptr::this_teb(), Teb.active_frame).cast()
}

/// `PTEB_ACTIVE_FRAME RtlGetFrame(VOID)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlGetFrame() -> GuestPtr<TebActiveFrame> {
    active_frame().read()
}

/// `VOID RtlPushFrame(PTEB_ACTIVE_FRAME Frame)`: the frame's `Previous`
/// takes the head, then the head the frame; nothing else in it is written.
#[unsafe(no_mangle)]
pub extern "system" fn RtlPushFrame(frame: GuestPtr<TebActiveFrame>) {
    field!(frame, TebActiveFrame.previous).cast().write(active_frame().read());
    active_frame().write(frame);
}

/// `VOID RtlPopFrame(PTEB_ACTIVE_FRAME Frame)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlPopFrame(frame: GuestPtr<TebActiveFrame>) {
    active_frame().write(field!(frame, TebActiveFrame.previous).cast().read());
}
