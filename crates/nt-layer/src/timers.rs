//! Waitable timers (M9 Task 08, D253): NT semantics over engine events.
//!
//! - A timer is a [`SyncHandle`] of kind `Timer`: its event is the timer's
//!   signal state (manual reset for a notification timer, auto reset for a
//!   synchronization timer), so waits, names, handles and access checks are
//!   the event's. Its [`TimerState`] lives beside the event.
//! - Every set and every cancel starts a new set generation, a number never
//!   used before. A deadline in the heap is valid only while its timer is
//!   armed with the generation, clock and due time it was pushed with (lazy
//!   deletion), and the heap holds the timer weakly: a cancelled, re-set or
//!   closed timer cannot fire stale.
//! - Two clocks, in 100 ns units: a relative due time (negative) is a
//!   monotonic deadline, an absolute one (an NT system time) a realtime
//!   deadline. A periodic timer's later expiries are monotonic: one period
//!   after the expiry that was due, so an overdue timer signals once (D253).
//! - The NT layer reads no clock. The runtime's scheduler passes the times
//!   ([`NtLayer::fire_due`]) and arms its host timers to
//!   [`NtLayer::timer_deadlines`].
//! - At expiry the event is set and, if the set gave an APC routine, the
//!   routine is queued as a user APC to the thread that set the timer
//!   (D245), tagged with the generation: at most one is queued at a time,
//!   and a cancel or a new set takes it back while it has not run.

use std::cmp::Ordering;
use std::collections::BinaryHeap;
use std::sync::{Arc, Mutex, MutexGuard, Weak};

use nt_abi::SyncKind;
use nt_types::sync::timer;
use nt_types::{Handle, NtStatus};

use crate::sync::SyncBackend;
use crate::threads::{self, UserApc};
use crate::waits::{SyncHandle, sync_of};
use crate::{CallCtx, NtLayer};

/// 100 ns units per millisecond.
const UNITS_PER_MS: u64 = 10_000;

/// The clock a deadline is measured on, both in 100 ns units.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Clock {
    /// `CLOCK_MONOTONIC`, for relative due times and periods.
    #[default]
    Monotonic,
    /// The system time (100 ns since 1601), for absolute due times.
    Realtime,
}

/// The APC a set asked for: `routine(context, low, high)` on thread `tid`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct TimerApc {
    routine: u64,
    context: u64,
    tid: u32,
}

/// A timer's state beside its event.
#[derive(Debug, Default)]
pub struct TimerState {
    /// The current set generation (0 before the first set).
    generation: u64,
    /// Set and not yet expired (or periodic).
    armed: bool,
    clock: Clock,
    /// The next expiry on `clock`.
    due: u64,
    /// Milliseconds; 0 for a single expiry.
    period: u32,
    apc: Option<TimerApc>,
}

/// `NtSetTimer`'s arguments, as the runtime passes them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SetTimer {
    /// `*DueTime`: negative is relative (100 ns), else an absolute system
    /// time.
    pub due: i64,
    /// `TimerApcRoutine`, 0 for none; the runtime has checked it (D250).
    pub routine: u64,
    pub context: u64,
    pub resume: bool,
    /// Milliseconds, 0 for one expiry.
    pub period: u32,
}

/// What one [`NtLayer::fire_due`] pass did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Fired {
    /// Timers signalled.
    pub signalled: u32,
    /// APCs queued.
    pub apcs: u32,
    /// Timers cancelled at expiry because the thread that set them with an
    /// APC routine has ended.
    pub cancelled: u32,
}

/// A deadline in the heap: the earliest first.
#[derive(Debug)]
struct Deadline {
    due: u64,
    generation: u64,
    timer: Weak<SyncHandle>,
}

impl PartialEq for Deadline {
    fn eq(&self, other: &Self) -> bool {
        (self.due, self.generation) == (other.due, other.generation)
    }
}

impl Eq for Deadline {}

impl PartialOrd for Deadline {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Deadline {
    fn cmp(&self, other: &Self) -> Ordering {
        // BinaryHeap is a max-heap: reversed, the earliest due time is on top.
        (other.due, other.generation).cmp(&(self.due, self.generation))
    }
}

/// The process's timer deadlines, one heap per clock, and the generation
/// counter.
#[derive(Debug, Default)]
pub struct Timers {
    monotonic: BinaryHeap<Deadline>,
    realtime: BinaryHeap<Deadline>,
    generation: u64,
}

impl Timers {
    fn next_generation(&mut self) -> u64 {
        self.generation += 1;
        self.generation
    }

    fn heap(&mut self, clock: Clock) -> &mut BinaryHeap<Deadline> {
        match clock {
            Clock::Monotonic => &mut self.monotonic,
            Clock::Realtime => &mut self.realtime,
        }
    }

    /// The earliest valid deadline on `clock`, dropping stale ones on top.
    fn earliest(&mut self, clock: Clock) -> Option<u64> {
        let heap = self.heap(clock);
        while let Some(top) = heap.peek() {
            if valid(top, clock) {
                return Some(top.due);
            }
            heap.pop();
        }
        None
    }

    /// Every deadline on `clock` due at `now`, valid or not.
    fn take_due(&mut self, clock: Clock, now: u64, out: &mut Vec<(Clock, Deadline)>) {
        let heap = self.heap(clock);
        while heap.peek().is_some_and(|d| d.due <= now) {
            if let Some(d) = heap.pop() {
                out.push((clock, d));
            }
        }
    }
}

fn lock(m: &Mutex<TimerState>) -> MutexGuard<'_, TimerState> {
    // Only the NT layer, under its own lock, takes this one.
    m.lock().unwrap_or_else(|p| p.into_inner())
}

/// Is the timer still armed as `d` was pushed?
fn current(st: &TimerState, d: &Deadline, clock: Clock) -> bool {
    st.armed && st.generation == d.generation && st.clock == clock && st.due == d.due
}

fn valid(d: &Deadline, clock: Clock) -> bool {
    d.timer.upgrade().and_then(|s| s.timer.as_ref().map(|t| current(&lock(t), d, clock))).unwrap_or(false)
}

/// The timer behind `h`, with `TIMER_MODIFY_STATE`.
fn timer_of(b: &NtLayer, h: Handle) -> Result<Arc<SyncHandle>, NtStatus> {
    let s = sync_of(b, h, SyncKind::Timer, timer::MODIFY_STATE)?;
    if s.timer.is_none() {
        return Err(NtStatus::OBJECT_TYPE_MISMATCH);
    }
    Ok(s)
}

/// End the current generation: take back its APC if it has not run.
fn retire(b: &mut NtLayer, st: &TimerState) {
    if let Some(apc) = st.apc
        && st.generation != 0
    {
        threads::remove_timer_apcs(b, apc.tid, st.generation);
    }
}

/// `NtSetTimer`: the signal state before the set, and the status
/// (`STATUS_TIMER_RESUME_IGNORED` for `ResumeTimer`, D253). `now` is the
/// monotonic clock, for a relative due time.
pub(crate) fn set(
    b: &mut NtLayer,
    ctx: &CallCtx,
    h: Handle,
    req: SetTimer,
    now: u64,
) -> Result<(bool, NtStatus), NtStatus> {
    let s = timer_of(b, h)?;
    let Some(t) = s.timer.as_ref() else { return Err(NtStatus::OBJECT_TYPE_MISMATCH) };
    let mut st = lock(t);
    retire(b, &st);
    // A set resets the signal state (documented for manual-reset timers;
    // taken for both, D253).
    let previous = b.engine.reset_event(&s.obj).map_err(|_| NtStatus::OBJECT_TYPE_MISMATCH)?;
    let (clock, due) = match req.due {
        d if d < 0 => (Clock::Monotonic, now.saturating_add(d.unsigned_abs())),
        d => (Clock::Realtime, d as u64),
    };
    let generation = b.timers.next_generation();
    let apc = (req.routine != 0).then_some(TimerApc { routine: req.routine, context: req.context, tid: ctx.tid });
    *st = TimerState { generation, armed: true, clock, due, period: req.period, apc };
    drop(st);
    b.timers.heap(clock).push(Deadline { due, generation, timer: Arc::downgrade(&s) });
    let status = if req.resume { NtStatus::TIMER_RESUME_IGNORED } else { NtStatus::SUCCESS };
    Ok((previous, status))
}

/// `NtCancelTimer`: the signal state, which a cancel leaves as it is.
pub(crate) fn cancel(b: &mut NtLayer, h: Handle) -> Result<bool, NtStatus> {
    let s = timer_of(b, h)?;
    let Some(t) = s.timer.as_ref() else { return Err(NtStatus::OBJECT_TYPE_MISMATCH) };
    let mut st = lock(t);
    retire(b, &st);
    st.generation = b.timers.next_generation();
    st.armed = false;
    st.apc = None;
    drop(st);
    b.engine.read_event(&s.obj).map(|(_, signaled)| signaled).map_err(|_| NtStatus::OBJECT_TYPE_MISMATCH)
}

/// The earliest valid deadline per clock: (monotonic, realtime).
pub(crate) fn deadlines(b: &mut NtLayer) -> (Option<u64>, Option<u64>) {
    (b.timers.earliest(Clock::Monotonic), b.timers.earliest(Clock::Realtime))
}

/// Fire every timer due at `now_mono` (monotonic) or `now_real` (system
/// time), which is also the APC's time argument.
pub(crate) fn fire_due(b: &mut NtLayer, now_mono: u64, now_real: u64) -> Fired {
    let mut due = Vec::new();
    b.timers.take_due(Clock::Monotonic, now_mono, &mut due);
    b.timers.take_due(Clock::Realtime, now_real, &mut due);
    let mut fired = Fired::default();
    for (clock, d) in due {
        let Some(s) = d.timer.upgrade() else { continue };
        let Some(t) = s.timer.as_ref() else { continue };
        let mut st = lock(t);
        if !current(&st, &d, clock) {
            continue;
        }
        if let Some(a) = st.apc {
            let apc = UserApc {
                routine: a.routine,
                context: a.context,
                argument1: now_real & 0xFFFF_FFFF,
                argument2: now_real >> 32,
            };
            match threads::queue_timer_apc(b, a.tid, apc, st.generation) {
                Ok(true) => fired.apcs += 1,
                // One is still queued: it is the callback of this expiry too.
                Ok(false) => {}
                Err(_) => {
                    // The thread that set it has ended: the timer is
                    // cancelled, its state unchanged (D253).
                    st.armed = false;
                    st.apc = None;
                    fired.cancelled += 1;
                    continue;
                }
            }
        }
        let _ = b.engine.set_event(&s.obj);
        fired.signalled += 1;
        if st.period == 0 {
            st.armed = false;
            continue;
        }
        // The period after the expiry that was due, on the monotonic clock:
        // overdue by several periods, the timer still signals once.
        let period = u64::from(st.period) * UNITS_PER_MS;
        let now = if clock == Clock::Monotonic { now_mono } else { now_real };
        let late = now.saturating_sub(st.due) % period;
        st.clock = Clock::Monotonic;
        st.due = now_mono.saturating_add(period - late);
        let (due, generation) = (st.due, st.generation);
        drop(st);
        b.timers.monotonic.push(Deadline { due, generation, timer: Arc::downgrade(&s) });
    }
    fired
}
