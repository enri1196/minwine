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
//!   callers check their condition again. Nothing of the program's is read
//!   while a list is held (D1425).
//! - SRW locks, condition variables, run-once and barriers are words in
//!   guest memory waited on through the table. Critical sections
//!   ([`crate::critsec`]) and the heap locks ([`crate::heap`]) use it too.

use core::ffi::c_void;
use core::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use guest_common::atomic::Word;
use guest_common::field;
use guest_common::handle::Handle;
use guest_common::ptr::{FnPtr, GuestFn};
use guest_common::sync::{no_kill_enter, no_kill_leave, no_stop_enter, no_stop_leave, stop_pending};
use nt_types::abi::{ClientId, Peb, RtlCriticalSection, Teb, WaitNode};
use nt_types::{NtStatus, Ptr, wide};
use rtl::heap::RecursiveLock;

use crate::critsec::{RtlEnterCriticalSection, RtlLeaveCriticalSection};
use crate::except::RtlRaiseStatus;
use crate::ptr::{self, GuestPtr, GuestSlice, LoadSize, try_load};
use crate::stubs;
use crate::waitnode::{self, NodePtr, next_word};

/// The calling thread's id (`TEB.ClientId.UniqueThread`).
pub(crate) fn thread_id() -> u64 {
    wide(field!(field!(ptr::this_teb(), Teb.client_id), ClientId.unique_thread).read()) // raw-address: a thread id
}

/// Spin briefly, then give the processor away. Not through ntdll's own stub,
/// which runs the program's instrumentation callback: a thread that waits for a
/// list cannot be suspended, and the callback may wait for the one that wants to.
fn backoff(n: &mut u32) {
    *n += 1;
    if *n < 64 {
        core::hint::spin_loop();
    } else {
        guest_common::sync::yield_now();
    }
}

// ------------------------------------------------------------ the wait table

/// What a thread waits for: the address of a word, or one phase of a barrier,
/// which is no address of anything.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Key(u64);

impl Key {
    fn of<T>(word: GuestPtr<T>) -> Key {
        Key(word.addr()) // raw-address: the table's key is a number
    }

    /// The bits above every address, bit 63 among them, tell the phases apart.
    fn phase(barrier: BarrierPtr, phase: u32) -> Key {
        Key(barrier.addr() | (0x8000 | u64::from(phase)) << 48) // raw-address: the table's key is a number
    }

    /// What the wait is about, for the runtime.
    fn address(self) -> GuestPtr<c_void> {
        GuestPtr::new(self.0 & ((1 << 48) - 1)) // raw-address: the key packs it
    }

    /// Phases share a bucket: the hash is of the address's low bits.
    fn bucket(self) -> &'static Bucket {
        let h = (self.0 >> 3) ^ (self.0 >> 11) ^ (self.0 >> 19);
        &TABLE[h as usize % BUCKETS]
    }
}

/// A bucket of the wait table: a spin lock (held only to link and unlink
/// nodes) and the first waiter's node address. A thread that holds the lock
/// is not suspended or ended by another one before it lets go (D1106).
struct Bucket {
    lock: AtomicU32,
    head: AtomicU64,
}

const BUCKETS: usize = 128;
static TABLE: [Bucket; BUCKETS] = [const { Bucket { lock: AtomicU32::new(0), head: AtomicU64::new(0) } }; BUCKETS];

/// A bucket's list, whose lock this holds until it drops.
struct Waiters(&'static Bucket);

impl Bucket {
    fn lock(&'static self) -> Waiters {
        no_stop_enter();
        let mut n = 0;
        while self.lock.compare_exchange_weak(0, 1, Ordering::Acquire, Ordering::Relaxed).is_err() {
            backoff(&mut n);
        }
        Waiters(self)
    }
}

impl Drop for Waiters {
    fn drop(&mut self) {
        self.0.lock.store(0, Ordering::Release);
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

fn next_of(node: NodePtr) -> NodePtr {
    next_word(node).load()
}

fn prev_word(node: NodePtr) -> GuestPtr<NodePtr> {
    field!(node, WaitNode.prev).cast()
}

fn key_of(node: NodePtr) -> Key {
    Key(field!(node, WaitNode.address).load())
}

/// Is `node` in a bucket's list?
fn is_linked(node: NodePtr) -> bool {
    field!(node, WaitNode.linked).load() != 0
}

impl Waiters {
    fn first(&self) -> NodePtr {
        NodePtr::new(self.0.head.load(Ordering::Relaxed)) // raw-address: the head is an atomic, a number
    }

    /// Append `node` to the list (FIFO).
    fn link(&mut self, node: NodePtr) {
        field!(node, WaitNode.linked).store(1);
        next_word(node).store(NodePtr::null());
        let mut last = self.first();
        if last.is_null() {
            prev_word(node).store(NodePtr::null());
            self.0.head.store(node.addr(), Ordering::Relaxed); // raw-address: the head is an atomic, a number
            return;
        }
        while !next_of(last).is_null() {
            last = next_of(last);
        }
        next_word(last).store(node);
        prev_word(node).store(last);
    }

    /// Remove `node` from the list. From here on it is its thread's again.
    fn unlink(&mut self, node: NodePtr) {
        let (next, prev) = (next_of(node), prev_word(node).load());
        if prev.is_null() {
            self.0.head.store(next.addr(), Ordering::Relaxed); // raw-address: the head is an atomic, a number
        } else {
            next_word(prev).store(next);
        }
        if !next.is_null() {
            prev_word(next).store(prev);
        }
        field!(node, WaitNode.linked).store(0);
    }

    /// Unlink the first waiter for `key`, which that wakes; its thread id, or
    /// 0 if there was none. Guest thread ids are never 0. Nodes whose threads
    /// have ended go too.
    fn take(&mut self, key: Key) -> u64 {
        let mut at = self.first();
        while !at.is_null() {
            let next = next_of(at);
            if field!(at, WaitNode.ended).load() != 0 {
                self.unlink(at);
            } else if key_of(at) == key {
                let tid = field!(at, WaitNode.tid).load();
                self.unlink(at);
                return tid;
            }
            at = next;
        }
        0
    }
}

/// Take `node` out of whichever list it is in: the calling thread's own, or
/// one whose thread has ended.
pub(crate) fn take_out(node: NodePtr) {
    while is_linked(node) {
        let key = key_of(node);
        let mut waiters = key.bucket().lock();
        // The calling thread may have been sent into another wait and back
        // before it had the lock.
        if is_linked(node) && key_of(node) == key {
            waiters.unlink(node);
        }
    }
}

/// One wait of the calling thread, whose node is in the list of `key` until it
/// is woken or [`end`](Entry::end)s the wait. Code that runs on the thread meanwhile,
/// sent there by another thread or called by the instrumentation callback,
/// may wait too: the node is no longer this wait's then.
struct Entry {
    node: NodePtr,
    key: Key,
    /// The node's count of this wait.
    seq: u32,
}

impl Entry {
    /// Enter `node`, this thread's, for `key`. With `hands_on` another thread
    /// that ends this one lets it finish first (D1106), until [`no_kill_leave`].
    fn new(node: NodePtr, key: Key, hands_on: bool) -> Entry {
        Entry::in_list(Entry::list_without(node, key), node, key, hands_on)
    }

    /// The list of `key`, which `node`, this thread's, is not in, nor in another.
    fn list_without(node: NodePtr, key: Key) -> Waiters {
        let bucket = key.bucket();
        let mut waiters = bucket.lock();
        while is_linked(node) {
            // Left there by a wait another thread sent this one away from.
            drop(waiters);
            take_out(node);
            waiters = bucket.lock();
        }
        waiters
    }

    fn in_list(mut waiters: Waiters, node: NodePtr, key: Key, hands_on: bool) -> Entry {
        let count = field!(node, WaitNode.seq);
        let seq = count.load().wrapping_add(1);
        count.store(seq);
        field!(node, WaitNode.address).store(key.0);
        waiters.link(node);
        if hands_on {
            no_kill_enter();
        }
        Entry { node, key, seq }
    }

    /// Has another wait of this thread taken the node?
    fn is_lost(&self) -> bool {
        field!(self.node, WaitNode.seq).load() != self.seq
    }

    fn is_over(&self) -> bool {
        self.is_lost() || !is_linked(self.node)
    }

    /// Sleep until an alert or the timeout; an alert already pending on the
    /// thread's word needs no gateway call (D423).
    fn park(&self, timeout: GuestPtr<i64>) -> NtStatus {
        if guest_common::fastsync::take_alert(thread_id() as u32) {
            return NtStatus::ALERTED;
        }
        stubs::NtWaitForAlertByThreadId(self.key.address(), timeout)
    }

    /// Give the wait up. True if it was over already: a waker had taken the
    /// node, or a later wait has it.
    fn end(self) -> bool {
        if self.is_over() {
            return true;
        }
        let mut waiters = self.key.bucket().lock();
        let over = self.is_over();
        if !over {
            waiters.unlink(self.node);
        }
        over
    }
}

/// A word of the program's, or of ntdll's own, and the value that it is to
/// lose.
#[derive(Clone, Copy)]
struct Watched {
    address: GuestPtr<u8>,
    size: LoadSize,
    seen: u64,
}

impl Watched {
    /// Is the value another one? A fault is the caller's, as of any read.
    fn has_changed(self) -> bool {
        let now = match self.size {
            LoadSize::One => self.address.read_once().into(),
            LoadSize::Two => self.address.cast::<u16>().read_once().into(),
            LoadSize::Four => self.address.cast::<u32>().load().into(),
            LoadSize::Eight => self.address.cast::<u64>().load(),
        };
        now != self.seen
    }

    /// Wait while the value is there, until a wake or the timeout.
    /// `STATUS_SUCCESS` may come early.
    fn wait(self, timeout: GuestPtr<i64>) -> NtStatus {
        // Before anything is held or entered: these reads may fault.
        if self.has_changed() {
            return NtStatus::SUCCESS;
        }
        let node = waitnode::mine();
        if node.is_null() {
            // No memory for a node: a wait that ends early.
            stubs::NtYieldExecution();
            return NtStatus::SUCCESS;
        }
        let key = Key::of(self.address);
        let waiters = Entry::list_without(node, key);
        // A thread that changes the value from here on finds the node: it wakes
        // under the list's lock. This load runs no code of the program's, also
        // when it fails (see `ptr::loads`); a word that is gone ends the wait,
        // whose caller looks at it again.
        if try_load(self.address, self.size) != Some(self.seen) {
            return NtStatus::SUCCESS;
        }
        let entry = Entry::in_list(waiters, node, key, true);
        let status = entry.park(timeout);
        let woken = entry.end();
        if woken && stop_pending() {
            // Another thread ends this one, which will not use its wake-up:
            // the next waiter gets it.
            wake_one(key);
        }
        // Does not return in a thread that another one ends.
        no_kill_leave();
        if !woken && status == NtStatus::TIMEOUT { status } else { NtStatus::SUCCESS }
    }
}

/// `NTSTATUS RtlWaitOnAddress(volatile VOID *Address, PVOID CompareAddress, SIZE_T AddressSize,
/// PLARGE_INTEGER Timeout)`: wait while `*Address` equals `*CompareAddress`, until a wake or
/// the timeout. `STATUS_SUCCESS` may come early; `STATUS_TIMEOUT` on time-out.
#[unsafe(no_mangle)]
pub extern "system" fn RtlWaitOnAddress(
    address: GuestPtr<u8>,
    compare: GuestPtr<u8>,
    size: usize,
    timeout: GuestPtr<i64>,
) -> NtStatus {
    let Some(size) = LoadSize::new(size) else { return NtStatus::INVALID_PARAMETER };
    // Once: the program may change it while the thread waits.
    let seen = match size {
        LoadSize::One => compare.read_once().into(),
        LoadSize::Two => compare.cast::<u16>().read_once().into(),
        LoadSize::Four => compare.cast::<u32>().read_once().into(),
        LoadSize::Eight => compare.cast::<u64>().read_once(),
    };
    Watched { address, size, seen }.wait(timeout)
}

/// A word that ntdll itself waits for.
pub(crate) trait Waited: Word + Into<u64> {
    const SIZE: LoadSize;
}

impl Waited for u32 {
    const SIZE: LoadSize = LoadSize::Four;
}

impl Waited for u64 {
    const SIZE: LoadSize = LoadSize::Eight;
}

/// Wait while `word` is `seen`, as [`RtlWaitOnAddress`] does.
pub(crate) fn wait_while<T: Waited>(word: GuestPtr<T>, seen: T, timeout: GuestPtr<i64>) -> NtStatus {
    Watched { address: word.cast(), size: T::SIZE, seen: seen.into() }.wait(timeout)
}

/// [`wait_while`] with no timeout.
pub(crate) fn wait_changed<T: Waited>(word: GuestPtr<T>, seen: T) {
    wait_while(word, seen, GuestPtr::null());
}

fn alert(tid: u64) {
    stubs::NtAlertThreadByThreadId(Handle::from_wide(tid));
}

/// `RtlWakeAddressSingle`'s path: one waiter, its id kept in a register.
/// Waiters are unlinked under the bucket lock and alerted after it: the alert
/// is a runtime call and a futex wake, and parking threads would otherwise
/// spin on the lock for its whole length.
#[inline(never)]
fn wake_one(key: Key) {
    let tid = key.bucket().lock().take(key);
    if tid != 0 {
        alert(tid);
    }
}

/// `RtlWakeAddressAll`'s path: up to 16 waiters per pass under the lock,
/// alerted after it, until none is left. Nothing at `key`'s address is read.
#[inline(never)]
fn wake_all(key: Key) {
    let bucket = key.bucket();
    loop {
        let mut tids = [0u64; 16];
        let mut n = 0;
        let mut waiters = bucket.lock();
        while n < tids.len() {
            match waiters.take(key) {
                0 => break,
                tid => {
                    tids[n] = tid;
                    n += 1;
                }
            }
        }
        drop(waiters);
        tids[..n].iter().for_each(|&tid| alert(tid));
        if n < tids.len() {
            return;
        }
    }
}

/// `VOID RtlWakeAddressSingle(PVOID Address)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlWakeAddressSingle(address: GuestPtr<c_void>) {
    wake_one(Key::of(address))
}

/// `VOID RtlWakeAddressAll(PVOID Address)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlWakeAddressAll(address: GuestPtr<c_void>) {
    wake_all(Key::of(address))
}

/// `VOID RtlWakeAddressSingleNoFence(PVOID Address)`: the same here (the
/// table's lock orders it anyway).
#[unsafe(no_mangle)]
pub extern "system" fn RtlWakeAddressSingleNoFence(address: GuestPtr<c_void>) {
    wake_one(Key::of(address))
}

/// `VOID RtlWakeAddressAllNoFence(PVOID Address)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlWakeAddressAllNoFence(address: GuestPtr<c_void>) {
    wake_all(Key::of(address))
}

/// Wake the first thread that waits on `word`.
pub(crate) fn wake_word<T>(word: GuestPtr<T>) {
    wake_one(Key::of(word))
}

/// Wake every thread that waits on `word`, of which only the address counts.
pub(crate) fn wake_word_all<T>(word: GuestPtr<T>) {
    wake_all(Key::of(word))
}

// ------------------------------------------------------------ internal locks

fn owner_word(lock: GuestPtr<RecursiveLock>) -> GuestPtr<u64> {
    field!(lock, RecursiveLock.owner).cast()
}

fn count_word(lock: GuestPtr<RecursiveLock>) -> GuestPtr<u64> {
    field!(lock, RecursiveLock.count).cast()
}

/// A [`RecursiveLock`] at `lock`: the owner's thread id (bit 0 set while
/// threads wait) and the recursion count. The heap locks and the
/// resource-satellite static. Its words are reached by their fields'
/// addresses, with the atomics they had before.
///
/// Only the owner reads or writes the count, so its stores need no full
/// barrier: the acquiring CAS and the releasing swap of the owner word
/// order them for the next owner.
pub(crate) fn lock_recursive(lock: GuestPtr<RecursiveLock>) {
    let (word, count) = (owner_word(lock), count_word(lock));
    let me = thread_id();
    if word.load() & !3 == me {
        count.store_release(count.load() + 1);
        return;
    }
    if !word.compare_exchange(0, me) {
        loop {
            let v = word.load();
            // After a wait, take it as contended, so no wake is lost.
            if v == 0 {
                if word.compare_exchange(0, me | 1) {
                    break;
                }
                continue;
            }
            if v & 1 == 0 && !word.compare_exchange(v, v | 1) {
                continue;
            }
            // At the process's exit its owner is gone (D1106).
            crate::exit::about_to_wait();
            wait_changed(word, v | 1);
        }
    }
    count.store_release(1);
}

/// Tries at something that only yield, before those a millisecond apart.
pub(crate) const YIELDS: u32 = 32;

/// Wait a little before the next try at something that nobody wakes us for,
/// `tries` of which have failed.
pub(crate) fn pause(tries: &mut u32) {
    if *tries < YIELDS {
        *tries += 1;
        stubs::NtYieldExecution();
    } else {
        let mut ms = -10_000i64;
        stubs::NtDelayExecution(0, GuestPtr::of(&mut ms));
    }
}

/// [`lock_recursive`] if that needs no waiting.
pub(crate) fn try_lock_recursive(lock: GuestPtr<RecursiveLock>) -> bool {
    let (word, count) = (owner_word(lock), count_word(lock));
    let me = thread_id();
    let v = word.load();
    if v != 0 && v & !3 != me {
        return false;
    }
    if v == 0 && !word.compare_exchange(0, me) {
        return false;
    }
    count.store_release(if v == 0 { 1 } else { count.load() + 1 });
    true
}

/// The thread that holds `lock`, 0 for none.
pub(crate) fn recursive_owner(lock: GuestPtr<RecursiveLock>) -> u64 {
    owner_word(lock).load() & !3
}

/// Release one level of [`lock_recursive`]. False if the caller does not
/// hold it.
pub(crate) fn unlock_recursive(lock: GuestPtr<RecursiveLock>) -> bool {
    let (word, count) = (owner_word(lock), count_word(lock));
    if word.load() & !3 != thread_id() {
        return false;
    }
    let depth = count.load();
    if depth > 1 {
        count.store_release(depth - 1);
        return true;
    }
    count.store_release(0);
    if word.swap(0) & 1 != 0 {
        wake_word(word);
    }
    true
}

// ------------------------------------------------------------ SRW locks

/// `RTL_SRWLOCK`, in the program's memory: [`SrwState`] in a pointer.
#[repr(transparent)]
pub struct SrwLock(Bits);

/// The word of a lock, a condition variable or a run-once block: as wide as a
/// pointer, with bits of its own.
type Bits = Ptr; // raw-address: bits and counts

/// What an SRW lock's word says: bit 0 held exclusively, bit 1 threads wait,
/// the rest the number of shared holders (in units of 4). Not recursive, as on
/// Windows. Readers wait while a writer waits, so writers are not starved.
#[derive(Clone, Copy)]
struct SrwState(Bits);

impl SrwState {
    const FREE: SrwState = SrwState(0);
    const LOCKED: Bits = 1;
    const WAITING: Bits = 2;
    const SHARED: Bits = 4;

    /// Does nobody hold it?
    fn is_free(self) -> bool {
        self.0 & !SrwState::WAITING == 0
    }

    fn has_waiters(self) -> bool {
        self.0 & SrwState::WAITING != 0
    }

    /// May a reader take the lock? Not while a writer holds it, nor while
    /// threads wait behind readers (a writer, most likely).
    fn lets_readers_in(self) -> bool {
        self.0 & SrwState::LOCKED == 0 && (!self.has_waiters() || !self.is_shared())
    }

    /// Do readers hold it?
    fn is_shared(self) -> bool {
        self.0 >= SrwState::SHARED
    }

    fn locked(self) -> SrwState {
        SrwState(self.0 | SrwState::LOCKED)
    }

    fn waited(self) -> SrwState {
        SrwState(self.0 | SrwState::WAITING)
    }

    fn one_more(self) -> SrwState {
        SrwState(self.0 + SrwState::SHARED)
    }

    fn one_less(self) -> SrwState {
        SrwState(self.0 - SrwState::SHARED)
    }
}

/// The lock's word.
fn state(l: GuestPtr<SrwLock>) -> GuestPtr<Bits> {
    l.cast()
}

fn change(l: GuestPtr<SrwLock>, from: SrwState, to: SrwState) -> bool {
    state(l).compare_exchange(from.0, to.0)
}

/// `VOID RtlInitializeSRWLock(PRTL_SRWLOCK SRWLock)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlInitializeSRWLock(l: GuestPtr<SrwLock>) {
    state(l).store(SrwState::FREE.0);
}

/// How long an SRW acquisition polls a held lock before it announces a
/// wait: a critical section's default spin (D108, D324).
const SRW_SPINS: u32 = 256;

/// Poll `l` until `free` holds for its state, for at most [`SRW_SPINS`]
/// rounds on a multiprocessor; reading only, so the holder keeps its line.
/// True if it became free.
fn srw_spin(l: GuestPtr<SrwLock>, free: impl Fn(SrwState) -> bool) -> bool {
    if field!(ptr::peb(), Peb.number_of_processors).read() <= 1 {
        return false;
    }
    for _ in 0..SRW_SPINS {
        if free(SrwState(state(l).load())) {
            return true;
        }
        core::hint::spin_loop();
    }
    false
}

/// Take `l` once `free` holds for its state, which `taken` changes. A held lock is
/// polled briefly before the wait is announced (D324): one freed meanwhile
/// is taken without a sleep, and its holder's release wakes nobody.
#[inline(always)]
fn acquire(l: GuestPtr<SrwLock>, free: fn(SrwState) -> bool, taken: fn(SrwState) -> SrwState) {
    let mut spun = false;
    loop {
        let v = SrwState(state(l).load());
        if free(v) {
            if change(l, v, taken(v)) {
                return;
            }
            continue;
        }
        if !spun {
            spun = true;
            if srw_spin(l, free) {
                continue;
            }
        }
        if !v.has_waiters() && !change(l, v, v.waited()) {
            continue;
        }
        wait_changed(state(l), v.waited().0);
    }
}

/// `VOID RtlAcquireSRWLockExclusive(PRTL_SRWLOCK SRWLock)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlAcquireSRWLockExclusive(l: GuestPtr<SrwLock>) {
    acquire(l, SrwState::is_free, SrwState::locked)
}

/// `VOID RtlAcquireSRWLockShared(PRTL_SRWLOCK SRWLock)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlAcquireSRWLockShared(l: GuestPtr<SrwLock>) {
    acquire(l, SrwState::lets_readers_in, SrwState::one_more)
}

/// `VOID RtlReleaseSRWLockExclusive(PRTL_SRWLOCK SRWLock)`: also of a lock
/// that nobody holds, which it leaves free. Windows raises nothing there
/// either, but nobody can take the lock any more (native run A14).
#[unsafe(no_mangle)]
pub extern "system" fn RtlReleaseSRWLockExclusive(l: GuestPtr<SrwLock>) {
    if SrwState(state(l).swap(SrwState::FREE.0)).has_waiters() {
        wake_word_all(l);
    }
}

/// `VOID RtlReleaseSRWLockShared(PRTL_SRWLOCK SRWLock)`: raises
/// `STATUS_RESOURCE_NOT_OWNED` for a lock that nobody holds.
#[unsafe(no_mangle)]
pub extern "system" fn RtlReleaseSRWLockShared(l: GuestPtr<SrwLock>) {
    loop {
        let v = SrwState(state(l).load());
        if !v.is_shared() {
            return release_unshared(l, v);
        }
        let left = v.one_less();
        if left.is_free() {
            // The last holder: whoever waits may go now.
            if change(l, v, SrwState::FREE) {
                if v.has_waiters() {
                    wake_word_all(l);
                }
                return;
            }
        } else if change(l, v, left) {
            return;
        }
    }
}

/// The SRW functions for guest-common's lock types, which have a lock's address: the
/// locks of ntdll's own data and of the objects it gives out (D1427). No heap memory
/// is taken or freed, no NT call made and nothing of the program's touched while one
/// is held.
mod own {
    use super::{GuestPtr, SrwLock};

    fn at(lock: u64) -> GuestPtr<SrwLock> {
        GuestPtr::new(lock) // raw-address: `rtl`'s locks have numbers
    }

    pub(super) fn enter(lock: u64) {
        super::RtlAcquireSRWLockExclusive(at(lock));
    }

    pub(super) fn leave(lock: u64) {
        super::RtlReleaseSRWLockExclusive(at(lock));
    }

    pub(super) fn enter_shared(lock: u64) {
        super::RtlAcquireSRWLockShared(at(lock));
    }

    pub(super) fn leave_shared(lock: u64) {
        super::RtlReleaseSRWLockShared(at(lock));
    }
}

guest_common::srw_locks!(own::enter, own::leave, own::enter_shared, own::leave_shared);

/// An [`RwLock`] held to change its value.
pub(crate) type WriteGuard<'a, T> = guest_common::sync::WriteGuard<'a, T, SrwLocks>;

/// [`RtlReleaseSRWLockShared`] of a lock that has no readers. One held
/// exclusively is given back all the same: Windows raises nothing then (native
/// run A14), and counts it wrong.
#[cold]
fn release_unshared(l: GuestPtr<SrwLock>, v: SrwState) {
    if v.is_free() { RtlRaiseStatus(NtStatus::RESOURCE_NOT_OWNED) } else { RtlReleaseSRWLockExclusive(l) }
}

/// `BOOLEAN RtlTryAcquireSRWLockExclusive(PRTL_SRWLOCK SRWLock)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlTryAcquireSRWLockExclusive(l: GuestPtr<SrwLock>) -> u8 {
    let v = SrwState(state(l).load());
    (v.is_free() && change(l, v, v.locked())).into()
}

/// `BOOLEAN RtlTryAcquireSRWLockShared(PRTL_SRWLOCK SRWLock)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlTryAcquireSRWLockShared(l: GuestPtr<SrwLock>) -> u8 {
    loop {
        let v = SrwState(state(l).load());
        if !v.lets_readers_in() {
            return 0;
        }
        if change(l, v, v.one_more()) {
            return 1;
        }
    }
}

/// `VOID RtlAcquireReleaseSRWLockExclusive(PRTL_SRWLOCK SRWLock)`: wait
/// until the lock can be held exclusively, then leave it free.
#[unsafe(no_mangle)]
pub extern "system" fn RtlAcquireReleaseSRWLockExclusive(l: GuestPtr<SrwLock>) {
    RtlAcquireSRWLockExclusive(l);
    RtlReleaseSRWLockExclusive(l);
}

/// `VOID RtlConvertSRWLockExclusiveToShared(PRTL_SRWLOCK SRWLock)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlConvertSRWLockExclusiveToShared(l: GuestPtr<SrwLock>) {
    if SrwState(state(l).swap(SrwState::FREE.one_more().0)).has_waiters() {
        wake_word_all(l);
    }
}

/// `BOOLEAN RtlTryConvertSRWLockSharedToExclusiveOrRelease(PRTL_SRWLOCK SRWLock)`: exclusive
/// if the caller is the only holder; otherwise its shared hold is released.
#[unsafe(no_mangle)]
pub extern "system" fn RtlTryConvertSRWLockSharedToExclusiveOrRelease(l: GuestPtr<SrwLock>) -> u8 {
    let v = SrwState(state(l).load());
    if v.is_shared() && v.one_less().is_free() && change(l, v, v.one_less().locked()) {
        return 1;
    }
    RtlReleaseSRWLockShared(l);
    0
}

// ------------------------------------------------------------ condition variables

/// `RTL_CONDITION_VARIABLE`, in the program's memory: a count of its wakes. A
/// sleeper waits for it to move.
#[repr(transparent)]
pub struct ConditionVariable(Bits);

/// `CONDITION_VARIABLE_LOCKMODE_SHARED`.
const LOCKMODE_SHARED: u32 = 1;

fn wakes(cv: GuestPtr<ConditionVariable>) -> GuestPtr<Bits> {
    cv.cast()
}

/// `VOID RtlInitializeConditionVariable(PRTL_CONDITION_VARIABLE ConditionVariable)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlInitializeConditionVariable(cv: GuestPtr<ConditionVariable>) {
    wakes(cv).store(0);
}

/// Sleep until `cv`'s next wake or the timeout, `lock` given back with
/// `release` meanwhile.
fn sleep_on<L>(
    cv: GuestPtr<ConditionVariable>,
    lock: GuestPtr<L>,
    timeout: GuestPtr<i64>,
    release: impl FnOnce(GuestPtr<L>),
    acquire: impl FnOnce(GuestPtr<L>),
) -> NtStatus {
    let seen = wakes(cv).load();
    release(lock);
    let status = wait_while(wakes(cv), seen, timeout);
    acquire(lock);
    status
}

/// `NTSTATUS RtlSleepConditionVariableCS(PRTL_CONDITION_VARIABLE ConditionVariable,
/// PRTL_CRITICAL_SECTION CriticalSection, PLARGE_INTEGER Timeout)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlSleepConditionVariableCS(
    cv: GuestPtr<ConditionVariable>,
    section: GuestPtr<RtlCriticalSection>,
    timeout: GuestPtr<i64>,
) -> NtStatus {
    let (release, acquire) = (|s| _ = RtlLeaveCriticalSection(s), |s| _ = RtlEnterCriticalSection(s));
    sleep_on(cv, section, timeout, release, acquire)
}

/// `NTSTATUS RtlSleepConditionVariableSRW(PRTL_CONDITION_VARIABLE ConditionVariable,
/// PRTL_SRWLOCK SRWLock, PLARGE_INTEGER Timeout, ULONG Flags)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlSleepConditionVariableSRW(
    cv: GuestPtr<ConditionVariable>,
    l: GuestPtr<SrwLock>,
    timeout: GuestPtr<i64>,
    flags: u32,
) -> NtStatus {
    match flags {
        0 => sleep_on(cv, l, timeout, |l| RtlReleaseSRWLockExclusive(l), |l| RtlAcquireSRWLockExclusive(l)),
        LOCKMODE_SHARED => sleep_on(cv, l, timeout, |l| RtlReleaseSRWLockShared(l), |l| RtlAcquireSRWLockShared(l)),
        _ => NtStatus::INVALID_PARAMETER_4,
    }
}

/// `VOID RtlWakeConditionVariable(PRTL_CONDITION_VARIABLE ConditionVariable)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlWakeConditionVariable(cv: GuestPtr<ConditionVariable>) {
    wakes(cv).fetch_add(1);
    wake_word(cv);
}

/// `VOID RtlWakeAllConditionVariable(PRTL_CONDITION_VARIABLE ConditionVariable)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlWakeAllConditionVariable(cv: GuestPtr<ConditionVariable>) {
    wakes(cv).fetch_add(1);
    wake_word_all(cv);
}

// ------------------------------------------------------------ run once

/// `RTL_RUN_ONCE`, in the program's memory: a [`Once`] in a pointer.
#[repr(transparent)]
pub struct RunOnce(Bits);

/// The state in the low two bits of an `RTL_RUN_ONCE`; a completed one keeps
/// its context in the rest.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Once {
    New,
    /// One thread initializes, and the others wait.
    Pending,
    /// Any number of threads initialize.
    AsyncPending,
    Done(GuestPtr<c_void>),
}

impl Once {
    const CONTEXT: u64 = !3;

    fn load(once: GuestPtr<RunOnce>) -> Once {
        let v = wide(once.cast::<Bits>().load()); // raw-address: the lock's word: a pointer's size, but bits
        match v & 3 {
            0 => Once::New,
            1 => Once::Pending,
            2 => Once::Done(GuestPtr::new(v & Once::CONTEXT)), // raw-address: the lock's word: a pointer's size, but bits
            _ => Once::AsyncPending,
        }
    }

    fn word(self) -> Bits {
        match self {
            Once::New => 0,
            Once::Pending => 1,
            Once::Done(context) => context.arg() | 2,
            Once::AsyncPending => 3,
        }
    }

    /// `to` in place of this state.
    fn change(self, once: GuestPtr<RunOnce>, to: Once) -> bool {
        once.cast::<Bits>().compare_exchange(self.word(), to.word())
    }

    /// The thread that initializes says how it went, and the others go on.
    fn settle(self, once: GuestPtr<RunOnce>) {
        once.cast::<Bits>().store(self.word());
        wake_word_all(once);
    }
}

/// `RTL_RUN_ONCE_CHECK_ONLY`, `_ASYNC`, `_INIT_FAILED`.
const RUN_ONCE_CHECK_ONLY: u32 = 1;
const RUN_ONCE_ASYNC: u32 = 2;
const RUN_ONCE_INIT_FAILED: u32 = 4;

/// `VOID RtlRunOnceInitialize(PRTL_RUN_ONCE RunOnce)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlRunOnceInitialize(once: GuestPtr<RunOnce>) {
    once.cast::<Bits>().store(Once::New.word());
}

/// `NTSTATUS RtlRunOnceBeginInitialize(PRTL_RUN_ONCE RunOnce, ULONG Flags, PVOID *Context)`:
/// `STATUS_SUCCESS` (done, with the context) or `STATUS_PENDING` (the caller initializes).
/// The statuses are those of native run A14.
#[unsafe(no_mangle)]
pub extern "system" fn RtlRunOnceBeginInitialize(
    once: GuestPtr<RunOnce>,
    flags: u32,
    context: GuestPtr<GuestPtr<c_void>>,
) -> NtStatus {
    let (check, pending) = match flags {
        0 => (false, Once::Pending),
        RUN_ONCE_CHECK_ONLY => (true, Once::Pending),
        RUN_ONCE_ASYNC => (false, Once::AsyncPending),
        _ => return NtStatus::INVALID_PARAMETER_2,
    };
    loop {
        match Once::load(once) {
            Once::Done(kept) => {
                if !context.is_null() {
                    context.write(kept);
                }
                return NtStatus::SUCCESS;
            }
            _ if check => return NtStatus::UNSUCCESSFUL,
            Once::New => {
                if Once::New.change(once, pending) {
                    return NtStatus::PENDING;
                }
            }
            other if other != pending => return NtStatus::INVALID_PARAMETER_2,
            Once::AsyncPending => return NtStatus::PENDING,
            other => wait_changed(once.cast::<Bits>(), other.word()),
        }
    }
}

/// `NTSTATUS RtlRunOnceComplete(PRTL_RUN_ONCE RunOnce, ULONG Flags, PVOID Context)`. That
/// one completed already is `STATUS_UNSUCCESSFUL` without `RTL_RUN_ONCE_ASYNC`
/// too is inferred.
#[unsafe(no_mangle)]
pub extern "system" fn RtlRunOnceComplete(once: GuestPtr<RunOnce>, flags: u32, context: GuestPtr<c_void>) -> NtStatus {
    if !matches!(flags, 0 | RUN_ONCE_ASYNC | RUN_ONCE_INIT_FAILED) {
        return NtStatus::INVALID_PARAMETER_2;
    }
    let low = context.addr() & !Once::CONTEXT; // raw-address: the word has two bits of its own
    if low != 0 {
        return NtStatus::INVALID_PARAMETER_3;
    }
    match (Once::load(once), flags) {
        (Once::New | Once::Done(_), _) => NtStatus::UNSUCCESSFUL,
        (Once::Pending, 0) => {
            Once::Done(context).settle(once);
            NtStatus::SUCCESS
        }
        (Once::Pending, RUN_ONCE_INIT_FAILED) => {
            Once::New.settle(once);
            NtStatus::SUCCESS
        }
        (Once::AsyncPending, RUN_ONCE_ASYNC) => {
            // Of several threads that initialized, the first one's counts.
            let first = Once::AsyncPending.change(once, Once::Done(context));
            if first { NtStatus::SUCCESS } else { NtStatus::UNSUCCESSFUL }
        }
        _ => NtStatus::INVALID_PARAMETER_2,
    }
}

/// `RTL_RUN_ONCE_INIT_FN`: a `ULONG`, not 0 when it has initialized.
type RunOnceInit = extern "system" fn(GuestPtr<RunOnce>, GuestPtr<c_void>, GuestPtr<GuestPtr<c_void>>) -> u32;

/// `NTSTATUS RtlRunOnceExecuteOnce(PRTL_RUN_ONCE RunOnce, PRTL_RUN_ONCE_INIT_FN InitFn,
/// PVOID Parameter, PVOID *Context)`: run `InitFn(RunOnce, Parameter, &Context)` once; its
/// non-zero result completes the initialization.
#[unsafe(no_mangle)]
pub extern "system" fn RtlRunOnceExecuteOnce(
    once: GuestPtr<RunOnce>,
    init: FnPtr<RunOnceInit>,
    parameter: GuestPtr<c_void>,
    context: GuestPtr<GuestPtr<c_void>>,
) -> NtStatus {
    let status = RtlRunOnceBeginInitialize(once, 0, context);
    if status != NtStatus::PENDING {
        return status;
    }
    let mut made = GuestPtr::null();
    let init = GuestFn::<RunOnceInit>::new(init.addr()); // raw-address: NULL is called, and faults
    if init.call((once, parameter, GuestPtr::of(&mut made))) == 0 {
        RtlRunOnceComplete(once, RUN_ONCE_INIT_FAILED, GuestPtr::null());
        return NtStatus::UNSUCCESSFUL;
    }
    let status = RtlRunOnceComplete(once, 0, made);
    if status == NtStatus::SUCCESS && !context.is_null() {
        context.write(made);
    }
    status
}

// ------------------------------------------------------------ barriers

nt_types::abi_struct! {
    #[layout(size = 32, x86 = 20, no_padding)]
    /// minwine's own barrier, in the program's 32-byte `RTL_BARRIER`
    /// (`SYNCHRONIZATION_BARRIER`, 20 bytes on x86): the thread count, a
    /// [`Phase`], and words `RtlInitBarrier` zeroes. These are not phnt's
    /// `RTL_BARRIER` fields (`Barrier`, `LeftBarrier`, `WaitEvent[2]`,
    /// `TotalProcessors`, `Spins`): the structure is opaque to programs, which only
    /// allocate its 32 bytes (the step 7 audit's §D "Surprises"). In the
    /// program's memory and shared by its threads: reached only through field
    /// projections (D688 rule 1).
    ///
    /// A thread may delete the barrier and free its memory as soon as its own
    /// `RtlBarrier` has returned (Learn, `DeleteSynchronizationBarrier`), so
    /// one that has counted itself in reads nothing of it any more (D1425).
    #[repr(C)]
    pub struct Barrier {
        total: u32 = 0 | 0,
        phase: u32 = 4 | 4,
        zeroed: [u32; nt_types::pick(6, 3)] = 8 | 8,
    }
}

type BarrierPtr = GuestPtr<Barrier>;

/// How far a barrier is: the threads still to come in the low 20 bits, more than
/// a process can have, and the number of the phase in the other 12. One word,
/// so that the last thread of a phase starts the next one as it ends this.
#[derive(Clone, Copy)]
struct Phase(u32);

impl Phase {
    const LEFT_BITS: u32 = 20;
    const LEFT: u32 = (1 << Phase::LEFT_BITS) - 1;

    fn new(number: u32, total: u32) -> Phase {
        Phase(number << Phase::LEFT_BITS | total.min(Phase::LEFT))
    }

    fn left(self) -> u32 {
        self.0 & Phase::LEFT
    }

    fn number(self) -> u32 {
        self.0 >> Phase::LEFT_BITS
    }
}

/// `NTSTATUS RtlInitBarrier(PRTL_BARRIER Barrier, ULONG TotalThreads, ULONG SpinCount)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlInitBarrier(b: BarrierPtr, total: u32, _spin: u32) -> NtStatus {
    if total == 0 {
        return NtStatus::INVALID_PARAMETER_2;
    }
    field!(b, Barrier.total).store(total);
    field!(b, Barrier.phase).store(Phase::new(0, total).0);
    GuestSlice::from(field!(b, Barrier.zeroed)).fill(0);
    NtStatus::SUCCESS
}

/// `BOOLEAN RtlBarrier(PRTL_BARRIER Barrier, ULONG Flags)`: wait for the
/// others; TRUE for the last thread to arrive.
#[unsafe(no_mangle)]
pub extern "system" fn RtlBarrier(b: BarrierPtr, _flags: u32) -> u8 {
    let word = field!(b, Barrier.phase);
    loop {
        let phase = Phase(word.load());
        match phase.left() {
            // Not initialized: nothing to wait for.
            0 => return 1,
            1 => {
                let next = Phase::new(phase.number() + 1, field!(b, Barrier.total).load());
                if word.compare_exchange(phase.0, next.0) {
                    // Every other thread of the phase was in the list before
                    // it counted itself in.
                    wake_all(Key::phase(b, phase.number()));
                    return 1;
                }
            }
            _ => {
                if arrive(b, phase) {
                    return 0;
                }
            }
        }
    }
}

/// Count this thread in as one of `phase`'s, not the last, and wait for the
/// phase's end. False, at once, if the barrier is not at `phase` any more.
fn arrive(b: BarrierPtr, phase: Phase) -> bool {
    let word = field!(b, Barrier.phase);
    let node = waitnode::mine();
    if node.is_null() {
        // No memory for a node: watch the barrier instead.
        if !word.compare_exchange(phase.0, phase.0 - 1) {
            return false;
        }
        while !has_ended(b, phase) {
            stubs::NtYieldExecution();
        }
        return true;
    }
    let key = Key::phase(b, phase.number());
    // The last thread takes the node out and wakes this one, for which the
    // barrier may be gone by then.
    let mut entry = Entry::new(node, key, false);
    if !word.compare_exchange(phase.0, phase.0 - 1) {
        entry.end();
        return false;
    }
    loop {
        entry.park(GuestPtr::null());
        if entry.is_lost() {
            // Another wait of this thread had the node, and the wake-up may
            // have come meanwhile.
            entry = Entry::new(node, key, false);
            if has_ended(b, phase) {
                entry.end();
                return true;
            }
        } else if entry.is_over() {
            return true;
        }
    }
}

/// Has the barrier left `phase`? One whose memory is gone has.
fn has_ended(b: BarrierPtr, phase: Phase) -> bool {
    try_load(field!(b, Barrier.phase).cast(), LoadSize::Four)
        .is_none_or(|now| Phase(now as u32).number() != phase.number())
}

/// `BOOLEAN RtlBarrierForDelete(PRTL_BARRIER Barrier, ULONG Flags)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlBarrierForDelete(b: BarrierPtr, flags: u32) -> u8 {
    RtlBarrier(b, flags)
}

/// `NTSTATUS RtlDeleteBarrier(PRTL_BARRIER Barrier)`: nothing is left to end,
/// see [`Barrier`].
#[unsafe(no_mangle)]
pub extern "system" fn RtlDeleteBarrier(_b: BarrierPtr) -> NtStatus {
    NtStatus::SUCCESS
}
