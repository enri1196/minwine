//! Exceptions (M7): `RaiseException`, the unhandled-exception filter
//! (D79), fail fast, the calling thread's context (D78) and the legacy
//! extended-context functions (D83), over ntdll.
//!
//! The vectored handlers are forwarders to ntdll (`exports.def`), as on
//! Windows.

use core::mem::offset_of;
use core::sync::atomic::{AtomicUsize, Ordering};

use guest_common::field;
use nt_types::NtStatus;
#[cfg(not(target_arch = "x86"))]
pub use nt_types::abi::Context;
#[cfg(target_arch = "x86")]
pub use nt_types::abi::Context32 as Context;
use nt_types::abi::Context32;
use nt_types::abi::{ExceptionPointers, ExceptionRecord, XmmSaveArea32, disposition as disp};
#[cfg(not(target_arch = "x86"))]
use nt_types::sync::thread as th;

use crate::answer::{NOACCESS, R, Win32, boolean, check};
use crate::handle::Handle;
use crate::nt::{CURRENT_PROCESS, imports as ntdll};
use crate::ptr::{FnPtr, GuestPtr, GuestSlice};

/// Where a `CONTEXT`'s FXSAVE image starts, and its `Xmm0`: `FltSave` (0x100
/// and 0x1A0), or the x86 `ExtendedRegisters` (0xCC and 0x16C); how many XMM
/// registers it has, and the flag that selects it (D1192). `ARCH` is
/// `CONTEXT_AMD64` or `CONTEXT_i386`.
#[cfg(not(target_arch = "x86"))]
const FLT_SAVE: usize = offset_of!(Context, flt_save);
#[cfg(target_arch = "x86")]
const FLT_SAVE: usize = offset_of!(Context, extended_registers);
const XMM0: usize = FLT_SAVE + offset_of!(XmmSaveArea32, xmm_registers);
#[cfg(not(target_arch = "x86"))]
const _: () = assert!(FLT_SAVE == 0x100 && XMM0 == 0x1A0);
#[cfg(target_arch = "x86")]
const _: () = assert!(FLT_SAVE == 0xCC && XMM0 == 0x16C);
const XMM_COUNT: usize = if cfg!(target_arch = "x86") { 8 } else { 16 };
#[cfg(not(target_arch = "x86"))]
const ARCH: u32 = Context::AMD64;
#[cfg(target_arch = "x86")]
const ARCH: u32 = Context::I386;
#[cfg(not(target_arch = "x86"))]
const FXSAVE_PART: u32 = Context::FLOATING_POINT;
#[cfg(target_arch = "x86")]
const FXSAVE_PART: u32 = Context::EXTENDED_REGISTERS;

/// `CONTEXT_EX`, ntdll's (`RtlInitializeExtendedContext2`).
#[repr(transparent)]
pub struct ContextEx(u8);

/// `LPTOP_LEVEL_EXCEPTION_FILTER`.
pub type TopFilter = extern "system" fn(GuestPtr<ExceptionPointers>) -> i32;

/// A filter's address as `RtlEncodePointer` makes it.
#[derive(Clone, Copy)]
#[repr(transparent)]
pub struct Encoded(usize);

/// `XSTATE_LEGACY_FLOATING_POINT`, `XSTATE_LEGACY_SSE` and their mask.
const XSTATE_LEGACY_FLOATING_POINT: u32 = 0;
const XSTATE_LEGACY_SSE: u32 = 1;
const XSTATE_MASK_LEGACY: u64 = 3;

// `void DebugBreak(void)` (D798 item 3): a breakpoint exception in the
// calling thread (Learn), from an `int3`, which minwine raises as
// `STATUS_BREAKPOINT` with the exception address at the `int3`, as Windows
// does; with no handler and no debugger the process ends through the
// unhandled-exception path (D79). A leaf in assembly: no stack use, so its
// unwind entry has an empty prologue. The label is `kb_DebugBreak`,
// exported as `DebugBreak = kb_DebugBreak` (a label is not a Rust export).
#[cfg(all(windows, not(target_arch = "x86")))]
core::arch::global_asm!(
    ".text",
    ".globl kb_DebugBreak",
    ".def kb_DebugBreak; .scl 2; .type 32; .endef",
    ".seh_proc kb_DebugBreak",
    "kb_DebugBreak:",
    ".seh_endprologue",
    "int3",
    "ret",
    ".seh_endproc",
);
// The same leaf on x86 (D1131), where `DebugBreak` is `stdcall` with no
// arguments: both spellings of the label, as the linker may look for either.
#[cfg(all(windows, target_arch = "x86"))]
core::arch::global_asm!(
    ".text",
    ".globl _kb_DebugBreak",
    ".globl _kb_DebugBreak@0",
    "_kb_DebugBreak:",
    "_kb_DebugBreak@0:",
    "int3",
    "ret",
);

/// `VOID RaiseException(DWORD dwExceptionCode, DWORD dwExceptionFlags, DWORD nNumberOfArguments,
/// const ULONG_PTR *lpArguments)`: at most 15 arguments; of the flags only
/// `EXCEPTION_NONCONTINUABLE` stays.
#[unsafe(no_mangle)]
pub extern "system" fn RaiseException(code: u32, flags: u32, count: u32, args: GuestPtr<usize>) {
    let mut r = ExceptionRecord {
        exception_code: code,
        exception_flags: flags & ExceptionRecord::NONCONTINUABLE,
        ..ExceptionRecord::default()
    };
    if !args.is_null() {
        let given = GuestSlice::new(args, (count as usize).min(ExceptionRecord::MAXIMUM_PARAMETERS));
        r.number_parameters = given.len() as u32;
        for (to, v) in r.exception_information.iter_mut().zip(given.iter()) {
            *to = v as nt_types::Ptr;
        }
    }
    ntdll::RtlRaiseException(GuestPtr::of(&mut r));
}

/// The program's top-level filter, [`Encoded`] (0: never set).
static TOP_FILTER: AtomicUsize = AtomicUsize::new(0);

/// The filter that `encoded` is, NULL for none.
fn decoded(encoded: usize) -> FnPtr<TopFilter> {
    if encoded == 0 { FnPtr::null() } else { ntdll::RtlDecodePointer(Encoded(encoded)) }
}

/// `LPTOP_LEVEL_EXCEPTION_FILTER SetUnhandledExceptionFilter(LPTOP_LEVEL_EXCEPTION_FILTER lpTopLevelExceptionFilter)`:
/// returns the previous filter.
#[unsafe(no_mangle)]
pub extern "system" fn SetUnhandledExceptionFilter(filter: FnPtr<TopFilter>) -> FnPtr<TopFilter> {
    let Encoded(new) = ntdll::RtlEncodePointer(filter);
    decoded(TOP_FILTER.swap(new, Ordering::AcqRel))
}

/// `LONG UnhandledExceptionFilter(_EXCEPTION_POINTERS *ExceptionInfo)`: the
/// filter of every thread's outermost `__except` (ntdll's
/// `RtlUserThreadStart`, D79). The program's filter decides; its
/// `EXCEPTION_CONTINUE_SEARCH`, or no filter, is the default action:
/// with no debugger and no error reporting, `EXCEPTION_EXECUTE_HANDLER`,
/// which ends the process. With a debugger neither runs. Under `MINWINE_EXIT_STACK=1`, ntdll first logs
/// the exception's record, registers and call stack (D854).
#[unsafe(no_mangle)]
pub extern "system" fn UnhandledExceptionFilter(pointers: GuestPtr<ExceptionPointers>) -> i32 {
    ntdll::minwine_report_unhandled(pointers);
    // A debugger gets the second chance, and the program's filter none
    // (Learn, D1326).
    if crate::procinfo::debug_port() {
        return disp::FILTER_CONTINUE_SEARCH;
    }
    // A call into user code (D81): nothing here is held across it.
    match decoded(TOP_FILTER.load(Ordering::Acquire)).get().map(|filter| filter.call((pointers,))) {
        None | Some(disp::FILTER_CONTINUE_SEARCH) => disp::FILTER_EXECUTE_HANDLER,
        Some(answer) => answer,
    }
}

/// kernelbase's process attach: `UnhandledExceptionFilter` becomes ntdll's
/// unhandled-exception filter (D79).
pub(crate) fn install_unhandled_filter() {
    ntdll::RtlSetUnhandledExceptionFilter(FnPtr::of(UnhandledExceptionFilter as TopFilter));
}

/// `VOID RaiseFailFastException(PEXCEPTION_RECORD pExceptionRecord, PCONTEXT pContextRecord, DWORD dwFlags)`:
/// no handler runs; the process ends with the exception's code, or
/// `STATUS_FAIL_FAST_EXCEPTION` without a record.
#[unsafe(no_mangle)]
pub extern "system" fn RaiseFailFastException(
    record: GuestPtr<ExceptionRecord>,
    _context: GuestPtr<Context>,
    _flags: u32,
) {
    let code = if record.is_null() {
        NtStatus::FAIL_FAST_EXCEPTION.to_raw()
    } else {
        field!(record, ExceptionRecord.exception_code).read()
    };
    ntdll::NtTerminateProcess(CURRENT_PROCESS, code);
    guest_common::rt::fail_fast(NtStatus(code))
}

// ------------------------------------------------------------ thread contexts

/// `ERROR_NOACCESS` for no context (native run 52289337856).
fn there<T>(context: GuestPtr<T>) -> R<GuestPtr<T>> {
    if context.is_null() { Err(NOACCESS) } else { Ok(context) }
}

/// `BOOL GetThreadContext(HANDLE hThread, LPCONTEXT lpContext)`: of any
/// thread of this process (D78, D792, D1106, D1190).
#[unsafe(no_mangle)]
pub extern "system" fn GetThreadContext(thread: Handle, context: GuestPtr<Context>) -> u32 {
    boolean(there(context).and_then(|context| check(ntdll::NtGetContextThread(thread, context))))
}

/// `BOOL SetThreadContext(HANDLE hThread, const CONTEXT *lpContext)`: of any
/// thread of this process (D78, D792, D1106, D1190), its debug registers too
/// (D1656).
#[unsafe(no_mangle)]
pub extern "system" fn SetThreadContext(thread: Handle, context: GuestPtr<Context>) -> u32 {
    boolean(there(context).and_then(|context| check(ntdll::NtSetContextThread(thread, context))))
}

/// `BOOL Wow64GetThreadContext(HANDLE hThread, PWOW64_CONTEXT lpContext)`: in
/// a 32-bit program `GetThreadContext` (D1191). A 64-bit program has it of the
/// threads of a 32-bit program it debugs (D1326); no other thread it can reach
/// has 32-bit registers: [`no_wow64_context`].
#[unsafe(no_mangle)]
pub extern "system" fn Wow64GetThreadContext(thread: Handle, context: GuestPtr<Context32>) -> u32 {
    #[cfg(target_arch = "x86")]
    return GetThreadContext(thread, context);
    #[cfg(not(target_arch = "x86"))]
    {
        let (at, size) = (context.cast(), size_of::<Context32>() as u32);
        match ntdll::NtQueryInformationThread(thread, th::WOW64_CONTEXT, at, size, GuestPtr::null()) {
            NtStatus::NOT_IMPLEMENTED => no_wow64_context(thread),
            status => boolean(check(status)),
        }
    }
}

/// `BOOL Wow64SetThreadContext(HANDLE hThread, const WOW64_CONTEXT *lpContext)`:
/// in a 32-bit program `SetThreadContext`, else as [`Wow64GetThreadContext`]
/// (D1191).
#[unsafe(no_mangle)]
pub extern "system" fn Wow64SetThreadContext(thread: Handle, context: GuestPtr<Context32>) -> u32 {
    #[cfg(target_arch = "x86")]
    return SetThreadContext(thread, context);
    #[cfg(not(target_arch = "x86"))]
    {
        let (at, size) = (context.cast(), size_of::<Context32>() as u32);
        match ntdll::NtSetInformationThread(thread, th::WOW64_CONTEXT, at, size) {
            NtStatus::NOT_IMPLEMENTED => no_wow64_context(thread),
            status => boolean(check(status)),
        }
    }
}

/// The error of a 64-bit program's `Wow64GetThreadContext`: what a
/// `GetThreadContext` of the thread fails with, else
/// `ERROR_INVALID_PARAMETER` (inferred, D1191).
#[cfg(not(target_arch = "x86"))]
fn no_wow64_context(thread: Handle) -> u32 {
    // No part is selected: the call only looks at the handle.
    let mut nothing = Context { context_flags: Context::AMD64, ..Context::default() };
    let there = check(ntdll::NtGetContextThread(thread, GuestPtr::of(&mut nothing)));
    boolean(there.and(Err(Win32::INVALID_PARAMETER)))
}

// ------------------------------------------------------------ extended context

/// `BOOL InitializeContext2(PVOID Buffer, DWORD ContextFlags, PCONTEXT *Context, PDWORD ContextLength,
/// ULONG64 XStateCompactionMask)`: without a buffer, or with one too small,
/// `ERROR_INSUFFICIENT_BUFFER` and the length needed.
#[unsafe(no_mangle)]
pub extern "system" fn InitializeContext2(
    buffer: GuestPtr<u8>,
    flags: u32,
    context: GuestPtr<GuestPtr<Context>>,
    length: GuestPtr<u32>,
    mask: u64,
) -> u32 {
    let (mut need, mut ex) = (0, GuestPtr::null());
    boolean(check(ntdll::RtlGetExtendedContextLength2(flags, GuestPtr::of(&mut need), mask)).and_then(|()| {
        if buffer.is_null() || need > length.read() {
            length.write(need);
            return Err(Win32::INSUFFICIENT_BUFFER);
        }
        check(ntdll::RtlInitializeExtendedContext2(buffer, flags, GuestPtr::of(&mut ex), mask))?;
        context.write(ntdll::RtlLocateLegacyContext(ex, GuestPtr::null()));
        length.write(need);
        Ok(())
    }))
}

/// `BOOL InitializeContext(PVOID Buffer, DWORD ContextFlags, PCONTEXT *Context, PDWORD ContextLength)`
#[unsafe(no_mangle)]
pub extern "system" fn InitializeContext(
    buffer: GuestPtr<u8>,
    flags: u32,
    context: GuestPtr<GuestPtr<Context>>,
    length: GuestPtr<u32>,
) -> u32 {
    InitializeContext2(buffer, flags, context, length, u64::MAX)
}

/// `BOOL CopyContext(PCONTEXT Destination, DWORD ContextFlags, PCONTEXT Source)`
#[unsafe(no_mangle)]
pub extern "system" fn CopyContext(to: GuestPtr<Context>, flags: u32, from: GuestPtr<Context>) -> u32 {
    boolean(check(ntdll::RtlCopyContext(to, flags, from)))
}

/// `DWORD64 GetEnabledXStateFeatures(void)`: x87 and SSE (D83).
#[unsafe(no_mangle)]
pub extern "system" fn GetEnabledXStateFeatures() -> u64 {
    ntdll::RtlGetEnabledExtendedFeatures(u64::MAX)
}

/// `DWORD64 GetThreadEnabledXStateFeatures(void)`: every thread has the
/// process's features.
#[unsafe(no_mangle)]
pub extern "system" fn GetThreadEnabledXStateFeatures() -> u64 {
    GetEnabledXStateFeatures()
}

/// Where the program's `CONTEXT` has its `ContextFlags`, and what they are; `None` if
/// they are another processor's.
fn flags_of(context: GuestPtr<Context>) -> Option<(GuestPtr<u32>, u32)> {
    let at = field!(context, Context.context_flags);
    let flags = at.read();
    (flags & ARCH != 0).then_some((at, flags))
}

/// `BOOL GetXStateFeaturesMask(PCONTEXT Context, PDWORD64 FeatureMask)`: the
/// legacy features if the context has its floating-point state.
#[unsafe(no_mangle)]
pub extern "system" fn GetXStateFeaturesMask(context: GuestPtr<Context>, mask: GuestPtr<u64>) -> u32 {
    let Some((_, flags)) = flags_of(context) else { return 0 };
    mask.write(if flags & FXSAVE_PART == FXSAVE_PART { XSTATE_MASK_LEGACY } else { 0 });
    1
}

/// `BOOL SetXStateFeaturesMask(PCONTEXT Context, DWORD64 FeatureMask)`: a
/// legacy feature selects the floating-point state; any other needs AVX
/// state, which no context has here (D83).
#[unsafe(no_mangle)]
pub extern "system" fn SetXStateFeaturesMask(context: GuestPtr<Context>, mask: u64) -> u32 {
    let Some((at, flags)) = flags_of(context) else { return 0 };
    if mask & XSTATE_MASK_LEGACY != 0 {
        at.write(flags | FXSAVE_PART);
    }
    u32::from(mask & !XSTATE_MASK_LEGACY == 0)
}

/// `PVOID LocateXStateFeature(PCONTEXT Context, DWORD FeatureId, PDWORD Length)`:
/// the x87 state is the start of the FXSAVE image, the SSE state its XMM
/// registers; no other feature exists here.
#[unsafe(no_mangle)]
pub extern "system" fn LocateXStateFeature(context: GuestPtr<Context>, id: u32, length: GuestPtr<u32>) -> GuestPtr<u8> {
    let (at, len) = match id {
        _ if flags_of(context).is_none() => return GuestPtr::null(),
        XSTATE_LEGACY_FLOATING_POINT => (FLT_SAVE, XMM0 - FLT_SAVE),
        XSTATE_LEGACY_SSE => (XMM0, XMM_COUNT * 16),
        _ => return GuestPtr::null(),
    };
    if !length.is_null() {
        length.write(len as u32);
    }
    context.cast().add(at)
}
