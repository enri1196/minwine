//! Address waits and the locks built on them (M6, D73). None of these
//! reaches the broker: a thread that must wait parks itself with
//! `NtWaitForAlertByThreadId`, a `Local` call on a futex in the runtime.
//! An alert already pending for the waiter is taken from the thread's
//! alert word in the fast-sync arena without the call (D423); wakers make
//! the call, which wakes a sleeping thread (D425).
//!
//! - [`RtlWaitOnAddress`] and the `RtlWakeAddress*` functions keep a hash
//!   table of waiter lists, as Windows does since Windows 8. A thread's
//!   node ([`crate::waitnode`]) outlives the thread; a waker unlinks it and
//!   alerts its thread. A wait may return early (Windows allows that too):
//!   callers check their condition again.
//! - SRW locks, condition variables, run-once and barriers are words in
//!   guest memory waited on through the table. Critical sections
//!   ([`crate::critsec`]) and the heap locks ([`crate::heap`]) use it too.

use core::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use guest_common::field;
use guest_common::sync::{no_kill_enter, no_kill_leave, no_stop_enter, no_stop_leave, stop_pending};
use nt_types::NtStatus;
use nt_types::abi::{ClientId, Peb, Teb, WaitNode};
use rtl::heap::RecursiveLock;

use crate::ptr::{
    self, GuestPtr, GuestSlice, addr_of, cas_ptr, cas_u32, cas_u64, fetch_add_ptr, load_ptr, load_u32, load_u64,
    store_ptr, store_u32, store_u64, store_u64_release,
};
use crate::stubs;
use crate::waitnode::{self, NodePtr};
use nt_types::Ptr;

/// The calling thread's id (`TEB.ClientId.UniqueThread`).
pub(crate) fn thread_id() -> u64 {
    nt_types::wide(field!(field!(ptr::this_teb(), Teb.client_id), ClientId.unique_thread).read())
}

/// Spin briefly, then give the processor away.
fn backoff(n: &mut u32) {
    *n += 1;
    if *n < 64 {
        core::hint::spin_loop();
    } else {
        stubs::NtYieldExecution();
    }
}

// ------------------------------------------------------------ the wait table

/// A bucket of the wait table: a spin lock (held only to link and unlink
/// nodes) and the first waiter's node address. A thread that holds the lock
/// is not suspended or ended by another one before it lets go (D1106).
struct Bucket {
    lock: AtomicU32,
    head: AtomicU64,
}

const BUCKETS: usize = 128;
static TABLE: [Bucket; BUCKETS] = [const { Bucket { lock: AtomicU32::new(0), head: AtomicU64::new(0) } }; BUCKETS];

impl Bucket {
    fn of(address: u64) -> &'static Bucket {
        let h = (address >> 3) ^ (address >> 11) ^ (address >> 19);
        &TABLE[h as usize % BUCKETS]
    }

    fn lock(&self) {
        no_stop_enter();
        let mut n = 0;
        while self.lock.compare_exchange_weak(0, 1, Ordering::Acquire, Ordering::Relaxed).is_err() {
            backoff(&mut n);
        }
    }

    fn unlock(&self) {
        self.lock.store(0, Ordering::Release);
        no_stop_leave();
    }
}

/// All other guest threads have been terminated and parked by
/// NtTerminateProcess(NULL). Their waiter nodes and bucket locks can be
/// abandoned, including a worker parked inside wake while releasing the
/// process heap. Discard that state before the exiting thread unlocks the
/// heap and runs DLL detach; acquiring these abandoned locks would deadlock.
/// The caller must be outside the wait table, with every other thread stopped.
pub(crate) fn discard_terminated_waiters() {
    for bucket in &TABLE {
        bucket.head.store(0, Ordering::Relaxed);
        bucket.lock.store(0, Ordering::Release);
    }
    waitnode::forget_links();
}

// Wakers on other threads read and write a node, so it is reached only
// through field projections (D688 rule 1), each word with an atomic access.

fn next_of(node: NodePtr) -> u64 {
    field!(node, WaitNode.next).addr()
}

fn prev_of(node: NodePtr) -> u64 {
    field!(node, WaitNode.prev).addr()
}

/// Is `node` in a bucket's list?
fn is_linked(node: NodePtr) -> bool {
    load_u32(field!(node, WaitNode.linked).addr()) != 0
}

/// Append `node` to the bucket's list (FIFO). Under the bucket lock.
fn link(b: &Bucket, node: NodePtr) {
    store_u32(field!(node, WaitNode.linked).addr(), 1);
    store_u64(next_of(node), 0);
    let head = b.head.load(Ordering::Relaxed);
    if head == 0 {
        store_u64(prev_of(node), 0);
        b.head.store(node.addr(), Ordering::Relaxed);
        return;
    }
    let mut last = NodePtr::new(head);
    while load_u64(next_of(last)) != 0 {
        last = NodePtr::new(load_u64(next_of(last)));
    }
    store_u64(next_of(last), node.addr());
    store_u64(prev_of(node), last.addr());
}

/// Remove `node` from the bucket's list. Under the bucket lock. From here on
/// the node is its thread's again.
fn unlink(b: &Bucket, node: NodePtr) {
    let (next, prev) = (load_u64(next_of(node)), load_u64(prev_of(node)));
    if prev == 0 {
        b.head.store(next, Ordering::Relaxed);
    } else {
        store_u64(next_of(NodePtr::new(prev)), next);
    }
    if next != 0 {
        store_u64(prev_of(NodePtr::new(next)), prev);
    }
    store_u32(field!(node, WaitNode.linked).addr(), 0);
}

/// Take `node` out of whichever list it is in: the calling thread's own, or
/// one whose thread has ended.
pub(crate) fn take_out(node: NodePtr) {
    while is_linked(node) {
        let address = load_u64(field!(node, WaitNode.address).addr());
        let b = Bucket::of(address);
        b.lock();
        // The calling thread may have been sent into another wait and back
        // before it had the lock.
        if is_linked(node) && load_u64(field!(node, WaitNode.address).addr()) == address {
            unlink(b, node);
        }
        b.unlock();
    }
}

/// Does the value at `address` equal the one at `compare` (`size` bytes)?
fn same(address: u64, compare: u64, size: u64) -> bool {
    match size {
        1 => ptr::read_u8(address) == ptr::read_u8(compare),
        2 => ptr::read_u16(address) == ptr::read_u16(compare),
        4 => load_u32(address) == ptr::read_u32(compare),
        _ => load_u64(address) == ptr::read_u64(compare),
    }
}

/// `NTSTATUS RtlWaitOnAddress(volatile VOID *Address, PVOID CompareAddress, SIZE_T AddressSize,
/// PLARGE_INTEGER Timeout)`: wait while `*Address` equals `*CompareAddress`, until a wake or
/// the timeout. `STATUS_SUCCESS` may come early; `STATUS_TIMEOUT` on time-out.
#[unsafe(no_mangle)]
pub extern "system" fn RtlWaitOnAddress(address: Ptr, compare: Ptr, size: Ptr, timeout: Ptr) -> u32 {
    let address = nt_types::wide(address);
    let compare = nt_types::wide(compare);
    let size = nt_types::wide(size);
    let timeout = nt_types::wide(timeout);
    if !matches!(size, 1 | 2 | 4 | 8) {
        return NtStatus::INVALID_PARAMETER.to_raw();
    }
    let b = Bucket::of(address);
    let n = waitnode::mine();
    if n.is_null() {
        // No memory for a node: a wait that ends early.
        stubs::NtYieldExecution();
        return NtStatus::SUCCESS.to_raw();
    }
    b.lock();
    while is_linked(n) {
        // Left there by a wait another thread sent this one away from.
        b.unlock();
        take_out(n);
        b.lock();
    }
    if !same(address, compare, size) {
        b.unlock();
        return NtStatus::SUCCESS.to_raw();
    }
    let seq = field!(n, WaitNode.seq).addr();
    let this = load_u32(seq).wrapping_add(1);
    store_u32(seq, this);
    store_u64(field!(n, WaitNode.address).addr(), address);
    link(b, n);
    // Another thread that ends this one lets it finish here first (D1106).
    no_kill_enter();
    b.unlock();
    // An alert already pending on the thread's word needs no gateway call
    // (D423).
    let s = if guest_common::fastsync::take_alert(thread_id() as u32) {
        NtStatus::ALERTED.to_raw()
    } else {
        stubs::NtWaitForAlertByThreadId(nt_types::narrow(address), nt_types::narrow(timeout))
    };
    // Code that ran on this thread meanwhile, sent there by another thread or
    // called by the instrumentation callback, may have waited too: the node
    // is no longer this wait's, which ends early.
    let is_woken = || load_u32(seq) != this || !is_linked(n);
    let mut woken = is_woken();
    if !woken {
        b.lock();
        woken = is_woken();
        if !woken {
            unlink(b, n);
        }
        b.unlock();
    }
    if woken && stop_pending() {
        // Another thread ends this one, which will not use its wake-up: the
        // next waiter gets it.
        wake_one(address);
    }
    // Does not return in a thread that another one ends.
    no_kill_leave();
    if !woken && s == NtStatus::TIMEOUT.to_raw() { NtStatus::TIMEOUT.to_raw() } else { NtStatus::SUCCESS.to_raw() }
}

/// Wake the first waiter on `address`, or all of them. Waiters are unlinked
/// under the bucket lock and alerted after it (as Wine does): the alert is a
/// runtime call and a futex wake, and parking threads would otherwise spin on
/// the lock for its whole length.
fn wake(address: u64, all: bool) {
    if all { wake_all(address) } else { wake_one(address) }
}

/// Unlink the first waiter on `address`, which that wakes, under the bucket
/// lock; its thread id, or 0 if there was none. Guest thread ids are never 0.
/// Nodes whose threads have ended go too.
fn take_waiter(b: &Bucket, address: u64) -> u64 {
    let mut at = NodePtr::new(b.head.load(Ordering::Relaxed));
    while !at.is_null() {
        let next = load_u64(next_of(at));
        if load_u32(field!(at, WaitNode.ended).addr()) != 0 {
            unlink(b, at);
        } else if load_u64(field!(at, WaitNode.address).addr()) == address {
            let tid = load_u64(field!(at, WaitNode.tid).addr());
            unlink(b, at);
            return tid;
        }
        at = NodePtr::new(next);
    }
    0
}

/// `RtlWakeAddressSingle`'s path: one waiter, its id kept in a register.
#[inline(never)]
fn wake_one(address: u64) {
    let b = Bucket::of(address);
    b.lock();
    let tid = take_waiter(b, address);
    b.unlock();
    if tid != 0 {
        stubs::NtAlertThreadByThreadId(nt_types::narrow(tid));
    }
}

/// `RtlWakeAddressAll`'s path: up to 16 waiters per pass under the lock,
/// alerted after it, until none is left.
#[inline(never)]
fn wake_all(address: u64) {
    let b = Bucket::of(address);
    loop {
        let mut tids = [0u64; 16];
        let mut n = 0;
        b.lock();
        while n < tids.len() {
            match take_waiter(b, address) {
                0 => break,
                tid => {
                    tids[n] = tid;
                    n += 1;
                }
            }
        }
        b.unlock();
        for &tid in &tids[..n] {
            stubs::NtAlertThreadByThreadId(nt_types::narrow(tid));
        }
        if n < tids.len() {
            return;
        }
    }
}

/// `VOID RtlWakeAddressSingle(PVOID Address)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlWakeAddressSingle(address: Ptr) {
    let address = nt_types::wide(address);
    wake(address, false)
}

/// `VOID RtlWakeAddressAll(PVOID Address)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlWakeAddressAll(address: Ptr) {
    let address = nt_types::wide(address);
    wake(address, true)
}

/// `VOID RtlWakeAddressSingleNoFence(PVOID Address)`: the same here (the
/// table's lock orders it anyway).
#[unsafe(no_mangle)]
pub extern "system" fn RtlWakeAddressSingleNoFence(address: Ptr) {
    let address = nt_types::wide(address);
    wake(address, false)
}

/// `VOID RtlWakeAddressAllNoFence(PVOID Address)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlWakeAddressAllNoFence(address: Ptr) {
    let address = nt_types::wide(address);
    wake(address, true)
}

/// Wait while the 8-byte word at `word` is `seen`, with no timeout.
fn wait_u64(word: u64, mut seen: u64) {
    RtlWaitOnAddress(nt_types::narrow(word), nt_types::narrow(addr_of(&mut seen)), 8, 0);
}

/// Wait while the pointer-sized word at `word` is `seen` (8 bytes on x64, 4
/// on x86: the low half of `seen`, little-endian), with no timeout.
fn wait_ptr(word: u64, mut seen: u64) {
    RtlWaitOnAddress(nt_types::narrow(word), nt_types::narrow(addr_of(&mut seen)), nt_types::narrow(ptr::PTR_BYTES), 0);
}

fn wait_u32(word: u64, mut seen: u32) {
    RtlWaitOnAddress(nt_types::narrow(word), nt_types::narrow(addr_of(&mut seen)), 4, 0);
}

// ------------------------------------------------------------ internal locks

/// A [`RecursiveLock`] at `lock`: the owner's thread id (bit 0 set while
/// threads wait) and the recursion count. The heap locks, and the FLS and
/// resource-satellite statics. Its words are reached by their fields'
/// addresses, with the atomics they had before.
///
/// Only the owner reads or writes the count, so its stores need no full
/// barrier: the acquiring CAS and the releasing swap of the owner word
/// order them for the next owner.
pub(crate) fn lock_recursive(lock: GuestPtr<RecursiveLock>) {
    let (word, count) = (field!(lock, RecursiveLock.owner).addr(), field!(lock, RecursiveLock.count).addr());
    let me = thread_id();
    let v = load_u64(word);
    if v & !3 == me {
        store_u64_release(count, load_u64(count) + 1);
        return;
    }
    if !cas_u64(word, 0, me) {
        loop {
            let v = load_u64(word);
            // After a wait, take it as contended, so no wake is lost.
            if v == 0 {
                if cas_u64(word, 0, me | 1) {
                    break;
                }
                continue;
            }
            if v & 1 == 0 && !cas_u64(word, v, v | 1) {
                continue;
            }
            // At the process's exit its owner is gone (D1106).
            crate::exit::about_to_wait();
            wait_u64(word, v | 1);
        }
    }
    store_u64_release(count, 1);
}

/// [`lock_recursive`] if that needs no waiting.
pub(crate) fn try_lock_recursive(lock: GuestPtr<RecursiveLock>) -> bool {
    let word = field!(lock, RecursiveLock.owner).addr();
    let v = load_u64(word);
    if v != 0 && v & !3 != thread_id() {
        return false;
    }
    if v == 0 && !cas_u64(word, 0, thread_id()) {
        return false;
    }
    let count = field!(lock, RecursiveLock.count).addr();
    store_u64_release(count, if v == 0 { 1 } else { load_u64(count) + 1 });
    true
}

/// The thread that holds `lock`, 0 for none.
pub(crate) fn recursive_owner(lock: GuestPtr<RecursiveLock>) -> u64 {
    load_u64(field!(lock, RecursiveLock.owner).addr()) & !3
}

/// Release one level of [`lock_recursive`]. False if the caller does not
/// hold it.
pub(crate) fn unlock_recursive(lock: GuestPtr<RecursiveLock>) -> bool {
    let (word, count_at) = (field!(lock, RecursiveLock.owner).addr(), field!(lock, RecursiveLock.count).addr());
    let me = thread_id();
    if load_u64(word) & !3 != me {
        return false;
    }
    let count = load_u64(count_at);
    if count > 1 {
        store_u64_release(count_at, count - 1);
        return true;
    }
    store_u64_release(count_at, 0);
    if ptr::swap_u64(word, 0) & 1 != 0 {
        RtlWakeAddressSingle(nt_types::narrow(word));
    }
    true
}

// ------------------------------------------------------------ SRW locks

/// An `RTL_SRWLOCK`: bit 0 held exclusively, bit 1 threads wait, the rest
/// the number of shared holders (in units of 4). Not recursive, as on
/// Windows. Readers wait while a writer waits, so writers are not starved.
const SRW_LOCKED: u64 = 1;
const SRW_WAITING: u64 = 2;
const SRW_SHARED: u64 = 4;

/// `VOID RtlInitializeSRWLock(PRTL_SRWLOCK SRWLock)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlInitializeSRWLock(l: Ptr) {
    let l = nt_types::wide(l);
    store_ptr(l, 0);
}

/// How long an SRW acquisition polls a held lock before it announces a
/// wait: a critical section's default spin (D108, D324).
const SRW_SPINS: u32 = 256;

/// Poll `l` until `free` holds for its value, for at most [`SRW_SPINS`]
/// rounds on a multiprocessor; reading only, so the holder keeps its line.
/// True if it became free.
fn srw_spin(l: u64, free: impl Fn(u64) -> bool) -> bool {
    if field!(ptr::peb(), Peb.number_of_processors).read() <= 1 {
        return false;
    }
    for _ in 0..SRW_SPINS {
        if free(load_ptr(l)) {
            return true;
        }
        core::hint::spin_loop();
    }
    false
}

/// `VOID RtlAcquireSRWLockExclusive(PRTL_SRWLOCK SRWLock)`. A held lock is
/// polled briefly before the wait is announced (D324): one freed meanwhile
/// is taken without a sleep, and its holder's release wakes nobody.
#[unsafe(no_mangle)]
pub extern "system" fn RtlAcquireSRWLockExclusive(l: Ptr) {
    let l = nt_types::wide(l);
    let mut spun = false;
    loop {
        let v = load_ptr(l);
        if v & !SRW_WAITING == 0 {
            if cas_ptr(l, v, v | SRW_LOCKED) {
                return;
            }
            continue;
        }
        if !spun {
            spun = true;
            if srw_spin(l, |v| v & !SRW_WAITING == 0) {
                continue;
            }
        }
        if v & SRW_WAITING == 0 && !cas_ptr(l, v, v | SRW_WAITING) {
            continue;
        }
        wait_ptr(l, v | SRW_WAITING);
    }
}

/// `VOID RtlAcquireSRWLockShared(PRTL_SRWLOCK SRWLock)`, with the same
/// poll before a wait.
#[unsafe(no_mangle)]
pub extern "system" fn RtlAcquireSRWLockShared(l: Ptr) {
    let l = nt_types::wide(l);
    let mut spun = false;
    loop {
        let v = load_ptr(l);
        if shared_ok(v) {
            if cas_ptr(l, v, v + SRW_SHARED) {
                return;
            }
            continue;
        }
        if !spun {
            spun = true;
            if srw_spin(l, shared_ok) {
                continue;
            }
        }
        if v & SRW_WAITING == 0 && !cas_ptr(l, v, v | SRW_WAITING) {
            continue;
        }
        wait_ptr(l, v | SRW_WAITING);
    }
}

/// May a reader take the lock in state `v`? Not while a writer holds it,
/// nor while threads wait behind readers (a writer, most likely).
fn shared_ok(v: u64) -> bool {
    v & SRW_LOCKED == 0 && (v & SRW_WAITING == 0 || v < SRW_SHARED)
}

/// `VOID RtlReleaseSRWLockExclusive(PRTL_SRWLOCK SRWLock)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlReleaseSRWLockExclusive(l: Ptr) {
    let l = nt_types::wide(l);
    if ptr::swap_ptr(l, 0) & SRW_WAITING != 0 {
        RtlWakeAddressAll(nt_types::narrow(l));
    }
}

/// `VOID RtlReleaseSRWLockShared(PRTL_SRWLOCK SRWLock)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlReleaseSRWLockShared(l: Ptr) {
    let l = nt_types::wide(l);
    loop {
        let v = load_ptr(l);
        let left = v.wrapping_sub(SRW_SHARED);
        if left & !SRW_WAITING == 0 {
            // The last holder: whoever waits may go now.
            if cas_ptr(l, v, 0) {
                if v & SRW_WAITING != 0 {
                    RtlWakeAddressAll(nt_types::narrow(l));
                }
                return;
            }
        } else if cas_ptr(l, v, left) {
            return;
        }
    }
}

/// `BOOLEAN RtlTryAcquireSRWLockExclusive(PRTL_SRWLOCK SRWLock)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlTryAcquireSRWLockExclusive(l: Ptr) -> u8 {
    let l = nt_types::wide(l);
    let v = load_ptr(l);
    (v & !SRW_WAITING == 0 && cas_ptr(l, v, v | SRW_LOCKED)) as u8
}

/// `BOOLEAN RtlTryAcquireSRWLockShared(PRTL_SRWLOCK SRWLock)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlTryAcquireSRWLockShared(l: Ptr) -> u8 {
    let l = nt_types::wide(l);
    loop {
        let v = load_ptr(l);
        if !shared_ok(v) {
            return 0;
        }
        if cas_ptr(l, v, v + SRW_SHARED) {
            return 1;
        }
    }
}

/// `VOID RtlAcquireReleaseSRWLockExclusive(PRTL_SRWLOCK SRWLock)`: wait
/// until the lock can be held exclusively, then leave it free.
#[unsafe(no_mangle)]
pub extern "system" fn RtlAcquireReleaseSRWLockExclusive(l: Ptr) {
    let l = nt_types::wide(l);
    RtlAcquireSRWLockExclusive(nt_types::narrow(l));
    RtlReleaseSRWLockExclusive(nt_types::narrow(l));
}

/// `VOID RtlConvertSRWLockExclusiveToShared(PRTL_SRWLOCK SRWLock)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlConvertSRWLockExclusiveToShared(l: Ptr) {
    let l = nt_types::wide(l);
    let old = ptr::swap_ptr(l, SRW_SHARED);
    if old & SRW_WAITING != 0 {
        RtlWakeAddressAll(nt_types::narrow(l));
    }
}

/// `BOOLEAN RtlTryConvertSRWLockSharedToExclusiveOrRelease(PRTL_SRWLOCK SRWLock)`: exclusive
/// if the caller is the only holder; otherwise its shared hold is released.
#[unsafe(no_mangle)]
pub extern "system" fn RtlTryConvertSRWLockSharedToExclusiveOrRelease(l: Ptr) -> u8 {
    let l = nt_types::wide(l);
    let v = load_ptr(l);
    if v & !SRW_WAITING == SRW_SHARED && cas_ptr(l, v, (v & SRW_WAITING) | SRW_LOCKED) {
        return 1;
    }
    RtlReleaseSRWLockShared(nt_types::narrow(l));
    0
}

// ------------------------------------------------------------ condition variables

/// `CONDITION_VARIABLE_LOCKMODE_SHARED`.
const LOCKMODE_SHARED: u32 = 1;

/// `VOID RtlInitializeConditionVariable(PRTL_CONDITION_VARIABLE ConditionVariable)`. The
/// variable is a wake counter: a sleeper waits for it to move.
#[unsafe(no_mangle)]
pub extern "system" fn RtlInitializeConditionVariable(cv: Ptr) {
    let cv = nt_types::wide(cv);
    store_ptr(cv, 0);
}

fn sleep_on(cv: u64, timeout: u64, release: impl FnOnce(), acquire: impl FnOnce()) -> u32 {
    let mut seen = load_ptr(cv);
    release();
    let s = RtlWaitOnAddress(
        nt_types::narrow(cv),
        nt_types::narrow(addr_of(&mut seen)),
        nt_types::narrow(ptr::PTR_BYTES),
        nt_types::narrow(timeout),
    );
    acquire();
    if s == NtStatus::TIMEOUT.to_raw() { s } else { NtStatus::SUCCESS.to_raw() }
}

/// `NTSTATUS RtlSleepConditionVariableCS(PRTL_CONDITION_VARIABLE ConditionVariable,
/// PRTL_CRITICAL_SECTION CriticalSection, PLARGE_INTEGER Timeout)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlSleepConditionVariableCS(cv: Ptr, cs: Ptr, timeout: Ptr) -> u32 {
    let cv = nt_types::wide(cv);
    let cs = nt_types::wide(cs);
    let timeout = nt_types::wide(timeout);
    sleep_on(
        cv,
        timeout,
        || {
            crate::critsec::RtlLeaveCriticalSection(nt_types::narrow(cs));
        },
        || {
            crate::critsec::RtlEnterCriticalSection(nt_types::narrow(cs));
        },
    )
}

/// `NTSTATUS RtlSleepConditionVariableSRW(PRTL_CONDITION_VARIABLE ConditionVariable,
/// PRTL_SRWLOCK SRWLock, PLARGE_INTEGER Timeout, ULONG Flags)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlSleepConditionVariableSRW(cv: Ptr, l: Ptr, timeout: Ptr, flags: u32) -> u32 {
    let cv = nt_types::wide(cv);
    let l = nt_types::wide(l);
    let timeout = nt_types::wide(timeout);
    if flags & !LOCKMODE_SHARED != 0 {
        return NtStatus::INVALID_PARAMETER_4.to_raw();
    }
    if flags & LOCKMODE_SHARED != 0 {
        sleep_on(
            cv,
            timeout,
            || RtlReleaseSRWLockShared(nt_types::narrow(l)),
            || RtlAcquireSRWLockShared(nt_types::narrow(l)),
        )
    } else {
        sleep_on(
            cv,
            timeout,
            || RtlReleaseSRWLockExclusive(nt_types::narrow(l)),
            || RtlAcquireSRWLockExclusive(nt_types::narrow(l)),
        )
    }
}

/// `VOID RtlWakeConditionVariable(PRTL_CONDITION_VARIABLE ConditionVariable)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlWakeConditionVariable(cv: Ptr) {
    let cv = nt_types::wide(cv);
    fetch_add_ptr(cv, 1);
    RtlWakeAddressSingle(nt_types::narrow(cv));
}

/// `VOID RtlWakeAllConditionVariable(PRTL_CONDITION_VARIABLE ConditionVariable)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlWakeAllConditionVariable(cv: Ptr) {
    let cv = nt_types::wide(cv);
    fetch_add_ptr(cv, 1);
    RtlWakeAddressAll(nt_types::narrow(cv));
}

// ------------------------------------------------------------ run once

/// `RTL_RUN_ONCE` states in the low two bits; a completed one keeps its
/// context in the rest.
const ONCE_PENDING: u64 = 1;
const ONCE_DONE: u64 = 2;
const ONCE_ASYNC_PENDING: u64 = 3;
/// `RTL_RUN_ONCE_CHECK_ONLY`, `_ASYNC`, `_INIT_FAILED`.
const RUN_ONCE_CHECK_ONLY: u32 = 1;
const RUN_ONCE_ASYNC: u32 = 2;
const RUN_ONCE_INIT_FAILED: u32 = 4;

/// `VOID RtlRunOnceInitialize(PRTL_RUN_ONCE RunOnce)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlRunOnceInitialize(once: Ptr) {
    let once = nt_types::wide(once);
    store_ptr(once, 0);
}

/// `NTSTATUS RtlRunOnceBeginInitialize(PRTL_RUN_ONCE RunOnce, ULONG Flags, PVOID *Context)`:
/// `STATUS_SUCCESS` (done, with the context) or `STATUS_PENDING` (the caller initializes).
#[unsafe(no_mangle)]
pub extern "system" fn RtlRunOnceBeginInitialize(once: Ptr, flags: u32, context: Ptr) -> u32 {
    let once = nt_types::wide(once);
    let context = nt_types::wide(context);
    if flags & !(RUN_ONCE_CHECK_ONLY | RUN_ONCE_ASYNC) != 0 {
        return NtStatus::INVALID_PARAMETER_2.to_raw();
    }
    let (check, asynchronous) = (flags & RUN_ONCE_CHECK_ONLY != 0, flags & RUN_ONCE_ASYNC != 0);
    loop {
        let v = load_ptr(once);
        match v & 3 {
            ONCE_DONE => {
                if context != 0 {
                    ptr::write_ptr(context, v & !3);
                }
                return NtStatus::SUCCESS.to_raw();
            }
            0 => {
                if check {
                    return NtStatus::UNSUCCESSFUL.to_raw();
                }
                let pending = if asynchronous { ONCE_ASYNC_PENDING } else { ONCE_PENDING };
                if cas_ptr(once, 0, pending) {
                    return NtStatus::PENDING.to_raw();
                }
            }
            ONCE_PENDING => {
                if asynchronous {
                    return NtStatus::INVALID_PARAMETER.to_raw();
                }
                if check {
                    return NtStatus::UNSUCCESSFUL.to_raw();
                }
                wait_ptr(once, v);
            }
            _ => {
                if !asynchronous {
                    return NtStatus::INVALID_PARAMETER.to_raw();
                }
                if check {
                    return NtStatus::UNSUCCESSFUL.to_raw();
                }
                return NtStatus::PENDING.to_raw();
            }
        }
    }
}

/// `NTSTATUS RtlRunOnceComplete(PRTL_RUN_ONCE RunOnce, ULONG Flags, PVOID Context)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlRunOnceComplete(once: Ptr, flags: u32, context: Ptr) -> u32 {
    let once = nt_types::wide(once);
    let context = nt_types::wide(context);
    if flags & !(RUN_ONCE_ASYNC | RUN_ONCE_INIT_FAILED) != 0 {
        return NtStatus::INVALID_PARAMETER_2.to_raw();
    }
    if context & 3 != 0 {
        return NtStatus::INVALID_PARAMETER_3.to_raw();
    }
    let v = load_ptr(once);
    let asynchronous = flags & RUN_ONCE_ASYNC != 0;
    if flags & RUN_ONCE_INIT_FAILED != 0 {
        if asynchronous || v & 3 != ONCE_PENDING {
            return NtStatus::INVALID_PARAMETER.to_raw();
        }
        store_ptr(once, 0);
        RtlWakeAddressAll(nt_types::narrow(once));
        return NtStatus::SUCCESS.to_raw();
    }
    match (v & 3, asynchronous) {
        (ONCE_PENDING, false) => {
            store_ptr(once, context | ONCE_DONE);
            RtlWakeAddressAll(nt_types::narrow(once));
            NtStatus::SUCCESS.to_raw()
        }
        (ONCE_ASYNC_PENDING, true) => {
            if cas_ptr(once, v, context | ONCE_DONE) {
                NtStatus::SUCCESS.to_raw()
            } else {
                NtStatus::UNSUCCESSFUL.to_raw()
            }
        }
        (ONCE_DONE, true) => NtStatus::UNSUCCESSFUL.to_raw(),
        _ => NtStatus::INVALID_PARAMETER.to_raw(),
    }
}

/// `NTSTATUS RtlRunOnceExecuteOnce(PRTL_RUN_ONCE RunOnce, PRTL_RUN_ONCE_INIT_FN InitFn,
/// PVOID Parameter, PVOID *Context)`: run `InitFn(RunOnce, Parameter, &Context)` once; its
/// non-zero result completes the initialization.
#[unsafe(no_mangle)]
pub extern "system" fn RtlRunOnceExecuteOnce(once: Ptr, init: Ptr, param: Ptr, context: Ptr) -> u32 {
    let once = nt_types::wide(once);
    let init = nt_types::wide(init);
    let param = nt_types::wide(param);
    let context = nt_types::wide(context);
    let s = RtlRunOnceBeginInitialize(nt_types::narrow(once), 0, nt_types::narrow(context));
    if s != NtStatus::PENDING.to_raw() {
        return s;
    }
    let mut ctx = 0u64;
    if ptr::call3(init, once, param, addr_of(&mut ctx)) as u32 == 0 {
        RtlRunOnceComplete(nt_types::narrow(once), RUN_ONCE_INIT_FAILED, 0);
        return NtStatus::UNSUCCESSFUL.to_raw();
    }
    let s = RtlRunOnceComplete(nt_types::narrow(once), 0, nt_types::narrow(ctx));
    if s == NtStatus::SUCCESS.to_raw() && context != 0 {
        ptr::write_ptr(context, ctx);
    }
    s
}

// ------------------------------------------------------------ barriers

nt_types::abi_struct! {
    #[layout(size = 32, x86 = 20, no_padding)]
    /// minwine's own barrier, in the program's 32-byte `RTL_BARRIER`
    /// (`SYNCHRONIZATION_BARRIER`, 20 bytes on x86, where the generation is
    /// a 4-byte word: D1131): the thread count, the threads still to
    /// arrive, the generation (bumped when the last one arrives), and two words
    /// `RtlInitBarrier` zeroes. These are not phnt's `RTL_BARRIER` fields
    /// (`Barrier`, `LeftBarrier`, `WaitEvent[2]`, `TotalProcessors`, `Spins`):
    /// the structure is opaque to programs, which only allocate its 32 bytes
    /// (the step 7 audit's §D "Surprises"). In the program's memory and shared
    /// by its threads: reached only through field projections (D688 rule 1).
    #[repr(C)]
    struct MinwineBarrier {
        total: u32 = 0 | 0,
        left: u32 = 4 | 4,
        generation: nt_types::Ptr = 8 | 8,
        zeroed: [u32; nt_types::pick(4, 2)] = 16 | 12,
    }
}

type BarrierPtr = GuestPtr<MinwineBarrier>;

/// `NTSTATUS RtlInitBarrier(PRTL_BARRIER Barrier, ULONG TotalThreads, ULONG SpinCount)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlInitBarrier(b: Ptr, total: u32, _spin: u32) -> u32 {
    let b = nt_types::wide(b);
    if total == 0 {
        return NtStatus::INVALID_PARAMETER_2.to_raw();
    }
    let b = BarrierPtr::new(b);
    store_u32(field!(b, MinwineBarrier.total).addr(), total);
    store_u32(field!(b, MinwineBarrier.left).addr(), total);
    store_ptr(field!(b, MinwineBarrier.generation).addr(), 0);
    let zeroed = GuestSlice::from(field!(b, MinwineBarrier.zeroed));
    for i in 0..zeroed.len() {
        zeroed.set(i, 0);
    }
    NtStatus::SUCCESS.to_raw()
}

/// `BOOLEAN RtlBarrier(PRTL_BARRIER Barrier, ULONG Flags)`: wait for the
/// others; TRUE for the last thread to arrive.
#[unsafe(no_mangle)]
pub extern "system" fn RtlBarrier(b: Ptr, _flags: u32) -> u8 {
    let b = nt_types::wide(b);
    let b = BarrierPtr::new(b);
    let (left_at, generation_at) = (field!(b, MinwineBarrier.left).addr(), field!(b, MinwineBarrier.generation).addr());
    let generation = load_ptr(generation_at);
    let mut n = 0;
    loop {
        let left = load_u32(left_at);
        if left == 0 {
            // Not initialized, or already deleted: nothing to wait for.
            return 1;
        }
        if cas_u32(left_at, left, left - 1) {
            if left == 1 {
                store_u32(left_at, load_u32(field!(b, MinwineBarrier.total).addr()));
                fetch_add_ptr(generation_at, 1);
                RtlWakeAddressAll(nt_types::narrow(generation_at));
                return 1;
            }
            break;
        }
        backoff(&mut n);
    }
    while load_ptr(generation_at) == generation {
        wait_ptr(generation_at, generation);
    }
    0
}

/// `BOOLEAN RtlBarrierForDelete(PRTL_BARRIER Barrier, ULONG Flags)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlBarrierForDelete(b: Ptr, flags: u32) -> u8 {
    let b = nt_types::wide(b);
    RtlBarrier(nt_types::narrow(b), flags)
}

/// `NTSTATUS RtlDeleteBarrier(PRTL_BARRIER Barrier)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlDeleteBarrier(_b: Ptr) -> u32 {
    let _b = nt_types::wide(_b);
    NtStatus::SUCCESS.to_raw()
}

/// Wait for the 32-bit word at `word` to leave `seen` (critical sections).
pub(crate) fn wait_word(word: u64, seen: u32) {
    wait_u32(word, seen);
}
