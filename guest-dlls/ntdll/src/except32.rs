//! Structured exception handling in the 32-bit ntdll (WoW64, D1131).
//!
//! x86 SEH is frame-based through the stack: `fs:[0]` (`TEB.NtTib.
//! ExceptionList`) heads a chain of `EXCEPTION_REGISTRATION_RECORD`s
//! (`Next`, `Handler`), each on the stack of the function that put it
//! there, ending in `0xFFFFFFFF`. There is no unwind data.
//!
//! - [`KiUserExceptionDispatcher`] (assembly): where the host resumes a
//!   thread whose 32-bit code faulted, ESP at the pointers to the x86
//!   `EXCEPTION_RECORD` and `CONTEXT` the host wrote below the faulting
//!   ESP (sys `signals::build_frame32`).
//! - Dispatch ([`dispatch_exception`]): the vectored handlers, then each
//!   registration's handler from `fs:[0]` outwards, each called with a
//!   registration of ntdll's own in front of it, whose handler reports a
//!   nested exception or a collided unwind; then the vectored continue
//!   handlers. What nothing handles ends the process as on x64 (D78).
//! - Raising (`RtlRaiseException`, `NtRaiseException`), continuing
//!   (`NtContinue`, `RtlCaptureContext`) and unwinding (`RtlUnwind`).
//! - `RtlUserThreadStart` (assembly): the registration that ends every
//!   thread, whose handler is the unhandled-exception filter (D79). A thread
//!   starts there with its routine in EAX and the argument in EBX, as
//!   `GetThreadContext` shows before it runs (D1191); nothing on the stack.
//!
//! - `NtGetContextThread` and `NtSetContextThread` (D1190): the host answers
//!   for every thread, the calling one included.
//!
//! Not yet on x86 (D1131): the exit report (D853). The unhandled-exception
//! report has its own form ([`log_stack`], D1227).

use guest_common::field;
use nt_types::abi::{Context32, ExceptionRecord, KuserSharedDataPage, LdrDataTableEntry, Teb, disposition as disp};
use nt_types::{Handle, NtStatus, Ptr, SPtr, Sysno};

use crate::except::{REPORTING, UNHANDLED_FILTER, call_vectored_lists, exit_code, log_unhandled};
use crate::ptr::{self, GuestPtr, addr_of, read_u32, write_u32};
use crate::{debug, stubs};

/// `EXCEPTION_EXIT_UNWIND`.
const EXIT_UNWIND: u32 = 0x04;
/// `EXCEPTION_STACK_INVALID`.
const STACK_INVALID: u32 = 0x08;
/// The end of the registration chain.
const CHAIN_END: u32 = 0xFFFF_FFFF;

// The x86 `CONTEXT` offsets the assembly uses (winnt.h).
const _: () = {
    use core::mem::offset_of;
    assert!(offset_of!(Context32, context_flags) == 0);
    assert!(offset_of!(Context32, seg_gs) == 0x8C && offset_of!(Context32, seg_ss) == 0xC8);
    assert!(offset_of!(Context32, edi) == 0x9C && offset_of!(Context32, eax) == 0xB0);
    assert!(offset_of!(Context32, ebp) == 0xB4 && offset_of!(Context32, eip) == 0xB8);
    assert!(offset_of!(Context32, eflags) == 0xC0 && offset_of!(Context32, esp) == 0xC4);
    assert!(core::mem::size_of::<Context32>() == 0x2CC);
    assert!(offset_of!(Context32, float_save) == 0x1C && offset_of!(Context32, extended_registers) == 0xCC);
};

// ------------------------------------------------------------ assembly

// `KiUserExceptionDispatcher`: ESP at [record][context] (the host's frame).
//
// `VOID RtlCaptureContext(PCONTEXT)` (stdcall): the caller's registers as of
// the return: EIP the return address, ESP above the argument.
//
// `minwine_load_context32(PCONTEXT)`: load the integer and control registers
// of the context and continue there; the target stack takes the `iretd`
// frame (EIP, CS, EFLAGS) and the saved EDX and ECX just below its ESP.
// First the floating-point state its flags name (D1190): the FXSAVE image of
// `CONTEXT_EXTENDED_REGISTERS`, from an aligned copy, then the x87 state of
// `CONTEXT_FLOATING_POINT`, as `Context32::to_wide` takes the two. The `iretd`
// would fault with the program's NT (D1219).
//
// `minwine_call_handler32(record, frame, context, dc, handler, guard)`
// (cdecl): call `handler(record, frame, context, dc)` with a registration of
// ntdll's own in front of it (`guard` its handler, `frame` beside it), as
// Windows' `ExecuteHandler` does; ESP comes back from EBP, so a cdecl or a
// stdcall handler both return here.
//
// `minwine_call_user_apc32(routine, argument1, argument2, argument3)`
// (cdecl): the APC dispatch frame (D249, D251, D1143), a registration whose
// handler is [`user_apc_handler`] around the call; ESP comes back from EBP.
//
// Each stdcall export has two labels: the undecorated name its export
// directive names, and the decorated one Rust's declarations call.
//
// `RtlRaiseException(PEXCEPTION_RECORD)` and `RtlUnwind(TargetFrame,
// TargetIp, ExceptionRecord, ReturnValue)` (stdcall): capture the caller's
// context as of the return, then go on in Rust, which never comes back
// here.
#[cfg(windows)]
core::arch::global_asm!(
    r#"
    .text
    .globl _KiUserExceptionDispatcher
    .globl _KiUserExceptionDispatcher@8
    .p2align 4
_KiUserExceptionDispatcher:
_KiUserExceptionDispatcher@8:
    mov ecx, [esp]
    mov edx, [esp + 4]
    push edx
    push ecx
    call {dispatch}
    ud2

    .globl _RtlCaptureContext@4
    .globl _RtlCaptureContext
    .p2align 4
_RtlCaptureContext:
_RtlCaptureContext@4:
    push eax
    mov eax, [esp + 8]
    mov [eax + 0xA4], ebx
    mov [eax + 0xAC], ecx
    mov [eax + 0xA8], edx
    mov [eax + 0xA0], esi
    mov [eax + 0x9C], edi
    mov [eax + 0xB4], ebp
    mov ecx, [esp]
    mov [eax + 0xB0], ecx
    mov ecx, [esp + 4]
    mov [eax + 0xB8], ecx
    lea ecx, [esp + 12]
    mov [eax + 0xC4], ecx
    pushfd
    pop ecx
    mov [eax + 0xC0], ecx
    xor ecx, ecx
    mov cx, cs
    mov [eax + 0xBC], ecx
    mov cx, ss
    mov [eax + 0xC8], ecx
    mov cx, ds
    mov [eax + 0x98], ecx
    mov cx, es
    mov [eax + 0x94], ecx
    mov cx, fs
    mov [eax + 0x90], ecx
    mov cx, gs
    mov [eax + 0x8C], ecx
    mov dword ptr [eax], 0x10007
    mov ecx, [eax + 0xAC]
    pop eax
    ret 4

    .globl _minwine_load_context32
    .p2align 4
_minwine_load_context32:
    pushfd
    and dword ptr [esp], 0xFFFBBFFF
    popfd
    mov ecx, [esp + 4]
    test byte ptr [ecx], 0x20
    jz 1f
    mov ebp, esp
    sub esp, 512
    and esp, -16
    lea esi, [ecx + 0xCC]
    mov edi, esp
    mov ecx, 128
    cld
    rep movsd
    and dword ptr [esp + 24], 0xFFFF
    fxrstor [esp]
    mov esp, ebp
    mov ecx, [esp + 4]
1:
    test byte ptr [ecx], 8
    jz 2f
    frstor [ecx + 0x1C]
2:
    mov edx, [ecx + 0xC4]
    sub edx, 20
    mov eax, [ecx + 0xA8]
    mov [edx], eax
    mov eax, [ecx + 0xAC]
    mov [edx + 4], eax
    mov eax, [ecx + 0xB8]
    mov [edx + 8], eax
    mov dword ptr [edx + 12], 0x23
    mov eax, [ecx + 0xC0]
    and eax, 0x00240DD5
    or eax, 0x202
    mov [edx + 16], eax
    mov eax, [ecx + 0xB0]
    mov ebx, [ecx + 0xA4]
    mov esi, [ecx + 0xA0]
    mov edi, [ecx + 0x9C]
    mov ebp, [ecx + 0xB4]
    mov esp, edx
    pop edx
    pop ecx
    iretd

    .globl _minwine_call_handler32
    .p2align 4
_minwine_call_handler32:
    push ebp
    mov ebp, esp
    push ebx
    push esi
    push edi
    push dword ptr [ebp + 12]
    push dword ptr [ebp + 28]
    push dword ptr fs:[0]
    mov fs:[0], esp
    push dword ptr [ebp + 20]
    push dword ptr [ebp + 16]
    push dword ptr [ebp + 12]
    push dword ptr [ebp + 8]
    call dword ptr [ebp + 24]
    mov ecx, [ebp - 24]
    mov fs:[0], ecx
    lea esp, [ebp - 12]
    pop edi
    pop esi
    pop ebx
    pop ebp
    ret

    .globl _minwine_call_user_apc32
    .p2align 4
_minwine_call_user_apc32:
    push ebp
    mov ebp, esp
    push ebx
    push esi
    push edi
    mov edx, offset {apc}
    push edx
    push dword ptr fs:[0]
    mov fs:[0], esp
    push dword ptr [ebp + 20]
    push dword ptr [ebp + 16]
    push dword ptr [ebp + 12]
    call dword ptr [ebp + 8]
    mov ecx, [ebp - 20]
    mov fs:[0], ecx
    lea esp, [ebp - 12]
    pop edi
    pop esi
    pop ebx
    pop ebp
    ret

    .globl _RtlRaiseException@4
    .globl _RtlRaiseException
    .p2align 4
_RtlRaiseException:
_RtlRaiseException@4:
    sub esp, 0x2CC
    push esp
    call _RtlCaptureContext@4
    mov eax, esp
    mov ecx, [eax + 0x2CC]
    mov [eax + 0xB8], ecx
    lea ecx, [eax + 0x2CC + 8]
    mov [eax + 0xC4], ecx
    push eax
    push dword ptr [eax + 0x2CC + 4]
    call {raise}
    ud2

    .globl _RtlUnwind@16
    .globl _RtlUnwind
    .p2align 4
_RtlUnwind:
_RtlUnwind@16:
    sub esp, 0x2CC
    push esp
    call _RtlCaptureContext@4
    mov eax, esp
    mov ecx, [eax + 0x2CC]
    mov [eax + 0xB8], ecx
    lea ecx, [eax + 0x2CC + 20]
    mov [eax + 0xC4], ecx
    push eax
    push dword ptr [eax + 0x2CC + 16]
    push dword ptr [eax + 0x2CC + 12]
    push dword ptr [eax + 0x2CC + 8]
    push dword ptr [eax + 0x2CC + 4]
    call {unwind}
    ud2

    // `int3; ret`, and the debugger's injected thread, as on x64
    // (except.rs): it breaks when the PEB says a debugger is attached.
    .globl _DbgBreakPoint
    .globl _DbgBreakPoint@0
    .p2align 4
_DbgBreakPoint:
_DbgBreakPoint@0:
    int3
    ret

    .globl _DbgUserBreakPoint
    .globl _DbgUserBreakPoint@0
    .p2align 4
_DbgUserBreakPoint:
_DbgUserBreakPoint@0:
    int3
    ret

    .globl _DbgUiRemoteBreakin
    .globl _DbgUiRemoteBreakin@4
    .p2align 4
_DbgUiRemoteBreakin:
_DbgUiRemoteBreakin@4:
    mov eax, fs:[0x30]
    cmp byte ptr [eax + 2], 0
    je 1f
    call _minwine_guarded_break32
1:
    push 0
    call {exit_thread}
    ud2

    // minwine_guarded_break32(): DbgBreakPoint behind a registration whose
    // handler goes on past a breakpoint no debugger dealt with (D1326).
    .globl _minwine_guarded_break32
    .p2align 4
_minwine_guarded_break32:
    mov edx, offset {brk}
    push edx
    push dword ptr fs:[0]
    mov fs:[0], esp
    call _DbgBreakPoint
    pop dword ptr fs:[0]
    pop edx
    ret

    .globl _RtlUserThreadStart
    .globl _RtlUserThreadStart@8
    .p2align 4
_RtlUserThreadStart:
_RtlUserThreadStart@8:
    push ebp
    mov ebp, esp
    mov edx, offset {handler}
    push edx
    push dword ptr fs:[0]
    mov fs:[0], esp
    push ebx
    call eax
    push eax
    call {exit_thread}
    ud2

    // A new fiber's first switch lands here (kernelbase fiber.rs): the
    // routine in EBX, its parameter in ESI, the fiber's chain empty. A
    // routine that returns ends the thread with 0 (D799).
    .globl _RtlUserFiberStart
    .globl _RtlUserFiberStart@0
    .p2align 4
_RtlUserFiberStart:
_RtlUserFiberStart@0:
    push ebp
    mov ebp, esp
    mov edx, offset {handler}
    push edx
    push dword ptr fs:[0]
    mov fs:[0], esp
    push esi
    call ebx
    push 0
    call {exit_thread}
    ud2

    // The frame-chain walks (D1131): x86 has no unwind tables, so these
    // follow EBP, as Windows' x86 versions do. Each entry makes a frame of
    // its own, whose saved EBP is its caller's, and hands it to `walk`.
    .globl _RtlCaptureStackBackTrace@16
    .globl _RtlCaptureStackBackTrace
    .p2align 4
_RtlCaptureStackBackTrace:
_RtlCaptureStackBackTrace@16:
    push ebp
    mov ebp, esp
    push dword ptr [ebp + 20]
    push dword ptr [ebp + 16]
    push dword ptr [ebp + 12]
    push dword ptr [ebp + 8]
    push ebp
    call {walk}
    add esp, 20
    pop ebp
    ret 16

    .globl _RtlWalkFrameChain@12
    .globl _RtlWalkFrameChain
    .p2align 4
_RtlWalkFrameChain:
_RtlWalkFrameChain@12:
    push ebp
    mov ebp, esp
    push 0
    push dword ptr [ebp + 8]
    push dword ptr [ebp + 12]
    push 0
    push ebp
    call {walk}
    add esp, 20
    pop ebp
    ret 12

    .globl _RtlGetCallersAddress@8
    .globl _RtlGetCallersAddress
    .p2align 4
_RtlGetCallersAddress:
_RtlGetCallersAddress@8:
    push ebp
    mov ebp, esp
    push dword ptr [ebp + 12]
    push dword ptr [ebp + 8]
    push ebp
    call {callers}
    add esp, 12
    pop ebp
    ret 8

    .section .drectve,"yni"
    .ascii " -export:KiUserExceptionDispatcher"
    .ascii " -export:RtlCaptureContext"
    .ascii " -export:RtlRaiseException"
    .ascii " -export:RtlUnwind"
    .ascii " -export:DbgBreakPoint"
    .ascii " -export:DbgUserBreakPoint"
    .ascii " -export:DbgUiRemoteBreakin"
    .ascii " -export:RtlUserThreadStart"
    .ascii " -export:RtlUserFiberStart"
    .ascii " -export:RtlCaptureStackBackTrace"
    .ascii " -export:RtlWalkFrameChain"
    .ascii " -export:RtlGetCallersAddress"
"#,
    dispatch = sym ki_user_exception_dispatcher,
    raise = sym raise_exception,
    brk = sym break_handler,
    unwind = sym unwind,
    handler = sym thread_start_handler,
    apc = sym user_apc_handler,
    walk = sym walk_frames,
    callers = sym callers_address,
    exit_thread = sym crate::thread::RtlExitUserThread,
);

// ------------------------------------------------------------ dispatch

/// The thread's TEB32.
fn teb() -> GuestPtr<Teb> {
    ptr::this_teb()
}

/// The head of the thread's registration chain (`fs:[0]`).
fn chain_head() -> u32 {
    field!(teb(), Teb.exception_list).read()
}

fn set_chain_head(frame: u32) {
    field!(teb(), Teb.exception_list).write(frame)
}

/// Is a registration at `frame` on the thread's stack, aligned?
fn frame_ok(frame: u32) -> bool {
    let t = teb();
    let (base, limit) = (field!(t, Teb.stack_base).read(), field!(t, Teb.stack_limit).read());
    frame & 3 == 0 && frame >= limit && frame.checked_add(8).is_some_and(|end| end <= base)
}

fn record_at(record: u64) -> GuestPtr<ExceptionRecord> {
    GuestPtr::new(record)
}

fn flags(record: u64) -> u32 {
    field!(record_at(record), ExceptionRecord.exception_flags).read()
}

fn set_flags(record: u64, f: u32) {
    field!(record_at(record), ExceptionRecord.exception_flags).write(f)
}

/// An x86 `EXCEPTION_REGISTRATION_RECORD` (`Next`, `Handler`), and the
/// frame the registrations ntdll pushes around a handler's call keep after
/// them, as `u32` elements.
const REG_HANDLER: usize = 1;
const REG_SAVED_FRAME: usize = 2;

/// The `Handler` of the registration at `frame`.
fn handler_of(frame: u32) -> u32 {
    GuestPtr::<u32>::new(frame.into()).add(REG_HANDLER).read()
}

/// The frame a registration ntdll pushed around a handler's call saved.
fn saved_frame(frame: u32) -> u32 {
    GuestPtr::<u32>::new(frame.into()).add(REG_SAVED_FRAME).read()
}

/// The handler of the registration around each exception handler's call:
/// an exception raised inside the handler reaches it first and is marked
/// nested, the handler's own frame in `dc`.
extern "C" fn nested_handler(record: u32, frame: u32, _context: u32, dc: u32) -> u32 {
    if flags(record.into()) & ExceptionRecord::UNWIND != 0 {
        return disp::CONTINUE_SEARCH;
    }
    write_u32(dc.into(), saved_frame(frame));
    disp::NESTED_EXCEPTION
}

/// The handler of the registration around each termination handler's call
/// in an unwind: an unwind that reaches it collided with this one.
extern "C" fn collided_handler(record: u32, frame: u32, _context: u32, dc: u32) -> u32 {
    if flags(record.into()) & ExceptionRecord::UNWIND == 0 {
        return disp::CONTINUE_SEARCH;
    }
    write_u32(dc.into(), saved_frame(frame));
    disp::COLLIDED_UNWIND
}

/// Raise `status` as a noncontinuable exception chained to `record`.
fn raise_nested(status: NtStatus, record: u64) -> ! {
    let mut r = ExceptionRecord {
        exception_code: status.to_raw(),
        exception_flags: ExceptionRecord::NONCONTINUABLE,
        exception_record: nt_types::narrow(record),
        ..ExceptionRecord::default()
    };
    RtlRaiseException(addr_of(&mut r));
    second_chance(addr_of(&mut r), 0)
}

/// `RtlDispatchException`: the vectored handlers, then the registrations
/// from `fs:[0]` outwards, then the vectored continue handlers. True if the
/// exception's context is to be resumed.
pub(crate) fn dispatch_exception(record: u64, context: u64) -> bool {
    if call_vectored_lists(record, context) {
        return true;
    }
    let mut nested_frame = 0u32;
    let mut frame = chain_head();
    while frame != CHAIN_END && frame != 0 {
        if !frame_ok(frame) {
            set_flags(record, flags(record) | STACK_INVALID);
            return false;
        }
        let handler = handler_of(frame);
        let mut dc = 0u32;
        let d = ptr::call_handler32(
            record as u32,
            frame,
            context as u32,
            addr_of(&mut dc) as u32,
            handler,
            nested_handler as extern "C" fn(u32, u32, u32, u32) -> u32 as usize as u32,
        );
        if frame == nested_frame {
            set_flags(record, flags(record) & !ExceptionRecord::NESTED_CALL);
            nested_frame = 0;
        }
        match d {
            disp::CONTINUE_EXECUTION => {
                if flags(record) & ExceptionRecord::NONCONTINUABLE != 0 {
                    raise_nested(NtStatus::NONCONTINUABLE_EXCEPTION, record);
                }
                crate::except::call_vectored_continue(record, context);
                return true;
            }
            disp::CONTINUE_SEARCH => {}
            disp::NESTED_EXCEPTION => {
                set_flags(record, flags(record) | ExceptionRecord::NESTED_CALL);
                if dc > nested_frame {
                    nested_frame = dc;
                }
            }
            _ => raise_nested(NtStatus::INVALID_DISPOSITION, record),
        }
        frame = read_u32(frame.into());
    }
    false
}

extern "system" fn ki_user_exception_dispatcher(record: u32, context: u32) -> ! {
    if load_failed(record.into(), context.into())
        || debug::fault(record.into(), context.into())
        || dispatch_exception(record.into(), context.into())
    {
        ptr::load_context32(context.into())
    }
    second_chance(record.into(), context.into())
}

/// An access violation in one of [`ptr::try_load`]'s loads is its answer, not
/// an exception: the thread goes on with `context` as it is now.
fn load_failed(record: u64, context: u64) -> bool {
    let eip = field!(GuestPtr::<Context32>::new(context), Context32.eip);
    let Some(failed) = ptr::failed_load(eip.read().into()) else { return false };
    let code = field!(record_at(record), ExceptionRecord.exception_code).read();
    let unreadable = [NtStatus::ACCESS_VIOLATION, NtStatus::IN_PAGE_ERROR].contains(&NtStatus(code));
    if unreadable {
        eip.write(failed as u32);
    }
    unreadable
}

/// Nothing handled the exception: log it and end the process with its code
/// (D78, D79).
fn second_chance(record: u64, context: u64) -> ! {
    if debug::unhandled(record, context) {
        ptr::load_context32(context)
    }
    log_unhandled(record, context);
    stubs::NtTerminateProcess(nt_types::narrow(Handle::CURRENT_PROCESS.0), exit_code(record));
    guest_common::rt::fail_fast(NtStatus::INTERNAL_ERROR)
}

/// One `MinwineLog` line being put together; what does not fit is cut.
struct Line {
    text: [u8; 160],
    n: usize,
}

impl Line {
    fn new() -> Line {
        Line { text: [0; 160], n: 0 }
    }

    fn put(&mut self, text: &[u8]) -> &mut Line {
        let k = text.len().min(self.text.len() - self.n);
        self.text[self.n..self.n + k].copy_from_slice(&text[..k]);
        self.n += k;
        self
    }

    fn hex(&mut self, v: u32) -> &mut Line {
        self.put(&core::array::from_fn::<u8, 8, _>(|i| b"0123456789ABCDEF"[(v >> (4 * (7 - i)) & 15) as usize]))
    }

    /// The module and offset of `pc`, for the 32-bit DLLs' `nm` (D1131);
    /// false if no module holds it.
    fn module(&mut self, pc: u32) -> bool {
        let Some(e) = crate::image::entry_for(GuestPtr::<u8>::new(pc.into())) else { return false };
        let base = field!(e, LdrDataTableEntry.dll_base).read();
        let name = field!(e, LdrDataTableEntry.base_dll_name).read();
        let chars = GuestPtr::<u16>::new(name.buffer.addr());
        for i in 0..usize::from(name.length / 2).min(32) {
            self.put(&[chars.add(i).read() as u8]);
        }
        self.put(b"+").hex(pc.wrapping_sub(base));
        true
    }

    fn log(&self) {
        stubs::minwine_log(&self.text[..self.n]);
    }
}

/// The unhandled exception's registers and stack, as x64's report (D843) but
/// from ntdll's own list alone: the registers, the callers by the saved EBPs,
/// and the words near ESP that point into a module, since a function of
/// 32-bit code may keep no EBP (D1131, D1227).
pub(crate) fn log_stack(_code: u32, context: u64) {
    /// The callers and the stack words shown at most.
    const FRAMES: usize = 32;
    const WORDS: u32 = 256;
    const HITS: usize = 24;
    let c = GuestPtr::<Context32>::new(context).read();
    let mut line = Line::new();
    for (name, v) in [(b"eip=" as &[u8], c.eip), (b" esp=", c.esp), (b" ebp=", c.ebp), (b" eax=", c.eax)] {
        line.put(name).hex(v);
    }
    line.put(b" in ");
    if !line.module(c.eip) {
        line.put(b"no module");
    }
    line.log();
    let mut line = Line::new();
    for (name, v) in
        [(b"ebx=" as &[u8], c.ebx), (b" ecx=", c.ecx), (b" edx=", c.edx), (b" esi=", c.esi), (b" edi=", c.edi)]
    {
        line.put(name).hex(v);
    }
    line.log();
    let mut ebp = c.ebp;
    for _ in 0..FRAMES {
        if !frame_ok(ebp) {
            break;
        }
        // The caller's EBP, then the return address.
        let [next, ret] = GuestPtr::<[u32; 2]>::new(ebp.into()).read();
        let mut line = Line::new();
        line.put(b" caller ");
        if !line.module(ret) {
            break;
        }
        line.log();
        if next <= ebp {
            break;
        }
        ebp = next;
    }
    let mut hits = 0;
    for at in (0..WORDS).map(|i| (c.esp & !3).wrapping_add(4 * i)) {
        // Two words, as a registration has: the last one is not shown.
        if hits == HITS || !frame_ok(at) {
            break;
        }
        let mut line = Line::new();
        line.put(b" stack esp+").hex(at - (c.esp & !3)).put(b" ");
        if line.module(read_u32(at.into())) {
            line.log();
            hits += 1;
        }
    }
}

/// `VOID minwine_report_unhandled(PEXCEPTION_POINTERS)`: kernelbase's
/// `UnhandledExceptionFilter` asks for the D854 report before the program's
/// filter runs. On x86 it is [`log_stack`]'s (D1131),
/// once per process, under the same flag.
#[unsafe(no_mangle)]
pub extern "system" fn minwine_report_unhandled(pointers: Ptr) {
    use core::sync::atomic::{AtomicBool, Ordering};
    static REPORTED: AtomicBool = AtomicBool::new(false);
    let page = GuestPtr::<KuserSharedDataPage>::new(nt_types::layout::KUSER_SHARED_DATA);
    let flags = field!(page, KuserSharedDataPage.minwine_flags).read();
    // `rtl::stackwalk::filter_report_wanted`, which is x64-only: the flag
    // of D853's exit report.
    if flags & KuserSharedDataPage::EXIT_STACK == 0
        || REPORTING.load(Ordering::Acquire)
        || REPORTED.swap(true, Ordering::AcqRel)
        || pointers == 0
    {
        return;
    }
    // `EXCEPTION_POINTERS`: the record's address, then the context's.
    let context = ptr::read_ptr(nt_types::wide(pointers) + ptr::PTR_BYTES);
    if context != 0 {
        log_stack(0, context);
    }
}

/// `PVOID RtlPcToFileHeader(PVOID PcValue, PVOID *BaseOfImage)`: the base of
/// the loaded module that holds `pc`, or NULL. x64 answers from its function
/// tables; x86 has none, and asks the loader list (D1131).
#[unsafe(no_mangle)]
pub extern "system" fn RtlPcToFileHeader(pc: Ptr, base: Ptr) -> u64 {
    let b = crate::image::entry_for(GuestPtr::<u8>::new(nt_types::wide(pc)))
        .map_or(0, |e| nt_types::wide(field!(e, LdrDataTableEntry.dll_base).read()));
    ptr::write_ptr(nt_types::wide(base), b);
    b
}

/// The EBP chain from `frame`, an entry's own frame: up to `count` return
/// addresses after the first `skip`, into the `PVOID` array at `trace`, and
/// their sum at `hash` (a `ULONG`, when not NULL). The walk stops at a frame
/// outside the thread's stack, one that does not lie above the last, or a
/// zero return address. The number stored.
extern "C" fn walk_frames(frame: u32, skip: u32, count: u32, trace: u32, hash: u32) -> u32 {
    let t = teb();
    let (limit, base) = (field!(t, Teb.stack_limit).read(), field!(t, Teb.stack_base).read());
    let (mut f, mut seen, mut n, mut sum) = (frame, 0u32, 0u32, 0u32);
    while n < count && f >= limit && f <= base.saturating_sub(8) && f & 3 == 0 {
        // An EBP frame: the caller's EBP, then the return address.
        let ret = GuestPtr::<u32>::new(f.into()).add(1).read();
        if ret == 0 {
            break;
        }
        if seen >= skip {
            if trace != 0 {
                GuestPtr::<u32>::new(trace.into()).add(n as usize).write(ret);
            }
            sum = sum.wrapping_add(ret);
            n += 1;
        }
        seen += 1;
        let up = read_u32(u64::from(f));
        if up <= f {
            break;
        }
        f = up;
    }
    if hash != 0 {
        write_u32(u64::from(hash), sum);
    }
    n
}

/// `VOID RtlGetCallersAddress(PVOID *CallersAddress, PVOID *CallersCaller)`:
/// the return addresses of the caller's caller and of its caller, 0 for
/// one the walk does not reach.
extern "C" fn callers_address(frame: u32, callers_address: u32, callers_caller: u32) {
    let mut found = [0u32; 2];
    walk_frames(frame, 1, 2, nt_types::narrow(addr_of(&mut found)), 0);
    write_u32(u64::from(callers_address), found[0]);
    write_u32(u64::from(callers_caller), found[1]);
}

/// The exit report (D853) has no x86 stack walk yet (D1131).
pub(crate) fn exit_stack_wanted(_status: u32) -> bool {
    false
}

/// See [`exit_stack_wanted`].
pub(crate) fn log_exit_stack(_status: u32) {}

// ------------------------------------------------------------ raising

/// `VOID RtlRaiseException(PEXCEPTION_RECORD)` as Rust calls it: through the
/// export, which captures this caller's context.
#[allow(non_snake_case)]
pub(crate) fn RtlRaiseException(record: u64) {
    ptr::raise_exception32(record as u32)
}

/// [`RtlRaiseException`]'s body, given the caller's `context`.
extern "system" fn raise_exception(record: u32, context: u32) -> ! {
    let (record, context) = (u64::from(record), u64::from(context));
    let eip = GuestPtr::<Context32>::new(context).read().eip;
    field!(record_at(record), ExceptionRecord.exception_address).write(eip);
    if debug::raised(record, context, false) || dispatch_exception(record, context) {
        ptr::load_context32(context)
    }
    second_chance(record, context)
}

/// `NTSTATUS NtRaiseException(PEXCEPTION_RECORD ExceptionRecord, PCONTEXT ContextRecord,
/// BOOLEAN FirstChance)`: dispatch, or with `FirstChance` FALSE end the
/// process (D78).
#[unsafe(no_mangle)]
pub extern "system" fn NtRaiseException(record: Ptr, context: Ptr, first_chance: u8) -> u32 {
    let (record, context) = (nt_types::wide(record), nt_types::wide(context));
    if first_chance != 0 && (debug::raised(record, context, true) || dispatch_exception(record, context)) {
        ptr::load_context32(context)
    }
    second_chance(record, context)
}

/// `NTSTATUS NtContinue(PCONTEXT ContextRecord, BOOLEAN TestAlert)`
#[unsafe(no_mangle)]
pub extern "system" fn NtContinue(context: Ptr, _test_alert: u8) -> u32 {
    ptr::load_context32(nt_types::wide(context))
}

/// `NTSTATUS NtGetContextThread(HANDLE ThreadHandle, PCONTEXT ThreadContext)`:
/// the parts `ContextFlags` asks for of the thread's 32-bit registers, those
/// at the call for a thread inside one, the calling thread included (D1190).
#[unsafe(no_mangle)]
pub extern "system" fn NtGetContextThread(thread: SPtr, context: Ptr) -> u32 {
    stubs::context_thread(Sysno::NtGetContextThread, nt_types::wide_s(thread), nt_types::wide(context))
}

/// `NTSTATUS NtSetContextThread(HANDLE ThreadHandle, PCONTEXT ThreadContext)`:
/// the parts `ContextFlags` names replace the thread's registers, at once in
/// 32-bit code, else as its call returns; the calling thread's as this one
/// does (D1190).
#[unsafe(no_mangle)]
pub extern "system" fn NtSetContextThread(thread: SPtr, context: Ptr) -> u32 {
    stubs::context_thread(Sysno::NtSetContextThread, nt_types::wide_s(thread), nt_types::wide(context))
}

// ------------------------------------------------------------ unwinding

/// [`RtlUnwind`]'s body: call each registration's handler from `fs:[0]` up
/// to `target` (all of them when it is NULL) with the record marked
/// unwinding, unlinking each, then continue at `context` (RtlUnwind's
/// caller) with `retval` in EAX.
extern "system" fn unwind(target: u32, _target_ip: u32, record: u32, retval: u32, context: u32) -> ! {
    let context = u64::from(context);
    let c = GuestPtr::<Context32>::new(context);
    field!(c, Context32.eax).write(retval);
    let mut local = ExceptionRecord {
        exception_code: NtStatus::UNWIND.to_raw(),
        exception_address: field!(c, Context32.eip).read(),
        ..ExceptionRecord::default()
    };
    let record = if record == 0 { addr_of(&mut local) } else { u64::from(record) };
    let unwinding = if target == 0 { ExceptionRecord::UNWINDING | EXIT_UNWIND } else { ExceptionRecord::UNWINDING };
    set_flags(record, flags(record) | unwinding);
    let mut frame = chain_head();
    while frame != CHAIN_END && frame != 0 {
        if frame == target {
            ptr::load_context32(context)
        }
        if target != 0 && target < frame {
            raise_nested(NtStatus::INVALID_UNWIND_TARGET, record);
        }
        if !frame_ok(frame) {
            raise_nested(NtStatus::BAD_STACK, record);
        }
        let handler = handler_of(frame);
        let mut dc = 0u32;
        let d = ptr::call_handler32(
            record as u32,
            frame,
            context as u32,
            addr_of(&mut dc) as u32,
            handler,
            collided_handler as extern "C" fn(u32, u32, u32, u32) -> u32 as usize as u32,
        );
        match d {
            disp::CONTINUE_SEARCH => {}
            disp::COLLIDED_UNWIND => frame = dc,
            _ => raise_nested(NtStatus::INVALID_DISPOSITION, record),
        }
        let next = read_u32(frame.into());
        set_chain_head(next);
        frame = next;
    }
    ptr::load_context32(context)
}

/// The handler of the registration around a user APC (stubs.rs
/// `user_apc_unwind_handler`'s x86 form, D251): the search passes it by, and
/// an unwind that leaves the APC runs those still queued, then goes on.
extern "C" fn user_apc_handler(record: u32, _frame: u32, _context: u32, _dc: u32) -> u32 {
    if flags(record.into()) & ExceptionRecord::UNWIND != 0 {
        stubs::leave_user_apc_frame();
    }
    disp::CONTINUE_SEARCH
}

/// The handler around [`ptr::guarded_break`]'s breakpoint: the thread goes on
/// past it.
extern "C" fn break_handler(record: u32, _frame: u32, context: u32, _dc: u32) -> u32 {
    let code = field!(record_at(record.into()), ExceptionRecord.exception_code).read();
    if flags(record.into()) & ExceptionRecord::UNWIND != 0 || code != NtStatus::BREAKPOINT.to_raw() {
        return disp::CONTINUE_SEARCH;
    }
    let eip = field!(GuestPtr::<Context32>::new(context.into()), Context32.eip);
    eip.write(eip.read() + 1);
    disp::CONTINUE_EXECUTION
}

// ------------------------------------------------------------ thread start

/// The handler of `RtlUserThreadStart`'s registration (D79): the unhandled
/// exception filter, then the end of the process.
extern "C" fn thread_start_handler(record: u32, _frame: u32, context: u32, _dc: u32) -> u32 {
    let (record, context) = (u64::from(record), u64::from(context));
    if flags(record) & ExceptionRecord::UNWIND != 0 {
        return disp::CONTINUE_SEARCH;
    }
    let encoded = UNHANDLED_FILTER.load(core::sync::atomic::Ordering::Acquire);
    let filter = if encoded == 0 { 0 } else { crate::process::RtlDecodePointer(nt_types::narrow(encoded)) };
    if filter != 0 && !REPORTING.load(core::sync::atomic::Ordering::Acquire) {
        let mut pointers = [record as u32, context as u32];
        if ptr::call1(filter, addr_of(&mut pointers)) as i32 == disp::FILTER_CONTINUE_EXECUTION {
            return disp::CONTINUE_EXECUTION;
        }
    }
    // As on x64 (D252): the APCs queued for a dispatch frame still on the
    // stack run before the process ends.
    if stubs::user_apc_frame_active() {
        stubs::run_user_apcs();
    }
    second_chance(record, context)
}
