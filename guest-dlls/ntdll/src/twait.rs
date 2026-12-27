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

use alloc::boxed::Box;

use guest_common::field;
use nt_types::{NtStatus, Ptr, SPtr, narrow, wide, wide_s};

use crate::heap::ProcessHeap;
use crate::pool::{TpAllocWait, TpReleaseWait, TpSetWait, TpSimpleTryPost, TpWaitForWait, set_wait};
use crate::ptr::{self, GuestPtr, addr_of, call1, call2, load_u64, read_ptr, store_u64, write_ptr};
use crate::stubs;
use crate::tqueue::{RtlCreateTimer, RtlDeleteTimer, TqueueBlock};

nt_types::abi_struct! {
    #[layout(size = 64, no_padding)]
    /// A registered wait: a process-heap block a program can see in a heap
    /// walk, its address the wait handle (D688 rules 3 and 4). The pool's
    /// worker and the deregistering thread both touch it, so it is reached
    /// through field projections only (rule 1).
    #[repr(C)]
    #[derive(Default)]
    struct RegisteredWait {
        callback: u64 = 0,
        context: u64 = 8,
        /// The object waited for, and the pool wait.
        handle: u64 = 16,
        wait: u64 = 24,
        flags: u32 = 32,
        /// The timeout (ms), `INFINITE` for none.
        ms: u32 = 36,
        /// The thread running the callback, 0 when none.
        runner: u64 = 40,
        deregistered: u64 = 48,
        /// The event to signal when a deferred deregistration is done.
        event: u64 = 56,
    }
}

impl TqueueBlock for RegisteredWait {}

type WaitPtr = GuestPtr<RegisteredWait>;

const WT_EXECUTEONLYONCE: u32 = 8;
const WAIT_TIMEOUT: u32 = 258;
const INVALID_HANDLE_VALUE: u64 = u64::MAX;

fn free(r: WaitPtr) {
    drop(ptr::tqueue_block_from_raw::<RegisteredWait>(r.addr()));
}

/// Arm the pool wait for the registration's object and timeout; false without
/// memory.
fn arm(r: WaitPtr) -> bool {
    let ms = field!(r, RegisteredWait.ms).read();
    let mut due = -(i64::from(ms) * 10_000);
    let due = if ms == u32::MAX { 0 } else { addr_of(&mut due) };
    let handle = field!(r, RegisteredWait.handle).read();
    set_wait(field!(r, RegisteredWait.wait).read(), handle, due).1
}

/// The pool callback of a registration.
extern "system" fn fire(_instance: Ptr, r: Ptr, _wait: Ptr, result: u32) {
    let r = WaitPtr::new(wide(r));
    let (runner, deregistered) =
        (field!(r, RegisteredWait.runner).addr(), field!(r, RegisteredWait.deregistered).addr());
    // The runner first: whoever deregisters sees it, or this sees that.
    store_u64(runner, crate::sync::thread_id());
    if load_u64(deregistered) == 0 {
        let timed_out = u64::from(result == WAIT_TIMEOUT);
        call2(field!(r, RegisteredWait.callback).read(), field!(r, RegisteredWait.context).read(), timed_out);
    }
    // Before the wait is armed: another worker may run the next callback at
    // once, and is the runner then.
    store_u64(runner, 0);
    if field!(r, RegisteredWait.flags).read() & WT_EXECUTEONLYONCE == 0 && load_u64(deregistered) == 0 {
        // Its slot was given back just now, so it takes other waits and no
        // memory for this to fail, and then there is no one to tell.
        arm(r);
    }
}

/// Wait for a running callback and give everything back.
fn finish(r: WaitPtr) {
    let wait = narrow(field!(r, RegisteredWait.wait).read());
    TpWaitForWait(wait, 1);
    // The callback may have armed the wait after the deregistering thread
    // took the object away.
    TpSetWait(wait, 0, 0);
    TpWaitForWait(wait, 1);
    TpReleaseWait(wait);
    let event = field!(r, RegisteredWait.event).read();
    free(r);
    if event != 0 {
        stubs::NtSetEvent(narrow(event), 0);
    }
}

/// [`finish`] on a worker.
extern "system" fn finish_later(_instance: Ptr, r: Ptr) {
    finish(WaitPtr::new(wide(r)));
}

/// `NTSTATUS RtlRegisterWait(PHANDLE WaitHandle, HANDLE Handle,
/// WAITORTIMERCALLBACK Function, PVOID Context, ULONG Milliseconds, ULONG
/// Flags)`: of the flags `WT_EXECUTEONLYONCE` counts; the others choose a
/// thread, and any does here.
#[unsafe(no_mangle)]
pub extern "system" fn RtlRegisterWait(
    out: Ptr,
    handle: SPtr,
    callback: Ptr,
    context: Ptr,
    ms: u32,
    flags: u32,
) -> u32 {
    if out == 0 || callback == 0 {
        return NtStatus::INVALID_PARAMETER.to_raw();
    }
    let registration = RegisteredWait {
        callback: wide(callback),
        context: wide(context),
        handle: wide_s(handle),
        flags,
        ms,
        ..RegisteredWait::default()
    };
    let Ok(block) = guest_common::try_box!(registration, ProcessHeap::new()) else {
        return NtStatus::NO_MEMORY.to_raw();
    };
    // The program's handle, until `finish`.
    let r = WaitPtr::new(Box::into_raw_with_allocator(block).0 as u64);
    let mut wait = 0u64;
    let s = TpAllocWait(narrow(addr_of(&mut wait)), narrow(fire as *const () as u64), narrow(r.addr()), 0);
    if s != 0 {
        free(r);
        return s;
    }
    field!(r, RegisteredWait.wait).write(wait);
    // Before the wait is armed: the callback may look for it.
    let was = read_ptr(wide(out));
    write_ptr(wide(out), r.addr());
    if !arm(r) {
        write_ptr(wide(out), was);
        TpReleaseWait(narrow(wait));
        free(r);
        return NtStatus::NO_MEMORY.to_raw();
    }
    NtStatus::SUCCESS.to_raw()
}

/// `NTSTATUS RtlDeregisterWaitEx(HANDLE WaitHandle, HANDLE CompletionEvent)`:
/// NULL is `STATUS_INVALID_HANDLE`.
#[unsafe(no_mangle)]
pub extern "system" fn RtlDeregisterWaitEx(handle: SPtr, event: SPtr) -> u32 {
    let (r, event) = (WaitPtr::new(wide_s(handle)), wide_s(event));
    if r.is_null() {
        // Native run 51923981536 (D1400).
        return NtStatus::INVALID_PARAMETER_1.to_raw();
    }
    store_u64(field!(r, RegisteredWait.deregistered).addr(), 1);
    TpSetWait(narrow(field!(r, RegisteredWait.wait).read()), 0, 0);
    let runner = load_u64(field!(r, RegisteredWait.runner).addr());
    let own = runner == crate::sync::thread_id();
    let blocking = event == INVALID_HANDLE_VALUE;
    if !blocking {
        field!(r, RegisteredWait.event).write(event);
    }
    if runner == 0 || (blocking && !own) {
        finish(r);
        return NtStatus::SUCCESS.to_raw();
    }
    if TpSimpleTryPost(narrow(finish_later as *const () as u64), narrow(r.addr()), 0) != 0 {
        // No worker for the deferred part: wait here, unless that is this
        // callback's own thread (then the block is left, visibly).
        if own {
            return NtStatus::INSUFFICIENT_RESOURCES.to_raw();
        }
        finish(r);
        return NtStatus::SUCCESS.to_raw();
    }
    NtStatus::PENDING.to_raw()
}

/// `NTSTATUS RtlDeregisterWait(HANDLE WaitHandle)`: the `Ex` form without an
/// event.
#[unsafe(no_mangle)]
pub extern "system" fn RtlDeregisterWait(handle: SPtr) -> u32 {
    RtlDeregisterWaitEx(handle, 0)
}

// ------------------------------------------------------------ work items

nt_types::abi_struct! {
    #[layout(size = 16, no_padding)]
    /// What `RtlQueueWorkItem` posts: a process-heap block a program can see
    /// in a heap walk (D688 rule 3), the simple callback's context.
    #[repr(C)]
    struct WorkItem {
        function: u64 = 0,
        context: u64 = 8,
    }
}

impl TqueueBlock for WorkItem {}

/// The simple callback of a work item: `Function(Context)`.
extern "system" fn work_item(_instance: Ptr, item: Ptr) {
    let item = ptr::tqueue_block_from_raw::<WorkItem>(wide(item));
    let (function, context) = (item.function, item.context);
    drop(item);
    call1(function, context);
}

/// `NTSTATUS RtlQueueWorkItem(PRTL_WORK_CALLBACK Function, PVOID Context, ULONG
/// Flags)`: on the default pool, which always starts another worker; the flags
/// are hints.
#[unsafe(no_mangle)]
pub extern "system" fn RtlQueueWorkItem(function: Ptr, context: Ptr, _flags: u32) -> u32 {
    let item = WorkItem { function: wide(function), context: wide(context) };
    let Ok(block) = guest_common::try_box!(item, ProcessHeap::new()) else { return NtStatus::NO_MEMORY.to_raw() };
    let item = Box::into_raw_with_allocator(block).0 as u64;
    let s = TpSimpleTryPost(narrow(work_item as *const () as u64), narrow(item), 0);
    if s != 0 {
        drop(ptr::tqueue_block_from_raw::<WorkItem>(item));
    }
    s
}

// ------------------------------------------------------------ timers

/// `NTSTATUS RtlSetTimer(HANDLE TimerQueueHandle, PHANDLE Handle,
/// WAITORTIMERCALLBACK Function, PVOID Context, ULONG DueTime, ULONG Period,
/// ULONG Flags)`: "forwards to RtlCreateTimer; it is not an in-place timer
/// update" (phnt).
#[unsafe(no_mangle)]
pub extern "system" fn RtlSetTimer(
    queue: SPtr,
    out: Ptr,
    callback: Ptr,
    context: Ptr,
    due: u32,
    period: u32,
    flags: u32,
) -> u32 {
    RtlCreateTimer(queue, out, callback, context, due, period, flags)
}

/// `NTSTATUS RtlCancelTimer(HANDLE TimerQueueHandle, HANDLE Handle)`: "a non-Ex
/// forwarding wrapper" (phnt) of `RtlDeleteTimer` without an event.
#[unsafe(no_mangle)]
pub extern "system" fn RtlCancelTimer(queue: SPtr, timer: SPtr) -> u32 {
    RtlDeleteTimer(queue, timer, 0)
}
