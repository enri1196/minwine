//! Structured exception handling in ntdll (M7, D76 to D81).
//!
//! - [`KiUserExceptionDispatcher`] (assembly): where the runtime resumes a
//!   thread whose guest code faulted, with the `CONTEXT` and
//!   `EXCEPTION_RECORD` on the stack (`docs/abi.md`). Its unwind
//!   information pushes the machine frame, so every unwinder walks from it
//!   to the faulting frame.
//! - Dispatch: the vectored handlers, then the frame-based handlers
//!   (`rtl::except::dispatch`), then the vectored continue handlers. What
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
//!   `NtSetContextThread`); any other thread's is `STATUS_NOT_IMPLEMENTED`.
//!
//! Memory the dispatcher reads is checked first ([`Walk`]): the thread's
//! stack, the images in the inverted table, the dynamic tables, and the
//! record and context it was given. Anything else reads as a fault, so a
//! hostile table or stack ends the walk instead of faulting again.
//!
//! Calls into user code (D81): the handlers, filters, `__finally` blocks,
//! vectored handlers and function table callbacks. None is made while this
//! module holds a lock or anything else that must be released.

#[cfg(not(target_arch = "x86"))]
use core::cell::Cell;
#[cfg(not(target_arch = "x86"))]
use core::mem::offset_of;
use core::mem::size_of;
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

use guest_common::field;
#[cfg(not(target_arch = "x86"))]
use nt_types::Sysno;
#[cfg(not(target_arch = "x86"))]
use nt_types::abi::{
    ClientId, ExceptionFrame, InvertedFunctionTableEntry, JumpBuffer, KnonvolatileContextPointers, KuserSharedDataPage,
    MachineFrame, MemoryBasicInformation, Peb, ThreadBasicInformation, XmmSaveArea32,
};
use nt_types::abi::{ExceptionRecord, ProcessBasicInformation, Teb, TebActiveFrame, disposition as disp};
#[cfg(not(target_arch = "x86"))]
use nt_types::layout::{GUEST_END, GUEST_START, KUSER_SHARED_DATA};
#[cfg(not(target_arch = "x86"))]
use nt_types::sync::thread as th;
use nt_types::{Handle, NtStatus};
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
use crate::debug;
#[cfg(not(target_arch = "x86"))]
use crate::functable;
use crate::heap::HeapBlock;
use crate::ptr::{self, GuestPtr, addr_of};
#[cfg(not(target_arch = "x86"))]
use crate::ptr::{GuestSlice, read_u64, write_u32, write_u64};
use crate::{stubs, sync};
use nt_types::Ptr;
#[cfg(not(target_arch = "x86"))]
use nt_types::SPtr;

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
    dispatcher_context: u64,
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

/// The `EXCEPTION_RECORD` at `record`.
fn record_at(record: u64) -> GuestPtr<ExceptionRecord> {
    GuestPtr::new(record)
}

/// The `DISPATCHER_CONTEXT` at `dc`.
#[cfg(not(target_arch = "x86"))]
fn dispatcher_at(dc: u64) -> GuestPtr<DispatcherContext> {
    GuestPtr::new(dc)
}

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
fn inverted_table() -> u64 {
    &KiUserInvertedFunctionTable as *const InvertedFunctionTable as u64
}

/// Our own memory (the inverted table, structures ntdll built): read
/// without checks.
#[cfg(not(target_arch = "x86"))]
pub(crate) struct Raw;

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

/// An image's memory: reads inside `[base, base + size)` only.
#[cfg(not(target_arch = "x86"))]
struct ImageMem(u64, u64);

#[cfg(not(target_arch = "x86"))]
impl Memory for ImageMem {
    fn read(&self, addr: u64, buf: &mut [u8]) -> bool {
        let ok = addr >= self.0 && addr.checked_add(buf.len() as u64).is_some_and(|e| e <= self.0 + self.1);
        ok && Raw.read(addr, buf)
    }

    fn write(&mut self, _addr: u64, _buf: &[u8]) -> bool {
        false
    }
}

/// The image covering `pc`: base and size.
#[cfg(not(target_arch = "x86"))]
pub(crate) fn image_of(pc: u64) -> Option<(u64, u64)> {
    let e = image_entry(pc)?;
    Some((e.image_base, e.size_of_image as u64))
}

/// The image covering `pc`: its entry in the inverted function table, or,
/// while the process starts, an image view's (D981).
#[cfg(not(target_arch = "x86"))]
fn image_entry(pc: u64) -> Option<InvertedFunctionTableEntry> {
    if let Ok(Some(e)) = unwind::lookup_image(&Raw, inverted_table(), pc) {
        return Some(e);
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
    let mut mbi = MemoryBasicInformation::default();
    let len = size_of::<MemoryBasicInformation>() as u64;
    let s = stubs::NtQueryVirtualMemory(Handle::CURRENT_PROCESS.0, addr, 0, addr_of(&mut mbi), len, 0);
    (s == 0).then_some(mbi)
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
    let head_end = head.base_address.saturating_add(head.region_size);
    let mut e = stackwalk::image_entry(&ImageMem(base, head_end - base), base)?;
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
    if let Some(img) = image_entry(pc) {
        let mem = ImageMem(img.image_base, img.size_of_image as u64);
        let count = img.size_of_table / size_of::<RuntimeFunction>() as u32;
        if img.size_of_table != 0
            && let Ok(Some((entry_addr, entry))) =
                unwind::search_table(&mem, img.function_table, count, img.image_base, pc)
        {
            return Lookup::Function { image_base: img.image_base, entry_addr, entry };
        }
        return Lookup::Leaf;
    }
    functable::lookup(pc).unwrap_or(Lookup::Leaf)
}

// ------------------------------------------------------------ the walk

/// The dispatcher's view of memory and its calls into handlers.
#[cfg(not(target_arch = "x86"))]
pub(crate) struct Walk {
    stack: (u64, u64),
    /// The record, context and dispatcher context the walk was given:
    /// (address, size).
    trusted: [(u64, u64); 3],
    /// The last image a read hit.
    image: Cell<(u64, u64)>,
}

#[cfg(not(target_arch = "x86"))]
impl Walk {
    pub(crate) fn new(record: u64, context: u64) -> Walk {
        let t = ptr::this_teb();
        let stack = (field!(t, Teb.stack_limit).read(), field!(t, Teb.stack_base).read());
        let sized = |a: u64, n: usize| if a == 0 { (0, 0) } else { (a, n as u64) };
        let trusted = [sized(record, size_of::<ExceptionRecord>()), sized(context, size_of::<Context>()), (0, 0)];
        Walk { stack, trusted, image: Cell::new((0, 0)) }
    }

    fn writable(&self, addr: u64, end: u64) -> bool {
        let inside = |(b, e): (u64, u64)| addr >= b && end <= e;
        inside(self.stack) || self.trusted.iter().any(|&(a, n)| n != 0 && inside((a, a + n)))
    }

    fn readable(&self, addr: u64, end: u64) -> bool {
        let inside = |(b, e): (u64, u64)| addr >= b && end <= e;
        if self.writable(addr, end) || inside(self.image.get()) {
            return true;
        }
        if let Some((b, n)) = image_of(addr) {
            self.image.set((b, b + n));
            return inside((b, b + n));
        }
        functable::covers(addr, end)
    }
}

#[cfg(not(target_arch = "x86"))]
impl Memory for Walk {
    fn read(&self, addr: u64, buf: &mut [u8]) -> bool {
        let Some(end) = addr.checked_add(buf.len() as u64) else { return false };
        self.readable(addr, end) && Raw.read(addr, buf)
    }

    fn write(&mut self, addr: u64, buf: &[u8]) -> bool {
        let Some(end) = addr.checked_add(buf.len() as u64) else { return false };
        self.writable(addr, end) && Raw.write(addr, buf)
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

    fn call_handler(&mut self, call: HandlerCall<'_>) -> u32 {
        call.dc.context_record = addr_of(call.walk);
        let context = call.context.unwrap_or(call.dc.context_record);
        ptr::execute_handler(call.unwinding, call.record, call.frame, context, addr_of(call.dc), call.handler)
    }
}

/// The handler of `RtlpExecuteHandlerForException`'s frame: an exception
/// raised inside a handler is nested. The new dispatch learns the frame of
/// the handler that raised it.
#[cfg(not(target_arch = "x86"))]
#[cfg_attr(not(windows), allow(dead_code))] // called from the assembly, which is Windows-only
extern "system" fn nested_exception_handler(record: u64, frame: u64, _context: u64, dc: u64) -> u32 {
    if field!(record_at(record), ExceptionRecord.exception_flags).read() & ExceptionRecord::UNWIND != 0 {
        return disp::CONTINUE_SEARCH;
    }
    let original = field!(GuestPtr::<HandlerFrame>::new(frame), HandlerFrame.dispatcher_context).read();
    let establisher = field!(dispatcher_at(original), DispatcherContext.establisher_frame).read();
    field!(dispatcher_at(dc), DispatcherContext.establisher_frame).write(establisher);
    disp::NESTED_EXCEPTION
}

/// The handler of `RtlpExecuteHandlerForUnwind`'s frame: an unwind that
/// passes it collided with the unwind that called the handler. The new
/// unwind takes over the old one's dispatcher context, all but `TargetIp`.
#[cfg(not(target_arch = "x86"))]
#[cfg_attr(not(windows), allow(dead_code))] // called from the assembly, which is Windows-only
extern "system" fn collided_unwind_handler(record: u64, frame: u64, _context: u64, dc: u64) -> u32 {
    if field!(record_at(record), ExceptionRecord.exception_flags).read() & ExceptionRecord::UNWIND == 0 {
        return disp::CONTINUE_SEARCH;
    }
    let original = field!(GuestPtr::<HandlerFrame>::new(frame), HandlerFrame.dispatcher_context).read();
    // The bytes before `TargetIp`, then those after it, as two copies.
    let target_ip = offset_of!(DispatcherContext, target_ip);
    let rest = target_ip + size_of::<u64>();
    ptr::copy(dc, original, target_ip as u64);
    ptr::copy(dc + rest as u64, original + rest as u64, (size_of::<DispatcherContext>() - rest) as u64);
    disp::COLLIDED_UNWIND
}

// ------------------------------------------------------------ dispatch

/// `RtlDispatchException`: the vectored handlers, then the frames, then
/// the vectored continue handlers. True if the exception's context is to
/// be resumed.
#[cfg(not(target_arch = "x86"))]
pub(crate) fn dispatch_exception(record: u64, context: u64) -> bool {
    if call_vectored_lists(record, context) {
        return true;
    }
    let mut walk = Walk::new(record, context);
    match rtl::except::dispatch(&mut walk, record, context) {
        Ok(Dispatched::Continue) => {
            call_vectored(&VECTORED[1], record, context);
            true
        }
        Ok(Dispatched::Unhandled) => false,
        Err(status) => raise_nested(status, record),
    }
}

/// Raise `status` as a noncontinuable exception whose record chains to
/// `record` (a bad disposition, continuing a noncontinuable exception, a
/// bad stack while unwinding).
#[cfg(not(target_arch = "x86"))]
fn raise_nested(status: NtStatus, record: u64) -> ! {
    let mut r = ExceptionRecord {
        exception_code: status.to_raw(),
        exception_flags: ExceptionRecord::NONCONTINUABLE,
        exception_record: record,
        ..ExceptionRecord::default()
    };
    RtlRaiseException(addr_of(&mut r));
    second_chance(addr_of(&mut r), 0)
}

#[cfg(not(target_arch = "x86"))]
#[cfg_attr(not(windows), allow(dead_code))] // called from the assembly, which is Windows-only
extern "system" fn ki_user_exception_dispatcher(record: u64, context: u64) -> ! {
    if load_failed(record, context) || debug::fault(record, context) || dispatch_exception(record, context) {
        RtlRestoreContext(context, 0)
    }
    second_chance(record, context)
}

/// An access violation in one of [`ptr::try_load`]'s loads is its answer, not
/// an exception: the thread goes on with `context` as it is now.
#[cfg(not(target_arch = "x86"))]
#[cfg_attr(not(windows), allow(dead_code))] // called from the assembly, which is Windows-only
fn load_failed(record: u64, context: u64) -> bool {
    let rip = field!(GuestPtr::<Context>::new(context), Context.rip);
    let Some(failed) = ptr::failed_load(rip.read()) else { return false };
    let code = field!(record_at(record), ExceptionRecord.exception_code).read();
    let unreadable = [NtStatus::ACCESS_VIOLATION, NtStatus::IN_PAGE_ERROR].contains(&NtStatus(code));
    if unreadable {
        rip.write(failed);
    }
    unreadable
}

/// Nothing handled the exception: log it (and its stack, when `context`
/// is not 0) and end the process with its code (D78, D79, D843).
#[cfg(not(target_arch = "x86"))]
fn second_chance(record: u64, context: u64) -> ! {
    if debug::unhandled(record, context) {
        RtlRestoreContext(context, 0)
    }
    log_unhandled(record, context);
    stubs::NtTerminateProcess(nt_types::narrow(Handle::CURRENT_PROCESS.0), exit_code(record));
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
pub(crate) fn exit_code(record: u64) -> u32 {
    if REPORTING.load(Ordering::Acquire) {
        return REPORTED_CODE.load(Ordering::Acquire);
    }
    field!(record_at(record), ExceptionRecord.exception_code).read()
}

/// `unhandled exception 0x<code> at 0x<address>`, for an access violation
/// with what it did and where (D1227), through `MinwineLog`, then the stack of
/// `context` when it is not 0 (D843).
pub(crate) fn log_unhandled(record: u64, context: u64) {
    let mut line = [0u8; 96];
    let mut n = 0;
    let mut text = |line: &mut [u8; 96], t: &[u8]| {
        line[n..n + t.len()].copy_from_slice(t);
        n += t.len();
    };
    text(&mut line, b"unhandled exception ");
    let mut hex = [0u8; 18];
    let r = record_at(record);
    text(&mut line, format_hex(&mut hex, field!(r, ExceptionRecord.exception_code).read() as u64, 8));
    text(&mut line, b" at ");
    text(&mut line, format_hex(&mut hex, nt_types::wide(field!(r, ExceptionRecord.exception_address).read()), 1));
    if field!(r, ExceptionRecord.exception_code).read() == NtStatus::ACCESS_VIOLATION.to_raw()
        && field!(r, ExceptionRecord.number_parameters).read() >= 2
    {
        let info = ptr::GuestSlice::from(field!(r, ExceptionRecord.exception_information));
        text(
            &mut line,
            match nt_types::wide(info.get(0)) {
                0 => b" reading ",
                1 => b" writing ",
                _ => b" executing ",
            },
        );
        text(&mut line, format_hex(&mut hex, nt_types::wide(info.get(1)), 1));
    }
    stubs::minwine_log(&line[..n]);
    if context != 0 {
        log_stack(field!(r, ExceptionRecord.exception_code).read(), context);
    }
}

/// The registers and call stack of the unhandled exception's `context`,
/// through `MinwineLog` (D843). The stack is read through [`Walk`] (the
/// thread's stack and the images only); the module list and its names
/// through [`Raw`], which is ntdll's own list. Only the first report of the
/// process runs: an exception it raises ends the process with the reported
/// code ([`exit_code`]).
#[cfg(not(target_arch = "x86"))]
fn log_stack(code: u32, context: u64) {
    if REPORTING.load(Ordering::Acquire) {
        stubs::minwine_log(b"call stack not shown: another report (D843) has started");
        return;
    }
    REPORTED_CODE.store(code, Ordering::Release);
    if REPORTING.swap(true, Ordering::AcqRel) {
        return;
    }
    let c = ptr::read_context(context);
    let walk = Walk::new(0, context);
    let ldr = field!(ptr::peb(), Peb.ldr).read();
    let find = |pc: u64| Ok(lookup(pc));
    let module = |addr: u64| stackwalk::module_at(&Raw, ldr, addr);
    let p = stackwalk::Process { mem: &walk, lookup: &find, module: &module, stack_base: walk.stack.1 };
    stackwalk::report(&p, &c, &mut |line| stubs::minwine_log(line));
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
    let page = GuestPtr::<KuserSharedDataPage>::new(KUSER_SHARED_DATA);
    stackwalk::exit_report_wanted(field!(page, KuserSharedDataPage.minwine_flags).read(), status)
        && !EXIT_REPORTED.load(Ordering::Acquire)
        && !REPORTING.load(Ordering::Acquire)
}

/// The exiting thread's call stack, through `MinwineLog` (D853), read as
/// [`log_stack`] reads it. The caller is the exiting export
/// (`RtlExitUserProcess`, `NtTerminateProcess`), checked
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
    let mut c = Context::default();
    ptr::capture_context(&mut c);
    let walk = Walk::new(0, 0);
    let ldr = field!(ptr::peb(), Peb.ldr).read();
    let find = |pc: u64| Ok(lookup(pc));
    let module = |addr: u64| stackwalk::module_at(&Raw, ldr, addr);
    let p = stackwalk::Process { mem: &walk, lookup: &find, module: &module, stack_base: walk.stack.1 };
    stackwalk::exit_report(&p, &c, status, 2, &mut |line| stubs::minwine_log(line));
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
/// and nothing once D843's report has started. The pointers, the record and
/// the context are read through [`Walk`] (the thread's stack and the
/// images), so a bad pointer ends the report with a line, not a fault.
#[cfg(not(target_arch = "x86"))]
#[unsafe(no_mangle)]
pub extern "system" fn minwine_report_unhandled(pointers: u64) {
    let page = GuestPtr::<KuserSharedDataPage>::new(KUSER_SHARED_DATA);
    if !stackwalk::filter_report_wanted(field!(page, KuserSharedDataPage.minwine_flags).read())
        || REPORTING.load(Ordering::Acquire)
        || FILTER_REPORTED.swap(true, Ordering::AcqRel)
    {
        return;
    }
    let walk = Walk::new(0, 0);
    let ldr = field!(ptr::peb(), Peb.ldr).read();
    let find = |pc: u64| Ok(lookup(pc));
    let module = |addr: u64| stackwalk::module_at(&Raw, ldr, addr);
    let p = stackwalk::Process { mem: &walk, lookup: &find, module: &module, stack_base: walk.stack.1 };
    stackwalk::filter_report(&p, pointers, &mut |line| stubs::minwine_log(line));
}

/// Does `process` name this process: its pseudo handle, or a handle whose
/// process id is this one's? NULL (every thread but the caller's) does not.
pub(crate) fn is_this_process(process: u64) -> bool {
    if process == Handle::CURRENT_PROCESS.0 {
        return true;
    }
    if process == 0 {
        return false;
    }
    let mut pbi = ProcessBasicInformation::default();
    let size = size_of::<ProcessBasicInformation>() as u32;
    let s =
        stubs::NtQueryInformationProcess(nt_types::narrow(process), 0, nt_types::narrow(addr_of(&mut pbi)), size, 0);
    let own = field!(ptr::this_teb(), Teb.client_id).read().unique_process;
    s == NtStatus::SUCCESS.to_raw() && pbi.unique_process_id == own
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

/// `NTSTATUS NtRaiseException(PEXCEPTION_RECORD ExceptionRecord, PCONTEXT ContextRecord,
/// BOOLEAN FirstChance)`: dispatch, or with `FirstChance` FALSE end the
/// process (D78).
#[cfg(not(target_arch = "x86"))]
#[unsafe(no_mangle)]
pub extern "system" fn NtRaiseException(record: Ptr, context: Ptr, first_chance: u8) -> u32 {
    let record = nt_types::wide(record);
    let context = nt_types::wide(context);
    body_NtRaiseException(record, context, first_chance)
}

/// `NtRaiseException` itself, which a raw `syscall` reaches whatever the export's
/// bytes hold (D1011).
#[cfg(not(target_arch = "x86"))]
#[allow(non_snake_case)]
#[inline(never)]
pub(crate) extern "system" fn raw_NtRaiseException(record: u64, context: u64, first_chance: u8) -> u32 {
    // A barrier, so this copy is not merged with the export (D1011).
    core::hint::black_box(());
    body_NtRaiseException(record, context, first_chance)
}

/// The body `NtRaiseException` and its raw entry share.
#[cfg(not(target_arch = "x86"))]
#[allow(non_snake_case)]
#[inline(always)]
extern "system" fn body_NtRaiseException(record: u64, context: u64, first_chance: u8) -> u32 {
    if first_chance != 0 && (debug::raised(record, context, true) || dispatch_exception(record, context)) {
        RtlRestoreContext(context, 0)
    }
    second_chance(record, context)
}

/// Unwind `c` from the function it is in to that function's caller.
#[cfg(not(target_arch = "x86"))]
fn unwind_to_caller(c: &mut Context) -> bool {
    match lookup(c.rip) {
        Lookup::Function { image_base, entry, .. } => {
            let walk = Walk::new(0, 0);
            unwind::virtual_unwind(&walk, UNW_FLAG_NHANDLER, image_base, c.rip, entry, c, None).is_ok()
        }
        _ => false,
    }
}

/// `VOID RtlRaiseException(PEXCEPTION_RECORD ExceptionRecord)`: dispatch
/// with the caller's context; the exception's address is the return
/// address. Returns if a handler continues execution.
#[cfg(not(target_arch = "x86"))]
#[unsafe(no_mangle)]
#[inline(never)]
pub extern "system" fn RtlRaiseException(record: Ptr) {
    let record = nt_types::wide(record);
    let mut c = Context::default();
    ptr::capture_context(&mut c);
    if !unwind_to_caller(&mut c) {
        second_chance(record, 0);
    }
    field!(record_at(record), ExceptionRecord.exception_address).write(c.rip);
    let context = addr_of(&mut c);
    if debug::raised(record, context, false) || dispatch_exception(record, context) {
        // A handler that continues execution returns to the caller from here,
        // which the compiler must not take for a call that never does: ntdll's
        // own callers would have no code after it.
        if core::hint::black_box(true) {
            RtlRestoreContext(context, 0)
        }
        return;
    }
    second_chance(record, context)
}

/// `VOID RtlRaiseStatus(NTSTATUS Status)`: a noncontinuable exception.
#[unsafe(no_mangle)]
pub extern "system" fn RtlRaiseStatus(status: u32) {
    let mut r = ExceptionRecord {
        exception_code: status,
        exception_flags: ExceptionRecord::NONCONTINUABLE,
        ..ExceptionRecord::default()
    };
    RtlRaiseException(addr_of(&mut r));
}

/// `VOID RtlRaiseNoncontinuableException(PEXCEPTION_RECORD ExceptionRecord, PCONTEXT Context)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlRaiseNoncontinuableException(record: Ptr, context: Ptr) {
    let record = nt_types::wide(record);
    let context = nt_types::wide(context);
    let flags = field!(record_at(record), ExceptionRecord.exception_flags);
    flags.write(flags.read() | ExceptionRecord::NONCONTINUABLE);
    NtRaiseException(nt_types::narrow(record), nt_types::narrow(context), 1);
}

/// `NTSTATUS KiRaiseUserExceptionDispatcher(VOID)`: raise
/// `TEB.ExceptionCode`, as the kernel asks for an invalid handle closed
/// under a debugger.
#[cfg(not(target_arch = "x86"))]
#[unsafe(no_mangle)]
pub extern "system" fn KiRaiseUserExceptionDispatcher() -> u32 {
    let code = ptr::teb_read_u32(offset_of!(Teb, exception_code));
    let mut r = ExceptionRecord { exception_code: code, ..ExceptionRecord::default() };
    RtlRaiseException(addr_of(&mut r));
    code
}

// ------------------------------------------------------------ continuing

/// EFLAGS bits a context may set: the arithmetic flags, TF, DF, AC, ID;
/// IF and bit 1 are always set.
#[cfg(not(target_arch = "x86"))]
const EFLAGS_USER: u32 = 0x0024_0DD5 | 0x100;
#[cfg(not(target_arch = "x86"))]
const EFLAGS_FIXED: u32 = 0x202;

/// Load `c`, after filling in the floating-point state if its flags lack
/// it and sanitizing what `iretq` and `fxrstor` would refuse.
#[cfg(not(target_arch = "x86"))]
fn restore(c: &mut Context) -> ! {
    if c.context_flags & Context::FLOATING_POINT != Context::FLOATING_POINT {
        let mut now = Context::default();
        ptr::capture_context(&mut now);
        c.flt_save = now.flt_save;
        c.mx_csr = now.mx_csr;
    }
    c.eflags = c.eflags & EFLAGS_USER | EFLAGS_FIXED;
    let mxcsr = c.mx_csr & 0xFFFF;
    c.mx_csr = mxcsr;
    c.flt_save.mx_csr = mxcsr;
    ptr::load_context(c)
}

/// The registers of a `_JUMP_BUFFER` (D80), into `c`.
#[cfg(not(target_arch = "x86"))]
fn apply_jump_buffer(c: &mut Context, buf: u64) {
    let j = GuestPtr::<JumpBuffer>::new(buf);
    c.rbx = field!(j, JumpBuffer.rbx).read();
    c.rsp = field!(j, JumpBuffer.rsp).read();
    c.rbp = field!(j, JumpBuffer.rbp).read();
    c.rsi = field!(j, JumpBuffer.rsi).read();
    c.rdi = field!(j, JumpBuffer.rdi).read();
    c.r12 = field!(j, JumpBuffer.r12).read();
    c.r13 = field!(j, JumpBuffer.r13).read();
    c.r14 = field!(j, JumpBuffer.r14).read();
    c.r15 = field!(j, JumpBuffer.r15).read();
    c.rip = field!(j, JumpBuffer.rip).read();
    c.mx_csr = field!(j, JumpBuffer.mx_csr).read();
    c.flt_save.control_word = field!(j, JumpBuffer.fp_csr).read();
    for (n, x) in (6..16).zip(GuestSlice::from(field!(j, JumpBuffer.xmm)).iter()) {
        c.set_xmm(n, x.part[0] as u128 | (x.part[1] as u128) << 64);
    }
}

/// `VOID RtlRestoreContext(PCONTEXT ContextRecord, PEXCEPTION_RECORD ExceptionRecord)`:
/// continue at the context. A `STATUS_LONGJUMP` record takes the
/// registers from its jump buffer; a `STATUS_UNWIND_CONSOLIDATE` record's
/// callback returns where to continue. The callback runs in
/// `minwine_consolidate`'s frame, whose unwind information leads to the
/// target context (D168).
#[cfg(not(target_arch = "x86"))]
#[unsafe(no_mangle)]
pub extern "system" fn RtlRestoreContext(context: Ptr, record: Ptr) -> ! {
    let context = nt_types::wide(context);
    let record = nt_types::wide(record);
    let mut c = ptr::read_context(context);
    let r = record_at(record);
    if record != 0 && field!(r, ExceptionRecord.number_parameters).read() >= 1 {
        let code = field!(r, ExceptionRecord.exception_code).read();
        let info = GuestSlice::from(field!(r, ExceptionRecord.exception_information)).get(0);
        if code == NtStatus::LONGJUMP.to_raw() {
            apply_jump_buffer(&mut c, info);
        } else if code == NtStatus::UNWIND_CONSOLIDATE.to_raw() {
            // In a frame that unwinds to the target (D168), not directly.
            let rip = ptr::consolidate(&c, record, info);
            c.rip = rip;
        }
    }
    restore(&mut c)
}

/// `NTSTATUS NtContinue(PCONTEXT ContextRecord, BOOLEAN TestAlert)`: there
/// are no APCs, so the alert does nothing (D74, D78).
#[cfg(not(target_arch = "x86"))]
#[unsafe(no_mangle)]
pub extern "system" fn NtContinue(context: Ptr, _test_alert: u8) -> u32 {
    let context = nt_types::wide(context);
    body_NtContinue(context, _test_alert)
}

/// `NtContinue` itself, which a raw `syscall` reaches whatever the export's
/// bytes hold (D1011).
#[cfg(not(target_arch = "x86"))]
#[allow(non_snake_case)]
#[inline(never)]
pub(crate) extern "system" fn raw_NtContinue(context: u64, _test_alert: u8) -> u32 {
    // A barrier, so this copy is not merged with the export (D1011).
    core::hint::black_box(());
    body_NtContinue(context, _test_alert)
}

/// The body `NtContinue` and its raw entry share.
#[cfg(not(target_arch = "x86"))]
#[allow(non_snake_case)]
#[inline(always)]
extern "system" fn body_NtContinue(context: u64, _test_alert: u8) -> u32 {
    RtlRestoreContext(context, 0)
}

/// `NTSTATUS NtContinueEx(PCONTEXT ContextRecord, PVOID ContinueArgument)`
#[cfg(not(target_arch = "x86"))]
#[unsafe(no_mangle)]
pub extern "system" fn NtContinueEx(context: Ptr, _argument: Ptr) -> u32 {
    let context = nt_types::wide(context);
    let _argument = nt_types::wide(_argument);
    body_NtContinueEx(context, _argument)
}

/// `NtContinueEx` itself, which a raw `syscall` reaches whatever the export's
/// bytes hold (D1011).
#[cfg(not(target_arch = "x86"))]
#[allow(non_snake_case)]
#[inline(never)]
pub(crate) extern "system" fn raw_NtContinueEx(context: u64, _argument: u64) -> u32 {
    // A barrier, so this copy is not merged with the export (D1011).
    core::hint::black_box(());
    body_NtContinueEx(context, _argument)
}

/// The body `NtContinueEx` and its raw entry share.
#[cfg(not(target_arch = "x86"))]
#[allow(non_snake_case)]
#[inline(always)]
extern "system" fn body_NtContinueEx(context: u64, _argument: u64) -> u32 {
    RtlRestoreContext(context, 0)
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
pub extern "system" fn RtlUnwindEx(frame: u64, target_ip: u64, record: u64, retval: u64, _context: u64, _history: u64) {
    let mut c = Context::default();
    ptr::capture_context(&mut c);
    let mut local = ExceptionRecord::default();
    let record = if record != 0 {
        record
    } else {
        local.exception_code = NtStatus::UNWIND.to_raw();
        local.exception_address = c.rip;
        addr_of(&mut local)
    };
    let mut walk = Walk::new(record, 0);
    match rtl::except::unwind(&mut walk, frame, target_ip, record, retval, &mut c) {
        Ok(()) => RtlRestoreContext(addr_of(&mut c), record),
        Err(status) => raise_nested(status, record),
    }
}

/// `VOID RtlUnwind(PVOID TargetFrame, PVOID TargetIp, PEXCEPTION_RECORD ExceptionRecord,
/// PVOID ReturnValue)`
#[cfg(not(target_arch = "x86"))]
#[unsafe(no_mangle)]
pub extern "system" fn RtlUnwind(frame: Ptr, target_ip: Ptr, record: Ptr, retval: Ptr) {
    let frame = nt_types::wide(frame);
    let target_ip = nt_types::wide(target_ip);
    let record = nt_types::wide(record);
    let retval = nt_types::wide(retval);
    RtlUnwindEx(frame, target_ip, record, retval, 0, 0);
}

/// `VOID _local_unwind(PVOID TargetFrame, PVOID TargetIp)`
#[cfg(not(target_arch = "x86"))]
#[unsafe(no_mangle)]
pub extern "system" fn _local_unwind(frame: u64, target_ip: u64) {
    RtlUnwindEx(frame, target_ip, 0, 0, 0, 0);
}

/// `void longjmp(jmp_buf env, int value)`: unwind to the `_setjmp` caller's
/// frame through every `__finally` in between, or with a `Frame` of zero
/// restore the buffer directly (D80). A value of 0 returns 1.
#[cfg(not(target_arch = "x86"))]
#[unsafe(no_mangle)]
pub extern "system" fn longjmp(buf: Ptr, value: i32) -> ! {
    let buf = nt_types::wide(buf);
    let value = if value == 0 { 1 } else { value } as u32 as u64;
    let mut r = ExceptionRecord {
        exception_code: NtStatus::LONGJUMP.to_raw(),
        number_parameters: 1,
        ..ExceptionRecord::default()
    };
    r.exception_information[0] = buf;
    let j = GuestPtr::<JumpBuffer>::new(buf);
    let frame = field!(j, JumpBuffer.frame).read();
    if frame != 0 {
        RtlUnwindEx(frame, field!(j, JumpBuffer.rip).read(), addr_of(&mut r), value, 0, 0);
    }
    let mut c = Context::default();
    ptr::capture_context(&mut c);
    apply_jump_buffer(&mut c, buf);
    c.set_reg(unwind::RAX, value);
    restore(&mut c)
}

/// `NTSTATUS RtlGuardCheckLongJumpTarget(PVOID PcValue, BOOL IsFastFail, PBOOL IsLongJumpTarget)`:
/// every target is valid; minwine does not enforce Control Flow Guard
/// (D83).
#[cfg(not(target_arch = "x86"))]
#[unsafe(no_mangle)]
pub extern "system" fn RtlGuardCheckLongJumpTarget(_pc: Ptr, _fast_fail: u32, is_target: Ptr) -> u32 {
    let _pc = nt_types::wide(_pc);
    let is_target = nt_types::wide(is_target);
    if is_target != 0 {
        write_u32(is_target, 1);
    }
    NtStatus::SUCCESS.to_raw()
}

// ------------------------------------------------------------ lookup and virtual unwind

/// `PRUNTIME_FUNCTION RtlLookupFunctionEntry(DWORD64 ControlPc, PDWORD64 ImageBase,
/// PUNWIND_HISTORY_TABLE HistoryTable)`
#[cfg(not(target_arch = "x86"))]
#[unsafe(no_mangle)]
pub extern "system" fn RtlLookupFunctionEntry(pc: u64, image_base: u64, _history: u64) -> u64 {
    let (base, entry) = match lookup(pc) {
        Lookup::Function { image_base, entry_addr, .. } => (image_base, entry_addr),
        _ => (image_of(pc).map_or(0, |i| i.0), 0),
    };
    if image_base != 0 {
        write_u64(image_base, base);
    }
    entry
}

/// `PRUNTIME_FUNCTION RtlLookupFunctionTable(DWORD64 ControlPc, PDWORD64 ImageBase, PULONG Length)`:
/// the table covering `pc` and its size in bytes.
#[cfg(not(target_arch = "x86"))]
#[unsafe(no_mangle)]
pub extern "system" fn RtlLookupFunctionTable(pc: u64, image_base: u64, length: u64) -> u64 {
    let found = image_entry(pc);
    let (base, table, size) = found.map_or((0, 0, 0), |e| (e.image_base, e.function_table, e.size_of_table));
    write_u64(image_base, base);
    write_u32(length, size);
    table
}

/// `PVOID RtlPcToFileHeader(PVOID PcValue, PVOID *BaseOfImage)`: through
/// the inverted table, without the loader lock (D77), and while the process
/// starts an image view's own headers (D981).
#[cfg(not(target_arch = "x86"))]
#[unsafe(no_mangle)]
pub extern "system" fn RtlPcToFileHeader(pc: Ptr, base: Ptr) -> u64 {
    let pc = nt_types::wide(pc);
    let base = nt_types::wide(base);
    let b = image_of(pc).map_or(0, |i| i.0);
    write_u64(base, b);
    b
}

/// The common part of `RtlVirtualUnwind` and `RtlVirtualUnwind2`.
#[cfg(not(target_arch = "x86"))]
fn virtual_unwind(
    handler_type: u32,
    image_base: u64,
    pc: u64,
    entry: u64,
    context: u64,
    pointers: u64,
) -> Result<unwind::Unwound, Error> {
    let walk = Walk::new(0, context);
    let f: RuntimeFunction = unwind::read_value(&walk, entry).or_else(|_| unwind::read_value(&Raw, entry))?;
    let mut c = ptr::read_context(context);
    let mut p = unwind::Pointers::default();
    let u = unwind::virtual_unwind(&walk, handler_type, image_base, pc, f, &mut c, Some(&mut p))?;
    ptr::write_context(context, &c);
    if pointers != 0 {
        // Only the registers found are written, each in its slot.
        let out = GuestPtr::<KnonvolatileContextPointers>::new(pointers);
        let floating = GuestSlice::from(field!(out, KnonvolatileContextPointers.floating_context));
        let integer = GuestSlice::from(field!(out, KnonvolatileContextPointers.integer_context));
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
    entry: u64,
    context: u64,
    handler_data: u64,
    establisher: u64,
    pointers: u64,
) -> u64 {
    match virtual_unwind(handler_type, image_base, pc, entry, context, pointers) {
        Ok(u) => {
            write_u64(handler_data, u.handler_data);
            write_u64(establisher, u.establisher);
            u.handler.unwrap_or(0)
        }
        Err(_) => 0,
    }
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
    entry: u64,
    context: u64,
    machine_frame: u64,
    handler_data: u64,
    establisher: u64,
    pointers: u64,
    low: u64,
    high: u64,
    handler: u64,
    _flags: u32,
) -> u32 {
    let u = match virtual_unwind(handler_type, image_base, pc, entry, context, pointers) {
        Ok(u) => u,
        Err(_) => return NtStatus::BAD_FUNCTION_TABLE.to_raw(),
    };
    if low != 0 && high != 0 {
        let (lo, hi) = (read_u64(low), read_u64(high));
        if u.establisher < lo || u.establisher >= hi || !u.establisher.is_multiple_of(8) {
            return NtStatus::BAD_STACK.to_raw();
        }
    }
    if machine_frame != 0 {
        ptr::write_u8(machine_frame, u.machine_frame as u8);
    }
    write_u64(handler_data, u.handler_data);
    write_u64(establisher, u.establisher);
    write_u64(handler, u.handler.unwrap_or(0));
    NtStatus::SUCCESS.to_raw()
}

// ------------------------------------------------------------ __C_specific_handler

#[cfg(not(target_arch = "x86"))]
struct Scopes(Walk);

#[cfg(not(target_arch = "x86"))]
impl Memory for Scopes {
    fn read(&self, addr: u64, buf: &mut [u8]) -> bool {
        self.0.read(addr, buf)
    }

    fn write(&mut self, addr: u64, buf: &[u8]) -> bool {
        self.0.write(addr, buf)
    }
}

#[cfg(not(target_arch = "x86"))]
impl ScopeEnv for Scopes {
    fn call_filter(&mut self, filter: u64, record: u64, context: u64, frame: u64) -> i32 {
        let mut pointers = [record, context];
        ptr::call2(filter, addr_of(&mut pointers), frame) as i32
    }

    fn call_termination(&mut self, handler: u64, frame: u64) {
        ptr::call2(handler, 1, frame);
    }

    fn unwind(&mut self, frame: u64, target: u64, record: u64, retval: u64, context: u64, history: u64) {
        RtlUnwindEx(frame, target, record, retval, context, history)
    }
}

/// `EXCEPTION_DISPOSITION __C_specific_handler(PEXCEPTION_RECORD ExceptionRecord,
/// PVOID EstablisherFrame, PCONTEXT ContextRecord, PDISPATCHER_CONTEXT DispatcherContext)`:
/// the scope tables of `__try`, `__except` and `__finally`.
#[cfg(not(target_arch = "x86"))]
#[unsafe(no_mangle)]
pub extern "system" fn __C_specific_handler(record: u64, frame: u64, context: u64, dc: u64) -> u32 {
    let mut s = Scopes(Walk::new(record, context));
    s.0.trusted[2] = (dc, size_of::<DispatcherContext>() as u64);
    rtl::except::c_specific_handler(&mut s, record, frame, context, dc)
}

/// The handler of `RtlCopyMappedMemory`'s frame: an access violation in
/// the copy returns its code.
#[cfg(not(target_arch = "x86"))]
#[cfg_attr(not(windows), allow(dead_code))] // called from the assembly, which is Windows-only
extern "system" fn copy_mapped_handler(record: u64, frame: u64, context: u64, _dc: u64) -> u32 {
    let r = record_at(record);
    let code = field!(r, ExceptionRecord.exception_code).read();
    if field!(r, ExceptionRecord.exception_flags).read() & ExceptionRecord::UNWIND != 0
        || (code != NtStatus::ACCESS_VIOLATION.to_raw() && code != NtStatus::IN_PAGE_ERROR.to_raw())
    {
        return disp::CONTINUE_SEARCH;
    }
    RtlUnwindEx(frame, ptr::copy_mapped_done(), record, code as u64, context, 0);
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
extern "system" fn tls_callback_handler(record: u64, frame: u64, context: u64, _dc: u64) -> u32 {
    let r = record_at(record);
    if field!(r, ExceptionRecord.exception_flags).read() & ExceptionRecord::UNWIND != 0 {
        return disp::CONTINUE_SEARCH;
    }
    let mut line = [0u8; 96];
    let mut n = 0;
    let mut hex = [0u8; 18];
    let code = field!(r, ExceptionRecord.exception_code).read();
    for part in [
        &b"exception "[..],
        format_hex(&mut hex, u64::from(code), 8),
        &b" in a DLL_THREAD_ATTACH TLS callback: the callback ends there (D981)"[..],
    ] {
        line[n..n + part.len()].copy_from_slice(part);
        n += part.len();
    }
    // A debugger's own breakpoint is no callback's (D1326).
    if !ptr::is_guarded_break(nt_types::wide(field!(r, ExceptionRecord.exception_address).read())) {
        stubs::minwine_log(&line[..n]);
    }
    RtlUnwindEx(frame, ptr::tls_callback_done(), record, 0, context, 0);
    disp::CONTINUE_SEARCH
}

// ------------------------------------------------------------ unhandled exceptions

pub(crate) static UNHANDLED_FILTER: AtomicU64 = AtomicU64::new(0);

/// `VOID RtlSetUnhandledExceptionFilter(PRTL_UNHANDLED_EXCEPTION_FILTER UnhandledExceptionFilter)`:
/// the filter of every thread's outermost `__except` (D79); kernelbase
/// sets `UnhandledExceptionFilter`.
#[unsafe(no_mangle)]
pub extern "system" fn RtlSetUnhandledExceptionFilter(filter: Ptr) {
    let filter = nt_types::wide(filter);
    UNHANDLED_FILTER.store(crate::process::RtlEncodePointer(nt_types::narrow(filter)), Ordering::Release);
}

/// The unhandled-exception filter's verdict on `record` and `context`
/// (kernelbase's `UnhandledExceptionFilter`, D79), or
/// `EXCEPTION_CONTINUE_SEARCH` when none is set or a stack report (D843)
/// has started. For frames outside the thread's start that end the
/// process as Windows' outermost `__except` does (D982).
#[cfg(not(target_arch = "x86"))]
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn unhandled_filter(record: u64, context: u64) -> i32 {
    let encoded = UNHANDLED_FILTER.load(Ordering::Acquire);
    let filter = if encoded == 0 { 0 } else { crate::process::RtlDecodePointer(nt_types::narrow(encoded)) };
    if filter == 0 || REPORTING.load(Ordering::Acquire) {
        return disp::FILTER_CONTINUE_SEARCH;
    }
    let mut pointers = [record, context];
    ptr::call1(filter, addr_of(&mut pointers)) as i32
}

/// `LONG RtlUnhandledExceptionFilter(PEXCEPTION_POINTERS ExceptionPointers)`:
/// with no debugger, `EXCEPTION_CONTINUE_SEARCH`.
#[unsafe(no_mangle)]
pub extern "system" fn RtlUnhandledExceptionFilter(_pointers: Ptr) -> i32 {
    let _pointers = nt_types::wide(_pointers);
    disp::FILTER_CONTINUE_SEARCH
}

/// `LONG RtlUnhandledExceptionFilter2(PEXCEPTION_POINTERS ExceptionPointers, ULONG Flags)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlUnhandledExceptionFilter2(_pointers: Ptr, _flags: u32) -> i32 {
    let _pointers = nt_types::wide(_pointers);
    disp::FILTER_CONTINUE_SEARCH
}

/// The handler of `RtlUserThreadStart`'s frame (D79): the registered
/// filter may continue execution; otherwise the exception is logged and
/// the process ends with its code, from the search phase: nothing is
/// unwound, so no `__finally` block runs, and there is no
/// `DLL_PROCESS_DETACH` (D84).
#[cfg(not(target_arch = "x86"))]
#[cfg_attr(not(windows), allow(dead_code))] // called from the assembly, which is Windows-only
pub(crate) extern "system" fn thread_start_handler(record: u64, _frame: u64, context: u64, _dc: u64) -> u32 {
    if field!(record_at(record), ExceptionRecord.exception_flags).read() & ExceptionRecord::UNWIND != 0 {
        return disp::CONTINUE_SEARCH;
    }
    // Never set reads as 0, which is not an encoded NULL.
    let encoded = UNHANDLED_FILTER.load(Ordering::Acquire);
    let filter = if encoded == 0 { 0 } else { crate::process::RtlDecodePointer(encoded) };
    // An exception a stack report raised (D843) ends the process unfiltered.
    if filter != 0 && !REPORTING.load(Ordering::Acquire) {
        let mut pointers = [record, context];
        if ptr::call1(filter, addr_of(&mut pointers)) as i32 == disp::FILTER_CONTINUE_EXECUTION {
            return disp::CONTINUE_EXECUTION;
        }
    }
    // D252: an APC dispatch frame is still on the stack (nothing unwinds it,
    // D84), so the APCs queued for it run before the process ends, as the
    // native run r6 showed. Nothing else runs: a plain thread's queue waits.
    if stubs::user_apc_frame_active() {
        stubs::run_user_apcs();
    }
    second_chance(record, context)
}

// ------------------------------------------------------------ vectored handlers

/// Most vectored handlers per list (plan §8: bounded); more fail.
const MAX_VECTORED: usize = 64;

/// A vectored handler's registration: the block
/// `RtlAddVectoredExceptionHandler` returns as the handle, 16 bytes of the
/// process heap (ntdll's own layout; the size is the one programs have
/// always got, D688 rule 3). Written field by field before the list
/// publishes it, under its lock; never built in Rust.
#[allow(dead_code)]
#[repr(C)]
struct VectoredEntry {
    /// The handler, encoded (`RtlEncodePointer`).
    encoded_handler: u64,
    /// The list: 0 for exception handlers, 1 for continue handlers.
    list: u64,
}

const _: () = assert!(size_of::<VectoredEntry>() == 16);

struct Vectored {
    /// An SRW lock.
    lock: AtomicU64,
    count: AtomicU64,
    /// The registrations (heap blocks: the handler, the list), in call
    /// order.
    entries: [AtomicU64; MAX_VECTORED],
}

/// Exception handlers, then continue handlers.
static VECTORED: [Vectored; 2] = [const {
    Vectored { lock: AtomicU64::new(0), count: AtomicU64::new(0), entries: [const { AtomicU64::new(0) }; MAX_VECTORED] }
}; 2];

fn add_vectored(list: usize, first: u32, handler: u64) -> u64 {
    let l = &VECTORED[list];
    let Some(block) = HeapBlock::new(size_of::<VectoredEntry>() as u64) else { return 0 };
    let entry = block.addr();
    let e = GuestPtr::<VectoredEntry>::new(entry);
    field!(e, VectoredEntry.encoded_handler).write(crate::process::RtlEncodePointer(nt_types::narrow(handler)));
    field!(e, VectoredEntry.list).write(list as u64);
    sync::RtlAcquireSRWLockExclusive(GuestPtr::new(l.lock.as_ptr() as u64));
    let n = l.count.load(Ordering::Relaxed) as usize;
    let added = n < MAX_VECTORED;
    if added {
        let at = if first != 0 { 0 } else { n };
        for i in (at..n).rev() {
            l.entries[i + 1].store(l.entries[i].load(Ordering::Relaxed), Ordering::Relaxed);
        }
        l.entries[at].store(entry, Ordering::Relaxed);
        l.count.store(n as u64 + 1, Ordering::Relaxed);
    }
    sync::RtlReleaseSRWLockExclusive(GuestPtr::new(l.lock.as_ptr() as u64));
    if !added {
        return 0;
    }
    // The list's, and the program's handle, until `remove_vectored`.
    block.into_raw()
}

fn remove_vectored(list: usize, handle: u64) -> u32 {
    let l = &VECTORED[list];
    sync::RtlAcquireSRWLockExclusive(GuestPtr::new(l.lock.as_ptr() as u64));
    let n = l.count.load(Ordering::Relaxed) as usize;
    let found = (0..n).find(|&i| l.entries[i].load(Ordering::Relaxed) == handle);
    if let Some(i) = found {
        for k in i..n - 1 {
            l.entries[k].store(l.entries[k + 1].load(Ordering::Relaxed), Ordering::Relaxed);
        }
        l.count.store(n as u64 - 1, Ordering::Relaxed);
    }
    sync::RtlReleaseSRWLockExclusive(GuestPtr::new(l.lock.as_ptr() as u64));
    match found {
        Some(_) => {
            drop(HeapBlock::from_raw(handle));
            1
        }
        None => 0,
    }
}

/// Call a list's handlers in order, outside its lock, until one returns
/// `EXCEPTION_CONTINUE_EXECUTION`; true if one did.
fn call_vectored(l: &Vectored, record: u64, context: u64) -> bool {
    if l.count.load(Ordering::Acquire) == 0 {
        return false;
    }
    let mut handlers = [0u64; MAX_VECTORED];
    sync::RtlAcquireSRWLockShared(GuestPtr::new(l.lock.as_ptr() as u64));
    let n = l.count.load(Ordering::Relaxed) as usize;
    for (h, e) in handlers.iter_mut().zip(&l.entries[..n]) {
        let entry = GuestPtr::<VectoredEntry>::new(e.load(Ordering::Relaxed));
        *h = crate::process::RtlDecodePointer(nt_types::narrow(field!(entry, VectoredEntry.encoded_handler).read()));
    }
    sync::RtlReleaseSRWLockShared(GuestPtr::new(l.lock.as_ptr() as u64));
    // `EXCEPTION_POINTERS`: two pointers, 4 bytes each on x86 (D1131).
    let mut pointers = [nt_types::narrow(record), nt_types::narrow(context)];
    let p = addr_of(&mut pointers);
    handlers[..n].iter().any(|&h| ptr::call1(h, p) as i32 == disp::FILTER_CONTINUE_EXECUTION)
}

/// Is there a vectored exception handler?
pub(crate) fn has_vectored() -> bool {
    VECTORED[0].count.load(Ordering::Acquire) != 0
}

/// The vectored exception handlers; true if one continues execution, the
/// vectored continue handlers called after it.
pub(crate) fn call_vectored_lists(record: u64, context: u64) -> bool {
    if call_vectored(&VECTORED[0], record, context) {
        call_vectored(&VECTORED[1], record, context);
        return true;
    }
    false
}

/// The vectored continue handlers, after a frame's handler continued
/// execution (the x86 dispatcher, D1131).
#[cfg(target_arch = "x86")]
pub(crate) fn call_vectored_continue(record: u64, context: u64) {
    call_vectored(&VECTORED[1], record, context);
}

/// `PVOID RtlAddVectoredExceptionHandler(ULONG First, PVECTORED_EXCEPTION_HANDLER Handler)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlAddVectoredExceptionHandler(first: u32, handler: Ptr) -> u64 {
    let handler = nt_types::wide(handler);
    add_vectored(0, first, handler)
}

/// `ULONG RtlRemoveVectoredExceptionHandler(PVOID Handle)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlRemoveVectoredExceptionHandler(handle: Ptr) -> u32 {
    let handle = nt_types::wide(handle);
    remove_vectored(0, handle)
}

/// `PVOID RtlAddVectoredContinueHandler(ULONG First, PVECTORED_EXCEPTION_HANDLER Handler)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlAddVectoredContinueHandler(first: u32, handler: Ptr) -> u64 {
    let handler = nt_types::wide(handler);
    add_vectored(1, first, handler)
}

/// `ULONG RtlRemoveVectoredContinueHandler(PVOID Handle)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlRemoveVectoredContinueHandler(handle: Ptr) -> u32 {
    let handle = nt_types::wide(handle);
    remove_vectored(1, handle)
}

// ------------------------------------------------------------ thread contexts

/// Is `thread` the calling thread (D78)? `Err` is the status of a bad
/// handle.
#[cfg(not(target_arch = "x86"))]
fn is_current_thread(thread: u64) -> Result<bool, u32> {
    if thread == Handle::CURRENT_THREAD.0 {
        return Ok(true);
    }
    let mut info = ThreadBasicInformation::default();
    let size = size_of::<ThreadBasicInformation>() as u32;
    let s = stubs::NtQueryInformationThread(
        nt_types::narrow(thread),
        th::BASIC_INFORMATION,
        nt_types::narrow(addr_of(&mut info)),
        size,
        0,
    );
    if s != 0 {
        return Err(s);
    }
    let me = field!(field!(ptr::this_teb(), Teb.client_id), ClientId.unique_thread).read();
    Ok(info.client_id.unique_thread == me)
}

/// Copy the parts `flags` selects from `src` to `dst`: each `CONTEXT_*`
/// flag's registers ([`Context::copy_parts`]).
#[cfg(not(target_arch = "x86"))]
pub(crate) fn copy_parts(dst: &mut Context, src: &Context, flags: u32) {
    dst.copy_parts(src, flags);
}

/// `NTSTATUS NtGetContextThread(HANDLE ThreadHandle, PCONTEXT ThreadContext)`:
/// the calling thread's registers as of the return, the parts
/// `ContextFlags` asks for; debug registers read as zero. Another thread's
/// come from the broker (D792, D1106).
#[cfg(not(target_arch = "x86"))]
#[unsafe(no_mangle)]
#[inline(never)]
pub extern "system" fn NtGetContextThread(thread: SPtr, context: Ptr) -> u32 {
    let thread = nt_types::wide_s(thread);
    let context = nt_types::wide(context);
    body_NtGetContextThread(thread, context)
}

/// `NtGetContextThread` itself, which a raw `syscall` reaches whatever the export's
/// bytes hold (D1011).
#[cfg(not(target_arch = "x86"))]
#[allow(non_snake_case)]
#[inline(never)]
pub(crate) extern "system" fn raw_NtGetContextThread(thread: u64, context: u64) -> u32 {
    // A barrier, so this copy is not merged with the export (D1011).
    core::hint::black_box(());
    body_NtGetContextThread(thread, context)
}

/// The body `NtGetContextThread` and its raw entry share.
#[cfg(not(target_arch = "x86"))]
#[allow(non_snake_case)]
#[inline(always)]
extern "system" fn body_NtGetContextThread(thread: u64, context: u64) -> u32 {
    match is_current_thread(thread) {
        Ok(true) => {}
        Ok(false) => return stubs::context_thread(Sysno::NtGetContextThread, thread, context),
        Err(s) => return s,
    }
    let mut now = Context::default();
    ptr::capture_context(&mut now);
    if !unwind_to_caller(&mut now) {
        return NtStatus::INTERNAL_ERROR.to_raw();
    }
    now.set_reg(unwind::RAX, 0);
    let flags = field!(GuestPtr::<Context>::new(context), Context.context_flags).read();
    let mut out = ptr::read_context(context);
    copy_parts(&mut out, &now, flags);
    ptr::write_context(context, &out);
    NtStatus::SUCCESS.to_raw()
}

/// `NTSTATUS NtSetContextThread(HANDLE ThreadHandle, PCONTEXT ThreadContext)`:
/// for the calling thread, continue with the parts `ContextFlags` gives
/// and the rest as of the return; a nonzero debug register is
/// `STATUS_NOT_SUPPORTED`. Another thread's go to the broker (D792, D1106).
#[cfg(not(target_arch = "x86"))]
#[unsafe(no_mangle)]
#[inline(never)]
pub extern "system" fn NtSetContextThread(thread: SPtr, context: Ptr) -> u32 {
    let thread = nt_types::wide_s(thread);
    let context = nt_types::wide(context);
    body_NtSetContextThread(thread, context)
}

/// `NtSetContextThread` itself, which a raw `syscall` reaches whatever the export's
/// bytes hold (D1011).
#[cfg(not(target_arch = "x86"))]
#[allow(non_snake_case)]
#[inline(never)]
pub(crate) extern "system" fn raw_NtSetContextThread(thread: u64, context: u64) -> u32 {
    // A barrier, so this copy is not merged with the export (D1011).
    core::hint::black_box(());
    body_NtSetContextThread(thread, context)
}

/// The body `NtSetContextThread` and its raw entry share.
#[cfg(not(target_arch = "x86"))]
#[allow(non_snake_case)]
#[inline(always)]
extern "system" fn body_NtSetContextThread(thread: u64, context: u64) -> u32 {
    match is_current_thread(thread) {
        Ok(true) => {}
        Ok(false) => return stubs::context_thread(Sysno::NtSetContextThread, thread, context),
        Err(s) => return s,
    }
    let given = ptr::read_context(context);
    let flags = given.context_flags;
    if given.sets_debug_registers(flags) {
        return NtStatus::NOT_SUPPORTED.to_raw();
    }
    let mut now = Context::default();
    ptr::capture_context(&mut now);
    if !unwind_to_caller(&mut now) {
        return NtStatus::INTERNAL_ERROR.to_raw();
    }
    now.set_reg(unwind::RAX, 0);
    copy_parts(&mut now, &given, Context::without_debug_registers(flags));
    now.context_flags = Context::FULL | Context::SEGMENTS;
    restore(&mut now)
}

/// `VOID RtlInitializeContext(HANDLE Process, PCONTEXT Context, PVOID Parameter,
/// PVOID InitialPc, PVOID InitialSp)`: a fresh user-mode context.
#[cfg(not(target_arch = "x86"))]
#[unsafe(no_mangle)]
pub extern "system" fn RtlInitializeContext(_process: SPtr, context: Ptr, parameter: Ptr, pc: Ptr, sp: Ptr) {
    let _process = nt_types::wide_s(_process);
    let context = nt_types::wide(context);
    let parameter = nt_types::wide(parameter);
    let pc = nt_types::wide(pc);
    let sp = nt_types::wide(sp);
    let mut c = Context {
        context_flags: Context::FULL | Context::SEGMENTS,
        rcx: parameter,
        rip: pc,
        rsp: sp,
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
    ptr::write_context(context, &c);
}

// ------------------------------------------------------------ stack walks

/// The return addresses above the caller of a walk function, skipping
/// `skip`, into `out`; stops at host code, a bad frame or the stack's top.
#[cfg(not(target_arch = "x86"))]
fn walk_frames(start: &mut Context, skip: u32, out: &mut dyn FnMut(u64) -> bool) {
    let stack_base = field!(ptr::this_teb(), Teb.stack_base).read();
    let mut skip = skip;
    for _ in 0..unwind::MAX_FRAMES {
        let rsp = start.rsp;
        let ok = match lookup(start.rip) {
            Lookup::Outside => false,
            Lookup::Leaf => {
                let walk = Walk::new(0, 0);
                match unwind::read_u64(&walk, rsp) {
                    Ok(rip) => {
                        start.rip = rip;
                        start.rsp = rsp + 8;
                        true
                    }
                    Err(_) => false,
                }
            }
            Lookup::Function { .. } => unwind_to_caller(start),
        };
        if !ok || start.rsp <= rsp || start.rsp > stack_base || !(GUEST_START..GUEST_END).contains(&start.rip) {
            return;
        }
        if skip > 0 {
            skip -= 1;
        } else if !out(start.rip) {
            return;
        }
    }
}

/// `USHORT RtlCaptureStackBackTrace(ULONG FramesToSkip, ULONG FramesToCapture, PVOID *BackTrace,
/// PULONG BackTraceHash)`: the first entry is where the caller returns to;
/// the hash is the sum of the entries.
#[cfg(not(target_arch = "x86"))]
#[unsafe(no_mangle)]
#[inline(never)]
pub extern "system" fn RtlCaptureStackBackTrace(skip: u32, count: u32, trace: Ptr, hash: Ptr) -> u16 {
    let trace = nt_types::wide(trace);
    let hash = nt_types::wide(hash);
    let mut c = Context::default();
    ptr::capture_context(&mut c);
    let (mut n, mut sum) = (0u32, 0u32);
    let count = count.min(u16::MAX as u32);
    walk_frames(&mut c, skip, &mut |pc| {
        if n >= count {
            return false;
        }
        GuestSlice::new(GuestPtr::<u64>::new(trace), count as usize).set(n as usize, pc);
        sum = sum.wrapping_add(pc as u32);
        n += 1;
        n < count
    });
    if hash != 0 {
        write_u32(hash, sum);
    }
    n as u16
}

/// `ULONG RtlWalkFrameChain(PVOID *Callers, ULONG Count, ULONG Flags)`:
/// user-mode frames only (`Flags` 0); anything else captures nothing.
#[cfg(not(target_arch = "x86"))]
#[unsafe(no_mangle)]
#[inline(never)]
pub extern "system" fn RtlWalkFrameChain(callers: Ptr, count: u32, flags: u32) -> u32 {
    let callers = nt_types::wide(callers);
    if flags != 0 {
        return 0;
    }
    let mut c = Context::default();
    ptr::capture_context(&mut c);
    let mut n = 0u32;
    walk_frames(&mut c, 0, &mut |pc| {
        if n >= count {
            return false;
        }
        GuestSlice::new(GuestPtr::<u64>::new(callers), count as usize).set(n as usize, pc);
        n += 1;
        n < count
    });
    n
}

/// `VOID RtlGetCallersAddress(PVOID *CallersAddress, PVOID *CallersCaller)`:
/// where the caller returns to, and where that function returns to.
#[cfg(not(target_arch = "x86"))]
#[unsafe(no_mangle)]
#[inline(never)]
pub extern "system" fn RtlGetCallersAddress(callers_address: Ptr, callers_caller: Ptr) {
    let callers_address = nt_types::wide(callers_address);
    let callers_caller = nt_types::wide(callers_caller);
    let mut c = Context::default();
    ptr::capture_context(&mut c);
    let mut found = [0u64; 2];
    let mut n = 0;
    walk_frames(&mut c, 1, &mut |pc| {
        found[n] = pc;
        n += 1;
        n < 2
    });
    write_u64(callers_address, found[0]);
    write_u64(callers_caller, found[1]);
}

/// `TEB.ActiveFrame`, the head of the thread's `TEB_ACTIVE_FRAME` list.
fn active_frame() -> GuestPtr<nt_types::Ptr> {
    field!(ptr::this_teb(), Teb.active_frame)
}

/// `PTEB_ACTIVE_FRAME RtlGetFrame(VOID)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlGetFrame() -> u64 {
    nt_types::wide(active_frame().read())
}

/// `VOID RtlPushFrame(PTEB_ACTIVE_FRAME Frame)`: the frame's `Previous`
/// takes the head, then the head the frame; nothing else in it is written.
#[unsafe(no_mangle)]
pub extern "system" fn RtlPushFrame(frame: Ptr) {
    let frame = nt_types::wide(frame);
    field!(GuestPtr::<TebActiveFrame>::new(frame), TebActiveFrame.previous).write(nt_types::narrow(RtlGetFrame()));
    active_frame().write(nt_types::narrow(frame));
}

/// `VOID RtlPopFrame(PTEB_ACTIVE_FRAME Frame)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlPopFrame(frame: Ptr) {
    let frame = nt_types::wide(frame);
    active_frame().write(nt_types::narrow(nt_types::wide(
        field!(GuestPtr::<TebActiveFrame>::new(frame), TebActiveFrame.previous).read(),
    )));
}
