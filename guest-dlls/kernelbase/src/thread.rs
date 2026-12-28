//! Threads (M6, D1445): creation over `NtCreateThreadEx`, exit, the thread
//! queries and the scheduling hints, which the broker records and reports
//! back without applying them (D75).

use guest_common::field;
use nt_types::NtStatus;
use nt_types::abi::{
    ClientId, FileTime, GroupAffinity, KernelUserTimes, ObjectAttributes, ProcessorNumber, PsAttribute,
    PsAttributeList, SecurityAttributes, Teb, ThreadBasicInformation, UnicodeString,
};
use nt_types::sync::thread as th;

use crate::actctx::{Context, HActCtx};
use crate::answer::{HResult, NOACCESS, R, Win32, boolean, check, of_status, or, or_null, or_zero, success};
use crate::handle::Handle;
use crate::memory::LocalBlock;
use crate::nt::{self, CURRENT_PROCESS, CURRENT_THREAD, OBJ_INHERIT, Param, imports as ntdll, set_thread_information};
use crate::owned::Owned;
use crate::ptr::{self, FnPtr, GuestPtr, GuestSlice, Pod};
use crate::text::{Bytes, Text, touch_out, zeroed};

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

/// `LPTHREAD_START_ROUTINE`.
pub type Start = extern "system" fn(Param) -> u32;
/// `PAPCFUNC`.
pub type ApcRoutine = extern "system" fn(Param);
/// `PPS_APC_ROUTINE`, as [`dispatch_user_apc`] is one.
pub type Dispatcher = extern "system" fn(FnPtr<ApcRoutine>, Param, HActCtx);

// ------------------------------------------------------------ information

/// The information `class` of the thread, which is a `T`.
fn query<T: Pod + Default>(thread: Handle, class: u32) -> R<T> {
    nt::thread_information(thread, class).map_err(of_status)
}

/// `THREAD_BASIC_INFORMATION` of the thread.
pub(crate) fn basic(thread: Handle) -> R<ThreadBasicInformation> {
    query(thread, th::BASIC_INFORMATION)
}

// ------------------------------------------------------------ creation and exit

/// `PS_ATTRIBUTE`, whose answer goes to `to`.
fn attribute<T>(attribute: u64, to: &mut T) -> PsAttribute {
    PsAttribute {
        attribute: nt_types::narrow(attribute),
        size: size_of::<T>() as nt_types::Ptr,
        value: GuestPtr::of(to).arg(),
        return_length: 0,
    }
}

/// End the suspended thread that could not be started, for its creator to fail with
/// `status`.
fn abandon(thread: &Owned, status: NtStatus) -> NtStatus {
    ntdll::NtTerminateThread(thread.handle(), status.to_raw());
    status
}

fn create(
    process: Handle,
    security: GuestPtr<SecurityAttributes>,
    stack: usize,
    start: FnPtr<Start>,
    parameter: Param,
    flags: u32,
) -> R<(Owned, u32)> {
    if flags & !(CREATE_SUSPENDED | STACK_SIZE_PARAM_IS_A_RESERVATION) != 0 {
        return Err(Win32::INVALID_PARAMETER);
    }
    let (commit, reserve) = if flags & STACK_SIZE_PARAM_IS_A_RESERVATION != 0 { (0, stack) } else { (stack, 0) };
    let mut attributes = ObjectAttributes::new(0, nt::inherit(security));
    // A thread of this process starts with its creator's active context
    // (D315), pushed on its stack before it runs, in a frame that owns the
    // reference taken here (D685): the thread is created suspended and
    // resumed once the frame is there.
    let context = if process == CURRENT_PROCESS { Context::active() } else { None };
    let (mut id, mut teb) = (ClientId::default(), GuestPtr::<Teb>::null());
    // The client id's attribute, and the TEB's only with a context: the
    // list counts one or two (D689).
    let mut list = PsAttributeList {
        total_length: size_of::<PsAttributeList<1>>() as nt_types::Ptr,
        attributes: [attribute(th::ATTRIBUTE_CLIENT_ID, &mut id), PsAttribute::default()],
    };
    if context.is_some() {
        list.total_length += size_of::<PsAttribute>() as nt_types::Ptr;
        list.attributes[1] = attribute(th::ATTRIBUTE_TEB_ADDRESS, &mut teb);
    }
    let suspended = flags & CREATE_SUSPENDED != 0;
    let mut h = Handle::NULL;
    check(ntdll::NtCreateThreadEx(
        GuestPtr::of(&mut h),
        th::ALL_ACCESS,
        GuestPtr::of(&mut attributes),
        process,
        start,
        parameter,
        if suspended || context.is_some() { th::CREATE_SUSPENDED } else { 0 },
        0,
        commit,
        reserve,
        GuestPtr::of(&mut list),
    ))?;
    let thread = Owned::new(h);
    if let Some(context) = context {
        success(context.start_with(teb))
            .and_then(|()| match suspended {
                true => Ok(()),
                false => success(ntdll::NtResumeThread(h, GuestPtr::null())),
            })
            .or_else(|status| check(abandon(&thread, status)))?;
    }
    Ok((thread, nt_types::wide_s(id.unique_thread) as u32))
}

/// `LPPROC_THREAD_ATTRIBUTE_LIST`.
pub enum AttributeList {}

/// `HANDLE CreateRemoteThreadEx(HANDLE hProcess, LPSECURITY_ATTRIBUTES lpThreadAttributes,
/// SIZE_T dwStackSize, LPTHREAD_START_ROUTINE lpStartAddress, LPVOID lpParameter,
/// DWORD dwCreationFlags, LPPROC_THREAD_ATTRIBUTE_LIST lpAttributeList, LPDWORD lpThreadId)`.
/// Attribute lists are not supported. A bad `lpThreadId` faults when the thread is
/// there, and it runs, as on Windows (native run 52289337856).
#[unsafe(no_mangle)]
pub extern "system" fn CreateRemoteThreadEx(
    process: Handle,
    security: GuestPtr<SecurityAttributes>,
    stack: usize,
    start: FnPtr<Start>,
    parameter: Param,
    flags: u32,
    attributes: GuestPtr<AttributeList>,
    id: GuestPtr<u32>,
) -> Handle {
    if !attributes.is_null() {
        return or_null(Err(Win32::INVALID_PARAMETER));
    }
    or_null(create(process, security, stack, start, parameter, flags).map(|(thread, number)| {
        if !id.is_null() {
            id.write(number);
        }
        thread.into_handle()
    }))
}

/// `HANDLE CreateRemoteThread(HANDLE hProcess, LPSECURITY_ATTRIBUTES lpThreadAttributes,
/// SIZE_T dwStackSize, LPTHREAD_START_ROUTINE lpStartAddress, LPVOID lpParameter,
/// DWORD dwCreationFlags, LPDWORD lpThreadId)`
#[unsafe(no_mangle)]
pub extern "system" fn CreateRemoteThread(
    process: Handle,
    security: GuestPtr<SecurityAttributes>,
    stack: usize,
    start: FnPtr<Start>,
    parameter: Param,
    flags: u32,
    id: GuestPtr<u32>,
) -> Handle {
    CreateRemoteThreadEx(process, security, stack, start, parameter, flags, GuestPtr::null(), id)
}

/// `HANDLE CreateThread(LPSECURITY_ATTRIBUTES lpThreadAttributes, SIZE_T dwStackSize,
/// LPTHREAD_START_ROUTINE lpStartAddress, LPVOID lpParameter, DWORD dwCreationFlags,
/// LPDWORD lpThreadId)`
#[unsafe(no_mangle)]
pub extern "system" fn CreateThread(
    security: GuestPtr<SecurityAttributes>,
    stack: usize,
    start: FnPtr<Start>,
    parameter: Param,
    flags: u32,
    id: GuestPtr<u32>,
) -> Handle {
    CreateRemoteThreadEx(CURRENT_PROCESS, security, stack, start, parameter, flags, GuestPtr::null(), id)
}

/// End the calling thread with `code`, as `ExitThread` does: kernelbase
/// exports `ExitThread` as Windows' does, a forwarder to
/// `NTDLL.RtlExitUserThread` (D860).
pub fn exit_thread(code: u32) -> ! {
    ntdll::RtlExitUserThread(code);
    guest_common::rt::fail_fast(NtStatus::INTERNAL_ERROR)
}

/// `BOOL TerminateThread(HANDLE hThread, DWORD dwExitCode)`: a thread that
/// runs ends as soon as it leaves the runtime's code (D1106). One that has ended is
/// well too (native run 52289337856).
#[unsafe(no_mangle)]
pub extern "system" fn TerminateThread(thread: Handle, code: u32) -> u32 {
    if thread.is_null() {
        return boolean(Err(Win32::INVALID_HANDLE));
    }
    let status = ntdll::NtTerminateThread(thread, code);
    boolean(if status == NtStatus::THREAD_IS_TERMINATING { Ok(()) } else { check(status) })
}

/// The routine `QueueUserAPC` queues (D245): `pfnAPC(dwData)` on the
/// target thread, with the context that was active when it was queued (D315).
/// Windows' kernelbase queues ntdll's
/// `RtlDispatchAPC` the same way, so `pfnAPC` is only a value to the
/// runtime: it may be any guest address, and its module is not pinned.
extern "system" fn dispatch_user_apc(routine: FnPtr<ApcRoutine>, data: Param, context: HActCtx) {
    let call = || ptr::GuestFn::<ApcRoutine>::new(routine.addr()).call((data,));
    match Context::handed(context) {
        Some(context) => context.run(call),
        None => call(),
    }
}

/// `DWORD QueueUserAPC(PAPCFUNC pfnAPC, HANDLE hThread, ULONG_PTR dwData)`:
/// nonzero on success. The handle needs `THREAD_SET_CONTEXT`; a thread that
/// is exiting refuses with `ERROR_GEN_FAILURE`.
#[unsafe(no_mangle)]
pub extern "system" fn QueueUserAPC(routine: FnPtr<ApcRoutine>, thread: Handle, data: Param) -> u32 {
    let context = Context::active();
    let handed = context.as_ref().map_or(HActCtx::NULL, Context::handle);
    let dispatcher = FnPtr::of(dispatch_user_apc as Dispatcher);
    boolean(check(ntdll::NtQueueApcThread(thread, dispatcher, routine, data, handed)).map(|()| {
        // The APC's now.
        context.map(Context::into_handle);
    }))
}

/// `DWORD SuspendThread(HANDLE hThread)`: the previous suspend count, or
/// -1. A thread that runs has stopped once the call returns (D1106).
#[unsafe(no_mangle)]
pub extern "system" fn SuspendThread(thread: Handle) -> u32 {
    let mut before = 0;
    or(check(ntdll::NtSuspendThread(thread, GuestPtr::of(&mut before))).map(|()| before), u32::MAX)
}

/// `DWORD ResumeThread(HANDLE hThread)`
#[unsafe(no_mangle)]
pub extern "system" fn ResumeThread(thread: Handle) -> u32 {
    let mut before = 0;
    or(check(ntdll::NtResumeThread(thread, GuestPtr::of(&mut before))).map(|()| before), u32::MAX)
}

/// `HANDLE OpenThread(DWORD dwDesiredAccess, BOOL bInheritHandle, DWORD dwThreadId)`
#[unsafe(no_mangle)]
pub extern "system" fn OpenThread(access: u32, inherit: u32, id: u32) -> Handle {
    let mut attributes = ObjectAttributes::new(0, if inherit != 0 { OBJ_INHERIT } else { 0 });
    let mut id = ClientId { unique_process: 0, unique_thread: id as _ };
    let mut h = Handle::NULL;
    let (attributes, id) = (GuestPtr::of(&mut attributes), GuestPtr::of(&mut id));
    or_null(check(ntdll::NtOpenThread(GuestPtr::of(&mut h), access, attributes, id)).map(|()| h))
}

// ------------------------------------------------------------ queries

/// `BOOL GetExitCodeThread(HANDLE hThread, LPDWORD lpExitCode)`: `STILL_ACTIVE` while it runs.
#[unsafe(no_mangle)]
pub extern "system" fn GetExitCodeThread(thread: Handle, code: GuestPtr<u32>) -> u32 {
    boolean(basic(thread).map(|info| code.write(info.exit_status)))
}

/// `DWORD GetThreadId(HANDLE Thread)`: 0 on failure.
#[unsafe(no_mangle)]
pub extern "system" fn GetThreadId(thread: Handle) -> u32 {
    or_zero(basic(thread).map(|info| nt_types::wide(info.client_id.unique_thread) as u32))
}

/// `DWORD GetProcessIdOfThread(HANDLE Thread)`
#[unsafe(no_mangle)]
pub extern "system" fn GetProcessIdOfThread(thread: Handle) -> u32 {
    or_zero(basic(thread).map(|info| nt_types::wide(info.client_id.unique_process) as u32))
}

/// `int GetThreadPriority(HANDLE hThread)`
#[unsafe(no_mangle)]
pub extern "system" fn GetThreadPriority(thread: Handle) -> i32 {
    let priority = basic(thread).map(|info| match info.base_priority {
        p if p >= th::SATURATION => PRIORITY_TIME_CRITICAL,
        p if p <= -th::SATURATION => PRIORITY_IDLE,
        p => p,
    });
    or(priority, PRIORITY_ERROR_RETURN)
}

/// `BOOL SetThreadPriority(HANDLE hThread, int nPriority)`: 16 and -16 are 15 and -15
/// (native run 52289337856).
#[unsafe(no_mangle)]
pub extern "system" fn SetThreadPriority(thread: Handle, priority: i32) -> u32 {
    let increment = match priority {
        // Recorded nowhere: the host scheduler is not touched (D75).
        MODE_BACKGROUND_BEGIN | MODE_BACKGROUND_END if thread == CURRENT_THREAD => return 1,
        PRIORITY_TIME_CRITICAL | th::SATURATION => th::SATURATION,
        PRIORITY_IDLE | IDLE_SATURATION => IDLE_SATURATION,
        -2..=2 => priority,
        _ => return boolean(Err(Win32::INVALID_PARAMETER)),
    };
    boolean(check(set_thread_information(thread, th::BASE_PRIORITY, increment)))
}

const IDLE_SATURATION: i32 = -th::SATURATION;

/// `BOOL GetThreadPriorityBoost(HANDLE hThread, PBOOL pDisablePriorityBoost)`
#[unsafe(no_mangle)]
pub extern "system" fn GetThreadPriorityBoost(thread: Handle, disabled: GuestPtr<u32>) -> u32 {
    boolean(query(thread, th::PRIORITY_BOOST).map(|is: u32| disabled.write(is)))
}

/// `BOOL SetThreadPriorityBoost(HANDLE hThread, BOOL bDisablePriorityBoost)`
#[unsafe(no_mangle)]
pub extern "system" fn SetThreadPriorityBoost(thread: Handle, disable: u32) -> u32 {
    boolean(check(set_thread_information(thread, th::PRIORITY_BOOST, u32::from(disable != 0))))
}

/// Set which processors the thread runs on: the ones before.
fn set_affinity(thread: Handle, mask: nt_types::Ptr) -> R<nt_types::Ptr> {
    let before = basic(thread)?.affinity_mask;
    // `ThreadAffinityMask` takes 64 bits from 32-bit code too.
    check(set_thread_information(thread, th::AFFINITY_MASK, nt_types::wide(mask)))?;
    Ok(before)
}

/// `DWORD_PTR SetThreadAffinityMask(HANDLE hThread, DWORD_PTR dwThreadAffinityMask)`: the
/// previous mask, or 0.
#[unsafe(no_mangle)]
pub extern "system" fn SetThreadAffinityMask(thread: Handle, mask: nt_types::Ptr) -> nt_types::Ptr {
    or(set_affinity(thread, mask), 0)
}

/// `MAXIMUM_PROCESSORS` of the NT call, which asks for the current one.
const MAXIMUM_PROCESSORS: u32 = 64;

/// Set the ideal processor, or ask for it: the one before.
fn ideal(thread: Handle, processor: u32) -> R<u32> {
    let before = set_thread_information(thread, th::IDEAL_PROCESSOR, processor);
    // Its status is the number.
    if before.to_raw() & 0xC000_0000 == 0xC000_0000 { check(before).map(|()| 0) } else { Ok(before.to_raw()) }
}

/// `DWORD SetThreadIdealProcessor(HANDLE hThread, DWORD dwIdealProcessor)`: the previous
/// ideal processor, or -1. A number below 64 that no processor has is taken (native run
/// 52289337856), and changes nothing.
#[unsafe(no_mangle)]
pub extern "system" fn SetThreadIdealProcessor(thread: Handle, processor: u32) -> u32 {
    let before = match processor {
        // MAXIMUM_PROCESSORS, which asks for the current value: the bits of a
        // ULONG_PTR, so 32 from 32-bit code, and always 64 to the NT call.
        usize::BITS => ideal(thread, MAXIMUM_PROCESSORS),
        n @ 0..MAXIMUM_PROCESSORS => ideal(thread, n).or_else(|_| ideal(thread, MAXIMUM_PROCESSORS)),
        n => ideal(thread, n),
    };
    or(before, u32::MAX)
}

/// `BOOL SetThreadGroupAffinity(HANDLE hThread, const GROUP_AFFINITY
/// *GroupAffinity, PGROUP_AFFINITY PreviousGroupAffinity)` (D907): minwine
/// has one processor group, so the group must be 0 and the reserved words
/// zero (`ERROR_INVALID_PARAMETER`); the mask is set as
/// `SetThreadAffinityMask` sets it (recorded, not applied, D75), and an empty one
/// changes nothing. A NULL `GroupAffinity` is `ERROR_NOACCESS` (all native run
/// 52289337856).
#[unsafe(no_mangle)]
pub extern "system" fn SetThreadGroupAffinity(
    thread: Handle,
    affinity: GuestPtr<GroupAffinity>,
    previous: GuestPtr<GroupAffinity>,
) -> u32 {
    if affinity.is_null() {
        return boolean(Err(NOACCESS));
    }
    let to = affinity.read();
    if to.group != 0 || to.reserved0 | to.reserved1 | to.reserved2 != 0 {
        return boolean(Err(Win32::INVALID_PARAMETER));
    }
    touch_out(previous);
    let before =
        if to.mask == 0 { basic(thread).map(|info| info.affinity_mask) } else { set_affinity(thread, to.mask) };
    boolean(before.map(|mask| {
        if !previous.is_null() {
            previous.write(GroupAffinity { mask, ..Default::default() });
        }
    }))
}

/// `BOOL GetThreadTimes(HANDLE hThread, LPFILETIME lpCreationTime,
/// LPFILETIME lpExitTime, LPFILETIME lpKernelTime, LPFILETIME lpUserTime)`
/// (D907): `ThreadTimes`, as `GetProcessTimes` reads `ProcessTimes`; the
/// exit time is 0 while the thread runs.
#[unsafe(no_mangle)]
pub extern "system" fn GetThreadTimes(
    thread: Handle,
    created: GuestPtr<FileTime>,
    exited: GuestPtr<FileTime>,
    kernel: GuestPtr<FileTime>,
    user: GuestPtr<FileTime>,
) -> u32 {
    boolean(query(thread, th::TIMES).map(|t: KernelUserTimes| {
        created.write(FileTime::from_ticks(t.create_time as u64));
        exited.write(FileTime::from_ticks(t.exit_time as u64));
        kernel.write(FileTime::from_ticks(t.kernel_time as u64));
        user.write(FileTime::from_ticks(t.user_time as u64));
    }))
}

/// Processor `n` of group 0.
fn processor(n: u32) -> ProcessorNumber {
    ProcessorNumber { group: 0, number: n as u8, reserved: 0 }
}

/// `BOOL SetThreadIdealProcessorEx(HANDLE hThread, PPROCESSOR_NUMBER lpIdealProcessor,
/// PPROCESSOR_NUMBER lpPreviousIdealProcessor)`: group 0 only.
#[unsafe(no_mangle)]
pub extern "system" fn SetThreadIdealProcessorEx(
    thread: Handle,
    to: GuestPtr<ProcessorNumber>,
    previous: GuestPtr<ProcessorNumber>,
) -> u32 {
    let to = to.read();
    if to.group != 0 || to.reserved != 0 {
        return boolean(Err(Win32::INVALID_PARAMETER));
    }
    touch_out(previous);
    let number = if u32::from(to.number) == usize::BITS { MAXIMUM_PROCESSORS } else { to.number.into() };
    boolean(ideal(thread, number).map(|before| {
        if !previous.is_null() {
            previous.write(processor(before));
        }
    }))
}

/// `BOOL GetThreadIdealProcessorEx(HANDLE hThread, PPROCESSOR_NUMBER lpIdealProcessor)`
#[unsafe(no_mangle)]
pub extern "system" fn GetThreadIdealProcessorEx(thread: Handle, to: GuestPtr<ProcessorNumber>) -> u32 {
    // MAXIMUM_PROCESSORS asks for the current value without changing it.
    boolean(ideal(thread, MAXIMUM_PROCESSORS).map(|n| to.write(processor(n))))
}

/// `BOOL GetThreadIOPendingFlag(HANDLE hThread, PBOOL lpIOIsPending)`
#[unsafe(no_mangle)]
pub extern "system" fn GetThreadIOPendingFlag(thread: Handle, pending: GuestPtr<u32>) -> u32 {
    boolean(query(thread, th::IS_IO_PENDING).map(|is: u32| pending.write(is)))
}

/// `HRESULT SetThreadDescription(HANDLE hThread, PCWSTR lpThreadDescription)`. The
/// answer is `HRESULT_FROM_NT`'s, which sets `FACILITY_NT_BIT` on every status, success
/// included (D836): 0x10000000, not `S_OK`. A name that has no length of 16 bits is
/// `STATUS_NAME_TOO_LONG` (native run 52289337856); NULL takes the name away.
#[unsafe(no_mangle)]
pub extern "system" fn SetThreadDescription(thread: Handle, name: GuestPtr<u16>) -> HResult {
    let Ok(name) = Text::optional(name) else { return NtStatus::NO_MEMORY.into() };
    match nt::string(name.as_ref().map_or(&[], Text::units)) {
        Ok(name) => set_thread_information(thread, th::NAME_INFORMATION, name).into(),
        Err(status) => status.into(),
    }
}

/// `THREAD_NAME_INFORMATION` of the thread: a `UNICODE_STRING`, its text after it. The
/// name may change between the question how long it is and the next one.
fn name_information(thread: Handle) -> Result<Bytes, NtStatus> {
    let mut room = size_of::<UnicodeString>() + 0x80;
    loop {
        let mut info: Bytes = zeroed(room).map_err(|_| NtStatus::NO_MEMORY)?;
        let mut needed = 0;
        let (at, length) = (ptr::start_of_mut(&mut info), room as u32);
        match ntdll::NtQueryInformationThread(thread, th::NAME_INFORMATION, at, length, GuestPtr::of(&mut needed)) {
            NtStatus::SUCCESS => return Ok(info),
            NtStatus::BUFFER_TOO_SMALL if needed > length => room = needed as usize,
            status => return Err(status),
        }
    }
}

/// `HRESULT GetThreadDescription(HANDLE hThread, PWSTR *ppszThreadDescription)`: a copy the
/// caller frees with `LocalFree`.
#[unsafe(no_mangle)]
pub extern "system" fn GetThreadDescription(thread: Handle, to: GuestPtr<GuestPtr<u16>>) -> HResult {
    to.write(GuestPtr::null());
    let info = match name_information(thread) {
        Ok(info) => info,
        Err(status) => return status.into(),
    };
    let name = ptr::start_of(&info).cast::<UnicodeString>().read();
    let name = GuestSlice::new(GuestPtr::<u16>::from(name.buffer), usize::from(name.length) / 2);
    let Some(copy) = LocalBlock::from_units(name.iter()) else { return NtStatus::NO_MEMORY.into() };
    to.write(GuestPtr::new(copy.into_raw()));
    NtStatus::SUCCESS.into()
}

/// `VOID GetCurrentThreadStackLimits(PULONG_PTR LowLimit, PULONG_PTR HighLimit)`
#[unsafe(no_mangle)]
pub extern "system" fn GetCurrentThreadStackLimits(low: GuestPtr<GuestPtr<u8>>, high: GuestPtr<GuestPtr<u8>>) {
    let (bottom, top) = stack();
    low.write(bottom);
    high.write(top);
}

/// The calling thread's stack: its lowest address, and the one above it.
fn stack() -> (GuestPtr<u8>, GuestPtr<u8>) {
    let teb = ptr::this_teb();
    let at = |address| GuestPtr::new(nt_types::wide(address));
    (at(field!(teb, Teb.deallocation_stack).read()), at(field!(teb, Teb.stack_base).read()))
}

const PAGE: u32 = 0x1000;
/// The least that a program that asks for a guarantee gets (native run 52289337856).
const LEAST_GUARANTEE: u32 = if cfg!(target_pointer_width = "64") { 2 * PAGE } else { PAGE };

/// `BOOL SetThreadStackGuarantee(PULONG StackSizeInBytes)`: the stack is committed whole, so
/// any guarantee holds. It is told what was guaranteed; it grows, in pages, and never
/// shrinks, and 0 only asks (native run 52289337856). More than the stack has is
/// `ERROR_INVALID_PARAMETER` (observed for 2 GB).
#[unsafe(no_mangle)]
pub extern "system" fn SetThreadStackGuarantee(size: GuestPtr<u32>) -> u32 {
    let guaranteed = field!(ptr::this_teb(), Teb.guaranteed_stack_bytes);
    let (asked, before) = (size.read(), guaranteed.read());
    size.write(before);
    if asked == 0 {
        return 1;
    }
    let (bottom, top) = stack();
    match asked.checked_next_multiple_of(PAGE) {
        Some(bytes) if u64::from(bytes) < top.addr() - bottom.addr() => {
            guaranteed.write(before.max(bytes).max(LEAST_GUARANTEE));
            1
        }
        _ => boolean(Err(Win32::INVALID_PARAMETER)),
    }
}
