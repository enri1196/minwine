//! Guest threads in the runtime (M6, D71 to D75): what the runtime keeps
//! per thread, the loader lock, and how the process's end is reported.
//!
//! - [`ThreadInfo`]: a guest thread's ids, TEB, park state (D72) and alert
//!   word (`NtWaitForAlertByThreadId`, D73), in the [`ThreadTable`]. With
//!   the fast-sync arena, the alert word is the thread's word there, which
//!   guest code also changes (D423).
//! - [`Current`]: the calling thread's own gateway, `CallCtx` and guest
//!   caller, in a thread-local; a thread without one (unit tests, the
//!   runtime's setup) uses the runtime's defaults.
//! - [`LoaderLock`]: re-entrant, owned by a guest thread id, held across
//!   loads, unloads, shutdown and thread attach and detach (D73).
//! - [`ProcessEnd`]: the first thread that ends the process records how;
//!   `run_guest` waits for it.

use std::cell::RefCell;
use std::mem::offset_of;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

use gateway::{CallCtx, NtGateway};
use guest_mem::{GuestMemory, MemError};
use nt_types::abi::Teb;
use sys::park::ParkState;

use crate::RunError;
use crate::dispatch::GuestCaller;

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

/// A guest thread, as the runtime knows it.
#[derive(Debug)]
pub struct ThreadInfo {
    pub tid: u32,
    pub teb: u64,
    pub(crate) callbacks_attached: AtomicBool,
    /// The host thread id, once the thread runs (0 before).
    host_tid: AtomicU32,
    pub park: Arc<ParkState>,
    /// 1 when an alert is pending (`NtAlertThreadByThreadId`), else 0;
    /// while the thread has no word in the arena.
    alert: AtomicU32,
    /// Its alert word in the fast-sync arena (D423), once claimed: from then
    /// on its alerts are there.
    fast_alert: OnceLock<(Arc<nt_layer::fastsync::Arena>, usize)>,
}

impl ThreadInfo {
    pub fn new(tid: u32, teb: u64) -> Arc<ThreadInfo> {
        let t = Arc::new(ThreadInfo {
            tid,
            teb,
            callbacks_attached: AtomicBool::new(true),
            host_tid: AtomicU32::new(0),
            park: Arc::new(ParkState::default()),
            alert: AtomicU32::new(0),
            fast_alert: OnceLock::new(),
        });
        // A thread that another one ends wakes from an alert wait (D1106).
        let me = Arc::downgrade(&t);
        t.park.on_kill(Box::new(move || {
            if let Some(t) = me.upgrade() {
                t.alert();
            }
        }));
        t
    }

    /// The host thread now running this guest thread.
    pub fn set_host_tid(&self, tid: u32) {
        self.host_tid.store(tid, Ordering::Release);
    }

    /// The host thread running this guest thread, 0 before it runs.
    pub fn host_tid(&self) -> u32 {
        self.host_tid.load(Ordering::Acquire)
    }

    /// Move the thread's alerts to word `i` of `arena`, which it has
    /// claimed (D423); an alert pending in the host goes along. Before the
    /// thread runs, or while it cannot wait (process start).
    fn use_fast_alert(&self, arena: Arc<nt_layer::fastsync::Arena>, i: usize) {
        if self.alert.swap(0, Ordering::AcqRel) == 1 {
            arena.alert_word(i).fetch_or(nt_types::fastsync::ALERTED, Ordering::SeqCst);
        }
        let _ = self.fast_alert.set((arena, i));
    }

    /// `NtAlertThreadByThreadId`: wake the thread, or let its next wait
    /// return at once. On the arena word (D423), the futex is woken only for
    /// a thread asleep on it: guest code sets the alert itself otherwise.
    ///
    /// The word is changed only while it is still this thread's. A caller
    /// may hold the thread after it left the table, which released its word
    /// (to 0, or to another thread that claimed the index since): the alert
    /// goes with the thread. An unconditional OR there left `ALERTED` on a
    /// free word, which no thread could claim again.
    pub fn alert(&self) {
        if let Some((arena, i)) = self.fast_alert.get() {
            use nt_types::fastsync::{ALERT_TID_MASK, ALERTED, SLEEPING};
            let w = arena.alert_word(*i);
            let mut cur = w.load(Ordering::SeqCst);
            while cur & ALERT_TID_MASK == self.tid as u64 {
                match w.compare_exchange(cur, cur | ALERTED, Ordering::SeqCst, Ordering::SeqCst) {
                    Ok(_) => {
                        if cur & SLEEPING != 0 {
                            sys::futex::wake(arena.alert_futex(*i), 1);
                        }
                        return;
                    }
                    Err(now) => cur = now,
                }
            }
            return;
        }
        self.alert.store(1, Ordering::Release);
        sys::futex::wake(&self.alert, 1);
    }

    /// `NtWaitForAlertByThreadId`: consume an alert, waiting for one until
    /// `deadline`. True if alerted, false on timeout. A thread that another
    /// one ends does not wait (D1106); the alert its end sends covers the
    /// time after this check.
    pub fn wait_for_alert(&self, deadline: Option<Instant>) -> bool {
        if self.park.killed().is_some() {
            return true;
        }
        if let Some((arena, i)) = self.fast_alert.get() {
            return Self::wait_for_fast_alert(arena, *i, deadline);
        }
        loop {
            if self.alert.swap(0, Ordering::AcqRel) == 1 {
                return true;
            }
            let left = match deadline {
                Some(d) => match d.checked_duration_since(Instant::now()) {
                    Some(left) if !left.is_zero() => Some(left),
                    _ => return false,
                },
                None => None,
            };
            sys::futex::wait(&self.alert, 0, left);
        }
    }

    /// [`wait_for_alert`](Self::wait_for_alert) on arena word `i` (D423):
    /// take a pending alert, else mark the word `SLEEPING` (so that an
    /// alerter calls the host, which wakes the futex) and sleep on its high
    /// half while it still says so.
    fn wait_for_fast_alert(arena: &nt_layer::fastsync::Arena, i: usize, deadline: Option<Instant>) -> bool {
        use nt_types::fastsync::{ALERTED, SLEEPING};
        let w = arena.alert_word(i);
        loop {
            let cur = w.load(Ordering::SeqCst);
            if cur & ALERTED != 0 {
                if w.compare_exchange(cur, cur & !(ALERTED | SLEEPING), Ordering::SeqCst, Ordering::SeqCst).is_ok() {
                    return true;
                }
                continue;
            }
            let left = match deadline {
                Some(d) => match d.checked_duration_since(Instant::now()) {
                    Some(left) if !left.is_zero() => Some(left),
                    _ => {
                        if w.compare_exchange(cur, cur & !SLEEPING, Ordering::SeqCst, Ordering::SeqCst).is_ok() {
                            return false;
                        }
                        continue;
                    }
                },
                None => None,
            };
            if cur & SLEEPING == 0
                && w.compare_exchange(cur, cur | SLEEPING, Ordering::SeqCst, Ordering::SeqCst).is_err()
            {
                continue;
            }
            sys::futex::wait(arena.alert_futex(i), ((cur | SLEEPING) >> 32) as u32, left);
        }
    }
}

/// The live guest threads.
#[derive(Debug, Default)]
pub struct ThreadTable {
    threads: Mutex<Vec<Arc<ThreadInfo>>>,
    /// The fast-sync arena, whose alert words threads claim (D423).
    arena: OnceLock<Arc<nt_layer::fastsync::Arena>>,
}

/// How long the exiting thread waits for the others to park (D72).
pub const PARK_WAIT: Duration = Duration::from_millis(100);

impl ThreadTable {
    pub fn add(&self, t: Arc<ThreadInfo>) {
        // Under the table's lock, so that `attach_alerts` sees the thread or
        // the thread sees the arena.
        let mut threads = lock(&self.threads);
        if let Some(arena) = self.arena.get()
            && let Some(i) = arena.claim_alert(t.tid)
        {
            t.use_fast_alert(arena.clone(), i);
        }
        threads.push(t);
    }

    /// Give every thread, now and later, its alert word in `arena` (D423).
    /// Once, at process start.
    pub fn attach_alerts(&self, arena: Arc<nt_layer::fastsync::Arena>) {
        let threads = lock(&self.threads);
        if self.arena.set(arena.clone()).is_err() {
            return;
        }
        for t in threads.iter() {
            if let Some(i) = arena.claim_alert(t.tid) {
                t.use_fast_alert(arena.clone(), i);
            }
        }
    }

    pub fn remove(&self, tid: u32) {
        lock(&self.threads).retain(|t| {
            if t.tid == tid {
                if let Some((arena, i)) = t.fast_alert.get() {
                    arena.release_alert(*i, tid);
                }
                t.callbacks_attached.store(false, Ordering::Release);
                false
            } else {
                true
            }
        });
    }

    pub fn detach_callbacks(&self) {
        for t in lock(&self.threads).iter() {
            t.callbacks_attached.store(false, Ordering::Release);
        }
    }

    pub fn get(&self, tid: u32) -> Option<Arc<ThreadInfo>> {
        lock(&self.threads).iter().find(|t| t.tid == tid).cloned()
    }

    /// Write 0 to TLS cell `cell` of every thread (D1216): in its TEB, or in
    /// the block its `TlsExpansionSlots` points to, if it has one. In a
    /// 32-bit process (`wow64`) the cells are those of the TEB32.
    ///
    /// The table's lock is held throughout, and a thread leaves the table
    /// before its TEB is unmapped, so every TEB written to is a thread's. The
    /// caller keeps the expansion blocks alive (kernelbase: the PEB lock); a
    /// `TlsExpansionSlots` that leads nowhere is passed over.
    pub(crate) fn zero_tls_cell(&self, mem: &dyn GuestMemory, wow64: bool, cell: u32) -> Result<(), MemError> {
        let (block, slots, expansion, width) = if wow64 {
            (
                u64::from(loader::process::x86::TEB32_OFFSET),
                Teb::x86_offset("tls_slots"),
                Teb::x86_offset("tls_expansion_slots"),
                4,
            )
        } else {
            (0, offset_of!(Teb, tls_slots), offset_of!(Teb, tls_expansion_slots), 8)
        };
        let zero = &[0u8; 8][..width];
        let cell = cell as usize;
        let mut result = Ok(());
        for t in lock(&self.threads).iter() {
            let teb = t.teb + block;
            if cell < Teb::TLS_SLOT_COUNT {
                result = result.and(mem.write(teb + (slots + cell * width) as u64, zero));
                continue;
            }
            let mut p = [0u8; 8];
            result = result.and(mem.read(teb + expansion as u64, &mut p[..width]));
            let p = u64::from_le_bytes(p);
            if p != 0 {
                let _ = mem.write(p.wrapping_add(((cell - Teb::TLS_SLOT_COUNT) * width) as u64), zero);
            }
        }
        result
    }

    /// Every thread but `me`.
    pub(crate) fn others(&self, me: u32) -> Vec<Arc<ThreadInfo>> {
        lock(&self.threads).iter().filter(|t| t.tid != me).cloned().collect()
    }

    /// Ask every thread but `me` to park, signal them, and wait at most
    /// [`PARK_WAIT`] until each is parked or waits for a broker reply that
    /// will not come (D72, D75).
    pub fn park_others(&self, me: u32) {
        let others = self.others(me);
        for t in &others {
            t.park.request();
            let host = t.host_tid.load(Ordering::Acquire);
            if host != 0 {
                let _ = sys::park::signal_thread(host);
            }
        }
        let deadline = Instant::now() + PARK_WAIT;
        while others.iter().any(|t| t.park.state() == sys::park::RUNNING) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(1));
        }
    }
}

/// The calling thread's own way to the broker and into guest code.
pub struct Current {
    pub gw: Arc<dyn NtGateway>,
    pub ctx: CallCtx,
    pub caller: Arc<dyn GuestCaller>,
    pub info: Arc<ThreadInfo>,
}

impl std::fmt::Debug for Current {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Current").field("ctx", &self.ctx).field("info", &self.info).finish_non_exhaustive()
    }
}

thread_local! {
    static CURRENT: RefCell<Option<Arc<Current>>> = const { RefCell::new(None) };
}

/// Make `c` the calling thread's context until the guard drops.
pub fn enter(c: Current) -> CurrentGuard {
    CURRENT.with(|cur| *cur.borrow_mut() = Some(Arc::new(c)));
    CurrentGuard(std::marker::PhantomData)
}

/// The calling thread's context, if it is a guest thread.
pub fn current() -> Option<Arc<Current>> {
    CURRENT.with(|c| c.borrow().clone())
}

/// The calling guest thread's id, read in place: no reference is taken,
/// unlike [`current`] (every window call asks, D600).
pub fn current_tid() -> Option<u32> {
    CURRENT.with(|c| c.borrow().as_ref().map(|c| c.ctx.tid))
}

/// Clears the thread's context on drop.
#[derive(Debug)]
pub struct CurrentGuard(std::marker::PhantomData<*const ()>);

impl Drop for CurrentGuard {
    fn drop(&mut self) {
        CURRENT.with(|c| {
            if let Some(current) = c.borrow_mut().take() {
                current.info.callbacks_attached.store(false, Ordering::Release);
            }
        });
    }
}

/// The loader lock (D73): re-entrant, owned by a guest thread id.
#[derive(Debug, Default)]
pub struct LoaderLock {
    /// (owner, recursion count); owner 0 when free.
    state: Mutex<(u32, u32)>,
    freed: Condvar,
    /// Where the guest sees it (D791): `PEB.LoaderLock`.
    view: OnceLock<PebView>,
}

/// `PEB.LoaderLock` (D791): the address of the PEB's field, which ntdll
/// points at an `RTL_CRITICAL_SECTION` once its heap exists. The lock
/// itself stays the runtime's; each change is written to that section's
/// `LockCount`, `RecursionCount` and `OwningThread`, so a program that
/// asks whether the calling thread holds the loader lock (by comparing
/// `OwningThread` with its `TEB.ClientId.UniqueThread`, as a target program's
/// crash client does) gets the answer.
struct PebView {
    mem: Arc<dyn guest_mem::GuestMemory>,
    field: u64,
}

impl std::fmt::Debug for PebView {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PebView").field("field", &self.field).finish_non_exhaustive()
    }
}

/// `LockCount` of a free critical section, and of one held with no
/// waiter: the encoding Windows has used since Vista (the low bit clear
/// while held). Inferred from the documented `RTL_CRITICAL_SECTION` and
/// public descriptions, not observed by minwine.
const LOCK_COUNT_FREE: i32 = -1;
const LOCK_COUNT_HELD: i32 = -2;

/// `LDR_LOCK_LOADER_LOCK_DISPOSITION_LOCK_ACQUIRED`, `_NOT_ACQUIRED`.
pub const LOCK_ACQUIRED: u32 = 1;
pub const LOCK_NOT_ACQUIRED: u32 = 2;

impl LoaderLock {
    /// Show the lock to the guest from now on (D791): `field` is the
    /// address of `PEB.LoaderLock`.
    pub fn attach(&self, mem: Arc<dyn guest_mem::GuestMemory>, field: u64) {
        let _ = self.view.set(PebView { mem, field });
    }

    /// Write `s` to the guest's critical section, once ntdll made it.
    fn publish(&self, s: &(u32, u32)) {
        use core::mem::offset_of;
        use guest_mem::GuestMemoryExt;
        use nt_types::abi::{Plain, RtlCriticalSection as Cs};
        /// `LockCount`, `RecursionCount` and `OwningThread`, as they lie in
        /// the critical section.
        #[repr(C)]
        #[derive(Clone, Copy)]
        struct Held {
            lock_count: i32,
            recursion_count: i32,
            owning_thread: u64,
        }
        nt_types::plain_impl!(Held { lock_count, recursion_count, owning_thread });
        let Some(v) = self.view.get() else { return };
        let cs = match v.mem.read_u64(v.field) {
            Ok(0) | Err(_) => return,
            Ok(cs) => cs,
        };
        let (count, recursion, owner) =
            if s.0 == 0 { (LOCK_COUNT_FREE, 0, 0u64) } else { (LOCK_COUNT_HELD, s.1 as i32, u64::from(s.0)) };
        // The three fields are adjacent: one guarded copy, not three (every
        // LoadLibrary, GetProcAddress and FreeLibrary takes and frees the lock).
        const START: usize = offset_of!(Cs, lock_count);
        const _: () = assert!(
            offset_of!(Cs, recursion_count) == START + 4 && offset_of!(Cs, owning_thread) == START + 8,
            "LockCount, RecursionCount and OwningThread are adjacent"
        );
        let held = Held { lock_count: count, recursion_count: recursion, owning_thread: owner };
        let mut fields = [0u8; size_of::<Held>()];
        held.write_to(&mut fields);
        let _ = v.mem.write(cs + START as u64, &fields);
    }

    /// Take the lock for `tid`, waiting while another thread holds it.
    /// Returns the recursion count now held.
    pub fn acquire(&self, tid: u32) -> u32 {
        let mut s = lock(&self.state);
        while s.0 != 0 && s.0 != tid {
            s = self.freed.wait(s).unwrap_or_else(|p| p.into_inner());
        }
        s.0 = tid;
        s.1 += 1;
        self.publish(&s);
        s.1
    }

    /// Take the lock for `tid` if that needs no waiting.
    pub fn try_acquire(&self, tid: u32) -> Option<u32> {
        let mut s = lock(&self.state);
        if s.0 != 0 && s.0 != tid {
            return None;
        }
        s.0 = tid;
        s.1 += 1;
        self.publish(&s);
        Some(s.1)
    }

    /// Release one level held by `tid`. False if `tid` does not hold it.
    pub fn release(&self, tid: u32) -> bool {
        let mut s = lock(&self.state);
        if s.0 != tid || s.1 == 0 {
            return false;
        }
        s.1 -= 1;
        if s.1 == 0 {
            s.0 = 0;
            self.freed.notify_one();
        }
        self.publish(&s);
        true
    }

    /// Free the lock if `tid`, which another thread ended, holds it (D1106).
    /// On Windows it stays locked, and every later load hangs.
    pub fn release_all(&self, tid: u32) {
        while self.release(tid) {}
    }

    /// Does `tid` hold the lock at recursion level `count` or deeper?
    pub fn held_at(&self, tid: u32, count: u32) -> bool {
        let s = lock(&self.state);
        s.0 == tid && s.1 >= count && count > 0
    }

    /// Hold the lock for `tid` until the guard drops.
    pub fn guard(&self, tid: u32) -> LoaderGuard<'_> {
        self.acquire(tid);
        LoaderGuard { lock: self, tid }
    }
}

/// One level of the loader lock, released on drop.
#[derive(Debug)]
pub struct LoaderGuard<'a> {
    lock: &'a LoaderLock,
    tid: u32,
}

impl Drop for LoaderGuard<'_> {
    fn drop(&mut self) {
        self.lock.release(self.tid);
    }
}

/// How the process ended: recorded once, by the first thread to end it.
#[derive(Debug, Default)]
pub struct ProcessEnd {
    result: Mutex<Option<Result<u32, RunError>>>,
    ended: Condvar,
}

impl ProcessEnd {
    /// Record the end, unless one was recorded already.
    pub fn set(&self, r: Result<u32, RunError>) {
        let mut g = lock(&self.result);
        if g.is_none() {
            let r = match r {
                Ok(code) => Ok(sys::terminal::select(sys::terminal::Kind::Guest, code)),
                Err(e) => {
                    let (kind, code) = sys::terminal::outcome(sys::terminal::Kind::Startup, e.terminal_status());
                    if kind == sys::terminal::Kind::Startup { Err(e) } else { Ok(code) }
                }
            };
            *g = Some(r);
            self.ended.notify_all();
        }
    }

    /// Wait until the process has ended.
    pub fn wait(&self) -> Result<u32, RunError> {
        let mut g = lock(&self.result);
        loop {
            if let Some(r) = &*g {
                // Errors are terminal too. Never consume the decision or let
                // a later thread replace it after the first waiter returns.
                return r.clone();
            }
            g = self.ended.wait(g).unwrap_or_else(|p| p.into_inner());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use nt_types::fastsync::{self as fs, ALERTED, SLEEPING};

    fn table_with_arena() -> (ThreadTable, Arc<nt_layer::fastsync::Arena>) {
        let t = ThreadTable::default();
        let arena = nt_layer::fastsync::Arena::new().unwrap();
        t.attach_alerts(arena.clone());
        (t, arena)
    }

    #[test]
    fn alerts_pend_on_the_arena_word_and_wake_sleepers() {
        let (t, arena) = table_with_arena();
        t.add(ThreadInfo::new(8, 0));
        let me = t.get(8).unwrap();
        let i = fs::alert_index(8);
        assert_eq!(arena.alert_word(i).load(Ordering::SeqCst), 8, "claimed");
        // An alert to a thread that is not asleep pends on its word (no
        // futex wake), and the thread's wait returns at once.
        me.alert();
        assert!(me.wait_for_alert(Some(Instant::now())));
        assert_eq!(arena.alert_word(i).load(Ordering::SeqCst), 8, "taken");
        // A timeout leaves the word as it found it.
        assert!(!me.wait_for_alert(Some(Instant::now() + Duration::from_millis(5))));
        assert_eq!(arena.alert_word(i).load(Ordering::SeqCst), 8, "SLEEPING cleared on the timeout");
        // A sleeper: the alert wakes its futex.
        let me2 = me.clone();
        let sleeper = std::thread::spawn(move || me2.wait_for_alert(None));
        while arena.alert_word(i).load(Ordering::SeqCst) & SLEEPING == 0 {
            std::thread::yield_now();
        }
        me.alert();
        assert!(sleeper.join().unwrap());
        assert_eq!(arena.alert_word(i).load(Ordering::SeqCst) & (ALERTED | SLEEPING), 0);
        // A pending alert, taken by the guest without the host.
        me.alert();
        assert!(fs::take_alert(&*arena, 8));
        t.remove(8);
        assert_eq!(arena.alert_word(i).load(Ordering::SeqCst), 0, "given back");
    }

    /// D1106: a thread that another one ends wakes from an alert wait and does
    /// not begin another, and the loader lock it holds is freed at any depth.
    #[test]
    fn a_killed_thread_leaves_alert_waits_and_the_loader_lock() {
        let (t, arena) = table_with_arena();
        t.add(ThreadInfo::new(8, 0));
        let me = t.get(8).unwrap();
        let waiter = me.clone();
        let sleeper = std::thread::spawn(move || waiter.wait_for_alert(None));
        while arena.alert_word(fs::alert_index(8)).load(Ordering::SeqCst) & SLEEPING == 0 {
            std::thread::yield_now();
        }
        me.park.kill(5);
        assert!(sleeper.join().unwrap());
        assert!(me.wait_for_alert(None), "a later wait returns at once");

        let l = LoaderLock::default();
        assert_eq!((l.try_acquire(8), l.try_acquire(8)), (Some(1), Some(2)));
        l.release_all(12);
        assert_eq!(l.try_acquire(12), None, "another thread's");
        l.release_all(8);
        assert_eq!(l.try_acquire(12), Some(1));
    }

    /// An alert through the host that lands after its thread left the
    /// table (the caller got the thread before `remove`): it changes nothing,
    /// so the freed word can be claimed again and a thread that claimed it
    /// meanwhile gets no alert of another's.
    #[test]
    fn a_late_alert_leaves_a_released_word_alone() {
        let (t, arena) = table_with_arena();
        let next = 8 + 4 * fs::MAX_ALERTS as u32;
        let i = fs::alert_index(8);
        t.add(ThreadInfo::new(8, 0));
        let gone = t.get(8).unwrap();
        t.remove(8);
        gone.alert();
        assert_eq!(arena.alert_word(i).load(Ordering::SeqCst), 0, "still free");
        t.add(ThreadInfo::new(next, 0));
        assert_eq!(arena.alert_word(i).load(Ordering::SeqCst), next as u64, "claimed by the next thread");
        gone.alert();
        assert_eq!(arena.alert_word(i).load(Ordering::SeqCst), next as u64, "not alerted for another thread");
        assert!(!fs::take_alert(&*arena, next));
        t.get(next).unwrap().alert();
        assert!(fs::take_alert(&*arena, next), "its own alerts still land");
    }

    #[test]
    fn a_thread_whose_index_is_taken_keeps_its_alerts_in_the_host() {
        let (t, arena) = table_with_arena();
        let other = 8 + 4 * fs::MAX_ALERTS as u32;
        t.add(ThreadInfo::new(8, 0));
        t.add(ThreadInfo::new(other, 0));
        let o = t.get(other).unwrap();
        o.alert();
        assert!(o.wait_for_alert(Some(Instant::now())), "the host's own word");
        assert!(!fs::take_alert(&*arena, 8), "the alert did not land on the other thread's word");
    }

    /// Two threads hand an alert back and forth through the host's alert,
    /// waiting through the guest's take first (an alert that arrived before
    /// the wait): a lost alert is a timeout.
    #[test]
    fn alert_ping_pong_loses_no_wake() {
        let (t, arena) = table_with_arena();
        t.add(ThreadInfo::new(8, 0));
        t.add(ThreadInfo::new(12, 0));
        let (a, b) = (t.get(8).unwrap(), t.get(12).unwrap());
        let recv = |arena: &nt_layer::fastsync::Arena, me: &ThreadInfo| {
            fs::take_alert(arena, me.tid) || me.wait_for_alert(Some(Instant::now() + Duration::from_secs(10)))
        };
        let rounds = 20_000;
        let (a2, b2, arena2) = (a.clone(), b.clone(), arena.clone());
        let other = std::thread::spawn(move || {
            for i in 0..rounds {
                assert!(recv(&arena2, &b2), "pong {i}: lost alert");
                a2.alert();
            }
        });
        for i in 0..rounds {
            b.alert();
            assert!(recv(&arena, &a), "ping {i}: lost alert");
        }
        other.join().unwrap();
        for tid in [8, 12] {
            assert_eq!(arena.alert_word(fs::alert_index(tid)).load(Ordering::SeqCst), tid as u64);
        }
    }

    /// D1216: the cell becomes 0 in every thread of the table and nothing else
    /// does, in both widths, in the TEB and behind `TlsExpansionSlots`.
    #[test]
    fn a_tls_cell_is_zeroed_in_every_thread() {
        use guest_mem::GuestMemoryExt;
        let teb32 = u64::from(loader::process::x86::TEB32_OFFSET);
        for wow64 in [false, true] {
            let mem = guest_mem::VecMemory::new();
            let t = ThreadTable::default();
            let tebs = [0x10_0000u64, 0x20_0000, 0x30_0000, 0x40_0000];
            for (i, &teb) in tebs.iter().enumerate() {
                mem.map_bytes(teb, &[0xEE; 0x4000]);
                // The last one has left the table.
                t.add(ThreadInfo::new(8 + 4 * i as u32, teb));
            }
            t.remove(20);
            let (at, slots, expansion, width) =
                if wow64 { (teb32, 0xE10, 0xF94, 4) } else { (0, 0x1480, 0x1780, 8usize) };
            // The first thread has expansion slots, the second none, the
            // third a pointer to nothing.
            let block = 0x50_0000u64;
            mem.map_bytes(block, &[0xEE; 0x2000]);
            for (teb, p) in tebs.iter().zip([block, 0, 0x7000_0000, block]) {
                mem.write(teb + at + expansion, &p.to_le_bytes()[..width]).unwrap();
            }
            let all = || tebs.map(|teb| mem.read_vec(teb, 0x4000).unwrap());
            let mut want = all();
            for cell in [0u32, 7, 63] {
                t.zero_tls_cell(&mem, wow64, cell).unwrap();
                for teb in &mut want[..3] {
                    let from = (at + slots) as usize + cell as usize * width;
                    teb[from..from + width].fill(0);
                }
                assert!(all() == want, "wow64 {wow64}, cell {cell}");
            }
            let mut behind = vec![0xEE; 0x2000];
            for cell in [64u32, 100, 64 + 1023] {
                t.zero_tls_cell(&mem, wow64, cell).unwrap();
                let from = (cell as usize - 64) * width;
                behind[from..from + width].fill(0);
                assert!(mem.read_vec(block, 0x2000).unwrap() == behind, "wow64 {wow64}, cell {cell}");
                assert!(all() == want, "the TEBs are untouched");
            }
            // A TEB that cannot be written is an error, after the others.
            t.add(ThreadInfo::new(40, 0x90_0000));
            t.add(ThreadInfo::new(44, tebs[3]));
            assert!(t.zero_tls_cell(&mem, wow64, 1).is_err());
            assert_eq!(mem.read_vec(tebs[3] + at + slots + width as u64, width).unwrap(), [0u8; 8][..width]);
        }
    }

    #[test]
    fn the_loader_lock_is_reentrant_and_exclusive() {
        let l = Arc::new(LoaderLock::default());
        assert_eq!(l.acquire(16), 1);
        assert_eq!(l.acquire(16), 2, "re-entrant");
        assert_eq!(l.try_acquire(20), None);
        assert!(!l.release(20), "not the owner");
        let l2 = l.clone();
        let other = std::thread::spawn(move || {
            let _g = l2.guard(20);
            l2.held_at(20, 1)
        });
        std::thread::sleep(Duration::from_millis(20));
        assert!(!other.is_finished(), "waits for the owner");
        assert!(l.release(16));
        assert!(l.held_at(16, 1));
        assert!(l.release(16));
        assert!(other.join().unwrap());
        assert_eq!(l.try_acquire(24), Some(1), "free again");
    }

    #[test]
    fn the_loader_lock_shows_its_owner_in_the_peb_section() {
        use guest_mem::{GuestMemory, GuestMemoryExt};
        let mem = Arc::new(guest_mem::VecMemory::new());
        let (peb_field, cs) = (0x1000u64, 0x2000u64);
        mem.map(peb_field, 8).map(cs, 40);
        let l = LoaderLock::default();
        l.attach(mem.clone(), peb_field);
        let section = || mem.read_pod(guest_mem::GuestPtr::<nt_types::abi::RtlCriticalSection>::new(cs)).unwrap();
        let fields = || {
            let c = section();
            (c.lock_count, c.recursion_count, c.owning_thread)
        };
        l.acquire(16);
        assert_eq!(fields(), (0, 0, 0), "no section yet: nothing written");
        mem.write(peb_field, &cs.to_le_bytes()).unwrap();
        l.acquire(16);
        assert_eq!(fields(), (-2, 2, 16), "held twice: LockCount, RecursionCount, OwningThread");
        l.release(16);
        assert_eq!(fields(), (-2, 1, 16));
        l.release(16);
        assert_eq!(fields(), (-1, 0, 0), "free");
    }

    #[test]
    fn alerts_are_consumed_once_and_wake_a_waiter() {
        let t = ThreadInfo::new(16, 0);
        assert!(!t.wait_for_alert(Some(Instant::now() + Duration::from_millis(10))));
        t.alert();
        assert!(t.wait_for_alert(None), "a pending alert returns at once");
        assert!(!t.wait_for_alert(Some(Instant::now())), "and only once");
        let t2 = t.clone();
        let waiter = std::thread::spawn(move || t2.wait_for_alert(None));
        std::thread::sleep(Duration::from_millis(10));
        t.alert();
        assert!(waiter.join().unwrap());
    }

    #[test]
    fn the_first_end_wins() {
        let e = ProcessEnd::default();
        e.set(Ok(3));
        e.set(Ok(4));
        assert_eq!(e.wait().unwrap(), 3);
        assert_eq!(e.wait().unwrap(), 3);
    }

    #[test]
    fn a_startup_error_is_terminal_for_every_waiter() {
        let e = ProcessEnd::default();
        e.set(Err(RunError::GuestRange("occupied".into())));
        assert_eq!(e.wait().unwrap_err().to_string(), "occupied");
        e.set(Ok(0));
        assert_eq!(e.wait().unwrap_err().to_string(), "occupied");
    }

    #[test]
    fn concurrent_waiters_observe_one_full_width_status() {
        let end = Arc::new(ProcessEnd::default());
        let waiters: Vec<_> = (0..8)
            .map(|_| {
                let e = end.clone();
                std::thread::spawn(move || e.wait().unwrap())
            })
            .collect();
        end.set(Ok(0xC123_4500));
        end.set(Ok(0));
        for waiter in waiters {
            assert_eq!(waiter.join().unwrap(), 0xC123_4500);
        }
    }
}
