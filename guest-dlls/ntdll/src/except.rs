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
//!   runtime's loader keeps (D77), then the dynamic tables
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

use core::cell::Cell;
use core::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use nt_types::layout::{
    GUEST_END, GUEST_START, context as cx, dispatcher_context as dcx, disposition as disp, exception_record as er,
    inverted_function_table as ift, jump_buffer as jb, teb,
};
use nt_types::sync::thread as th;
use nt_types::{Handle, NtStatus};
use rtl::except::{Dispatched, DispatcherContext, Env, HandlerCall, Lookup, ScopeEnv};
use rtl::unwind::{self, Context, Error, Memory, RuntimeFunction, UNW_FLAG_NHANDLER};

use crate::heap::HeapBlock;
use crate::ptr::{self, addr_of, read_u32, read_u64, write_u32, write_u64};
use crate::{functable, stubs, sync};

// ------------------------------------------------------------ assembly

#[cfg(windows)]
core::arch::global_asm!(
    r#"
    .text

    // KiUserExceptionDispatcher: RSP points at the exception frame the
    // runtime wrote (CONTEXT at 0, EXCEPTION_RECORD at 0x4F0, the machine
    // frame at 0x590). The CONTEXT's home slots are the shadow space.
    .globl KiUserExceptionDispatcher
    .def KiUserExceptionDispatcher; .scl 2; .type 32; .endef
    .p2align 4
KiUserExceptionDispatcher:
    .seh_proc KiUserExceptionDispatcher
    .seh_pushframe
    .seh_stackalloc 0x590
    .seh_endprologue
    cld
    lea rcx, [rsp + 0x4F0]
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
    mov [rcx + 0x78], rax
    mov [rcx + 0x80], rcx
    mov [rcx + 0x88], rdx
    mov [rcx + 0x90], rbx
    mov [rcx + 0xA0], rbp
    mov [rcx + 0xA8], rsi
    mov [rcx + 0xB0], rdi
    mov [rcx + 0xB8], r8
    mov [rcx + 0xC0], r9
    mov [rcx + 0xC8], r10
    mov [rcx + 0xD0], r11
    mov [rcx + 0xD8], r12
    mov [rcx + 0xE0], r13
    mov [rcx + 0xE8], r14
    mov [rcx + 0xF0], r15
    mov word ptr [rcx + 0x38], cs
    mov word ptr [rcx + 0x3A], ds
    mov word ptr [rcx + 0x3C], es
    mov word ptr [rcx + 0x3E], fs
    mov word ptr [rcx + 0x40], gs
    mov word ptr [rcx + 0x42], ss
    fxsave [rcx + 0x100]
    stmxcsr [rcx + 0x34]
    mov rax, [rsp]
    mov [rcx + 0x44], eax
    lea rax, [rsp + 16]
    mov [rcx + 0x98], rax
    mov rax, [rsp + 8]
    mov [rcx + 0xF8], rax
    mov dword ptr [rcx + 0x30], 0x10000F
    mov rax, [rcx + 0x78]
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
    // below the target RSP. The caller sanitized RFLAGS and MXCSR.
    .globl minwine_load_context
    .def minwine_load_context; .scl 2; .type 32; .endef
    .p2align 4
minwine_load_context:
    fxrstor [rcx + 0x100]
    push 0x2B
    push qword ptr [rcx + 0x98]
    mov eax, dword ptr [rcx + 0x44]
    push rax
    push 0x33
    push qword ptr [rcx + 0xF8]
    mov rax, [rcx + 0x78]
    mov rdx, [rcx + 0x88]
    mov rbx, [rcx + 0x90]
    mov rbp, [rcx + 0xA0]
    mov rsi, [rcx + 0xA8]
    mov rdi, [rcx + 0xB0]
    mov r8, [rcx + 0xB8]
    mov r9, [rcx + 0xC0]
    mov r10, [rcx + 0xC8]
    mov r11, [rcx + 0xD0]
    mov r12, [rcx + 0xD8]
    mov r13, [rcx + 0xE0]
    mov r14, [rcx + 0xE8]
    mov r15, [rcx + 0xF0]
    mov rcx, [rcx + 0x80]
    iretq

    // RtlpExecuteHandlerForException(record, frame, context, dispatcher,
    // handler): the dispatcher context is kept at the establisher frame +
    // 0x30, where the frame's own handler finds it on a nested exception.
    .globl minwine_execute_handler_for_exception
    .def minwine_execute_handler_for_exception; .scl 2; .type 32; .endef
    .p2align 4
minwine_execute_handler_for_exception:
    .seh_proc minwine_execute_handler_for_exception
    .seh_handler {nested}, @except
    sub rsp, 0x38
    .seh_stackalloc 0x38
    .seh_endprologue
    mov [rsp + 0x30], r9
    call qword ptr [rsp + 0x60]
    nop
    add rsp, 0x38
    ret
    .seh_endproc

    // RtlpExecuteHandlerForUnwind: the same, marking a collided unwind.
    .globl minwine_execute_handler_for_unwind
    .def minwine_execute_handler_for_unwind; .scl 2; .type 32; .endef
    .p2align 4
minwine_execute_handler_for_unwind:
    .seh_proc minwine_execute_handler_for_unwind
    .seh_handler {collided}, @unwind
    sub rsp, 0x38
    .seh_stackalloc 0x38
    .seh_endprologue
    mov [rsp + 0x30], r9
    call qword ptr [rsp + 0x60]
    nop
    add rsp, 0x38
    ret
    .seh_endproc

    // int _setjmp(jmp_buf, void *frame), _setjmpex: fill the _JUMP_BUFFER
    // (D80).
    .globl _setjmp
    .def _setjmp; .scl 2; .type 32; .endef
    .p2align 4
_setjmp:
    mov [rcx + 0x00], rdx
    mov [rcx + 0x08], rbx
    lea rax, [rsp + 8]
    mov [rcx + 0x10], rax
    mov [rcx + 0x18], rbp
    mov [rcx + 0x20], rsi
    mov [rcx + 0x28], rdi
    mov [rcx + 0x30], r12
    mov [rcx + 0x38], r13
    mov [rcx + 0x40], r14
    mov [rcx + 0x48], r15
    mov rax, [rsp]
    mov [rcx + 0x50], rax
    stmxcsr [rcx + 0x58]
    fnstcw [rcx + 0x5C]
    mov word ptr [rcx + 0x5E], 0
    movdqu [rcx + 0x60], xmm6
    movdqu [rcx + 0x70], xmm7
    movdqu [rcx + 0x80], xmm8
    movdqu [rcx + 0x90], xmm9
    movdqu [rcx + 0xA0], xmm10
    movdqu [rcx + 0xB0], xmm11
    movdqu [rcx + 0xC0], xmm12
    movdqu [rcx + 0xD0], xmm13
    movdqu [rcx + 0xE0], xmm14
    movdqu [rcx + 0xF0], xmm15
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

    // minwine_consolidate(const CONTEXT *target, EXCEPTION_RECORD *record,
    // callback): RtlRestoreContext's call of a STATUS_UNWIND_CONSOLIDATE
    // callback (D168). The target CONTEXT is copied to [rsp + 0x20] and a
    // machine frame (its RIP and RSP) is written at [rsp + 0x4F8]. The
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
    sub rsp, 0x4F8
    .seh_stackalloc 0x4F8
    .seh_savereg rbx, 0x20 + 0x90
    .seh_savereg rbp, 0x20 + 0xA0
    .seh_savereg rsi, 0x20 + 0xA8
    .seh_savereg rdi, 0x20 + 0xB0
    .seh_savereg r12, 0x20 + 0xD8
    .seh_savereg r13, 0x20 + 0xE0
    .seh_savereg r14, 0x20 + 0xE8
    .seh_savereg r15, 0x20 + 0xF0
    .seh_savexmm xmm6, 0x20 + 0x200
    .seh_savexmm xmm7, 0x20 + 0x210
    .seh_savexmm xmm8, 0x20 + 0x220
    .seh_savexmm xmm9, 0x20 + 0x230
    .seh_savexmm xmm10, 0x20 + 0x240
    .seh_savexmm xmm11, 0x20 + 0x250
    .seh_savexmm xmm12, 0x20 + 0x260
    .seh_savexmm xmm13, 0x20 + 0x270
    .seh_savexmm xmm14, 0x20 + 0x280
    .seh_savexmm xmm15, 0x20 + 0x290
    .seh_endprologue
    mov r10, rdx
    mov r11, r8
    mov rsi, rcx
    lea rdi, [rsp + 0x20]
    mov ecx, 0x4D0 / 8
    rep movsq
    mov rax, [rsp + 0x20 + 0xF8]
    mov [rsp + 0x4F8], rax
    mov rax, [rsp + 0x20 + 0x98]
    mov [rsp + 0x4F8 + 0x18], rax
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
"#,
    dispatch = sym ki_user_exception_dispatcher,
    nested = sym nested_exception_handler,
    collided = sym collided_unwind_handler,
    copy_handler = sym copy_mapped_handler,
);

// ------------------------------------------------------------ the inverted table

/// `KiUserInvertedFunctionTable` (D77): the runtime writes it, the lookup
/// reads it without a lock, retrying while the epoch is odd or changes.
#[repr(C, align(8))]
pub struct InvertedFunctionTable([AtomicU32; ift::SIZE / 4]);

#[allow(non_upper_case_globals)]
#[unsafe(no_mangle)]
pub static KiUserInvertedFunctionTable: InvertedFunctionTable =
    InvertedFunctionTable([const { AtomicU32::new(0) }; ift::SIZE / 4]);

fn inverted_table() -> u64 {
    &KiUserInvertedFunctionTable as *const InvertedFunctionTable as u64
}

/// Our own memory (the inverted table, structures ntdll built): read
/// without checks.
pub(crate) struct Raw;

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
struct ImageMem(u64, u64);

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
pub(crate) fn image_of(pc: u64) -> Option<(u64, u64)> {
    let e = unwind::lookup_image(&Raw, inverted_table(), pc).ok()??;
    Some((e.image_base, e.size_of_image as u64))
}

/// Where `pc` lies: a function of an image or of a dynamic table, a leaf,
/// or host code (above the guest range). A PC below the guest range is a
/// leaf: a guest call or jump through a NULL or small pointer took it
/// there (M9 Task 41, native run r1 of m9_delayload_probe), and Windows
/// unwinds it by the return address at RSP.
pub(crate) fn lookup(pc: u64) -> Lookup {
    if pc < GUEST_START {
        return Lookup::Leaf;
    }
    if pc >= GUEST_END {
        return Lookup::Outside;
    }
    if let Ok(Some(img)) = unwind::lookup_image(&Raw, inverted_table(), pc) {
        let mem = ImageMem(img.image_base, img.size_of_image as u64);
        let count = img.size_of_table / RuntimeFunction::SIZE as u32;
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
pub(crate) struct Walk {
    stack: (u64, u64),
    /// The record, context and dispatcher context the walk was given:
    /// (address, size).
    trusted: [(u64, u64); 3],
    /// The last image a read hit.
    image: Cell<(u64, u64)>,
}

impl Walk {
    pub(crate) fn new(record: u64, context: u64) -> Walk {
        let t = ptr::teb();
        let stack = (read_u64(t + teb::STACK_LIMIT as u64), read_u64(t + teb::STACK_BASE as u64));
        let sized = |a: u64, n: usize| if a == 0 { (0, 0) } else { (a, n as u64) };
        Walk { stack, trusted: [sized(record, er::SIZE), sized(context, cx::SIZE), (0, 0)], image: Cell::new((0, 0)) }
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
#[cfg_attr(not(windows), allow(dead_code))] // called from the assembly, which is Windows-only
extern "system" fn nested_exception_handler(record: u64, frame: u64, _context: u64, dc: u64) -> u32 {
    if read_u32(record + er::FLAGS as u64) & er::UNWIND != 0 {
        return disp::CONTINUE_SEARCH;
    }
    let original = read_u64(frame + 0x30);
    let establisher = read_u64(original + dcx::ESTABLISHER_FRAME as u64);
    write_u64(dc + dcx::ESTABLISHER_FRAME as u64, establisher);
    disp::NESTED_EXCEPTION
}

/// The handler of `RtlpExecuteHandlerForUnwind`'s frame: an unwind that
/// passes it collided with the unwind that called the handler. The new
/// unwind takes over the old one's dispatcher context, all but `TargetIp`.
#[cfg_attr(not(windows), allow(dead_code))] // called from the assembly, which is Windows-only
extern "system" fn collided_unwind_handler(record: u64, frame: u64, _context: u64, dc: u64) -> u32 {
    if read_u32(record + er::FLAGS as u64) & er::UNWIND == 0 {
        return disp::CONTINUE_SEARCH;
    }
    let original = read_u64(frame + 0x30);
    ptr::copy(dc, original, dcx::TARGET_IP as u64);
    let rest = (dcx::TARGET_IP + 8) as u64;
    ptr::copy(dc + rest, original + rest, dcx::SIZE as u64 - rest);
    disp::COLLIDED_UNWIND
}

// ------------------------------------------------------------ dispatch

/// `RtlDispatchException`: the vectored handlers, then the frames, then
/// the vectored continue handlers. True if the exception's context is to
/// be resumed.
pub(crate) fn dispatch_exception(record: u64, context: u64) -> bool {
    if call_vectored(&VECTORED[0], record, context) {
        call_vectored(&VECTORED[1], record, context);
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
fn raise_nested(status: NtStatus, record: u64) -> ! {
    let mut r = [0u64; er::SIZE / 8];
    r[0] = status.to_raw() as u64 | (er::NONCONTINUABLE as u64) << 32;
    r[er::RECORD / 8] = record;
    RtlRaiseException(addr_of(&mut r));
    second_chance(addr_of(&mut r))
}

#[cfg_attr(not(windows), allow(dead_code))] // called from the assembly, which is Windows-only
extern "system" fn ki_user_exception_dispatcher(record: u64, context: u64) -> ! {
    if dispatch_exception(record, context) {
        RtlRestoreContext(context, 0)
    }
    second_chance(record)
}

/// Nothing handled the exception: log it and end the process with its
/// code (D78, D79).
fn second_chance(record: u64) -> ! {
    let code = read_u32(record + er::CODE as u64);
    log_unhandled(record);
    stubs::NtTerminateProcess(Handle::CURRENT_PROCESS.0, code);
    guest_common::rt::fail_fast(NtStatus::INTERNAL_ERROR)
}

/// `unhandled exception 0x<code> at 0x<address>`, through `MinwineLog`.
pub(crate) fn log_unhandled(record: u64) {
    let mut line = [0u8; 64];
    let mut n = 0;
    let mut text = |line: &mut [u8; 64], t: &[u8]| {
        line[n..n + t.len()].copy_from_slice(t);
        n += t.len();
    };
    text(&mut line, b"unhandled exception ");
    let mut hex = [0u8; 18];
    text(&mut line, format_hex(&mut hex, read_u32(record + er::CODE as u64) as u64, 8));
    text(&mut line, b" at ");
    text(&mut line, format_hex(&mut hex, read_u64(record + er::ADDRESS as u64), 1));
    stubs::minwine_log(&line[..n]);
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
#[unsafe(no_mangle)]
pub extern "system" fn NtRaiseException(record: u64, context: u64, first_chance: u8) -> u32 {
    if first_chance != 0 && dispatch_exception(record, context) {
        RtlRestoreContext(context, 0)
    }
    second_chance(record)
}

/// Unwind `c` from the function it is in to that function's caller.
fn unwind_to_caller(c: &mut Context) -> bool {
    match lookup(c.rip()) {
        Lookup::Function { image_base, entry, .. } => {
            let walk = Walk::new(0, 0);
            unwind::virtual_unwind(&walk, UNW_FLAG_NHANDLER, image_base, c.rip(), entry, c, None).is_ok()
        }
        _ => false,
    }
}

/// `VOID RtlRaiseException(PEXCEPTION_RECORD ExceptionRecord)`: dispatch
/// with the caller's context; the exception's address is the return
/// address. Returns if a handler continues execution.
#[unsafe(no_mangle)]
#[inline(never)]
pub extern "system" fn RtlRaiseException(record: u64) {
    let mut c = Context::default();
    ptr::capture_context(&mut c);
    if !unwind_to_caller(&mut c) {
        second_chance(record);
    }
    write_u64(record + er::ADDRESS as u64, c.rip());
    let context = addr_of(&mut c);
    if dispatch_exception(record, context) {
        RtlRestoreContext(context, 0)
    }
    second_chance(record)
}

/// `VOID RtlRaiseStatus(NTSTATUS Status)`: a noncontinuable exception.
#[unsafe(no_mangle)]
pub extern "system" fn RtlRaiseStatus(status: u32) {
    let mut r = [0u64; er::SIZE / 8];
    r[0] = status as u64 | (er::NONCONTINUABLE as u64) << 32;
    RtlRaiseException(addr_of(&mut r));
}

/// `VOID RtlRaiseNoncontinuableException(PEXCEPTION_RECORD ExceptionRecord, PCONTEXT Context)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlRaiseNoncontinuableException(record: u64, context: u64) {
    let flags = read_u32(record + er::FLAGS as u64);
    write_u32(record + er::FLAGS as u64, flags | er::NONCONTINUABLE);
    NtRaiseException(record, context, 1);
}

/// `NTSTATUS KiRaiseUserExceptionDispatcher(VOID)`: raise
/// `TEB.ExceptionCode`, as the kernel asks for an invalid handle closed
/// under a debugger.
#[unsafe(no_mangle)]
pub extern "system" fn KiRaiseUserExceptionDispatcher() -> u32 {
    let code = ptr::teb_read_u32(teb::EXCEPTION_CODE);
    let mut r = [0u64; er::SIZE / 8];
    r[0] = code as u64;
    RtlRaiseException(addr_of(&mut r));
    code
}

// ------------------------------------------------------------ continuing

/// EFLAGS bits a context may set: the arithmetic flags, TF, DF, AC, ID;
/// IF and bit 1 are always set.
const EFLAGS_USER: u32 = 0x0024_0DD5 | 0x100;
const EFLAGS_FIXED: u32 = 0x202;

/// Load `c`, after filling in the floating-point state if its flags lack
/// it and sanitizing what `iretq` and `fxrstor` would refuse.
fn restore(c: &mut Context) -> ! {
    if c.flags() & cx::FLOATING_POINT != cx::FLOATING_POINT {
        let mut now = Context::default();
        ptr::capture_context(&mut now);
        c.bytes[cx::FLT_SAVE..cx::VECTOR_REGISTER].copy_from_slice(&now.bytes[cx::FLT_SAVE..cx::VECTOR_REGISTER]);
        c.set_u32_at(cx::MX_CSR, now.u32_at(cx::MX_CSR));
    }
    let eflags = c.u32_at(cx::EFLAGS) & EFLAGS_USER | EFLAGS_FIXED;
    c.set_u32_at(cx::EFLAGS, eflags);
    let mxcsr = c.u32_at(cx::MX_CSR) & 0xFFFF;
    c.set_u32_at(cx::MX_CSR, mxcsr);
    c.set_u32_at(cx::FLT_SAVE + nt_types::layout::xmm_save_area::MX_CSR, mxcsr);
    ptr::load_context(c)
}

/// The registers of a `_JUMP_BUFFER` (D80), into `c`.
fn apply_jump_buffer(c: &mut Context, buf: u64) {
    use unwind::RSP;
    let regs = [(3, jb::RBX), (RSP, jb::RSP), (5, jb::RBP), (6, jb::RSI), (7, jb::RDI)];
    for (reg, off) in regs.into_iter().chain((12..16).map(|r| (r, jb::R12 + 8 * (r - 12)))) {
        c.set_reg(reg, read_u64(buf + off as u64));
    }
    c.set_rip(read_u64(buf + jb::RIP as u64));
    c.set_u32_at(cx::MX_CSR, read_u32(buf + jb::MX_CSR as u64));
    c.set_u16_at(cx::FLT_SAVE, ptr::read_u16(buf + jb::FP_CSR as u64));
    for n in 6..16 {
        let at = buf + (jb::XMM6 + 16 * (n - 6)) as u64;
        c.set_xmm(n, read_u64(at) as u128 | (read_u64(at + 8) as u128) << 64);
    }
}

/// `VOID RtlRestoreContext(PCONTEXT ContextRecord, PEXCEPTION_RECORD ExceptionRecord)`:
/// continue at the context. A `STATUS_LONGJUMP` record takes the
/// registers from its jump buffer; a `STATUS_UNWIND_CONSOLIDATE` record's
/// callback returns where to continue. The callback runs in
/// `minwine_consolidate`'s frame, whose unwind information leads to the
/// target context (D168).
#[unsafe(no_mangle)]
pub extern "system" fn RtlRestoreContext(context: u64, record: u64) -> ! {
    let mut c = ptr::read_context(context);
    if record != 0 && read_u32(record + er::NUMBER_PARAMETERS as u64) >= 1 {
        let code = read_u32(record + er::CODE as u64);
        let info = read_u64(record + er::INFORMATION as u64);
        if code == NtStatus::LONGJUMP.to_raw() {
            apply_jump_buffer(&mut c, info);
        } else if code == NtStatus::UNWIND_CONSOLIDATE.to_raw() {
            // In a frame that unwinds to the target (D168), not directly.
            let rip = ptr::consolidate(&c, record, info);
            c.set_rip(rip);
        }
    }
    restore(&mut c)
}

/// `NTSTATUS NtContinue(PCONTEXT ContextRecord, BOOLEAN TestAlert)`: there
/// are no APCs, so the alert does nothing (D74, D78).
#[unsafe(no_mangle)]
pub extern "system" fn NtContinue(context: u64, _test_alert: u8) -> u32 {
    RtlRestoreContext(context, 0)
}

/// `NTSTATUS NtContinueEx(PCONTEXT ContextRecord, PVOID ContinueArgument)`
#[unsafe(no_mangle)]
pub extern "system" fn NtContinueEx(context: u64, _argument: u64) -> u32 {
    RtlRestoreContext(context, 0)
}

// ------------------------------------------------------------ unwinding

/// `VOID RtlUnwindEx(PVOID TargetFrame, PVOID TargetIp, PEXCEPTION_RECORD ExceptionRecord,
/// PVOID ReturnValue, PCONTEXT ContextRecord, PUNWIND_HISTORY_TABLE HistoryTable)`:
/// run the unwind handlers of every frame up to `TargetFrame`, then
/// continue there at `TargetIp` with RAX = `ReturnValue`. The walk starts
/// at this function's own frame; `ContextRecord` is not needed as scratch.
#[unsafe(no_mangle)]
#[inline(never)]
pub extern "system" fn RtlUnwindEx(frame: u64, target_ip: u64, record: u64, retval: u64, _context: u64, _history: u64) {
    let mut c = Context::default();
    ptr::capture_context(&mut c);
    let mut local = [0u64; er::SIZE / 8];
    let record = if record != 0 {
        record
    } else {
        local[0] = NtStatus::UNWIND.to_raw() as u64;
        local[er::ADDRESS / 8] = c.rip();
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
#[unsafe(no_mangle)]
pub extern "system" fn RtlUnwind(frame: u64, target_ip: u64, record: u64, retval: u64) {
    RtlUnwindEx(frame, target_ip, record, retval, 0, 0);
}

/// `VOID _local_unwind(PVOID TargetFrame, PVOID TargetIp)`
#[unsafe(no_mangle)]
pub extern "system" fn _local_unwind(frame: u64, target_ip: u64) {
    RtlUnwindEx(frame, target_ip, 0, 0, 0, 0);
}

/// `void longjmp(jmp_buf env, int value)`: unwind to the `_setjmp` caller's
/// frame through every `__finally` in between, or with a `Frame` of zero
/// restore the buffer directly (D80). A value of 0 returns 1.
#[unsafe(no_mangle)]
pub extern "system" fn longjmp(buf: u64, value: i32) -> ! {
    let value = if value == 0 { 1 } else { value } as u32 as u64;
    let mut r = [0u64; er::SIZE / 8];
    r[0] = NtStatus::LONGJUMP.to_raw() as u64;
    r[er::NUMBER_PARAMETERS / 8] = 1;
    r[er::INFORMATION / 8] = buf;
    let frame = read_u64(buf + jb::FRAME as u64);
    if frame != 0 {
        RtlUnwindEx(frame, read_u64(buf + jb::RIP as u64), addr_of(&mut r), value, 0, 0);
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
#[unsafe(no_mangle)]
pub extern "system" fn RtlGuardCheckLongJumpTarget(_pc: u64, _fast_fail: u32, is_target: u64) -> u32 {
    if is_target != 0 {
        write_u32(is_target, 1);
    }
    NtStatus::SUCCESS.to_raw()
}

// ------------------------------------------------------------ lookup and virtual unwind

/// `PRUNTIME_FUNCTION RtlLookupFunctionEntry(DWORD64 ControlPc, PDWORD64 ImageBase,
/// PUNWIND_HISTORY_TABLE HistoryTable)`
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
#[unsafe(no_mangle)]
pub extern "system" fn RtlLookupFunctionTable(pc: u64, image_base: u64, length: u64) -> u64 {
    let found = unwind::lookup_image(&Raw, inverted_table(), pc).ok().flatten();
    let (base, table, size) = found.map_or((0, 0, 0), |e| (e.image_base, e.function_table, e.size_of_table));
    write_u64(image_base, base);
    write_u32(length, size);
    table
}

/// `PVOID RtlPcToFileHeader(PVOID PcValue, PVOID *BaseOfImage)`: through
/// the inverted table, without the loader lock (D77).
#[unsafe(no_mangle)]
pub extern "system" fn RtlPcToFileHeader(pc: u64, base: u64) -> u64 {
    let b = image_of(pc).map_or(0, |i| i.0);
    write_u64(base, b);
    b
}

/// The common part of `RtlVirtualUnwind` and `RtlVirtualUnwind2`.
fn virtual_unwind(
    handler_type: u32,
    image_base: u64,
    pc: u64,
    entry: u64,
    context: u64,
    pointers: u64,
) -> Result<unwind::Unwound, Error> {
    let walk = Walk::new(0, context);
    let f = RuntimeFunction::read(&walk, entry).or_else(|_| RuntimeFunction::read(&Raw, entry))?;
    let mut c = ptr::read_context(context);
    let mut p = unwind::Pointers::default();
    let u = unwind::virtual_unwind(&walk, handler_type, image_base, pc, f, &mut c, Some(&mut p))?;
    ptr::write_context(context, &c);
    if pointers != 0 {
        // KNONVOLATILE_CONTEXT_POINTERS: FloatingContext[16], then
        // IntegerContext[16]; only the registers found are written.
        for n in 0..16 {
            if p.xmm[n] != 0 {
                write_u64(pointers + 8 * n as u64, p.xmm[n]);
            }
            if p.int[n] != 0 {
                write_u64(pointers + 0x80 + 8 * n as u64, p.int[n]);
            }
        }
    }
    Ok(u)
}

/// `PEXCEPTION_ROUTINE RtlVirtualUnwind(ULONG HandlerType, ULONG64 ImageBase, ULONG64 ControlPc,
/// PRUNTIME_FUNCTION FunctionEntry, PCONTEXT ContextRecord, PVOID *HandlerData,
/// PULONG64 EstablisherFrame, PKNONVOLATILE_CONTEXT_POINTERS ContextPointers)`:
/// a bad table returns NULL and leaves the context alone.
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

struct Scopes(Walk);

impl Memory for Scopes {
    fn read(&self, addr: u64, buf: &mut [u8]) -> bool {
        self.0.read(addr, buf)
    }

    fn write(&mut self, addr: u64, buf: &[u8]) -> bool {
        self.0.write(addr, buf)
    }
}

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
#[unsafe(no_mangle)]
pub extern "system" fn __C_specific_handler(record: u64, frame: u64, context: u64, dc: u64) -> u32 {
    let mut s = Scopes(Walk::new(record, context));
    s.0.trusted[2] = (dc, dcx::SIZE as u64);
    rtl::except::c_specific_handler(&mut s, record, frame, context, dc)
}

/// The handler of `RtlCopyMappedMemory`'s frame: an access violation in
/// the copy returns its code.
#[cfg_attr(not(windows), allow(dead_code))] // called from the assembly, which is Windows-only
extern "system" fn copy_mapped_handler(record: u64, frame: u64, context: u64, _dc: u64) -> u32 {
    let code = read_u32(record + er::CODE as u64);
    if read_u32(record + er::FLAGS as u64) & er::UNWIND != 0
        || (code != NtStatus::ACCESS_VIOLATION.to_raw() && code != NtStatus::IN_PAGE_ERROR.to_raw())
    {
        return disp::CONTINUE_SEARCH;
    }
    RtlUnwindEx(frame, ptr::copy_mapped_done(), record, code as u64, context, 0);
    disp::CONTINUE_SEARCH
}

// ------------------------------------------------------------ unhandled exceptions

static UNHANDLED_FILTER: AtomicU64 = AtomicU64::new(0);

/// `VOID RtlSetUnhandledExceptionFilter(PRTL_UNHANDLED_EXCEPTION_FILTER UnhandledExceptionFilter)`:
/// the filter of every thread's outermost `__except` (D79); kernelbase
/// sets `UnhandledExceptionFilter`.
#[unsafe(no_mangle)]
pub extern "system" fn RtlSetUnhandledExceptionFilter(filter: u64) {
    UNHANDLED_FILTER.store(crate::process::RtlEncodePointer(filter), Ordering::Release);
}

/// `LONG RtlUnhandledExceptionFilter(PEXCEPTION_POINTERS ExceptionPointers)`:
/// with no debugger, `EXCEPTION_CONTINUE_SEARCH`.
#[unsafe(no_mangle)]
pub extern "system" fn RtlUnhandledExceptionFilter(_pointers: u64) -> i32 {
    disp::FILTER_CONTINUE_SEARCH
}

/// `LONG RtlUnhandledExceptionFilter2(PEXCEPTION_POINTERS ExceptionPointers, ULONG Flags)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlUnhandledExceptionFilter2(_pointers: u64, _flags: u32) -> i32 {
    disp::FILTER_CONTINUE_SEARCH
}

/// The handler of `RtlUserThreadStart`'s frame (D79): the registered
/// filter may continue execution; otherwise the exception is logged and
/// the process ends with its code, from the search phase: nothing is
/// unwound, so no `__finally` block runs, and there is no
/// `DLL_PROCESS_DETACH` (D84).
#[cfg_attr(not(windows), allow(dead_code))] // called from the assembly, which is Windows-only
pub(crate) extern "system" fn thread_start_handler(record: u64, _frame: u64, context: u64, _dc: u64) -> u32 {
    if read_u32(record + er::FLAGS as u64) & er::UNWIND != 0 {
        return disp::CONTINUE_SEARCH;
    }
    // Never set reads as 0, which is not an encoded NULL.
    let encoded = UNHANDLED_FILTER.load(Ordering::Acquire);
    let filter = if encoded == 0 { 0 } else { crate::process::RtlDecodePointer(encoded) };
    if filter != 0 {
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
    log_unhandled(record);
    stubs::NtTerminateProcess(Handle::CURRENT_PROCESS.0, read_u32(record + er::CODE as u64));
    guest_common::rt::fail_fast(NtStatus::INTERNAL_ERROR)
}

// ------------------------------------------------------------ vectored handlers

/// Most vectored handlers per list (plan §8: bounded); more fail.
const MAX_VECTORED: usize = 64;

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
    let Some(block) = HeapBlock::new(16) else { return 0 };
    let entry = block.addr();
    write_u64(entry, crate::process::RtlEncodePointer(handler));
    write_u64(entry + 8, list as u64);
    sync::RtlAcquireSRWLockExclusive(l.lock.as_ptr() as u64);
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
    sync::RtlReleaseSRWLockExclusive(l.lock.as_ptr() as u64);
    if !added {
        return 0;
    }
    // The list's, and the program's handle, until `remove_vectored`.
    block.into_raw()
}

fn remove_vectored(list: usize, handle: u64) -> u32 {
    let l = &VECTORED[list];
    sync::RtlAcquireSRWLockExclusive(l.lock.as_ptr() as u64);
    let n = l.count.load(Ordering::Relaxed) as usize;
    let found = (0..n).find(|&i| l.entries[i].load(Ordering::Relaxed) == handle);
    if let Some(i) = found {
        for k in i..n - 1 {
            l.entries[k].store(l.entries[k + 1].load(Ordering::Relaxed), Ordering::Relaxed);
        }
        l.count.store(n as u64 - 1, Ordering::Relaxed);
    }
    sync::RtlReleaseSRWLockExclusive(l.lock.as_ptr() as u64);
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
    sync::RtlAcquireSRWLockShared(l.lock.as_ptr() as u64);
    let n = l.count.load(Ordering::Relaxed) as usize;
    for (h, e) in handlers.iter_mut().zip(&l.entries[..n]) {
        *h = crate::process::RtlDecodePointer(read_u64(e.load(Ordering::Relaxed)));
    }
    sync::RtlReleaseSRWLockShared(l.lock.as_ptr() as u64);
    let mut pointers = [record, context];
    let p = addr_of(&mut pointers);
    handlers[..n].iter().any(|&h| ptr::call1(h, p) as i32 == disp::FILTER_CONTINUE_EXECUTION)
}

/// `PVOID RtlAddVectoredExceptionHandler(ULONG First, PVECTORED_EXCEPTION_HANDLER Handler)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlAddVectoredExceptionHandler(first: u32, handler: u64) -> u64 {
    add_vectored(0, first, handler)
}

/// `ULONG RtlRemoveVectoredExceptionHandler(PVOID Handle)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlRemoveVectoredExceptionHandler(handle: u64) -> u32 {
    remove_vectored(0, handle)
}

/// `PVOID RtlAddVectoredContinueHandler(ULONG First, PVECTORED_EXCEPTION_HANDLER Handler)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlAddVectoredContinueHandler(first: u32, handler: u64) -> u64 {
    add_vectored(1, first, handler)
}

/// `ULONG RtlRemoveVectoredContinueHandler(PVOID Handle)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlRemoveVectoredContinueHandler(handle: u64) -> u32 {
    remove_vectored(1, handle)
}

// ------------------------------------------------------------ thread contexts

/// Is `thread` the calling thread (D78)? `Err` is the status of a bad
/// handle.
fn is_current_thread(thread: u64) -> Result<bool, u32> {
    if thread == Handle::CURRENT_THREAD.0 {
        return Ok(true);
    }
    let mut info = [0u64; th::basic_information::SIZE / 8];
    let s = stubs::NtQueryInformationThread(
        thread,
        th::BASIC_INFORMATION,
        addr_of(&mut info),
        th::basic_information::SIZE as u32,
        0,
    );
    if s != 0 {
        return Err(s);
    }
    let me = ptr::read_u64(ptr::teb() + teb::CLIENT_ID_THREAD as u64);
    Ok(info[(th::basic_information::CLIENT_ID + 8) / 8] == me)
}

/// The parts of a `CONTEXT` each `CONTEXT_*` flag selects: (flag, ranges).
const PARTS: [(u32, &[(usize, usize)]); 5] = [
    (cx::CONTROL, &[(cx::SEG_CS, 2), (cx::SEG_SS, 2), (cx::EFLAGS, 4), (cx::RSP, 8), (cx::RIP, 8)]),
    (cx::INTEGER, &[(cx::RAX, cx::RSP - cx::RAX), (cx::RBP, cx::RIP - cx::RBP)]),
    (cx::SEGMENTS, &[(cx::SEG_DS, 8)]),
    (cx::FLOATING_POINT, &[(cx::MX_CSR, 4), (cx::FLT_SAVE, cx::VECTOR_REGISTER - cx::FLT_SAVE)]),
    (cx::DEBUG_REGISTERS, &[(cx::DR0, cx::DR7 + 8 - cx::DR0)]),
];

/// Copy the parts `flags` selects from `src` to `dst`.
pub(crate) fn copy_parts(dst: &mut Context, src: &Context, flags: u32) {
    for (flag, ranges) in PARTS {
        if flags & flag == flag {
            for &(at, n) in ranges {
                dst.bytes[at..at + n].copy_from_slice(&src.bytes[at..at + n]);
            }
        }
    }
}

/// `NTSTATUS NtGetContextThread(HANDLE ThreadHandle, PCONTEXT ThreadContext)`:
/// the calling thread's registers as of the return, the parts
/// `ContextFlags` asks for; debug registers read as zero.
#[unsafe(no_mangle)]
#[inline(never)]
pub extern "system" fn NtGetContextThread(thread: u64, context: u64) -> u32 {
    match is_current_thread(thread) {
        Ok(true) => {}
        Ok(false) => return NtStatus::NOT_IMPLEMENTED.to_raw(),
        Err(s) => return s,
    }
    let mut now = Context::default();
    ptr::capture_context(&mut now);
    if !unwind_to_caller(&mut now) {
        return NtStatus::INTERNAL_ERROR.to_raw();
    }
    now.set_reg(unwind::RAX, 0);
    let flags = read_u32(context + cx::CONTEXT_FLAGS as u64);
    let mut out = ptr::read_context(context);
    copy_parts(&mut out, &now, flags);
    ptr::write_context(context, &out);
    NtStatus::SUCCESS.to_raw()
}

/// `NTSTATUS NtSetContextThread(HANDLE ThreadHandle, PCONTEXT ThreadContext)`:
/// for the calling thread, continue with the parts `ContextFlags` gives
/// and the rest as of the return; a nonzero debug register is
/// `STATUS_NOT_SUPPORTED`.
#[unsafe(no_mangle)]
#[inline(never)]
pub extern "system" fn NtSetContextThread(thread: u64, context: u64) -> u32 {
    match is_current_thread(thread) {
        Ok(true) => {}
        Ok(false) => return NtStatus::NOT_IMPLEMENTED.to_raw(),
        Err(s) => return s,
    }
    let given = ptr::read_context(context);
    let flags = given.flags();
    if flags & cx::DEBUG_REGISTERS == cx::DEBUG_REGISTERS && given.bytes[cx::DR0..cx::DR7 + 8].iter().any(|&b| b != 0) {
        return NtStatus::NOT_SUPPORTED.to_raw();
    }
    let mut now = Context::default();
    ptr::capture_context(&mut now);
    if !unwind_to_caller(&mut now) {
        return NtStatus::INTERNAL_ERROR.to_raw();
    }
    now.set_reg(unwind::RAX, 0);
    copy_parts(&mut now, &given, flags & !cx::DEBUG_REGISTERS);
    now.set_flags(cx::FULL | cx::SEGMENTS);
    restore(&mut now)
}

/// `VOID RtlInitializeContext(HANDLE Process, PCONTEXT Context, PVOID Parameter,
/// PVOID InitialPc, PVOID InitialSp)`: a fresh user-mode context.
#[unsafe(no_mangle)]
pub extern "system" fn RtlInitializeContext(_process: u64, context: u64, parameter: u64, pc: u64, sp: u64) {
    let mut c = Context::default();
    c.set_flags(cx::FULL | cx::SEGMENTS);
    c.set_reg(1, parameter);
    c.set_rip(pc);
    c.set_rsp(sp);
    c.set_u32_at(cx::EFLAGS, EFLAGS_FIXED);
    for (at, sel) in [(cx::SEG_CS, cx::USER_CS), (cx::SEG_SS, cx::USER_SS), (cx::SEG_DS, cx::USER_SS)] {
        c.set_u16_at(at, sel);
    }
    c.set_u16_at(cx::SEG_ES, cx::USER_SS);
    c.set_u16_at(cx::SEG_GS, cx::USER_SS);
    c.set_u16_at(cx::SEG_FS, 0x53);
    c.set_u32_at(cx::MX_CSR, cx::DEFAULT_MXCSR);
    c.set_u32_at(cx::FLT_SAVE + nt_types::layout::xmm_save_area::MX_CSR, cx::DEFAULT_MXCSR);
    c.set_u16_at(cx::FLT_SAVE, cx::DEFAULT_FPU_CW);
    ptr::write_context(context, &c);
}

// ------------------------------------------------------------ stack walks

/// The return addresses above the caller of a walk function, skipping
/// `skip`, into `out`; stops at host code, a bad frame or the stack's top.
fn walk_frames(start: &mut Context, skip: u32, out: &mut dyn FnMut(u64) -> bool) {
    let stack_base = read_u64(ptr::teb() + teb::STACK_BASE as u64);
    let mut skip = skip;
    for _ in 0..unwind::MAX_FRAMES {
        let rsp = start.rsp();
        let ok = match lookup(start.rip()) {
            Lookup::Outside => false,
            Lookup::Leaf => {
                let walk = Walk::new(0, 0);
                match unwind::read_u64(&walk, rsp) {
                    Ok(rip) => {
                        start.set_rip(rip);
                        start.set_rsp(rsp + 8);
                        true
                    }
                    Err(_) => false,
                }
            }
            Lookup::Function { .. } => unwind_to_caller(start),
        };
        if !ok || start.rsp() <= rsp || start.rsp() > stack_base || !(GUEST_START..GUEST_END).contains(&start.rip()) {
            return;
        }
        if skip > 0 {
            skip -= 1;
        } else if !out(start.rip()) {
            return;
        }
    }
}

/// `USHORT RtlCaptureStackBackTrace(ULONG FramesToSkip, ULONG FramesToCapture, PVOID *BackTrace,
/// PULONG BackTraceHash)`: the first entry is where the caller returns to;
/// the hash is the sum of the entries.
#[unsafe(no_mangle)]
#[inline(never)]
pub extern "system" fn RtlCaptureStackBackTrace(skip: u32, count: u32, trace: u64, hash: u64) -> u16 {
    let mut c = Context::default();
    ptr::capture_context(&mut c);
    let (mut n, mut sum) = (0u32, 0u32);
    let count = count.min(u16::MAX as u32);
    walk_frames(&mut c, skip, &mut |pc| {
        if n >= count {
            return false;
        }
        write_u64(trace + 8 * n as u64, pc);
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
#[unsafe(no_mangle)]
#[inline(never)]
pub extern "system" fn RtlWalkFrameChain(callers: u64, count: u32, flags: u32) -> u32 {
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
        write_u64(callers + 8 * n as u64, pc);
        n += 1;
        n < count
    });
    n
}

/// `VOID RtlGetCallersAddress(PVOID *CallersAddress, PVOID *CallersCaller)`:
/// where the caller returns to, and where that function returns to.
#[unsafe(no_mangle)]
#[inline(never)]
pub extern "system" fn RtlGetCallersAddress(callers_address: u64, callers_caller: u64) {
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

/// `PTEB_ACTIVE_FRAME RtlGetFrame(VOID)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlGetFrame() -> u64 {
    read_u64(ptr::teb() + teb::ACTIVE_FRAME as u64)
}

/// `VOID RtlPushFrame(PTEB_ACTIVE_FRAME Frame)`: `Previous` is at 8.
#[unsafe(no_mangle)]
pub extern "system" fn RtlPushFrame(frame: u64) {
    write_u64(frame + 8, RtlGetFrame());
    write_u64(ptr::teb() + teb::ACTIVE_FRAME as u64, frame);
}

/// `VOID RtlPopFrame(PTEB_ACTIVE_FRAME Frame)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlPopFrame(frame: u64) {
    write_u64(ptr::teb() + teb::ACTIVE_FRAME as u64, read_u64(frame + 8));
}

/// `DISPATCHER_CONTEXT` is laid out as `nt_types` says.
const _: () = assert!(core::mem::size_of::<DispatcherContext>() == dcx::SIZE);
