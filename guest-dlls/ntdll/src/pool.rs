//! The thread pool (M6, D75): the native `Tp*` functions, guest-side only.
//! kernelbase's `*Threadpool*` functions forward here or wrap these, as on
//! Windows.
//!
//! - A **pool** is a queue of callbacks and the worker threads that run
//!   them, started on demand up to the pool's maximum. Its workers end when the
//!   program closes it, and the callbacks still queued are dropped (D1427); its
//!   block stays until its last object and worker are gone. The default pool is
//!   made on first use and never closed.
//! - A callback **object** (work, timer, wait, or a one-shot simple
//!   callback) counts its queued and running callbacks (`pending`, which
//!   `TpWaitFor*` waits on) and its references (the creator's, one per
//!   pending callback, one while a timer or wait is armed); it is freed when
//!   the last goes.
//! - **Timers**: one timer thread per process, started on first use, sleeps
//!   until the next deadline and queues the callbacks that are due, one per
//!   expiry. It stays a guest thread, not the runtime's timer scheduler:
//!   only guest code can queue a callback, and the one thread serves every
//!   timer (D254, measured).
//! - **Waits**: a wait thread waits with `NtWaitForMultipleObjects` on up
//!   to 63 armed waits plus a wake event, and queues each callback when its
//!   handle is signaled or its timeout passes. More armed waits start
//!   another wait thread.
//! - **Cleanup groups** list the objects created with them, for
//!   `TpReleaseCleanupGroupMembers`.
//! - **I/O** (D268): one completion port per process for thread-pool I/O,
//!   made on first use, and one I/O thread that removes its packets and
//!   queues each `TP_IO` object's callback on the object's pool. A packet
//!   runs a callback only for a started operation
//!   (`TpStartAsyncIoOperation`); one that was discarded by a cancelling
//!   wait runs none. Neither the port nor the thread is ever released. A file
//!   keeps the key it was associated with for as long as it is open, so the key
//!   is a number that is looked up ([`IO_OBJECTS`]), not the object's address:
//!   a packet that comes after the object has gone is nobody's (D1428).
//!
//! Everything lives in process-heap blocks, the structs below. Each is made
//! whole before anything else can reach it, handed out as its address, and
//! reached from then on through `GuestPtr` field projections only: other threads
//! and the program hold these addresses (D688 rule 1).
//!
//! No heap memory is taken or given back, no thread is started and nothing of
//! the program's is touched while one of the locks here is held (D1427). A thread
//! that holds the process heap (`HeapLock`) may ask for one of them.

use core::ffi::c_void;
use core::mem::{offset_of, size_of};
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};

use guest_common::atomic::Atomic;
use guest_common::handle::{HModule, Handle};
use guest_common::pool::TpObject;
use guest_common::sync::LockedPtr;
use guest_common::{field, locked_field};
use nt_types::abi::{
    FileCompletionInformation, IoStatusBlock, RtlCriticalSection, TpCallbackEnvironV3, TpPoolStackInformation,
    UnicodeString,
};
use nt_types::sync::thread as thread_class;
use nt_types::{NtStatus, Ptr, pick};

use crate::actctx::{ActCtxObject, PoolActivation};
use crate::heap::HeapBlock;
use crate::ownhandle::OwnedHandle;
use crate::ptr::{self, FnPtr, GuestPtr};
use crate::stubs;
use crate::sync::{
    ConditionVariable, GuestMutex, GuestMutexGuard, RtlSleepConditionVariableSRW, RtlWakeAllConditionVariable,
    RtlWakeConditionVariable, RwLock, WriteGuard, wait_changed, wait_while, wake_word_all,
};
use crate::text::counted;
use crate::thread::{RtlCreateUserThread, ThreadStart};
use crate::userproc::{StackSizes, image_stack_sizes};

// ------------------------------------------------------------ layouts

nt_types::abi_struct! {
    #[layout(size = 64, x86 = 48, no_padding)]
    /// What changes under a pool's lock.
    #[repr(C)]
    pub struct PoolState {
        /// The last queued callback's node; the first is [`Pool::head`].
        tail: NodePtr = 0 | 0,
        /// Spent nodes kept for reuse (D324), linked through [`Node::next`], and
        /// how many.
        free: NodePtr = 8 | 4,
        /// The workers' stacks (`TpSetPoolStackInformation`).
        stack: StackSizes = 16 | 8,
        free_count: u32 = 32 | 16,
        /// The workers on their way to the queue (started, woken or polling it)
        /// less the callbacks in it. Each of those workers takes one callback, so
        /// below 0 a callback waits for a busy worker, which may itself wait for
        /// that callback.
        spare: i32 = 36 | 20,
        /// The workers, those that sleep and nobody has woken, those woken that have
        /// not got the lock back yet, and the most there may be.
        threads: u32 = 40 | 24,
        idle: u32 = 44 | 28,
        woken: u32 = 48 | 32,
        max: u32 = 52 | 36,
        /// 1 while an idle worker polls the queue before it sleeps (D324).
        lingering: u32 = 56 | 40,
        /// 1 from `TpReleasePool` on: nothing is queued any more, and the workers end.
        closed: u32 = 60 | 44,
    }
}

nt_types::abi_struct! {
    #[layout(size = 96, x86 = 96, no_padding)]
    /// A pool: a process-heap block a program can see in a heap walk, its
    /// address the `PTP_POOL` it holds (D688 rules 3 and 4).
    #[repr(C)]
    pub struct Pool {
        /// First, so that the lock is at the pool's address ([`sleep`]).
        state: GuestMutex<PoolState> = 0 | 0,
        /// Idle workers sleep on it.
        work: ConditionVariable = 72 | 56,
        /// The first queued callback's node. It changes under the lock; a worker
        /// that polls the queue looks at it without.
        head: NodePtr = 80 | 60,
        /// Who uses the pool: the program, until `TpReleasePool`, each callback object
        /// and each worker. The last frees it. It changes only by one atomic
        /// operation.
        users: u32 = 88 | 64,
        /// The workers' base priority (`TpSetPoolThreadBasePriority`).
        priority: i32 = 92 | 68,
        _pad: [u8; pick(0, 24)] = 96 | 72,
    }
}

nt_types::abi_struct! {
    #[layout(size = 40, x86 = 40, no_padding)]
    /// A queued callback: a process-heap block on its pool's queue or free
    /// list (D324).
    #[repr(C)]
    pub struct Node {
        next: NodePtr = 0 | 0,
        object: ObjPtr = 8 | 4,
        outcome: Outcome = 16 | 8,
        _pad: [u8; pick(0, 20)] = 40 | 20,
    }
}

nt_types::abi_struct! {
    #[layout(size = 24, x86 = 12, no_padding)]
    /// What a wait or an I/O callback is told.
    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    pub struct Outcome {
        /// How the wait ended: a `TP_WAIT_RESULT`, or the I/O operation's status.
        status: u32 = 0 | 0,
        _pad: [u8; pick(4, 0)] = 4 | 4,
        /// The `ApcContext` of the I/O operation, and its information.
        apc_context: GuestPtr<c_void> = 8 | 4,
        information: usize = 16 | 8,
    }
}

nt_types::abi_struct! {
    #[layout(size = 16, x86 = 16, no_padding)]
    /// A cleanup group, whose address is the `PTP_CLEANUP_GROUP`.
    #[repr(C)]
    pub struct CleanupGroup {
        /// Its first member, linked through [`Object::group_next`].
        members: GuestMutex<Members> = 0 | 0,
    }
}

#[repr(C)]
struct Members {
    head: ObjPtr,
    _pad: [u8; pick(0, 4)],
}

/// A callback instance (`PTP_CALLBACK_INSTANCE`), on the worker's stack:
/// the callback gets its address and sets the actions to take when it
/// returns through the `TpCallback*` functions, so it is reached through
/// field projections only (D688 rule 1).
#[repr(C)]
pub struct CallbackInstance {
    object: ObjPtr,
    event: Handle,
    semaphore: Handle,
    semaphore_count: i32,
    mutex: Handle,
    critical_section: GuestPtr<RtlCriticalSection>,
    dll: HModule,
    /// 1 once `TpDisassociateCallback` was called, and once it is settled whether the
    /// callback may run long.
    disassociated: u32,
    long: u32,
}

/// Waits per wait thread: 64 handles less the wake event.
const WAIT_SLOTS: usize = 63;

/// The armed wait objects of a wait thread.
type Slots = [ObjPtr; WAIT_SLOTS];

nt_types::abi_struct! {
    #[layout(size = 528, x86 = 528, no_padding)]
    /// A wait thread's block. A process-heap block a program can see in a heap
    /// walk, kept for the rest of the process.
    #[repr(C)]
    pub struct Waiter {
        slots: GuestMutex<SlotRoom> = 0 | 0,
        /// Its wake event, and the next wait thread.
        wake: Handle = 512 | 264,
        next: WaiterPtr = 520 | 268,
        _pad: [u8; pick(0, 256)] = 528 | 272,
    }
}

#[repr(C)]
struct SlotRoom {
    slots: Slots,
    _pad: [u8; pick(0, 4)],
}

nt_types::abi_struct! {
    #[layout(size = 184, x86 = 184, no_padding)]
    /// A callback object: a work item, timer, wait, simple callback or I/O object
    /// (D75, D268). It is a 184-byte process-heap block, a size a program can see
    /// in a heap walk (D688 rule 3), and its address is the `PTP_*` the program
    /// holds (rule 4).
    ///
    /// What has no other comment is written once, before another thread has the
    /// object.
    #[repr(C)]
    pub struct Object {
        /// A [`Kind`].
        kind: u32 = 0 | 0,
        /// Timers: what `TpIsTimerSet` reports. Under [`TIMERS`], as all of the
        /// timer's; read without it.
        reported: u32 = 4 | 4,
        /// The callback, of the kind's type, and its context.
        callback: GuestPtr<c_void> = 8 | 8,
        context: GuestPtr<c_void> = 16 | 12,
        /// The pool its callbacks run on, one of whose users it is.
        pool: PoolPtr = 24 | 16,
        /// Its cleanup group, NULL once it has left it, and the next member. Under
        /// the group's lock.
        group: GroupPtr = 32 | 20,
        /// Its callbacks queued or running, which `TpWaitFor*` waits on, and its
        /// references. Both change only by one atomic operation.
        pending: u64 = 40 | 24,
        refs: u64 = 48 | 32,
        group_next: ObjPtr = 56 | 40,
        /// The cleanup group's cancel callback and the environment's
        /// finalization callback.
        cancel_callback: FnPtr<CancelCallback> = 64 | 44,
        finalize: FnPtr<SimpleCallback> = 72 | 48,
        /// The activation context active when the object was made, with a
        /// reference; its callbacks run with it (D315).
        activation: GuestPtr<ActCtxObject> = 80 | 52,
        /// Timers: the due time (system time), the period (ms), whether set (1).
        /// I/O: its [key](io_key) instead of the due time.
        due: u64 = 88 | 56,
        period: u32 = 96 | 64,
        set: u32 = 100 | 68,
        /// The next in the list of its kind: [`TIMERS`] or [`IO_OBJECTS`].
        list_next: ObjPtr = 104 | 72,
        /// Waits: the wait thread it is armed in, NULL when not armed, its slot
        /// there, its handle (NULL when lost, [`drop_bad_handles`]) and its
        /// deadline (system time, or [`NO_DEADLINE`]). They change under the wait
        /// thread's lock; to arm also needs [`WAITERS`].
        waiter: WaiterPtr = 112 | 76,
        handle: Handle = 120 | 80,
        slot: u32 = 128 | 84,
        _pad0: [u8; pick(4, 0)] = 132 | 88,
        deadline: u64 = 136 | 88,
        /// I/O (D268).
        io: GuestMutex<Operations> = 144 | 96,
        _pad1: [u8; pick(0, 48)] = 168 | 120,
        /// I/O: kernelbase's word in [`TpObject`], which ntdll does not touch.
        win32_callback: u64 = 168 | 168,
        /// 1 if its environment says that its callbacks run long.
        runs_long: u32 = 176 | 176,
        /// Waits: which arming it is, under the wait thread's lock. What a wait thread
        /// finds out counts for the arming it looked at.
        arming: u32 = 180 | 180,
    }
}

// What kernelbase knows of an object (D691).
const _: () = assert!(size_of::<Object>() == size_of::<TpObject>());
const _: () = assert!(offset_of!(Object, win32_callback) == offset_of!(TpObject, win32_callback));

/// The started operations of an I/O object whose packet has not come, and how
/// many of them a cancelling wait discarded.
#[repr(C)]
struct Operations {
    started: u64,
    discarded: u64,
}

type PoolPtr = GuestPtr<Pool>;
type NodePtr = GuestPtr<Node>;
type ObjPtr = GuestPtr<Object>;
type GroupPtr = GuestPtr<CleanupGroup>;
type InstPtr = GuestPtr<CallbackInstance>;
type WaiterPtr = GuestPtr<Waiter>;
type EnvPtr = GuestPtr<TpCallbackEnvironV3>;

/// `PTP_SIMPLE_CALLBACK`, and the finalization callback.
pub(crate) type SimpleCallback = extern "system" fn(instance: InstPtr, context: GuestPtr<c_void>);
/// `PTP_WORK_CALLBACK`
pub(crate) type WorkCallback = extern "system" fn(instance: InstPtr, context: GuestPtr<c_void>, work: GuestPtr<Work>);
/// `PTP_TIMER_CALLBACK`
pub(crate) type TimerCallback =
    extern "system" fn(instance: InstPtr, context: GuestPtr<c_void>, timer: GuestPtr<Timer>);
/// `PTP_WAIT_CALLBACK`
pub(crate) type WaitCallback =
    extern "system" fn(instance: InstPtr, context: GuestPtr<c_void>, wait: GuestPtr<Wait>, result: u32);
/// `PTP_IO_CALLBACK`
pub(crate) type IoCallback = extern "system" fn(
    instance: InstPtr,
    context: GuestPtr<c_void>,
    apc_context: GuestPtr<c_void>,
    iosb: GuestPtr<IoStatusBlock>,
    io: GuestPtr<Io>,
);
/// `PTP_CLEANUP_GROUP_CANCEL_CALLBACK`
type CancelCallback = extern "system" fn(context: GuestPtr<c_void>, cleanup_context: GuestPtr<c_void>);

/// What an [`Object`] is.
#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
enum Kind {
    Work = 1,
    Timer = 2,
    Wait = 3,
    Simple = 4,
    Io = 5,
}

impl Kind {
    fn of(o: ObjPtr) -> Kind {
        match field!(o, Object.kind).read() {
            2 => Kind::Timer,
            3 => Kind::Wait,
            4 => Kind::Simple,
            5 => Kind::Io,
            _ => Kind::Work,
        }
    }
}

/// The [`Object`] that the program holds as one kind of `PTP_*`.
trait Held {
    const KIND: Kind;
    type Callback;
}

macro_rules! held {
    ($($(#[$doc:meta])* $name:ident($callback:ident);)*) => { $(
        $(#[$doc])*
        #[repr(transparent)]
        pub struct $name(Object);

        impl Held for $name {
            const KIND: Kind = Kind::$name;
            type Callback = $callback;
        }
    )* };
}

held! {
    /// A `TP_WORK`.
    Work(WorkCallback);
    /// A `TP_TIMER`.
    Timer(TimerCallback);
    /// A `TP_WAIT`.
    Wait(WaitCallback);
    /// A `TP_IO`.
    Io(IoCallback);
}

/// Windows' default maximum.
const DEFAULT_MAX: u32 = 500;

const WAIT_TIMEOUT: u32 = 258;
const WAIT_ABANDONED: u32 = 0x80;
const NO_DEADLINE: u64 = u64::MAX;

/// Raise `STATUS_INVALID_PARAMETER` in the caller, as Windows does for a NULL object, a
/// NULL callback and what else no pool can use (native run A31). It is also the answer,
/// for a handler that goes on.
pub(crate) fn refuse() -> NtStatus {
    crate::except::RtlRaiseStatus(NtStatus::INVALID_PARAMETER);
    NtStatus::INVALID_PARAMETER
}

/// A new block of zeros for a `T`, which every type here starts as.
fn zeroed<T>() -> Option<HeapBlock> {
    HeapBlock::new_zeroed(size_of::<T>() as u64)
}

/// Free a block that was given out. NULL is nothing.
fn free<T>(p: GuestPtr<T>) {
    drop(HeapBlock::from_raw(p.addr())); // raw-address: guest-common's owner takes a number
}

fn now() -> u64 {
    crate::time::RtlGetSystemTimePrecise()
}

/// Start a thread of the pool machinery at `start(parameter)`.
fn spawn<T>(start: ThreadStart, parameter: GuestPtr<T>, stack: StackSizes) -> NtStatus {
    let (process, start) = (Handle::CURRENT_PROCESS, FnPtr::of(start));
    let (none, no_handle) = (GuestPtr::null(), GuestPtr::null());
    let (reserve, commit) = (stack.reserve, stack.commit);
    RtlCreateUserThread(process, none, 0, 0, reserve, commit, start, parameter.cast(), no_handle, GuestPtr::null())
}

// ------------------------------------------------------------ pools

static DEFAULT_POOL: Atomic<PoolPtr> = Atomic::zero();

/// A new pool, with one user.
fn new_pool() -> Option<HeapBlock> {
    let block = zeroed::<Pool>()?;
    let p: PoolPtr = block.start();
    let state = field!(p, Pool.state).lock();
    locked_field!(state, PoolState.max).write(DEFAULT_MAX);
    // What a query tells of a pool that has not been told any (native run A31).
    locked_field!(state, PoolState.stack).write(image_stack_sizes());
    field!(p, Pool.users).store(1);
    Some(block)
}

/// The default pool, made on first use; NULL without memory.
fn default_pool() -> PoolPtr {
    let p = DEFAULT_POOL.load();
    if !p.is_null() {
        return p;
    }
    let Some(new) = new_pool() else { return GuestPtr::null() };
    match DEFAULT_POOL.compare_exchange(GuestPtr::null(), new.start()) {
        // It lives as long as the process.
        Ok(()) => new.into_ptr(),
        Err(other) => other,
    }
}

/// One user of `p` fewer. The last frees it, and the nodes it kept.
fn leave_pool(p: PoolPtr) {
    if field!(p, Pool.users).fetch_sub(1) == 1 {
        let kept = locked_field!(field!(p, Pool.state).lock(), PoolState.free).read();
        free_nodes(kept);
        free(p);
    }
}

/// Add `n` to a number under a pool's lock.
fn add(at: LockedPtr<'_, u32>, n: i32) {
    at.write(at.read().wrapping_add_signed(n));
}

fn add_spare(state: &GuestMutexGuard<PoolState>, n: i32) -> i32 {
    let at = locked_field!(state, PoolState.spare);
    at.write(at.read() + n);
    at.read()
}

/// Find a worker for a callback just queued: none is needed when one is on its
/// way that no earlier callback waits for; else a sleeping one is woken, or a
/// new one counted if the pool allows it, for which the stack's sizes are the
/// result. The thread itself starts once the lock is given back ([`start_worker`]).
fn want_worker(state: &GuestMutexGuard<PoolState>, p: PoolPtr) -> Option<StackSizes> {
    if add_spare(state, -1) >= 0 {
        return None;
    }
    if locked_field!(state, PoolState.idle).read() != 0 {
        add(locked_field!(state, PoolState.idle), -1);
        add(locked_field!(state, PoolState.woken), 1);
        add_spare(state, 1);
        RtlWakeConditionVariable(field!(p, Pool.work));
        return None;
    }
    new_worker(state, p)
}

/// Count a worker that is to start, if there may be another.
fn new_worker(state: &GuestMutexGuard<PoolState>, p: PoolPtr) -> Option<StackSizes> {
    let more = locked_field!(state, PoolState.threads).read() < locked_field!(state, PoolState.max).read();
    more.then(|| count_worker(state, p))
}

/// Count a worker that is to start: with which stack.
fn count_worker(state: &GuestMutexGuard<PoolState>, p: PoolPtr) -> StackSizes {
    add(locked_field!(state, PoolState.threads), 1);
    add_spare(state, 1);
    field!(p, Pool.users).fetch_add(1);
    locked_field!(state, PoolState.stack).read()
}

/// Start the worker that [`count_worker`] counted.
fn start_worker(p: PoolPtr, stack: StackSizes) -> NtStatus {
    let status = spawn(worker, p, stack);
    if status != NtStatus::SUCCESS {
        let state = field!(p, Pool.state).lock();
        add_spare(&state, -1);
        worker_ends(state, p);
    }
    status
}

/// Start the workers that `count` counts under the lock, one after another, until
/// there is none more or one cannot start: that one's status.
fn start_workers(p: PoolPtr, count: impl Fn(&GuestMutexGuard<PoolState>) -> Option<StackSizes>) -> NtStatus {
    loop {
        let state = field!(p, Pool.state).lock();
        let stack = if is_closed(&state) { None } else { count(&state) };
        drop(state);
        let Some(stack) = stack else { return NtStatus::SUCCESS };
        let status = start_worker(p, stack);
        if status != NtStatus::SUCCESS {
            return status;
        }
    }
}

/// A worker of `p` fewer.
fn worker_ends(state: GuestMutexGuard<PoolState>, p: PoolPtr) {
    add(locked_field!(state, PoolState.threads), -1);
    drop(state);
    leave_pool(p);
}

fn is_closed(state: &GuestMutexGuard<PoolState>) -> bool {
    locked_field!(state, PoolState.closed).read() != 0
}

/// `NTSTATUS RtlSetThreadPoolStartFunc(PRTL_START_POOL_THREAD StartPoolThread,
/// PRTL_EXIT_POOL_THREAD ExitPoolThread)`: a success that calls neither, also
/// when the legacy functions need more workers (native run 51923981536,
/// D1400).
#[unsafe(no_mangle)]
pub extern "system" fn RtlSetThreadPoolStartFunc(_start: FnPtr<c_void>, _exit: FnPtr<c_void>) -> NtStatus {
    NtStatus::SUCCESS
}

/// How long an idle worker polls its pool's queue before it sleeps, in
/// performance-counter units (100 ns), measured rather than counted in
/// spins, whose length differs from processor to processor (D424).
const LINGER_TICKS: u64 = 5_000;

/// Poll until a callback is queued, for [`LINGER_TICKS`] at most: false if that ran
/// out. The end of the pool is seen after it.
fn linger(p: PoolPtr) -> bool {
    let head = field!(p, Pool.head);
    let start = crate::time::performance_counter();
    let mut n = 0u32;
    while head.load().is_null() {
        core::hint::spin_loop();
        n += 1;
        if n.is_multiple_of(32) && crate::time::performance_counter().wrapping_sub(start) >= LINGER_TICKS {
            return false;
        }
    }
    true
}

/// Give back the lock that `state` holds, sleep until there may be news, and take
/// it again.
fn sleep(state: &GuestMutexGuard<PoolState>, p: PoolPtr) {
    // The lock is at the start of the mutex, which is at the start of the pool.
    RtlSleepConditionVariableSRW(field!(p, Pool.work), p.cast(), GuestPtr::null(), 0);
    // One that comes back unasked takes the place of the one woken, which is then
    // counted as asleep until it gets here: the sums stay right.
    let woken = locked_field!(state, PoolState.woken);
    if woken.read() != 0 {
        add(woken, -1);
        add_spare(state, -1);
    } else {
        add(locked_field!(state, PoolState.idle), -1);
    }
}

/// Give the calling worker the pool's base priority. It keeps that one (native run
/// 51923981536, D1400).
fn take_priority(p: PoolPtr) {
    let mut priority = field!(p, Pool.priority).load();
    if priority != 0 {
        let value = GuestPtr::of(&mut priority).cast();
        stubs::NtSetInformationThread(Handle::CURRENT_THREAD, thread_class::BASE_PRIORITY, value, 4);
    }
}

/// A worker thread: run queued callbacks until the pool is closed. Its spent
/// node goes back to the pool's free list the next time it holds the lock.
extern "system" fn worker(p: GuestPtr<c_void>) -> NtStatus {
    let p: PoolPtr = p.cast();
    let head = field!(p, Pool.head);
    // Whether it is still counted in `spare` as on its way.
    let mut coming = true;
    let mut spent: NodePtr = GuestPtr::null();
    take_priority(p);
    // Whether this worker's poll of the empty queue has run out since its
    // last callback: then it sleeps (D424). Before, it polled again at
    // once, and so never slept: an idle pool kept one processor busy for
    // good.
    let mut lingered = false;
    loop {
        let mut state = field!(p, Pool.state).lock();
        if coming {
            add_spare(&state, -1);
            coming = false;
        }
        if !spent.is_null() && !keep_node(&state, spent) {
            drop(state);
            free(spent);
            state = field!(p, Pool.state).lock();
        }
        while head.load().is_null() && !is_closed(&state) {
            // One idle worker at a time polls the queue for a moment before
            // it sleeps (D324): work posted meanwhile needs no wake-up. The
            // others sleep at once, so pollers never crowd the lock.
            if !lingered && locked_field!(state, PoolState.lingering).read() == 0 {
                locked_field!(state, PoolState.lingering).write(1);
                add_spare(&state, 1);
                drop(state);
                // Only a poll that saw no work counts: one that saw work
                // another worker then took may poll again.
                lingered = !linger(p);
                state = field!(p, Pool.state).lock();
                locked_field!(state, PoolState.lingering).write(0);
                add_spare(&state, -1);
                continue;
            }
            add(locked_field!(state, PoolState.idle), 1);
            sleep(&state, p);
        }
        let n = head.load();
        if n.is_null() {
            // The pool is closed.
            worker_ends(state, p);
            return NtStatus::SUCCESS;
        }
        let next = field!(n, Node.next).read();
        head.store(next);
        if next.is_null() {
            locked_field!(state, PoolState.tail).write(next);
        }
        add_spare(&state, 1);
        drop(state);
        run(field!(n, Node.object).read(), field!(n, Node.outcome).read());
        spent = n;
        lingered = false;
    }
}

/// Most spent nodes a pool keeps.
const FREE_MAX: u32 = 256;

/// Put spent node `n` on the free list. False past [`FREE_MAX`]: the caller frees
/// it once it has given the lock back.
fn keep_node(state: &GuestMutexGuard<PoolState>, n: NodePtr) -> bool {
    let (count, free) = (locked_field!(state, PoolState.free_count), locked_field!(state, PoolState.free));
    if count.read() >= FREE_MAX {
        return false;
    }
    field!(n, Node.next).write(free.read());
    free.write(n);
    add(count, 1);
    true
}

/// A node of the free list.
fn kept_node(state: &GuestMutexGuard<PoolState>) -> Option<NodePtr> {
    let free = locked_field!(state, PoolState.free);
    let n = free.read();
    if n.is_null() {
        return None;
    }
    free.write(field!(n, Node.next).read());
    add(locked_field!(state, PoolState.free_count), -1);
    Some(n)
}

/// Free the nodes from `n` on.
fn free_nodes(mut n: NodePtr) {
    while !n.is_null() {
        let next = field!(n, Node.next).read();
        free(n);
        n = next;
    }
}

// ------------------------------------------------------------ callbacks

/// Count a callback of `o`: it will run, or [`uncount`] takes it back.
fn count(o: ObjPtr) {
    field!(o, Object.pending).fetch_add(1);
}

/// One of `o`'s callbacks has finished (or will not run).
fn uncount(o: ObjPtr) {
    let pending = field!(o, Object.pending);
    if pending.fetch_sub(1) == 1 {
        wake_word_all(pending);
    }
}

fn hold(o: ObjPtr) {
    field!(o, Object.refs).fetch_add(1);
}

/// Drop a reference to `o`; the last frees it.
fn release(o: ObjPtr) {
    if field!(o, Object.refs).fetch_sub(1) == 1 {
        if Kind::of(o) == Kind::Io {
            forget_io(o);
        }
        crate::actctx::RtlReleaseActivationContext(field!(o, Object.activation).read());
        let p = field!(o, Object.pool).read();
        free(o);
        leave_pool(p);
    }
}

/// Queue a callback of `o`, which brings a count and a reference with it. False
/// without memory: both are given back.
fn queue(o: ObjPtr, outcome: Outcome) -> bool {
    let queued = enqueue(o, outcome);
    if !queued {
        uncount(o);
        release(o);
    }
    queued
}

/// [`queue`] with a count and a reference of its own.
fn submit(o: ObjPtr) -> bool {
    count(o);
    hold(o);
    queue(o, Outcome::default())
}

/// Put a callback of `o` on its pool's queue. Its node comes from the pool's free
/// list (D324), or the heap when that is empty. Once the pool is closed it is dropped,
/// and nobody is told (native run A32). False without memory.
fn enqueue(o: ObjPtr, outcome: Outcome) -> bool {
    let p = field!(o, Object.pool).read();
    let mut state = field!(p, Pool.state).lock();
    let n = match kept_node(&state) {
        Some(n) => n,
        None => {
            drop(state);
            // The queue's, then the free list's, until it is freed there.
            let Some(block) = zeroed::<Node>() else { return false };
            state = field!(p, Pool.state).lock();
            block.into_ptr()
        }
    };
    if is_closed(&state) {
        drop(state);
        free(n);
        drop_callback(o);
        return true;
    }
    field!(n, Node.next).write(GuestPtr::null());
    field!(n, Node.object).write(o);
    field!(n, Node.outcome).write(outcome);
    let tail = locked_field!(state, PoolState.tail);
    if tail.read().is_null() {
        field!(p, Pool.head).store(n);
    } else {
        field!(tail.read(), Node.next).write(n);
    }
    tail.write(n);
    let start = want_worker(&state, p);
    drop(state);
    if let Some(stack) = start {
        start_worker(p, stack);
    }
    true
}

/// A callback of `o` that was taken off the queue does not run. A simple callback
/// goes with it, as after its run ([`run`]).
fn drop_callback(o: ObjPtr) {
    let simple = Kind::of(o) == Kind::Simple;
    if simple {
        leave_group(o);
    }
    uncount(o);
    if simple {
        release(o);
    }
    release(o);
}

/// Drop the queued callbacks of `o`: whether there were any.
fn cancel_queued(o: ObjPtr) -> bool {
    let p = field!(o, Object.pool).read();
    let state = field!(p, Pool.state).lock();
    let (mut prev, mut n) = (NodePtr::null(), field!(p, Pool.head).load());
    let (mut dropped, mut surplus) = (0u32, NodePtr::null());
    while !n.is_null() {
        let next = field!(n, Node.next).read();
        if field!(n, Node.object).read() == o {
            if prev.is_null() {
                field!(p, Pool.head).store(next);
            } else {
                field!(prev, Node.next).write(next);
            }
            if next.is_null() {
                locked_field!(state, PoolState.tail).write(prev);
            }
            if !keep_node(&state, n) {
                field!(n, Node.next).write(surplus);
                surplus = n;
            }
            add_spare(&state, 1);
            dropped += 1;
        } else {
            prev = n;
        }
        n = next;
    }
    drop(state);
    free_nodes(surplus);
    for _ in 0..dropped {
        uncount(o);
        release(o);
    }
    dropped != 0
}

/// Wait until `o` has no callback queued or running. In an exit that has ended
/// the other threads no callback will ever end, and there is nothing to wait
/// for: that Windows' DllMain gets out of such a wait too is inferred.
fn wait_idle(o: ObjPtr) {
    let pending = field!(o, Object.pending);
    loop {
        let v = pending.load();
        if v == 0 || crate::exit::alone() {
            return;
        }
        wait_changed(pending, v);
    }
}

const STATUS_THREADPOOL_SET_EVENT_ON_COMPLETION_FAILED: NtStatus = NtStatus(0xC000_070B);
const STATUS_THREADPOOL_RELEASE_SEMAPHORE_ON_COMPLETION_FAILED: NtStatus = NtStatus(0xC000_070C);
const STATUS_THREADPOOL_RELEASE_MUTEX_ON_COMPLETION_FAILED: NtStatus = NtStatus(0xC000_070D);
const STATUS_THREADPOOL_FREE_LIBRARY_ON_COMPLETION_FAILED: NtStatus = NtStatus(0xC000_070E);

/// Run one callback of `o`, then the instance's actions.
fn run(o: ObjPtr, outcome: Outcome) {
    let mut instance = CallbackInstance {
        object: o,
        event: Handle::NULL,
        semaphore: Handle::NULL,
        semaphore_count: 0,
        mutex: Handle::NULL,
        critical_section: GuestPtr::null(),
        dll: HModule::NULL,
        disassociated: 0,
        long: field!(o, Object.runs_long).read(),
    };
    // The callback writes the instance through its address: from here on it
    // is reached only through `i`.
    let i = InstPtr::of(&mut instance);
    let kind = Kind::of(o);
    let context = field!(o, Object.context).read();
    let callback = field!(o, Object.callback).read().addr(); // raw-address: of the type that `kind` says
    let activation = field!(o, Object.activation).read();
    let activation = if activation.is_null() { None } else { PoolActivation::push(activation) };
    match kind {
        Kind::Simple => ptr::GuestFn::<SimpleCallback>::new(callback).call((i, context)), // raw-address: of the type that `kind` says
        Kind::Work => ptr::GuestFn::<WorkCallback>::new(callback).call((i, context, o.cast())), // raw-address: of the type that `kind` says
        Kind::Timer => ptr::GuestFn::<TimerCallback>::new(callback).call((i, context, o.cast())), // raw-address: of the type that `kind` says
        Kind::Wait => ptr::GuestFn::<WaitCallback>::new(callback).call((i, context, o.cast(), outcome.status)), // raw-address: of the type that `kind` says
        Kind::Io => {
            // The block is on this stack (D268).
            let mut iosb = IoStatusBlock { status: outcome.status as Ptr, information: outcome.information as Ptr }; // raw-address: a status and a size, as wide as a pointer
            let iosb = GuestPtr::of(&mut iosb);
            ptr::GuestFn::<IoCallback>::new(callback).call((i, context, outcome.apc_context, iosb, o.cast())); // raw-address: of the type that `kind` says
        }
    }
    // The environment's finalization callback follows every callback run
    // (the oracle).
    if let Some(finalize) = field!(o, Object.finalize).read().get() {
        finalize.call((i, context));
    }
    // Popped by cookie, the result ignored (`PoolActivation`).
    drop(activation);
    // An action that fails raises here, where no handler of the callback's is left
    // (native run A33; for a DLL it is inferred from the name of the status).
    let succeeds = |status: NtStatus, or: NtStatus| {
        if status != NtStatus::SUCCESS {
            crate::except::RtlRaiseStatus(or);
        }
    };
    let event = field!(i, CallbackInstance.event).read();
    if !event.is_null() {
        succeeds(stubs::NtSetEvent(event, GuestPtr::null()), STATUS_THREADPOOL_SET_EVENT_ON_COMPLETION_FAILED);
    }
    let semaphore = field!(i, CallbackInstance.semaphore).read();
    if !semaphore.is_null() {
        let count = field!(i, CallbackInstance.semaphore_count).read();
        succeeds(
            stubs::NtReleaseSemaphore(semaphore, count, GuestPtr::null()),
            STATUS_THREADPOOL_RELEASE_SEMAPHORE_ON_COMPLETION_FAILED,
        );
    }
    let mutex = field!(i, CallbackInstance.mutex).read();
    if !mutex.is_null() {
        succeeds(stubs::NtReleaseMutant(mutex, GuestPtr::null()), STATUS_THREADPOOL_RELEASE_MUTEX_ON_COMPLETION_FAILED);
    }
    let section = field!(i, CallbackInstance.critical_section).read();
    if !section.is_null() {
        crate::critsec::RtlLeaveCriticalSection(section);
    }
    let dll = field!(i, CallbackInstance.dll).read();
    if !dll.is_null() {
        succeeds(stubs::LdrUnloadDll(dll), STATUS_THREADPOOL_FREE_LIBRARY_ON_COMPLETION_FAILED);
    }
    let simple = kind == Kind::Simple;
    if simple {
        // Before it counts as done: whoever waits for that may then free the
        // group.
        leave_group(o);
    }
    if field!(i, CallbackInstance.disassociated).read() == 0 {
        uncount(o);
    }
    if simple {
        // A simple callback is its own creator: it goes after one run.
        release(o);
    }
    release(o);
}

// ------------------------------------------------------------ objects

/// What a callback environment says, NULL for none. It is the program's, read
/// field by field: a V1 environment is shorter than a V3 one (D691).
struct Environment {
    pool: PoolPtr,
    finalize: FnPtr<SimpleCallback>,
    group: GroupPtr,
    cancel_callback: FnPtr<CancelCallback>,
    runs_long: u32,
}

impl Environment {
    /// An unknown priority is `STATUS_INVALID_PARAMETER`, and an unknown flag raises it
    /// (native run A31).
    fn read(e: EnvPtr) -> Result<Environment, NtStatus> {
        /// `LongFunction` and `Persistent`.
        const LONG: u32 = 1;
        const FLAGS: u32 = LONG | 2;
        /// `TP_CALLBACK_PRIORITY_LOW`.
        const LOWEST: u32 = 2;
        let mut environment = Environment {
            pool: GuestPtr::null(),
            finalize: FnPtr::null(),
            group: GuestPtr::null(),
            cancel_callback: FnPtr::null(),
            runs_long: 0,
        };
        if !e.is_null() {
            // Only a V3 environment has a priority.
            let priority = field!(e, TpCallbackEnvironV3.callback_priority);
            let flags = field!(e, TpCallbackEnvironV3.flags).read_once();
            if flags & !FLAGS != 0 {
                return Err(refuse());
            }
            environment.runs_long = flags & LONG;
            if field!(e, TpCallbackEnvironV3.version).read() == 3 && priority.read() > LOWEST {
                return Err(NtStatus::INVALID_PARAMETER);
            }
            environment.pool = field!(e, TpCallbackEnvironV3.pool).cast().read();
            environment.finalize = field!(e, TpCallbackEnvironV3.finalization_callback).cast().read();
            environment.group = field!(e, TpCallbackEnvironV3.cleanup_group).cast().read();
            if !environment.group.is_null() {
                environment.cancel_callback =
                    field!(e, TpCallbackEnvironV3.cleanup_group_cancel_callback).cast().read();
            }
        }
        Ok(environment)
    }
}

/// An object that its creator has not got yet.
struct NewObject {
    object: ObjPtr,
    /// The group it is to [join](NewObject::join).
    group: GroupPtr,
}

impl Drop for NewObject {
    fn drop(&mut self) {
        close(self.object);
    }
}

impl NewObject {
    /// An object of `kind` for `callback(context)` in environment `e`, with the
    /// creator's reference.
    fn new<F>(kind: Kind, callback: FnPtr<F>, context: GuestPtr<c_void>, e: EnvPtr) -> Result<NewObject, NtStatus> {
        if callback.is_null() {
            return Err(refuse());
        }
        // All that may fault, before anything is made.
        let environment = Environment::read(e)?;
        let pool = if environment.pool.is_null() { default_pool() } else { environment.pool };
        if pool.is_null() {
            return Err(NtStatus::NO_MEMORY);
        }
        field!(pool, Pool.users).read_once();
        // Whole before anything else can reach it (D691).
        let block = zeroed::<Object>().ok_or(NtStatus::NO_MEMORY)?;
        let o: ObjPtr = block.start();
        field!(o, Object.kind).write(kind as u32);
        field!(o, Object.callback).write(GuestPtr::new(callback.addr())); // raw-address: of the type that `kind` says
        field!(o, Object.context).write(context);
        field!(o, Object.pool).write(pool);
        field!(o, Object.refs).write(1);
        field!(o, Object.cancel_callback).write(environment.cancel_callback);
        field!(o, Object.finalize).write(environment.finalize);
        field!(o, Object.runs_long).write(environment.runs_long);
        crate::actctx::RtlGetActiveActivationContext(field!(o, Object.activation));
        field!(pool, Pool.users).fetch_add(1);
        let _ = block.into_raw();
        Ok(NewObject { object: o, group: environment.group })
    }

    /// The object is its group's member from now on, if it has one.
    fn join(&self) {
        if self.group.is_null() {
            return;
        }
        let members = field!(self.group, CleanupGroup.members).lock();
        let head = locked_field!(members, Members.head);
        field!(self.object, Object.group).write(self.group);
        field!(self.object, Object.group_next).write(head.read());
        head.write(self.object);
    }

    /// The creator's, from now on.
    fn into_raw(self) -> ObjPtr {
        let o = self.object;
        core::mem::forget(self);
        o
    }
}

/// `TpAlloc*`: a new object at `out`.
fn allocate<K: Held>(
    out: GuestPtr<GuestPtr<K>>,
    callback: FnPtr<K::Callback>,
    context: GuestPtr<c_void>,
    e: EnvPtr,
) -> NtStatus {
    if out.is_null() {
        return refuse();
    }
    match NewObject::new(K::KIND, callback, context, e) {
        Ok(object) => hand_out(out, object),
        Err(status) => status,
    }
}

/// Give the program `object` at `out`, then its group. If it cannot be written there,
/// the object goes with the call's frame.
fn hand_out<K: Held>(out: GuestPtr<GuestPtr<K>>, object: NewObject) -> NtStatus {
    let (object, ()) = ptr::keeping(object, |object| out.write(object.object.cast()));
    object.join();
    object.into_raw();
    NtStatus::SUCCESS
}

/// Remove `o` from its cleanup group, if it is in one.
fn leave_group(o: ObjPtr) {
    let g = field!(o, Object.group).load();
    if g.is_null() {
        return;
    }
    let members = field!(g, CleanupGroup.members).lock();
    let head = locked_field!(members, Members.head);
    let next = field!(o, Object.group_next).read();
    if head.read() == o {
        head.write(next);
    } else {
        let mut at = head.read();
        while !at.is_null() {
            let link = field!(at, Object.group_next);
            at = link.read();
            if at == o {
                link.write(next);
                break;
            }
        }
    }
    field!(o, Object.group).store(GuestPtr::null());
}

/// Stop whatever would queue new callbacks of `o`: its timer or wait.
fn disarm(o: ObjPtr) {
    match Kind::of(o) {
        Kind::Timer => _ = set_timer(o, None),
        Kind::Wait => _ = disarm_wait(o),
        Kind::Simple | Kind::Work | Kind::Io => {}
    }
}

/// `TpRelease*`: no new callbacks of `o`; it goes when its callbacks have run.
fn close(o: ObjPtr) {
    if o.is_null() {
        refuse();
        return;
    }
    disarm(o);
    leave_group(o);
    release(o);
}

/// `TpWaitFor*`.
fn wait_callbacks(o: ObjPtr, cancel: u32) {
    if o.is_null() {
        refuse();
        return;
    }
    if cancel != 0 {
        disarm(o);
        discard_started(o);
        cancel_queued(o);
    }
    wait_idle(o);
}

// ------------------------------------------------------------ the pool's functions

/// `NTSTATUS TpAllocPool(PTP_POOL *PoolReturn, PVOID Reserved)`
#[unsafe(no_mangle)]
pub extern "system" fn TpAllocPool(out: GuestPtr<PoolPtr>, reserved: GuestPtr<c_void>) -> NtStatus {
    if out.is_null() || !reserved.is_null() {
        return refuse();
    }
    let Some(block) = new_pool() else { return NtStatus::NO_MEMORY };
    // The program's, for `TpReleasePool`.
    crate::heap::give(out, block);
    NtStatus::SUCCESS
}

/// `VOID TpReleasePool(PTP_POOL Pool)`: "The thread pool is closed immediately if
/// there are no outstanding work, I/O, timer, or wait objects that are bound to the
/// pool; otherwise, the thread pool is released asynchronously after all the
/// outstanding objects are freed." (Learn, `CloseThreadpool`) The callbacks that run
/// go on, those that are queued are dropped, and so is every later one (native run
/// A31, D1427). A wait for a later one, which does not return on Windows, does here.
#[unsafe(no_mangle)]
pub extern "system" fn TpReleasePool(p: PoolPtr) {
    if p.is_null() {
        refuse();
        return;
    }
    if p == DEFAULT_POOL.load() {
        return;
    }
    let state = field!(p, Pool.state).lock();
    if is_closed(&state) {
        return;
    }
    locked_field!(state, PoolState.closed).write(1);
    let mut n = field!(p, Pool.head).swap(GuestPtr::null());
    locked_field!(state, PoolState.tail).write(GuestPtr::null());
    RtlWakeAllConditionVariable(field!(p, Pool.work));
    drop(state);
    while !n.is_null() {
        let (next, o) = (field!(n, Node.next).read(), field!(n, Node.object).read());
        free(n);
        drop_callback(o);
        n = next;
    }
    leave_pool(p);
}

/// `VOID TpSetPoolMaxThreads(PTP_POOL Pool, LONG MaxThreads)`: a higher one starts
/// workers for the callbacks that wait for one, and a negative one is refused (native run
/// A31).
#[unsafe(no_mangle)]
pub extern "system" fn TpSetPoolMaxThreads(p: PoolPtr, max: i32) {
    if p.is_null() || max < 0 {
        refuse();
        return;
    }
    locked_field!(field!(p, Pool.state).lock(), PoolState.max).write(max.max(1) as u32);
    start_workers(p, |state| {
        let waits = locked_field!(state, PoolState.spare).read() < 0;
        waits.then(|| new_worker(state, p)).flatten()
    });
}

/// `NTSTATUS TpSetPoolMinThreads(PTP_POOL Pool, LONG MinThreads)`: starts
/// workers up to the minimum, also past the maximum; a negative one is refused (native
/// run A31).
#[unsafe(no_mangle)]
pub extern "system" fn TpSetPoolMinThreads(p: PoolPtr, min: i32) -> NtStatus {
    if p.is_null() || min < 0 {
        return refuse();
    }
    start_workers(p, |state| {
        let more = locked_field!(state, PoolState.threads).read() < min as u32;
        more.then(|| count_worker(state, p))
    })
}

/// `NTSTATUS TpSetPoolThreadBasePriority(PTP_POOL Pool, LONG BasePriority)`:
/// "values >= 15 to 16 and values <= -15 to -16" (phnt). For the workers that start
/// after it ([`take_priority`]).
#[unsafe(no_mangle)]
pub extern "system" fn TpSetPoolThreadBasePriority(p: PoolPtr, priority: i32) -> NtStatus {
    if p.is_null() {
        return NtStatus::INVALID_PARAMETER;
    }
    field!(p, Pool.priority).store(match priority {
        15.. => thread_class::SATURATION,
        ..=-15 => -thread_class::SATURATION,
        p => p,
    });
    NtStatus::SUCCESS
}

/// `NTSTATUS TpSetPoolStackInformation(PTP_POOL Pool, PTP_POOL_STACK_INFORMATION Info)`
#[unsafe(no_mangle)]
pub extern "system" fn TpSetPoolStackInformation(p: PoolPtr, info: GuestPtr<TpPoolStackInformation>) -> NtStatus {
    if p.is_null() || info.is_null() {
        return NtStatus::INVALID_PARAMETER;
    }
    let info = info.read();
    let state = field!(p, Pool.state).lock();
    let stack = StackSizes { reserve: info.stack_reserve as usize, commit: info.stack_commit as usize };
    locked_field!(state, PoolState.stack).write(stack);
    NtStatus::SUCCESS
}

/// `NTSTATUS TpQueryPoolStackInformation(PTP_POOL Pool, PTP_POOL_STACK_INFORMATION Info)`
#[unsafe(no_mangle)]
pub extern "system" fn TpQueryPoolStackInformation(p: PoolPtr, info: GuestPtr<TpPoolStackInformation>) -> NtStatus {
    if p.is_null() || info.is_null() {
        return NtStatus::INVALID_PARAMETER;
    }
    let state = field!(p, Pool.state).lock();
    let stack = locked_field!(state, PoolState.stack).read();
    drop(state);
    info.write(TpPoolStackInformation { stack_reserve: stack.reserve as Ptr, stack_commit: stack.commit as Ptr }); // raw-address: a size, as wide as a pointer
    NtStatus::SUCCESS
}

// ------------------------------------------------------------ work

/// `NTSTATUS TpAllocWork(PTP_WORK *WorkReturn, PTP_WORK_CALLBACK Callback, PVOID Context,
/// PTP_CALLBACK_ENVIRON CallbackEnviron)`
#[unsafe(no_mangle)]
pub extern "system" fn TpAllocWork(
    out: GuestPtr<GuestPtr<Work>>,
    callback: FnPtr<WorkCallback>,
    context: GuestPtr<c_void>,
    e: EnvPtr,
) -> NtStatus {
    allocate(out, callback, context, e)
}

/// `VOID TpPostWork(PTP_WORK Work)`
#[unsafe(no_mangle)]
pub extern "system" fn TpPostWork(w: GuestPtr<Work>) {
    if w.is_null() {
        refuse();
        return;
    }
    submit(w.cast());
}

/// `VOID TpWaitForWork(PTP_WORK Work, LOGICAL CancelPendingCallbacks)`
#[unsafe(no_mangle)]
pub extern "system" fn TpWaitForWork(w: GuestPtr<Work>, cancel: u32) {
    wait_callbacks(w.cast(), cancel);
}

/// `VOID TpReleaseWork(PTP_WORK Work)`
#[unsafe(no_mangle)]
pub extern "system" fn TpReleaseWork(w: GuestPtr<Work>) {
    close(w.cast());
}

/// `NTSTATUS TpSimpleTryPost(PTP_SIMPLE_CALLBACK Callback, PVOID Context,
/// PTP_CALLBACK_ENVIRON CallbackEnviron)`
#[unsafe(no_mangle)]
pub extern "system" fn TpSimpleTryPost(
    callback: FnPtr<SimpleCallback>,
    context: GuestPtr<c_void>,
    e: EnvPtr,
) -> NtStatus {
    match NewObject::new(Kind::Simple, callback, context, e) {
        Ok(object) => {
            object.join();
            if !submit(object.object) {
                return NtStatus::NO_MEMORY;
            }
            // Its creator's reference goes with its one run.
            object.into_raw();
            NtStatus::SUCCESS
        }
        Err(status) => status,
    }
}

// ------------------------------------------------------------ callback instances

/// What a callback asks for its end: each of the actions once, the first one stays, and
/// NULL is refused (native runs A32 and A33; NULL for a semaphore and a mutex is
/// inferred). True if it is this one.
fn ask<T: ptr::Pod + PartialEq + Default>(at: GuestPtr<T>, value: T) -> bool {
    let first = value != T::default() && at.read() == T::default();
    if first {
        at.write(value);
    } else {
        refuse();
    }
    first
}

/// `VOID TpCallbackSetEventOnCompletion(PTP_CALLBACK_INSTANCE Instance, HANDLE Event)`
#[unsafe(no_mangle)]
pub extern "system" fn TpCallbackSetEventOnCompletion(i: InstPtr, event: Handle) {
    ask(field!(i, CallbackInstance.event), event);
}

/// `VOID TpCallbackReleaseSemaphoreOnCompletion(PTP_CALLBACK_INSTANCE Instance,
/// HANDLE Semaphore, LONG ReleaseCount)`
#[unsafe(no_mangle)]
pub extern "system" fn TpCallbackReleaseSemaphoreOnCompletion(i: InstPtr, semaphore: Handle, count: i32) {
    if ask(field!(i, CallbackInstance.semaphore), semaphore) {
        field!(i, CallbackInstance.semaphore_count).write(count);
    }
}

/// `VOID TpCallbackReleaseMutexOnCompletion(PTP_CALLBACK_INSTANCE Instance, HANDLE Mutex)`
#[unsafe(no_mangle)]
pub extern "system" fn TpCallbackReleaseMutexOnCompletion(i: InstPtr, mutex: Handle) {
    ask(field!(i, CallbackInstance.mutex), mutex);
}

/// `VOID TpCallbackLeaveCriticalSectionOnCompletion(PTP_CALLBACK_INSTANCE Instance,
/// PRTL_CRITICAL_SECTION CriticalSection)`
#[unsafe(no_mangle)]
pub extern "system" fn TpCallbackLeaveCriticalSectionOnCompletion(i: InstPtr, section: GuestPtr<RtlCriticalSection>) {
    ask(field!(i, CallbackInstance.critical_section), section);
}

/// `VOID TpCallbackUnloadDllOnCompletion(PTP_CALLBACK_INSTANCE Instance, PVOID DllHandle)`
#[unsafe(no_mangle)]
pub extern "system" fn TpCallbackUnloadDllOnCompletion(i: InstPtr, dll: HModule) {
    ask(field!(i, CallbackInstance.dll), dll);
}

/// `NTSTATUS TpCallbackMayRunLong(PTP_CALLBACK_INSTANCE Instance)`: another worker
/// can always start (up to the pool's maximum), so this succeeds unless the
/// pool is at it. A callback asks once, and not at all if its environment said that it
/// runs long (native runs A32 and A33).
#[unsafe(no_mangle)]
pub extern "system" fn TpCallbackMayRunLong(i: InstPtr) -> NtStatus {
    if !ask(field!(i, CallbackInstance.long), 1) {
        return NtStatus::INVALID_PARAMETER;
    }
    let o = field!(i, CallbackInstance.object).read();
    let state = field!(field!(o, Object.pool).read(), Pool.state).lock();
    let room = locked_field!(state, PoolState.threads).read() < locked_field!(state, PoolState.max).read();
    if room || locked_field!(state, PoolState.idle).read() > 0 { NtStatus::SUCCESS } else { NtStatus::TOO_MANY_THREADS }
}

/// `VOID TpDisassociateCallback(PTP_CALLBACK_INSTANCE Instance)`: the callback no longer
/// counts for `TpWaitFor*`. Once (native run A32).
#[unsafe(no_mangle)]
pub extern "system" fn TpDisassociateCallback(i: InstPtr) {
    let disassociated = field!(i, CallbackInstance.disassociated);
    if ask(disassociated, 1) {
        let o = field!(i, CallbackInstance.object).read();
        if Kind::of(o) == Kind::Simple {
            leave_group(o); // as when it ends (`run`)
        }
        uncount(o);
    }
}

// ------------------------------------------------------------ timers

/// The set timers: the first of them.
static TIMERS: RwLock<ObjPtr> = RwLock::new(GuestPtr::null());
/// Counts the changes of the list, for the timer thread's sleep.
static TIMERS_CHANGED: AtomicU32 = AtomicU32::new(0);
/// Whether the timer thread runs.
static TIMER_THREAD: AtomicBool = AtomicBool::new(false);

/// When a timer goes off: first at `due` (system time), then every `period`
/// milliseconds, unless that is 0.
struct Schedule {
    due: u64,
    period: u32,
}

/// Unlink `o` from the list of its kind, whose lock the caller holds.
fn unlist(first: &mut ObjPtr, o: ObjPtr) {
    let next = field!(o, Object.list_next).read();
    if *first == o {
        *first = next;
        return;
    }
    let mut at = *first;
    while !at.is_null() {
        let link = field!(at, Object.list_next);
        at = link.read();
        if at == o {
            link.write(next);
            return;
        }
    }
}

/// Set timer `t`, or cancel it. Returns whether it was set.
fn set_timer(t: ObjPtr, schedule: Option<Schedule>) -> bool {
    let starts = schedule.is_some();
    let mut timers = TIMERS.write();
    let set = field!(t, Object.set);
    let was = set.read() != 0;
    if was {
        unlist(&mut timers, t);
        set.write(0);
    }
    field!(t, Object.reported).store(starts.into());
    if let Some(Schedule { due, period }) = schedule {
        field!(t, Object.due).write(due);
        field!(t, Object.period).write(period);
        set.write(1);
        hold(t);
        field!(t, Object.list_next).write(*timers);
        *timers = t;
    }
    TIMERS_CHANGED.fetch_add(1, Ordering::AcqRel);
    drop(timers);
    wake_word_all(word_of(&TIMERS_CHANGED));
    if was {
        release(t);
    }
    if starts {
        start_once(&TIMER_THREAD, timer_thread);
    }
    was
}

/// Start the one thread of its kind, unless it `runs`: whether it does now.
fn start_once(runs: &AtomicBool, start: ThreadStart) -> bool {
    let has_it = runs.swap(true, Ordering::AcqRel)
        || spawn(start, GuestPtr::<c_void>::null(), StackSizes::default()) == NtStatus::SUCCESS;
    if !has_it {
        runs.store(false, Ordering::Release);
    }
    has_it
}

fn word_of(word: &'static AtomicU32) -> GuestPtr<u32> {
    GuestPtr::new(word.as_ptr() as u64) // raw-address: where the static is
}

/// The timers that are due, as many as there is room for, each counted and held
/// for its callback, and when to look again.
fn due_timers(due: &mut [ObjPtr; 32]) -> (usize, u64) {
    let mut timers = TIMERS.write();
    let t_now = now();
    let (mut n, mut next) = (0, NO_DEADLINE);
    let mut t = *timers;
    while !t.is_null() {
        let after = field!(t, Object.list_next).read();
        let at = field!(t, Object.due);
        if at.read() <= t_now {
            if n == due.len() {
                return (n, t_now);
            }
            due[n] = t;
            n += 1;
            count(t);
            let period = field!(t, Object.period).read();
            if period == 0 {
                // The reference of the set timer is its callback's now.
                unlist(&mut timers, t);
                field!(t, Object.set).write(0);
            } else {
                hold(t);
                // One callback per expiry (D254, as D253 for NT timers):
                // overdue by several periods, the next due time is the
                // first period boundary after now, not now.
                let p = u64::from(period) * 10_000;
                at.write(t_now.saturating_add(p - (t_now - at.read()) % p));
                next = next.min(at.read());
            }
        } else {
            next = next.min(at.read());
        }
        t = after;
    }
    (n, next)
}

/// The timer thread: queue each timer's callback when it is due.
extern "system" fn timer_thread(_: GuestPtr<c_void>) -> NtStatus {
    loop {
        let seen = TIMERS_CHANGED.load(Ordering::Acquire);
        let mut due = [GuestPtr::null(); 32];
        let (n, next) = due_timers(&mut due);
        for &t in &due[..n] {
            queue(t, Outcome::default());
        }
        sleep_until(word_of(&TIMERS_CHANGED), seen, next);
    }
}

/// Sleep while the counter at `word` is `seen`, until `deadline` (system
/// time) at the latest.
fn sleep_until(word: GuestPtr<u32>, seen: u32, deadline: u64) {
    if deadline == NO_DEADLINE {
        wait_changed(word, seen);
        return;
    }
    let mut left = time_until(deadline);
    if left != 0 {
        wait_while(word, seen, GuestPtr::of(&mut left));
    }
}

/// From now to `deadline`, as a `LARGE_INTEGER` time-out has it: not above 0.
fn time_until(deadline: u64) -> i64 {
    -(deadline.saturating_sub(now()).min(i64::MAX as u64) as i64)
}

/// A `LARGE_INTEGER*` due time as system time: negative is relative.
fn due_time(at: GuestPtr<i64>) -> u64 {
    let v = at.read_once();
    if v < 0 { now().saturating_add(v.unsigned_abs()) } else { v as u64 }
}

/// `NTSTATUS TpAllocTimer(PTP_TIMER *Timer, PTP_TIMER_CALLBACK Callback, PVOID Context,
/// PTP_CALLBACK_ENVIRON CallbackEnviron)`
#[unsafe(no_mangle)]
pub extern "system" fn TpAllocTimer(
    out: GuestPtr<GuestPtr<Timer>>,
    callback: FnPtr<TimerCallback>,
    context: GuestPtr<c_void>,
    e: EnvPtr,
) -> NtStatus {
    allocate(out, callback, context, e)
}

/// `LOGICAL TpSetTimerEx(PTP_TIMER Timer, PLARGE_INTEGER DueTime, LONG Period, LONG WindowLength)`:
/// whether the timer was set before. NULL cancels it.
#[unsafe(no_mangle)]
pub extern "system" fn TpSetTimerEx(t: GuestPtr<Timer>, due: GuestPtr<i64>, period: u32, _window: u32) -> u32 {
    if t.is_null() {
        refuse();
        return 0;
    }
    let schedule = if due.is_null() { None } else { Some(Schedule { due: due_time(due), period }) };
    set_timer(t.cast(), schedule).into()
}

/// `VOID TpSetTimer(PTP_TIMER Timer, PLARGE_INTEGER DueTime, LONG Period, LONG WindowLength)`
#[unsafe(no_mangle)]
pub extern "system" fn TpSetTimer(t: GuestPtr<Timer>, due: GuestPtr<i64>, period: u32, window: u32) {
    TpSetTimerEx(t, due, period, window);
}

/// `LOGICAL TpIsTimerSet(PTP_TIMER Timer)`
#[unsafe(no_mangle)]
pub extern "system" fn TpIsTimerSet(t: GuestPtr<Timer>) -> u32 {
    if t.is_null() {
        refuse();
        return 0;
    }
    field!(t.cast::<Object>(), Object.reported).load()
}

/// `VOID TpWaitForTimer(PTP_TIMER Timer, LOGICAL CancelPendingCallbacks)`
#[unsafe(no_mangle)]
pub extern "system" fn TpWaitForTimer(t: GuestPtr<Timer>, cancel: u32) {
    wait_callbacks(t.cast(), cancel);
}

/// `VOID TpReleaseTimer(PTP_TIMER Timer)`
#[unsafe(no_mangle)]
pub extern "system" fn TpReleaseTimer(t: GuestPtr<Timer>) {
    close(t.cast());
}

// ------------------------------------------------------------ waits

/// The wait threads: the first of them. Who holds it alone arms and disarms. It is
/// taken before a wait thread's own lock.
static WAITERS: RwLock<WaiterPtr> = RwLock::new(GuestPtr::null());

type SlotGuard = GuestMutexGuard<SlotRoom>;

fn slot(slots: &SlotGuard, i: usize) -> LockedPtr<'_, ObjPtr> {
    locked_field!(slots, SlotRoom.slots).element(i)
}

/// Tell wait thread `w` that its slots changed.
fn wake(w: WaiterPtr) {
    stubs::NtSetEvent(field!(w, Waiter.wake).load(), GuestPtr::null());
}

/// Another wait thread, with nothing to wait for yet. It is the list's for the rest
/// of the process.
fn new_waiter() -> Option<WaiterPtr> {
    let block = zeroed::<Waiter>()?;
    let w: WaiterPtr = block.start();
    let event = new_wake_event()?;
    field!(w, Waiter.wake).write(event.get());
    if spawn(wait_thread, w, StackSizes::default()) != NtStatus::SUCCESS {
        return None;
    }
    let _ = (event.into_raw(), block.into_raw());
    Some(w)
}

fn new_wake_event() -> Option<OwnedHandle> {
    use nt_types::sync::event::ALL_ACCESS;
    OwnedHandle::made(|out| stubs::NtCreateEvent(out, ALL_ACCESS, GuestPtr::null(), 1, 0)).ok()
}

/// The wait thread that `o` is armed in, and the lock of its slots.
fn armed_in(_waiters: &WriteGuard<'_, WaiterPtr>, o: ObjPtr) -> Option<(WaiterPtr, SlotGuard)> {
    let w = field!(o, Object.waiter).load();
    if w.is_null() {
        return None;
    }
    let slots = field!(w, Waiter.slots).lock();
    // Its thread may have fired it before the lock was had: then it is
    // not armed, and holds no slot.
    (field!(o, Object.waiter).load() == w).then_some((w, slots))
}

/// Empty the slot of `o`, which is armed in the wait thread of `slots`.
fn clear_slot(slots: &SlotGuard, o: ObjPtr) {
    slot(slots, field!(o, Object.slot).read() as usize).write(GuestPtr::null());
    field!(o, Object.waiter).store(GuestPtr::null());
}

/// What `o` waits for from now on. It is a new arming, unless it `goes_on` with one for
/// the same handle.
fn wait_for(_slots: &SlotGuard, o: ObjPtr, handle: Handle, deadline: u64, goes_on: bool) {
    let arming = field!(o, Object.arming);
    arming.write(arming.read().wrapping_add((!goes_on).into()));
    field!(o, Object.handle).write(handle);
    field!(o, Object.deadline).write(deadline);
}

/// Put `o`, which is not armed, into a free slot: whose.
fn put_in(waiters: &WriteGuard<'_, WaiterPtr>, o: ObjPtr, handle: Handle, deadline: u64) -> Option<WaiterPtr> {
    let mut w = **waiters;
    while !w.is_null() {
        let slots = field!(w, Waiter.slots).lock();
        if let Some(i) = (0..WAIT_SLOTS).find(|&i| slot(&slots, i).read().is_null()) {
            hold(o);
            wait_for(&slots, o, handle, deadline, false);
            field!(o, Object.slot).write(i as u32);
            field!(o, Object.waiter).store(w);
            slot(&slots, i).write(o);
            return Some(w);
        }
        w = field!(w, Waiter.next).read();
    }
    None
}

/// Disarm wait `o` if it is armed. Returns whether it was.
fn disarm_wait(o: ObjPtr) -> bool {
    let waiters = WAITERS.write();
    let Some((w, slots)) = armed_in(&waiters, o) else { return false };
    clear_slot(&slots, o);
    drop(slots);
    drop(waiters);
    wake(w);
    release(o);
    true
}

/// What [`arm_wait`] did.
pub(crate) struct Armament {
    /// False without memory for another wait thread.
    pub(crate) is_armed: bool,
    was_armed: bool,
}

/// Arm wait `o`. If it is armed it stays in its slot, and a signal of the same object that
/// its wait thread has taken and not told yet ends the new wait.
fn arm_wait(o: ObjPtr, handle: Handle, deadline: u64) -> Armament {
    loop {
        let waiters = WAITERS.write();
        let (w, was_armed) = match armed_in(&waiters, o) {
            Some((w, slots)) => {
                let goes_on = field!(o, Object.handle).read() == handle;
                wait_for(&slots, o, handle, deadline, goes_on);
                (Some(w), true)
            }
            None => (put_in(&waiters, o, handle, deadline), false),
        };
        drop(waiters);
        if let Some(w) = w {
            wake(w);
            return Armament { is_armed: true, was_armed };
        }
        let Some(new) = new_waiter() else { return Armament { is_armed: false, was_armed } };
        let mut waiters = WAITERS.write();
        field!(new, Waiter.next).write(*waiters);
        *waiters = new;
    }
}

/// An armed wait as its wait thread found it.
#[derive(Clone, Copy, Default)]
struct Armed {
    object: ObjPtr,
    handle: Handle,
    deadline: u64,
    arming: u32,
}

impl Armed {
    /// Is it still this arming, in wait thread `w`?
    fn stands(&self, _slots: &SlotGuard, w: WaiterPtr) -> bool {
        field!(self.object, Object.waiter).load() == w && field!(self.object, Object.arming).read() == self.arming
    }
}

/// The waits armed in a wait thread, each with a reference of this one's: they stay
/// while its thread deals with them.
struct ArmedWaits {
    waits: [Armed; WAIT_SLOTS],
    n: usize,
}

impl ArmedWaits {
    fn of(w: WaiterPtr) -> ArmedWaits {
        let mut armed = ArmedWaits { waits: [Armed::default(); WAIT_SLOTS], n: 0 };
        let slots = field!(w, Waiter.slots).lock();
        for object in (0..WAIT_SLOTS).map(|i| slot(&slots, i).read()).filter(|o| !o.is_null()) {
            hold(object);
            armed.waits[armed.n] = Armed {
                object,
                handle: field!(object, Object.handle).read(),
                deadline: field!(object, Object.deadline).read(),
                arming: field!(object, Object.arming).read(),
            };
            armed.n += 1;
        }
        armed
    }
}

impl Drop for ArmedWaits {
    fn drop(&mut self) {
        for wait in &self.waits[..self.n] {
            release(wait.object);
        }
    }
}

/// Wait `a` of wait thread `w` has ended with `result`: it is not armed any more and
/// its callback is queued, with the reference of the armed wait. Nothing happens if
/// it was disarmed meanwhile, also if it was armed again after that, or armed for
/// another object or, where the time ended it, for another time.
fn end_wait(w: WaiterPtr, a: Armed, result: u32) {
    let o = a.object;
    let slots = field!(w, Waiter.slots).lock();
    if !a.stands(&slots, w) || result == WAIT_TIMEOUT && field!(o, Object.deadline).read() != a.deadline {
        return;
    }
    count(o);
    clear_slot(&slots, o);
    drop(slots);
    queue(o, Outcome { status: result, ..Outcome::default() });
}

/// Is the object of `h` signaled now? As a wait for it that does not wait.
fn test(h: Handle) -> NtStatus {
    let mut zero = 0i64;
    stubs::NtWaitForSingleObject(h, 0, GuestPtr::of(&mut zero))
}

/// How long a wait thread rests when its wait fails and no handle of it
/// tells why: 10 ms, relative.
const WAIT_RETRY: i64 = -100_000;

/// The wait of thread `w` for `waits` failed. Windows leaves undefined what a program
/// gets that closes a handle armed in a wait; here (D1221) that wait is
/// *lost*: its handle becomes NULL, so it is waited for no more, and only its
/// own timeout still ends it. A wait whose handle is signaled fires, as the
/// failed wait would have told.
fn drop_bad_handles(w: WaiterPtr, waits: &[Armed]) {
    let mut found = false;
    for &a in waits {
        match test(a.handle) {
            NtStatus(s @ (0 | WAIT_ABANDONED)) => end_wait(w, a, s),
            s if s.is_error() => {
                let slots = field!(w, Waiter.slots).lock();
                if a.stands(&slots, w) {
                    field!(a.object, Object.handle).write(Handle::NULL);
                }
            }
            _ => continue,
        }
        found = true;
    }
    // The wake event itself, closed by a program that closes handles it
    // does not own.
    let wake = field!(w, Waiter.wake);
    if test(wake.load()).is_error()
        && let Some(event) = new_wake_event()
    {
        wake.store(event.into_raw());
        found = true;
    }
    if !found {
        let mut rest = WAIT_RETRY;
        stubs::NtDelayExecution(0, GuestPtr::of(&mut rest));
    }
}

/// A wait thread: wait for its armed waits' handles, their deadlines, or
/// its wake event (the slots changed).
extern "system" fn wait_thread(w: GuestPtr<c_void>) -> NtStatus {
    let w: WaiterPtr = w.cast();
    // The wake event, then the handles of `waited`.
    let mut handles = [Handle::NULL; WAIT_SLOTS + 1];
    let mut waited = [Armed::default(); WAIT_SLOTS];
    loop {
        handles[0] = field!(w, Waiter.wake).load();
        let armed = ArmedWaits::of(w);
        let (mut n, mut next) = (0usize, NO_DEADLINE);
        let t_now = now();
        for &a in &armed.waits[..armed.n] {
            if a.deadline <= t_now {
                // An object that is signaled by now ends the wait, not the time
                // (native run A31).
                match if a.handle.is_null() { NtStatus(WAIT_TIMEOUT) } else { test(a.handle) } {
                    NtStatus(s @ (0 | WAIT_ABANDONED)) => end_wait(w, a, s),
                    _ => end_wait(w, a, WAIT_TIMEOUT),
                }
                continue;
            }
            next = next.min(a.deadline);
            // Without a handle it is lost (`drop_bad_handles`): only its deadline is
            // left.
            if !a.handle.is_null() {
                (handles[1 + n], waited[n]) = (a.handle, a);
                n += 1;
            }
        }
        let mut left = time_until(next);
        let timeout = if next == NO_DEADLINE { GuestPtr::null() } else { GuestPtr::of(&mut left) };
        let all = ptr::start_of(&handles);
        let s = stubs::NtWaitForMultipleObjects(1 + n as u32, all, 1, 0, timeout);
        let (index, result) = match s.to_raw() {
            i @ 1..=63 => (i as usize, 0),
            i @ 0x81..=0xBF => ((i - WAIT_ABANDONED) as usize, WAIT_ABANDONED),
            _ => (0, 0),
        };
        if (1..=n).contains(&index) {
            end_wait(w, waited[index - 1], result);
        } else if s.is_error() {
            drop_bad_handles(w, &waited[..n]);
        }
    }
}

/// `NTSTATUS TpAllocWait(PTP_WAIT *WaitReturn, PTP_WAIT_CALLBACK Callback, PVOID Context,
/// PTP_CALLBACK_ENVIRON CallbackEnviron)`
#[unsafe(no_mangle)]
pub extern "system" fn TpAllocWait(
    out: GuestPtr<GuestPtr<Wait>>,
    callback: FnPtr<WaitCallback>,
    context: GuestPtr<c_void>,
    e: EnvPtr,
) -> NtStatus {
    allocate(out, callback, context, e)
}

const STATUS_THREADPOOL_HANDLE_EXCEPTION: NtStatus = NtStatus(0xC000_070A);

/// Raise `STATUS_THREADPOOL_HANDLE_EXCEPTION`, in the caller, if `h` is not
/// [waitable](is_waitable).
pub(crate) fn check_waitable(h: Handle) {
    if !is_waitable(h) {
        crate::except::RtlRaiseStatus(STATUS_THREADPOOL_HANDLE_EXCEPTION);
    }
}

/// Can a wait object wait for `h`? Not if it is not open or names a mutex, whose owner a
/// pool thread would be, or one of the types below (native runs A31 and A32).
fn is_waitable(h: Handle) -> bool {
    /// `ObjectTypeInformation`.
    const TYPE: u32 = 2;
    const REFUSED: [&str; 8] =
        ["Mutant", "Key", "Section", "Token", "Directory", "SymbolicLink", "IoCompletion", "KeyedEvent"];
    // The pseudo-handles of the process and the thread are none that is looked up.
    let number = h.wide() as i64; // raw-address: a pseudo handle is negative
    if number <= 0 {
        return true;
    }
    // Room for the names of all types, which follow.
    let mut info = [0u64; 32];
    let at = GuestPtr::of(&mut info);
    let status = stubs::NtQueryObject(h, TYPE, at.cast(), size_of_val(&info) as u32, GuestPtr::null());
    // `TypeName` is the first field in both widths.
    let name = at.cast::<UnicodeString>();
    let is = |refused: &&str| counted(name.read()).iter().eq(refused.encode_utf16());
    !(status == NtStatus::INVALID_HANDLE || status == NtStatus::SUCCESS && REFUSED.iter().any(is))
}

/// A place that is no wait, NULL too, faults here (native runs A31 and A32), not under a
/// lock.
fn touch(o: GuestPtr<Wait>) {
    field!(o.cast::<Object>(), Object.kind).read_once();
}

/// `LOGICAL TpSetWaitEx(PTP_WAIT Wait, HANDLE Handle, PLARGE_INTEGER Timeout, PVOID Reserved)`:
/// arm the wait (a NULL handle only disarms it); whether it was armed before.
/// A handle that is not [waitable](is_waitable) disarms it too, and raises (native run A32).
#[unsafe(no_mangle)]
pub extern "system" fn TpSetWaitEx(
    o: GuestPtr<Wait>,
    h: Handle,
    timeout: GuestPtr<i64>,
    _reserved: GuestPtr<c_void>,
) -> u32 {
    touch(o);
    if !h.is_null() && is_waitable(h) {
        return arm_for(o, h, timeout).was_armed.into();
    }
    let was = disarm_wait(o.cast());
    if !h.is_null() {
        crate::except::RtlRaiseStatus(STATUS_THREADPOOL_HANDLE_EXCEPTION);
    }
    was.into()
}

/// Arm wait `o` for the object of `h`, which was checked.
pub(crate) fn arm_for(o: GuestPtr<Wait>, h: Handle, timeout: GuestPtr<i64>) -> Armament {
    let deadline = if timeout.is_null() { NO_DEADLINE } else { due_time(timeout) };
    arm_wait(o.cast(), h, deadline)
}

/// `VOID TpSetWait(PTP_WAIT Wait, HANDLE Handle, PLARGE_INTEGER Timeout)`
#[unsafe(no_mangle)]
pub extern "system" fn TpSetWait(o: GuestPtr<Wait>, h: Handle, timeout: GuestPtr<i64>) {
    TpSetWaitEx(o, h, timeout, GuestPtr::null());
}

/// `VOID TpWaitForWait(PTP_WAIT Wait, LOGICAL CancelPendingCallbacks)`
#[unsafe(no_mangle)]
pub extern "system" fn TpWaitForWait(o: GuestPtr<Wait>, cancel: u32) {
    touch(o);
    wait_callbacks(o.cast(), cancel);
}

/// `VOID TpReleaseWait(PTP_WAIT Wait)`
#[unsafe(no_mangle)]
pub extern "system" fn TpReleaseWait(o: GuestPtr<Wait>) {
    touch(o);
    close(o.cast());
}

// ------------------------------------------------------------ cleanup groups

/// `NTSTATUS TpAllocCleanupGroup(PTP_CLEANUP_GROUP *CleanupGroupReturn)`
#[unsafe(no_mangle)]
pub extern "system" fn TpAllocCleanupGroup(out: GuestPtr<GroupPtr>) -> NtStatus {
    if out.is_null() {
        return refuse();
    }
    let Some(block) = zeroed::<CleanupGroup>() else { return NtStatus::NO_MEMORY };
    // The program's, for `TpReleaseCleanupGroup`.
    crate::heap::give(out, block);
    NtStatus::SUCCESS
}

/// Take the first member out of group `g`, with a reference of the caller's.
fn next_member(g: GroupPtr) -> Option<ObjPtr> {
    let members = field!(g, CleanupGroup.members).lock();
    let head = locked_field!(members, Members.head);
    let o = head.read();
    if o.is_null() {
        return None;
    }
    head.write(field!(o, Object.group_next).read());
    // Before the group is taken away: a simple callback's worker that sees none
    // frees it.
    hold(o);
    field!(o, Object.group).store(GuestPtr::null());
    Some(o)
}

/// `VOID TpReleaseCleanupGroupMembers(PTP_CLEANUP_GROUP CleanupGroup,
/// LOGICAL CancelPendingCallbacks, PVOID CleanupParameter)`: every member is waited for (its
/// queued callbacks dropped first if asked, with the group's cancel callback) and released.
#[unsafe(no_mangle)]
pub extern "system" fn TpReleaseCleanupGroupMembers(g: GroupPtr, cancel: u32, cleanup_context: GuestPtr<c_void>) {
    if g.is_null() {
        refuse();
        return;
    }
    while let Some(o) = next_member(g) {
        let simple = Kind::of(o) == Kind::Simple;
        let mut dropped = false;
        // Before the wait, or a callback could start after it.
        disarm(o);
        if cancel != 0 {
            discard_started(o);
            dropped = cancel_queued(o);
            if let Some(callback) = field!(o, Object.cancel_callback).read().get()
                && (dropped || !simple)
            {
                callback.call((field!(o, Object.context).read(), cleanup_context));
            }
        }
        wait_idle(o);
        // The creator's reference: a simple callback that ran dropped its
        // own; one that was cancelled never will.
        if !simple || dropped {
            disarm(o);
            release(o);
        }
        release(o);
    }
}

/// `VOID TpReleaseCleanupGroup(PTP_CLEANUP_GROUP CleanupGroup)`
#[unsafe(no_mangle)]
pub extern "system" fn TpReleaseCleanupGroup(g: GroupPtr) {
    if g.is_null() {
        refuse();
    }
    free(g);
}

// ------------------------------------------------------------ I/O (D268)

/// The process's thread-pool completion port, NULL until made, and whether its
/// thread runs.
static IO_PORT: Atomic<Handle> = Atomic::zero();
static IO_THREAD: AtomicBool = AtomicBool::new(false);

/// The thread-pool port, made with its I/O thread on first use; `None` if one of them
/// cannot be made.
fn io_port() -> Option<Handle> {
    use nt_types::sync::io_completion::ALL_ACCESS;
    let mut port = IO_PORT.load();
    if port.is_null() {
        let new = OwnedHandle::made(|out| stubs::NtCreateIoCompletion(out, ALL_ACCESS, GuestPtr::null(), 0)).ok()?;
        port = match IO_PORT.compare_exchange(Handle::NULL, new.get()) {
            Ok(()) => new.into_raw(),
            Err(other) => other,
        };
    }
    start_once(&IO_THREAD, io_thread).then_some(port)
}

/// The I/O objects there are, which the packets of their files look for: lists, each
/// of the objects whose keys have its number as their last bits. An object
/// leaves before it is freed, and nobody takes a new reference to one that is found
/// here: a packet takes over the reference of its started operation, and an object
/// without one may be on its way out.
static IO_OBJECTS: [RwLock<ObjPtr>; 64] = [const { RwLock::new(GuestPtr::null()) }; 64];
/// The key given last.
static LAST_IO_KEY: AtomicUsize = AtomicUsize::new(0);

/// The list that an object with `key` is in.
fn io_list(key: usize) -> &'static RwLock<ObjPtr> {
    &IO_OBJECTS[key % IO_OBJECTS.len()]
}

/// The key of I/O object `o`, written before it is in its list.
fn io_key(o: ObjPtr) -> GuestPtr<u64> {
    field!(o, Object.due)
}

/// The object in the list from `o` on whose key is `key`, NULL if there is none.
fn find_io(mut o: ObjPtr, key: usize) -> ObjPtr {
    while !o.is_null() && io_key(o).read() != key as u64 {
        o = field!(o, Object.list_next).read();
    }
    o
}

/// `o` can be found from now on, by the key that is returned: a number that no object
/// here has, and not 0. In a 32-bit process the numbers begin again after 2^32 objects:
/// one that a living object has is passed over, and only a file still open since then
/// could be taken for another's.
fn list_io(o: ObjPtr) -> usize {
    loop {
        let key = LAST_IO_KEY.fetch_add(1, Ordering::Relaxed).wrapping_add(1);
        let mut first = io_list(key).write();
        if key != 0 && find_io(*first, key).is_null() {
            io_key(o).write(key as u64);
            field!(o, Object.list_next).write(*first);
            *first = o;
            return key;
        }
    }
}

/// `o` goes: no packet finds it any more. One that was never listed is none here either.
fn forget_io(o: ObjPtr) {
    unlist(&mut io_list(io_key(o).read() as usize).write(), o);
}

/// The started operation whose packet came with `key`, and its object. `None` for a
/// packet that nobody started (ignored, as documented for StartThreadpoolIo), also when
/// its object has gone.
fn started_operation(key: usize) -> Option<(ObjPtr, Operation)> {
    let first = io_list(key).read();
    let o = find_io(*first, key);
    // Under the lock, so that `o` stays until the operation's reference is the caller's.
    if o.is_null() { None } else { end_operation(o, true).map(|operation| (o, operation)) }
}

/// How a started operation of an I/O object ends.
enum Operation {
    /// With its callback, which has the start's count and reference.
    Callback,
    /// Discarded by a cancelling wait, or taken back: only the reference is left.
    Discarded,
}

/// One started operation of `o` fewer; `None` if there is none. With `discard_first`
/// one that a cancelling wait discarded goes before one that counts.
fn end_operation(o: ObjPtr, discard_first: bool) -> Option<Operation> {
    let io = field!(o, Object.io).lock();
    let (started, discarded) = (locked_field!(io, Operations.started), locked_field!(io, Operations.discarded));
    let (all, dead) = (started.read(), discarded.read());
    if all == 0 {
        return None;
    }
    started.write(all - 1);
    let is_dead = if discard_first { dead > 0 } else { all == dead };
    if !is_dead {
        return Some(Operation::Callback);
    }
    discarded.write(dead - 1);
    Some(Operation::Discarded)
}

/// The I/O thread: each packet's key is that of a `TP_IO` object; a started
/// operation's packet queues its callback with the start's count and
/// reference, a discarded one releases its reference.
extern "system" fn io_thread(_: GuestPtr<c_void>) -> NtStatus {
    loop {
        let (mut key, mut apc_context) = (0usize, GuestPtr::<c_void>::null());
        let mut iosb = IoStatusBlock::default();
        let (key_at, context) = (GuestPtr::of(&mut key).cast(), GuestPtr::of(&mut apc_context));
        let port = IO_PORT.load();
        let status = stubs::NtRemoveIoCompletion(port, key_at, context, GuestPtr::of(&mut iosb), GuestPtr::null());
        if status == NtStatus::ABANDONED_WAIT_0 || status.is_error() {
            // The port is closed.
            return NtStatus::SUCCESS;
        }
        if status != NtStatus::SUCCESS {
            continue;
        }
        match started_operation(key) {
            Some((o, Operation::Callback)) => {
                let outcome = Outcome {
                    status: nt_types::wide(iosb.status) as u32, // raw-address: a status and a size, as wide as a pointer
                    apc_context,
                    information: iosb.information as usize,
                    ..Outcome::default()
                };
                queue(o, outcome);
            }
            Some((o, Operation::Discarded)) => release(o),
            None => {}
        }
    }
}

/// A cancelling wait (or cleanup group release): the started operations of
/// I/O object `o` run no callback when their packets come; they no longer
/// count as outstanding (documented: pending I/O is not cancelled).
fn discard_started(o: ObjPtr) {
    if Kind::of(o) != Kind::Io {
        return;
    }
    let io = field!(o, Object.io).lock();
    let (started, discarded) = (locked_field!(io, Operations.started), locked_field!(io, Operations.discarded));
    let fresh = started.read() - discarded.read();
    discarded.write(started.read());
    drop(io);
    for _ in 0..fresh {
        uncount(o);
    }
}

/// `NTSTATUS TpAllocIoCompletion(PTP_IO *IoReturn, HANDLE File, PTP_IO_CALLBACK Callback,
/// PVOID Context, PTP_CALLBACK_ENVIRON CallbackEnviron)`: the file is associated with the
/// process's thread-pool port, by the object's key (D268).
#[unsafe(no_mangle)]
pub extern "system" fn TpAllocIoCompletion(
    out: GuestPtr<GuestPtr<Io>>,
    file: Handle,
    callback: FnPtr<IoCallback>,
    context: GuestPtr<c_void>,
    e: EnvPtr,
) -> NtStatus {
    if out.is_null() || file.is_null() {
        return refuse();
    }
    // The file is the port's for good: a bad place shows itself before.
    out.probe_write();
    let object = match NewObject::new(Kind::Io, callback, context, e) {
        Ok(object) => object,
        Err(status) => return status,
    };
    let Some(port) = io_port() else { return NtStatus::INSUFFICIENT_RESOURCES };
    let key = list_io(object.object) as Ptr; // raw-address: the field is the program's own number
    let mut info = FileCompletionInformation { port: port.arg(), key };
    let mut iosb = IoStatusBlock::default();
    let (iosb, size) = (GuestPtr::of(&mut iosb), size_of::<FileCompletionInformation>() as u32);
    let class = nt_types::file::info_class::FILE_COMPLETION_INFORMATION;
    let status = stubs::NtSetInformationFile(file, iosb, GuestPtr::of(&mut info).cast(), size, class);
    if status == NtStatus::SUCCESS { hand_out(out, object) } else { status }
}

/// `VOID TpStartAsyncIoOperation(PTP_IO Io)`: one more expected completion,
/// which counts as an outstanding callback and holds a reference.
#[unsafe(no_mangle)]
pub extern "system" fn TpStartAsyncIoOperation(io: GuestPtr<Io>) {
    if io.is_null() {
        refuse();
        return;
    }
    let o: ObjPtr = io.cast();
    count(o);
    hold(o);
    let io = field!(o, Object.io).lock();
    let started = locked_field!(io, Operations.started);
    started.write(started.read() + 1);
}

/// `VOID TpCancelAsyncIoOperation(PTP_IO Io)`: one expected completion fewer
/// (none expected: no effect). The kernel I/O is not cancelled.
#[unsafe(no_mangle)]
pub extern "system" fn TpCancelAsyncIoOperation(io: GuestPtr<Io>) {
    if io.is_null() {
        refuse();
        return;
    }
    let o: ObjPtr = io.cast();
    // A counted one first; else one a cancelling wait discarded.
    match end_operation(o, false) {
        Some(Operation::Callback) => uncount(o),
        Some(Operation::Discarded) => {}
        None => return,
    }
    release(o);
}

/// `VOID TpWaitForIoCompletion(PTP_IO Io, LOGICAL CancelPendingCallbacks)`
#[unsafe(no_mangle)]
pub extern "system" fn TpWaitForIoCompletion(io: GuestPtr<Io>, cancel: u32) {
    wait_callbacks(io.cast(), cancel);
}

/// `VOID TpReleaseIoCompletion(PTP_IO Io)`: it goes when no callback and no
/// started operation holds it (documented: freed asynchronously).
#[unsafe(no_mangle)]
pub extern "system" fn TpReleaseIoCompletion(io: GuestPtr<Io>) {
    close(io.cast());
}
