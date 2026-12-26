//! Exceptions (M7): `RaiseException`, the unhandled-exception filter
//! (D79), fail fast, the calling thread's context (D78) and the legacy
//! extended-context functions (D83), over ntdll.
//!
//! The vectored handlers are forwarders to ntdll (`exports.def`), as on
//! Windows.

use core::mem::offset_of;
use core::sync::atomic::{AtomicU64, Ordering};

use guest_common::field;
use guest_common::ptr::{self, GuestPtr, addr_of, read_u32, write_ptr, write_u32, write_u64};
#[cfg(target_arch = "x86")]
use nt_types::abi::Context32 as Context;
#[cfg(not(target_arch = "x86"))]
use nt_types::abi::{Context, Context32};
use nt_types::abi::{ExceptionRecord, XmmSaveArea32, disposition as disp};
#[cfg(not(target_arch = "x86"))]
use nt_types::sync::thread as th;
use nt_types::{Handle, NtStatus};

use crate::base::{self, FALSE, TRUE, err};
use crate::imports;
use nt_types::{Ptr, SPtr};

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
pub extern "system" fn RaiseException(code: u32, flags: u32, count: u32, args: Ptr) {
    let args = nt_types::wide(args);
    let mut r = ExceptionRecord {
        exception_code: code,
        exception_flags: flags & ExceptionRecord::NONCONTINUABLE,
        ..ExceptionRecord::default()
    };
    if count != 0 && args != 0 {
        let n = (count as usize).min(ExceptionRecord::MAXIMUM_PARAMETERS);
        r.number_parameters = n as u32;
        for (i, v) in r.exception_information[..n].iter_mut().enumerate() {
            *v = GuestPtr::<nt_types::Ptr>::new(args).add(i).read();
        }
    }
    imports::RtlRaiseException(addr_of(&mut r));
}

/// The program's top-level filter, encoded (0: never set).
static TOP_FILTER: AtomicU64 = AtomicU64::new(0);

/// `LPTOP_LEVEL_EXCEPTION_FILTER SetUnhandledExceptionFilter(LPTOP_LEVEL_EXCEPTION_FILTER lpTopLevelExceptionFilter)`:
/// returns the previous filter.
#[unsafe(no_mangle)]
pub extern "system" fn SetUnhandledExceptionFilter(filter: Ptr) -> u64 {
    let filter = nt_types::wide(filter);
    let old = TOP_FILTER.swap(imports::RtlEncodePointer(filter), Ordering::AcqRel);
    if old == 0 { 0 } else { imports::RtlDecodePointer(old) }
}

/// `LONG UnhandledExceptionFilter(_EXCEPTION_POINTERS *ExceptionInfo)`: the
/// filter of every thread's outermost `__except` (ntdll's
/// `RtlUserThreadStart`, D79). The program's filter decides; its
/// `EXCEPTION_CONTINUE_SEARCH`, or no filter, is the default action:
/// with no debugger and no error reporting, `EXCEPTION_EXECUTE_HANDLER`,
/// which ends the process. With a debugger neither runs. Under `MINWINE_EXIT_STACK=1`, ntdll first logs
/// the exception's record, registers and call stack (D854).
#[unsafe(no_mangle)]
pub extern "system" fn UnhandledExceptionFilter(pointers: Ptr) -> i32 {
    let pointers = nt_types::wide(pointers);
    imports::minwine_report_unhandled(pointers);
    // A debugger gets the second chance, and the program's filter none
    // (Learn, D1326).
    if crate::procinfo::debug_port() {
        return disp::FILTER_CONTINUE_SEARCH;
    }
    let encoded = TOP_FILTER.load(Ordering::Acquire);
    let filter = if encoded == 0 { 0 } else { imports::RtlDecodePointer(encoded) };
    if filter != 0 {
        // A call into user code (D81): nothing here is held across it.
        let r = ptr::call1(filter, pointers) as i32;
        if r != disp::FILTER_CONTINUE_SEARCH {
            return r;
        }
    }
    disp::FILTER_EXECUTE_HANDLER
}

/// kernelbase's process attach: `UnhandledExceptionFilter` becomes ntdll's
/// unhandled-exception filter (D79).
pub(crate) fn install_unhandled_filter() {
    let filter: extern "system" fn(Ptr) -> i32 = UnhandledExceptionFilter;
    imports::RtlSetUnhandledExceptionFilter(filter as usize as u64);
}

/// `VOID RaiseFailFastException(PEXCEPTION_RECORD pExceptionRecord, PCONTEXT pContextRecord, DWORD dwFlags)`:
/// no handler runs; the process ends with the exception's code, or
/// `STATUS_FAIL_FAST_EXCEPTION` without a record.
#[unsafe(no_mangle)]
pub extern "system" fn RaiseFailFastException(record: Ptr, _context: Ptr, _flags: u32) {
    let record = nt_types::wide(record);
    let _context = nt_types::wide(_context);
    let code = if record == 0 {
        NtStatus::FAIL_FAST_EXCEPTION.to_raw()
    } else {
        field!(GuestPtr::<ExceptionRecord>::new(record), ExceptionRecord.exception_code).read()
    };
    imports::NtTerminateProcess(Handle::CURRENT_PROCESS.0, code);
    guest_common::rt::fail_fast(NtStatus(code))
}

// ------------------------------------------------------------ thread contexts

/// `BOOL GetThreadContext(HANDLE hThread, LPCONTEXT lpContext)`: of any
/// thread of this process (D78, D792, D1106, D1190).
#[unsafe(no_mangle)]
pub extern "system" fn GetThreadContext(thread: SPtr, context: Ptr) -> u32 {
    let thread = nt_types::wide_s(thread);
    let context = nt_types::wide(context);
    base::bool_of(imports::NtGetContextThread(thread, context))
}

/// `BOOL SetThreadContext(HANDLE hThread, const CONTEXT *lpContext)`: of any
/// thread of this process, except debug registers.
#[unsafe(no_mangle)]
pub extern "system" fn SetThreadContext(thread: SPtr, context: Ptr) -> u32 {
    let thread = nt_types::wide_s(thread);
    let context = nt_types::wide(context);
    base::bool_of(imports::NtSetContextThread(thread, context))
}

/// `BOOL Wow64GetThreadContext(HANDLE hThread, PWOW64_CONTEXT lpContext)`: in
/// a 32-bit program `GetThreadContext` (D1191). A 64-bit program has it of the
/// threads of a 32-bit program it debugs (D1326); no other thread it can reach
/// has 32-bit registers: [`no_wow64_context`].
#[unsafe(no_mangle)]
pub extern "system" fn Wow64GetThreadContext(thread: SPtr, context: Ptr) -> u32 {
    #[cfg(target_arch = "x86")]
    return GetThreadContext(thread, context);
    #[cfg(not(target_arch = "x86"))]
    {
        let (class, size) = (th::WOW64_CONTEXT, size_of::<Context32>() as u32);
        match NtStatus(imports::NtQueryInformationThread(nt_types::wide_s(thread), class, context, size, 0)) {
            NtStatus::NOT_IMPLEMENTED => no_wow64_context(thread),
            s => base::bool_of(s.to_raw()),
        }
    }
}

/// `BOOL Wow64SetThreadContext(HANDLE hThread, const WOW64_CONTEXT *lpContext)`:
/// in a 32-bit program `SetThreadContext`, else as [`Wow64GetThreadContext`]
/// (D1191).
#[unsafe(no_mangle)]
pub extern "system" fn Wow64SetThreadContext(thread: SPtr, context: Ptr) -> u32 {
    #[cfg(target_arch = "x86")]
    return SetThreadContext(thread, context);
    #[cfg(not(target_arch = "x86"))]
    {
        let (class, size) = (th::WOW64_CONTEXT, size_of::<Context32>() as u32);
        match NtStatus(imports::NtSetInformationThread(nt_types::wide_s(thread), class, context, size)) {
            NtStatus::NOT_IMPLEMENTED => no_wow64_context(thread),
            s => base::bool_of(s.to_raw()),
        }
    }
}

/// The error of a 64-bit program's `Wow64GetThreadContext`: what a
/// `GetThreadContext` of the thread fails with, else
/// `ERROR_INVALID_PARAMETER` (inferred, D1191).
#[cfg(not(target_arch = "x86"))]
fn no_wow64_context(thread: SPtr) -> u32 {
    // No part is selected: the call only looks at the handle.
    let mut nothing = Context { context_flags: Context::AMD64, ..Context::default() };
    let s = imports::NtGetContextThread(nt_types::wide_s(thread), addr_of(&mut nothing));
    if NtStatus(s).is_success() { base::fail(err::INVALID_PARAMETER) } else { base::bool_of(s) }
}

// ------------------------------------------------------------ extended context

/// `BOOL InitializeContext2(PVOID Buffer, DWORD ContextFlags, PCONTEXT *Context, PDWORD ContextLength,
/// ULONG64 XStateCompactionMask)`: without a buffer, or with one too small,
/// `ERROR_INSUFFICIENT_BUFFER` and the length needed.
#[unsafe(no_mangle)]
pub extern "system" fn InitializeContext2(buffer: Ptr, flags: u32, context: Ptr, length: Ptr, mask: u64) -> u32 {
    let buffer = nt_types::wide(buffer);
    let context = nt_types::wide(context);
    let length = nt_types::wide(length);
    let mut need = 0u32;
    let s = imports::RtlGetExtendedContextLength2(flags, addr_of(&mut need), mask);
    if !NtStatus(s).is_success() {
        return base::bool_of(s);
    }
    if buffer == 0 || need > read_u32(length) {
        write_u32(length, need);
        return base::fail(err::INSUFFICIENT_BUFFER);
    }
    let mut ex = 0u64;
    let s = imports::RtlInitializeExtendedContext2(buffer, flags, addr_of(&mut ex), mask);
    if !NtStatus(s).is_success() {
        return base::bool_of(s);
    }
    write_ptr(context, imports::RtlLocateLegacyContext(ex, 0));
    write_u32(length, need);
    TRUE
}

/// `BOOL InitializeContext(PVOID Buffer, DWORD ContextFlags, PCONTEXT *Context, PDWORD ContextLength)`
#[unsafe(no_mangle)]
pub extern "system" fn InitializeContext(buffer: Ptr, flags: u32, context: Ptr, length: Ptr) -> u32 {
    InitializeContext2(buffer, flags, context, length, u64::MAX)
}

/// `BOOL CopyContext(PCONTEXT Destination, DWORD ContextFlags, PCONTEXT Source)`
#[unsafe(no_mangle)]
pub extern "system" fn CopyContext(dst: Ptr, flags: u32, src: Ptr) -> u32 {
    let dst = nt_types::wide(dst);
    let src = nt_types::wide(src);
    base::bool_of(imports::RtlCopyContext(dst, flags, src))
}

/// `DWORD64 GetEnabledXStateFeatures(void)`: x87 and SSE (D83).
#[unsafe(no_mangle)]
pub extern "system" fn GetEnabledXStateFeatures() -> u64 {
    imports::RtlGetEnabledExtendedFeatures(u64::MAX)
}

/// `DWORD64 GetThreadEnabledXStateFeatures(void)`: every thread has the
/// process's features.
#[unsafe(no_mangle)]
pub extern "system" fn GetThreadEnabledXStateFeatures() -> u64 {
    GetEnabledXStateFeatures()
}

/// The `ContextFlags` of the program's `CONTEXT` at `context`.
fn flags_of(context: u64) -> GuestPtr<u32> {
    field!(GuestPtr::<Context>::new(context), Context.context_flags)
}

fn context_flags(context: u64) -> u32 {
    flags_of(context).read()
}

/// `BOOL GetXStateFeaturesMask(PCONTEXT Context, PDWORD64 FeatureMask)`: the
/// legacy features if the context has its floating-point state.
#[unsafe(no_mangle)]
pub extern "system" fn GetXStateFeaturesMask(context: Ptr, mask: Ptr) -> u32 {
    let context = nt_types::wide(context);
    let mask = nt_types::wide(mask);
    let flags = context_flags(context);
    if flags & ARCH == 0 {
        return FALSE;
    }
    write_u64(mask, if flags & FXSAVE_PART == FXSAVE_PART { XSTATE_MASK_LEGACY } else { 0 });
    TRUE
}

/// `BOOL SetXStateFeaturesMask(PCONTEXT Context, DWORD64 FeatureMask)`: a
/// legacy feature selects the floating-point state; any other needs AVX
/// state, which no context has here (D83).
#[unsafe(no_mangle)]
pub extern "system" fn SetXStateFeaturesMask(context: Ptr, mask: u64) -> u32 {
    let context = nt_types::wide(context);
    let flags = context_flags(context);
    if flags & ARCH == 0 {
        return FALSE;
    }
    if mask & XSTATE_MASK_LEGACY != 0 {
        flags_of(context).write(flags | FXSAVE_PART);
    }
    if mask & !XSTATE_MASK_LEGACY == 0 { TRUE } else { FALSE }
}

/// `PVOID LocateXStateFeature(PCONTEXT Context, DWORD FeatureId, PDWORD Length)`:
/// the x87 state is the start of the FXSAVE image, the SSE state its XMM
/// registers; no other feature exists here.
#[unsafe(no_mangle)]
pub extern "system" fn LocateXStateFeature(context: Ptr, id: u32, length: Ptr) -> u64 {
    let context = nt_types::wide(context);
    let length = nt_types::wide(length);
    if context_flags(context) & ARCH == 0 {
        return 0;
    }
    let (at, len) = match id {
        XSTATE_LEGACY_FLOATING_POINT => (FLT_SAVE, XMM0 - FLT_SAVE),
        XSTATE_LEGACY_SSE => (XMM0, XMM_COUNT * 16),
        _ => return 0,
    };
    if length != 0 {
        write_u32(length, len as u32);
    }
    context + at as u64
}
