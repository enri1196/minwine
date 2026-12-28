//! Registered waits and work items (D1277): `RtlRegisterWait`,
//! `RtlDeregisterWait(Ex)` and `RtlQueueWorkItem`, over the thread pool
//! (`pool.rs`), and `RtlSetTimer` and `RtlCancelTimer`, over the timer queues
//! (`tqueue.rs`). kernelbase's `RegisterWaitForSingleObject`,
//! `UnregisterWait(Ex)` and `QueueUserWorkItem` call these.
//!
//! - A **registration** is a heap block, its address the wait handle, around
//!   a `TP_WAIT` whose callback calls `WAITORTIMERCALLBACK(Context,
//!   TimedOut)` and arms the wait again, unless it runs once.
//! - **Deregistering** ends as deleting a timer does (`tqueue.rs`): no
//!   callback starts after it has returned; with a callback running it
//!   answers `STATUS_PENDING` and a work item finishes it and signals the
//!   event, or with `INVALID_HANDLE_VALUE` it waits (Learn, `UnregisterWaitEx`).
//!   A callback that deregisters its own wait never waits for itself.

use core::ffi::c_void;
use core::mem::{ManuallyDrop, size_of};

use guest_common::field;
use guest_common::handle::Handle;
use nt_types::{NtStatus, pick};

use crate::heap::HeapBlock;
use crate::pool::{
    CallbackInstance, SimpleCallback, TpAllocWait, TpReleaseWait, TpSetWait, TpSimpleTryPost, TpWaitForWait, Wait,
    WaitCallback, arm_for, check_waitable, refuse,
};
use crate::ptr::{self, FnPtr, GuestPtr};
use crate::tqueue::{Completion, QueueTimer, RtlCreateTimer, RtlDeleteTimer, TimerQueue, WaitOrTimerCallback, signal};

nt_types::abi_struct! {
    #[layout(size = 64, x86 = 64, no_padding)]
    /// A registered wait: a process-heap block a program can see in a heap
    /// walk, its address the wait handle (D688 rules 3 and 4). The pool's
    /// worker and the deregistering thread both touch it, so it is reached
    /// through field projections only (rule 1).
    #[repr(C)]
    pub struct RegisteredWait {
        callback: FnPtr<WaitOrTimerCallback> = 0 | 0,
        context: GuestPtr<c_void> = 8 | 4,
        /// The object waited for, and the pool wait.
        object: Handle = 16 | 8,
        wait: GuestPtr<Wait> = 24 | 12,
        flags: u32 = 32 | 16,
        /// The timeout (ms), `INFINITE` for none.
        ms: u32 = 36 | 20,
        /// The thread running the callback, 0 when none.
        runner: u64 = 40 | 24,
        /// The event to signal when a deferred deregistration is done.
        event: Handle = 48 | 32,
        deregistered: u32 = 56 | 36,
        _pad: [u8; pick(4, 24)] = 60 | 40,
    }
}

type WaitPtr = GuestPtr<RegisteredWait>;

const WT_EXECUTEONLYONCE: u32 = 8;
const WAIT_TIMEOUT: u32 = 258;

/// Arm the pool wait for the registration's object and timeout; false without
/// memory.
fn arm(r: WaitPtr) -> bool {
    let ms = field!(r, RegisteredWait.ms).read();
    let mut due = -(i64::from(ms) * 10_000);
    let due = if ms == u32::MAX { GuestPtr::null() } else { GuestPtr::of(&mut due) };
    arm_for(field!(r, RegisteredWait.wait).read(), field!(r, RegisteredWait.object).read(), due).is_armed
}

/// The pool callback of a registration.
extern "system" fn fire(_: GuestPtr<CallbackInstance>, r: GuestPtr<c_void>, _: GuestPtr<Wait>, result: u32) {
    let r: WaitPtr = r.cast();
    let (runner, deregistered) = (field!(r, RegisteredWait.runner), field!(r, RegisteredWait.deregistered));
    // The runner first: whoever deregisters sees it, or this sees that.
    runner.store(crate::sync::thread_id());
    if deregistered.load() == 0
        && let Some(callback) = field!(r, RegisteredWait.callback).read().get()
    {
        callback.call((field!(r, RegisteredWait.context).read(), u32::from(result == WAIT_TIMEOUT)));
    }
    // Before the wait is armed: another worker may run the next callback at
    // once, and is the runner then.
    runner.store(0);
    if field!(r, RegisteredWait.flags).read() & WT_EXECUTEONLYONCE == 0 && deregistered.load() == 0 {
        // Its slot was given back just now, so it takes other waits and no
        // memory for this to fail, and then there is no one to tell. An object closed
        // meanwhile is a lost wait (`pool::drop_bad_handles`).
        arm(r);
    }
}

/// A registration whose callbacks are over, or have not begun: the pool wait and the
/// block.
struct Registration(WaitPtr);

impl Registration {
    fn new() -> Result<Registration, NtStatus> {
        let block = HeapBlock::new_zeroed(size_of::<RegisteredWait>() as u64).ok_or(NtStatus::NO_MEMORY)?;
        let r: WaitPtr = block.start();
        let wait = field!(r, RegisteredWait.wait);
        match TpAllocWait(wait, FnPtr::<WaitCallback>::of(fire), r.cast(), GuestPtr::null()) {
            NtStatus::SUCCESS => {}
            status => return Err(status),
        }
        let _ = block.into_raw();
        Ok(Registration(r))
    }

    /// `r`, once its running callback is over.
    fn ended(r: WaitPtr) -> Registration {
        let wait = field!(r, RegisteredWait.wait).read();
        TpWaitForWait(wait, 1);
        // The callback may have armed the wait after the deregistering thread
        // took the object away.
        TpSetWait(wait, Handle::NULL, GuestPtr::null());
        TpWaitForWait(wait, 1);
        Registration(r)
    }
}

impl Drop for Registration {
    fn drop(&mut self) {
        TpReleaseWait(field!(self.0, RegisteredWait.wait).read());
        drop(HeapBlock::from_raw(self.0.addr())); // raw-address: guest-common's owner takes a number
    }
}

/// Wait for a running callback and give everything back.
fn finish(r: WaitPtr) {
    let event = field!(r, RegisteredWait.event).read();
    drop(Registration::ended(r));
    signal(event);
}

/// [`finish`] on a worker.
extern "system" fn finish_later(_: GuestPtr<CallbackInstance>, r: GuestPtr<c_void>) {
    finish(r.cast());
}

/// `NTSTATUS RtlRegisterWait(PHANDLE WaitHandle, HANDLE Handle,
/// WAITORTIMERCALLBACK Function, PVOID Context, ULONG Milliseconds, ULONG
/// Flags)`: of the flags `WT_EXECUTEONLYONCE` counts; the others choose a
/// thread, and any does here. No callback or no object is
/// `STATUS_INVALID_PARAMETER`, with nothing at `WaitHandle` (native run A31). An object
/// that no wait is for raises ([`check_waitable`]) once `WaitHandle` is set (run A32):
/// the program has a registration then that waits for nothing.
#[unsafe(no_mangle)]
pub extern "system" fn RtlRegisterWait(
    out: GuestPtr<WaitPtr>,
    object: Handle,
    callback: FnPtr<WaitOrTimerCallback>,
    context: GuestPtr<c_void>,
    ms: u32,
    flags: u32,
) -> NtStatus {
    if callback.is_null() || object.is_null() {
        return NtStatus::INVALID_PARAMETER;
    }
    let registration = match Registration::new() {
        Ok(registration) => registration,
        Err(status) => return status,
    };
    let r = registration.0;
    field!(r, RegisteredWait.callback).write(callback);
    field!(r, RegisteredWait.context).write(context);
    field!(r, RegisteredWait.object).write(object);
    field!(r, RegisteredWait.flags).write(flags);
    field!(r, RegisteredWait.ms).write(ms);
    // Before the wait is armed: the callback may look for it.
    let (registration, was) = ptr::keeping(registration, |_| out.swap(r));
    // The program's, until `finish`.
    let registration = ManuallyDrop::new(registration);
    check_waitable(object);
    if !arm(r) {
        let _ = ptr::keeping(ManuallyDrop::into_inner(registration), |_| out.store(was));
        return NtStatus::NO_MEMORY;
    }
    NtStatus::SUCCESS
}

/// `NTSTATUS RtlDeregisterWaitEx(HANDLE WaitHandle, HANDLE CompletionEvent)`:
/// NULL is `STATUS_INVALID_PARAMETER_1` (native run 51923981536, D1400). One caller
/// deregisters a wait; a second one raises `STATUS_INVALID_PARAMETER` (native run A32).
#[unsafe(no_mangle)]
pub extern "system" fn RtlDeregisterWaitEx(r: WaitPtr, event: Handle) -> NtStatus {
    if r.is_null() {
        return NtStatus::INVALID_PARAMETER_1;
    }
    if field!(r, RegisteredWait.deregistered).swap(1) != 0 {
        return refuse();
    }
    let completion = Completion::of(event);
    field!(r, RegisteredWait.event).write(completion.event());
    TpSetWait(field!(r, RegisteredWait.wait).read(), Handle::NULL, GuestPtr::null());
    let runner = field!(r, RegisteredWait.runner).load();
    let own = runner == crate::sync::thread_id();
    if runner != 0
        && (completion != Completion::Wait || own)
        && TpSimpleTryPost(FnPtr::of(finish_later), r.cast(), GuestPtr::null()) == NtStatus::SUCCESS
    {
        return NtStatus::PENDING;
    }
    // No worker for the deferred part: wait here, unless that is this
    // callback's own thread (then the block is left, visibly).
    if own {
        return NtStatus::INSUFFICIENT_RESOURCES;
    }
    finish(r);
    NtStatus::SUCCESS
}

/// `NTSTATUS RtlDeregisterWait(HANDLE WaitHandle)`: the `Ex` form without an
/// event.
#[unsafe(no_mangle)]
pub extern "system" fn RtlDeregisterWait(r: WaitPtr) -> NtStatus {
    RtlDeregisterWaitEx(r, Handle::NULL)
}

// ------------------------------------------------------------ work items

nt_types::abi_struct! {
    #[layout(size = 16, x86 = 16, no_padding)]
    /// What `RtlQueueWorkItem` posts: a process-heap block a program can see
    /// in a heap walk (D688 rule 3), the simple callback's context.
    #[repr(C)]
    #[derive(Clone, Copy)]
    pub struct WorkItem {
        function: FnPtr<WorkerCallback> = 0 | 0,
        context: GuestPtr<c_void> = 8 | 4,
        _pad: [u8; pick(0, 8)] = 16 | 8,
    }
}

/// `WORKERCALLBACKFUNC`
type WorkerCallback = extern "system" fn(context: GuestPtr<c_void>);

/// The simple callback of a work item: `Function(Context)`.
extern "system" fn work_item(_: GuestPtr<CallbackInstance>, item: GuestPtr<c_void>) {
    // raw-address: guest-common's owner takes a number
    let Some(block) = HeapBlock::from_raw(item.addr()) else { return };
    let WorkItem { function, context, .. } = block.start::<WorkItem>().read();
    drop(block);
    if let Some(function) = function.get() {
        function.call((context,));
    }
}

/// `NTSTATUS RtlQueueWorkItem(PRTL_WORK_CALLBACK Function, PVOID Context, ULONG
/// Flags)`: on the default pool, which always starts another worker; the flags
/// are hints. No function is a work item that does nothing (native run A31).
#[unsafe(no_mangle)]
pub extern "system" fn RtlQueueWorkItem(
    function: FnPtr<WorkerCallback>,
    context: GuestPtr<c_void>,
    _flags: u32,
) -> NtStatus {
    let Some(block) = HeapBlock::new_zeroed(size_of::<WorkItem>() as u64) else { return NtStatus::NO_MEMORY };
    block.start().write(WorkItem { function, context, _pad: Default::default() });
    let status = TpSimpleTryPost(FnPtr::<SimpleCallback>::of(work_item), block.start(), GuestPtr::null());
    if status == NtStatus::SUCCESS {
        // The callback's.
        let _ = block.into_raw();
    }
    status
}

// ------------------------------------------------------------ timers

/// `NTSTATUS RtlSetTimer(HANDLE TimerQueueHandle, PHANDLE Handle,
/// WAITORTIMERCALLBACK Function, PVOID Context, ULONG DueTime, ULONG Period,
/// ULONG Flags)`: "forwards to RtlCreateTimer; it is not an in-place timer
/// update" (phnt).
#[unsafe(no_mangle)]
pub extern "system" fn RtlSetTimer(
    queue: GuestPtr<TimerQueue>,
    out: GuestPtr<GuestPtr<QueueTimer>>,
    callback: FnPtr<WaitOrTimerCallback>,
    context: GuestPtr<c_void>,
    due: u32,
    period: u32,
    flags: u32,
) -> NtStatus {
    RtlCreateTimer(queue, out, callback, context, due, period, flags)
}

/// `NTSTATUS RtlCancelTimer(HANDLE TimerQueueHandle, HANDLE Handle)`: "a non-Ex
/// forwarding wrapper" (phnt) of `RtlDeleteTimer` without an event.
#[unsafe(no_mangle)]
pub extern "system" fn RtlCancelTimer(queue: GuestPtr<TimerQueue>, timer: GuestPtr<QueueTimer>) -> NtStatus {
    RtlDeleteTimer(queue, timer, Handle::NULL)
}
