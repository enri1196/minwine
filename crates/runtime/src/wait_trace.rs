//! The wait trace (D820): a diagnostic of how long guest threads asked to
//! wait and how long they waited, for frame limiters and other timed
//! waits. The host variable [`VAR`] names its file; unset or empty, nothing
//! is traced and the gate pays one load per call.
//!
//! Traced calls: `NtDelayExecution` (an interval of 0 apart),
//! `NtYieldExecution`, `NtWaitForSingleObject`, `NtWaitForMultipleObjects`,
//! `NtSignalAndWaitForSingleObject`, `NtWaitForAlertByThreadId` and
//! `NtRemoveIoCompletion(Ex)` with their timeouts, a wait on a timer this
//! trace saw armed (by its handle), `NtSetTimer`, `NtSetTimerEx`,
//! `NtSetTimer2`, `NtCancelTimer(2)`, `NtSetTimerResolution` and
//! `NtQueryTimerResolution`. Each call is timed on the monotonic clock
//! around its dispatch, from the gate's entry to its return. The alerts
//! and signals that end other threads' waits (`NtAlertThreadByThreadId`,
//! `NtSetEvent`, `NtPulseEvent`, `NtReleaseSemaphore`) are noted, and the
//! scheduling hints and names `NtSetInformationThread` sets are listed.
//!
//! The record is aggregated per (kind, thread, requested timeout rounded):
//! the outcome counts and a histogram of the lateness in 5 µs bins, the
//! elapsed time less the requested timeout for a wait that timed out or a
//! delay, the elapsed time less the timer's due time for a wait a timer
//! ended, the time from the alert or signal to the return for a wait
//! another thread ended. The summary is rewritten every [`WRITE_EVERY`] by its own host
//! thread (a run stopped by a signal still leaves one), as
//! `<file>.<host pid>`; with [`RAW_VAR`] the first records of the window
//! go to `<file>.<host pid>.raw`, one line each. [`FROM_VAR`] and
//! [`FOR_VAR`] bound the window in seconds after the trace opened.

use std::collections::{BTreeMap, HashMap};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use guest_mem::{GuestMemoryExt, GuestPtr, field};
use nt_types::abi::{TimerSetCoalescableTimerInfo, UnicodeString};
use nt_types::sync::UNIX_EPOCH_AS_NT;
use nt_types::sync::thread as th;
use nt_types::{Handle, RawCall, Sysno};
use sys::gate::GateResult;

use crate::Runtime;
use crate::vm::Host;

/// The host variable naming the trace's file.
pub const VAR: &str = "MINWINE_TRACE_WAITS";
/// Seconds after the trace opened before records count (default 0).
pub const FROM_VAR: &str = "MINWINE_TRACE_WAITS_FROM";
/// Seconds the window lasts (default: until the process ends).
pub const FOR_VAR: &str = "MINWINE_TRACE_WAITS_FOR";
/// How many records of the window go to the raw log (default 0: none).
pub const RAW_VAR: &str = "MINWINE_TRACE_WAITS_RAW";

/// The summary is rewritten this often.
pub const WRITE_EVERY: Duration = Duration::from_secs(5);

/// The most raw records kept.
const MAX_RAW: usize = 1_000_000;

/// The histogram's bin, in nanoseconds.
const BIN_NS: i64 = 5_000;
/// The first bin's lower edge: 1 ms early.
const HIST_MIN_NS: i64 = -1_000_000;
/// Bins up to 20 ms late; later values count in the last bin.
const BINS: usize = ((20_000_000 - HIST_MIN_NS) / BIN_NS) as usize;

/// `STATUS_TIMEOUT`.
const STATUS_TIMEOUT: u32 = 0x102;

/// What a traced call was.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Kind {
    /// `NtDelayExecution` with a non-zero interval.
    Delay,
    /// `NtDelayExecution` with an interval of 0 (`Sleep(0)`).
    DelayZero,
    Yield,
    WaitSingle,
    WaitMultiple,
    SignalAndWait,
    /// A wait one of whose handles is a timer this trace saw armed.
    WaitTimer,
    WaitAlert,
    RemoveIoCompletion,
    SetTimer,
    CancelTimer,
    SetTimerResolution,
    QueryTimerResolution,
    /// `NtAlertThreadByThreadId`: the wake of an address wait.
    Alert,
    /// `NtSetEvent`, `NtPulseEvent` or `NtReleaseSemaphore` that reached the
    /// gate (a waiter was queued, D421).
    Signal,
    /// `NtSetInformationThread`: the scheduling hints and names, listed.
    ThreadInfo,
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Kind::Delay => "delay",
            Kind::DelayZero => "delay-0",
            Kind::Yield => "yield",
            Kind::WaitSingle => "wait-single",
            Kind::WaitMultiple => "wait-multiple",
            Kind::SignalAndWait => "signal-and-wait",
            Kind::WaitTimer => "wait-timer",
            Kind::WaitAlert => "wait-alert",
            Kind::RemoveIoCompletion => "remove-io-completion",
            Kind::SetTimer => "set-timer",
            Kind::CancelTimer => "cancel-timer",
            Kind::SetTimerResolution => "set-timer-resolution",
            Kind::QueryTimerResolution => "query-timer-resolution",
            Kind::Alert => "alert",
            Kind::Signal => "signal",
            Kind::ThreadInfo => "thread-info",
        }
    }

    /// The kind a call of `nr` is traced as, before its arguments are read.
    pub fn of(nr: Sysno) -> Option<Kind> {
        Some(match nr {
            Sysno::NtDelayExecution => Kind::Delay,
            Sysno::NtYieldExecution => Kind::Yield,
            Sysno::NtWaitForSingleObject => Kind::WaitSingle,
            Sysno::NtWaitForMultipleObjects => Kind::WaitMultiple,
            Sysno::NtSignalAndWaitForSingleObject => Kind::SignalAndWait,
            Sysno::NtWaitForAlertByThreadId => Kind::WaitAlert,
            Sysno::NtRemoveIoCompletion | Sysno::NtRemoveIoCompletionEx => Kind::RemoveIoCompletion,
            Sysno::NtSetTimer | Sysno::NtSetTimerEx | Sysno::NtSetTimer2 => Kind::SetTimer,
            Sysno::NtCancelTimer | Sysno::NtCancelTimer2 => Kind::CancelTimer,
            Sysno::NtSetTimerResolution => Kind::SetTimerResolution,
            Sysno::NtQueryTimerResolution => Kind::QueryTimerResolution,
            Sysno::NtAlertThreadByThreadId => Kind::Alert,
            Sysno::NtSetEvent | Sysno::NtPulseEvent | Sysno::NtReleaseSemaphore => Kind::Signal,
            Sysno::NtSetInformationThread => Kind::ThreadInfo,
            _ => return None,
        })
    }
}

/// A requested timeout, rounded for the aggregation key: 10 µs steps below
/// 1 ms, 100 µs below 100 ms, then whole milliseconds; `None` is none
/// (an infinite wait, or a call without a timeout).
pub fn bucket(ns: Option<u64>) -> Option<u64> {
    let ns = ns?;
    let step = match ns {
        0..1_000_000 => 10_000,
        1_000_000..100_000_000 => 100_000,
        _ => 1_000_000,
    };
    Some((ns + step / 2) / step * step)
}

/// An NT timeout or due time (`LARGE_INTEGER`, 100 ns: negative relative,
/// else an absolute system time) as nanoseconds from now.
pub fn relative_ns(t: i64, system_now: u64) -> u64 {
    if t <= 0 {
        t.unsigned_abs().saturating_mul(100)
    } else {
        (t as u64).saturating_sub(system_now).saturating_mul(100)
    }
}

/// A timer this trace saw armed: its due time on the monotonic clock and
/// its period (0: one expiry).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Armed {
    pub due_ns: u64,
    pub period_ns: u64,
}

impl Armed {
    /// The expiry that ended a wait at `at`: the last due time not after
    /// `at`, or the first one for a wait that ended before it.
    pub fn expiry_before(self, at: u64) -> u64 {
        if self.period_ns == 0 || at <= self.due_ns {
            return self.due_ns;
        }
        self.due_ns + (at - self.due_ns) / self.period_ns * self.period_ns
    }

    /// The next expiry at or after `at`.
    pub fn expiry_after(self, at: u64) -> u64 {
        if self.period_ns == 0 || at <= self.due_ns {
            return self.due_ns;
        }
        self.due_ns + (at - self.due_ns).div_ceil(self.period_ns) * self.period_ns
    }
}

/// A signed histogram in [`BIN_NS`] bins from [`HIST_MIN_NS`].
#[derive(Clone, Debug)]
pub struct Hist {
    bins: Box<[u32]>,
    n: u64,
    sum: i128,
    sum_sq: f64,
    min: i64,
    max: i64,
}

impl Default for Hist {
    fn default() -> Self {
        Hist { bins: vec![0; BINS].into_boxed_slice(), n: 0, sum: 0, sum_sq: 0.0, min: i64::MAX, max: i64::MIN }
    }
}

impl Hist {
    pub fn add(&mut self, v: i64) {
        let i = ((v.saturating_sub(HIST_MIN_NS)).max(0) / BIN_NS).min(BINS as i64 - 1) as usize;
        self.bins[i] = self.bins[i].saturating_add(1);
        self.n += 1;
        self.sum += i128::from(v);
        self.sum_sq += (v as f64) * (v as f64);
        self.min = self.min.min(v);
        self.max = self.max.max(v);
    }

    pub fn count(&self) -> u64 {
        self.n
    }

    pub fn mean(&self) -> f64 {
        if self.n == 0 { 0.0 } else { self.sum as f64 / self.n as f64 }
    }

    pub fn stdev(&self) -> f64 {
        if self.n < 2 {
            return 0.0;
        }
        let m = self.mean();
        ((self.sum_sq / self.n as f64 - m * m).max(0.0)).sqrt()
    }

    /// The `q` quantile (0..=1), as the upper edge of its bin, clamped to
    /// the extremes seen.
    pub fn quantile(&self, q: f64) -> i64 {
        if self.n == 0 {
            return 0;
        }
        let want = ((q * self.n as f64).ceil() as u64).clamp(1, self.n);
        let mut seen = 0u64;
        for (i, &c) in self.bins.iter().enumerate() {
            seen += u64::from(c);
            if seen >= want {
                let upper = HIST_MIN_NS + (i as i64 + 1) * BIN_NS;
                return upper.clamp(self.min, self.max);
            }
        }
        self.max
    }

    /// The non-empty bins as `lower_us:count`, separated by spaces.
    pub fn bins_text(&self) -> String {
        let mut s = String::new();
        for (i, &c) in self.bins.iter().enumerate() {
            if c != 0 {
                let lower = HIST_MIN_NS + i as i64 * BIN_NS;
                let _ = write!(s, "{}{}:{c}", if s.is_empty() { "" } else { " " }, lower / 1000);
            }
        }
        s
    }
}

/// One traced call.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Record {
    /// When it entered the gate, on the monotonic clock.
    pub start_ns: u64,
    pub tid: u32,
    pub kind: Kind,
    /// The timeout or interval asked for, from the start; `None` for none.
    pub requested_ns: Option<u64>,
    /// A timer wait's: the timer's next expiry less the start.
    pub due_in_ns: Option<u64>,
    /// Whether the timer ended the wait (its handle was the one signalled).
    pub by_timer: bool,
    /// A wait another thread ended: the time from that thread's alert or
    /// signal (the last one at or after the wait's start) to the return.
    pub woken_ns: Option<u64>,
    pub elapsed_ns: u64,
    pub status: u32,
    /// A set's period (ms), a resolution call's request and answer.
    pub value: u64,
}

impl Record {
    /// How late the call returned: after its timer's expiry when a timer
    /// ended it, after its timeout when it timed out or was a delay;
    /// `None` when neither (signalled early, no timeout).
    pub fn lateness_ns(&self) -> Option<i64> {
        let over = |d: u64| self.elapsed_ns as i64 - d as i64;
        match self.kind {
            Kind::WaitTimer if self.by_timer => self.due_in_ns.map(over),
            Kind::Delay => self.requested_ns.map(over),
            Kind::Yield | Kind::DelayZero => Some(self.elapsed_ns as i64),
            _ if self.status == STATUS_TIMEOUT => self.requested_ns.map(over),
            _ => self.woken_ns.map(|w| w as i64),
        }
    }
}

/// The aggregation key.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
struct Key {
    kind: Kind,
    tid: u32,
    /// [`bucket`] of the requested timeout.
    requested: Option<u64>,
}

#[derive(Clone, Debug, Default)]
struct Stats {
    count: u64,
    timeouts: u64,
    signalled: u64,
    other: u64,
    elapsed_sum: u128,
    late: Hist,
    /// A timer wait's time to the expiry at its start.
    due_in: Hist,
    /// The values seen (set periods, resolutions), with their counts.
    values: BTreeMap<u64, u64>,
}

/// The aggregated trace; pure, so that it can be tested.
#[derive(Debug, Default)]
pub struct Aggregate {
    stats: HashMap<Key, Stats>,
    raw: Vec<Record>,
    raw_max: usize,
    dropped_raw: u64,
}

impl Aggregate {
    pub fn new(raw_max: usize) -> Aggregate {
        Aggregate { raw_max: raw_max.min(MAX_RAW), ..Aggregate::default() }
    }

    pub fn add(&mut self, r: Record) {
        let key = Key { kind: r.kind, tid: r.tid, requested: bucket(r.requested_ns) };
        let s = self.stats.entry(key).or_default();
        s.count += 1;
        match r.status {
            STATUS_TIMEOUT => s.timeouts += 1,
            0..=0x3F | 0x80..=0xBF => s.signalled += 1,
            _ => s.other += 1,
        }
        s.elapsed_sum += u128::from(r.elapsed_ns);
        if let Some(l) = r.lateness_ns() {
            s.late.add(l);
        }
        if let Some(d) = r.due_in_ns {
            s.due_in.add(d as i64);
        }
        if matches!(r.kind, Kind::SetTimer | Kind::SetTimerResolution | Kind::QueryTimerResolution) {
            *s.values.entry(r.value).or_default() += 1;
        }
        if self.raw.len() < self.raw_max {
            self.raw.push(r);
        } else if self.raw_max != 0 {
            self.dropped_raw += 1;
        }
    }

    /// The summary: one row per key, the most frequent first, then each
    /// key's lateness histogram.
    pub fn summary(&self, header: &str) -> String {
        let mut keys: Vec<(&Key, &Stats)> = self.stats.iter().collect();
        keys.sort_by(|a, b| b.1.count.cmp(&a.1.count).then(a.0.cmp(b.0)));
        let us = |ns: f64| ns / 1000.0;
        let mut out = String::new();
        let _ = writeln!(out, "{header}");
        let _ = writeln!(
            out,
            "kind\ttid\trequested_us\tcount\ttimeouts\tsignalled\tother\telapsed_mean_us\t\
             late_n\tlate_mean_us\tlate_sd_us\tlate_p50_us\tlate_p90_us\tlate_p99_us\tlate_min_us\tlate_max_us\t\
             due_in_mean_us\tdue_in_min_us\tdue_in_max_us\tvalues"
        );
        for (k, s) in &keys {
            let req = k.requested.map_or("-".to_string(), |r| format!("{:.0}", us(r as f64)));
            let elapsed = s.elapsed_sum as f64 / s.count.max(1) as f64;
            let l = &s.late;
            let (late_n, lm, lsd, p50, p90, p99, lmin, lmax) = if l.count() == 0 {
                (0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0)
            } else {
                (
                    l.count(),
                    us(l.mean()),
                    us(l.stdev()),
                    us(l.quantile(0.5) as f64),
                    us(l.quantile(0.9) as f64),
                    us(l.quantile(0.99) as f64),
                    us(l.min as f64),
                    us(l.max as f64),
                )
            };
            let (dm, dmin, dmax) = if s.due_in.count() == 0 {
                ("-".into(), "-".into(), "-".into())
            } else {
                (
                    format!("{:.1}", us(s.due_in.mean())),
                    format!("{:.1}", us(s.due_in.min as f64)),
                    format!("{:.1}", us(s.due_in.max as f64)),
                )
            };
            let values = if s.values.is_empty() {
                "-".to_string()
            } else {
                s.values.iter().take(16).map(|(v, c)| format!("{v}x{c}")).collect::<Vec<_>>().join(",")
            };
            let _ = writeln!(
                out,
                "{}\t{}\t{req}\t{}\t{}\t{}\t{}\t{:.1}\t{late_n}\t{lm:.1}\t{lsd:.1}\t{p50:.0}\t{p90:.0}\t{p99:.0}\t\
                 {lmin:.1}\t{lmax:.1}\t{dm}\t{dmin}\t{dmax}\t{values}",
                k.kind.name(),
                k.tid,
                s.count,
                s.timeouts,
                s.signalled,
                s.other,
                us(elapsed),
            );
        }
        let _ = writeln!(
            out,
            "\n# lateness histograms (a woken wait's: from the alert or signal to the return): lower edge in us:count, \
             5 us bins"
        );
        for (k, s) in &keys {
            if s.late.count() != 0 {
                let req = k.requested.map_or("-".to_string(), |r| format!("{:.0}", us(r as f64)));
                let _ = writeln!(out, "{}\t{}\t{req}\t{}", k.kind.name(), k.tid, s.late.bins_text());
            }
        }
        let _ = writeln!(out, "\n# timer waits' time to expiry at the wait's start: lower edge in us:count");
        for (k, s) in &keys {
            if s.due_in.count() != 0 {
                let req = k.requested.map_or("-".to_string(), |r| format!("{:.0}", us(r as f64)));
                let _ = writeln!(out, "{}\t{}\t{req}\t{}", k.kind.name(), k.tid, s.due_in.bins_text());
            }
        }
        out
    }

    /// The raw records, one line each, times in microseconds from `origin`.
    pub fn raw_text(&self, origin: u64) -> String {
        let mut out = String::from(
            "start_us\ttid\tkind\trequested_us\tdue_in_us\tby_timer\twoken_us\telapsed_us\tstatus\tvalue\n",
        );
        let opt = |v: Option<u64>| v.map_or("-".to_string(), |v| format!("{:.1}", v as f64 / 1000.0));
        for r in &self.raw {
            let _ = writeln!(
                out,
                "{:.1}\t{}\t{}\t{}\t{}\t{}\t{}\t{:.1}\t{:#x}\t{}",
                r.start_ns.saturating_sub(origin) as f64 / 1000.0,
                r.tid,
                r.kind.name(),
                opt(r.requested_ns),
                opt(r.due_in_ns),
                u8::from(r.by_timer),
                opt(r.woken_ns),
                r.elapsed_ns as f64 / 1000.0,
                r.status,
                r.value
            );
        }
        if self.dropped_raw != 0 {
            let _ = writeln!(out, "# {} further records not kept", self.dropped_raw);
        }
        out
    }
}

/// The window, on the monotonic clock.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Window {
    pub from_ns: u64,
    pub until_ns: u64,
}

impl Window {
    pub fn contains(&self, t: u64) -> bool {
        t >= self.from_ns && t < self.until_ns
    }
}

struct Inner {
    agg: Aggregate,
    timers: HashMap<u64, Armed>,
    /// The last alert per thread id, and the last signal per handle.
    alerts: HashMap<u32, u64>,
    signals: HashMap<u64, u64>,
    /// The thread hints and names set, one line each.
    events: Vec<String>,
    /// Each traced guest thread's host thread id.
    hosts: BTreeMap<u32, u32>,
}

/// The most thread-hint lines kept.
const MAX_EVENTS: usize = 4096;

/// The process's trace.
pub struct WaitTrace {
    opened_ns: u64,
    window: Window,
    path: PathBuf,
    inner: Mutex<Inner>,
}

impl std::fmt::Debug for WaitTrace {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WaitTrace").field("path", &self.path).field("window", &self.window).finish()
    }
}

static TRACE: std::sync::OnceLock<Option<Arc<WaitTrace>>> = std::sync::OnceLock::new();

/// The process's trace, opened from the environment at the first call.
pub fn get() -> Option<&'static WaitTrace> {
    TRACE.get_or_init(WaitTrace::from_env).as_deref()
}

fn env_secs(name: &str) -> Option<f64> {
    std::env::var(name).ok().and_then(|v| v.trim().parse::<f64>().ok()).filter(|v| v.is_finite() && *v >= 0.0)
}

impl WaitTrace {
    fn from_env() -> Option<Arc<WaitTrace>> {
        let p = std::env::var_os(VAR).filter(|p| !p.is_empty())?;
        let now = sys::timer::monotonic_ns();
        let from = env_secs(FROM_VAR).map_or(0, |s| (s * 1e9) as u64);
        let until = env_secs(FOR_VAR).map_or(u64::MAX, |s| now + from + (s * 1e9) as u64);
        let raw = std::env::var(RAW_VAR).ok().and_then(|v| v.trim().parse().ok()).unwrap_or(0);
        let path = std::path::absolute(Path::new(&p)).unwrap_or_else(|_| PathBuf::from(&p));
        let path = PathBuf::from(format!("{}.{}", path.display(), std::process::id()));
        let t = Arc::new(WaitTrace {
            opened_ns: now,
            window: Window { from_ns: now + from, until_ns: until },
            path,
            inner: Mutex::new(Inner {
                agg: Aggregate::new(raw),
                timers: HashMap::new(),
                alerts: HashMap::new(),
                signals: HashMap::new(),
                events: Vec::new(),
                hosts: BTreeMap::new(),
            }),
        });
        let w = t.clone();
        let spawned = std::thread::Builder::new().name("minwine-wtrace".into()).spawn(move || w.writer());
        if spawned.is_err() {
            return None;
        }
        Some(t)
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// The writer thread: the summary every [`WRITE_EVERY`], a last time
    /// after the window ends.
    fn writer(&self) {
        loop {
            std::thread::sleep(WRITE_EVERY);
            self.write();
            if sys::timer::monotonic_ns() >= self.window.until_ns {
                return;
            }
        }
    }

    fn write(&self) {
        let now = sys::timer::monotonic_ns();
        let secs = |t: u64| t.saturating_sub(self.opened_ns) as f64 / 1e9;
        let until = if self.window.until_ns == u64::MAX {
            "end".to_string()
        } else {
            format!("{:.1}", secs(self.window.until_ns))
        };
        let header = format!(
            "# minwine wait trace (D820): host pid {}, window {:.1} s to {until} s after the trace opened, written at {:.1} s",
            std::process::id(),
            secs(self.window.from_ns),
            secs(now)
        );
        let (summary, raw) = {
            let g = self.lock();
            let raw = (g.agg.raw_max != 0).then(|| g.agg.raw_text(self.window.from_ns));
            let mut summary = g.agg.summary(&header);
            let _ = writeln!(summary, "\n# thread hints set (whole process life): time_s caller target class value");
            for e in &g.events {
                let _ = writeln!(summary, "{e}");
            }
            let _ = writeln!(summary, "\n# threads: guest tid, host tid");
            for (guest, host) in &g.hosts {
                let _ = writeln!(summary, "{guest}\t{host}");
            }
            (summary, raw)
        };
        write_atomic(&self.path, &summary);
        if let Some(raw) = raw {
            write_atomic(&PathBuf::from(format!("{}.raw", self.path.display())), &raw);
        }
    }

    /// Note an armed timer (by handle) or its cancellation.
    pub fn arm(&self, handle: u64, armed: Option<Armed>) {
        let mut g = self.lock();
        match armed {
            Some(a) => g.timers.insert(handle, a),
            None => g.timers.remove(&handle),
        };
    }

    /// The first of `handles` this trace saw armed, with its index.
    pub fn timer_of(&self, handles: &[u64]) -> Option<(usize, Armed)> {
        let g = self.lock();
        handles.iter().enumerate().find_map(|(i, h)| g.timers.get(h).map(|&a| (i, a)))
    }

    /// Record `r`, made on host thread `host_tid`.
    pub fn record(&self, r: Record, host_tid: u32) {
        let mut g = self.lock();
        g.hosts.entry(r.tid).or_insert(host_tid);
        if self.window.contains(r.start_ns) {
            g.agg.add(r);
        }
    }

    /// Note an alert of thread `tid` or a signal of `handle` at `at`.
    pub fn signalled(&self, tid: Option<u32>, handle: Option<u64>, at: u64) {
        let mut g = self.lock();
        if let Some(t) = tid {
            g.alerts.insert(t, at);
        }
        if let Some(h) = handle {
            g.signals.insert(h, at);
        }
    }

    /// When the wait that started at `start` was woken by an alert of `tid`
    /// or a signal of `handle`, the time from that to `end`.
    pub fn woken(&self, tid: Option<u32>, handle: Option<u64>, start: u64, end: u64) -> Option<u64> {
        let g = self.lock();
        let at = match (tid, handle) {
            (Some(t), _) => g.alerts.get(&t).copied(),
            (_, Some(h)) => g.signals.get(&h).copied(),
            _ => None,
        }?;
        (at >= start && at <= end).then(|| end - at)
    }

    /// Note a thread hint (any time, not only in the window).
    pub fn event(&self, line: String) {
        let mut g = self.lock();
        if g.events.len() < MAX_EVENTS {
            g.events.push(line);
        }
    }
}

impl<H: Host> Runtime<H> {
    /// Dispatch call `nr` of `kind` and record it in `trace` (D820).
    pub(crate) fn dispatch_traced(&self, trace: &WaitTrace, kind: Kind, nr: Sysno, call: &RawCall) -> GateResult {
        let a = call.args;
        let mem = &*self.mem;
        let li = |p: u64| if p == 0 { None } else { mem.read_u64(p).ok().map(|v| v as i64) };
        let system_now = || (UNIX_EPOCH_AS_NT as u64).saturating_add(sys::timer::realtime_ns() / 100);
        let start = sys::timer::monotonic_ns();
        let mut handles = [0u64; MAX_WAIT_HANDLES];
        let mut count = 0;
        let timeout = match nr {
            Sysno::NtWaitForSingleObject => {
                (handles[0], count) = (a[0], 1);
                a[2]
            }
            Sysno::NtWaitForMultipleObjects => {
                count = (a[0] as usize).min(MAX_WAIT_HANDLES);
                for (i, h) in handles.iter_mut().take(count).enumerate() {
                    *h = mem.read_pod(GuestPtr::<u64>::new(a[1]).add(i)).unwrap_or(0);
                }
                a[4]
            }
            Sysno::NtSignalAndWaitForSingleObject => {
                (handles[0], count) = (a[1], 1);
                a[3]
            }
            Sysno::NtDelayExecution | Sysno::NtWaitForAlertByThreadId => a[1],
            Sysno::NtRemoveIoCompletion | Sysno::NtRemoveIoCompletionEx => a[4],
            _ => 0,
        };
        let requested = li(timeout).map(|t| relative_ns(t, system_now()));
        let timer = trace.timer_of(&handles[..count]);
        let kind = match kind {
            Kind::Delay if requested == Some(0) => Kind::DelayZero,
            _ if timer.is_some() => Kind::WaitTimer,
            k => k,
        };
        // A set's handle, due time and period (ns), read before it runs.
        let set = match nr {
            Sysno::NtSetTimer => li(a[1]).map(|d| (a[0], d, u64::from(a[5] as u32) * 1_000_000)),
            Sysno::NtSetTimerEx if a[1] == 0 && a[2] != 0 => li(a[2]).map(|d| {
                let info = GuestPtr::<TimerSetCoalescableTimerInfo>::new(a[2]);
                let ms = mem.read_pod(field!(info, TimerSetCoalescableTimerInfo.period)).unwrap_or(0);
                (a[0], d, u64::from(ms) * 1_000_000)
            }),
            Sysno::NtSetTimer2 => {
                li(a[1]).map(|d| (a[0], d, li(a[2]).filter(|&p| p > 0).map_or(0, |p| p as u64 * 100)))
            }
            _ => None,
        };
        let set_system_now = system_now();
        let r = self.dispatch_nr(nr, call);
        let end = sys::timer::monotonic_ns();
        let GateResult::Return(st) = r else { return r };
        let ok = (st as i32) >= 0;
        match nr {
            Sysno::NtAlertThreadByThreadId if ok => trace.signalled(Some(a[0] as u32), None, start),
            Sysno::NtSetEvent | Sysno::NtPulseEvent | Sysno::NtReleaseSemaphore if ok => {
                trace.signalled(None, Some(a[0]), start)
            }
            Sysno::NtSetInformationThread => self.trace_thread_info(trace, call, st, start),
            _ => {}
        }
        // A wait another thread ended (not by its timeout or its timer).
        let woken = match nr {
            Sysno::NtWaitForAlertByThreadId if st == ALERTED => trace.woken(Some(self.tid()), None, start, end),
            Sysno::NtWaitForSingleObject | Sysno::NtSignalAndWaitForSingleObject | Sysno::NtWaitForMultipleObjects
                if timer.is_none() && (st as usize) < count =>
            {
                trace.woken(None, Some(handles[st as usize]), start, end)
            }
            _ => None,
        };
        let mut value = 0;
        match nr {
            _ if !ok => {}
            Sysno::NtSetTimer | Sysno::NtSetTimerEx | Sysno::NtSetTimer2 => {
                if let Some((h, due, period_ns)) = set {
                    let due_ns = start + relative_ns(due, set_system_now);
                    trace.arm(h, Some(Armed { due_ns, period_ns }));
                    value = period_ns / 1_000_000;
                }
            }
            Sysno::NtCancelTimer | Sysno::NtCancelTimer2 => trace.arm(a[0], None),
            // The request (0 for a release) times 1,000,000 plus the answer.
            Sysno::NtSetTimerResolution => {
                let desired = if a[1] as u8 != 0 { a[0] as u32 } else { 0 };
                let actual = mem.read_u32(a[2]).unwrap_or(0);
                value = u64::from(desired) * 1_000_000 + u64::from(actual);
            }
            Sysno::NtQueryTimerResolution => value = u64::from(mem.read_u32(a[2]).unwrap_or(0)),
            _ => {}
        }
        let by_timer = timer.is_some_and(|(i, _)| st as usize == i);
        let due_in = timer.map(|(_, t)| {
            let expiry = if by_timer { t.expiry_before(end) } else { t.expiry_after(start) };
            expiry.saturating_sub(start)
        });
        let requested = match kind {
            Kind::SetTimer => set.map(|(_, d, _)| relative_ns(d, set_system_now)),
            _ => requested,
        };
        trace.record(
            Record {
                start_ns: start,
                tid: self.tid(),
                kind,
                requested_ns: requested,
                due_in_ns: due_in,
                by_timer,
                woken_ns: woken,
                elapsed_ns: end - start,
                status: st,
                value,
            },
            sys::thread::gettid_cached(),
        );
        r
    }
}

impl<H: Host> Runtime<H> {
    /// List an `NtSetInformationThread` of a scheduling hint or a name.
    fn trace_thread_info(&self, trace: &WaitTrace, call: &RawCall, st: u32, at: u64) {
        let [h, class, info, length, ..] = call.args;
        let class = class as u32;
        let mem = &*self.mem;
        let value = match class {
            th::PRIORITY | th::BASE_PRIORITY | th::IDEAL_PROCESSOR | th::PRIORITY_BOOST => {
                format!("{}", mem.read_u32(info).map_or(-1, |v| v as i32))
            }
            th::AFFINITY_MASK => format!("{:#x}", mem.read_u64(info).unwrap_or(0)),
            th::NAME_INFORMATION if length >= 16 => format!("{:?}", thread_name(mem, info)),
            _ => return,
        };
        let target = self
            .in_process
            .as_ref()
            .and_then(|g| {
                let (_, ctx) = self.gateway();
                g.with_nt_layer(|nt| nt.thread_id_of(&ctx, Handle(h)))
            })
            .map_or("?".to_string(), |t| t.to_string());
        let secs = at.saturating_sub(trace.opened_ns) as f64 / 1e9;
        trace.event(format!("{secs:.3}\t{}\t{target}\t{class}\t{value}\t{st:#x}", self.tid()));
    }
}

/// The text of the `THREAD_NAME_INFORMATION` (a `UNICODE_STRING`) at
/// `info`, at most 256 characters; unreadable parts read as NULs.
pub(crate) fn thread_name(mem: &dyn guest_mem::GuestMemory, info: u64) -> String {
    let name = mem.read_pod(GuestPtr::<UnicodeString>::new(info)).unwrap_or_default();
    let buf = GuestPtr::<u16>::new(name.buffer.addr());
    let n = usize::from(name.length).min(512) / 2;
    let units: Vec<u16> = (0..n).map(|i| mem.read_pod(buf.add(i)).unwrap_or(0)).collect();
    String::from_utf16_lossy(&units)
}

/// `STATUS_ALERTED`.
const ALERTED: u32 = 0x101;

/// The most handles a traced wait looks at (`MAXIMUM_WAIT_OBJECTS`).
const MAX_WAIT_HANDLES: usize = 64;

fn write_atomic(path: &Path, text: &str) {
    let tmp = PathBuf::from(format!("{}.tmp", path.display()));
    if std::fs::write(&tmp, text).is_ok() {
        let _ = std::fs::rename(&tmp, path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rec(kind: Kind, requested_us: Option<u64>, elapsed_us: u64, status: u32) -> Record {
        Record {
            start_ns: 0,
            tid: 4,
            kind,
            requested_ns: requested_us.map(|u| u * 1000),
            due_in_ns: None,
            by_timer: false,
            woken_ns: None,
            elapsed_ns: elapsed_us * 1000,
            status,
            value: 0,
        }
    }

    #[test]
    fn buckets_round_by_magnitude() {
        assert_eq!(bucket(None), None);
        assert_eq!(bucket(Some(0)), Some(0));
        assert_eq!(bucket(Some(4_999)), Some(0));
        assert_eq!(bucket(Some(5_000)), Some(10_000));
        assert_eq!(bucket(Some(1_000_000)), Some(1_000_000));
        assert_eq!(bucket(Some(1_049_999)), Some(1_000_000));
        assert_eq!(bucket(Some(1_050_000)), Some(1_100_000));
        assert_eq!(bucket(Some(150_400_000)), Some(150_000_000));
    }

    #[test]
    fn nt_times_become_relative_nanoseconds() {
        assert_eq!(relative_ns(-10_000, 0), 1_000_000);
        assert_eq!(relative_ns(0, 5), 0);
        assert_eq!(relative_ns(1_000_010, 1_000_000), 1_000);
        assert_eq!(relative_ns(5, 1_000_000), 0);
    }

    #[test]
    fn a_periodic_timer_s_expiries_around_a_time() {
        let one = Armed { due_ns: 1_000, period_ns: 0 };
        assert_eq!((one.expiry_before(5_000), one.expiry_after(5_000)), (1_000, 1_000));
        let p = Armed { due_ns: 1_000, period_ns: 300 };
        assert_eq!(p.expiry_before(500), 1_000);
        assert_eq!(p.expiry_before(1_650), 1_600);
        assert_eq!(p.expiry_after(1_650), 1_900);
        assert_eq!(p.expiry_after(1_600), 1_600);
    }

    #[test]
    fn lateness_follows_the_outcome() {
        // A delay: elapsed less the interval.
        assert_eq!(rec(Kind::Delay, Some(1_000), 1_052, 0).lateness_ns(), Some(52_000));
        // A wait that timed out, and one an object ended first.
        assert_eq!(rec(Kind::WaitSingle, Some(2_000), 2_010, STATUS_TIMEOUT).lateness_ns(), Some(10_000));
        assert_eq!(rec(Kind::WaitSingle, Some(2_000), 700, 0).lateness_ns(), None);
        // A timer wait the timer ended: elapsed less the time to its expiry.
        let mut t = rec(Kind::WaitTimer, None, 4_080, 0);
        t.due_in_ns = Some(4_000_000);
        assert_eq!(t.lateness_ns(), None);
        t.by_timer = true;
        assert_eq!(t.lateness_ns(), Some(80_000));
        // A yield: its whole time.
        assert_eq!(rec(Kind::Yield, None, 3, 0).lateness_ns(), Some(3_000));
        // A wait another thread ended: from its alert to the return.
        let mut w = rec(Kind::WaitAlert, None, 900, 0x101);
        w.woken_ns = Some(12_000);
        assert_eq!(w.lateness_ns(), Some(12_000));
    }

    #[test]
    fn the_histogram_s_quantiles_and_moments() {
        let mut h = Hist::default();
        for v in [10_000i64, 12_000, 14_000, 50_000] {
            h.add(v);
        }
        assert_eq!(h.count(), 4);
        assert_eq!(h.mean(), 21_500.0);
        // The bins are 5 µs wide: 10, 12 and 14 µs sit in [10, 15), whose
        // upper edge is the quantile.
        assert_eq!(h.quantile(0.5), 15_000);
        assert_eq!(h.quantile(0.75), 15_000);
        assert_eq!(h.quantile(1.0), 50_000);
        assert_eq!(h.bins_text(), "10:3 50:1");
        // Out of range on both sides lands in the end bins.
        h.add(-5_000_000);
        h.add(90_000_000);
        assert!(h.bins_text().starts_with("-1000:1 "));
        assert!(h.bins_text().ends_with(" 19995:1"));
    }

    #[test]
    fn the_summary_aggregates_per_kind_thread_and_request() {
        let mut a = Aggregate::new(2);
        a.add(rec(Kind::Delay, Some(1_000), 1_050, 0));
        a.add(rec(Kind::Delay, Some(1_000), 1_060, 0));
        a.add(rec(Kind::WaitSingle, Some(16_000), 16_020, STATUS_TIMEOUT));
        let s = a.summary("# test");
        let lines: Vec<&str> = s.lines().collect();
        assert_eq!(lines[0], "# test");
        assert!(lines[1].starts_with("kind\ttid\trequested_us\tcount"));
        let delay: Vec<&str> = lines[2].split('\t').collect();
        assert_eq!(&delay[..8], &["delay", "4", "1000", "2", "0", "2", "0", "1055.0"]);
        assert_eq!(delay[8], "2");
        assert_eq!(delay[9], "55.0");
        let wait: Vec<&str> = lines[3].split('\t').collect();
        assert_eq!(&wait[..5], &["wait-single", "4", "16000", "1", "1"]);
        assert!(s.contains("delay\t4\t1000\t50:1 60:1"));
        // Two raw records kept, the third counted as dropped.
        let raw = a.raw_text(0);
        assert_eq!(raw.lines().count(), 4);
        assert!(raw.lines().nth(1).unwrap().starts_with("0.0\t4\tdelay\t1000.0\t-\t0\t-\t1050.0\t0x0\t0"));
        assert!(raw.ends_with("# 1 further records not kept\n"));
    }

    #[test]
    fn the_window_bounds_records() {
        let w = Window { from_ns: 10, until_ns: 20 };
        assert!(!w.contains(9));
        assert!(w.contains(10));
        assert!(!w.contains(20));
    }

    #[test]
    fn the_traced_calls() {
        assert_eq!(Kind::of(Sysno::NtDelayExecution), Some(Kind::Delay));
        assert_eq!(Kind::of(Sysno::NtSetTimerEx), Some(Kind::SetTimer));
        assert_eq!(Kind::of(Sysno::NtClose), None);
    }
}
