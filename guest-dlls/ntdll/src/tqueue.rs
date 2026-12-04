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
//!   signalled when the last of them is done.
//!
//! The queue and timer arguments are dereferenced as Windows does: a value
//! that is not one faults in the caller (run r3 q-create-*-queue).

use nt_types::NtStatus;

use crate::heap::HeapBlock;
use crate::pool::{
    TpAllocPool, TpAllocTimer, TpReleaseTimer, TpSetPoolMaxThreads, TpSetPoolMinThreads, TpSetTimer, TpSimpleTryPost,
    TpWaitForTimer,
};
use crate::ptr::{addr_of, call2, fetch_add_u64, load_u32, load_u64, read_u64, store_u32, store_u64, write_u64};
use crate::stubs;
use crate::sync::{RtlAcquireSRWLockExclusive as lock, RtlReleaseSRWLockExclusive as unlock, RtlWakeAddressAll};

/// A queue.
mod q {
    pub const MAGIC: u64 = 0;
    pub const REFS: u64 = 8;
    /// The one-thread pool and its `TP_CALLBACK_ENVIRON` (0 until needed).
    pub const POOL: u64 = 16;
    pub const ENV: u64 = 24;
    pub const LOCK: u64 = 32;
    pub const HEAD: u64 = 40;
    /// Signalled when the last reference goes (a deletion's event).
    pub const EVENT: u64 = 48;
    pub const SIZE: u64 = 56;
}

/// A timer.
mod t {
    pub const MAGIC: u64 = 0;
    pub const QUEUE: u64 = 8;
    pub const TP: u64 = 16;
    pub const CALLBACK: u64 = 24;
    pub const PARAM: u64 = 32;
    pub const PERIOD: u64 = 40;
    /// Callbacks running now, and the thread of the last one to start.
    pub const RUNNING: u64 = 48;
    pub const RUNNER: u64 = 56;
    pub const DELETED: u64 = 64;
    /// A one-shot timer that fired (spent).
    pub const FIRED: u64 = 72;
    /// The event to signal when a deferred deletion is done.
    pub const EVENT: u64 = 80;
    pub const NEXT: u64 = 88;
    pub const SIZE: u64 = 96;
}

/// A timer queue: a 56-byte process-heap block a program can see in a heap
/// walk, whose address is its `HANDLE` (D688 rules 3 and 4). Its magic is
/// read first by `RtlCreateTimer` and cleared first when it is freed (rule
/// 10); its words are reached through field projections only (rule 1).
#[repr(C)]
struct TimerQueue {
    /// [`QUEUE_MAGIC`] while it lives.
    magic: u32,
    _pad0: u32,
    /// Its references: the program's and one per timer; changed only
    /// atomically.
    refs: u64,
    /// The one-thread pool and its callback environment (0 until needed).
    pool: u64,
    env: u64,
    /// The SRW lock over its timer list, and the list's first timer.
    lock: u64,
    head: u64,
    /// Signalled when the last reference goes (a deletion's event).
    event: u64,
}

nt_types::assert_layout!(TimerQueue, size = 56, no_padding, {
    magic: 0,
    _pad0: 4,
    refs: 8,
    pool: 16,
    env: 24,
    lock: 32,
    head: 40,
    event: 48,
});

/// A timer of a queue: a 96-byte process-heap block around a `TP_TIMER`,
/// whose address is its `HANDLE` (D688 rules 3 and 4). Its magic is
/// cleared first when it is freed (rule 10).
#[repr(C)]
struct QueueTimer {
    /// [`TIMER_MAGIC`] while it lives.
    magic: u32,
    _pad0: u32,
    queue: u64,
    /// The pool timer.
    tp: u64,
    /// `WAITORTIMERCALLBACK` and its parameter.
    callback: u64,
    param: u64,
    period: u32,
    _pad1: u32,
    /// Callbacks running now, and the thread of the last one to start.
    running: u64,
    runner: u64,
    deleted: u64,
    /// A one-shot timer that fired (spent).
    fired: u64,
    /// The event to signal when a deferred deletion is done.
    event: u64,
    /// The next timer of its queue.
    next: u64,
}

nt_types::assert_layout!(QueueTimer, size = 96, no_padding, {
    magic: 0,
    _pad0: 4,
    queue: 8,
    tp: 16,
    callback: 24,
    param: 32,
    period: 40,
    _pad1: 44,
    running: 48,
    runner: 56,
    deleted: 64,
    fired: 72,
    event: 80,
    next: 88,
});

// The structs against today's constants (the step 7 audit's §D unit 10;
// the constants go in part C).
const _: () = {
    use core::mem::{offset_of, size_of};
    use nt_types::abi::TpCallbackEnvironV3;

    assert!(size_of::<TimerQueue>() as u64 == q::SIZE);
    assert!(offset_of!(TimerQueue, magic) as u64 == q::MAGIC);
    assert!(offset_of!(TimerQueue, refs) as u64 == q::REFS);
    assert!(offset_of!(TimerQueue, pool) as u64 == q::POOL);
    assert!(offset_of!(TimerQueue, env) as u64 == q::ENV);
    assert!(offset_of!(TimerQueue, lock) as u64 == q::LOCK);
    assert!(offset_of!(TimerQueue, head) as u64 == q::HEAD);
    assert!(offset_of!(TimerQueue, event) as u64 == q::EVENT);

    assert!(size_of::<QueueTimer>() as u64 == t::SIZE);
    assert!(offset_of!(QueueTimer, magic) as u64 == t::MAGIC);
    assert!(offset_of!(QueueTimer, queue) as u64 == t::QUEUE);
    assert!(offset_of!(QueueTimer, tp) as u64 == t::TP);
    assert!(offset_of!(QueueTimer, callback) as u64 == t::CALLBACK);
    assert!(offset_of!(QueueTimer, param) as u64 == t::PARAM);
    assert!(offset_of!(QueueTimer, period) as u64 == t::PERIOD);
    assert!(offset_of!(QueueTimer, running) as u64 == t::RUNNING);
    assert!(offset_of!(QueueTimer, runner) as u64 == t::RUNNER);
    assert!(offset_of!(QueueTimer, deleted) as u64 == t::DELETED);
    assert!(offset_of!(QueueTimer, fired) as u64 == t::FIRED);
    assert!(offset_of!(QueueTimer, event) as u64 == t::EVENT);
    assert!(offset_of!(QueueTimer, next) as u64 == t::NEXT);

    // `timer_thread_env`'s block: version 3 at 0, the pool at 8.
    assert!(size_of::<TpCallbackEnvironV3>() as u64 == ENV_SIZE);
    assert!(offset_of!(TpCallbackEnvironV3, version) == 0);
    assert!(offset_of!(TpCallbackEnvironV3, pool) == 8);
};

const QUEUE_MAGIC: u32 = 0x5154_574D; // "MWTQ"
const TIMER_MAGIC: u32 = 0x5454_574D; // "MWTT"
const WT_EXECUTEINTIMERTHREAD: u32 = 0x20;
const WT_EXECUTEINPERSISTENTTHREAD: u32 = 0x80;
const INVALID_HANDLE_VALUE: u64 = u64::MAX;
/// `INFINITE` as a due time: never.
const NEVER: u32 = u32::MAX;
/// `TP_CALLBACK_ENVIRON_V3`: version 3, its pool at offset 8.
const ENV_SIZE: u64 = 72;

/// Drop a reference to queue `qp`; the last frees it, after signalling its
/// event. Its pool stays (a pool is never released, as the default one).
fn release_queue(qp: u64) {
    if fetch_add_u64(qp + q::REFS, u64::MAX) == 1 {
        let ev = read_u64(qp + q::EVENT);
        if ev != 0 {
            stubs::NtSetEvent(ev, 0);
        }
        // `timer_thread_env`'s environment, then the queue the program had.
        drop(HeapBlock::from_raw(read_u64(qp + q::ENV)));
        store_u32(qp + q::MAGIC, 0);
        drop(HeapBlock::from_raw(qp));
    }
}

/// Arm `tp` to `due` milliseconds from now, every `period` (0: once);
/// `NEVER` disarms it.
fn arm(tp: u64, due: u32, period: u32) {
    if due == NEVER {
        TpSetTimer(tp, 0, 0, 0);
        return;
    }
    let mut li = -(i64::from(due) * 10_000);
    TpSetTimer(tp, addr_of(&mut li), period, 0);
}

/// The pool callback: the timer's callback, unless the timer is deleted.
extern "system" fn fire(_instance: u64, tm: u64, _tp: u64) {
    fetch_add_u64(tm + t::RUNNING, 1);
    if load_u64(tm + t::DELETED) == 0 {
        store_u64(tm + t::RUNNER, crate::sync::thread_id());
        if load_u32(tm + t::PERIOD) == 0 {
            store_u64(tm + t::FIRED, 1);
        }
        // WAITORTIMERCALLBACK(Parameter, TimerOrWaitFired = TRUE).
        call2(read_u64(tm + t::CALLBACK), read_u64(tm + t::PARAM), 1);
    }
    if fetch_add_u64(tm + t::RUNNING, u64::MAX) == 1 {
        RtlWakeAddressAll(tm + t::RUNNING);
    }
}

/// Unlink `tm` from its queue, release its pool timer and its block.
fn finish(tm: u64) {
    let qp = read_u64(tm + t::QUEUE);
    lock(qp + q::LOCK);
    let mut at = qp + q::HEAD;
    while read_u64(at) != 0 {
        if read_u64(at) == tm {
            write_u64(at, read_u64(tm + t::NEXT));
            break;
        }
        at = read_u64(at) + t::NEXT;
    }
    unlock(qp + q::LOCK);
    TpReleaseTimer(read_u64(tm + t::TP));
    let ev = read_u64(tm + t::EVENT);
    store_u32(tm + t::MAGIC, 0);
    drop(HeapBlock::from_raw(tm));
    if ev != 0 {
        stubs::NtSetEvent(ev, 0);
    }
    release_queue(qp);
}

/// A deferred deletion, on a pool worker: wait for the timer's running
/// callbacks (another thread's), then finish it.
extern "system" fn finish_later(_instance: u64, tm: u64) {
    TpWaitForTimer(read_u64(tm + t::TP), 1);
    finish(tm);
}

/// Delete timer `tm` (`event` as RtlDeleteTimer takes it).
fn delete(tm: u64, event: u64) -> NtStatus {
    store_u64(tm + t::DELETED, 1);
    let tp = read_u64(tm + t::TP);
    TpSetTimer(tp, 0, 0, 0);
    let running = load_u64(tm + t::RUNNING);
    let own = running != 0 && load_u64(tm + t::RUNNER) == crate::sync::thread_id();
    if running == 0 || (event == INVALID_HANDLE_VALUE && !own) {
        // Queued callbacks are dropped; a running one is waited for.
        TpWaitForTimer(tp, 1);
        if event != INVALID_HANDLE_VALUE && event != 0 {
            write_u64(tm + t::EVENT, event);
        }
        finish(tm);
        return NtStatus::SUCCESS;
    }
    if event != INVALID_HANDLE_VALUE {
        write_u64(tm + t::EVENT, event);
    }
    if TpSimpleTryPost(finish_later as *const () as u64, tm, 0) != 0 {
        // No worker for the deferred part: wait here, unless that is this
        // callback's own thread (then the block is left, visibly).
        if own {
            return NtStatus::INSUFFICIENT_RESOURCES;
        }
        TpWaitForTimer(tp, 1);
        finish(tm);
        return NtStatus::SUCCESS;
    }
    NtStatus::PENDING
}

/// The queue's one-thread environment, made on first need; 0 if it cannot be.
fn timer_thread_env(qp: u64) -> u64 {
    lock(qp + q::LOCK);
    let mut env = read_u64(qp + q::ENV);
    if env == 0 {
        let mut pool = 0u64;
        if TpAllocPool(addr_of(&mut pool), 0) == 0 {
            TpSetPoolMaxThreads(pool, 1);
            TpSetPoolMinThreads(pool, 1);
            if let Some(e) = HeapBlock::new_zeroed(ENV_SIZE) {
                store_u32(e.addr(), 3);
                write_u64(e.addr() + 8, pool);
                write_u64(qp + q::POOL, pool);
                // The queue's until `release_queue`.
                env = e.into_raw();
                write_u64(qp + q::ENV, env);
            }
        }
    }
    unlock(qp + q::LOCK);
    env
}

/// `NTSTATUS RtlCreateTimerQueue(PHANDLE TimerQueueHandle)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlCreateTimerQueue(out: u64) -> u32 {
    if out == 0 {
        return NtStatus::INVALID_PARAMETER.to_raw();
    }
    let Some(queue) = HeapBlock::new_zeroed(q::SIZE) else { return NtStatus::NO_MEMORY.to_raw() };
    store_u32(queue.addr() + q::MAGIC, QUEUE_MAGIC);
    store_u64(queue.addr() + q::REFS, 1);
    // The program's reference, until `release_queue` drops the last.
    write_u64(out, queue.into_raw());
    NtStatus::SUCCESS.to_raw()
}

/// `NTSTATUS RtlCreateTimer(HANDLE TimerQueueHandle, PHANDLE Handle,
/// WAITORTIMERCALLBACKFUNC Function, PVOID Context, ULONG DueTime, ULONG
/// Period, ULONG Flags)`: milliseconds.
#[unsafe(no_mangle)]
pub extern "system" fn RtlCreateTimer(
    queue: u64,
    out: u64,
    callback: u64,
    context: u64,
    due: u32,
    period: u32,
    flags: u32,
) -> u32 {
    // The queue is read first: a value that is not one faults (run r4
    // rtl-create-timer-null-queue).
    if load_u32(queue + q::MAGIC) != QUEUE_MAGIC {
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
    let Some(timer) = HeapBlock::new_zeroed(t::SIZE) else { return NtStatus::NO_MEMORY.to_raw() };
    let mut tp = 0u64;
    let s = TpAllocTimer(addr_of(&mut tp), fire as *const () as u64, timer.addr(), env);
    if s != 0 {
        return s;
    }
    // The queue's list and the program's handle, until the timer is
    // deleted.
    let tm = timer.into_raw();
    store_u32(tm + t::MAGIC, TIMER_MAGIC);
    write_u64(tm + t::QUEUE, queue);
    write_u64(tm + t::TP, tp);
    write_u64(tm + t::CALLBACK, callback);
    write_u64(tm + t::PARAM, context);
    store_u32(tm + t::PERIOD, period);
    fetch_add_u64(queue + q::REFS, 1);
    lock(queue + q::LOCK);
    write_u64(tm + t::NEXT, read_u64(queue + q::HEAD));
    write_u64(queue + q::HEAD, tm);
    unlock(queue + q::LOCK);
    write_u64(out, tm);
    arm(tp, due, period);
    NtStatus::SUCCESS.to_raw()
}

/// `NTSTATUS RtlUpdateTimer(HANDLE TimerQueueHandle, HANDLE TimerHandle,
/// ULONG DueTime, ULONG Period)`: the timer's own queue is used whatever
/// the first argument names, if it is not NULL (run r1 qc-wrong-queue).
#[unsafe(no_mangle)]
pub extern "system" fn RtlUpdateTimer(queue: u64, timer: u64, due: u32, period: u32) -> u32 {
    if queue == 0 {
        return NtStatus::INVALID_PARAMETER_1.to_raw();
    }
    if timer == 0 {
        return NtStatus::INVALID_PARAMETER_2.to_raw();
    }
    if load_u64(timer + t::DELETED) != 0 || load_u64(timer + t::FIRED) != 0 {
        return NtStatus::SUCCESS.to_raw();
    }
    store_u32(timer + t::PERIOD, period);
    arm(read_u64(timer + t::TP), due, period);
    NtStatus::SUCCESS.to_raw()
}

/// `NTSTATUS RtlDeleteTimer(HANDLE TimerQueueHandle, HANDLE TimerToCancel,
/// HANDLE Event)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlDeleteTimer(queue: u64, timer: u64, event: u64) -> u32 {
    if queue == 0 {
        return NtStatus::INVALID_PARAMETER_1.to_raw();
    }
    if timer == 0 {
        return NtStatus::INVALID_PARAMETER_2.to_raw();
    }
    delete(timer, event).to_raw()
}

/// `NTSTATUS RtlDeleteTimerQueueEx(HANDLE TimerQueueHandle, HANDLE
/// CompletionEvent)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlDeleteTimerQueueEx(queue: u64, event: u64) -> u32 {
    if queue == 0 {
        return NtStatus::INVALID_PARAMETER_1.to_raw();
    }
    let blocking = event == INVALID_HANDLE_VALUE;
    // The event goes with the queue's last reference: now, or when the
    // last deferred timer deletion is done.
    if event != 0 && !blocking {
        write_u64(queue + q::EVENT, event);
    }
    let mut pending = false;
    loop {
        lock(queue + q::LOCK);
        // The first timer not yet being deleted.
        let mut tm = read_u64(queue + q::HEAD);
        while tm != 0 && load_u64(tm + t::DELETED) != 0 {
            tm = read_u64(tm + t::NEXT);
        }
        unlock(queue + q::LOCK);
        if tm == 0 {
            break;
        }
        if delete(tm, if blocking { INVALID_HANDLE_VALUE } else { 0 }) == NtStatus::PENDING {
            pending = true;
        }
    }
    release_queue(queue);
    if pending { NtStatus::PENDING } else { NtStatus::SUCCESS }.to_raw()
}

/// `NTSTATUS RtlDeleteTimerQueue(HANDLE TimerQueueHandle)`: as the Ex form
/// with no event (run r4 rtl-delete-queue-running: it does not wait).
#[unsafe(no_mangle)]
pub extern "system" fn RtlDeleteTimerQueue(queue: u64) -> u32 {
    RtlDeleteTimerQueueEx(queue, 0)
}
