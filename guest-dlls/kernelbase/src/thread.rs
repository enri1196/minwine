//! Threads (M6): creation over `NtCreateThreadEx`, exit, the thread
//! queries and the scheduling hints, which the broker records and reports
//! back without applying them (D75).
//!
//! The list of live TEBs is kept here too: each thread adds itself in
//! kernelbase's `DLL_THREAD_ATTACH` and leaves in `DLL_THREAD_DETACH`, so
//! `TlsFree` can clear the freed slot in every thread ([`for_each_teb`]).

use core::mem::size_of;
use core::sync::atomic::{AtomicU64, Ordering};

use guest_common::field;
use guest_common::ptr::{self, GuestPtr, addr_of, read_u64, write_u32, write_u64};
use nt_types::abi::{ClientId, ProcessorNumber, PsAttribute, PsAttributeList};
use nt_types::layout::teb;
use nt_types::sync::thread::{self as th, basic_information as tbi};
use nt_types::{Handle, NtStatus};

use crate::base::{self, FALSE, OBJ_INHERIT, ObjectAttributes, TRUE, UnicodeString, err, fail};
use crate::imports::{self, HeapBlock};
use crate::memory::LocalBlock;

/// `CREATE_SUSPENDED`, `STACK_SIZE_PARAM_IS_A_RESERVATION`.
const CREATE_SUSPENDED: u32 = 0x4;
const STACK_SIZE_PARAM_IS_A_RESERVATION: u32 = 0x1_0000;
/// `THREAD_PRIORITY_ERROR_RETURN`, `_TIME_CRITICAL`, `_IDLE`, and the
/// background modes.
const PRIORITY_ERROR_RETURN: i32 = 0x7FFF_FFFF;
const PRIORITY_TIME_CRITICAL: i32 = 15;
const PRIORITY_IDLE: i32 = -15;
const MODE_BACKGROUND_BEGIN: i32 = 0x1_0000;
const MODE_BACKGROUND_END: i32 = 0x2_0000;

// ------------------------------------------------------------ the TEB list

const MAX_TEBS: usize = 1024;
static TEBS: [AtomicU64; MAX_TEBS] = [const { AtomicU64::new(0) }; MAX_TEBS];
/// An SRW lock over `TEBS`.
static TEBS_LOCK: AtomicU64 = AtomicU64::new(0);

fn tebs_lock() -> u64 {
    TEBS_LOCK.as_ptr() as u64
}

/// The calling thread starts (kernelbase's attach): list its TEB.
pub(crate) fn add_teb() {
    let t = ptr::teb();
    imports::RtlAcquireSRWLockExclusive(tebs_lock());
    if !TEBS.iter().any(|s| s.load(Ordering::Relaxed) == t) {
        let _ = TEBS.iter().any(|s| s.compare_exchange(0, t, Ordering::AcqRel, Ordering::Relaxed).is_ok());
    }
    imports::RtlReleaseSRWLockExclusive(tebs_lock());
}

/// The calling thread ends: unlist its TEB and free its TLS expansion
/// slots.
pub(crate) fn remove_teb() {
    let t = ptr::teb();
    imports::RtlAcquireSRWLockExclusive(tebs_lock());
    if let Some(s) = TEBS.iter().find(|s| s.load(Ordering::Relaxed) == t) {
        s.store(0, Ordering::Release);
    }
    imports::RtlReleaseSRWLockExclusive(tebs_lock());
    let x = t + teb::TLS_EXPANSION_SLOTS as u64;
    // The TEB's expansion slots (`tls::slot`).
    if let Some(slots) = HeapBlock::from_raw(read_u64(x)) {
        write_u64(x, 0);
        drop(slots);
    }
}

/// Run `f` on every listed TEB, under the list's lock.
pub(crate) fn for_each_teb(mut f: impl FnMut(u64)) {
    imports::RtlAcquireSRWLockExclusive(tebs_lock());
    for s in &TEBS {
        let t = s.load(Ordering::Acquire);
        if t != 0 {
            f(t);
        }
    }
    imports::RtlReleaseSRWLockExclusive(tebs_lock());
}

// ------------------------------------------------------------ creation and exit

/// `HANDLE CreateRemoteThreadEx(HANDLE hProcess, LPSECURITY_ATTRIBUTES lpThreadAttributes,
/// SIZE_T dwStackSize, LPTHREAD_START_ROUTINE lpStartAddress, LPVOID lpParameter,
/// DWORD dwCreationFlags, LPPROC_THREAD_ATTRIBUTE_LIST lpAttributeList, LPDWORD lpThreadId)`.
/// Attribute lists are not supported.
#[unsafe(no_mangle)]
pub extern "system" fn CreateRemoteThreadEx(
    process: u64,
    sa: u64,
    stack: u64,
    start: u64,
    parameter: u64,
    flags: u32,
    attributes: u64,
    tid: u64,
) -> u64 {
    if attributes != 0 || flags & !(CREATE_SUSPENDED | STACK_SIZE_PARAM_IS_A_RESERVATION) != 0 {
        base::set_error(err::INVALID_PARAMETER);
        return 0;
    }
    let (commit, reserve) = if flags & STACK_SIZE_PARAM_IS_A_RESERVATION != 0 { (0, stack) } else { (stack, 0) };
    // A thread of this process starts with its creator's active context
    // (D315), pushed on its stack before it runs, in a frame that owns the
    // reference taken here (D685): the thread is created suspended and
    // resumed once the frame is there.
    let ctx = if process == Handle::CURRENT_PROCESS.0 { crate::actctx::active() } else { 0 };
    let mut cid = ClientId::default();
    let mut teb = 0u64;
    // The client id's attribute, and the TEB's only with a context: the
    // list counts one or two (D689).
    let mut list = PsAttributeList {
        total_length: size_of::<PsAttributeList<1>>() as u64,
        attributes: [
            PsAttribute {
                attribute: th::ATTRIBUTE_CLIENT_ID,
                size: size_of::<ClientId>() as u64,
                value: addr_of(&mut cid),
                return_length: 0,
            },
            PsAttribute::default(),
        ],
    };
    if ctx != 0 {
        list.total_length += size_of::<PsAttribute>() as u64;
        list.attributes[1] = PsAttribute {
            attribute: th::ATTRIBUTE_TEB_ADDRESS,
            size: size_of::<u64>() as u64,
            value: addr_of(&mut teb),
            return_length: 0,
        };
    }
    let mut empty = UnicodeString::default();
    let mut oa = ObjectAttributes::new(addr_of(&mut empty), 0);
    oa.object_name = 0;
    oa.attributes = base::inherit(sa);
    let suspended = flags & CREATE_SUSPENDED != 0;
    let mut h = 0u64;
    let s = imports::NtCreateThreadEx(
        addr_of(&mut h),
        th::ALL_ACCESS,
        addr_of(&mut oa),
        process,
        start,
        parameter,
        if suspended || ctx != 0 { th::CREATE_SUSPENDED } else { 0 },
        0,
        commit,
        reserve,
        addr_of(&mut list),
    );
    if s != 0 {
        if ctx != 0 {
            imports::RtlReleaseActivationContext(ctx);
        }
        base::nt_error(s);
        return 0;
    }
    if ctx != 0 {
        let mut cookie = 0u64;
        let s = imports::RtlActivateActivationContextEx(
            ACTIVATE_EX_RELEASE_ON_STACK_DEALLOCATION,
            teb,
            ctx,
            addr_of(&mut cookie),
        );
        if s != 0 {
            imports::RtlReleaseActivationContext(ctx);
            return abandon(h, s);
        }
        // The frame's now: it releases the reference when it goes.
        if !suspended {
            let mut prev = 0u32;
            let s = imports::NtResumeThread(h, addr_of(&mut prev));
            if s != 0 {
                return abandon(h, s);
            }
        }
    }
    if tid != 0 {
        write_u32(tid, cid.unique_thread as u32);
    }
    h
}

/// `RTL_ACTIVATE_ACTIVATION_CONTEXT_EX_FLAG_RELEASE_ON_STACK_DEALLOCATION`.
const ACTIVATE_EX_RELEASE_ON_STACK_DEALLOCATION: u32 = 1;

/// End the suspended thread `h` that `CreateRemoteThreadEx` could not
/// start, close it and fail with `status`.
fn abandon(h: u64, status: u32) -> u64 {
    imports::NtTerminateThread(h, status);
    imports::NtClose(h);
    base::nt_error(status);
    0
}

/// `HANDLE CreateRemoteThread(HANDLE hProcess, LPSECURITY_ATTRIBUTES lpThreadAttributes,
/// SIZE_T dwStackSize, LPTHREAD_START_ROUTINE lpStartAddress, LPVOID lpParameter,
/// DWORD dwCreationFlags, LPDWORD lpThreadId)`
#[unsafe(no_mangle)]
pub extern "system" fn CreateRemoteThread(
    process: u64,
    sa: u64,
    stack: u64,
    start: u64,
    parameter: u64,
    flags: u32,
    tid: u64,
) -> u64 {
    CreateRemoteThreadEx(process, sa, stack, start, parameter, flags, 0, tid)
}

/// `HANDLE CreateThread(LPSECURITY_ATTRIBUTES lpThreadAttributes, SIZE_T dwStackSize,
/// LPTHREAD_START_ROUTINE lpStartAddress, LPVOID lpParameter, DWORD dwCreationFlags,
/// LPDWORD lpThreadId)`
#[unsafe(no_mangle)]
pub extern "system" fn CreateThread(sa: u64, stack: u64, start: u64, parameter: u64, flags: u32, tid: u64) -> u64 {
    CreateRemoteThreadEx(Handle::CURRENT_PROCESS.0, sa, stack, start, parameter, flags, 0, tid)
}

/// `void ExitThread(DWORD dwExitCode)`
#[unsafe(no_mangle)]
pub extern "system" fn ExitThread(code: u32) -> ! {
    imports::RtlExitUserThread(code);
    guest_common::rt::fail_fast(NtStatus::INTERNAL_ERROR)
}

/// `BOOL TerminateThread(HANDLE hThread, DWORD dwExitCode)`: only a thread
/// that has not started can be ended (plan §1).
#[unsafe(no_mangle)]
pub extern "system" fn TerminateThread(h: u64, code: u32) -> u32 {
    if h == 0 {
        return fail(err::INVALID_HANDLE);
    }
    base::bool_of(imports::NtTerminateThread(h, code))
}

/// The routine `QueueUserAPC` queues (D245): `pfnAPC(dwData)` on the
/// target thread. The third argument is reserved for the caller's
/// activation context (Task 20). Windows' kernelbase queues ntdll's
/// `RtlDispatchAPC` the same way, so `pfnAPC` is only a value to the
/// runtime: it may be any guest address, and its module is not pinned.
extern "system" fn dispatch_user_apc(routine: u64, data: u64, activation_context: u64) {
    // With the context that was active when it was queued (D315).
    crate::actctx::with_context(activation_context, || ptr::call1(routine, data));
}

/// `DWORD QueueUserAPC(PAPCFUNC pfnAPC, HANDLE hThread, ULONG_PTR dwData)`:
/// nonzero on success. The handle needs `THREAD_SET_CONTEXT`; a thread that
/// is exiting refuses with `ERROR_GEN_FAILURE`.
#[unsafe(no_mangle)]
pub extern "system" fn QueueUserAPC(routine: u64, h: u64, data: u64) -> u32 {
    let dispatcher = dispatch_user_apc as extern "system" fn(u64, u64, u64) as usize as u64;
    let ctx = crate::actctx::active();
    let s = imports::NtQueueApcThread(h, dispatcher, routine, data, ctx);
    if s != 0 && ctx != 0 {
        imports::RtlReleaseActivationContext(ctx);
    }
    base::bool_of(s)
}

/// `DWORD SuspendThread(HANDLE hThread)`: the previous suspend count, or
/// -1. Only a thread that has not started can be suspended (plan §1).
#[unsafe(no_mangle)]
pub extern "system" fn SuspendThread(h: u64) -> u32 {
    let mut prev = 0u32;
    let s = imports::NtSuspendThread(h, addr_of(&mut prev));
    if s != 0 {
        base::nt_error(s);
        return u32::MAX;
    }
    prev
}

/// `DWORD ResumeThread(HANDLE hThread)`
#[unsafe(no_mangle)]
pub extern "system" fn ResumeThread(h: u64) -> u32 {
    let mut prev = 0u32;
    let s = imports::NtResumeThread(h, addr_of(&mut prev));
    if s != 0 {
        base::nt_error(s);
        return u32::MAX;
    }
    prev
}

/// `HANDLE OpenThread(DWORD dwDesiredAccess, BOOL bInheritHandle, DWORD dwThreadId)`
#[unsafe(no_mangle)]
pub extern "system" fn OpenThread(access: u32, inherit_handle: u32, tid: u32) -> u64 {
    let mut empty = UnicodeString::default();
    let mut oa = ObjectAttributes::new(addr_of(&mut empty), if inherit_handle != 0 { OBJ_INHERIT } else { 0 });
    oa.object_name = 0;
    let mut cid = [0u64, tid as u64];
    let mut h = 0u64;
    let s = imports::NtOpenThread(addr_of(&mut h), access, addr_of(&mut oa), addr_of(&mut cid));
    if s != 0 {
        base::nt_error(s);
        return 0;
    }
    h
}

// ------------------------------------------------------------ queries

/// `THREAD_BASIC_INFORMATION` of `h`, or the Win32 error (already set).
fn basic(h: u64) -> Result<[u8; tbi::SIZE], u32> {
    let mut info = [0u8; tbi::SIZE];
    let s = imports::NtQueryInformationThread(h, th::BASIC_INFORMATION, addr_of(&mut info), tbi::SIZE as u32, 0);
    if s != 0 {
        return Err(base::nt_error(s));
    }
    Ok(info)
}

fn field_u64(info: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(info[at..at + 8].try_into().unwrap_or([0; 8]))
}

fn field_u32(info: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(info[at..at + 4].try_into().unwrap_or([0; 4]))
}

/// `BOOL GetExitCodeThread(HANDLE hThread, LPDWORD lpExitCode)`: `STILL_ACTIVE` while it runs.
#[unsafe(no_mangle)]
pub extern "system" fn GetExitCodeThread(h: u64, code: u64) -> u32 {
    match basic(h) {
        Ok(info) => {
            write_u32(code, field_u32(&info, tbi::EXIT_STATUS));
            TRUE
        }
        Err(_) => FALSE,
    }
}

/// `DWORD GetThreadId(HANDLE Thread)`: 0 on failure.
#[unsafe(no_mangle)]
pub extern "system" fn GetThreadId(h: u64) -> u32 {
    basic(h).map_or(0, |info| field_u64(&info, tbi::CLIENT_ID + 8) as u32)
}

/// `DWORD GetProcessIdOfThread(HANDLE Thread)`
#[unsafe(no_mangle)]
pub extern "system" fn GetProcessIdOfThread(h: u64) -> u32 {
    basic(h).map_or(0, |info| field_u64(&info, tbi::CLIENT_ID) as u32)
}

/// `int GetThreadPriority(HANDLE hThread)`
#[unsafe(no_mangle)]
pub extern "system" fn GetThreadPriority(h: u64) -> i32 {
    match basic(h) {
        Ok(info) => match field_u32(&info, tbi::BASE_PRIORITY) as i32 {
            p if p >= th::SATURATION => PRIORITY_TIME_CRITICAL,
            p if p <= -th::SATURATION => PRIORITY_IDLE,
            p => p,
        },
        Err(_) => PRIORITY_ERROR_RETURN,
    }
}

fn set_u32(h: u64, class: u32, v: u32) -> u32 {
    let mut v = v;
    imports::NtSetInformationThread(h, class, addr_of(&mut v), 4)
}

/// `BOOL SetThreadPriority(HANDLE hThread, int nPriority)`
#[unsafe(no_mangle)]
pub extern "system" fn SetThreadPriority(h: u64, priority: i32) -> u32 {
    let v = match priority {
        MODE_BACKGROUND_BEGIN | MODE_BACKGROUND_END => {
            // Recorded nowhere: the host scheduler is not touched (D75).
            return if h == Handle::CURRENT_THREAD.0 { TRUE } else { fail(err::INVALID_PARAMETER) };
        }
        PRIORITY_TIME_CRITICAL => th::SATURATION,
        PRIORITY_IDLE => -th::SATURATION,
        p @ -2..=2 => p,
        _ => return fail(err::INVALID_PARAMETER),
    };
    base::bool_of(set_u32(h, th::BASE_PRIORITY, v as u32))
}

/// `BOOL GetThreadPriorityBoost(HANDLE hThread, PBOOL pDisablePriorityBoost)`
#[unsafe(no_mangle)]
pub extern "system" fn GetThreadPriorityBoost(h: u64, disabled: u64) -> u32 {
    let mut v = 0u32;
    let s = imports::NtQueryInformationThread(h, th::PRIORITY_BOOST, addr_of(&mut v), 4, 0);
    if s != 0 {
        base::nt_error(s);
        return FALSE;
    }
    write_u32(disabled, v);
    TRUE
}

/// `BOOL SetThreadPriorityBoost(HANDLE hThread, BOOL bDisablePriorityBoost)`
#[unsafe(no_mangle)]
pub extern "system" fn SetThreadPriorityBoost(h: u64, disable: u32) -> u32 {
    base::bool_of(set_u32(h, th::PRIORITY_BOOST, (disable != 0) as u32))
}

/// `DWORD_PTR SetThreadAffinityMask(HANDLE hThread, DWORD_PTR dwThreadAffinityMask)`: the
/// previous mask, or 0.
#[unsafe(no_mangle)]
pub extern "system" fn SetThreadAffinityMask(h: u64, mask: u64) -> u64 {
    let old = match basic(h) {
        Ok(info) => field_u64(&info, tbi::AFFINITY_MASK),
        Err(_) => return 0,
    };
    let mut m = mask;
    let s = imports::NtSetInformationThread(h, th::AFFINITY_MASK, addr_of(&mut m), 8);
    if s != 0 {
        base::nt_error(s);
        return 0;
    }
    old
}

/// `DWORD SetThreadIdealProcessor(HANDLE hThread, DWORD dwIdealProcessor)`: the previous
/// ideal processor, or -1.
#[unsafe(no_mangle)]
pub extern "system" fn SetThreadIdealProcessor(h: u64, n: u32) -> u32 {
    let s = set_u32(h, th::IDEAL_PROCESSOR, n);
    if s & 0xC000_0000 == 0xC000_0000 {
        base::nt_error(s);
        return u32::MAX;
    }
    s
}

/// Group 0, processor `n`, into the `PROCESSOR_NUMBER` at `at` (if any),
/// field by field.
fn processor_number(at: u64, n: u32) {
    if at != 0 {
        let at = GuestPtr::<ProcessorNumber>::new(at);
        field!(at, ProcessorNumber.group).write(0);
        field!(at, ProcessorNumber.number).write(n as u8);
        field!(at, ProcessorNumber.reserved).write(0);
    }
}

/// `BOOL SetThreadIdealProcessorEx(HANDLE hThread, PPROCESSOR_NUMBER lpIdealProcessor,
/// PPROCESSOR_NUMBER lpPreviousIdealProcessor)`: group 0 only.
#[unsafe(no_mangle)]
pub extern "system" fn SetThreadIdealProcessorEx(h: u64, ideal: u64, previous: u64) -> u32 {
    let ideal = GuestPtr::<ProcessorNumber>::new(ideal);
    if ideal.is_null() || field!(ideal, ProcessorNumber.group).read() != 0 {
        return fail(err::INVALID_PARAMETER);
    }
    let prev = SetThreadIdealProcessor(h, field!(ideal, ProcessorNumber.number).read() as u32);
    if prev == u32::MAX {
        return FALSE;
    }
    processor_number(previous, prev);
    TRUE
}

/// `BOOL GetThreadIdealProcessorEx(HANDLE hThread, PPROCESSOR_NUMBER lpIdealProcessor)`
#[unsafe(no_mangle)]
pub extern "system" fn GetThreadIdealProcessorEx(h: u64, ideal: u64) -> u32 {
    // MAXIMUM_PROCESSORS asks for the current value without changing it.
    let cur = SetThreadIdealProcessor(h, 64);
    if cur == u32::MAX {
        return FALSE;
    }
    processor_number(ideal, cur);
    TRUE
}

/// `BOOL GetThreadIOPendingFlag(HANDLE hThread, PBOOL lpIOIsPending)`
#[unsafe(no_mangle)]
pub extern "system" fn GetThreadIOPendingFlag(h: u64, pending: u64) -> u32 {
    let mut v = 0u32;
    let s = imports::NtQueryInformationThread(h, th::IS_IO_PENDING, addr_of(&mut v), 4, 0);
    if s != 0 {
        base::nt_error(s);
        return FALSE;
    }
    write_u32(pending, v);
    TRUE
}

/// `HRESULT_FROM_NT`.
fn hresult(s: u32) -> u32 {
    if s == 0 { 0 } else { s | 0x1000_0000 }
}

/// `HRESULT SetThreadDescription(HANDLE hThread, PCWSTR lpThreadDescription)`
#[unsafe(no_mangle)]
pub extern "system" fn SetThreadDescription(h: u64, text: u64) -> u32 {
    let mut us = base::unicode_string(text);
    us.maximum_length = us.length;
    hresult(imports::NtSetInformationThread(h, th::NAME_INFORMATION, addr_of(&mut us), 16))
}

/// `HRESULT GetThreadDescription(HANDLE hThread, PWSTR *ppszThreadDescription)`: a copy the
/// caller frees with `LocalFree`.
#[unsafe(no_mangle)]
pub extern "system" fn GetThreadDescription(h: u64, out: u64) -> u32 {
    write_u64(out, 0);
    let mut need = 0u32;
    let mut probe = [0u8; 16];
    let s = imports::NtQueryInformationThread(h, th::NAME_INFORMATION, addr_of(&mut probe), 16, addr_of(&mut need));
    let len = match s {
        0 => 16,
        s if s == NtStatus::BUFFER_TOO_SMALL.to_raw() => need,
        s => return hresult(s),
    };
    let Some(info) = HeapBlock::new(len as u64) else { return hresult(NtStatus::NO_MEMORY.to_raw()) };
    let s = imports::NtQueryInformationThread(h, th::NAME_INFORMATION, info.addr(), len, 0);
    if s != 0 {
        return hresult(s);
    }
    // `THREAD_NAME_INFORMATION`: a `UNICODE_STRING`, its text after it.
    let name = GuestPtr::<UnicodeString>::new(info.addr()).read();
    let units = name.length as u64 / 2;
    let Some(copy) = LocalBlock::new_zeroed(2 * units + 2) else {
        return hresult(NtStatus::NO_MEMORY.to_raw());
    };
    ptr::copy(copy.addr(), name.buffer.addr(), 2 * units);
    // The caller's, for `LocalFree`.
    write_u64(out, copy.into_raw());
    0
}

/// `VOID GetCurrentThreadStackLimits(PULONG_PTR LowLimit, PULONG_PTR HighLimit)`
#[unsafe(no_mangle)]
pub extern "system" fn GetCurrentThreadStackLimits(low: u64, high: u64) {
    let t = ptr::teb();
    write_u64(low, read_u64(t + teb::DEALLOCATION_STACK as u64));
    write_u64(high, read_u64(t + teb::STACK_BASE as u64));
}

/// `BOOL SetThreadStackGuarantee(PULONG StackSizeInBytes)`: the stack is committed whole, so
/// any guarantee holds; the previous one (0) is returned.
#[unsafe(no_mangle)]
pub extern "system" fn SetThreadStackGuarantee(size: u64) -> u32 {
    if size == 0 {
        return fail(err::INVALID_PARAMETER);
    }
    write_u32(size, 0);
    TRUE
}

/// `BOOL IsThreadAFiber(void)`: there are no fibers (D75).
#[unsafe(no_mangle)]
pub extern "system" fn IsThreadAFiber() -> u32 {
    FALSE
}
