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
//! - Host timers (D254) share the heaps and the scheduler: a runtime user
//!   with no NT timer object (user32's window timers and winmm's timer
//!   events, when they come) arms a [`Sink`] under a [`SinkKey`] never used
//!   before, with the same due-time, clock and period rules. At each expiry
//!   the sink runs once, on the scheduler's thread, with the NT layer; a
//!   cancelled key's deadlines are stale and never deliver.
//! - Family timers (D277): an inherited timer's arming lives in the family
//!   arena beside its event. The member that set it (its *driver*) fires
//!   it; a member that holds one it does not drive wakes its scheduler at
//!   least every 250 ms, sweeps, and adopts a timer whose driver died.

use std::cmp::Ordering;
use std::collections::{BTreeMap, BinaryHeap};
use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard, Weak};

use nt_abi::SyncKind;
use nt_types::sync::timer;
use nt_types::{Handle, NtStatus};

use crate::family::TimerArm;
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
    /// An `IRTimer` of `NtCreateTimer2` (D345): kept across sets.
    pub(crate) ir: bool,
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
    /// Host timer sinks run (D254).
    pub sinks: u32,
}

/// A host timer's key (D254): a set generation, so never used twice in a
/// process.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SinkKey(u64);

/// One expiry of a host timer, as its sink sees it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Expiry {
    pub key: SinkKey,
    /// The realtime reading (an NT system time) of the pass that fired it.
    pub now_real: u64,
}

/// What a host timer runs at each expiry (D254): on the scheduler's thread,
/// under the NT-layer lock, with the NT layer (to post a window timer's
/// message or set a winmm event). Once per expiry; an overdue periodic
/// timer runs it once, not once per missed period.
pub type Sink = Box<dyn FnMut(&mut NtLayer, Expiry) + Send>;

/// A host timer: its next expiry and its sink (taken while it runs).
struct SinkTimer {
    clock: Clock,
    due: u64,
    /// Milliseconds; 0 for a single expiry.
    period: u32,
    sink: Option<Sink>,
}

impl fmt::Debug for SinkTimer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SinkTimer")
            .field("clock", &self.clock)
            .field("due", &self.due)
            .field("period", &self.period)
            .field("running", &self.sink.is_none())
            .finish()
    }
}

/// What a deadline fires: an NT timer (held weakly) or a host timer.
#[derive(Debug)]
enum Target {
    Nt(Weak<SyncHandle>),
    Sink(SinkKey),
}

/// A deadline in the heap: the earliest first.
#[derive(Debug)]
struct Deadline {
    due: u64,
    generation: u64,
    target: Target,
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

/// The process's timer deadlines, one heap per clock, the generation
/// counter and the host timers (D254).
#[derive(Debug, Default)]
pub struct Timers {
    monotonic: BinaryHeap<Deadline>,
    realtime: BinaryHeap<Deadline>,
    generation: u64,
    sinks: BTreeMap<SinkKey, SinkTimer>,
    /// The family timers this process holds (D277).
    family: Vec<Weak<SyncHandle>>,
    /// The monotonic reading of the last firing pass.
    last_mono: u64,
}

/// How often a member that holds family timers it does not drive looks for
/// orphans (D277), in 100 ns units.
const WATCH_UNITS: u64 = 250 * UNITS_PER_MS;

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
        let Timers { monotonic, realtime, sinks, .. } = self;
        let heap = match clock {
            Clock::Monotonic => monotonic,
            Clock::Realtime => realtime,
        };
        while let Some(top) = heap.peek() {
            if valid(top, clock, sinks) {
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

/// Is the host timer still armed as `d` was pushed?
fn sink_current(st: &SinkTimer, d: &Deadline, clock: Clock) -> bool {
    st.clock == clock && st.due == d.due
}

fn valid(d: &Deadline, clock: Clock, sinks: &BTreeMap<SinkKey, SinkTimer>) -> bool {
    match &d.target {
        // A family timer's local state mirrors the arena while this member
        // drives it; `fire_timer` checks the arena itself.
        Target::Nt(w) => {
            w.upgrade().and_then(|s| s.timer.as_ref().map(|t| current(&lock(t), d, clock))).unwrap_or(false)
        }
        Target::Sink(key) => sinks.get(key).is_some_and(|st| sink_current(st, d, clock)),
    }
}

/// A due time as `NtSetTimer` takes it, on its clock: negative is relative
/// to `now` (monotonic), else an absolute system time.
fn due_on(due: i64, now: u64) -> (Clock, u64) {
    if due < 0 { (Clock::Monotonic, now.saturating_add(due.unsigned_abs())) } else { (Clock::Realtime, due as u64) }
}

/// A periodic timer's next expiry after the one due at `due` on `clock`
/// fired at these readings: the period after the expiry that was due, on
/// the monotonic clock, so an overdue timer fires once (D253).
fn next_period(period: u32, clock: Clock, due: u64, now_mono: u64, now_real: u64) -> u64 {
    let period = u64::from(period) * UNITS_PER_MS;
    let now = if clock == Clock::Monotonic { now_mono } else { now_real };
    let late = now.saturating_sub(due) % period;
    now_mono.saturating_add(period - late)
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
    let (clock, due) = due_on(req.due, now);
    let apc = (req.routine != 0).then_some(TimerApc { routine: req.routine, context: req.context, tid: ctx.tid });
    let generation = match family_of(b, &s) {
        // A family timer: a family generation, and this member drives it.
        Some((fam, fid)) => {
            let g = fam.lock();
            let generation = fam.next_timer_generation(&g);
            let arm = TimerArm {
                generation,
                armed: true,
                realtime: clock == Clock::Realtime,
                due,
                period: req.period,
                apc_tid: apc.map(|a| a.tid),
                driver: Some(fam.member()),
            };
            fam.set_timer(&g, fid, arm).map_err(|_| NtStatus::OBJECT_TYPE_MISMATCH)?;
            generation
        }
        None => b.timers.next_generation(),
    };
    *st = TimerState { generation, armed: true, clock, due, period: req.period, apc, ir: st.ir };
    drop(st);
    b.timers.heap(clock).push(Deadline { due, generation, target: Target::Nt(Arc::downgrade(&s)) });
    let status = if req.resume { NtStatus::TIMER_RESUME_IGNORED } else { NtStatus::SUCCESS };
    Ok((previous, status))
}

/// `NtCancelTimer`: the signal state, which a cancel leaves as it is.
pub(crate) fn cancel(b: &mut NtLayer, h: Handle) -> Result<bool, NtStatus> {
    let s = timer_of(b, h)?;
    let Some(t) = s.timer.as_ref() else { return Err(NtStatus::OBJECT_TYPE_MISMATCH) };
    let mut st = lock(t);
    retire(b, &st);
    st.generation = match family_of(b, &s) {
        Some((fam, fid)) => {
            let g = fam.lock();
            let generation = fam.next_timer_generation(&g);
            let mut arm = fam.timer(&g, fid).unwrap_or_default();
            (arm.generation, arm.armed, arm.apc_tid) = (generation, false, None);
            fam.set_timer(&g, fid, arm).map_err(|_| NtStatus::OBJECT_TYPE_MISMATCH)?;
            generation
        }
        None => b.timers.next_generation(),
    };
    st.armed = false;
    st.apc = None;
    drop(st);
    b.engine.read_event(&s.obj).map(|(_, signaled)| signaled).map_err(|_| NtStatus::OBJECT_TYPE_MISMATCH)
}

/// What `NtQueryTimer` reports (D345): `TimerBasicInformation`'s
/// `RemainingTime` (100 ns) and `TimerState`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TimerInfo {
    pub remaining: i64,
    pub signalled: bool,
}

/// `NtQueryTimer` (D345, timer probe run r1 query-*): `TIMER_QUERY_STATE`;
/// an `IRTimer` is not a timer here. An armed timer's remaining time is its
/// due time less now, on its clock; an unarmed one (never set, fired once
/// or cancelled) reports minus the monotonic reading, as Windows reports
/// minus its interrupt time.
pub(crate) fn query(b: &mut NtLayer, h: Handle, now_mono: u64, now_real: u64) -> Result<TimerInfo, NtStatus> {
    let s = sync_of(b, h, SyncKind::Timer, timer::QUERY_STATE)?;
    let Some(t) = s.timer.as_ref() else { return Err(NtStatus::OBJECT_TYPE_MISMATCH) };
    let st = lock(t);
    if st.ir {
        return Err(NtStatus::OBJECT_TYPE_MISMATCH);
    }
    let remaining = if st.armed {
        let now = if st.clock == Clock::Monotonic { now_mono } else { now_real };
        st.due as i64 - now as i64
    } else {
        -(now_mono as i64)
    };
    drop(st);
    let signalled = b.engine.read_event(&s.obj).map(|(_, sig)| sig).map_err(|_| NtStatus::OBJECT_TYPE_MISMATCH)?;
    Ok(TimerInfo { remaining, signalled })
}

/// `NtSetTimer2` and `NtCancelTimer2` take only an `IRTimer`, with
/// `TIMER_MODIFY_STATE` (D345, run r1 t2-*).
pub(crate) fn check_timer2(b: &NtLayer, h: Handle) -> Result<(), NtStatus> {
    let s = timer_of(b, h)?;
    let Some(t) = s.timer.as_ref() else { return Err(NtStatus::OBJECT_TYPE_MISMATCH) };
    if !lock(t).ir {
        return Err(NtStatus::OBJECT_TYPE_MISMATCH);
    }
    Ok(())
}

/// Mark a new timer an `IRTimer` (D345).
pub(crate) fn mark_timer2(s: &SyncHandle) {
    if let Some(t) = s.timer.as_ref() {
        lock(t).ir = true;
    }
}

/// Is `s` an `IRTimer`?
pub(crate) fn is_timer2(s: &SyncHandle) -> bool {
    s.timer.as_ref().is_some_and(|t| lock(t).ir)
}

/// `NtQueryTimerResolution`'s fixed values (D345, run r1 res-query): the
/// coarsest and finest resolutions Windows reports, 100 ns units.
pub const RESOLUTION_COARSEST: u32 = 156_250;
pub const RESOLUTION_FINEST: u32 = 5_000;

/// The process's `NtSetTimerResolution` request (D345): one request, not a
/// count (run r1 res-*). The host's timers keep their own resolution:
/// nothing here changes when anything fires.
pub(crate) fn resolution(b: &NtLayer) -> u32 {
    b.timer_resolution.map_or(RESOLUTION_COARSEST, |r| r.clamp(RESOLUTION_FINEST, RESOLUTION_COARSEST))
}

/// `NtSetTimerResolution`: set or release this process's request; the
/// current resolution, also when releasing one never set
/// (`STATUS_TIMER_RESOLUTION_NOT_SET`).
pub(crate) fn set_resolution(b: &mut NtLayer, desired: u32, set: bool) -> (NtStatus, u32) {
    let status = if set {
        b.timer_resolution = Some(desired);
        NtStatus::SUCCESS
    } else if b.timer_resolution.take().is_some() {
        NtStatus::SUCCESS
    } else {
        NtStatus::TIMER_RESOLUTION_NOT_SET
    };
    (status, resolution(b))
}

/// The earliest valid deadline per clock: (monotonic, realtime).
pub(crate) fn deadlines(b: &mut NtLayer) -> (Option<u64>, Option<u64>) {
    let mono = b.timers.earliest(Clock::Monotonic);
    // A family timer this member holds but does not drive: look again for
    // an orphan at least every 250 ms (D277).
    let watch = watching(b).then(|| b.timers.last_mono.saturating_add(WATCH_UNITS));
    let mono = match (mono, watch) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (a, b) => a.or(b),
    };
    (mono, b.timers.earliest(Clock::Realtime))
}

/// The family arena and object of timer `s`, if it is a family timer.
fn family_of(b: &NtLayer, s: &SyncHandle) -> Option<(std::sync::Arc<crate::family::Family>, crate::family::ObjId)> {
    let fid = crate::sync::Engine::family_id(&s.obj)?;
    Some((b.engine.family()?.clone(), fid))
}

/// Does this process hold an armed family timer it does not drive?
fn watching(b: &mut NtLayer) -> bool {
    b.timers.family.retain(|w| w.strong_count() > 0);
    if b.timers.family.is_empty() {
        return false;
    }
    let Some(fam) = b.engine.family().cloned() else { return false };
    let me = fam.member();
    let g = fam.lock();
    b.timers.family.iter().filter_map(Weak::upgrade).any(|s| {
        family_of(b, &s).and_then(|(_, fid)| fam.timer(&g, fid)).is_some_and(|t| t.armed && t.driver != Some(me))
    })
}

/// Adopt every armed family timer whose driver died (D277): this member
/// drives it from now on, under the arena lock, so one member adopts it.
fn adopt_orphans(b: &mut NtLayer) {
    let Some(fam) = b.engine.family().cloned() else { return };
    if b.timers.family.is_empty() {
        return;
    }
    fam.sweep_if_due();
    let held: Vec<Arc<SyncHandle>> = b.timers.family.iter().filter_map(Weak::upgrade).collect();
    for s in held {
        let Some((_, fid)) = family_of(b, &s) else { continue };
        let Some(t) = s.timer.as_ref() else { continue };
        let g = fam.lock();
        let Some(mut arm) = fam.timer(&g, fid) else { continue };
        if !arm.armed || arm.driver.is_some() {
            continue;
        }
        arm.driver = Some(fam.member());
        if fam.set_timer(&g, fid, arm).is_err() {
            continue;
        }
        drop(g);
        let clock = if arm.realtime { Clock::Realtime } else { Clock::Monotonic };
        let mut st = lock(t);
        let ir = st.ir;
        *st = TimerState {
            generation: arm.generation,
            armed: true,
            clock,
            due: arm.due,
            period: arm.period,
            apc: None,
            ir,
        };
        drop(st);
        b.timers.heap(clock).push(Deadline {
            due: arm.due,
            generation: arm.generation,
            target: Target::Nt(Arc::downgrade(&s)),
        });
    }
}

/// Make timer `s` a family timer (an export, D277): its event is promoted
/// and its arming written to the arena, with this member as its driver if it
/// is armed. Returns the family object.
pub(crate) fn promote(b: &mut NtLayer, s: &Arc<SyncHandle>) -> Result<crate::family::ObjId, NtStatus> {
    let fid = b.engine.promote(&s.obj)?;
    let fam = b.engine.family().cloned().ok_or(NtStatus::INTERNAL_ERROR)?;
    let t = s.timer.as_ref().ok_or(NtStatus::OBJECT_TYPE_MISMATCH)?;
    let st = lock(t);
    let g = fam.lock();
    if fam.timer(&g, fid).is_none() {
        let arm = TimerArm {
            generation: st.generation,
            armed: st.armed,
            realtime: st.clock == Clock::Realtime,
            due: st.due,
            period: st.period,
            apc_tid: st.apc.map(|a| a.tid),
            driver: st.armed.then(|| fam.member()),
        };
        fam.set_timer(&g, fid, arm).map_err(|_| NtStatus::OBJECT_TYPE_MISMATCH)?;
    }
    drop((g, st));
    register(b, s);
    Ok(fid)
}

/// Hold family timer `s` (a promotion or an import, D277).
pub(crate) fn register(b: &mut NtLayer, s: &Arc<SyncHandle>) {
    if !b.timers.family.iter().any(|w| w.as_ptr() == Arc::as_ptr(s)) {
        b.timers.family.push(Arc::downgrade(s));
    }
}

/// Does this process hold a family timer (D277)? Its scheduler must run
/// even if it never sets a timer itself.
pub fn has_family_timers(b: &NtLayer) -> bool {
    b.timers.family.iter().any(|w| w.strong_count() > 0)
}

/// Arm host timer `sink` (D254): `due` as `NtSetTimer` takes it (`now` is
/// the monotonic clock), `period` in milliseconds (0 for one expiry). The
/// runtime wakes its scheduler afterwards.
pub(crate) fn set_sink(b: &mut NtLayer, due: i64, period: u32, now: u64, sink: Sink) -> SinkKey {
    let (clock, due) = due_on(due, now);
    let key = SinkKey(b.timers.next_generation());
    b.timers.sinks.insert(key, SinkTimer { clock, due, period, sink: Some(sink) });
    b.timers.heap(clock).push(Deadline { due, generation: key.0, target: Target::Sink(key) });
    key
}

/// Cancel host timer `key`: its sink never runs again (an expiry already
/// running finishes). Whether it was armed.
pub(crate) fn cancel_sink(b: &mut NtLayer, key: SinkKey) -> bool {
    b.timers.sinks.remove(&key).is_some()
}

/// Fire every timer due at `now_mono` (monotonic) or `now_real` (system
/// time), which is also the APC's time argument.
pub(crate) fn fire_due(b: &mut NtLayer, now_mono: u64, now_real: u64) -> Fired {
    b.timers.last_mono = now_mono;
    adopt_orphans(b);
    let mut due = Vec::new();
    b.timers.take_due(Clock::Monotonic, now_mono, &mut due);
    b.timers.take_due(Clock::Realtime, now_real, &mut due);
    let mut fired = Fired::default();
    for (clock, d) in due {
        match &d.target {
            Target::Nt(w) => fire_timer(b, clock, &d, w, now_mono, now_real, &mut fired),
            Target::Sink(key) => fire_sink(b, clock, &d, *key, now_mono, now_real, &mut fired),
        }
    }
    fired
}

/// Fire NT timer `w` for deadline `d`, if it is still current.
fn fire_timer(
    b: &mut NtLayer,
    clock: Clock,
    d: &Deadline,
    w: &Weak<SyncHandle>,
    now_mono: u64,
    now_real: u64,
    fired: &mut Fired,
) {
    let Some(s) = w.upgrade() else { return };
    let Some(t) = s.timer.as_ref() else { return };
    let mut st = lock(t);
    if !current(&st, d, clock) {
        return;
    }
    if let Some((fam, fid)) = family_of(b, &s) {
        return fire_family(b, &fam, fid, &s, &mut st, clock, d, now_mono, now_real, fired);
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
                return;
            }
        }
    }
    let _ = b.engine.set_event(&s.obj);
    fired.signalled += 1;
    if st.period == 0 {
        st.armed = false;
        return;
    }
    st.due = next_period(st.period, clock, st.due, now_mono, now_real);
    st.clock = Clock::Monotonic;
    let (due, generation) = (st.due, st.generation);
    drop(st);
    b.timers.monotonic.push(Deadline { due, generation, target: Target::Nt(Arc::downgrade(&s)) });
}

/// Fire family timer `s` (D277): only if the arena still holds this
/// generation, due time and clock with this member as its driver, so one
/// member fires each expiry. The event is set through the arena, which
/// pokes every member's waiters.
#[allow(clippy::too_many_arguments)]
fn fire_family(
    b: &mut NtLayer,
    fam: &crate::family::Family,
    fid: crate::family::ObjId,
    s: &Arc<SyncHandle>,
    st: &mut TimerState,
    clock: Clock,
    d: &Deadline,
    now_mono: u64,
    now_real: u64,
    fired: &mut Fired,
) {
    use crate::family::ObjState;
    let g = fam.lock();
    let Some(mut arm) = fam.timer(&g, fid) else { return };
    let mine = arm.armed
        && arm.driver == Some(fam.member())
        && arm.generation == d.generation
        && arm.due == d.due
        && arm.realtime == (clock == Clock::Realtime);
    if !mine {
        // Re-set, cancelled or adopted elsewhere: this deadline is stale.
        st.armed = false;
        return;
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
            Ok(false) => {}
            Err(_) => {
                st.armed = false;
                st.apc = None;
                arm.armed = false;
                let _ = fam.set_timer(&g, fid, arm);
                fired.cancelled += 1;
                return;
            }
        }
    }
    if let Ok(ObjState::Event { manual, .. }) = fam.state(&g, fid) {
        let _ = fam.set_state(&g, fid, ObjState::Event { manual, signaled: true });
    }
    fired.signalled += 1;
    if st.period == 0 {
        st.armed = false;
        arm.armed = false;
        let _ = fam.set_timer(&g, fid, arm);
        return;
    }
    st.due = next_period(st.period, clock, st.due, now_mono, now_real);
    st.clock = Clock::Monotonic;
    (arm.due, arm.realtime) = (st.due, false);
    let _ = fam.set_timer(&g, fid, arm);
    drop(g);
    b.timers.monotonic.push(Deadline { due: st.due, generation: st.generation, target: Target::Nt(Arc::downgrade(s)) });
}

/// Run host timer `key`'s sink for deadline `d`, if it is still current:
/// re-armed first (or dropped, for a single expiry), so the sink may cancel
/// it or arm others.
fn fire_sink(
    b: &mut NtLayer,
    clock: Clock,
    d: &Deadline,
    key: SinkKey,
    now_mono: u64,
    now_real: u64,
    fired: &mut Fired,
) {
    let Some(st) = b.timers.sinks.get_mut(&key) else { return };
    if !sink_current(st, d, clock) {
        return;
    }
    let Some(mut sink) = st.sink.take() else { return };
    let periodic = st.period != 0;
    if periodic {
        st.due = next_period(st.period, clock, st.due, now_mono, now_real);
        st.clock = Clock::Monotonic;
        let due = st.due;
        b.timers.monotonic.push(Deadline { due, generation: key.0, target: Target::Sink(key) });
    } else {
        b.timers.sinks.remove(&key);
    }
    sink(b, Expiry { key, now_real });
    fired.sinks += 1;
    // Unless the sink cancelled it, a periodic timer keeps its sink.
    if periodic && let Some(st) = b.timers.sinks.get_mut(&key) {
        st.sink = Some(sink);
    }
}
