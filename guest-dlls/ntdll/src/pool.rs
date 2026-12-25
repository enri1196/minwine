//! The thread pool (M6, D75): the native `Tp*` functions, guest-side only.
//! kernelbase's `*Threadpool*` functions forward here or wrap these, as on
//! Windows.
//!
//! - A **pool** is a queue of callbacks and the worker threads that run
//!   them, started on demand up to the pool's maximum. The default pool is
//!   made on first use and never released.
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
//!   wait runs none. Neither the port nor the thread is ever released.
//!
//! Everything lives in process-heap blocks, the structs below (the callback
//! object is guest-common's `TpObject`, shared with kernelbase, D691). Each
//! is boxed whole before anything else can reach it, handed out as its
//! address, and reached from then on through `GuestPtr` field projections
//! only: other threads and the program hold these addresses (D688 rule 1).

use alloc::boxed::Box;
use core::sync::atomic::{AtomicU64, Ordering};

use guest_common::pool::TpObject;
use nt_types::abi::{IoStatusBlock, TpCallbackEnvironV3, TpPoolStackInformation};
use nt_types::sync::thread as thread_class;
use nt_types::{Handle, NtStatus};

use crate::heap::ProcessHeap;
use guest_common::field;

use crate::ptr::{
    self, GuestPtr, GuestSlice, addr_of, call2, call3, call4, call5, fetch_add_u64, load_u32, load_u64, store_u32,
    write_ptr,
};
use crate::stubs;
use crate::sync::{
    RtlAcquireSRWLockExclusive as lock, RtlReleaseSRWLockExclusive as unlock, RtlWaitOnAddress, RtlWakeAddressAll,
};
use nt_types::{Ptr, SPtr};

// ------------------------------------------------------------ layouts

nt_types::abi_struct! {
    #[layout(size = 96, no_padding)]
    /// A pool: a process-heap block a program can see in a heap walk, its
    /// address the `PTP_POOL` it holds (D688 rules 3 and 4). Its words are
    /// touched by several threads, through field projections only (rule 1).
    #[repr(C)]
    #[derive(Default)]
    struct Pool {
        /// The SRW lock over the rest, and the condition variable idle workers
        /// sleep on.
        lock: u64 = 0,
        cv: u64 = 8,
        /// The queued callbacks' nodes, first and last.
        head: u64 = 16,
        tail: u64 = 24,
        /// Spent nodes kept for reuse (D324), linked through `Node::next`, and
        /// how many; under `lock`.
        free: u64 = 32,
        free_count: u32 = 40,
        /// An `i32`: the workers on their way to the queue (started, woken or
        /// polling it) less the callbacks in it. Each of those workers takes one
        /// callback, so below 0 a callback waits for a busy worker, which
        /// may itself wait for that callback.
        spare: u32 = 44,
        /// The workers, those that sleep and nobody has woken, and the bounds
        /// `TpSetPool*Threads` set.
        threads: u32 = 48,
        idle: u32 = 52,
        max: u32 = 56,
        min: u32 = 60,
        /// The workers woken that have not got the lock back yet.
        woken: u32 = 64,
        /// 1 while an idle worker polls the queue before it sleeps (D324).
        lingering: u32 = 68,
        /// 1 once `TpReleasePool` closed it.
        closing: u32 = 72,
        /// The workers' base priority, an `i32` (`TpSetPoolThreadBasePriority`).
        priority: u32 = 76,
        /// The workers' stacks (`TpSetPoolStackInformation`).
        stack_reserve: u64 = 80,
        stack_commit: u64 = 88,
    }
}

nt_types::abi_struct! {
    #[layout(size = 40, no_padding)]
    /// A queued callback: a process-heap block on its pool's queue or free
    /// list (D324).
    #[repr(C)]
    #[derive(Default)]
    struct Node {
        next: u64 = 0,
        object: u64 = 8,
        /// The wait result, for wait callbacks; the `ApcContext` of an I/O
        /// callback.
        arg: u64 = 16,
        /// An I/O callback's status and information.
        status: u64 = 24,
        information: u64 = 32,
    }
}

nt_types::abi_struct! {
    #[layout(size = 16, no_padding)]
    /// A cleanup group: its SRW lock and its first member (linked through
    /// `TpObject::group_next`). Its address is the `PTP_CLEANUP_GROUP`.
    #[repr(C)]
    #[derive(Default)]
    struct CleanupGroup {
        lock: u64 = 0,
        head: u64 = 8,
    }
}

nt_types::abi_struct! {
    #[layout(size = 64, no_padding)]
    /// A callback instance (`PTP_CALLBACK_INSTANCE`), on the worker's stack:
    /// the callback gets its address and sets the actions to take when it
    /// returns through the `TpCallback*` functions, so it is reached through
    /// field projections only (D688 rule 1).
    #[repr(C)]
    #[derive(Default)]
    struct CallbackInstance {
        event: u64 = 0,
        semaphore: u64 = 8,
        semaphore_count: u64 = 16,
        mutex: u64 = 24,
        critical_section: u64 = 32,
        object: u64 = 40,
        disassociated: u64 = 48,
        dll: u64 = 56,
    }
}

/// Waits per wait thread: 64 handles less the wake event.
const WAIT_SLOTS: usize = 63;

nt_types::abi_struct! {
    #[layout(size = 528, no_padding)]
    /// A wait thread's block: its SRW lock, wake event, the next wait thread,
    /// and its slots (the armed wait objects). A process-heap block a program
    /// can see in a heap walk, kept for the rest of the process.
    #[repr(C)]
    struct Waiter {
        lock: u64 = 0,
        wake: u64 = 8,
        next: u64 = 16,
        slots: [u64; WAIT_SLOTS] = 24,
    }
}

impl Waiter {
    /// A block with no wake event yet, no next thread and no armed wait.
    const fn empty() -> Waiter {
        Waiter { lock: 0, wake: 0, next: 0, slots: [0; WAIT_SLOTS] }
    }
}

type PoolPtr = GuestPtr<Pool>;
type NodePtr = GuestPtr<Node>;
type ObjPtr = GuestPtr<TpObject>;
type GroupPtr = GuestPtr<CleanupGroup>;
type InstPtr = GuestPtr<CallbackInstance>;
type WaiterPtr = GuestPtr<Waiter>;

/// The blocks this module boxes, hands out as addresses ([`hand_out`]) and
/// takes back to free ([`free`], through `ptr::pool_block_from_raw`).
pub(crate) trait PoolBlock {}

impl PoolBlock for Pool {}
impl PoolBlock for Node {}
impl PoolBlock for TpObject {}
impl PoolBlock for CleanupGroup {}
impl PoolBlock for Waiter {}

const WORK: u32 = 1;
const TIMER: u32 = 2;
const WAIT: u32 = 3;
const SIMPLE: u32 = 4;
const IO: u32 = 5;

/// Windows' default maximum.
const DEFAULT_MAX: u32 = 500;

const WAIT_TIMEOUT: u64 = 258;
const NO_DEADLINE: u64 = u64::MAX;

/// `v` boxed on the process heap and handed out as its address (to the
/// program or to a list), until [`free`]; `None` without memory.
fn hand_out<T: PoolBlock>(v: T) -> Option<GuestPtr<T>> {
    let b = guest_common::try_box!(v, ProcessHeap::new()).ok()?;
    Some(GuestPtr::new(Box::into_raw_with_allocator(b).0 as u64))
}

/// Take back a pool, node, callback object, cleanup group or wait thread's
/// block this module handed out with [`hand_out`], and free it.
fn free<T: PoolBlock>(p: GuestPtr<T>) {
    drop(ptr::pool_block_from_raw::<T>(p.addr()));
}

fn now() -> u64 {
    crate::time::RtlGetSystemTimePrecise()
}

/// Start a thread of the pool machinery at `start(param)`.
/// `start` takes a pointer-width parameter: it is a thread routine of the
/// calling architecture (D1127).
fn spawn(start: extern "system" fn(Ptr) -> u32, param: u64, reserve: u64, commit: u64) -> bool {
    let mut h = 0u64;
    let s = crate::thread::RtlCreateUserThread(
        nt_types::narrow(Handle::CURRENT_PROCESS.0),
        0,
        0,
        0,
        nt_types::narrow(reserve),
        nt_types::narrow(commit),
        nt_types::narrow(start as *const () as u64),
        nt_types::narrow(param),
        nt_types::narrow(addr_of(&mut h)),
        0,
    );
    if s != 0 {
        return false;
    }
    stubs::NtClose(nt_types::narrow(h));
    true
}

// ------------------------------------------------------------ pools

static DEFAULT_POOL: AtomicU64 = AtomicU64::new(0);

/// A new pool, the program's (or the default's) until `free_pool`.
fn new_pool() -> Option<PoolPtr> {
    hand_out(Pool { max: DEFAULT_MAX, ..Pool::default() })
}

/// The default pool, made on first use.
fn default_pool() -> u64 {
    let p = DEFAULT_POOL.load(Ordering::Acquire);
    if p != 0 {
        return p;
    }
    let Some(n) = new_pool() else { return 0 };
    match DEFAULT_POOL.compare_exchange(0, n.addr(), Ordering::AcqRel, Ordering::Acquire) {
        // The default pool lives as long as the process.
        Ok(_) => n.addr(),
        Err(other) => {
            free(n);
            other
        }
    }
}

/// The pool an environment names. The environment is the program's, read
/// field by field (a V1 environment is shorter than V3, D691).
fn env_pool(e: GuestPtr<TpCallbackEnvironV3>) -> u64 {
    let p = if !e.is_null() { field!(e, TpCallbackEnvironV3.pool).read() } else { 0 };
    if p != 0 { nt_types::wide(p) } else { default_pool() }
}

/// Add `n` to the word `at` of a pool, under its lock.
fn add(at: GuestPtr<u32>, n: i32) -> i32 {
    let sum = load_u32(at.addr()).wrapping_add_signed(n);
    store_u32(at.addr(), sum);
    sum as i32
}

/// Find a worker for a callback just queued: none is needed when one is on its
/// way that no earlier callback waits for; else a sleeping one is woken, or a
/// new one counted if the pool allows it, which is true. Under the pool's
/// lock; the thread itself starts after it.
fn want_worker(p: PoolPtr) -> bool {
    let spare = field!(p, Pool.spare);
    if add(spare, -1) >= 0 {
        return false;
    }
    if load_u32(field!(p, Pool.idle).addr()) != 0 {
        add(field!(p, Pool.idle), -1);
        add(field!(p, Pool.woken), 1);
        add(spare, 1);
        crate::sync::RtlWakeConditionVariable(nt_types::narrow(field!(p, Pool.cv).addr()));
        return false;
    }
    let more = load_u32(field!(p, Pool.threads).addr()) < load_u32(field!(p, Pool.max).addr());
    if more {
        count_worker(p, 1);
    }
    more
}

/// Count a worker that is to start (1), or did not (-1). Under the pool's lock.
fn count_worker(p: PoolPtr, n: i32) {
    add(field!(p, Pool.threads), n);
    add(field!(p, Pool.spare), n);
}

fn start_worker(p: PoolPtr) -> bool {
    let (reserve, commit) = (field!(p, Pool.stack_reserve).read(), field!(p, Pool.stack_commit).read());
    let start = if p.addr() == DEFAULT_POOL.load(Ordering::Acquire) { START.load(Ordering::Acquire) } else { 0 };
    let started = if start != 0 { spawn_with(start, p) } else { spawn(worker, p.addr(), reserve, commit) };
    if started {
        true
    } else {
        lock(nt_types::narrow(field!(p, Pool.lock).addr()));
        count_worker(p, -1);
        unlock(nt_types::narrow(field!(p, Pool.lock).addr()));
        false
    }
}

/// The program's routine that starts the default pool's workers
/// (`RtlSetThreadPoolStartFunc`), 0 for none.
static START: AtomicU64 = AtomicU64::new(0);

/// Start a worker of `p` with the program's routine `start`:
/// `NTSTATUS StartPoolThread(PUSER_THREAD_START_ROUTINE, PVOID, PHANDLE)`. The
/// thread may come suspended.
fn spawn_with(start: u64, p: PoolPtr) -> bool {
    let mut h = 0u64;
    if call3(start, worker as *const () as u64, p.addr(), addr_of(&mut h)) as u32 != 0 {
        return false;
    }
    stubs::NtResumeThread(nt_types::narrow(h), 0);
    stubs::NtClose(nt_types::narrow(h));
    true
}

/// `NTSTATUS RtlSetThreadPoolStartFunc(PRTL_START_POOL_THREAD StartPoolThread,
/// PRTL_EXIT_POOL_THREAD ExitPoolThread)`: the default pool, which the legacy
/// functions use, starts its workers with the first from now on; they never
/// end, so the second is never called.
#[unsafe(no_mangle)]
pub extern "system" fn RtlSetThreadPoolStartFunc(start: Ptr, _exit: Ptr) -> u32 {
    START.store(nt_types::wide(start), Ordering::Release);
    NtStatus::SUCCESS.to_raw()
}

/// How long an idle worker polls its pool's queue before it sleeps, in
/// performance-counter units (100 ns), measured rather than counted in
/// spins, whose length differs from processor to processor (D424).
const LINGER_TICKS: u64 = 5_000;

/// A worker thread: run queued callbacks until the pool closes. Its spent
/// node goes back to the pool's free list the next time it holds the lock.
extern "system" fn worker(p: Ptr) -> u32 {
    let p = PoolPtr::new(nt_types::wide(p));
    let (lock_at, head, closing) = (field!(p, Pool.lock).addr(), field!(p, Pool.head), field!(p, Pool.closing));
    let (idle, woken) = (field!(p, Pool.idle), field!(p, Pool.woken));
    let (lingering, spare) = (field!(p, Pool.lingering).addr(), field!(p, Pool.spare));
    // Whether it is still counted in `spare` as on its way.
    let mut coming = true;
    let mut spent: Option<NodePtr> = None;
    let mut priority = 0;
    // Whether this worker's poll of the empty queue has run out since its
    // last callback: then it sleeps (D424). Before, it polled again at
    // once, and so never slept: an idle pool kept one processor busy for
    // good.
    let mut lingered = false;
    loop {
        lock(nt_types::narrow(lock_at));
        if coming {
            add(spare, -1);
            coming = false;
        }
        if let Some(n) = spent {
            keep_node(p, n);
        }
        while head.read() == 0 && load_u32(closing.addr()) == 0 {
            // One idle worker at a time polls the queue for a moment before
            // it sleeps (D324): work posted meanwhile needs no wake-up. The
            // others sleep at once, so pollers never crowd the lock.
            if !lingered && load_u32(lingering) == 0 {
                store_u32(lingering, 1);
                add(spare, 1);
                unlock(nt_types::narrow(lock_at));
                let start = crate::time::performance_counter();
                let mut n = 0u32;
                while load_u64(head.addr()) == 0 && load_u32(closing.addr()) == 0 {
                    core::hint::spin_loop();
                    n += 1;
                    if n.is_multiple_of(32) && crate::time::performance_counter().wrapping_sub(start) >= LINGER_TICKS {
                        // Only a poll that saw no work counts: one that saw
                        // work another worker then took may poll again.
                        lingered = true;
                        break;
                    }
                }
                lock(nt_types::narrow(lock_at));
                store_u32(lingering, 0);
                add(spare, -1);
                continue;
            }
            add(idle, 1);
            crate::sync::RtlSleepConditionVariableSRW(
                nt_types::narrow(field!(p, Pool.cv).addr()),
                nt_types::narrow(lock_at),
                0,
                0,
            );
            // One that comes back unasked takes the place of the one woken,
            // which is then counted as asleep until it gets here: the sums
            // stay right.
            if load_u32(woken.addr()) != 0 {
                add(woken, -1);
                add(spare, -1);
            } else {
                add(idle, -1);
            }
        }
        let n = NodePtr::new(head.read());
        if n.is_null() {
            // Closing, nothing left: the last worker frees the pool.
            let left = load_u32(field!(p, Pool.threads).addr()) - 1;
            store_u32(field!(p, Pool.threads).addr(), left);
            unlock(nt_types::narrow(lock_at));
            if left == 0 {
                free_pool(p);
            }
            return 0;
        }
        let next = field!(n, Node.next).read();
        head.write(next);
        if next == 0 {
            field!(p, Pool.tail).write(0);
        }
        add(spare, 1);
        unlock(nt_types::narrow(lock_at));
        let wanted = load_u32(field!(p, Pool.priority).addr());
        if priority != wanted {
            priority = wanted;
            let value = nt_types::narrow(addr_of(&mut priority));
            stubs::NtSetInformationThread(
                nt_types::narrow(Handle::CURRENT_THREAD.0),
                thread_class::BASE_PRIORITY,
                value,
                4,
            );
        }
        run(ObjPtr::new(field!(n, Node.object).read()), n);
        spent = Some(n);
        lingered = false;
    }
}

/// Most spent nodes a pool keeps.
const FREE_MAX: u32 = 256;

/// Put spent node `n` on `p`'s free list, or free it past [`FREE_MAX`].
/// Under the pool's lock.
fn keep_node(p: PoolPtr, n: NodePtr) {
    let count = load_u32(field!(p, Pool.free_count).addr());
    if count >= FREE_MAX {
        free(n);
        return;
    }
    field!(n, Node.next).write(field!(p, Pool.free).read());
    field!(p, Pool.free).write(n.addr());
    store_u32(field!(p, Pool.free_count).addr(), count + 1);
}

/// Free pool `p` and the nodes it kept.
fn free_pool(p: PoolPtr) {
    let mut n = NodePtr::new(field!(p, Pool.free).read());
    while !n.is_null() {
        let next = NodePtr::new(field!(n, Node.next).read());
        free(n);
        n = next;
    }
    free(p);
}

/// Queue a callback of object `o` (with `arg`, a wait result). False if
/// out of memory.
fn submit(o: ObjPtr, arg: u64) -> bool {
    fetch_add_u64(field!(o, TpObject.pending).addr(), 1);
    fetch_add_u64(field!(o, TpObject.refs).addr(), 1);
    if enqueue(o, arg, 0, 0) {
        return true;
    }
    done_pending(o);
    release(o);
    false
}

/// Queue a callback of object `o` with `arg` (and an I/O callback's status
/// and information) on its pool; the callback's count and reference are
/// already taken. Its node comes from the pool's free list (D324), or the
/// heap when that is empty. False if out of memory.
fn enqueue(o: ObjPtr, arg: u64, status: u64, information: u64) -> bool {
    let p = PoolPtr::new(field!(o, TpObject.pool).read());
    let lock_at = field!(p, Pool.lock).addr();
    lock(nt_types::narrow(lock_at));
    let mut n = NodePtr::new(field!(p, Pool.free).read());
    if !n.is_null() {
        field!(p, Pool.free).write(field!(n, Node.next).read());
        store_u32(field!(p, Pool.free_count).addr(), load_u32(field!(p, Pool.free_count).addr()) - 1);
    } else {
        unlock(nt_types::narrow(lock_at));
        // The queue's, then the free list's, until `keep_node` or
        // `free_pool` frees it.
        let Some(fresh) = hand_out(Node::default()) else { return false };
        n = fresh;
        lock(nt_types::narrow(lock_at));
    }
    field!(n, Node.next).write(0);
    field!(n, Node.object).write(o.addr());
    field!(n, Node.arg).write(arg);
    field!(n, Node.status).write(status);
    field!(n, Node.information).write(information);
    let tail = NodePtr::new(field!(p, Pool.tail).read());
    if tail.is_null() {
        field!(p, Pool.head).write(n.addr());
    } else {
        field!(tail, Node.next).write(n.addr());
    }
    field!(p, Pool.tail).write(n.addr());
    let start = want_worker(p);
    unlock(nt_types::narrow(lock_at));
    if start {
        start_worker(p);
    }
    true
}

/// Drop the queued callbacks of `o`; how many there were.
fn cancel_queued(o: ObjPtr) -> u64 {
    let p = PoolPtr::new(field!(o, TpObject.pool).read());
    lock(nt_types::narrow(field!(p, Pool.lock).addr()));
    let (mut prev, mut n) = (NodePtr::null(), NodePtr::new(field!(p, Pool.head).read()));
    let mut dropped = 0u64;
    while !n.is_null() {
        let next = field!(n, Node.next).read();
        if field!(n, Node.object).read() == o.addr() {
            if prev.is_null() {
                field!(p, Pool.head).write(next);
            } else {
                field!(prev, Node.next).write(next);
            }
            if field!(p, Pool.tail).read() == n.addr() {
                field!(p, Pool.tail).write(prev.addr());
            }
            keep_node(p, n);
            add(field!(p, Pool.spare), 1);
            dropped += 1;
        } else {
            prev = n;
        }
        n = NodePtr::new(next);
    }
    unlock(nt_types::narrow(field!(p, Pool.lock).addr()));
    for _ in 0..dropped {
        done_pending(o);
        release(o);
    }
    dropped
}

/// One of `o`'s callbacks has finished (or will not run).
fn done_pending(o: ObjPtr) {
    let pending = field!(o, TpObject.pending).addr();
    if fetch_add_u64(pending, u64::MAX) == 1 {
        RtlWakeAddressAll(nt_types::narrow(pending));
    }
}

/// Wait until `o` has no callback queued or running. In an exit that has ended
/// the other threads no callback will ever end, and there is nothing to wait
/// for: that Windows' DllMain gets out of such a wait too is inferred.
fn wait_idle(o: ObjPtr) {
    let pending = field!(o, TpObject.pending).addr();
    loop {
        let mut v = load_u64(pending);
        if v == 0 || crate::exit::alone() {
            return;
        }
        RtlWaitOnAddress(nt_types::narrow(pending), nt_types::narrow(addr_of(&mut v)), 8, 0);
    }
}

/// Drop a reference to `o`; the last frees it.
fn release(o: ObjPtr) {
    if fetch_add_u64(field!(o, TpObject.refs).addr(), u64::MAX) == 1 {
        crate::actctx::RtlReleaseActivationContext(nt_types::narrow(field!(o, TpObject.actctx).read()));
        free(o);
    }
}

/// Run one callback of `o` (its queued node `n`), then the instance's
/// actions.
fn run(o: ObjPtr, n: NodePtr) {
    let mut instance = CallbackInstance::default();
    // The callback writes the instance through its address: from here on it
    // is reached only through `i`.
    let i = InstPtr::of(&mut instance);
    field!(i, CallbackInstance.object).write(o.addr());
    let (cb, ctx) = (field!(o, TpObject.callback).read(), field!(o, TpObject.context).read());
    let arg = field!(n, Node.arg).read();
    let actctx = field!(o, TpObject.actctx).read();
    let activation = if actctx != 0 { crate::actctx::PoolActivation::push(actctx) } else { None };
    match load_u32(field!(o, TpObject.kind).addr()) {
        SIMPLE => {
            call2(cb, i.addr(), ctx);
        }
        WAIT => {
            call4(cb, i.addr(), ctx, o.addr(), arg);
        }
        IO => {
            // `PTP_IO_CALLBACK(Instance, Context, ApcContext, IoStatusBlock, Io)`
            // with the block on this stack (D268).
            let mut iosb = IoStatusBlock {
                status: nt_types::narrow(field!(n, Node.status).read()),
                information: nt_types::narrow(field!(n, Node.information).read()),
            };
            call5(cb, i.addr(), ctx, arg, addr_of(&mut iosb), o.addr());
        }
        _ => {
            call3(cb, i.addr(), ctx, o.addr());
        }
    }
    // The environment's finalization callback follows every callback run
    // (the oracle).
    let fin = field!(o, TpObject.finalize).read();
    if fin != 0 {
        call2(fin, i.addr(), ctx);
    }
    // Popped by cookie, the result ignored (`PoolActivation`).
    drop(activation);
    let e = field!(i, CallbackInstance.event).read();
    if e != 0 {
        stubs::NtSetEvent(nt_types::narrow(e), 0);
    }
    let s = field!(i, CallbackInstance.semaphore).read();
    if s != 0 {
        stubs::NtReleaseSemaphore(nt_types::narrow(s), field!(i, CallbackInstance.semaphore_count).read() as i32, 0);
    }
    let m = field!(i, CallbackInstance.mutex).read();
    if m != 0 {
        stubs::NtReleaseMutant(nt_types::narrow(m), 0);
    }
    let cs = field!(i, CallbackInstance.critical_section).read();
    if cs != 0 {
        crate::critsec::RtlLeaveCriticalSection(nt_types::narrow(cs));
    }
    let dll = field!(i, CallbackInstance.dll).read();
    if dll != 0 {
        stubs::LdrUnloadDll(nt_types::narrow(dll));
    }
    let simple = load_u32(field!(o, TpObject.kind).addr()) == SIMPLE;
    if simple {
        // Before it counts as done: whoever waits for that may then free the
        // group.
        leave_group(o);
    }
    if field!(i, CallbackInstance.disassociated).read() == 0 {
        done_pending(o);
    }
    if simple {
        // A simple callback is its own creator: it goes after one run.
        release(o);
    }
    release(o);
}

/// A new callback object of `kind` for `callback(context)` in environment
/// `e`, with the creator's reference, stored at `out`.
fn new_object(out: u64, kind: u32, callback: u64, context: u64, e: u64) -> u32 {
    if out == 0 || callback == 0 {
        return NtStatus::INVALID_PARAMETER.to_raw();
    }
    let e = GuestPtr::<TpCallbackEnvironV3>::new(e);
    let p = env_pool(e);
    if p == 0 {
        return NtStatus::NO_MEMORY.to_raw();
    }
    // The environment's callbacks and cleanup group, read field by field
    // (D691).
    let (mut finalize, mut group, mut cancel_callback) = (0, 0, 0);
    if !e.is_null() {
        finalize = field!(e, TpCallbackEnvironV3.finalization_callback).read();
        group = field!(e, TpCallbackEnvironV3.cleanup_group).read();
        if group != 0 {
            cancel_callback = field!(e, TpCallbackEnvironV3.cleanup_group_cancel_callback).read();
        }
    }
    // Whole before anything else can reach it (D691), with the creator's
    // reference, until `release` drops the last.
    let object = TpObject {
        kind,
        callback,
        context,
        pool: p,
        refs: 1,
        group: nt_types::wide(group),
        cancel_callback: nt_types::wide(cancel_callback),
        finalize: nt_types::wide(finalize),
        ..TpObject::default()
    };
    let Some(o) = hand_out(object) else { return NtStatus::NO_MEMORY.to_raw() };
    let mut actctx = 0u64;
    crate::actctx::RtlGetActiveActivationContext(nt_types::narrow(addr_of(&mut actctx)));
    field!(o, TpObject.actctx).write(actctx);
    if group != 0 {
        let g = GroupPtr::new(nt_types::wide(group));
        lock(nt_types::narrow(field!(g, CleanupGroup.lock).addr()));
        field!(o, TpObject.group_next).write(field!(g, CleanupGroup.head).read());
        field!(g, CleanupGroup.head).write(o.addr());
        unlock(nt_types::narrow(field!(g, CleanupGroup.lock).addr()));
    }
    write_ptr(out, o.addr());
    NtStatus::SUCCESS.to_raw()
}

/// Remove `o` from its cleanup group, if it is in one.
fn leave_group(o: ObjPtr) {
    let g = GroupPtr::new(field!(o, TpObject.group).read());
    if g.is_null() {
        return;
    }
    lock(nt_types::narrow(field!(g, CleanupGroup.lock).addr()));
    let mut at = field!(g, CleanupGroup.head);
    while at.read() != 0 {
        if at.read() == o.addr() {
            at.write(field!(o, TpObject.group_next).read());
            break;
        }
        at = field!(ObjPtr::new(at.read()), TpObject.group_next);
    }
    field!(o, TpObject.group).write(0);
    unlock(nt_types::narrow(field!(g, CleanupGroup.lock).addr()));
}

/// Stop whatever would queue new callbacks of `o`: its timer or wait.
fn disarm(o: ObjPtr) {
    match load_u32(field!(o, TpObject.kind).addr()) {
        TIMER => {
            set_timer(o, None, 0);
        }
        WAIT => {
            disarm_wait(o);
        }
        _ => {}
    }
}

/// Release `o`: no new callbacks; it goes when its callbacks have run.
fn close(o: u64) {
    if o == 0 {
        return;
    }
    let o = ObjPtr::new(o);
    disarm(o);
    leave_group(o);
    release(o);
}

/// `TpWaitFor*`.
fn wait_callbacks(o: u64, cancel: u32) {
    if o == 0 {
        return;
    }
    let o = ObjPtr::new(o);
    if cancel != 0 {
        disarm(o);
        discard_started(o);
        cancel_queued(o);
    }
    wait_idle(o);
}

/// `NTSTATUS TpAllocPool(PTP_POOL *PoolReturn, PVOID Reserved)`
#[unsafe(no_mangle)]
pub extern "system" fn TpAllocPool(out: Ptr, _reserved: Ptr) -> u32 {
    let out = nt_types::wide(out);
    let _reserved = nt_types::wide(_reserved);
    if out == 0 {
        return NtStatus::INVALID_PARAMETER.to_raw();
    }
    let Some(p) = new_pool() else { return NtStatus::NO_MEMORY.to_raw() };
    // The program's, for `TpReleasePool`.
    write_ptr(out, p.addr());
    NtStatus::SUCCESS.to_raw()
}

/// `VOID TpReleasePool(PTP_POOL Pool)`: the workers end once the queue is
/// empty; the last frees the pool.
#[unsafe(no_mangle)]
pub extern "system" fn TpReleasePool(p: SPtr) {
    let p = nt_types::wide_s(p);
    if p == 0 || p == DEFAULT_POOL.load(Ordering::Acquire) {
        return;
    }
    let p = PoolPtr::new(p);
    lock(nt_types::narrow(field!(p, Pool.lock).addr()));
    store_u32(field!(p, Pool.closing).addr(), 1);
    let none = load_u32(field!(p, Pool.threads).addr()) == 0;
    crate::sync::RtlWakeAllConditionVariable(nt_types::narrow(field!(p, Pool.cv).addr()));
    unlock(nt_types::narrow(field!(p, Pool.lock).addr()));
    if none {
        free_pool(p);
    }
}

/// `VOID TpSetPoolMaxThreads(PTP_POOL Pool, LONG MaxThreads)`
#[unsafe(no_mangle)]
pub extern "system" fn TpSetPoolMaxThreads(p: SPtr, max: u32) {
    let p = nt_types::wide_s(p);
    if p != 0 {
        store_u32(field!(PoolPtr::new(p), Pool.max).addr(), max.max(1));
    }
}

/// `NTSTATUS TpSetPoolMinThreads(PTP_POOL Pool, LONG MinThreads)`: starts
/// workers up to the minimum.
#[unsafe(no_mangle)]
pub extern "system" fn TpSetPoolMinThreads(p: SPtr, min: u32) -> u32 {
    let p = nt_types::wide_s(p);
    if p == 0 {
        return NtStatus::INVALID_PARAMETER.to_raw();
    }
    let p = PoolPtr::new(p);
    store_u32(field!(p, Pool.min).addr(), min);
    loop {
        lock(nt_types::narrow(field!(p, Pool.lock).addr()));
        let threads = load_u32(field!(p, Pool.threads).addr());
        let more = threads < min;
        if more {
            count_worker(p, 1);
        }
        unlock(nt_types::narrow(field!(p, Pool.lock).addr()));
        if !more {
            return NtStatus::SUCCESS.to_raw();
        }
        if !start_worker(p) {
            return NtStatus::INSUFFICIENT_RESOURCES.to_raw();
        }
    }
}

/// `NTSTATUS TpSetPoolThreadBasePriority(PTP_POOL Pool, LONG BasePriority)`:
/// "values >= 15 to 16 and values <= -15 to -16" (phnt). A worker takes it
/// before its next callback.
#[unsafe(no_mangle)]
pub extern "system" fn TpSetPoolThreadBasePriority(p: SPtr, priority: i32) -> u32 {
    let p = nt_types::wide_s(p);
    if p == 0 {
        return NtStatus::INVALID_PARAMETER.to_raw();
    }
    let priority = match priority {
        15.. => thread_class::SATURATION,
        ..=-15 => -thread_class::SATURATION,
        p => p,
    };
    store_u32(field!(PoolPtr::new(p), Pool.priority).addr(), priority as u32);
    NtStatus::SUCCESS.to_raw()
}

/// `NTSTATUS TpSetPoolStackInformation(PTP_POOL Pool, PTP_POOL_STACK_INFORMATION Info)`
#[unsafe(no_mangle)]
pub extern "system" fn TpSetPoolStackInformation(p: SPtr, info: Ptr) -> u32 {
    let p = nt_types::wide_s(p);
    let info = nt_types::wide(info);
    if p == 0 || info == 0 {
        return NtStatus::INVALID_PARAMETER.to_raw();
    }
    let (p, info) = (PoolPtr::new(p), GuestPtr::<TpPoolStackInformation>::new(info));
    field!(p, Pool.stack_reserve).write(nt_types::wide(field!(info, TpPoolStackInformation.stack_reserve).read()));
    field!(p, Pool.stack_commit).write(nt_types::wide(field!(info, TpPoolStackInformation.stack_commit).read()));
    NtStatus::SUCCESS.to_raw()
}

/// `NTSTATUS TpQueryPoolStackInformation(PTP_POOL Pool, PTP_POOL_STACK_INFORMATION Info)`
#[unsafe(no_mangle)]
pub extern "system" fn TpQueryPoolStackInformation(p: SPtr, info: Ptr) -> u32 {
    let p = nt_types::wide_s(p);
    let info = nt_types::wide(info);
    if p == 0 || info == 0 {
        return NtStatus::INVALID_PARAMETER.to_raw();
    }
    let (p, info) = (PoolPtr::new(p), GuestPtr::<TpPoolStackInformation>::new(info));
    field!(info, TpPoolStackInformation.stack_reserve).write(nt_types::narrow(field!(p, Pool.stack_reserve).read()));
    field!(info, TpPoolStackInformation.stack_commit).write(nt_types::narrow(field!(p, Pool.stack_commit).read()));
    NtStatus::SUCCESS.to_raw()
}

// ------------------------------------------------------------ work

/// `NTSTATUS TpAllocWork(PTP_WORK *WorkReturn, PTP_WORK_CALLBACK Callback, PVOID Context,
/// PTP_CALLBACK_ENVIRON CallbackEnviron)`
#[unsafe(no_mangle)]
pub extern "system" fn TpAllocWork(out: Ptr, callback: Ptr, context: Ptr, e: Ptr) -> u32 {
    let out = nt_types::wide(out);
    let callback = nt_types::wide(callback);
    let context = nt_types::wide(context);
    let e = nt_types::wide(e);
    new_object(out, WORK, callback, context, e)
}

/// `VOID TpPostWork(PTP_WORK Work)`
#[unsafe(no_mangle)]
pub extern "system" fn TpPostWork(w: Ptr) {
    let w = nt_types::wide(w);
    if w != 0 {
        submit(ObjPtr::new(w), 0);
    }
}

/// `VOID TpWaitForWork(PTP_WORK Work, LOGICAL CancelPendingCallbacks)`
#[unsafe(no_mangle)]
pub extern "system" fn TpWaitForWork(w: Ptr, cancel: u32) {
    let w = nt_types::wide(w);
    wait_callbacks(w, cancel)
}

/// `VOID TpReleaseWork(PTP_WORK Work)`
#[unsafe(no_mangle)]
pub extern "system" fn TpReleaseWork(w: Ptr) {
    let w = nt_types::wide(w);
    close(w)
}

/// `NTSTATUS TpSimpleTryPost(PTP_SIMPLE_CALLBACK Callback, PVOID Context,
/// PTP_CALLBACK_ENVIRON CallbackEnviron)`
#[unsafe(no_mangle)]
pub extern "system" fn TpSimpleTryPost(callback: Ptr, context: Ptr, e: Ptr) -> u32 {
    let callback = nt_types::wide(callback);
    let context = nt_types::wide(context);
    let e = nt_types::wide(e);
    let mut o = 0u64;
    let s = new_object(addr_of(&mut o), SIMPLE, callback, context, e);
    if s != 0 {
        return s;
    }
    if !submit(ObjPtr::new(o), 0) {
        close(o);
        return NtStatus::NO_MEMORY.to_raw();
    }
    NtStatus::SUCCESS.to_raw()
}

// ------------------------------------------------------------ callback instances

/// `VOID TpCallbackSetEventOnCompletion(PTP_CALLBACK_INSTANCE Instance, HANDLE Event)`
#[unsafe(no_mangle)]
pub extern "system" fn TpCallbackSetEventOnCompletion(i: Ptr, event: SPtr) {
    let i = nt_types::wide(i);
    let event = nt_types::wide_s(event);
    field!(InstPtr::new(i), CallbackInstance.event).write(event);
}

/// `VOID TpCallbackReleaseSemaphoreOnCompletion(PTP_CALLBACK_INSTANCE Instance,
/// HANDLE Semaphore, LONG ReleaseCount)`
#[unsafe(no_mangle)]
pub extern "system" fn TpCallbackReleaseSemaphoreOnCompletion(i: Ptr, sem: SPtr, count: u32) {
    let i = nt_types::wide(i);
    let sem = nt_types::wide_s(sem);
    let i = InstPtr::new(i);
    field!(i, CallbackInstance.semaphore).write(sem);
    field!(i, CallbackInstance.semaphore_count).write(count as u64);
}

/// `VOID TpCallbackReleaseMutexOnCompletion(PTP_CALLBACK_INSTANCE Instance, HANDLE Mutex)`
#[unsafe(no_mangle)]
pub extern "system" fn TpCallbackReleaseMutexOnCompletion(i: Ptr, mutex: SPtr) {
    let i = nt_types::wide(i);
    let mutex = nt_types::wide_s(mutex);
    field!(InstPtr::new(i), CallbackInstance.mutex).write(mutex);
}

/// `VOID TpCallbackLeaveCriticalSectionOnCompletion(PTP_CALLBACK_INSTANCE Instance,
/// PRTL_CRITICAL_SECTION CriticalSection)`
#[unsafe(no_mangle)]
pub extern "system" fn TpCallbackLeaveCriticalSectionOnCompletion(i: Ptr, cs: Ptr) {
    let i = nt_types::wide(i);
    let cs = nt_types::wide(cs);
    field!(InstPtr::new(i), CallbackInstance.critical_section).write(cs);
}

/// `VOID TpCallbackUnloadDllOnCompletion(PTP_CALLBACK_INSTANCE Instance, PVOID DllHandle)`
#[unsafe(no_mangle)]
pub extern "system" fn TpCallbackUnloadDllOnCompletion(i: Ptr, dll: Ptr) {
    let i = nt_types::wide(i);
    let dll = nt_types::wide(dll);
    field!(InstPtr::new(i), CallbackInstance.dll).write(dll);
}

/// `NTSTATUS TpCallbackMayRunLong(PTP_CALLBACK_INSTANCE Instance)`: another worker
/// can always start (up to the pool's maximum), so this succeeds unless the
/// pool is at it.
#[unsafe(no_mangle)]
pub extern "system" fn TpCallbackMayRunLong(i: Ptr) -> u32 {
    let i = nt_types::wide(i);
    let o = ObjPtr::new(field!(InstPtr::new(i), CallbackInstance.object).read());
    let p = PoolPtr::new(field!(o, TpObject.pool).read());
    lock(nt_types::narrow(field!(p, Pool.lock).addr()));
    let room = load_u32(field!(p, Pool.threads).addr()) < load_u32(field!(p, Pool.max).addr())
        || load_u32(field!(p, Pool.idle).addr()) > 0;
    unlock(nt_types::narrow(field!(p, Pool.lock).addr()));
    if room { NtStatus::SUCCESS.to_raw() } else { NtStatus::TOO_MANY_THREADS.to_raw() }
}

/// `VOID TpDisassociateCallback(PTP_CALLBACK_INSTANCE Instance)`: the callback no longer
/// counts for `TpWaitFor*`.
#[unsafe(no_mangle)]
pub extern "system" fn TpDisassociateCallback(i: Ptr) {
    let i = nt_types::wide(i);
    let i = InstPtr::new(i);
    if field!(i, CallbackInstance.disassociated).read() == 0 {
        field!(i, CallbackInstance.disassociated).write(1);
        let o = ObjPtr::new(field!(i, CallbackInstance.object).read());
        if load_u32(field!(o, TpObject.kind).addr()) == SIMPLE {
            leave_group(o); // as when it ends (`run`)
        }
        done_pending(o);
    }
}

// ------------------------------------------------------------ timers

/// The timer list: its lock, its first timer, and a change counter the
/// timer thread sleeps on.
static TIMERS_LOCK: AtomicU64 = AtomicU64::new(0);
static TIMERS: AtomicU64 = AtomicU64::new(0);
static TIMERS_CHANGED: AtomicU64 = AtomicU64::new(0);
static TIMER_THREAD: AtomicU64 = AtomicU64::new(0);

fn timers_lock() -> u64 {
    TIMERS_LOCK.as_ptr() as u64
}

/// Unlink `t` from the timer list. Under the timers' lock.
fn unlist(t: ObjPtr) {
    let mut at = GuestPtr::<u64>::new(TIMERS.as_ptr() as u64);
    while at.read() != 0 {
        if at.read() == t.addr() {
            at.write(field!(t, TpObject.timer_next).read());
            break;
        }
        at = field!(ObjPtr::new(at.read()), TpObject.timer_next);
    }
}

/// Set (due time in system time) or cancel timer `t`. Returns whether it
/// was set.
fn set_timer(t: ObjPtr, due: Option<u64>, period: u32) -> bool {
    lock(nt_types::narrow(timers_lock()));
    let set = field!(t, TpObject.set).addr();
    let was = load_u32(set) != 0;
    if was {
        unlist(t);
        store_u32(set, 0);
        release(t);
    }
    store_u32(field!(t, TpObject.reported).addr(), due.is_some() as u32);
    if let Some(d) = due {
        field!(t, TpObject.due).write(d);
        store_u32(field!(t, TpObject.period).addr(), period);
        store_u32(set, 1);
        fetch_add_u64(field!(t, TpObject.refs).addr(), 1);
        field!(t, TpObject.timer_next).write(TIMERS.load(Ordering::Relaxed));
        TIMERS.store(t.addr(), Ordering::Relaxed);
    }
    TIMERS_CHANGED.fetch_add(1, Ordering::AcqRel);
    unlock(nt_types::narrow(timers_lock()));
    RtlWakeAddressAll(nt_types::narrow(TIMERS_CHANGED.as_ptr() as u64));
    if due.is_some()
        && TIMER_THREAD.compare_exchange(0, 1, Ordering::AcqRel, Ordering::Relaxed).is_ok()
        && !spawn(timer_thread, 0, 0, 0)
    {
        TIMER_THREAD.store(0, Ordering::Release);
    }
    was
}

/// The timer thread: queue each timer's callback when it is due.
extern "system" fn timer_thread(_: Ptr) -> u32 {
    loop {
        lock(nt_types::narrow(timers_lock()));
        let t_now = now();
        let mut next = NO_DEADLINE;
        let mut t = ObjPtr::new(TIMERS.load(Ordering::Relaxed));
        while !t.is_null() {
            let after = ObjPtr::new(field!(t, TpObject.timer_next).read());
            let due = field!(t, TpObject.due).read();
            if due <= t_now {
                submit(t, 0);
                let period = load_u32(field!(t, TpObject.period).addr());
                if period == 0 {
                    unlist(t);
                    store_u32(field!(t, TpObject.set).addr(), 0);
                    release(t);
                } else {
                    // One callback per expiry (D254, as D253 for NT timers):
                    // overdue by several periods, the next due time is the
                    // first period boundary after now, not now.
                    let p = period as u64 * 10_000;
                    let d = t_now.saturating_add(p - (t_now - due) % p);
                    field!(t, TpObject.due).write(d);
                    next = next.min(d);
                }
            } else {
                next = next.min(due);
            }
            t = after;
        }
        let mut seen = TIMERS_CHANGED.load(Ordering::Acquire);
        unlock(nt_types::narrow(timers_lock()));
        sleep_until(TIMERS_CHANGED.as_ptr() as u64, &mut seen, next);
    }
}

/// Sleep while the counter at `word` is `*seen`, until `deadline` (system
/// time) at the latest.
fn sleep_until(word: u64, seen: &mut u64, deadline: u64) {
    if deadline == NO_DEADLINE {
        RtlWaitOnAddress(nt_types::narrow(word), nt_types::narrow(addr_of(seen)), 8, 0);
        return;
    }
    let left = deadline.saturating_sub(now());
    if left == 0 {
        return;
    }
    let mut li = -(left.min(i64::MAX as u64) as i64);
    RtlWaitOnAddress(nt_types::narrow(word), nt_types::narrow(addr_of(seen)), 8, nt_types::narrow(addr_of(&mut li)));
}

/// A `LARGE_INTEGER*` due time as system time: negative is relative.
fn due_time(at: u64) -> u64 {
    let v = GuestPtr::<i64>::new(at).read();
    if v < 0 { now().saturating_add(v.unsigned_abs()) } else { v as u64 }
}

/// `NTSTATUS TpAllocTimer(PTP_TIMER *Timer, PTP_TIMER_CALLBACK Callback, PVOID Context,
/// PTP_CALLBACK_ENVIRON CallbackEnviron)`
#[unsafe(no_mangle)]
pub extern "system" fn TpAllocTimer(out: Ptr, callback: Ptr, context: Ptr, e: Ptr) -> u32 {
    let out = nt_types::wide(out);
    let callback = nt_types::wide(callback);
    let context = nt_types::wide(context);
    let e = nt_types::wide(e);
    new_object(out, TIMER, callback, context, e)
}

/// `LOGICAL TpSetTimerEx(PTP_TIMER Timer, PLARGE_INTEGER DueTime, LONG Period, LONG WindowLength)`:
/// whether the timer was set before. NULL cancels it.
#[unsafe(no_mangle)]
pub extern "system" fn TpSetTimerEx(t: Ptr, due: Ptr, period: u32, _window: u32) -> u32 {
    let t = nt_types::wide(t);
    let due = nt_types::wide(due);
    let d = (due != 0).then(|| due_time(due));
    set_timer(ObjPtr::new(t), d, period) as u32
}

/// `VOID TpSetTimer(PTP_TIMER Timer, PLARGE_INTEGER DueTime, LONG Period, LONG WindowLength)`
#[unsafe(no_mangle)]
pub extern "system" fn TpSetTimer(t: Ptr, due: Ptr, period: u32, window: u32) {
    let t = nt_types::wide(t);
    let due = nt_types::wide(due);
    TpSetTimerEx(nt_types::narrow(t), nt_types::narrow(due), period, window);
}

/// `LOGICAL TpIsTimerSet(PTP_TIMER Timer)`
#[unsafe(no_mangle)]
pub extern "system" fn TpIsTimerSet(t: Ptr) -> u32 {
    let t = nt_types::wide(t);
    load_u32(field!(ObjPtr::new(t), TpObject.reported).addr())
}

/// `VOID TpWaitForTimer(PTP_TIMER Timer, LOGICAL CancelPendingCallbacks)`
#[unsafe(no_mangle)]
pub extern "system" fn TpWaitForTimer(t: Ptr, cancel: u32) {
    let t = nt_types::wide(t);
    wait_callbacks(t, cancel)
}

/// `VOID TpReleaseTimer(PTP_TIMER Timer)`
#[unsafe(no_mangle)]
pub extern "system" fn TpReleaseTimer(t: Ptr) {
    let t = nt_types::wide(t);
    close(t)
}

// ------------------------------------------------------------ waits

/// The wait threads, as a list, and the lock over arming.
static WAITERS: AtomicU64 = AtomicU64::new(0);
static WAITERS_LOCK: AtomicU64 = AtomicU64::new(0);

fn waiters_lock() -> u64 {
    WAITERS_LOCK.as_ptr() as u64
}

/// A wait thread's slots.
fn slots(w: WaiterPtr) -> GuestSlice<u64> {
    GuestSlice::from(field!(w, Waiter.slots))
}

/// A wait thread with a free slot, started if none has one; the thread
/// and the slot, with the thread's lock held.
fn free_slot() -> Option<(WaiterPtr, usize)> {
    lock(nt_types::narrow(waiters_lock()));
    let mut w = WaiterPtr::new(WAITERS.load(Ordering::Acquire));
    while !w.is_null() {
        lock(nt_types::narrow(field!(w, Waiter.lock).addr()));
        if let Some(i) = (0..WAIT_SLOTS).find(|&i| slots(w).get(i) == 0) {
            unlock(nt_types::narrow(waiters_lock()));
            return Some((w, i));
        }
        unlock(nt_types::narrow(field!(w, Waiter.lock).addr()));
        w = WaiterPtr::new(field!(w, Waiter.next).read());
    }
    let Some(w) = hand_out(Waiter::empty()) else {
        unlock(nt_types::narrow(waiters_lock()));
        return None;
    };
    let mut wake = 0u64;
    if stubs::NtCreateEvent(nt_types::narrow(addr_of(&mut wake)), nt_types::sync::event::ALL_ACCESS, 0, 1, 0) != 0 {
        unlock(nt_types::narrow(waiters_lock()));
        free(w);
        return None;
    }
    field!(w, Waiter.wake).write(wake);
    if !spawn(wait_thread, w.addr(), 0, 0) {
        stubs::NtClose(nt_types::narrow(wake));
        unlock(nt_types::narrow(waiters_lock()));
        free(w);
        return None;
    }
    // Its thread's and the waiter list's for the rest of the process.
    field!(w, Waiter.next).write(WAITERS.load(Ordering::Acquire));
    WAITERS.store(w.addr(), Ordering::Release);
    lock(nt_types::narrow(field!(w, Waiter.lock).addr()));
    unlock(nt_types::narrow(waiters_lock()));
    Some((w, 0))
}

/// Disarm wait `o` if it is armed. Returns whether it was.
fn disarm_wait(o: ObjPtr) -> bool {
    lock(nt_types::narrow(waiters_lock()));
    let w = WaiterPtr::new(field!(o, TpObject.waiter).read());
    let mut armed = !w.is_null();
    if armed {
        lock(nt_types::narrow(field!(w, Waiter.lock).addr()));
        // Its thread may have fired it before the lock was had: then it is
        // not armed, and holds no slot.
        armed = field!(o, TpObject.waiter).read() == w.addr();
        if !armed {
            unlock(nt_types::narrow(field!(w, Waiter.lock).addr()));
        }
    }
    if armed {
        let slot = field!(o, TpObject.slot).read() - 1;
        slots(w).set(slot as usize, 0);
        field!(o, TpObject.waiter).write(0);
        field!(o, TpObject.slot).write(0);
        unlock(nt_types::narrow(field!(w, Waiter.lock).addr()));
        stubs::NtSetEvent(nt_types::narrow(field!(w, Waiter.wake).read()), 0);
    }
    unlock(nt_types::narrow(waiters_lock()));
    if armed {
        release(o);
    }
    armed
}

/// Fire wait `o` (armed in thread `w`, slot `i`, whose lock is held) with
/// `result`: disarm it, queue its callback, drop the arming reference.
fn fire(w: WaiterPtr, i: usize, o: ObjPtr, result: u64) {
    slots(w).set(i, 0);
    field!(o, TpObject.waiter).write(0);
    field!(o, TpObject.slot).write(0);
    submit(o, result);
    release(o);
}

/// How long a wait thread rests when its wait fails and no handle of it
/// tells why: 10 ms, relative.
const WAIT_RETRY: i64 = -100_000;

/// The wait of thread `w` failed. Windows leaves undefined what a program
/// gets that closes a handle armed in a wait; here (D1221) that wait is
/// *lost*: its handle becomes 0, so it is waited for no more, and only its
/// own timeout still ends it. A wait whose handle is signaled fires, as the
/// failed wait would have told.
fn drop_bad_handles(w: WaiterPtr) {
    let test = |h: Ptr| {
        let mut zero = 0i64;
        stubs::NtWaitForSingleObject(h, 0, nt_types::narrow(addr_of(&mut zero)))
    };
    let mut found = false;
    lock(nt_types::narrow(field!(w, Waiter.lock).addr()));
    for i in 0..WAIT_SLOTS {
        let o = ObjPtr::new(slots(w).get(i));
        if o.is_null() || field!(o, TpObject.handle).read() == 0 {
            continue;
        }
        match test(nt_types::narrow(field!(o, TpObject.handle).read())) {
            s @ (0 | 0x80) => fire(w, i, o, u64::from(s)),
            s if s >= 0x8000_0000 => field!(o, TpObject.handle).write(0),
            _ => continue,
        }
        found = true;
    }
    // The wake event itself, closed by a program that closes handles it
    // does not own.
    if test(nt_types::narrow(field!(w, Waiter.wake).read())) >= 0x8000_0000 {
        let mut wake = 0u64;
        if stubs::NtCreateEvent(nt_types::narrow(addr_of(&mut wake)), nt_types::sync::event::ALL_ACCESS, 0, 1, 0) == 0 {
            field!(w, Waiter.wake).write(wake);
            found = true;
        }
    }
    unlock(nt_types::narrow(field!(w, Waiter.lock).addr()));
    if !found {
        let mut li = WAIT_RETRY;
        stubs::NtDelayExecution(0, nt_types::narrow(addr_of(&mut li)));
    }
}

/// A wait thread: wait for its armed waits' handles, their deadlines, or
/// its wake event (the slots changed).
extern "system" fn wait_thread(w: Ptr) -> u32 {
    let w = WaiterPtr::new(nt_types::wide(w));
    // HANDLEs are pointer-sized: 4 bytes each for 32-bit code.
    let mut handles: [nt_types::Ptr; WAIT_SLOTS + 1] = [0; WAIT_SLOTS + 1];
    let mut objects = [ObjPtr::null(); WAIT_SLOTS];
    loop {
        lock(nt_types::narrow(field!(w, Waiter.lock).addr()));
        handles[0] = nt_types::narrow(field!(w, Waiter.wake).read());
        let mut n = 0usize;
        let mut next = NO_DEADLINE;
        let t_now = now();
        for i in 0..WAIT_SLOTS {
            let o = ObjPtr::new(slots(w).get(i));
            if o.is_null() {
                continue;
            }
            let deadline = field!(o, TpObject.deadline).read();
            if deadline <= t_now {
                fire(w, i, o, WAIT_TIMEOUT);
                continue;
            }
            next = next.min(deadline);
            let handle = field!(o, TpObject.handle).read();
            if handle == 0 {
                // Lost (`drop_bad_handles`): only its deadline is left.
                continue;
            }
            handles[1 + n] = nt_types::narrow(handle);
            objects[n] = o;
            // Kept alive while the wait below may name it.
            fetch_add_u64(field!(o, TpObject.refs).addr(), 1);
            n += 1;
        }
        unlock(nt_types::narrow(field!(w, Waiter.lock).addr()));
        let mut li = -(next.saturating_sub(now()).min(i64::MAX as u64) as i64);
        let timeout = if next == NO_DEADLINE { 0 } else { addr_of(&mut li) };
        let s = stubs::NtWaitForMultipleObjects(
            1 + n as u32,
            nt_types::narrow(addr_of(&mut handles)),
            1,
            0,
            nt_types::narrow(timeout),
        ) as u64;
        let index = match s {
            1..=63 => s,
            0x81..=0xBF => s - 0x80,
            _ => 0,
        };
        if index != 0 && index as usize <= n {
            let o = objects[index as usize - 1];
            lock(nt_types::narrow(field!(w, Waiter.lock).addr()));
            // Still armed here, and not disarmed and armed again meanwhile.
            if field!(o, TpObject.waiter).read() == w.addr() {
                let slot = (field!(o, TpObject.slot).read() - 1) as usize;
                if slots(w).get(slot) == o.addr() {
                    fire(w, slot, o, if s >= 0x80 { 0x80 } else { 0 });
                }
            }
            unlock(nt_types::narrow(field!(w, Waiter.lock).addr()));
        } else if s >= 0x8000_0000 {
            drop_bad_handles(w);
        }
        for &o in &objects[..n] {
            release(o);
        }
    }
}

/// `NTSTATUS TpAllocWait(PTP_WAIT *WaitReturn, PTP_WAIT_CALLBACK Callback, PVOID Context,
/// PTP_CALLBACK_ENVIRON CallbackEnviron)`
#[unsafe(no_mangle)]
pub extern "system" fn TpAllocWait(out: Ptr, callback: Ptr, context: Ptr, e: Ptr) -> u32 {
    let out = nt_types::wide(out);
    let callback = nt_types::wide(callback);
    let context = nt_types::wide(context);
    let e = nt_types::wide(e);
    new_object(out, WAIT, callback, context, e)
}

/// `STATUS_THREADPOOL_HANDLE_EXCEPTION`.
const STATUS_THREADPOOL_HANDLE_EXCEPTION: u32 = 0xC000_070A;

/// Is `h` an open handle?
fn is_open(h: u64) -> bool {
    // OBJECT_BASIC_INFORMATION.
    let mut info = [0u64; 7];
    let s = stubs::NtQueryObject(nt_types::narrow(h), 0, nt_types::narrow(addr_of(&mut info)), 56, 0);
    s != NtStatus::INVALID_HANDLE.to_raw()
}

/// `LOGICAL TpSetWaitEx(PTP_WAIT Wait, HANDLE Handle, PLARGE_INTEGER Timeout, PVOID Reserved)`:
/// arm the wait (a NULL handle only disarms it); whether it was armed before.
/// A handle that names nothing raises `STATUS_THREADPOOL_HANDLE_EXCEPTION`:
/// `RegisterWaitForSingleObjectEx` on one ended a Windows process with that
/// code (D1158). That the exception is raised here, in the caller, and that
/// it is only for a handle that is not open is inferred.
#[unsafe(no_mangle)]
pub extern "system" fn TpSetWaitEx(o: Ptr, h: SPtr, timeout: Ptr, _reserved: Ptr) -> u32 {
    let o = nt_types::wide(o);
    let h = nt_types::wide_s(h);
    let timeout = nt_types::wide(timeout);
    let _reserved = nt_types::wide(_reserved);
    if o == 0 { 0 } else { set_wait(o, h, timeout).0 as u32 }
}

/// `TpSetWaitEx`: whether wait `o` was armed before, and whether it is as the
/// caller wants it now, which without memory for another wait thread it is not.
pub(crate) fn set_wait(o: u64, h: u64, timeout: u64) -> (bool, bool) {
    let o = ObjPtr::new(o);
    let was = disarm_wait(o);
    if h == 0 {
        return (was, true);
    }
    if (h as i64) > 0 && !is_open(h) {
        crate::except::RtlRaiseStatus(STATUS_THREADPOOL_HANDLE_EXCEPTION);
    }
    let deadline = if timeout == 0 { NO_DEADLINE } else { due_time(timeout) };
    let Some((w, i)) = free_slot() else { return (was, false) };
    fetch_add_u64(field!(o, TpObject.refs).addr(), 1);
    field!(o, TpObject.handle).write(h);
    field!(o, TpObject.deadline).write(deadline);
    field!(o, TpObject.waiter).write(w.addr());
    field!(o, TpObject.slot).write(i as u64 + 1);
    slots(w).set(i, o.addr());
    unlock(nt_types::narrow(field!(w, Waiter.lock).addr()));
    stubs::NtSetEvent(nt_types::narrow(field!(w, Waiter.wake).read()), 0);
    (was, true)
}

/// `VOID TpSetWait(PTP_WAIT Wait, HANDLE Handle, PLARGE_INTEGER Timeout)`
#[unsafe(no_mangle)]
pub extern "system" fn TpSetWait(o: Ptr, h: SPtr, timeout: Ptr) {
    let o = nt_types::wide(o);
    let h = nt_types::wide_s(h);
    let timeout = nt_types::wide(timeout);
    TpSetWaitEx(nt_types::narrow(o), nt_types::narrow(h), nt_types::narrow(timeout), 0);
}

/// `VOID TpWaitForWait(PTP_WAIT Wait, LOGICAL CancelPendingCallbacks)`
#[unsafe(no_mangle)]
pub extern "system" fn TpWaitForWait(o: Ptr, cancel: u32) {
    let o = nt_types::wide(o);
    wait_callbacks(o, cancel)
}

/// `VOID TpReleaseWait(PTP_WAIT Wait)`
#[unsafe(no_mangle)]
pub extern "system" fn TpReleaseWait(o: Ptr) {
    let o = nt_types::wide(o);
    close(o)
}

// ------------------------------------------------------------ cleanup groups

/// `NTSTATUS TpAllocCleanupGroup(PTP_CLEANUP_GROUP *CleanupGroupReturn)`
#[unsafe(no_mangle)]
pub extern "system" fn TpAllocCleanupGroup(out: Ptr) -> u32 {
    let out = nt_types::wide(out);
    if out == 0 {
        return NtStatus::INVALID_PARAMETER.to_raw();
    }
    let Some(g) = hand_out(CleanupGroup::default()) else { return NtStatus::NO_MEMORY.to_raw() };
    // The program's, for `TpReleaseCleanupGroup`.
    write_ptr(out, g.addr());
    NtStatus::SUCCESS.to_raw()
}

/// `VOID TpReleaseCleanupGroupMembers(PTP_CLEANUP_GROUP CleanupGroup,
/// LOGICAL CancelPendingCallbacks, PVOID CleanupParameter)`: every member is waited for (its
/// queued callbacks dropped first if asked, with the group's cancel callback) and released.
#[unsafe(no_mangle)]
pub extern "system" fn TpReleaseCleanupGroupMembers(g: Ptr, cancel: u32, cleanup_context: Ptr) {
    let g = nt_types::wide(g);
    let cleanup_context = nt_types::wide(cleanup_context);
    if g == 0 {
        return;
    }
    let g = GroupPtr::new(g);
    loop {
        lock(nt_types::narrow(field!(g, CleanupGroup.lock).addr()));
        let o = ObjPtr::new(field!(g, CleanupGroup.head).read());
        if !o.is_null() {
            field!(g, CleanupGroup.head).write(field!(o, TpObject.group_next).read());
            // Keep it alive while it is waited for. Before the group is taken
            // away: a simple callback's worker that sees none frees it.
            fetch_add_u64(field!(o, TpObject.refs).addr(), 1);
            field!(o, TpObject.group).write(0);
        }
        unlock(nt_types::narrow(field!(g, CleanupGroup.lock).addr()));
        if o.is_null() {
            return;
        }
        let simple = load_u32(field!(o, TpObject.kind).addr()) == SIMPLE;
        let mut dropped = false;
        if cancel != 0 {
            disarm(o);
            discard_started(o);
            dropped = cancel_queued(o) != 0;
            let cb = field!(o, TpObject.cancel_callback).read();
            if cb != 0 && (dropped || !simple) {
                call2(cb, field!(o, TpObject.context).read(), cleanup_context);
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
pub extern "system" fn TpReleaseCleanupGroup(g: Ptr) {
    let g = nt_types::wide(g);
    if g != 0 {
        free(GroupPtr::new(g));
    }
}

// ------------------------------------------------------------ I/O (D268)

/// The process's thread-pool completion port (0 until made).
static IO_PORT: AtomicU64 = AtomicU64::new(0);
static IO_THREAD: AtomicU64 = AtomicU64::new(0);

/// The thread-pool port, made with its I/O thread on first use; 0 if it
/// cannot be made.
fn io_port() -> u64 {
    let p = IO_PORT.load(Ordering::Acquire);
    if p != 0 {
        return p;
    }
    let mut h = 0u64;
    if stubs::NtCreateIoCompletion(nt_types::narrow(addr_of(&mut h)), nt_types::sync::io_completion::ALL_ACCESS, 0, 0)
        != 0
    {
        return 0;
    }
    match IO_PORT.compare_exchange(0, h, Ordering::AcqRel, Ordering::Acquire) {
        Ok(_) => {
            if IO_THREAD.compare_exchange(0, 1, Ordering::AcqRel, Ordering::Relaxed).is_ok()
                && !spawn(io_thread, h, 0, 0)
            {
                IO_THREAD.store(0, Ordering::Release);
            }
            h
        }
        Err(other) => {
            stubs::NtClose(nt_types::narrow(h));
            other
        }
    }
}

/// The I/O thread: each packet's key is a `TP_IO` object; a started
/// operation's packet queues its callback with the start's count and
/// reference, a discarded one releases its reference, and one nobody
/// started is ignored (documented, StartThreadpoolIo).
extern "system" fn io_thread(port: Ptr) -> u32 {
    let port = nt_types::wide(port);
    loop {
        let (mut key, mut ctx, mut iosb) = (0u64, 0u64, IoStatusBlock::default());
        let s = stubs::NtRemoveIoCompletion(
            nt_types::narrow(port),
            nt_types::narrow(addr_of(&mut key)),
            nt_types::narrow(addr_of(&mut ctx)),
            nt_types::narrow(addr_of(&mut iosb)),
            0,
        );
        if s != 0 {
            if s == NtStatus::ABANDONED_WAIT_0.to_raw() {
                return 0;
            }
            continue;
        }
        let o = ObjPtr::new(key);
        if o.is_null() {
            continue;
        }
        let io_lock = field!(o, TpObject.io_lock).addr();
        lock(nt_types::narrow(io_lock));
        let started = field!(o, TpObject.io_started).read();
        if started == 0 {
            unlock(nt_types::narrow(io_lock));
            continue;
        }
        field!(o, TpObject.io_started).write(started - 1);
        let discarded = field!(o, TpObject.io_discarded).read();
        if discarded > 0 {
            field!(o, TpObject.io_discarded).write(discarded - 1);
        }
        unlock(nt_types::narrow(io_lock));
        if discarded > 0 {
            release(o);
            continue;
        }
        if !enqueue(o, ctx, nt_types::wide(iosb.status) & 0xFFFF_FFFF, nt_types::wide(iosb.information)) {
            // Out of memory: the callback cannot run; its count and
            // reference go.
            done_pending(o);
            release(o);
        }
    }
}

/// A cancelling wait (or cleanup group release): the started operations of
/// I/O object `o` run no callback when their packets come; they no longer
/// count as outstanding (documented: pending I/O is not cancelled).
fn discard_started(o: ObjPtr) {
    if load_u32(field!(o, TpObject.kind).addr()) != IO {
        return;
    }
    let io_lock = field!(o, TpObject.io_lock).addr();
    lock(nt_types::narrow(io_lock));
    let started = field!(o, TpObject.io_started).read();
    let fresh = started - field!(o, TpObject.io_discarded).read();
    field!(o, TpObject.io_discarded).write(started);
    unlock(nt_types::narrow(io_lock));
    for _ in 0..fresh {
        done_pending(o);
    }
}

/// `NTSTATUS TpAllocIoCompletion(PTP_IO *IoReturn, HANDLE File, PTP_IO_CALLBACK Callback,
/// PVOID Context, PTP_CALLBACK_ENVIRON CallbackEnviron)`: the file is associated with the
/// process's thread-pool port, the object as its key (D268).
#[unsafe(no_mangle)]
pub extern "system" fn TpAllocIoCompletion(out: Ptr, file: SPtr, callback: Ptr, context: Ptr, e: Ptr) -> u32 {
    let out = nt_types::wide(out);
    let file = nt_types::wide_s(file);
    let callback = nt_types::wide(callback);
    let context = nt_types::wide(context);
    let e = nt_types::wide(e);
    if out == 0 {
        return NtStatus::INVALID_PARAMETER.to_raw();
    }
    let mut o = 0u64;
    let s = new_object(addr_of(&mut o), IO, callback, context, e);
    if s != 0 {
        return s;
    }
    let port = io_port();
    let s = if port == 0 {
        NtStatus::INSUFFICIENT_RESOURCES.to_raw()
    } else {
        let mut info = [port, o];
        let mut iosb = IoStatusBlock::default();
        stubs::NtSetInformationFile(
            nt_types::narrow(file),
            nt_types::narrow(addr_of(&mut iosb)),
            nt_types::narrow(addr_of(&mut info)),
            16,
            nt_types::file::info_class::FILE_COMPLETION_INFORMATION,
        )
    };
    if s != 0 {
        close(o);
        return s;
    }
    write_ptr(out, o);
    NtStatus::SUCCESS.to_raw()
}

/// `VOID TpStartAsyncIoOperation(PTP_IO Io)`: one more expected completion,
/// which counts as an outstanding callback and holds a reference.
#[unsafe(no_mangle)]
pub extern "system" fn TpStartAsyncIoOperation(o: Ptr) {
    let o = nt_types::wide(o);
    if o == 0 {
        return;
    }
    let o = ObjPtr::new(o);
    fetch_add_u64(field!(o, TpObject.pending).addr(), 1);
    fetch_add_u64(field!(o, TpObject.refs).addr(), 1);
    let io_lock = field!(o, TpObject.io_lock).addr();
    lock(nt_types::narrow(io_lock));
    field!(o, TpObject.io_started).write(field!(o, TpObject.io_started).read() + 1);
    unlock(nt_types::narrow(io_lock));
}

/// `VOID TpCancelAsyncIoOperation(PTP_IO Io)`: one expected completion fewer
/// (none expected: no effect). The kernel I/O is not cancelled.
#[unsafe(no_mangle)]
pub extern "system" fn TpCancelAsyncIoOperation(o: Ptr) {
    let o = nt_types::wide(o);
    if o == 0 {
        return;
    }
    let o = ObjPtr::new(o);
    let io_lock = field!(o, TpObject.io_lock).addr();
    lock(nt_types::narrow(io_lock));
    let started = field!(o, TpObject.io_started).read();
    let discarded = field!(o, TpObject.io_discarded).read();
    if started == 0 {
        unlock(nt_types::narrow(io_lock));
        return;
    }
    field!(o, TpObject.io_started).write(started - 1);
    // A counted one first; else one a cancelling wait discarded.
    let counted = started > discarded;
    if !counted {
        field!(o, TpObject.io_discarded).write(discarded - 1);
    }
    unlock(nt_types::narrow(io_lock));
    if counted {
        done_pending(o);
    }
    release(o);
}

/// `VOID TpWaitForIoCompletion(PTP_IO Io, LOGICAL CancelPendingCallbacks)`
#[unsafe(no_mangle)]
pub extern "system" fn TpWaitForIoCompletion(o: Ptr, cancel: u32) {
    let o = nt_types::wide(o);
    wait_callbacks(o, cancel)
}

/// `VOID TpReleaseIoCompletion(PTP_IO Io)`: it goes when no callback and no
/// started operation holds it (documented: freed asynchronously).
#[unsafe(no_mangle)]
pub extern "system" fn TpReleaseIoCompletion(o: Ptr) {
    let o = nt_types::wide(o);
    close(o)
}
