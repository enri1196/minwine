//! Exceptions (M7): `RaiseException`, the unhandled-exception filter
//! (D79), fail fast, the calling thread's context (D78) and the legacy
//! extended-context functions (D83), over ntdll.
//!
//! The vectored handlers are forwarders to ntdll (`exports.def`), as on
//! Windows.

use core::sync::atomic::{AtomicU64, Ordering};

use guest_common::ptr::{self, addr_of, read_u32, read_u64, write_u32, write_u64};
use nt_types::layout::{context as cx, disposition as disp, exception_record as er};
use nt_types::{Handle, NtStatus};

use crate::base::{self, FALSE, TRUE, err};
use crate::imports;

/// `XSTATE_LEGACY_FLOATING_POINT`, `XSTATE_LEGACY_SSE` and their mask.
const XSTATE_LEGACY_FLOATING_POINT: u32 = 0;
const XSTATE_LEGACY_SSE: u32 = 1;
const XSTATE_MASK_LEGACY: u64 = 3;

/// `VOID RaiseException(DWORD dwExceptionCode, DWORD dwExceptionFlags, DWORD nNumberOfArguments,
/// const ULONG_PTR *lpArguments)`: at most 15 arguments; of the flags only
/// `EXCEPTION_NONCONTINUABLE` stays.
#[unsafe(no_mangle)]
pub extern "system" fn RaiseException(code: u32, flags: u32, count: u32, args: u64) {
    let mut r = [0u64; er::SIZE / 8];
    r[0] = code as u64 | ((flags & er::NONCONTINUABLE) as u64) << 32;
    if count != 0 && args != 0 {
        let n = (count as usize).min(er::MAXIMUM_PARAMETERS);
        r[er::NUMBER_PARAMETERS / 8] = n as u64;
        for i in 0..n {
            r[er::INFORMATION / 8 + i] = read_u64(args + 8 * i as u64);
        }
    }
    imports::RtlRaiseException(addr_of(&mut r));
}

/// The program's top-level filter, encoded (0: never set).
static TOP_FILTER: AtomicU64 = AtomicU64::new(0);

/// `LPTOP_LEVEL_EXCEPTION_FILTER SetUnhandledExceptionFilter(LPTOP_LEVEL_EXCEPTION_FILTER lpTopLevelExceptionFilter)`:
/// returns the previous filter.
#[unsafe(no_mangle)]
pub extern "system" fn SetUnhandledExceptionFilter(filter: u64) -> u64 {
    let old = TOP_FILTER.swap(imports::RtlEncodePointer(filter), Ordering::AcqRel);
    if old == 0 { 0 } else { imports::RtlDecodePointer(old) }
}

/// `LONG UnhandledExceptionFilter(_EXCEPTION_POINTERS *ExceptionInfo)`: the
/// filter of every thread's outermost `__except` (ntdll's
/// `RtlUserThreadStart`, D79). The program's filter decides; its
/// `EXCEPTION_CONTINUE_SEARCH`, or no filter, is the default action:
/// with no debugger and no error reporting, `EXCEPTION_EXECUTE_HANDLER`,
/// which ends the process.
#[unsafe(no_mangle)]
pub extern "system" fn UnhandledExceptionFilter(pointers: u64) -> i32 {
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
    let filter: extern "system" fn(u64) -> i32 = UnhandledExceptionFilter;
    imports::RtlSetUnhandledExceptionFilter(filter as usize as u64);
}

/// `VOID RaiseFailFastException(PEXCEPTION_RECORD pExceptionRecord, PCONTEXT pContextRecord, DWORD dwFlags)`:
/// no handler runs; the process ends with the exception's code, or
/// `STATUS_FAIL_FAST_EXCEPTION` without a record.
#[unsafe(no_mangle)]
pub extern "system" fn RaiseFailFastException(record: u64, _context: u64, _flags: u32) {
    let code = if record == 0 { NtStatus::FAIL_FAST_EXCEPTION.to_raw() } else { read_u32(record + er::CODE as u64) };
    imports::NtTerminateProcess(Handle::CURRENT_PROCESS.0, code);
    guest_common::rt::fail_fast(NtStatus(code))
}

// ------------------------------------------------------------ thread contexts

/// `BOOL GetThreadContext(HANDLE hThread, LPCONTEXT lpContext)`: the calling
/// thread's only (D78).
#[unsafe(no_mangle)]
pub extern "system" fn GetThreadContext(thread: u64, context: u64) -> u32 {
    base::bool_of(imports::NtGetContextThread(thread, context))
}

/// `BOOL SetThreadContext(HANDLE hThread, const CONTEXT *lpContext)`
#[unsafe(no_mangle)]
pub extern "system" fn SetThreadContext(thread: u64, context: u64) -> u32 {
    base::bool_of(imports::NtSetContextThread(thread, context))
}

// ------------------------------------------------------------ extended context

/// `BOOL InitializeContext2(PVOID Buffer, DWORD ContextFlags, PCONTEXT *Context, PDWORD ContextLength,
/// ULONG64 XStateCompactionMask)`: without a buffer, or with one too small,
/// `ERROR_INSUFFICIENT_BUFFER` and the length needed.
#[unsafe(no_mangle)]
pub extern "system" fn InitializeContext2(buffer: u64, flags: u32, context: u64, length: u64, mask: u64) -> u32 {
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
    write_u64(context, imports::RtlLocateLegacyContext(ex, 0));
    write_u32(length, need);
    TRUE
}

/// `BOOL InitializeContext(PVOID Buffer, DWORD ContextFlags, PCONTEXT *Context, PDWORD ContextLength)`
#[unsafe(no_mangle)]
pub extern "system" fn InitializeContext(buffer: u64, flags: u32, context: u64, length: u64) -> u32 {
    InitializeContext2(buffer, flags, context, length, u64::MAX)
}

/// `BOOL CopyContext(PCONTEXT Destination, DWORD ContextFlags, PCONTEXT Source)`
#[unsafe(no_mangle)]
pub extern "system" fn CopyContext(dst: u64, flags: u32, src: u64) -> u32 {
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

fn context_flags(context: u64) -> u32 {
    read_u32(context + cx::CONTEXT_FLAGS as u64)
}

/// `BOOL GetXStateFeaturesMask(PCONTEXT Context, PDWORD64 FeatureMask)`: the
/// legacy features if the context has its floating-point state.
#[unsafe(no_mangle)]
pub extern "system" fn GetXStateFeaturesMask(context: u64, mask: u64) -> u32 {
    let flags = context_flags(context);
    if flags & cx::AMD64 == 0 {
        return FALSE;
    }
    write_u64(mask, if flags & cx::FLOATING_POINT == cx::FLOATING_POINT { XSTATE_MASK_LEGACY } else { 0 });
    TRUE
}

/// `BOOL SetXStateFeaturesMask(PCONTEXT Context, DWORD64 FeatureMask)`: a
/// legacy feature selects the floating-point state; any other needs AVX
/// state, which no context has here (D83).
#[unsafe(no_mangle)]
pub extern "system" fn SetXStateFeaturesMask(context: u64, mask: u64) -> u32 {
    let flags = context_flags(context);
    if flags & cx::AMD64 == 0 {
        return FALSE;
    }
    if mask & XSTATE_MASK_LEGACY != 0 {
        write_u32(context + cx::CONTEXT_FLAGS as u64, flags | cx::FLOATING_POINT);
    }
    if mask & !XSTATE_MASK_LEGACY == 0 { TRUE } else { FALSE }
}

/// `PVOID LocateXStateFeature(PCONTEXT Context, DWORD FeatureId, PDWORD Length)`:
/// the x87 state is the start of `FltSave`, the SSE state its XMM
/// registers; no other feature exists here.
#[unsafe(no_mangle)]
pub extern "system" fn LocateXStateFeature(context: u64, id: u32, length: u64) -> u64 {
    if context_flags(context) & cx::AMD64 == 0 {
        return 0;
    }
    let (at, len) = match id {
        XSTATE_LEGACY_FLOATING_POINT => (cx::FLT_SAVE, cx::XMM0 - cx::FLT_SAVE),
        XSTATE_LEGACY_SSE => (cx::XMM0, 16 * 16),
        _ => return 0,
    };
    if length != 0 {
        write_u32(length, len as u32);
    }
    context + at as u64
}
