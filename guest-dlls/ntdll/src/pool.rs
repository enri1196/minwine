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
//! Everything lives in process-heap blocks, at the offsets below.

use core::sync::atomic::{AtomicU64, Ordering};

use nt_types::abi::IoStatusBlock;
use nt_types::{Handle, NtStatus};

use crate::heap::HeapBlock;
use crate::ptr::{
    addr_of, call2, call3, call4, call5, fetch_add_u64, load_u32, load_u64, read_u64, store_u32, store_u64, write_u64,
};
use crate::stubs;
use crate::sync::{
    RtlAcquireSRWLockExclusive as lock, RtlReleaseSRWLockExclusive as unlock, RtlWaitOnAddress, RtlWakeAddressAll,
};

// ------------------------------------------------------------ layouts

/// A pool (`pl`, as the module is `pool`).
mod pl {
    pub const LOCK: u64 = 0;
    pub const CV: u64 = 8;
    pub const HEAD: u64 = 16;
    pub const TAIL: u64 = 24;
    pub const THREADS: u64 = 32;
    pub const IDLE: u64 = 36;
    pub const MAX: u64 = 40;
    pub const MIN: u64 = 44;
    pub const CLOSING: u64 = 48;
    pub const STACK_RESERVE: u64 = 56;
    pub const STACK_COMMIT: u64 = 64;
    /// Spent nodes kept for reuse (D324), linked through `node::NEXT`,
    /// and how many; under `LOCK`.
    pub const FREE: u64 = 72;
    pub const FREE_COUNT: u64 = 80;
    /// 1 while an idle worker polls the queue before it sleeps (D324).
    pub const LINGERING: u64 = 84;
    pub const SIZE: u64 = 88;
}

/// A queued callback.
mod node {
    pub const NEXT: u64 = 0;
    pub const OBJECT: u64 = 8;
    /// The wait result, for wait callbacks; the `ApcContext` of an I/O
    /// callback.
    pub const ARG: u64 = 16;
    /// An I/O callback's status and information.
    pub const STATUS: u64 = 24;
    pub const INFORMATION: u64 = 32;
    pub const SIZE: u64 = 40;
}

/// A callback object.
mod obj {
    pub const KIND: u64 = 0;
    pub const CALLBACK: u64 = 8;
    pub const CONTEXT: u64 = 16;
    pub const POOL: u64 = 24;
    pub const PENDING: u64 = 32;
    pub const REFS: u64 = 40;
    pub const GROUP: u64 = 48;
    pub const GROUP_NEXT: u64 = 56;
    pub const CANCEL_CALLBACK: u64 = 64;
    pub const FINALIZE: u64 = 72;
    /// Timers: the due time (system time), the period (ms), whether set,
    /// the next timer in the timer list.
    pub const DUE: u64 = 80;
    pub const PERIOD: u64 = 88;
    pub const SET: u64 = 92;
    pub const TIMER_NEXT: u64 = 96;
    /// Waits: the wait thread and slot it is armed in (slot + 1; 0 when
    /// not armed), its handle and deadline (system time; `u64::MAX` for
    /// none).
    pub const WAITER: u64 = 104;
    pub const SLOT: u64 = 112;
    pub const HANDLE: u64 = 120;
    pub const DEADLINE: u64 = 128;
    /// Timers: what `TpIsTimerSet` reports. A one-shot timer that fired
    /// still counts as set (the oracle); only setting it to NULL clears it.
    pub const REPORTED: u64 = 136;
    /// I/O (D268): the started operations whose packet has not come (each
    /// holds a reference), how many of them a cancelling wait discarded,
    /// and the lock over both.
    pub const IO_STARTED: u64 = 144;
    pub const IO_DISCARDED: u64 = 152;
    pub const IO_LOCK: u64 = 160;
    /// Reserved for kernelbase (`guest_common::pool::TP_IO_WIN32_CALLBACK`).
    pub const WIN32_CALLBACK: u64 = 168;
    /// The activation context active when the object was made, with a
    /// reference; its callbacks run with it (D315).
    pub const ACTCTX: u64 = 176;
    pub const SIZE: u64 = 184;
}

/// A cleanup group.
mod group {
    pub const LOCK: u64 = 0;
    pub const HEAD: u64 = 8;
    pub const SIZE: u64 = 16;
}

/// A callback instance (`PTP_CALLBACK_INSTANCE`), on the worker's stack.
mod inst {
    pub const EVENT: u64 = 0;
    pub const SEMAPHORE: u64 = 8;
    pub const SEMAPHORE_COUNT: u64 = 16;
    pub const MUTEX: u64 = 24;
    pub const CRITICAL_SECTION: u64 = 32;
    pub const OBJECT: u64 = 40;
    pub const DISASSOCIATED: u64 = 48;
    pub const DLL: u64 = 56;
    pub const WORDS: usize = 8;
}

/// `TP_CALLBACK_ENVIRON_V3` offsets.
mod env {
    pub const POOL: u64 = 8;
    pub const CLEANUP_GROUP: u64 = 16;
    pub const CANCEL_CALLBACK: u64 = 24;
    pub const FINALIZATION: u64 = 48;
}

/// A wait thread: its lock, wake event, the next wait thread, and its
/// slots (the armed wait objects).
mod waiter {
    pub const LOCK: u64 = 0;
    pub const WAKE: u64 = 8;
    pub const NEXT: u64 = 16;
    pub const SLOTS: u64 = 24;
    /// Waits per thread: 64 handles less the wake event.
    pub const COUNT: usize = 63;
    pub const SIZE: u64 = SLOTS + 8 * COUNT as u64;
}

/// A pool: a process-heap block a program can see in a heap walk, its
/// address the `PTP_POOL` it holds (D688 rules 3 and 4). Its words are
/// touched by several threads, through field projections only (rule 1).
#[repr(C)]
struct Pool {
    /// The SRW lock over the rest, and the condition variable idle workers
    /// sleep on.
    lock: u64,
    cv: u64,
    /// The queued callbacks' nodes, first and last.
    head: u64,
    tail: u64,
    /// The workers, those sleeping, and the bounds `TpSetPool*Threads` set.
    threads: u32,
    idle: u32,
    max: u32,
    min: u32,
    /// 1 once `TpReleasePool` closed it.
    closing: u32,
    _pad0: u32,
    /// The workers' stacks (`TpSetPoolStackInformation`).
    stack_reserve: u64,
    stack_commit: u64,
    /// Spent nodes kept for reuse (D324), linked through `Node::next`, and
    /// how many; under `lock`.
    free: u64,
    free_count: u32,
    /// 1 while an idle worker polls the queue before it sleeps (D324).
    lingering: u32,
}

nt_types::assert_layout!(Pool, size = 88, no_padding, {
    lock: 0,
    cv: 8,
    head: 16,
    tail: 24,
    threads: 32,
    idle: 36,
    max: 40,
    min: 44,
    closing: 48,
    _pad0: 52,
    stack_reserve: 56,
    stack_commit: 64,
    free: 72,
    free_count: 80,
    lingering: 84,
});

/// A queued callback: a process-heap block on its pool's queue or free
/// list (D324).
#[repr(C)]
struct Node {
    next: u64,
    object: u64,
    /// The wait result, for wait callbacks; the `ApcContext` of an I/O
    /// callback.
    arg: u64,
    /// An I/O callback's status and information.
    status: u64,
    information: u64,
}

nt_types::assert_layout!(Node, size = 40, no_padding, {
    next: 0,
    object: 8,
    arg: 16,
    status: 24,
    information: 32,
});

/// A cleanup group: its SRW lock and its first member (linked through
/// `TpObject::group_next`). Its address is the `PTP_CLEANUP_GROUP`.
#[repr(C)]
struct CleanupGroup {
    lock: u64,
    head: u64,
}

nt_types::assert_layout!(CleanupGroup, size = 16, no_padding, {
    lock: 0,
    head: 8,
});

/// A callback instance (`PTP_CALLBACK_INSTANCE`), on the worker's stack:
/// the callback gets its address and sets the actions to take when it
/// returns through the `TpCallback*` functions, so it is reached through
/// field projections only (D688 rule 1).
#[repr(C)]
struct CallbackInstance {
    event: u64,
    semaphore: u64,
    semaphore_count: u64,
    mutex: u64,
    critical_section: u64,
    object: u64,
    disassociated: u64,
    dll: u64,
}

nt_types::assert_layout!(CallbackInstance, size = 64, no_padding, {
    event: 0,
    semaphore: 8,
    semaphore_count: 16,
    mutex: 24,
    critical_section: 32,
    object: 40,
    disassociated: 48,
    dll: 56,
});

/// A wait thread's block: its SRW lock, wake event, the next wait thread,
/// and its slots (the armed wait objects). A process-heap block a program
/// can see in a heap walk, kept for the rest of the process.
#[repr(C)]
struct Waiter {
    lock: u64,
    wake: u64,
    next: u64,
    slots: [u64; waiter::COUNT],
}

nt_types::assert_layout!(Waiter, size = 528, no_padding, {
    lock: 0,
    wake: 8,
    next: 16,
    slots: 24,
});

// The structs against today's constants (the step 7 audit's §D unit 10;
// the constants go in part B).
const _: () = {
    use core::mem::{offset_of, size_of};
    use guest_common::pool::TpObject;
    use nt_types::abi::{TpCallbackEnvironV3, TpPoolStackInformation};

    assert!(size_of::<Pool>() as u64 == pl::SIZE);
    assert!(offset_of!(Pool, lock) as u64 == pl::LOCK);
    assert!(offset_of!(Pool, cv) as u64 == pl::CV);
    assert!(offset_of!(Pool, head) as u64 == pl::HEAD);
    assert!(offset_of!(Pool, tail) as u64 == pl::TAIL);
    assert!(offset_of!(Pool, threads) as u64 == pl::THREADS);
    assert!(offset_of!(Pool, idle) as u64 == pl::IDLE);
    assert!(offset_of!(Pool, max) as u64 == pl::MAX);
    assert!(offset_of!(Pool, min) as u64 == pl::MIN);
    assert!(offset_of!(Pool, closing) as u64 == pl::CLOSING);
    assert!(offset_of!(Pool, stack_reserve) as u64 == pl::STACK_RESERVE);
    assert!(offset_of!(Pool, stack_commit) as u64 == pl::STACK_COMMIT);
    assert!(offset_of!(Pool, free) as u64 == pl::FREE);
    assert!(offset_of!(Pool, free_count) as u64 == pl::FREE_COUNT);
    assert!(offset_of!(Pool, lingering) as u64 == pl::LINGERING);

    assert!(size_of::<Node>() as u64 == node::SIZE);
    assert!(offset_of!(Node, next) as u64 == node::NEXT);
    assert!(offset_of!(Node, object) as u64 == node::OBJECT);
    assert!(offset_of!(Node, arg) as u64 == node::ARG);
    assert!(offset_of!(Node, status) as u64 == node::STATUS);
    assert!(offset_of!(Node, information) as u64 == node::INFORMATION);

    assert!(size_of::<TpObject>() as u64 == obj::SIZE);
    assert!(offset_of!(TpObject, kind) as u64 == obj::KIND);
    assert!(offset_of!(TpObject, callback) as u64 == obj::CALLBACK);
    assert!(offset_of!(TpObject, context) as u64 == obj::CONTEXT);
    assert!(offset_of!(TpObject, pool) as u64 == obj::POOL);
    assert!(offset_of!(TpObject, pending) as u64 == obj::PENDING);
    assert!(offset_of!(TpObject, refs) as u64 == obj::REFS);
    assert!(offset_of!(TpObject, group) as u64 == obj::GROUP);
    assert!(offset_of!(TpObject, group_next) as u64 == obj::GROUP_NEXT);
    assert!(offset_of!(TpObject, cancel_callback) as u64 == obj::CANCEL_CALLBACK);
    assert!(offset_of!(TpObject, finalize) as u64 == obj::FINALIZE);
    assert!(offset_of!(TpObject, due) as u64 == obj::DUE);
    assert!(offset_of!(TpObject, period) as u64 == obj::PERIOD);
    assert!(offset_of!(TpObject, set) as u64 == obj::SET);
    assert!(offset_of!(TpObject, timer_next) as u64 == obj::TIMER_NEXT);
    assert!(offset_of!(TpObject, waiter) as u64 == obj::WAITER);
    assert!(offset_of!(TpObject, slot) as u64 == obj::SLOT);
    assert!(offset_of!(TpObject, handle) as u64 == obj::HANDLE);
    assert!(offset_of!(TpObject, deadline) as u64 == obj::DEADLINE);
    assert!(offset_of!(TpObject, reported) as u64 == obj::REPORTED);
    assert!(offset_of!(TpObject, io_started) as u64 == obj::IO_STARTED);
    assert!(offset_of!(TpObject, io_discarded) as u64 == obj::IO_DISCARDED);
    assert!(offset_of!(TpObject, io_lock) as u64 == obj::IO_LOCK);
    assert!(offset_of!(TpObject, win32_callback) as u64 == obj::WIN32_CALLBACK);
    assert!(offset_of!(TpObject, actctx) as u64 == obj::ACTCTX);

    assert!(size_of::<CleanupGroup>() as u64 == group::SIZE);
    assert!(offset_of!(CleanupGroup, lock) as u64 == group::LOCK);
    assert!(offset_of!(CleanupGroup, head) as u64 == group::HEAD);

    assert!(size_of::<CallbackInstance>() == 8 * inst::WORDS);
    assert!(offset_of!(CallbackInstance, event) as u64 == inst::EVENT);
    assert!(offset_of!(CallbackInstance, semaphore) as u64 == inst::SEMAPHORE);
    assert!(offset_of!(CallbackInstance, semaphore_count) as u64 == inst::SEMAPHORE_COUNT);
    assert!(offset_of!(CallbackInstance, mutex) as u64 == inst::MUTEX);
    assert!(offset_of!(CallbackInstance, critical_section) as u64 == inst::CRITICAL_SECTION);
    assert!(offset_of!(CallbackInstance, object) as u64 == inst::OBJECT);
    assert!(offset_of!(CallbackInstance, disassociated) as u64 == inst::DISASSOCIATED);
    assert!(offset_of!(CallbackInstance, dll) as u64 == inst::DLL);

    assert!(offset_of!(TpCallbackEnvironV3, pool) as u64 == env::POOL);
    assert!(offset_of!(TpCallbackEnvironV3, cleanup_group) as u64 == env::CLEANUP_GROUP);
    assert!(offset_of!(TpCallbackEnvironV3, cleanup_group_cancel_callback) as u64 == env::CANCEL_CALLBACK);
    assert!(offset_of!(TpCallbackEnvironV3, finalization_callback) as u64 == env::FINALIZATION);

    // `TpSetPoolStackInformation` and `TpQueryPoolStackInformation`'s
    // `info` and `info + 8`.
    assert!(offset_of!(TpPoolStackInformation, stack_reserve) == 0);
    assert!(offset_of!(TpPoolStackInformation, stack_commit) == 8);

    assert!(size_of::<Waiter>() as u64 == waiter::SIZE);
    assert!(offset_of!(Waiter, lock) as u64 == waiter::LOCK);
    assert!(offset_of!(Waiter, wake) as u64 == waiter::WAKE);
    assert!(offset_of!(Waiter, next) as u64 == waiter::NEXT);
    assert!(offset_of!(Waiter, slots) as u64 == waiter::SLOTS);
};

const WORK: u32 = 1;
const TIMER: u32 = 2;
const WAIT: u32 = 3;
const SIMPLE: u32 = 4;
const IO: u32 = 5;

const _: () = assert!(obj::WIN32_CALLBACK == guest_common::pool::TP_IO_WIN32_CALLBACK);

/// Windows' default maximum.
const DEFAULT_MAX: u32 = 500;

const WAIT_TIMEOUT: u64 = 258;
const NO_DEADLINE: u64 = u64::MAX;

/// Take back a pool, node, callback object or cleanup group this module
/// handed out with `into_raw` (to the program or to a list), and free it.
fn free(p: u64) {
    drop(HeapBlock::from_raw(p));
}

fn now() -> u64 {
    crate::time::RtlGetSystemTimePrecise()
}

/// Start a thread of the pool machinery at `start(param)`.
fn spawn(start: extern "system" fn(u64) -> u32, param: u64, reserve: u64, commit: u64) -> bool {
    let mut h = 0u64;
    let s = crate::thread::RtlCreateUserThread(
        Handle::CURRENT_PROCESS.0,
        0,
        0,
        0,
        reserve,
        commit,
        start as *const () as u64,
        param,
        addr_of(&mut h),
        0,
    );
    if s != 0 {
        return false;
    }
    stubs::NtClose(h);
    true
}

// ------------------------------------------------------------ pools

static DEFAULT_POOL: AtomicU64 = AtomicU64::new(0);

/// A new pool, the program's (or the default's) until `free_pool`.
fn new_pool() -> Option<HeapBlock> {
    let p = HeapBlock::new_zeroed(pl::SIZE)?;
    store_u32(p.addr() + pl::MAX, DEFAULT_MAX);
    Some(p)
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
        Ok(_) => n.into_raw(),
        Err(other) => other,
    }
}

/// The pool an environment names.
fn env_pool(e: u64) -> u64 {
    let p = if e != 0 { read_u64(e + env::POOL) } else { 0 };
    if p != 0 { p } else { default_pool() }
}

/// Count one more worker if none is idle and the pool allows it. Under the
/// pool's lock; the thread itself starts after it.
fn want_worker(p: u64) -> bool {
    let threads = load_u32(p + pl::THREADS);
    let idle = load_u32(p + pl::IDLE) + load_u32(p + pl::LINGERING);
    if idle == 0 && threads < load_u32(p + pl::MAX) {
        store_u32(p + pl::THREADS, threads + 1);
        return true;
    }
    false
}

fn start_worker(p: u64) -> bool {
    if spawn(worker, p, read_u64(p + pl::STACK_RESERVE), read_u64(p + pl::STACK_COMMIT)) {
        true
    } else {
        lock(p + pl::LOCK);
        store_u32(p + pl::THREADS, load_u32(p + pl::THREADS) - 1);
        unlock(p + pl::LOCK);
        false
    }
}

/// How long an idle worker polls its pool's queue before it sleeps, in
/// performance-counter units (100 ns), measured rather than counted in
/// spins, whose length differs from processor to processor (D424).
const LINGER_TICKS: u64 = 5_000;

/// A worker thread: run queued callbacks until the pool closes. Its spent
/// node goes back to the pool's free list the next time it holds the lock.
extern "system" fn worker(p: u64) -> u32 {
    let mut spent = 0u64;
    // Whether this worker's poll of the empty queue has run out since its
    // last callback: then it sleeps (D424). Before, it polled again at
    // once, and so never slept: an idle pool kept one processor busy for
    // good.
    let mut lingered = false;
    loop {
        lock(p + pl::LOCK);
        if spent != 0 {
            keep_node(p, spent);
        }
        while read_u64(p + pl::HEAD) == 0 && load_u32(p + pl::CLOSING) == 0 {
            // One idle worker at a time polls the queue for a moment before
            // it sleeps (D324): work posted meanwhile needs no wake-up. The
            // others sleep at once, so pollers never crowd the lock.
            if !lingered && load_u32(p + pl::LINGERING) == 0 {
                store_u32(p + pl::LINGERING, 1);
                unlock(p + pl::LOCK);
                let start = crate::time::performance_counter();
                let mut n = 0u32;
                while load_u64(p + pl::HEAD) == 0 && load_u32(p + pl::CLOSING) == 0 {
                    core::hint::spin_loop();
                    n += 1;
                    if n.is_multiple_of(32) && crate::time::performance_counter().wrapping_sub(start) >= LINGER_TICKS {
                        // Only a poll that saw no work counts: one that saw
                        // work another worker then took may poll again.
                        lingered = true;
                        break;
                    }
                }
                lock(p + pl::LOCK);
                store_u32(p + pl::LINGERING, 0);
                continue;
            }
            store_u32(p + pl::IDLE, load_u32(p + pl::IDLE) + 1);
            crate::sync::RtlSleepConditionVariableSRW(p + pl::CV, p + pl::LOCK, 0, 0);
            store_u32(p + pl::IDLE, load_u32(p + pl::IDLE) - 1);
        }
        let n = read_u64(p + pl::HEAD);
        if n == 0 {
            // Closing, nothing left: the last worker frees the pool.
            let left = load_u32(p + pl::THREADS) - 1;
            store_u32(p + pl::THREADS, left);
            unlock(p + pl::LOCK);
            if left == 0 {
                free_pool(p);
            }
            return 0;
        }
        let next = read_u64(n + node::NEXT);
        write_u64(p + pl::HEAD, next);
        if next == 0 {
            write_u64(p + pl::TAIL, 0);
        }
        unlock(p + pl::LOCK);
        run(read_u64(n + node::OBJECT), n);
        spent = n;
        lingered = false;
    }
}

/// Most spent nodes a pool keeps.
const FREE_MAX: u32 = 256;

/// Put spent node `n` on `p`'s free list, or free it past [`FREE_MAX`].
/// Under the pool's lock.
fn keep_node(p: u64, n: u64) {
    let count = load_u32(p + pl::FREE_COUNT);
    if count >= FREE_MAX {
        free(n);
        return;
    }
    write_u64(n + node::NEXT, read_u64(p + pl::FREE));
    write_u64(p + pl::FREE, n);
    store_u32(p + pl::FREE_COUNT, count + 1);
}

/// Free pool `p` and the nodes it kept.
fn free_pool(p: u64) {
    let mut n = read_u64(p + pl::FREE);
    while n != 0 {
        let next = read_u64(n + node::NEXT);
        free(n);
        n = next;
    }
    free(p);
}

/// Queue a callback of object `o` (with `arg`, a wait result). False if
/// out of memory.
fn submit(o: u64, arg: u64) -> bool {
    fetch_add_u64(o + obj::PENDING, 1);
    fetch_add_u64(o + obj::REFS, 1);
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
fn enqueue(o: u64, arg: u64, status: u64, information: u64) -> bool {
    let p = read_u64(o + obj::POOL);
    lock(p + pl::LOCK);
    let mut n = read_u64(p + pl::FREE);
    if n != 0 {
        write_u64(p + pl::FREE, read_u64(n + node::NEXT));
        store_u32(p + pl::FREE_COUNT, load_u32(p + pl::FREE_COUNT) - 1);
    } else {
        unlock(p + pl::LOCK);
        // The queue's, then the free list's, until `keep_node` or
        // `free_pool` frees it.
        let Some(fresh) = HeapBlock::new_zeroed(node::SIZE) else { return false };
        n = fresh.into_raw();
        lock(p + pl::LOCK);
    }
    write_u64(n + node::NEXT, 0);
    write_u64(n + node::OBJECT, o);
    write_u64(n + node::ARG, arg);
    write_u64(n + node::STATUS, status);
    write_u64(n + node::INFORMATION, information);
    let tail = read_u64(p + pl::TAIL);
    if tail == 0 {
        write_u64(p + pl::HEAD, n);
    } else {
        write_u64(tail + node::NEXT, n);
    }
    write_u64(p + pl::TAIL, n);
    let start = want_worker(p);
    // Only an idle worker sleeps on the variable (D324); busy ones come
    // back to the queue by themselves, and a polling one sees the work.
    if load_u32(p + pl::IDLE) != 0 && load_u32(p + pl::LINGERING) == 0 {
        crate::sync::RtlWakeConditionVariable(p + pl::CV);
    }
    unlock(p + pl::LOCK);
    if start {
        start_worker(p);
    }
    true
}

/// Drop the queued callbacks of `o`; how many there were.
fn cancel_queued(o: u64) -> u64 {
    let p = read_u64(o + obj::POOL);
    lock(p + pl::LOCK);
    let (mut prev, mut n) = (0u64, read_u64(p + pl::HEAD));
    let mut dropped = 0u64;
    while n != 0 {
        let next = read_u64(n + node::NEXT);
        if read_u64(n + node::OBJECT) == o {
            if prev == 0 {
                write_u64(p + pl::HEAD, next);
            } else {
                write_u64(prev + node::NEXT, next);
            }
            if read_u64(p + pl::TAIL) == n {
                write_u64(p + pl::TAIL, prev);
            }
            keep_node(p, n);
            dropped += 1;
        } else {
            prev = n;
        }
        n = next;
    }
    unlock(p + pl::LOCK);
    for _ in 0..dropped {
        done_pending(o);
        release(o);
    }
    dropped
}

/// One of `o`'s callbacks has finished (or will not run).
fn done_pending(o: u64) {
    if fetch_add_u64(o + obj::PENDING, u64::MAX) == 1 {
        RtlWakeAddressAll(o + obj::PENDING);
    }
}

/// Wait until `o` has no callback queued or running.
fn wait_idle(o: u64) {
    loop {
        let mut v = load_u64(o + obj::PENDING);
        if v == 0 {
            return;
        }
        RtlWaitOnAddress(o + obj::PENDING, addr_of(&mut v), 8, 0);
    }
}

/// Drop a reference to `o`; the last frees it.
fn release(o: u64) {
    if fetch_add_u64(o + obj::REFS, u64::MAX) == 1 {
        crate::actctx::RtlReleaseActivationContext(read_u64(o + obj::ACTCTX));
        free(o);
    }
}

/// Run one callback of `o` (its queued node `n`), then the instance's
/// actions.
fn run(o: u64, n: u64) {
    let mut instance = [0u64; inst::WORDS];
    let i = addr_of(&mut instance);
    write_u64(i + inst::OBJECT, o);
    let (cb, ctx) = (read_u64(o + obj::CALLBACK), read_u64(o + obj::CONTEXT));
    let arg = read_u64(n + node::ARG);
    let actctx = read_u64(o + obj::ACTCTX);
    let activation = if actctx != 0 { crate::actctx::PoolActivation::push(actctx) } else { None };
    match load_u32(o + obj::KIND) {
        SIMPLE => {
            call2(cb, i, ctx);
        }
        WAIT => {
            call4(cb, i, ctx, o, arg);
        }
        IO => {
            // `PTP_IO_CALLBACK(Instance, Context, ApcContext, IoStatusBlock, Io)`
            // with the block on this stack (D268).
            let mut iosb = [read_u64(n + node::STATUS), read_u64(n + node::INFORMATION)];
            call5(cb, i, ctx, arg, addr_of(&mut iosb), o);
        }
        _ => {
            call3(cb, i, ctx, o);
        }
    }
    // The environment's finalization callback follows every callback run
    // (the oracle).
    let fin = read_u64(o + obj::FINALIZE);
    if fin != 0 {
        call2(fin, i, ctx);
    }
    // Popped by cookie, the result ignored (`PoolActivation`).
    drop(activation);
    let e = read_u64(i + inst::EVENT);
    if e != 0 {
        stubs::NtSetEvent(e, 0);
    }
    let s = read_u64(i + inst::SEMAPHORE);
    if s != 0 {
        stubs::NtReleaseSemaphore(s, read_u64(i + inst::SEMAPHORE_COUNT) as i32, 0);
    }
    let m = read_u64(i + inst::MUTEX);
    if m != 0 {
        stubs::NtReleaseMutant(m, 0);
    }
    let cs = read_u64(i + inst::CRITICAL_SECTION);
    if cs != 0 {
        crate::critsec::RtlLeaveCriticalSection(cs);
    }
    let dll = read_u64(i + inst::DLL);
    if dll != 0 {
        stubs::LdrUnloadDll(dll);
    }
    if read_u64(i + inst::DISASSOCIATED) == 0 {
        done_pending(o);
    }
    if load_u32(o + obj::KIND) == SIMPLE {
        // A simple callback is its own creator: it goes after one run.
        leave_group(o);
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
    let p = env_pool(e);
    if p == 0 {
        return NtStatus::NO_MEMORY.to_raw();
    }
    let Some(object) = HeapBlock::new_zeroed(obj::SIZE) else { return NtStatus::NO_MEMORY.to_raw() };
    // The creator's reference, until `release` drops the last.
    let o = object.into_raw();
    store_u32(o + obj::KIND, kind);
    write_u64(o + obj::CALLBACK, callback);
    write_u64(o + obj::CONTEXT, context);
    write_u64(o + obj::POOL, p);
    store_u64(o + obj::REFS, 1);
    let mut actctx = 0u64;
    crate::actctx::RtlGetActiveActivationContext(addr_of(&mut actctx));
    write_u64(o + obj::ACTCTX, actctx);
    if e != 0 {
        write_u64(o + obj::FINALIZE, read_u64(e + env::FINALIZATION));
        let g = read_u64(e + env::CLEANUP_GROUP);
        if g != 0 {
            write_u64(o + obj::CANCEL_CALLBACK, read_u64(e + env::CANCEL_CALLBACK));
            write_u64(o + obj::GROUP, g);
            lock(g + group::LOCK);
            write_u64(o + obj::GROUP_NEXT, read_u64(g + group::HEAD));
            write_u64(g + group::HEAD, o);
            unlock(g + group::LOCK);
        }
    }
    write_u64(out, o);
    NtStatus::SUCCESS.to_raw()
}

/// Remove `o` from its cleanup group, if it is in one.
fn leave_group(o: u64) {
    let g = read_u64(o + obj::GROUP);
    if g == 0 {
        return;
    }
    lock(g + group::LOCK);
    let mut at = g + group::HEAD;
    while read_u64(at) != 0 {
        if read_u64(at) == o {
            write_u64(at, read_u64(o + obj::GROUP_NEXT));
            break;
        }
        at = read_u64(at) + obj::GROUP_NEXT;
    }
    write_u64(o + obj::GROUP, 0);
    unlock(g + group::LOCK);
}

/// Stop whatever would queue new callbacks of `o`: its timer or wait.
fn disarm(o: u64) {
    match load_u32(o + obj::KIND) {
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
    disarm(o);
    leave_group(o);
    release(o);
}

/// `TpWaitFor*`.
fn wait_callbacks(o: u64, cancel: u32) {
    if o == 0 {
        return;
    }
    if cancel != 0 {
        disarm(o);
        discard_started(o);
        cancel_queued(o);
    }
    wait_idle(o);
}

/// `NTSTATUS TpAllocPool(PTP_POOL *PoolReturn, PVOID Reserved)`
#[unsafe(no_mangle)]
pub extern "system" fn TpAllocPool(out: u64, _reserved: u64) -> u32 {
    if out == 0 {
        return NtStatus::INVALID_PARAMETER.to_raw();
    }
    let Some(p) = new_pool() else { return NtStatus::NO_MEMORY.to_raw() };
    // The program's, for `TpReleasePool`.
    write_u64(out, p.into_raw());
    NtStatus::SUCCESS.to_raw()
}

/// `VOID TpReleasePool(PTP_POOL Pool)`: the workers end once the queue is
/// empty; the last frees the pool.
#[unsafe(no_mangle)]
pub extern "system" fn TpReleasePool(p: u64) {
    if p == 0 || p == DEFAULT_POOL.load(Ordering::Acquire) {
        return;
    }
    lock(p + pl::LOCK);
    store_u32(p + pl::CLOSING, 1);
    let none = load_u32(p + pl::THREADS) == 0;
    crate::sync::RtlWakeAllConditionVariable(p + pl::CV);
    unlock(p + pl::LOCK);
    if none {
        free_pool(p);
    }
}

/// `VOID TpSetPoolMaxThreads(PTP_POOL Pool, LONG MaxThreads)`
#[unsafe(no_mangle)]
pub extern "system" fn TpSetPoolMaxThreads(p: u64, max: u32) {
    if p != 0 {
        store_u32(p + pl::MAX, max.max(1));
    }
}

/// `NTSTATUS TpSetPoolMinThreads(PTP_POOL Pool, LONG MinThreads)`: starts
/// workers up to the minimum.
#[unsafe(no_mangle)]
pub extern "system" fn TpSetPoolMinThreads(p: u64, min: u32) -> u32 {
    if p == 0 {
        return NtStatus::INVALID_PARAMETER.to_raw();
    }
    store_u32(p + pl::MIN, min);
    loop {
        lock(p + pl::LOCK);
        let threads = load_u32(p + pl::THREADS);
        let more = threads < min;
        if more {
            store_u32(p + pl::THREADS, threads + 1);
        }
        unlock(p + pl::LOCK);
        if !more {
            return NtStatus::SUCCESS.to_raw();
        }
        if !start_worker(p) {
            return NtStatus::INSUFFICIENT_RESOURCES.to_raw();
        }
    }
}

/// `NTSTATUS TpSetPoolStackInformation(PTP_POOL Pool, PTP_POOL_STACK_INFORMATION Info)`
#[unsafe(no_mangle)]
pub extern "system" fn TpSetPoolStackInformation(p: u64, info: u64) -> u32 {
    if p == 0 || info == 0 {
        return NtStatus::INVALID_PARAMETER.to_raw();
    }
    write_u64(p + pl::STACK_RESERVE, read_u64(info));
    write_u64(p + pl::STACK_COMMIT, read_u64(info + 8));
    NtStatus::SUCCESS.to_raw()
}

/// `NTSTATUS TpQueryPoolStackInformation(PTP_POOL Pool, PTP_POOL_STACK_INFORMATION Info)`
#[unsafe(no_mangle)]
pub extern "system" fn TpQueryPoolStackInformation(p: u64, info: u64) -> u32 {
    if p == 0 || info == 0 {
        return NtStatus::INVALID_PARAMETER.to_raw();
    }
    write_u64(info, read_u64(p + pl::STACK_RESERVE));
    write_u64(info + 8, read_u64(p + pl::STACK_COMMIT));
    NtStatus::SUCCESS.to_raw()
}

// ------------------------------------------------------------ work

/// `NTSTATUS TpAllocWork(PTP_WORK *WorkReturn, PTP_WORK_CALLBACK Callback, PVOID Context,
/// PTP_CALLBACK_ENVIRON CallbackEnviron)`
#[unsafe(no_mangle)]
pub extern "system" fn TpAllocWork(out: u64, callback: u64, context: u64, e: u64) -> u32 {
    new_object(out, WORK, callback, context, e)
}

/// `VOID TpPostWork(PTP_WORK Work)`
#[unsafe(no_mangle)]
pub extern "system" fn TpPostWork(w: u64) {
    if w != 0 {
        submit(w, 0);
    }
}

/// `VOID TpWaitForWork(PTP_WORK Work, LOGICAL CancelPendingCallbacks)`
#[unsafe(no_mangle)]
pub extern "system" fn TpWaitForWork(w: u64, cancel: u32) {
    wait_callbacks(w, cancel)
}

/// `VOID TpReleaseWork(PTP_WORK Work)`
#[unsafe(no_mangle)]
pub extern "system" fn TpReleaseWork(w: u64) {
    close(w)
}

/// `NTSTATUS TpSimpleTryPost(PTP_SIMPLE_CALLBACK Callback, PVOID Context,
/// PTP_CALLBACK_ENVIRON CallbackEnviron)`
#[unsafe(no_mangle)]
pub extern "system" fn TpSimpleTryPost(callback: u64, context: u64, e: u64) -> u32 {
    let mut o = 0u64;
    let s = new_object(addr_of(&mut o), SIMPLE, callback, context, e);
    if s != 0 {
        return s;
    }
    if !submit(o, 0) {
        close(o);
        return NtStatus::NO_MEMORY.to_raw();
    }
    NtStatus::SUCCESS.to_raw()
}

// ------------------------------------------------------------ callback instances

/// `VOID TpCallbackSetEventOnCompletion(PTP_CALLBACK_INSTANCE Instance, HANDLE Event)`
#[unsafe(no_mangle)]
pub extern "system" fn TpCallbackSetEventOnCompletion(i: u64, event: u64) {
    write_u64(i + inst::EVENT, event);
}

/// `VOID TpCallbackReleaseSemaphoreOnCompletion(PTP_CALLBACK_INSTANCE Instance,
/// HANDLE Semaphore, LONG ReleaseCount)`
#[unsafe(no_mangle)]
pub extern "system" fn TpCallbackReleaseSemaphoreOnCompletion(i: u64, sem: u64, count: u32) {
    write_u64(i + inst::SEMAPHORE, sem);
    write_u64(i + inst::SEMAPHORE_COUNT, count as u64);
}

/// `VOID TpCallbackReleaseMutexOnCompletion(PTP_CALLBACK_INSTANCE Instance, HANDLE Mutex)`
#[unsafe(no_mangle)]
pub extern "system" fn TpCallbackReleaseMutexOnCompletion(i: u64, mutex: u64) {
    write_u64(i + inst::MUTEX, mutex);
}

/// `VOID TpCallbackLeaveCriticalSectionOnCompletion(PTP_CALLBACK_INSTANCE Instance,
/// PRTL_CRITICAL_SECTION CriticalSection)`
#[unsafe(no_mangle)]
pub extern "system" fn TpCallbackLeaveCriticalSectionOnCompletion(i: u64, cs: u64) {
    write_u64(i + inst::CRITICAL_SECTION, cs);
}

/// `VOID TpCallbackUnloadDllOnCompletion(PTP_CALLBACK_INSTANCE Instance, PVOID DllHandle)`
#[unsafe(no_mangle)]
pub extern "system" fn TpCallbackUnloadDllOnCompletion(i: u64, dll: u64) {
    write_u64(i + inst::DLL, dll);
}

/// `NTSTATUS TpCallbackMayRunLong(PTP_CALLBACK_INSTANCE Instance)`: another worker
/// can always start (up to the pool's maximum), so this succeeds unless the
/// pool is at it.
#[unsafe(no_mangle)]
pub extern "system" fn TpCallbackMayRunLong(i: u64) -> u32 {
    let p = read_u64(read_u64(i + inst::OBJECT) + obj::POOL);
    lock(p + pl::LOCK);
    let room = load_u32(p + pl::THREADS) < load_u32(p + pl::MAX) || load_u32(p + pl::IDLE) > 0;
    unlock(p + pl::LOCK);
    if room { NtStatus::SUCCESS.to_raw() } else { NtStatus::TOO_MANY_THREADS.to_raw() }
}

/// `VOID TpDisassociateCallback(PTP_CALLBACK_INSTANCE Instance)`: the callback no longer
/// counts for `TpWaitFor*`.
#[unsafe(no_mangle)]
pub extern "system" fn TpDisassociateCallback(i: u64) {
    if read_u64(i + inst::DISASSOCIATED) == 0 {
        write_u64(i + inst::DISASSOCIATED, 1);
        done_pending(read_u64(i + inst::OBJECT));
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
fn unlist(t: u64) {
    let mut at = TIMERS.as_ptr() as u64;
    while read_u64(at) != 0 {
        if read_u64(at) == t {
            write_u64(at, read_u64(t + obj::TIMER_NEXT));
            break;
        }
        at = read_u64(at) + obj::TIMER_NEXT;
    }
}

/// Set (due time in system time) or cancel timer `t`. Returns whether it
/// was set.
fn set_timer(t: u64, due: Option<u64>, period: u32) -> bool {
    lock(timers_lock());
    let was = load_u32(t + obj::SET) != 0;
    if was {
        unlist(t);
        store_u32(t + obj::SET, 0);
        release(t);
    }
    store_u32(t + obj::REPORTED, due.is_some() as u32);
    if let Some(d) = due {
        write_u64(t + obj::DUE, d);
        store_u32(t + obj::PERIOD, period);
        store_u32(t + obj::SET, 1);
        fetch_add_u64(t + obj::REFS, 1);
        write_u64(t + obj::TIMER_NEXT, TIMERS.load(Ordering::Relaxed));
        TIMERS.store(t, Ordering::Relaxed);
    }
    TIMERS_CHANGED.fetch_add(1, Ordering::AcqRel);
    unlock(timers_lock());
    RtlWakeAddressAll(TIMERS_CHANGED.as_ptr() as u64);
    if due.is_some()
        && TIMER_THREAD.compare_exchange(0, 1, Ordering::AcqRel, Ordering::Relaxed).is_ok()
        && !spawn(timer_thread, 0, 0, 0)
    {
        TIMER_THREAD.store(0, Ordering::Release);
    }
    was
}

/// The timer thread: queue each timer's callback when it is due.
extern "system" fn timer_thread(_: u64) -> u32 {
    loop {
        lock(timers_lock());
        let t_now = now();
        let mut next = NO_DEADLINE;
        let mut t = TIMERS.load(Ordering::Relaxed);
        while t != 0 {
            let after = read_u64(t + obj::TIMER_NEXT);
            let due = read_u64(t + obj::DUE);
            if due <= t_now {
                submit(t, 0);
                let period = load_u32(t + obj::PERIOD);
                if period == 0 {
                    unlist(t);
                    store_u32(t + obj::SET, 0);
                    release(t);
                } else {
                    // One callback per expiry (D254, as D253 for NT timers):
                    // overdue by several periods, the next due time is the
                    // first period boundary after now, not now.
                    let p = period as u64 * 10_000;
                    let d = t_now.saturating_add(p - (t_now - due) % p);
                    write_u64(t + obj::DUE, d);
                    next = next.min(d);
                }
            } else {
                next = next.min(due);
            }
            t = after;
        }
        let mut seen = TIMERS_CHANGED.load(Ordering::Acquire);
        unlock(timers_lock());
        sleep_until(TIMERS_CHANGED.as_ptr() as u64, &mut seen, next);
    }
}

/// Sleep while the counter at `word` is `*seen`, until `deadline` (system
/// time) at the latest.
fn sleep_until(word: u64, seen: &mut u64, deadline: u64) {
    if deadline == NO_DEADLINE {
        RtlWaitOnAddress(word, addr_of(seen), 8, 0);
        return;
    }
    let left = deadline.saturating_sub(now());
    if left == 0 {
        return;
    }
    let mut li = -(left.min(i64::MAX as u64) as i64);
    RtlWaitOnAddress(word, addr_of(seen), 8, addr_of(&mut li));
}

/// A `LARGE_INTEGER*` due time as system time: negative is relative.
fn due_time(at: u64) -> u64 {
    let v = read_u64(at) as i64;
    if v < 0 { now().saturating_add(v.unsigned_abs()) } else { v as u64 }
}

/// `NTSTATUS TpAllocTimer(PTP_TIMER *Timer, PTP_TIMER_CALLBACK Callback, PVOID Context,
/// PTP_CALLBACK_ENVIRON CallbackEnviron)`
#[unsafe(no_mangle)]
pub extern "system" fn TpAllocTimer(out: u64, callback: u64, context: u64, e: u64) -> u32 {
    new_object(out, TIMER, callback, context, e)
}

/// `LOGICAL TpSetTimerEx(PTP_TIMER Timer, PLARGE_INTEGER DueTime, LONG Period, LONG WindowLength)`:
/// whether the timer was set before. NULL cancels it.
#[unsafe(no_mangle)]
pub extern "system" fn TpSetTimerEx(t: u64, due: u64, period: u32, _window: u32) -> u32 {
    let d = (due != 0).then(|| due_time(due));
    set_timer(t, d, period) as u32
}

/// `VOID TpSetTimer(PTP_TIMER Timer, PLARGE_INTEGER DueTime, LONG Period, LONG WindowLength)`
#[unsafe(no_mangle)]
pub extern "system" fn TpSetTimer(t: u64, due: u64, period: u32, window: u32) {
    TpSetTimerEx(t, due, period, window);
}

/// `LOGICAL TpIsTimerSet(PTP_TIMER Timer)`
#[unsafe(no_mangle)]
pub extern "system" fn TpIsTimerSet(t: u64) -> u32 {
    load_u32(t + obj::REPORTED)
}

/// `VOID TpWaitForTimer(PTP_TIMER Timer, LOGICAL CancelPendingCallbacks)`
#[unsafe(no_mangle)]
pub extern "system" fn TpWaitForTimer(t: u64, cancel: u32) {
    wait_callbacks(t, cancel)
}

/// `VOID TpReleaseTimer(PTP_TIMER Timer)`
#[unsafe(no_mangle)]
pub extern "system" fn TpReleaseTimer(t: u64) {
    close(t)
}

// ------------------------------------------------------------ waits

/// The wait threads, as a list, and the lock over arming.
static WAITERS: AtomicU64 = AtomicU64::new(0);
static WAITERS_LOCK: AtomicU64 = AtomicU64::new(0);

fn waiters_lock() -> u64 {
    WAITERS_LOCK.as_ptr() as u64
}

/// A wait thread with a free slot, started if none has one; the thread
/// and the slot, with the thread's lock held.
fn free_slot() -> Option<(u64, u64)> {
    lock(waiters_lock());
    let mut w = WAITERS.load(Ordering::Acquire);
    while w != 0 {
        lock(w + waiter::LOCK);
        if let Some(i) = (0..waiter::COUNT as u64).find(|&i| read_u64(w + waiter::SLOTS + 8 * i) == 0) {
            unlock(waiters_lock());
            return Some((w, i));
        }
        unlock(w + waiter::LOCK);
        w = read_u64(w + waiter::NEXT);
    }
    let Some(waiter) = HeapBlock::new_zeroed(waiter::SIZE) else {
        unlock(waiters_lock());
        return None;
    };
    let mut wake = 0u64;
    if stubs::NtCreateEvent(addr_of(&mut wake), nt_types::sync::event::ALL_ACCESS, 0, 1, 0) != 0 {
        unlock(waiters_lock());
        return None;
    }
    let w = waiter.addr();
    write_u64(w + waiter::WAKE, wake);
    if !spawn(wait_thread, w, 0, 0) {
        stubs::NtClose(wake);
        unlock(waiters_lock());
        return None;
    }
    // Its thread's and the waiter list's for the rest of the process.
    let _ = waiter.into_raw();
    write_u64(w + waiter::NEXT, WAITERS.load(Ordering::Acquire));
    WAITERS.store(w, Ordering::Release);
    lock(w + waiter::LOCK);
    unlock(waiters_lock());
    Some((w, 0))
}

/// Disarm wait `o` if it is armed. Returns whether it was.
fn disarm_wait(o: u64) -> bool {
    lock(waiters_lock());
    let w = read_u64(o + obj::WAITER);
    let armed = w != 0;
    if armed {
        lock(w + waiter::LOCK);
        let slot = read_u64(o + obj::SLOT) - 1;
        write_u64(w + waiter::SLOTS + 8 * slot, 0);
        write_u64(o + obj::WAITER, 0);
        write_u64(o + obj::SLOT, 0);
        unlock(w + waiter::LOCK);
        stubs::NtSetEvent(read_u64(w + waiter::WAKE), 0);
    }
    unlock(waiters_lock());
    if armed {
        release(o);
    }
    armed
}

/// Fire wait `o` (armed in thread `w`, slot `i`, whose lock is held) with
/// `result`: disarm it, queue its callback, drop the arming reference.
fn fire(w: u64, i: u64, o: u64, result: u64) {
    write_u64(w + waiter::SLOTS + 8 * i, 0);
    write_u64(o + obj::WAITER, 0);
    write_u64(o + obj::SLOT, 0);
    submit(o, result);
    release(o);
}

/// A wait thread: wait for its armed waits' handles, their deadlines, or
/// its wake event (the slots changed).
extern "system" fn wait_thread(w: u64) -> u32 {
    let mut handles = [0u64; waiter::COUNT + 1];
    let mut objects = [0u64; waiter::COUNT];
    loop {
        lock(w + waiter::LOCK);
        handles[0] = read_u64(w + waiter::WAKE);
        let mut n = 0usize;
        let mut next = NO_DEADLINE;
        let t_now = now();
        for i in 0..waiter::COUNT as u64 {
            let o = read_u64(w + waiter::SLOTS + 8 * i);
            if o == 0 {
                continue;
            }
            let deadline = read_u64(o + obj::DEADLINE);
            if deadline <= t_now {
                fire(w, i, o, WAIT_TIMEOUT);
                continue;
            }
            next = next.min(deadline);
            handles[1 + n] = read_u64(o + obj::HANDLE);
            objects[n] = o;
            // Kept alive while the wait below may name it.
            fetch_add_u64(o + obj::REFS, 1);
            n += 1;
        }
        unlock(w + waiter::LOCK);
        let mut li = -(next.saturating_sub(now()).min(i64::MAX as u64) as i64);
        let timeout = if next == NO_DEADLINE { 0 } else { addr_of(&mut li) };
        let s = stubs::NtWaitForMultipleObjects(1 + n as u32, addr_of(&mut handles), 1, 0, timeout) as u64;
        let index = match s {
            1..=63 => s,
            0x81..=0xBF => s - 0x80,
            _ => 0,
        };
        if index != 0 && index as usize <= n {
            let o = objects[index as usize - 1];
            lock(w + waiter::LOCK);
            // Still armed here, and not disarmed and armed again meanwhile.
            if read_u64(o + obj::WAITER) == w {
                let slot = read_u64(o + obj::SLOT) - 1;
                if read_u64(w + waiter::SLOTS + 8 * slot) == o {
                    fire(w, slot, o, if s >= 0x80 { 0x80 } else { 0 });
                }
            }
            unlock(w + waiter::LOCK);
        }
        for &o in &objects[..n] {
            release(o);
        }
    }
}

/// `NTSTATUS TpAllocWait(PTP_WAIT *WaitReturn, PTP_WAIT_CALLBACK Callback, PVOID Context,
/// PTP_CALLBACK_ENVIRON CallbackEnviron)`
#[unsafe(no_mangle)]
pub extern "system" fn TpAllocWait(out: u64, callback: u64, context: u64, e: u64) -> u32 {
    new_object(out, WAIT, callback, context, e)
}

/// `LOGICAL TpSetWaitEx(PTP_WAIT Wait, HANDLE Handle, PLARGE_INTEGER Timeout, PVOID Reserved)`:
/// arm the wait (a NULL handle only disarms it); whether it was armed before.
#[unsafe(no_mangle)]
pub extern "system" fn TpSetWaitEx(o: u64, h: u64, timeout: u64, _reserved: u64) -> u32 {
    if o == 0 {
        return 0;
    }
    let was = disarm_wait(o);
    if h == 0 {
        return was as u32;
    }
    let deadline = if timeout == 0 { NO_DEADLINE } else { due_time(timeout) };
    let Some((w, i)) = free_slot() else { return was as u32 };
    fetch_add_u64(o + obj::REFS, 1);
    write_u64(o + obj::HANDLE, h);
    write_u64(o + obj::DEADLINE, deadline);
    write_u64(o + obj::WAITER, w);
    write_u64(o + obj::SLOT, i + 1);
    write_u64(w + waiter::SLOTS + 8 * i, o);
    unlock(w + waiter::LOCK);
    stubs::NtSetEvent(read_u64(w + waiter::WAKE), 0);
    was as u32
}

/// `VOID TpSetWait(PTP_WAIT Wait, HANDLE Handle, PLARGE_INTEGER Timeout)`
#[unsafe(no_mangle)]
pub extern "system" fn TpSetWait(o: u64, h: u64, timeout: u64) {
    TpSetWaitEx(o, h, timeout, 0);
}

/// `VOID TpWaitForWait(PTP_WAIT Wait, LOGICAL CancelPendingCallbacks)`
#[unsafe(no_mangle)]
pub extern "system" fn TpWaitForWait(o: u64, cancel: u32) {
    wait_callbacks(o, cancel)
}

/// `VOID TpReleaseWait(PTP_WAIT Wait)`
#[unsafe(no_mangle)]
pub extern "system" fn TpReleaseWait(o: u64) {
    close(o)
}

// ------------------------------------------------------------ cleanup groups

/// `NTSTATUS TpAllocCleanupGroup(PTP_CLEANUP_GROUP *CleanupGroupReturn)`
#[unsafe(no_mangle)]
pub extern "system" fn TpAllocCleanupGroup(out: u64) -> u32 {
    if out == 0 {
        return NtStatus::INVALID_PARAMETER.to_raw();
    }
    let Some(g) = HeapBlock::new_zeroed(group::SIZE) else { return NtStatus::NO_MEMORY.to_raw() };
    // The program's, for `TpReleaseCleanupGroup`.
    write_u64(out, g.into_raw());
    NtStatus::SUCCESS.to_raw()
}

/// `VOID TpReleaseCleanupGroupMembers(PTP_CLEANUP_GROUP CleanupGroup,
/// LOGICAL CancelPendingCallbacks, PVOID CleanupParameter)`: every member is waited for (its
/// queued callbacks dropped first if asked, with the group's cancel callback) and released.
#[unsafe(no_mangle)]
pub extern "system" fn TpReleaseCleanupGroupMembers(g: u64, cancel: u32, cleanup_context: u64) {
    if g == 0 {
        return;
    }
    loop {
        lock(g + group::LOCK);
        let o = read_u64(g + group::HEAD);
        if o != 0 {
            write_u64(g + group::HEAD, read_u64(o + obj::GROUP_NEXT));
            write_u64(o + obj::GROUP, 0);
            // Keep it alive while it is waited for.
            fetch_add_u64(o + obj::REFS, 1);
        }
        unlock(g + group::LOCK);
        if o == 0 {
            return;
        }
        let simple = load_u32(o + obj::KIND) == SIMPLE;
        let mut dropped = false;
        if cancel != 0 {
            disarm(o);
            discard_started(o);
            dropped = cancel_queued(o) != 0;
            let cb = read_u64(o + obj::CANCEL_CALLBACK);
            if cb != 0 && (dropped || !simple) {
                call2(cb, read_u64(o + obj::CONTEXT), cleanup_context);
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
pub extern "system" fn TpReleaseCleanupGroup(g: u64) {
    free(g);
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
    if stubs::NtCreateIoCompletion(addr_of(&mut h), nt_types::sync::io_completion::ALL_ACCESS, 0, 0) != 0 {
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
            stubs::NtClose(h);
            other
        }
    }
}

/// The I/O thread: each packet's key is a `TP_IO` object; a started
/// operation's packet queues its callback with the start's count and
/// reference, a discarded one releases its reference, and one nobody
/// started is ignored (documented, StartThreadpoolIo).
extern "system" fn io_thread(port: u64) -> u32 {
    loop {
        let (mut key, mut ctx, mut iosb) = (0u64, 0u64, IoStatusBlock::default());
        let s = stubs::NtRemoveIoCompletion(port, addr_of(&mut key), addr_of(&mut ctx), addr_of(&mut iosb), 0);
        if s != 0 {
            if s == NtStatus::ABANDONED_WAIT_0.to_raw() {
                return 0;
            }
            continue;
        }
        let o = key;
        if o == 0 {
            continue;
        }
        lock(o + obj::IO_LOCK);
        let started = read_u64(o + obj::IO_STARTED);
        if started == 0 {
            unlock(o + obj::IO_LOCK);
            continue;
        }
        write_u64(o + obj::IO_STARTED, started - 1);
        let discarded = read_u64(o + obj::IO_DISCARDED);
        if discarded > 0 {
            write_u64(o + obj::IO_DISCARDED, discarded - 1);
        }
        unlock(o + obj::IO_LOCK);
        if discarded > 0 {
            release(o);
            continue;
        }
        if !enqueue(o, ctx, iosb.status & 0xFFFF_FFFF, iosb.information) {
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
fn discard_started(o: u64) {
    if load_u32(o + obj::KIND) != IO {
        return;
    }
    lock(o + obj::IO_LOCK);
    let started = read_u64(o + obj::IO_STARTED);
    let fresh = started - read_u64(o + obj::IO_DISCARDED);
    write_u64(o + obj::IO_DISCARDED, started);
    unlock(o + obj::IO_LOCK);
    for _ in 0..fresh {
        done_pending(o);
    }
}

/// `NTSTATUS TpAllocIoCompletion(PTP_IO *IoReturn, HANDLE File, PTP_IO_CALLBACK Callback,
/// PVOID Context, PTP_CALLBACK_ENVIRON CallbackEnviron)`: the file is associated with the
/// process's thread-pool port, the object as its key (D268).
#[unsafe(no_mangle)]
pub extern "system" fn TpAllocIoCompletion(out: u64, file: u64, callback: u64, context: u64, e: u64) -> u32 {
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
            file,
            addr_of(&mut iosb),
            addr_of(&mut info),
            16,
            nt_types::file::info_class::FILE_COMPLETION_INFORMATION,
        )
    };
    if s != 0 {
        close(o);
        return s;
    }
    write_u64(out, o);
    NtStatus::SUCCESS.to_raw()
}

/// `VOID TpStartAsyncIoOperation(PTP_IO Io)`: one more expected completion,
/// which counts as an outstanding callback and holds a reference.
#[unsafe(no_mangle)]
pub extern "system" fn TpStartAsyncIoOperation(o: u64) {
    if o == 0 {
        return;
    }
    fetch_add_u64(o + obj::PENDING, 1);
    fetch_add_u64(o + obj::REFS, 1);
    lock(o + obj::IO_LOCK);
    write_u64(o + obj::IO_STARTED, read_u64(o + obj::IO_STARTED) + 1);
    unlock(o + obj::IO_LOCK);
}

/// `VOID TpCancelAsyncIoOperation(PTP_IO Io)`: one expected completion fewer
/// (none expected: no effect). The kernel I/O is not cancelled.
#[unsafe(no_mangle)]
pub extern "system" fn TpCancelAsyncIoOperation(o: u64) {
    if o == 0 {
        return;
    }
    lock(o + obj::IO_LOCK);
    let started = read_u64(o + obj::IO_STARTED);
    let discarded = read_u64(o + obj::IO_DISCARDED);
    if started == 0 {
        unlock(o + obj::IO_LOCK);
        return;
    }
    write_u64(o + obj::IO_STARTED, started - 1);
    // A counted one first; else one a cancelling wait discarded.
    let counted = started > discarded;
    if !counted {
        write_u64(o + obj::IO_DISCARDED, discarded - 1);
    }
    unlock(o + obj::IO_LOCK);
    if counted {
        done_pending(o);
    }
    release(o);
}

/// `VOID TpWaitForIoCompletion(PTP_IO Io, LOGICAL CancelPendingCallbacks)`
#[unsafe(no_mangle)]
pub extern "system" fn TpWaitForIoCompletion(o: u64, cancel: u32) {
    wait_callbacks(o, cancel)
}

/// `VOID TpReleaseIoCompletion(PTP_IO Io)`: it goes when no callback and no
/// started operation holds it (documented: freed asynchronously).
#[unsafe(no_mangle)]
pub extern "system" fn TpReleaseIoCompletion(o: u64) {
    close(o)
}
