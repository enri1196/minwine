//! The thread pool's Win32 face (M6, D75). The pool is ntdll's (`Tp*`):
//! the functions whose signatures match are forwarders (`exports.def`);
//! these wrap the rest, turning statuses into the last error.

use core::sync::atomic::{AtomicU64, Ordering};

use guest_common::field;
use guest_common::pool::TpObject;
use nt_types::NtStatus;
use nt_types::abi::IoStatusBlock;

use crate::answer::{R, Win32, boolean, check, of_status, or};
use crate::handle::{FileHandle, Handle};
use crate::nt::{Param, imports as ntdll};
use crate::ptr::{FnPtr, GuestPtr, Pod};

guest_common::handle_types! {
    /// `PTP_POOL`.
    HPool;
    /// `PTP_WORK`.
    HWork;
    /// `PTP_TIMER`.
    HPoolTimer;
    /// `PTP_WAIT`.
    HPoolWait;
    /// `PTP_IO`: the address of a [`TpObject`].
    HPoolIo;
    /// `PTP_CLEANUP_GROUP`.
    HCleanupGroup;
    /// `PTP_CALLBACK_INSTANCE`: the callback that runs.
    HInstance;
    /// A timer queue, NULL for the process's own.
    HTimerQueue;
    /// A timer of a timer queue.
    HQueueTimer;
    /// The registration of `RegisterWaitForSingleObject`.
    HRegisteredWait;
}

/// `TP_CALLBACK_ENVIRON`, which only ntdll looks into.
#[derive(Debug)]
#[repr(C)]
pub struct CallbackEnviron([u8; 0]);

/// `TP_POOL_STACK_INFORMATION`, which only ntdll looks into.
#[derive(Debug)]
#[repr(C)]
pub struct StackInformation([usize; 2]);

/// `PTP_WORK_CALLBACK`, `PTP_TIMER_CALLBACK`, `PTP_WAIT_CALLBACK` (with the wait's
/// result) and `PTP_SIMPLE_CALLBACK`.
pub type WorkCallback = extern "system" fn(HInstance, Param, HWork);
pub type TimerCallback = extern "system" fn(HInstance, Param, HPoolTimer);
pub type WaitCallback = extern "system" fn(HInstance, Param, HPoolWait, u32);
pub type SimpleCallback = extern "system" fn(HInstance, Param);
/// ntdll's `PTP_IO_CALLBACK`, and `PTP_WIN32_IO_CALLBACK`, which has the error and the
/// bytes instead of the block; the third parameter is the `OVERLAPPED`.
pub type IoCallback = extern "system" fn(HInstance, Param, Param, GuestPtr<IoStatusBlock>, HPoolIo);
pub type Win32IoCallback = extern "system" fn(HInstance, Param, Param, Win32, usize, HPoolIo);
/// `WAITORTIMERCALLBACK`, whose second parameter says that the time ran out.
pub type WaitOrTimerCallback = extern "system" fn(Param, u8);
/// `LPTHREAD_START_ROUTINE`.
pub type WorkItem = extern "system" fn(Param) -> u32;

/// The object that `make` stores, or NULL with the last error set.
fn made<T: Pod>(none: T, make: impl FnOnce(GuestPtr<T>) -> NtStatus) -> T {
    let mut object = none;
    let done = check(make(GuestPtr::of(&mut object)));
    or(done.map(|()| object), none)
}

/// `PTP_POOL CreateThreadpool(PVOID reserved)`
#[unsafe(no_mangle)]
pub extern "system" fn CreateThreadpool(reserved: Param) -> HPool {
    made(HPool::NULL, |pool| ntdll::TpAllocPool(pool, reserved))
}

/// `BOOL SetThreadpoolThreadMinimum(PTP_POOL ptpp, DWORD cthrdMic)`
#[unsafe(no_mangle)]
pub extern "system" fn SetThreadpoolThreadMinimum(pool: HPool, min: u32) -> u32 {
    boolean(check(ntdll::TpSetPoolMinThreads(pool, min)))
}

/// `BOOL SetThreadpoolStackInformation(PTP_POOL ptpp, PTP_POOL_STACK_INFORMATION ptpsi)`
#[unsafe(no_mangle)]
pub extern "system" fn SetThreadpoolStackInformation(pool: HPool, info: GuestPtr<StackInformation>) -> u32 {
    boolean(check(ntdll::TpSetPoolStackInformation(pool, info)))
}

/// `BOOL QueryThreadpoolStackInformation(PTP_POOL ptpp, PTP_POOL_STACK_INFORMATION ptpsi)`
#[unsafe(no_mangle)]
pub extern "system" fn QueryThreadpoolStackInformation(pool: HPool, info: GuestPtr<StackInformation>) -> u32 {
    boolean(check(ntdll::TpQueryPoolStackInformation(pool, info)))
}

/// `PTP_WORK CreateThreadpoolWork(PTP_WORK_CALLBACK pfnwk, PVOID pv, PTP_CALLBACK_ENVIRON pcbe)`
#[unsafe(no_mangle)]
pub extern "system" fn CreateThreadpoolWork(
    callback: FnPtr<WorkCallback>,
    context: Param,
    environment: GuestPtr<CallbackEnviron>,
) -> HWork {
    made(HWork::NULL, |work| ntdll::TpAllocWork(work, callback, context, environment))
}

/// `PTP_TIMER CreateThreadpoolTimer(PTP_TIMER_CALLBACK pfnti, PVOID pv,
/// PTP_CALLBACK_ENVIRON pcbe)`
#[unsafe(no_mangle)]
pub extern "system" fn CreateThreadpoolTimer(
    callback: FnPtr<TimerCallback>,
    context: Param,
    environment: GuestPtr<CallbackEnviron>,
) -> HPoolTimer {
    made(HPoolTimer::NULL, |timer| ntdll::TpAllocTimer(timer, callback, context, environment))
}

/// `PTP_WAIT CreateThreadpoolWait(PTP_WAIT_CALLBACK pfnwa, PVOID pv, PTP_CALLBACK_ENVIRON pcbe)`
#[unsafe(no_mangle)]
pub extern "system" fn CreateThreadpoolWait(
    callback: FnPtr<WaitCallback>,
    context: Param,
    environment: GuestPtr<CallbackEnviron>,
) -> HPoolWait {
    made(HPoolWait::NULL, |wait| ntdll::TpAllocWait(wait, callback, context, environment))
}

/// The application's callback of an I/O object, which is kept in the object's
/// reserved word (D691).
fn win32_callback(io: HPoolIo) -> GuestPtr<FnPtr<Win32IoCallback>> {
    field!(GuestPtr::<TpObject>::new(io.wide()), TpObject.win32_callback).cast()
}

/// The native I/O callback kernelbase gives ntdll (D268): it calls the
/// application's `IoCompletionCallback(Instance, Context, Overlapped,
/// IoResult, NumberOfBytesTransferred, Io)` with the status as a
/// system error code (NO_ERROR on success). `iosb` is the block ntdll's
/// worker passes on its stack.
extern "system" fn io_callback(
    instance: HInstance,
    context: Param,
    overlapped: Param,
    iosb: GuestPtr<IoStatusBlock>,
    io: HPoolIo,
) {
    let result = match NtStatus(field!(iosb, IoStatusBlock.status).cast::<u32>().read()) {
        NtStatus::SUCCESS => Win32::SUCCESS,
        status => ntdll::RtlNtStatusToDosError(status),
    };
    let bytes = field!(iosb, IoStatusBlock.information).cast::<usize>().read();
    if let Some(callback) = win32_callback(io).read().get() {
        callback.call((instance, context, overlapped, result, bytes, io));
    }
}

/// `PTP_IO CreateThreadpoolIo(HANDLE fl, PTP_WIN32_IO_CALLBACK pfnio, PVOID pv,
/// PTP_CALLBACK_ENVIRON pcbe)`: the file is associated with the thread pool's port.
#[unsafe(no_mangle)]
pub extern "system" fn CreateThreadpoolIo(
    file: FileHandle,
    callback: FnPtr<Win32IoCallback>,
    context: Param,
    environment: GuestPtr<CallbackEnviron>,
) -> HPoolIo {
    if callback.is_null() {
        return or(Err(Win32::INVALID_PARAMETER), HPoolIo::NULL);
    }
    let native = FnPtr::of(io_callback as IoCallback);
    let io = made(HPoolIo::NULL, |io| ntdll::TpAllocIoCompletion(io, file, native, context, environment));
    if !io.is_null() {
        // No operation is started before the program has the object, and a packet of
        // another calls nothing.
        win32_callback(io).write(callback);
    }
    io
}

/// `PTP_CLEANUP_GROUP CreateThreadpoolCleanupGroup(void)`
#[unsafe(no_mangle)]
pub extern "system" fn CreateThreadpoolCleanupGroup() -> HCleanupGroup {
    made(HCleanupGroup::NULL, ntdll::TpAllocCleanupGroup)
}

/// `BOOL TrySubmitThreadpoolCallback(PTP_SIMPLE_CALLBACK pfns, PVOID pv,
/// PTP_CALLBACK_ENVIRON pcbe)`
#[unsafe(no_mangle)]
pub extern "system" fn TrySubmitThreadpoolCallback(
    callback: FnPtr<SimpleCallback>,
    context: Param,
    environment: GuestPtr<CallbackEnviron>,
) -> u32 {
    boolean(check(ntdll::TpSimpleTryPost(callback, context, environment)))
}

/// `BOOL CallbackMayRunLong(PTP_CALLBACK_INSTANCE pci)`
#[unsafe(no_mangle)]
pub extern "system" fn CallbackMayRunLong(instance: HInstance) -> u32 {
    boolean(check(ntdll::TpCallbackMayRunLong(instance)))
}

// ------------------------------------------------------------ the legacy pool

/// `BOOL QueueUserWorkItem(LPTHREAD_START_ROUTINE Function, PVOID Context, ULONG Flags)`: on
/// the default pool; the flags are hints.
#[unsafe(no_mangle)]
pub extern "system" fn QueueUserWorkItem(function: FnPtr<WorkItem>, context: Param, flags: u32) -> u32 {
    boolean(check(ntdll::RtlQueueWorkItem(function, context, flags)))
}

fn register(
    object: Handle,
    callback: FnPtr<WaitOrTimerCallback>,
    context: Param,
    ms: u32,
    flags: u32,
    out: GuestPtr<HRegisteredWait>,
) -> R<()> {
    if callback.is_null() || matches!(object.wide() as i64, -2..=0) {
        return Err(Win32::INVALID_PARAMETER);
    }
    // A bad place, NULL too, raises before anything waits.
    out.probe_write();
    check(ntdll::RtlRegisterWait(out, object, callback, context, ms, flags))
}

/// `BOOL RegisterWaitForSingleObject(PHANDLE phNewWaitObject, HANDLE hObject,
/// WAITORTIMERCALLBACK Callback, PVOID Context, ULONG dwMilliseconds, ULONG dwFlags)`.
/// A NULL handle and the current process's pseudo handle are
/// `ERROR_INVALID_PARAMETER`, where a handle that names nothing ends the
/// program (native run 51756426351, `child-wait-*`, D1261), and so is the current
/// thread's. No place for the registration is an access violation (native run
/// 52289337856).
#[unsafe(no_mangle)]
pub extern "system" fn RegisterWaitForSingleObject(
    out: GuestPtr<HRegisteredWait>,
    object: Handle,
    callback: FnPtr<WaitOrTimerCallback>,
    context: Param,
    ms: u32,
    flags: u32,
) -> u32 {
    boolean(register(object, callback, context, ms, flags, out))
}

/// `HANDLE RegisterWaitForSingleObjectEx(HANDLE hObject, WAITORTIMERCALLBACK
/// Callback, PVOID Context, ULONG dwMilliseconds, ULONG dwFlags)`: the
/// registration returned rather than stored, NULL on failure. Learn has no
/// page of it: the prototype is Windows 8's `winbase.h`'s, the same
/// behaviour as [`RegisterWaitForSingleObject`]'s is inferred.
#[unsafe(no_mangle)]
pub extern "system" fn RegisterWaitForSingleObjectEx(
    object: Handle,
    callback: FnPtr<WaitOrTimerCallback>,
    context: Param,
    ms: u32,
    flags: u32,
) -> HRegisteredWait {
    let mut wait = HRegisteredWait::NULL;
    let done = register(object, callback, context, ms, flags, GuestPtr::of(&mut wait));
    or(done.map(|()| wait), HRegisteredWait::NULL)
}

/// `BOOL UnregisterWaitEx(HANDLE WaitHandle, HANDLE CompletionEvent)`: with a
/// callback running and no blocking asked for, FALSE and `ERROR_IO_PENDING`,
/// which "does not indicate that the function has failed" (Learn). NULL is
/// `ERROR_INVALID_HANDLE` (native run 51923981536 has it of `UnregisterWait`,
/// which this is with no event).
#[unsafe(no_mangle)]
pub extern "system" fn UnregisterWaitEx(wait: HRegisteredWait, event: Handle) -> u32 {
    if wait.is_null() {
        return boolean(Err(Win32::INVALID_HANDLE));
    }
    boolean(deleted(ntdll::RtlDeregisterWaitEx(wait, event)))
}

/// `BOOL UnregisterWait(HANDLE WaitHandle)`
#[unsafe(no_mangle)]
pub extern "system" fn UnregisterWait(wait: HRegisteredWait) -> u32 {
    UnregisterWaitEx(wait, Handle::NULL)
}

// ------------------------------------------------------------ timer queues (M9 Task 08 follow-up, D346)

/// The process's default timer queue, 0 until a timer is made in it.
static DEFAULT_QUEUE: AtomicU64 = AtomicU64::new(0);

/// `queue`, or the default queue for NULL, which is made on first use.
fn queue_of(queue: HTimerQueue) -> R<HTimerQueue> {
    if let Ok(queue) = queue_there(queue) {
        return Ok(queue);
    }
    let mut new = HTimerQueue::NULL;
    check(ntdll::RtlCreateTimerQueue(GuestPtr::of(&mut new)))?;
    match DEFAULT_QUEUE.compare_exchange(0, new.wide(), Ordering::AcqRel, Ordering::Acquire) {
        Ok(_) => Ok(new),
        Err(other) => {
            ntdll::RtlDeleteTimerQueueEx(new, Handle::NULL);
            Ok(HTimerQueue::from_wide(other))
        }
    }
}

/// As [`queue_of`], but without a default queue `ERROR_INVALID_PARAMETER`: a timer
/// cannot be in it (native run 52289337856; that it is for this reason is inferred).
fn queue_there(queue: HTimerQueue) -> R<HTimerQueue> {
    let queue = if queue.is_null() { HTimerQueue::from_wide(DEFAULT_QUEUE.load(Ordering::Acquire)) } else { queue };
    if queue.is_null() { Err(Win32::INVALID_PARAMETER) } else { Ok(queue) }
}

/// `STATUS_PENDING` (a callback still runs) is FALSE with ERROR_IO_PENDING
/// (timer probe run r1 qd-*); other failures their error.
fn deleted(status: NtStatus) -> R<()> {
    if status == NtStatus::SUCCESS { Ok(()) } else { Err(of_status(status)) }
}

/// `HANDLE CreateTimerQueue(void)`
#[unsafe(no_mangle)]
pub extern "system" fn CreateTimerQueue() -> HTimerQueue {
    made(HTimerQueue::NULL, ntdll::RtlCreateTimerQueue)
}

/// `BOOL CreateTimerQueueTimer(PHANDLE phNewTimer, HANDLE TimerQueue,
/// WAITORTIMERCALLBACK Callback, PVOID Parameter, DWORD DueTime, DWORD
/// Period, ULONG Flags)`: no place for the timer is an access violation (native run
/// 52289337856), before there is one.
#[unsafe(no_mangle)]
pub extern "system" fn CreateTimerQueueTimer(
    out: GuestPtr<HQueueTimer>,
    queue: HTimerQueue,
    callback: FnPtr<WaitOrTimerCallback>,
    parameter: Param,
    due: u32,
    period: u32,
    flags: u32,
) -> u32 {
    out.probe_write();
    boolean(
        queue_of(queue)
            .and_then(|queue| check(ntdll::RtlCreateTimer(queue, out, callback, parameter, due, period, flags))),
    )
}

/// `BOOL ChangeTimerQueueTimer(HANDLE TimerQueue, HANDLE Timer, ULONG
/// DueTime, ULONG Period)`
#[unsafe(no_mangle)]
pub extern "system" fn ChangeTimerQueueTimer(queue: HTimerQueue, timer: HQueueTimer, due: u32, period: u32) -> u32 {
    boolean(queue_there(queue).and_then(|queue| check(ntdll::RtlUpdateTimer(queue, timer, due, period))))
}

/// `BOOL DeleteTimerQueueTimer(HANDLE TimerQueue, HANDLE Timer, HANDLE
/// CompletionEvent)`
#[unsafe(no_mangle)]
pub extern "system" fn DeleteTimerQueueTimer(queue: HTimerQueue, timer: HQueueTimer, event: Handle) -> u32 {
    boolean(queue_there(queue).and_then(|queue| deleted(ntdll::RtlDeleteTimer(queue, timer, event))))
}

/// `BOOL DeleteTimerQueueEx(HANDLE TimerQueue, HANDLE CompletionEvent)`: a
/// NULL queue is ERROR_INVALID_HANDLE (run r2 q-delete-queue-ex-null).
#[unsafe(no_mangle)]
pub extern "system" fn DeleteTimerQueueEx(queue: HTimerQueue, event: Handle) -> u32 {
    if queue.is_null() {
        return boolean(Err(Win32::INVALID_HANDLE));
    }
    boolean(deleted(ntdll::RtlDeleteTimerQueueEx(queue, event)))
}

/// `BOOL DeleteTimerQueue(HANDLE TimerQueue)`: the Ex form with no event.
#[unsafe(no_mangle)]
pub extern "system" fn DeleteTimerQueue(queue: HTimerQueue) -> u32 {
    DeleteTimerQueueEx(queue, Handle::NULL)
}
