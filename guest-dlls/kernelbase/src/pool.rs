//! The thread pool's Win32 face (M6, D75). The pool is ntdll's (`Tp*`):
//! the functions whose signatures match are forwarders (`exports.def`);
//! these wrap the rest, turning statuses into the last error, and build
//! `QueueUserWorkItem` and `RegisterWaitForSingleObject` on the pool.

use core::mem::size_of;

use guest_common::field;
use guest_common::pool::TpObject;
use guest_common::ptr::{GuestPtr, addr_of, call1, call2, call6, write_ptr};
use nt_types::abi::IoStatusBlock;

use crate::base::{self, FALSE, INVALID_HANDLE_VALUE, TRUE, err};
use crate::imports::{self, HeapBlock};
use nt_types::{Ptr, SPtr};

/// A pointer for an `NTSTATUS` and its object: the object, or NULL with
/// the last error set.
fn object(s: u32, o: u64) -> u64 {
    if s != 0 {
        base::nt_error(s);
        return 0;
    }
    o
}

/// `PTP_POOL CreateThreadpool(PVOID reserved)`
#[unsafe(no_mangle)]
pub extern "system" fn CreateThreadpool(reserved: Ptr) -> u64 {
    let reserved = nt_types::wide(reserved);
    let mut p = 0u64;
    object(imports::TpAllocPool(addr_of(&mut p), reserved), p)
}

/// `BOOL SetThreadpoolThreadMinimum(PTP_POOL ptpp, DWORD cthrdMic)`
#[unsafe(no_mangle)]
pub extern "system" fn SetThreadpoolThreadMinimum(p: SPtr, min: u32) -> u32 {
    let p = nt_types::wide_s(p);
    base::bool_of(imports::TpSetPoolMinThreads(p, min))
}

/// `BOOL SetThreadpoolStackInformation(PTP_POOL ptpp, PTP_POOL_STACK_INFORMATION ptpsi)`
#[unsafe(no_mangle)]
pub extern "system" fn SetThreadpoolStackInformation(p: SPtr, info: Ptr) -> u32 {
    let p = nt_types::wide_s(p);
    let info = nt_types::wide(info);
    base::bool_of(imports::TpSetPoolStackInformation(p, info))
}

/// `BOOL QueryThreadpoolStackInformation(PTP_POOL ptpp, PTP_POOL_STACK_INFORMATION ptpsi)`
#[unsafe(no_mangle)]
pub extern "system" fn QueryThreadpoolStackInformation(p: SPtr, info: Ptr) -> u32 {
    let p = nt_types::wide_s(p);
    let info = nt_types::wide(info);
    base::bool_of(imports::TpQueryPoolStackInformation(p, info))
}

/// `PTP_WORK CreateThreadpoolWork(PTP_WORK_CALLBACK pfnwk, PVOID pv, PTP_CALLBACK_ENVIRON pcbe)`
#[unsafe(no_mangle)]
pub extern "system" fn CreateThreadpoolWork(callback: Ptr, context: Ptr, env: Ptr) -> u64 {
    let callback = nt_types::wide(callback);
    let context = nt_types::wide(context);
    let env = nt_types::wide(env);
    let mut o = 0u64;
    object(imports::TpAllocWork(addr_of(&mut o), callback, context, env), o)
}

/// `PTP_TIMER CreateThreadpoolTimer(PTP_TIMER_CALLBACK pfnti, PVOID pv,
/// PTP_CALLBACK_ENVIRON pcbe)`
#[unsafe(no_mangle)]
pub extern "system" fn CreateThreadpoolTimer(callback: Ptr, context: Ptr, env: Ptr) -> u64 {
    let callback = nt_types::wide(callback);
    let context = nt_types::wide(context);
    let env = nt_types::wide(env);
    let mut o = 0u64;
    object(imports::TpAllocTimer(addr_of(&mut o), callback, context, env), o)
}

/// `PTP_WAIT CreateThreadpoolWait(PTP_WAIT_CALLBACK pfnwa, PVOID pv, PTP_CALLBACK_ENVIRON pcbe)`
#[unsafe(no_mangle)]
pub extern "system" fn CreateThreadpoolWait(callback: Ptr, context: Ptr, env: Ptr) -> u64 {
    let callback = nt_types::wide(callback);
    let context = nt_types::wide(context);
    let env = nt_types::wide(env);
    let mut o = 0u64;
    object(imports::TpAllocWait(addr_of(&mut o), callback, context, env), o)
}

/// The native I/O callback kernelbase gives ntdll (D268): it calls the
/// application's `IoCompletionCallback(Instance, Context, Overlapped,
/// IoResult, NumberOfBytesTransferred, Io)`, stored in the object's
/// reserved word (`TpObject::win32_callback`, D691), with the status as a
/// system error code (NO_ERROR on success). `iosb` is the block ntdll's
/// worker passes on its stack.
extern "system" fn io_callback(instance: Ptr, context: Ptr, overlapped: Ptr, iosb: Ptr, io: Ptr) {
    let (instance, context, overlapped, iosb, io) = (
        nt_types::wide(instance),
        nt_types::wide(context),
        nt_types::wide(overlapped),
        nt_types::wide(iosb),
        nt_types::wide(io),
    );
    let iosb = GuestPtr::<IoStatusBlock>::new(iosb);
    let status = field!(iosb, IoStatusBlock.status).cast::<u32>().read();
    let result = if status == 0 { 0 } else { imports::RtlNtStatusToDosError(status) };
    let callback = field!(GuestPtr::<TpObject>::new(io), TpObject.win32_callback).read();
    call6(
        callback,
        instance,
        context,
        overlapped,
        result as u64,
        nt_types::wide(field!(iosb, IoStatusBlock.information).read()),
        io,
    );
}

/// `PTP_IO CreateThreadpoolIo(HANDLE fl, PTP_WIN32_IO_CALLBACK pfnio, PVOID pv,
/// PTP_CALLBACK_ENVIRON pcbe)`: the file is associated with the thread pool's port.
#[unsafe(no_mangle)]
pub extern "system" fn CreateThreadpoolIo(file: SPtr, callback: Ptr, context: Ptr, env: Ptr) -> u64 {
    let file = nt_types::wide_s(file);
    let callback = nt_types::wide(callback);
    let context = nt_types::wide(context);
    let env = nt_types::wide(env);
    if callback == 0 {
        base::set_error(err::INVALID_PARAMETER);
        return 0;
    }
    let mut o = 0u64;
    let s = imports::TpAllocIoCompletion(addr_of(&mut o), file, io_callback as *const () as u64, context, env);
    let o = object(s, o);
    if o != 0 {
        field!(GuestPtr::<TpObject>::new(o), TpObject.win32_callback).write(callback);
    }
    o
}

/// `PTP_CLEANUP_GROUP CreateThreadpoolCleanupGroup(void)`
#[unsafe(no_mangle)]
pub extern "system" fn CreateThreadpoolCleanupGroup() -> u64 {
    let mut g = 0u64;
    object(imports::TpAllocCleanupGroup(addr_of(&mut g)), g)
}

/// `BOOL TrySubmitThreadpoolCallback(PTP_SIMPLE_CALLBACK pfns, PVOID pv,
/// PTP_CALLBACK_ENVIRON pcbe)`
#[unsafe(no_mangle)]
pub extern "system" fn TrySubmitThreadpoolCallback(callback: Ptr, context: Ptr, env: Ptr) -> u32 {
    let callback = nt_types::wide(callback);
    let context = nt_types::wide(context);
    let env = nt_types::wide(env);
    base::bool_of(imports::TpSimpleTryPost(callback, context, env))
}

/// `BOOL CallbackMayRunLong(PTP_CALLBACK_INSTANCE pci)`
#[unsafe(no_mangle)]
pub extern "system" fn CallbackMayRunLong(instance: Ptr) -> u32 {
    let instance = nt_types::wide(instance);
    base::bool_of(imports::TpCallbackMayRunLong(instance))
}

// ------------------------------------------------------------ the legacy pool

nt_types::abi_struct! {
    #[layout(size = 16, no_padding)]
    /// The closure `QueueUserWorkItem` posts: a process-heap block a program
    /// can see in a heap walk (D688 rule 3), which ntdll passes back unread as
    /// the simple callback's context.
    #[repr(C)]
    struct WorkItem {
        function: u64 = 0,
        context: u64 = 8,
    }
}

/// The simple callback behind `QueueUserWorkItem`: `Function(Context)`,
/// then the closure goes.
extern "system" fn work_item(_instance: Ptr, c: Ptr) {
    let c = nt_types::wide(c);
    // The closure `QueueUserWorkItem` posted is the callback's.
    let closure = HeapBlock::from_raw(c);
    let c = GuestPtr::<WorkItem>::new(c);
    let (f, ctx) = (field!(c, WorkItem.function).read(), field!(c, WorkItem.context).read());
    drop(closure);
    call1(f, ctx);
}

/// `BOOL QueueUserWorkItem(LPTHREAD_START_ROUTINE Function, PVOID Context, ULONG Flags)`: on
/// the default pool; the flags are hints.
#[unsafe(no_mangle)]
pub extern "system" fn QueueUserWorkItem(f: Ptr, ctx: Ptr, _flags: u32) -> u32 {
    let f = nt_types::wide(f);
    let ctx = nt_types::wide(ctx);
    let Some(c) = HeapBlock::new(size_of::<WorkItem>() as u64) else {
        return base::fail(err::NOT_ENOUGH_MEMORY);
    };
    let item = GuestPtr::<WorkItem>::new(c.addr());
    field!(item, WorkItem.function).write(f);
    field!(item, WorkItem.context).write(ctx);
    let s = imports::TpSimpleTryPost(work_item as *const () as u64, c.addr(), 0);
    if s != 0 {
        base::nt_error(s);
        return FALSE;
    }
    // Posted: `work_item` takes it.
    let _ = c.into_raw();
    TRUE
}

/// `WT_EXECUTEONLYONCE`.
const WT_EXECUTEONLYONCE: u64 = 0x8;
const WAIT_TIMEOUT: u64 = 258;

nt_types::abi_struct! {
    #[layout(size = 64, no_padding)]
    /// A registered wait: a 64-byte process-heap block a program can see in a
    /// heap walk, whose address is the wait handle `RegisterWaitForSingleObject`
    /// returns and ntdll's wait callback context (D688 rules 3 and 4). It has
    /// no magic: `UnregisterWaitEx` takes the handle as it is. The pool's worker
    /// and the unregistering thread both touch it, so it is reached through
    /// field projections only (rule 1).
    #[repr(C)]
    struct RegisteredWait {
        callback: u64 = 0,
        context: u64 = 8,
        flags: u64 = 16,
        /// The pool wait.
        wait: u64 = 24,
        handle: u64 = 32,
        /// The timeout (ms).
        ms: u64 = 40,
        /// The thread running its callback (0 when none), and whether that
        /// callback frees the registration when it returns.
        running: u64 = 48,
        free_after: u64 = 56,
    }
}

type Reg = GuestPtr<RegisteredWait>;

fn thread_id() -> u64 {
    crate::process::GetCurrentThreadId() as u64
}

/// Arm a registered wait's pool wait again.
fn arm(r: Reg) {
    let ms = field!(r, RegisteredWait.ms).read() as u32;
    let mut li = -(ms as i64) * 10_000;
    let t = if ms == u32::MAX { 0 } else { addr_of(&mut li) };
    imports::TpSetWait(field!(r, RegisteredWait.wait).read(), field!(r, RegisteredWait.handle).read(), t);
}

/// The pool callback behind a registered wait: `Callback(Context, TimedOut)`, then the wait
/// is armed again unless it runs once.
extern "system" fn wait_item(_instance: Ptr, r: Ptr, _wait: Ptr, result: u32) {
    let r = nt_types::wide(r);
    let r = Reg::new(r);
    field!(r, RegisteredWait.running).write(thread_id());
    let (callback, context) = (field!(r, RegisteredWait.callback).read(), field!(r, RegisteredWait.context).read());
    call2(callback, context, (u64::from(result) == WAIT_TIMEOUT) as u64);
    field!(r, RegisteredWait.running).write(0);
    if field!(r, RegisteredWait.free_after).read() != 0 {
        // Unregistered from inside the callback.
        drop(HeapBlock::from_raw(r.addr()));
    } else if field!(r, RegisteredWait.flags).read() & WT_EXECUTEONLYONCE == 0 {
        arm(r);
    }
}

/// `BOOL RegisterWaitForSingleObject(PHANDLE phNewWaitObject, HANDLE hObject,
/// WAITORTIMERCALLBACK Callback, PVOID Context, ULONG dwMilliseconds, ULONG dwFlags)`.
/// A NULL handle and the current process's pseudo handle are
/// `ERROR_INVALID_PARAMETER`, where a handle that names nothing ends the
/// program (native run 51756426351, `child-wait-*`, D1261); that the current
/// thread's is refused too is inferred.
#[unsafe(no_mangle)]
pub extern "system" fn RegisterWaitForSingleObject(
    out: Ptr,
    h: SPtr,
    callback: Ptr,
    ctx: Ptr,
    ms: u32,
    flags: u32,
) -> u32 {
    let out = nt_types::wide(out);
    let h = nt_types::wide_s(h);
    let callback = nt_types::wide(callback);
    let ctx = nt_types::wide(ctx);
    if out == 0 || callback == 0 || matches!(h as i64, -2..=0) {
        return base::fail(err::INVALID_PARAMETER);
    }
    let Some(registration) = HeapBlock::new_zeroed(size_of::<RegisteredWait>() as u64) else {
        return base::fail(err::NOT_ENOUGH_MEMORY);
    };
    let r = Reg::new(registration.addr());
    field!(r, RegisteredWait.callback).write(callback);
    field!(r, RegisteredWait.context).write(ctx);
    field!(r, RegisteredWait.flags).write(flags as u64);
    field!(r, RegisteredWait.handle).write(h);
    field!(r, RegisteredWait.ms).write(ms as u64);
    let mut w = 0u64;
    let s = imports::TpAllocWait(addr_of(&mut w), wait_item as *const () as u64, r.addr(), 0);
    if s != 0 {
        base::nt_error(s);
        return FALSE;
    }
    field!(r, RegisteredWait.wait).write(w);
    // The program's handle until `UnregisterWaitEx`.
    write_ptr(out, registration.into_raw());
    arm(r);
    TRUE
}

/// `HANDLE RegisterWaitForSingleObjectEx(HANDLE hObject, WAITORTIMERCALLBACK
/// Callback, PVOID Context, ULONG dwMilliseconds, ULONG dwFlags)`: the
/// registration returned rather than stored, NULL on failure. Learn has no
/// page of it: the prototype is Windows 8's `winbase.h`'s, the same
/// behaviour as [`RegisterWaitForSingleObject`]'s is inferred.
#[unsafe(no_mangle)]
pub extern "system" fn RegisterWaitForSingleObjectEx(h: SPtr, callback: Ptr, ctx: Ptr, ms: u32, flags: u32) -> u64 {
    let h = nt_types::wide_s(h);
    let callback = nt_types::wide(callback);
    let ctx = nt_types::wide(ctx);
    let mut out = 0u64;
    if RegisterWaitForSingleObject(
        nt_types::narrow(addr_of(&mut out)),
        nt_types::narrow(h),
        nt_types::narrow(callback),
        nt_types::narrow(ctx),
        ms,
        flags,
    ) == 0
    {
        0
    } else {
        out
    }
}

/// `BOOL UnregisterWaitEx(HANDLE WaitHandle, HANDLE CompletionEvent)`: no more callbacks.
/// Running ones are waited for (unless this is one of them, which then
/// frees the registration itself); an event is set once they are done.
#[unsafe(no_mangle)]
pub extern "system" fn UnregisterWaitEx(r: SPtr, event: SPtr) -> u32 {
    let r = nt_types::wide_s(r);
    let event = nt_types::wide_s(event);
    if r == 0 {
        return base::fail(err::INVALID_HANDLE);
    }
    let r = Reg::new(r);
    // A callback still running must not arm the wait again.
    let flags = field!(r, RegisteredWait.flags);
    flags.write(flags.read() | WT_EXECUTEONLYONCE);
    let w = field!(r, RegisteredWait.wait).read();
    imports::TpSetWait(w, 0, 0);
    let inside = field!(r, RegisteredWait.running).read() == thread_id();
    if !inside {
        imports::TpWaitForWait(w, TRUE);
    }
    if event != 0 && event != INVALID_HANDLE_VALUE {
        imports::NtSetEvent(event, 0);
    }
    imports::TpReleaseWait(w);
    if inside {
        field!(r, RegisteredWait.free_after).write(1);
    } else {
        drop(HeapBlock::from_raw(r.addr()));
    }
    TRUE
}

/// `BOOL UnregisterWait(HANDLE WaitHandle)`
#[unsafe(no_mangle)]
pub extern "system" fn UnregisterWait(r: SPtr) -> u32 {
    let r = nt_types::wide_s(r);
    UnregisterWaitEx(nt_types::narrow(r), 0)
}

// ------------------------------------------------------------ timer queues (M9 Task 08 follow-up, D346)

/// The process's default timer queue, made on first use (a NULL queue),
/// as kernel32's is.
static DEFAULT_QUEUE: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);

fn default_queue() -> u64 {
    use core::sync::atomic::Ordering;
    let q = DEFAULT_QUEUE.load(Ordering::Acquire);
    if q != 0 {
        return q;
    }
    let mut made = 0u64;
    if imports::RtlCreateTimerQueue(addr_of(&mut made)) != 0 {
        return 0;
    }
    match DEFAULT_QUEUE.compare_exchange(0, made, Ordering::AcqRel, Ordering::Acquire) {
        Ok(_) => made,
        Err(other) => {
            imports::RtlDeleteTimerQueueEx(made, 0);
            other
        }
    }
}

/// A queue argument: NULL is the default queue.
fn queue_of(q: u64) -> u64 {
    if q == 0 { default_queue() } else { q }
}

/// `STATUS_PENDING` (a callback still runs) is FALSE with ERROR_IO_PENDING
/// (timer probe run r1 qd-*); other failures their error.
fn delete_result(s: u32) -> u32 {
    if s == 0 { TRUE } else { base::fail(imports::RtlNtStatusToDosError(s)) }
}

/// `HANDLE CreateTimerQueue(void)`
#[unsafe(no_mangle)]
pub extern "system" fn CreateTimerQueue() -> u64 {
    let mut q = 0u64;
    object(imports::RtlCreateTimerQueue(addr_of(&mut q)), q)
}

/// `BOOL CreateTimerQueueTimer(PHANDLE phNewTimer, HANDLE TimerQueue,
/// WAITORTIMERCALLBACK Callback, PVOID Parameter, DWORD DueTime, DWORD
/// Period, ULONG Flags)`
#[unsafe(no_mangle)]
pub extern "system" fn CreateTimerQueueTimer(
    out: Ptr,
    queue: SPtr,
    callback: Ptr,
    parameter: Ptr,
    due: u32,
    period: u32,
    flags: u32,
) -> u32 {
    let out = nt_types::wide(out);
    let queue = nt_types::wide_s(queue);
    let callback = nt_types::wide(callback);
    let parameter = nt_types::wide(parameter);
    let q = queue_of(queue);
    if q == 0 {
        return base::fail(err::NOT_ENOUGH_MEMORY);
    }
    base::bool_of(imports::RtlCreateTimer(q, out, callback, parameter, due, period, flags))
}

/// `BOOL ChangeTimerQueueTimer(HANDLE TimerQueue, HANDLE Timer, ULONG
/// DueTime, ULONG Period)`
#[unsafe(no_mangle)]
pub extern "system" fn ChangeTimerQueueTimer(queue: SPtr, timer: SPtr, due: u32, period: u32) -> u32 {
    let queue = nt_types::wide_s(queue);
    let timer = nt_types::wide_s(timer);
    base::bool_of(imports::RtlUpdateTimer(queue_of(queue), timer, due, period))
}

/// `BOOL DeleteTimerQueueTimer(HANDLE TimerQueue, HANDLE Timer, HANDLE
/// CompletionEvent)`
#[unsafe(no_mangle)]
pub extern "system" fn DeleteTimerQueueTimer(queue: SPtr, timer: SPtr, event: SPtr) -> u32 {
    let queue = nt_types::wide_s(queue);
    let timer = nt_types::wide_s(timer);
    let event = nt_types::wide_s(event);
    delete_result(imports::RtlDeleteTimer(queue_of(queue), timer, event))
}

/// `BOOL DeleteTimerQueueEx(HANDLE TimerQueue, HANDLE CompletionEvent)`: a
/// NULL queue is ERROR_INVALID_HANDLE (run r2 q-delete-queue-ex-null).
#[unsafe(no_mangle)]
pub extern "system" fn DeleteTimerQueueEx(queue: SPtr, event: SPtr) -> u32 {
    let queue = nt_types::wide_s(queue);
    let event = nt_types::wide_s(event);
    if queue == 0 {
        return base::fail(err::INVALID_HANDLE);
    }
    delete_result(imports::RtlDeleteTimerQueueEx(queue, event))
}

/// `BOOL DeleteTimerQueue(HANDLE TimerQueue)`: the Ex form with no event.
#[unsafe(no_mangle)]
pub extern "system" fn DeleteTimerQueue(queue: SPtr) -> u32 {
    let queue = nt_types::wide_s(queue);
    DeleteTimerQueueEx(nt_types::narrow(queue), 0)
}
