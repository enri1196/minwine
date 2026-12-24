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
use guest_common::ptr::{self, GuestPtr, addr_of, write_ptr, write_u32, write_u64};
use nt_types::abi::{
    ClientId, GroupAffinity, KernelUserTimes, ProcessorNumber, PsAttribute, PsAttributeList, Teb,
    ThreadBasicInformation,
};
use nt_types::sync::thread as th;
use nt_types::{Handle, NtStatus};

use crate::base::{self, FALSE, OBJ_INHERIT, ObjectAttributes, TRUE, UnicodeString, err, fail};
use crate::imports::{self, HeapBlock};
use crate::memory::LocalBlock;
use nt_types::{Ptr, SPtr};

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
    let x = field!(GuestPtr::<Teb>::new(t), Teb.tls_expansion_slots);
    // The TEB's expansion slots (`tls::slot`).
    if let Some(slots) = HeapBlock::from_raw(nt_types::wide(x.read())) {
        x.write(0);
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
    process: SPtr,
    sa: Ptr,
    stack: Ptr,
    start: Ptr,
    parameter: Ptr,
    flags: u32,
    attributes: Ptr,
    tid: Ptr,
) -> u64 {
    let process = nt_types::wide_s(process);
    let sa = nt_types::wide(sa);
    let stack = nt_types::wide(stack);
    let start = nt_types::wide(start);
    let parameter = nt_types::wide(parameter);
    let attributes = nt_types::wide(attributes);
    let tid = nt_types::wide(tid);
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
        total_length: nt_types::narrow(size_of::<PsAttributeList<1>>() as u64),
        attributes: [
            PsAttribute {
                attribute: nt_types::narrow(th::ATTRIBUTE_CLIENT_ID),
                size: nt_types::narrow(size_of::<ClientId>() as u64),
                value: nt_types::narrow(addr_of(&mut cid)),
                return_length: 0,
            },
            PsAttribute::default(),
        ],
    };
    if ctx != 0 {
        list.total_length += nt_types::narrow(size_of::<PsAttribute>() as u64);
        list.attributes[1] = PsAttribute {
            attribute: nt_types::narrow(th::ATTRIBUTE_TEB_ADDRESS),
            size: nt_types::narrow(size_of::<Ptr>() as u64),
            value: nt_types::narrow(addr_of(&mut teb)),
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
        write_u32(tid, nt_types::wide(cid.unique_thread) as u32);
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
    process: SPtr,
    sa: Ptr,
    stack: Ptr,
    start: Ptr,
    parameter: Ptr,
    flags: u32,
    tid: Ptr,
) -> u64 {
    let process = nt_types::wide_s(process);
    let sa = nt_types::wide(sa);
    let stack = nt_types::wide(stack);
    let start = nt_types::wide(start);
    let parameter = nt_types::wide(parameter);
    let tid = nt_types::wide(tid);
    CreateRemoteThreadEx(
        nt_types::narrow(process),
        nt_types::narrow(sa),
        nt_types::narrow(stack),
        nt_types::narrow(start),
        nt_types::narrow(parameter),
        flags,
        0,
        nt_types::narrow(tid),
    )
}

/// `HANDLE CreateThread(LPSECURITY_ATTRIBUTES lpThreadAttributes, SIZE_T dwStackSize,
/// LPTHREAD_START_ROUTINE lpStartAddress, LPVOID lpParameter, DWORD dwCreationFlags,
/// LPDWORD lpThreadId)`
#[unsafe(no_mangle)]
pub extern "system" fn CreateThread(sa: Ptr, stack: Ptr, start: Ptr, parameter: Ptr, flags: u32, tid: Ptr) -> u64 {
    let sa = nt_types::wide(sa);
    let stack = nt_types::wide(stack);
    let start = nt_types::wide(start);
    let parameter = nt_types::wide(parameter);
    let tid = nt_types::wide(tid);
    CreateRemoteThreadEx(
        nt_types::narrow(Handle::CURRENT_PROCESS.0),
        nt_types::narrow(sa),
        nt_types::narrow(stack),
        nt_types::narrow(start),
        nt_types::narrow(parameter),
        flags,
        0,
        nt_types::narrow(tid),
    )
}

/// End the calling thread with `code`, as `ExitThread` does: kernelbase
/// exports `ExitThread` as Windows' does, a forwarder to
/// `NTDLL.RtlExitUserThread` (D860).
pub fn exit_thread(code: u32) -> ! {
    imports::RtlExitUserThread(code);
    guest_common::rt::fail_fast(NtStatus::INTERNAL_ERROR)
}

/// `BOOL TerminateThread(HANDLE hThread, DWORD dwExitCode)`: a thread that
/// runs ends as soon as it leaves the runtime's code (D1106).
#[unsafe(no_mangle)]
pub extern "system" fn TerminateThread(h: SPtr, code: u32) -> u32 {
    let h = nt_types::wide_s(h);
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
extern "system" fn dispatch_user_apc(routine: Ptr, data: Ptr, activation_context: Ptr) {
    let (routine, data, activation_context) =
        (nt_types::wide(routine), nt_types::wide(data), nt_types::wide(activation_context));
    // With the context that was active when it was queued (D315).
    crate::actctx::with_context(activation_context, || ptr::call1(routine, data));
}

/// `DWORD QueueUserAPC(PAPCFUNC pfnAPC, HANDLE hThread, ULONG_PTR dwData)`:
/// nonzero on success. The handle needs `THREAD_SET_CONTEXT`; a thread that
/// is exiting refuses with `ERROR_GEN_FAILURE`.
#[unsafe(no_mangle)]
pub extern "system" fn QueueUserAPC(routine: Ptr, h: SPtr, data: Ptr) -> u32 {
    let routine = nt_types::wide(routine);
    let h = nt_types::wide_s(h);
    let data = nt_types::wide(data);
    let dispatcher = dispatch_user_apc as extern "system" fn(Ptr, Ptr, Ptr) as usize as u64;
    let ctx = crate::actctx::active();
    let s = imports::NtQueueApcThread(h, dispatcher, routine, data, ctx);
    if s != 0 && ctx != 0 {
        imports::RtlReleaseActivationContext(ctx);
    }
    base::bool_of(s)
}

/// `DWORD SuspendThread(HANDLE hThread)`: the previous suspend count, or
/// -1. A thread that runs has stopped once the call returns (D1106).
#[unsafe(no_mangle)]
pub extern "system" fn SuspendThread(h: SPtr) -> u32 {
    let h = nt_types::wide_s(h);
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
pub extern "system" fn ResumeThread(h: SPtr) -> u32 {
    let h = nt_types::wide_s(h);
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
    let mut cid = ClientId { unique_process: 0, unique_thread: tid as _ };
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
pub(crate) fn basic(h: u64) -> Result<ThreadBasicInformation, u32> {
    let mut info = ThreadBasicInformation::default();
    let size = size_of::<ThreadBasicInformation>() as u32;
    let s = imports::NtQueryInformationThread(h, th::BASIC_INFORMATION, addr_of(&mut info), size, 0);
    if s != 0 {
        return Err(base::nt_error(s));
    }
    Ok(info)
}

/// `BOOL GetExitCodeThread(HANDLE hThread, LPDWORD lpExitCode)`: `STILL_ACTIVE` while it runs.
#[unsafe(no_mangle)]
pub extern "system" fn GetExitCodeThread(h: SPtr, code: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let code = nt_types::wide(code);
    match basic(h) {
        Ok(info) => {
            write_u32(code, info.exit_status);
            TRUE
        }
        Err(_) => FALSE,
    }
}

/// `DWORD GetThreadId(HANDLE Thread)`: 0 on failure.
#[unsafe(no_mangle)]
pub extern "system" fn GetThreadId(h: SPtr) -> u32 {
    let h = nt_types::wide_s(h);
    basic(h).map_or(0, |info| nt_types::wide(info.client_id.unique_thread) as u32)
}

/// `DWORD GetProcessIdOfThread(HANDLE Thread)`
#[unsafe(no_mangle)]
pub extern "system" fn GetProcessIdOfThread(h: SPtr) -> u32 {
    let h = nt_types::wide_s(h);
    basic(h).map_or(0, |info| nt_types::wide(info.client_id.unique_process) as u32)
}

/// `int GetThreadPriority(HANDLE hThread)`
#[unsafe(no_mangle)]
pub extern "system" fn GetThreadPriority(h: SPtr) -> i32 {
    let h = nt_types::wide_s(h);
    match basic(h) {
        Ok(info) => match info.base_priority {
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
pub extern "system" fn SetThreadPriority(h: SPtr, priority: i32) -> u32 {
    let h = nt_types::wide_s(h);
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
pub extern "system" fn GetThreadPriorityBoost(h: SPtr, disabled: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let disabled = nt_types::wide(disabled);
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
pub extern "system" fn SetThreadPriorityBoost(h: SPtr, disable: u32) -> u32 {
    let h = nt_types::wide_s(h);
    base::bool_of(set_u32(h, th::PRIORITY_BOOST, (disable != 0) as u32))
}

/// `DWORD_PTR SetThreadAffinityMask(HANDLE hThread, DWORD_PTR dwThreadAffinityMask)`: the
/// previous mask, or 0.
#[unsafe(no_mangle)]
pub extern "system" fn SetThreadAffinityMask(h: SPtr, mask: Ptr) -> u64 {
    let h = nt_types::wide_s(h);
    let mask = nt_types::wide(mask);
    let old = match basic(h) {
        Ok(info) => info.affinity_mask,
        Err(_) => return 0,
    };
    let mut m = mask;
    let s = imports::NtSetInformationThread(h, th::AFFINITY_MASK, addr_of(&mut m), 8);
    if s != 0 {
        base::nt_error(s);
        return 0;
    }
    nt_types::wide(old)
}

/// `DWORD SetThreadIdealProcessor(HANDLE hThread, DWORD dwIdealProcessor)`: the previous
/// ideal processor, or -1.
#[unsafe(no_mangle)]
pub extern "system" fn SetThreadIdealProcessor(h: SPtr, n: u32) -> u32 {
    // MAXIMUM_PROCESSORS, which asks for the current value: the bits of a
    // ULONG_PTR, so 32 from 32-bit code, and always 64 to the NT call.
    set_ideal(nt_types::wide_s(h), if n == usize::BITS { MAXIMUM_PROCESSORS } else { n })
}

const MAXIMUM_PROCESSORS: u32 = 64;

fn set_ideal(h: u64, n: u32) -> u32 {
    let s = set_u32(h, th::IDEAL_PROCESSOR, n);
    if s & 0xC000_0000 == 0xC000_0000 {
        base::nt_error(s);
        return u32::MAX;
    }
    s
}

/// `BOOL SetThreadGroupAffinity(HANDLE hThread, const GROUP_AFFINITY
/// *GroupAffinity, PGROUP_AFFINITY PreviousGroupAffinity)` (D907): minwine
/// has one processor group, so the group must be 0 and the reserved words
/// zero (`ERROR_INVALID_PARAMETER`, inferred); the mask is set as
/// `SetThreadAffinityMask` sets it (recorded, not applied, D75). The
/// previous affinity is read first, with the thread's query right
/// (inferred order); a NULL `GroupAffinity` is `ERROR_NOACCESS` (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn SetThreadGroupAffinity(h: SPtr, affinity: Ptr, previous: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let affinity = nt_types::wide(affinity);
    let previous = nt_types::wide(previous);
    if affinity == 0 {
        return fail(err::NOACCESS);
    }
    let old = if previous != 0 {
        match basic(h) {
            Ok(info) => Some(info.affinity_mask),
            Err(_) => return FALSE,
        }
    } else {
        None
    };
    let a = GuestPtr::<GroupAffinity>::new(affinity);
    let reserved = field!(a, GroupAffinity.reserved0).read()
        | field!(a, GroupAffinity.reserved1).read()
        | field!(a, GroupAffinity.reserved2).read();
    if field!(a, GroupAffinity.group).read() != 0 || reserved != 0 {
        return fail(err::INVALID_PARAMETER);
    }
    let mut m = nt_types::wide(field!(a, GroupAffinity.mask).read());
    let s = imports::NtSetInformationThread(h, th::AFFINITY_MASK, addr_of(&mut m), 8);
    if s != 0 {
        base::nt_error(s);
        return FALSE;
    }
    if let Some(mask) = old {
        // Field by field: the previous group 0 and its mask.
        let p = GuestPtr::<GroupAffinity>::new(previous);
        field!(p, GroupAffinity.mask).write(mask);
        field!(p, GroupAffinity.group).write(0);
        field!(p, GroupAffinity.reserved0).write(0);
        field!(p, GroupAffinity.reserved1).write(0);
        field!(p, GroupAffinity.reserved2).write(0);
    }
    TRUE
}

/// `BOOL GetThreadTimes(HANDLE hThread, LPFILETIME lpCreationTime,
/// LPFILETIME lpExitTime, LPFILETIME lpKernelTime, LPFILETIME lpUserTime)`
/// (D907): `ThreadTimes`, as `GetProcessTimes` reads `ProcessTimes`; the
/// exit time is 0 while the thread runs.
#[unsafe(no_mangle)]
pub extern "system" fn GetThreadTimes(h: SPtr, create: Ptr, exit: Ptr, kernel: Ptr, user: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let create = nt_types::wide(create);
    let exit = nt_types::wide(exit);
    let kernel = nt_types::wide(kernel);
    let user = nt_types::wide(user);
    let mut t = KernelUserTimes::default();
    let size = size_of::<KernelUserTimes>() as u32;
    let s = imports::NtQueryInformationThread(h, th::TIMES, addr_of(&mut t), size, 0);
    if s != 0 {
        base::nt_error(s);
        return FALSE;
    }
    for (out, v) in
        [create, exit, kernel, user].into_iter().zip([t.create_time, t.exit_time, t.kernel_time, t.user_time])
    {
        write_u64(out, v as u64);
    }
    TRUE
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
pub extern "system" fn SetThreadIdealProcessorEx(h: SPtr, ideal: Ptr, previous: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let ideal = nt_types::wide(ideal);
    let previous = nt_types::wide(previous);
    let ideal = GuestPtr::<ProcessorNumber>::new(ideal);
    if ideal.is_null() || field!(ideal, ProcessorNumber.group).read() != 0 {
        return fail(err::INVALID_PARAMETER);
    }
    let prev = SetThreadIdealProcessor(nt_types::narrow(h), field!(ideal, ProcessorNumber.number).read() as u32);
    if prev == u32::MAX {
        return FALSE;
    }
    processor_number(previous, prev);
    TRUE
}

/// `BOOL GetThreadIdealProcessorEx(HANDLE hThread, PPROCESSOR_NUMBER lpIdealProcessor)`
#[unsafe(no_mangle)]
pub extern "system" fn GetThreadIdealProcessorEx(h: SPtr, ideal: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let ideal = nt_types::wide(ideal);
    // MAXIMUM_PROCESSORS asks for the current value without changing it.
    let cur = set_ideal(h, MAXIMUM_PROCESSORS);
    if cur == u32::MAX {
        return FALSE;
    }
    processor_number(ideal, cur);
    TRUE
}

/// `BOOL GetThreadIOPendingFlag(HANDLE hThread, PBOOL lpIOIsPending)`
#[unsafe(no_mangle)]
pub extern "system" fn GetThreadIOPendingFlag(h: SPtr, pending: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let pending = nt_types::wide(pending);
    let mut v = 0u32;
    let s = imports::NtQueryInformationThread(h, th::IS_IO_PENDING, addr_of(&mut v), 4, 0);
    if s != 0 {
        base::nt_error(s);
        return FALSE;
    }
    write_u32(pending, v);
    TRUE
}

/// `HRESULT_FROM_NT`, which sets `FACILITY_NT_BIT` on every status, success
/// included (D836): the thread description functions return 0x10000000, not
/// `S_OK`, when they succeed. a target program Part I asserts
/// SetThreadDescription's result nonzero.
fn hresult(s: u32) -> u32 {
    s | 0x1000_0000
}

/// `HRESULT SetThreadDescription(HANDLE hThread, PCWSTR lpThreadDescription)`
#[unsafe(no_mangle)]
pub extern "system" fn SetThreadDescription(h: SPtr, text: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let text = nt_types::wide(text);
    let mut us = base::unicode_string(text);
    us.maximum_length = us.length;
    hresult(imports::NtSetInformationThread(
        h,
        th::NAME_INFORMATION,
        addr_of(&mut us),
        size_of::<UnicodeString>() as u32,
    ))
}

/// `HRESULT GetThreadDescription(HANDLE hThread, PWSTR *ppszThreadDescription)`: a copy the
/// caller frees with `LocalFree`.
#[unsafe(no_mangle)]
pub extern "system" fn GetThreadDescription(h: SPtr, out: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let out = nt_types::wide(out);
    write_ptr(out, 0);
    let mut need = 0u32;
    let mut probe = UnicodeString::default();
    let size = size_of::<UnicodeString>() as u32;
    let s = imports::NtQueryInformationThread(h, th::NAME_INFORMATION, addr_of(&mut probe), size, addr_of(&mut need));
    let len = match s {
        0 => size,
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
    write_ptr(out, copy.into_raw());
    hresult(0)
}

/// `VOID GetCurrentThreadStackLimits(PULONG_PTR LowLimit, PULONG_PTR HighLimit)`
#[unsafe(no_mangle)]
pub extern "system" fn GetCurrentThreadStackLimits(low: Ptr, high: Ptr) {
    let low = nt_types::wide(low);
    let high = nt_types::wide(high);
    let t = ptr::this_teb();
    write_ptr(low, nt_types::wide(field!(t, Teb.deallocation_stack).read()));
    write_ptr(high, nt_types::wide(field!(t, Teb.stack_base).read()));
}

/// `BOOL SetThreadStackGuarantee(PULONG StackSizeInBytes)`: the stack is committed whole, so
/// any guarantee holds; the previous one (0) is returned.
#[unsafe(no_mangle)]
pub extern "system" fn SetThreadStackGuarantee(size: Ptr) -> u32 {
    let size = nt_types::wide(size);
    if size == 0 {
        return fail(err::INVALID_PARAMETER);
    }
    write_u32(size, 0);
    TRUE
}
