//! Timer queues (M9 Task 08 follow-up, D346): `RtlCreateTimerQueue`,
//! `RtlCreateTimer`, `RtlUpdateTimer`, `RtlDeleteTimer`,
//! `RtlDeleteTimerQueue` and `RtlDeleteTimerQueueEx`, over the thread
//! pool's timers (`pool.rs`, D254): no timer thread of their own.
//!
//! - A **queue** is a heap block (not a kernel handle, as on Windows: timer
//!   probe run r1 rtl-queue-is-kernel-handle) holding its timers in a list,
//!   a reference per timer and its own, and, made on first need, a pool of
//!   one persistent thread for `WT_EXECUTEINTIMERTHREAD` and
//!   `WT_EXECUTEINPERSISTENTTHREAD` callbacks (run r1 q-intimerthread: one
//!   thread for both timers).
//! - A **timer** is a heap block around a `TP_TIMER` whose callback calls
//!   `WAITORTIMERCALLBACK(Parameter, TRUE)`. A one-shot timer that fired is
//!   spent: `RtlUpdateTimer` answers success and changes nothing (run r1
//!   qc-fired-oneshot*). `WT_EXECUTEONLYONCE` does not stop a period (run r1
//!   q-flags-only-once: 8 callbacks); the other flags are taken and select
//!   nothing else.
//! - **Deleting** marks the timer (a queued callback that has not started
//!   does not run), disarms it and, with `INVALID_HANDLE_VALUE`, waits for
//!   running callbacks; with NULL or an event and a callback running it
//!   returns `STATUS_PENDING` and a pool work item finishes the deletion,
//!   then signals the event (run r1 rtl-delete-running-*, qd-*). No callback
//!   starts after a delete has returned. The block goes when no callback
//!   can reach it. A callback deleting its own timer gets `STATUS_PENDING`,
//!   with `INVALID_HANDLE_VALUE` too (Windows would wait for itself).
//! - A queue deletion deletes every timer the same way; its event is
//!   signalled when the last of them is done. The timers deleted before it
//!   count, while their callbacks run: it waits for them, or answers
//!   `STATUS_PENDING` (Learn, `DeleteTimerQueueEx`: "waits for all callback
//!   functions to complete").
//!
//! The queue and timer arguments are dereferenced as Windows does: a value
//! that is not one faults in the caller (run r3 q-create-*-queue).

//!
//! The queue, its timers and its environment are process-heap blocks, the
//! structs below, boxed and handed out as their addresses, then reached
//! through `GuestPtr` field projections only (D688 rule 1).

use alloc::boxed::Box;

use guest_common::field;
use nt_types::NtStatus;
use nt_types::abi::TpCallbackEnvironV3;

use crate::heap::ProcessHeap;
use crate::pool::{
    TpAllocPool, TpAllocTimer, TpReleaseTimer, TpSetPoolMaxThreads, TpSetPoolMinThreads, TpSetTimer, TpSimpleTryPost,
    TpWaitForTimer,
};
use crate::ptr::{self, GuestPtr, addr_of, call2, fetch_add_u64, load_u32, load_u64, store_u32, store_u64, write_ptr};
use crate::stubs;
use crate::sync::{
    RtlAcquireSRWLockExclusive as lock, RtlReleaseSRWLockExclusive as unlock, RtlWaitOnAddress, RtlWakeAddressAll,
};
use nt_types::{Ptr, SPtr};

nt_types::abi_struct! {
    #[layout(size = 56, no_padding)]
    /// A timer queue: a 56-byte process-heap block a program can see in a heap
    /// walk, whose address is its `HANDLE` (D688 rules 3 and 4). Its magic is
    /// read first by `RtlCreateTimer` and cleared first when it is freed (rule
    /// 10); its words are reached through field projections only (rule 1).
    #[repr(C)]
    #[derive(Default)]
    struct TimerQueue {
        /// [`QUEUE_MAGIC`] while it lives.
        magic: u32 = 0,
        _pad0: u32 = 4,
        /// Its references: the program's and one per timer; changed only
        /// atomically.
        refs: u64 = 8,
        /// The one-thread pool and its callback environment (0 until needed).
        pool: u64 = 16,
        env: u64 = 24,
        /// The SRW lock over its timer list, and the list's first timer.
        lock: u64 = 32,
        head: u64 = 40,
        /// Signalled when the last reference goes (a deletion's event).
        event: u64 = 48,
    }
}

nt_types::abi_struct! {
    #[layout(size = 96, no_padding)]
    /// A timer of a queue: a 96-byte process-heap block around a `TP_TIMER`,
    /// whose address is its `HANDLE` (D688 rules 3 and 4). Its magic is
    /// cleared first when it is freed (rule 10).
    #[repr(C)]
    #[derive(Default)]
    struct QueueTimer {
        /// [`TIMER_MAGIC`] while it lives.
        magic: u32 = 0,
        _pad0: u32 = 4,
        queue: u64 = 8,
        /// The pool timer.
        tp: u64 = 16,
        /// `WAITORTIMERCALLBACK` and its parameter.
        callback: u64 = 24,
        param: u64 = 32,
        period: u32 = 40,
        _pad1: u32 = 44,
        /// Callbacks running now, and the thread of the last one to start.
        running: u64 = 48,
        runner: u64 = 56,
        deleted: u64 = 64,
        /// A one-shot timer that fired (spent).
        fired: u64 = 72,
        /// The event to signal when a deferred deletion is done.
        event: u64 = 80,
        /// The next timer of its queue.
        next: u64 = 88,
    }
}

type QueuePtr = GuestPtr<TimerQueue>;
type TimerPtr = GuestPtr<QueueTimer>;
type EnvPtr = GuestPtr<TpCallbackEnvironV3>;

/// The blocks this module boxes, hands out as addresses ([`hand_out`]) and
/// takes back to free ([`free`], through `ptr::tqueue_block_from_raw`): a
/// queue, a timer, a queue's one-thread environment.
pub(crate) trait TqueueBlock {}

impl TqueueBlock for TimerQueue {}
impl TqueueBlock for QueueTimer {}
impl TqueueBlock for TpCallbackEnvironV3 {}

/// A zeroed `T` boxed on the process heap and handed out as its address,
/// until [`free`]; `None` without memory.
fn hand_out<T: TqueueBlock + Default>() -> Option<GuestPtr<T>> {
    let b = guest_common::try_box!(T::default(), ProcessHeap::new()).ok()?;
    Some(GuestPtr::new(Box::into_raw_with_allocator(b).0 as u64))
}

/// Take back a block [`hand_out`] handed out, and free it; NULL is nothing.
fn free<T: TqueueBlock>(p: GuestPtr<T>) {
    if !p.is_null() {
        drop(ptr::tqueue_block_from_raw::<T>(p.addr()));
    }
}

const QUEUE_MAGIC: u32 = 0x5154_574D; // "MWTQ"
const TIMER_MAGIC: u32 = 0x5454_574D; // "MWTT"
const WT_EXECUTEINTIMERTHREAD: u32 = 0x20;
const WT_EXECUTEINPERSISTENTTHREAD: u32 = 0x80;
const INVALID_HANDLE_VALUE: u64 = u64::MAX;
/// `INFINITE` as a due time: never.
const NEVER: u32 = u32::MAX;

/// Drop a reference to queue `qp`; the last frees it, after signalling its
/// event: then it is true. Its pool stays (a pool is never released, as the
/// default one).
fn release_queue(qp: QueuePtr) -> bool {
    let refs = field!(qp, TimerQueue.refs).addr();
    let last = fetch_add_u64(refs, u64::MAX) == 1;
    if last {
        let ev = field!(qp, TimerQueue.event).read();
        if ev != 0 {
            stubs::NtSetEvent(nt_types::narrow(ev), 0);
        }
        // `timer_thread_env`'s environment, then the queue the program had.
        free(EnvPtr::new(field!(qp, TimerQueue.env).read()));
        store_u32(field!(qp, TimerQueue.magic).addr(), 0);
        free(qp);
    } else {
        // For `wait_for_timers`, which may have freed the queue by now: only
        // the address counts.
        RtlWakeAddressAll(nt_types::narrow(refs));
    }
    last
}

/// Wait until the timers of `qp`, all deleted, are gone. False, at once, when
/// one of them runs this callback, which would wait for itself.
fn wait_for_timers(qp: QueuePtr) -> bool {
    lock(nt_types::narrow(field!(qp, TimerQueue.lock).addr()));
    let mut tm = TimerPtr::new(field!(qp, TimerQueue.head).read());
    while !tm.is_null() && !runs_here(tm) {
        tm = TimerPtr::new(field!(tm, QueueTimer.next).read());
    }
    unlock(nt_types::narrow(field!(qp, TimerQueue.lock).addr()));
    let refs = field!(qp, TimerQueue.refs).addr();
    while tm.is_null() {
        let mut v = load_u64(refs);
        // In an exit nobody is left to end them (`pool::wait_idle`).
        if v == 1 || crate::exit::alone() {
            return true;
        }
        RtlWaitOnAddress(nt_types::narrow(refs), nt_types::narrow(addr_of(&mut v)), 8, 0);
    }
    false
}

/// Is this thread in `tm`'s callback?
fn runs_here(tm: TimerPtr) -> bool {
    load_u64(field!(tm, QueueTimer.running).addr()) != 0
        && load_u64(field!(tm, QueueTimer.runner).addr()) == crate::sync::thread_id()
}

/// Arm `tp` to `due` milliseconds from now, every `period` (0: once);
/// `NEVER` disarms it.
fn arm(tp: u64, due: u32, period: u32) {
    if due == NEVER {
        TpSetTimer(nt_types::narrow(tp), 0, 0, 0);
        return;
    }
    let mut li = -(i64::from(due) * 10_000);
    TpSetTimer(nt_types::narrow(tp), nt_types::narrow(addr_of(&mut li)), period, 0);
}

/// The pool callback: the timer's callback, unless the timer is deleted.
extern "system" fn fire(_instance: Ptr, tm: Ptr, _tp: Ptr) {
    let tm = TimerPtr::new(nt_types::wide(tm));
    let running = field!(tm, QueueTimer.running).addr();
    fetch_add_u64(running, 1);
    if load_u64(field!(tm, QueueTimer.deleted).addr()) == 0 {
        store_u64(field!(tm, QueueTimer.runner).addr(), crate::sync::thread_id());
        if load_u32(field!(tm, QueueTimer.period).addr()) == 0 {
            store_u64(field!(tm, QueueTimer.fired).addr(), 1);
        }
        // WAITORTIMERCALLBACK(Parameter, TimerOrWaitFired = TRUE).
        call2(field!(tm, QueueTimer.callback).read(), field!(tm, QueueTimer.param).read(), 1);
    }
    if fetch_add_u64(running, u64::MAX) == 1 {
        RtlWakeAddressAll(nt_types::narrow(running));
    }
}

/// Unlink `tm` from its queue, release its pool timer and its block.
fn finish(tm: TimerPtr) {
    let qp = QueuePtr::new(field!(tm, QueueTimer.queue).read());
    lock(nt_types::narrow(field!(qp, TimerQueue.lock).addr()));
    let mut at = field!(qp, TimerQueue.head);
    while at.read() != 0 {
        if at.read() == tm.addr() {
            at.write(field!(tm, QueueTimer.next).read());
            break;
        }
        at = field!(TimerPtr::new(at.read()), QueueTimer.next);
    }
    unlock(nt_types::narrow(field!(qp, TimerQueue.lock).addr()));
    TpReleaseTimer(nt_types::narrow(field!(tm, QueueTimer.tp).read()));
    let ev = field!(tm, QueueTimer.event).read();
    store_u32(field!(tm, QueueTimer.magic).addr(), 0);
    free(tm);
    if ev != 0 {
        stubs::NtSetEvent(nt_types::narrow(ev), 0);
    }
    release_queue(qp);
}

/// A deferred deletion, on a pool worker: wait for the timer's running
/// callbacks (another thread's), then finish it.
extern "system" fn finish_later(_instance: Ptr, tm: Ptr) {
    let tm = TimerPtr::new(nt_types::wide(tm));
    TpWaitForTimer(nt_types::narrow(field!(tm, QueueTimer.tp).read()), 1);
    finish(tm);
}

/// Delete timer `tm` (`event` as RtlDeleteTimer takes it).
fn delete(tm: TimerPtr, event: u64) -> NtStatus {
    store_u64(field!(tm, QueueTimer.deleted).addr(), 1);
    let tp = field!(tm, QueueTimer.tp).read();
    TpSetTimer(nt_types::narrow(tp), 0, 0, 0);
    let running = load_u64(field!(tm, QueueTimer.running).addr());
    let own = runs_here(tm);
    if running == 0 || (event == INVALID_HANDLE_VALUE && !own) {
        // Queued callbacks are dropped; a running one is waited for.
        TpWaitForTimer(nt_types::narrow(tp), 1);
        if event != INVALID_HANDLE_VALUE && event != 0 {
            field!(tm, QueueTimer.event).write(event);
        }
        finish(tm);
        return NtStatus::SUCCESS;
    }
    if event != INVALID_HANDLE_VALUE {
        field!(tm, QueueTimer.event).write(event);
    }
    if TpSimpleTryPost(nt_types::narrow(finish_later as *const () as u64), nt_types::narrow(tm.addr()), 0) != 0 {
        // No worker for the deferred part: wait here, unless that is this
        // callback's own thread (then the block is left, visibly).
        if own {
            return NtStatus::INSUFFICIENT_RESOURCES;
        }
        TpWaitForTimer(nt_types::narrow(tp), 1);
        finish(tm);
        return NtStatus::SUCCESS;
    }
    NtStatus::PENDING
}

/// The queue's one-thread environment, made on first need; 0 if it cannot be.
fn timer_thread_env(qp: QueuePtr) -> u64 {
    lock(nt_types::narrow(field!(qp, TimerQueue.lock).addr()));
    let mut env = field!(qp, TimerQueue.env).read();
    if env == 0 {
        let mut pool = 0u64;
        if TpAllocPool(nt_types::narrow(addr_of(&mut pool)), 0) == 0 {
            TpSetPoolMaxThreads(nt_types::narrow(pool), 1);
            TpSetPoolMinThreads(nt_types::narrow(pool), 1);
            if let Some(e) = hand_out::<TpCallbackEnvironV3>() {
                store_u32(field!(e, TpCallbackEnvironV3.version).addr(), 3);
                field!(e, TpCallbackEnvironV3.pool).write(nt_types::narrow(pool));
                field!(qp, TimerQueue.pool).write(pool);
                // The queue's until `release_queue`.
                env = e.addr();
                field!(qp, TimerQueue.env).write(env);
            }
        }
    }
    unlock(nt_types::narrow(field!(qp, TimerQueue.lock).addr()));
    env
}

/// `NTSTATUS RtlCreateTimerQueue(PHANDLE TimerQueueHandle)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlCreateTimerQueue(out: Ptr) -> u32 {
    let out = nt_types::wide(out);
    if out == 0 {
        return NtStatus::INVALID_PARAMETER.to_raw();
    }
    let Some(queue) = hand_out::<TimerQueue>() else { return NtStatus::NO_MEMORY.to_raw() };
    store_u32(field!(queue, TimerQueue.magic).addr(), QUEUE_MAGIC);
    store_u64(field!(queue, TimerQueue.refs).addr(), 1);
    // The program's reference, until `release_queue` drops the last.
    write_ptr(out, queue.addr());
    NtStatus::SUCCESS.to_raw()
}

/// `NTSTATUS RtlCreateTimer(HANDLE TimerQueueHandle, PHANDLE Handle,
/// WAITORTIMERCALLBACKFUNC Function, PVOID Context, ULONG DueTime, ULONG
/// Period, ULONG Flags)`: milliseconds.
#[unsafe(no_mangle)]
pub extern "system" fn RtlCreateTimer(
    queue: SPtr,
    out: Ptr,
    callback: Ptr,
    context: Ptr,
    due: u32,
    period: u32,
    flags: u32,
) -> u32 {
    let queue = nt_types::wide_s(queue);
    let out = nt_types::wide(out);
    let callback = nt_types::wide(callback);
    let context = nt_types::wide(context);
    let queue = QueuePtr::new(queue);
    // The queue is read first: a value that is not one faults (run r4
    // rtl-create-timer-null-queue).
    if load_u32(field!(queue, TimerQueue.magic).addr()) != QUEUE_MAGIC {
        return NtStatus::INVALID_PARAMETER_1.to_raw();
    }
    let env = if flags & (WT_EXECUTEINTIMERTHREAD | WT_EXECUTEINPERSISTENTTHREAD) != 0 {
        match timer_thread_env(queue) {
            0 => return NtStatus::NO_MEMORY.to_raw(),
            e => e,
        }
    } else {
        0
    };
    let Some(tm) = hand_out::<QueueTimer>() else { return NtStatus::NO_MEMORY.to_raw() };
    let mut tp = 0u64;
    let s = TpAllocTimer(
        nt_types::narrow(addr_of(&mut tp)),
        nt_types::narrow(fire as *const () as u64),
        nt_types::narrow(tm.addr()),
        nt_types::narrow(env),
    );
    if s != 0 {
        free(tm);
        return s;
    }
    // The queue's list and the program's handle, until the timer is
    // deleted.
    store_u32(field!(tm, QueueTimer.magic).addr(), TIMER_MAGIC);
    field!(tm, QueueTimer.queue).write(queue.addr());
    field!(tm, QueueTimer.tp).write(tp);
    field!(tm, QueueTimer.callback).write(callback);
    field!(tm, QueueTimer.param).write(context);
    store_u32(field!(tm, QueueTimer.period).addr(), period);
    fetch_add_u64(field!(queue, TimerQueue.refs).addr(), 1);
    lock(nt_types::narrow(field!(queue, TimerQueue.lock).addr()));
    field!(tm, QueueTimer.next).write(field!(queue, TimerQueue.head).read());
    field!(queue, TimerQueue.head).write(tm.addr());
    unlock(nt_types::narrow(field!(queue, TimerQueue.lock).addr()));
    write_ptr(out, tm.addr());
    arm(tp, due, period);
    NtStatus::SUCCESS.to_raw()
}

/// `NTSTATUS RtlUpdateTimer(HANDLE TimerQueueHandle, HANDLE TimerHandle,
/// ULONG DueTime, ULONG Period)`: the timer's own queue is used whatever
/// the first argument names, if it is not NULL (run r1 qc-wrong-queue).
#[unsafe(no_mangle)]
pub extern "system" fn RtlUpdateTimer(queue: SPtr, timer: SPtr, due: u32, period: u32) -> u32 {
    let queue = nt_types::wide_s(queue);
    let timer = nt_types::wide_s(timer);
    if queue == 0 {
        return NtStatus::INVALID_PARAMETER_1.to_raw();
    }
    if timer == 0 {
        return NtStatus::INVALID_PARAMETER_2.to_raw();
    }
    let timer = TimerPtr::new(timer);
    if load_u64(field!(timer, QueueTimer.deleted).addr()) != 0 || load_u64(field!(timer, QueueTimer.fired).addr()) != 0
    {
        return NtStatus::SUCCESS.to_raw();
    }
    store_u32(field!(timer, QueueTimer.period).addr(), period);
    arm(field!(timer, QueueTimer.tp).read(), due, period);
    NtStatus::SUCCESS.to_raw()
}

/// `NTSTATUS RtlDeleteTimer(HANDLE TimerQueueHandle, HANDLE TimerToCancel,
/// HANDLE Event)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlDeleteTimer(queue: SPtr, timer: SPtr, event: SPtr) -> u32 {
    let queue = nt_types::wide_s(queue);
    let timer = nt_types::wide_s(timer);
    let event = nt_types::wide_s(event);
    if queue == 0 {
        return NtStatus::INVALID_PARAMETER_1.to_raw();
    }
    if timer == 0 {
        return NtStatus::INVALID_PARAMETER_2.to_raw();
    }
    delete(TimerPtr::new(timer), event).to_raw()
}

/// `NTSTATUS RtlDeleteTimerQueueEx(HANDLE TimerQueueHandle, HANDLE
/// CompletionEvent)`: `STATUS_PENDING` for a callback that runs of a timer it
/// deletes. One of a timer deleted before it is waited for with
/// `INVALID_HANDLE_VALUE`, and the event waits for it, but without a wait the
/// status is a success (native run 51923981536, D1330).
#[unsafe(no_mangle)]
pub extern "system" fn RtlDeleteTimerQueueEx(queue: SPtr, event: SPtr) -> u32 {
    let queue = nt_types::wide_s(queue);
    let event = nt_types::wide_s(event);
    if queue == 0 {
        return NtStatus::INVALID_PARAMETER_1.to_raw();
    }
    let queue = QueuePtr::new(queue);
    let blocking = event == INVALID_HANDLE_VALUE;
    // The event goes with the queue's last reference: now, or when the
    // last deferred timer deletion is done.
    if event != 0 && !blocking {
        field!(queue, TimerQueue.event).write(event);
    }
    let mut pending = false;
    loop {
        lock(nt_types::narrow(field!(queue, TimerQueue.lock).addr()));
        // The first timer not yet being deleted.
        let mut tm = TimerPtr::new(field!(queue, TimerQueue.head).read());
        while !tm.is_null() && load_u64(field!(tm, QueueTimer.deleted).addr()) != 0 {
            tm = TimerPtr::new(field!(tm, QueueTimer.next).read());
        }
        unlock(nt_types::narrow(field!(queue, TimerQueue.lock).addr()));
        if tm.is_null() {
            break;
        }
        pending |= delete(tm, if blocking { INVALID_HANDLE_VALUE } else { 0 }) != NtStatus::SUCCESS;
    }
    let done = if blocking { wait_for_timers(queue) } else { !pending };
    if release_queue(queue) || done { NtStatus::SUCCESS } else { NtStatus::PENDING }.to_raw()
}

/// `NTSTATUS RtlDeleteTimerQueue(HANDLE TimerQueueHandle)`: as the Ex form
/// with no event (run r4 rtl-delete-queue-running: it does not wait).
#[unsafe(no_mangle)]
pub extern "system" fn RtlDeleteTimerQueue(queue: SPtr) -> u32 {
    let queue = nt_types::wide_s(queue);
    RtlDeleteTimerQueueEx(nt_types::narrow(queue), 0)
}
