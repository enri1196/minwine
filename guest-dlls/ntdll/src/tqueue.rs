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
//!   thread for both timers), which ends with the queue (D1427).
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
//! - One caller deletes a timer: whoever marks it. A second one raises
//!   `STATUS_INVALID_PARAMETER` (native run A31; Windows ends the process where the
//!   first deleted the timer and not its queue, run A32). An update of a timer that is
//!   being deleted is a success that changes nothing (run A32).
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
//! structs below, handed out as their addresses, then reached
//! through `GuestPtr` field projections only (D688 rule 1).

use core::ffi::c_void;
use core::mem::{ManuallyDrop, size_of};

use guest_common::handle::Handle;
use guest_common::{field, locked_field};
use nt_types::abi::TpCallbackEnvironV3;
use nt_types::{NtStatus, pick};

use crate::heap::HeapBlock;
use crate::pool::{
    CallbackInstance, Pool, Timer, TimerCallback, TpAllocPool, TpAllocTimer, TpReleasePool, TpReleaseTimer,
    TpSetPoolMaxThreads, TpSetPoolMinThreads, TpSetTimer, TpSimpleTryPost, TpWaitForTimer, refuse,
};
use crate::ptr::{self, FnPtr, GuestFn, GuestPtr};
use crate::stubs;
use crate::sync::{GuestMutex, wait_changed, wake_word_all};

nt_types::abi_struct! {
    #[layout(size = 56, x86 = 56, no_padding)]
    /// A timer queue: a 56-byte process-heap block a program can see in a heap
    /// walk, whose address is its `HANDLE` (D688 rules 3 and 4). Its magic is
    /// read first by `RtlCreateTimer` and cleared first when it is freed (rule
    /// 10); its words are reached through field projections only (rule 1).
    #[repr(C)]
    pub struct TimerQueue {
        /// [`QUEUE_MAGIC`] while it lives.
        magic: u32 = 0 | 0,
        _pad0: u32 = 4 | 4,
        /// Its references: the program's and one per timer; changed only
        /// atomically.
        refs: u64 = 8 | 8,
        /// The environment of its one-thread pool ([`OneThread`]), NULL until needed.
        one_thread: EnvPtr = 16 | 16,
        _pad1: [u8; pick(0, 4)] = 24 | 20,
        timers: GuestMutex<Timers> = 24 | 24,
        /// Signalled when the last reference goes (a deletion's event).
        event: Handle = 40 | 40,
        _pad2: [u8; pick(8, 12)] = 48 | 44,
    }
}

/// A queue's timers: the first of them.
#[repr(C)]
struct Timers {
    head: TimerPtr,
    _pad: [u8; pick(0, 4)],
}

nt_types::abi_struct! {
    #[layout(size = 96, x86 = 96, no_padding)]
    /// A timer of a queue: a 96-byte process-heap block around a `TP_TIMER`,
    /// whose address is its `HANDLE` (D688 rules 3 and 4). Its magic is
    /// cleared first when it is freed (rule 10).
    #[repr(C)]
    pub struct QueueTimer {
        /// [`TIMER_MAGIC`] while it lives.
        magic: u32 = 0 | 0,
        /// The period, and three flags: whether it is being deleted, which changes only
        /// from 0 to 1 by one atomic operation, and whether it is a one-shot timer that
        /// fired (spent).
        period: u32 = 4 | 4,
        deleted: u32 = 8 | 8,
        fired: u32 = 12 | 12,
        /// Callbacks running now, and the thread of the last one to start.
        running: u64 = 16 | 16,
        runner: u64 = 24 | 24,
        queue: QueuePtr = 32 | 32,
        /// The pool timer.
        pool_timer: GuestPtr<Timer> = 40 | 36,
        callback: FnPtr<WaitOrTimerCallback> = 48 | 40,
        parameter: GuestPtr<c_void> = 56 | 44,
        /// The event to signal when a deferred deletion is done.
        event: Handle = 64 | 48,
        /// The next timer of its queue, under the queue's lock.
        next: TimerPtr = 72 | 52,
        _pad: [u8; pick(16, 40)] = 80 | 56,
    }
}

type QueuePtr = GuestPtr<TimerQueue>;
type TimerPtr = GuestPtr<QueueTimer>;
type EnvPtr = GuestPtr<TpCallbackEnvironV3>;

/// `WAITORTIMERCALLBACK`
pub(crate) type WaitOrTimerCallback = extern "system" fn(parameter: GuestPtr<c_void>, timed_out: u32);

const QUEUE_MAGIC: u32 = 0x5154_574D; // "MWTQ"
const TIMER_MAGIC: u32 = 0x5454_574D; // "MWTT"
const WT_EXECUTEINTIMERTHREAD: u32 = 0x20;
const WT_EXECUTEINPERSISTENTTHREAD: u32 = 0x80;
/// `INFINITE` as a due time: never.
const NEVER: u32 = u32::MAX;

/// How a caller that ends a timer, a queue or a registered wait learns that the last
/// callback is over.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Completion {
    /// `INVALID_HANDLE_VALUE`: the call waits for it.
    Wait,
    /// This event is signaled; none for NULL.
    Event(Handle),
}

impl Completion {
    pub(crate) fn of(event: Handle) -> Completion {
        if event == Handle::INVALID { Completion::Wait } else { Completion::Event(event) }
    }

    /// The event to signal, NULL for none.
    pub(crate) fn event(self) -> Handle {
        match self {
            Completion::Wait => Handle::NULL,
            Completion::Event(event) => event,
        }
    }
}

/// Signal `event`, unless it is NULL.
pub(crate) fn signal(event: Handle) {
    if !event.is_null() {
        stubs::NtSetEvent(event, GuestPtr::null());
    }
}

/// A pool of one thread that stays, and the environment that names it, a heap block.
struct OneThread(HeapBlock);

impl OneThread {
    fn new() -> Option<OneThread> {
        let block = HeapBlock::new_zeroed(size_of::<TpCallbackEnvironV3>() as u64)?;
        let mut pool = GuestPtr::<Pool>::null();
        if TpAllocPool(GuestPtr::of(&mut pool), GuestPtr::null()) != NtStatus::SUCCESS {
            return None;
        }
        TpSetPoolMaxThreads(pool, 1);
        TpSetPoolMinThreads(pool, 1);
        block.start().write(TpCallbackEnvironV3 { version: 3, pool: pool.arg(), ..Default::default() });
        Some(OneThread(block))
    }

    /// The one whose environment is at `e`, taken back; none for NULL.
    fn from_raw(e: EnvPtr) -> Option<OneThread> {
        HeapBlock::from_raw(e.addr()).map(OneThread) // raw-address: guest-common's owner takes a number
    }

    fn environment(&self) -> EnvPtr {
        self.0.start()
    }
}

impl Drop for OneThread {
    fn drop(&mut self) {
        TpReleasePool(field!(self.environment(), TpCallbackEnvironV3.pool).cast().read());
    }
}

/// The environment of `queue`'s one thread, made on first need.
fn one_thread(queue: QueuePtr) -> Option<EnvPtr> {
    let has = field!(queue, TimerQueue.one_thread);
    if has.load().is_null() {
        let new = OneThread::new()?;
        if has.compare_exchange(GuestPtr::null(), new.environment()) {
            // The queue's, until `release_queue`.
            let _ = ManuallyDrop::new(new);
        }
    }
    Some(has.load())
}

/// Drop a reference to `queue`; the last frees it, then signals its event: then it is
/// true.
fn release_queue(queue: QueuePtr) -> bool {
    let refs = field!(queue, TimerQueue.refs);
    if refs.fetch_sub(1) != 1 {
        // For `wait_for_timers`, which may have freed the queue by now: only
        // the address counts.
        wake_word_all(refs);
        return false;
    }
    let event = field!(queue, TimerQueue.event).read();
    drop(OneThread::from_raw(field!(queue, TimerQueue.one_thread).load()));
    field!(queue, TimerQueue.magic).store(0);
    drop(HeapBlock::from_raw(queue.addr())); // raw-address: as above
    signal(event);
    true
}

/// Wait until the timers of `queue`, all deleted, are gone. False, at once, when
/// one of them runs this callback, which would wait for itself.
fn wait_for_timers(queue: QueuePtr) -> bool {
    if find(queue, runs_here).is_some() {
        return false;
    }
    let refs = field!(queue, TimerQueue.refs);
    loop {
        let v = refs.load();
        // In an exit nobody is left to end them (`pool::wait_idle`).
        if v == 1 || crate::exit::alone() {
            return true;
        }
        wait_changed(refs, v);
    }
}

/// The first timer of `queue` that is `wanted`, which is asked under the queue's lock.
fn find(queue: QueuePtr, wanted: impl Fn(TimerPtr) -> bool) -> Option<TimerPtr> {
    let timers = field!(queue, TimerQueue.timers).lock();
    let mut timer = locked_field!(timers, Timers.head).read();
    while !timer.is_null() {
        if wanted(timer) {
            return Some(timer);
        }
        timer = field!(timer, QueueTimer.next).read();
    }
    None
}

/// Is this thread in `timer`'s callback?
fn runs_here(timer: TimerPtr) -> bool {
    field!(timer, QueueTimer.running).load() != 0 && field!(timer, QueueTimer.runner).load() == crate::sync::thread_id()
}

/// Whoever this is true for deletes `timer`: one caller.
fn claim(timer: TimerPtr) -> bool {
    field!(timer, QueueTimer.deleted).swap(1) == 0
}

/// Arm `timer` to `due` milliseconds from now, every `period` (0: once);
/// `NEVER` disarms it.
fn arm(timer: TimerPtr, due: u32, period: u32) {
    let pool_timer = field!(timer, QueueTimer.pool_timer).read();
    if due == NEVER {
        TpSetTimer(pool_timer, GuestPtr::null(), 0, 0);
        return;
    }
    let mut at = -(i64::from(due) * 10_000);
    TpSetTimer(pool_timer, GuestPtr::of(&mut at), period, 0);
}

/// The pool callback: the timer's callback, unless the timer is deleted.
extern "system" fn fire(_: GuestPtr<CallbackInstance>, timer: GuestPtr<c_void>, _: GuestPtr<Timer>) {
    let timer: TimerPtr = timer.cast();
    let running = field!(timer, QueueTimer.running);
    running.fetch_add(1);
    if field!(timer, QueueTimer.deleted).load() == 0 {
        field!(timer, QueueTimer.runner).store(crate::sync::thread_id());
        if field!(timer, QueueTimer.period).load() == 0 {
            field!(timer, QueueTimer.fired).store(1);
        }
        let callback = field!(timer, QueueTimer.callback).read().addr(); // raw-address: NULL is called, and faults
        GuestFn::<WaitOrTimerCallback>::new(callback).call((field!(timer, QueueTimer.parameter).read(), 1)); // raw-address: as above
    }
    if running.fetch_sub(1) == 1 {
        wake_word_all(running);
    }
}

/// A timer that is on no queue's list: its pool timer and its block.
struct LooseTimer(TimerPtr);

impl LooseTimer {
    fn new(
        queue: QueuePtr,
        callback: FnPtr<WaitOrTimerCallback>,
        parameter: GuestPtr<c_void>,
        period: u32,
        e: EnvPtr,
    ) -> Result<LooseTimer, NtStatus> {
        let block = HeapBlock::new_zeroed(size_of::<QueueTimer>() as u64).ok_or(NtStatus::NO_MEMORY)?;
        let timer: TimerPtr = block.start();
        let pool_timer = field!(timer, QueueTimer.pool_timer);
        let status = TpAllocTimer(pool_timer, FnPtr::<TimerCallback>::of(fire), timer.cast(), e);
        if status != NtStatus::SUCCESS {
            return Err(status);
        }
        field!(timer, QueueTimer.magic).store(TIMER_MAGIC);
        field!(timer, QueueTimer.queue).write(queue);
        field!(timer, QueueTimer.callback).write(callback);
        field!(timer, QueueTimer.parameter).write(parameter);
        field!(timer, QueueTimer.period).store(period);
        let _ = block.into_raw();
        Ok(LooseTimer(timer))
    }

    /// Put the timer on its queue's list, which has it from now on.
    fn link(self) -> TimerPtr {
        let timer = ManuallyDrop::new(self).0;
        let queue = field!(timer, QueueTimer.queue).read();
        field!(queue, TimerQueue.refs).fetch_add(1);
        let timers = field!(queue, TimerQueue.timers).lock();
        let head = locked_field!(timers, Timers.head);
        field!(timer, QueueTimer.next).write(head.read());
        head.write(timer);
        timer
    }

    /// `timer`, which has no callback left, off its queue's list.
    fn unlink(timer: TimerPtr) -> LooseTimer {
        let queue = field!(timer, QueueTimer.queue).read();
        let timers = field!(queue, TimerQueue.timers).lock();
        let head = locked_field!(timers, Timers.head);
        let next = field!(timer, QueueTimer.next).read();
        if head.read() == timer {
            head.write(next);
        } else {
            let mut at = head.read();
            while !at.is_null() {
                let link = field!(at, QueueTimer.next);
                at = link.read();
                if at == timer {
                    link.write(next);
                    break;
                }
            }
        }
        LooseTimer(timer)
    }
}

impl Drop for LooseTimer {
    fn drop(&mut self) {
        TpReleaseTimer(field!(self.0, QueueTimer.pool_timer).read());
        field!(self.0, QueueTimer.magic).store(0);
        drop(HeapBlock::from_raw(self.0.addr())); // raw-address: as above
    }
}

/// `timer`, whose last callback is over, goes.
fn finish(timer: TimerPtr) {
    let (queue, event) = (field!(timer, QueueTimer.queue).read(), field!(timer, QueueTimer.event).read());
    drop(LooseTimer::unlink(timer));
    signal(event);
    release_queue(queue);
}

/// A deferred deletion, on a pool worker: wait for the timer's running
/// callbacks (another thread's), then finish it.
extern "system" fn finish_later(_: GuestPtr<CallbackInstance>, timer: GuestPtr<c_void>) {
    let timer: TimerPtr = timer.cast();
    TpWaitForTimer(field!(timer, QueueTimer.pool_timer).read(), 1);
    finish(timer);
}

/// Delete `timer`, which the caller has [claimed](claim).
fn delete(timer: TimerPtr, completion: Completion) -> NtStatus {
    let pool_timer = field!(timer, QueueTimer.pool_timer).read();
    field!(timer, QueueTimer.event).write(completion.event());
    TpSetTimer(pool_timer, GuestPtr::null(), 0, 0);
    let (running, own) = (field!(timer, QueueTimer.running).load() != 0, runs_here(timer));
    if running
        && (completion != Completion::Wait || own)
        && TpSimpleTryPost(FnPtr::of(finish_later), timer.cast(), GuestPtr::null()) == NtStatus::SUCCESS
    {
        return NtStatus::PENDING;
    }
    // No worker for the deferred part: wait here, unless that is this
    // callback's own thread (then the block is left, visibly).
    if own {
        return NtStatus::INSUFFICIENT_RESOURCES;
    }
    // Queued callbacks are dropped; a running one is waited for.
    TpWaitForTimer(pool_timer, 1);
    finish(timer);
    NtStatus::SUCCESS
}

/// `NTSTATUS RtlCreateTimerQueue(PHANDLE TimerQueueHandle)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlCreateTimerQueue(out: GuestPtr<QueuePtr>) -> NtStatus {
    let Some(block) = HeapBlock::new_zeroed(size_of::<TimerQueue>() as u64) else { return NtStatus::NO_MEMORY };
    let queue: QueuePtr = block.start();
    field!(queue, TimerQueue.magic).store(QUEUE_MAGIC);
    field!(queue, TimerQueue.refs).store(1);
    // The program's reference, until `release_queue` drops the last.
    crate::heap::give(out, block);
    NtStatus::SUCCESS
}

/// `NTSTATUS RtlCreateTimer(HANDLE TimerQueueHandle, PHANDLE Handle,
/// WAITORTIMERCALLBACKFUNC Function, PVOID Context, ULONG DueTime, ULONG
/// Period, ULONG Flags)`: milliseconds. Without a place for its handle there is no
/// timer (native run A31).
#[unsafe(no_mangle)]
pub extern "system" fn RtlCreateTimer(
    queue: QueuePtr,
    out: GuestPtr<TimerPtr>,
    callback: FnPtr<WaitOrTimerCallback>,
    context: GuestPtr<c_void>,
    due: u32,
    period: u32,
    flags: u32,
) -> NtStatus {
    // The queue is read first: a value that is not one faults (run r4
    // rtl-create-timer-null-queue).
    if field!(queue, TimerQueue.magic).load() != QUEUE_MAGIC {
        return NtStatus::INVALID_PARAMETER_1;
    }
    let mut e = GuestPtr::null();
    if flags & (WT_EXECUTEINTIMERTHREAD | WT_EXECUTEINPERSISTENTTHREAD) != 0 {
        let Some(one_thread) = one_thread(queue) else { return NtStatus::NO_MEMORY };
        e = one_thread;
    }
    let timer = match LooseTimer::new(queue, callback, context, period, e) {
        Ok(timer) => timer,
        Err(status) => return status,
    };
    let (timer, ()) = ptr::keeping(timer, |timer| out.write(timer.0));
    // The queue's and the program's, until the timer is deleted.
    arm(timer.link(), due, period);
    NtStatus::SUCCESS
}

/// `NTSTATUS RtlUpdateTimer(HANDLE TimerQueueHandle, HANDLE TimerHandle,
/// ULONG DueTime, ULONG Period)`: the timer's own queue is used whatever
/// the first argument names, if it is not NULL (run r1 qc-wrong-queue).
#[unsafe(no_mangle)]
pub extern "system" fn RtlUpdateTimer(queue: QueuePtr, timer: TimerPtr, due: u32, period: u32) -> NtStatus {
    if queue.is_null() {
        return NtStatus::INVALID_PARAMETER_1;
    }
    if timer.is_null() {
        return NtStatus::INVALID_PARAMETER_2;
    }
    if field!(timer, QueueTimer.magic).load() != TIMER_MAGIC {
        return refuse();
    }
    if field!(timer, QueueTimer.fired).load() == 0 && field!(timer, QueueTimer.deleted).load() == 0 {
        field!(timer, QueueTimer.period).store(period);
        arm(timer, due, period);
    }
    NtStatus::SUCCESS
}

/// `NTSTATUS RtlDeleteTimer(HANDLE TimerQueueHandle, HANDLE TimerToCancel,
/// HANDLE Event)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlDeleteTimer(queue: QueuePtr, timer: TimerPtr, event: Handle) -> NtStatus {
    if queue.is_null() {
        return NtStatus::INVALID_PARAMETER_1;
    }
    if timer.is_null() {
        return NtStatus::INVALID_PARAMETER_2;
    }
    if field!(timer, QueueTimer.magic).load() != TIMER_MAGIC || !claim(timer) {
        return refuse();
    }
    delete(timer, Completion::of(event))
}

/// `NTSTATUS RtlDeleteTimerQueueEx(HANDLE TimerQueueHandle, HANDLE
/// CompletionEvent)`: `STATUS_PENDING` for a callback that runs of a timer it
/// deletes. One of a timer deleted before it is waited for with
/// `INVALID_HANDLE_VALUE`, and the event waits for it, but without a wait the
/// status is a success (native run 51923981536, D1400).
#[unsafe(no_mangle)]
pub extern "system" fn RtlDeleteTimerQueueEx(queue: QueuePtr, event: Handle) -> NtStatus {
    if queue.is_null() {
        return NtStatus::INVALID_PARAMETER_1;
    }
    let completion = Completion::of(event);
    // The event goes with the queue's last reference: now, or when the
    // last deferred timer deletion is done.
    field!(queue, TimerQueue.event).write(completion.event());
    let each = if completion == Completion::Wait { completion } else { Completion::Event(Handle::NULL) };
    let mut pending = false;
    // Claimed under the lock, where it is still on the list and nobody frees it.
    while let Some(timer) = find(queue, claim) {
        pending |= delete(timer, each) != NtStatus::SUCCESS;
    }
    let done = if completion == Completion::Wait { wait_for_timers(queue) } else { !pending };
    if release_queue(queue) || done { NtStatus::SUCCESS } else { NtStatus::PENDING }
}

/// `NTSTATUS RtlDeleteTimerQueue(HANDLE TimerQueueHandle)`: as the Ex form
/// with no event (run r4 rtl-delete-queue-running: it does not wait).
#[unsafe(no_mangle)]
pub extern "system" fn RtlDeleteTimerQueue(queue: QueuePtr) -> NtStatus {
    RtlDeleteTimerQueueEx(queue, Handle::NULL)
}
