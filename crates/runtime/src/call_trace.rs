//! The NT call trace (D999): every call through the gate, for finding what
//! a program (a DRM-protected game in particular) asks of the NT layer. The
//! host variable [`VAR`] names its file; unset or empty, nothing is traced
//! and the gate pays one load per call.
//!
//! Two files, both suffixed with the host pid as the wait trace's are
//! (a child process traces into its own):
//! - `<file>.<pid>`: one line per call, appended by a writer thread at
//!   least every [`FLUSH_EVERY`] and at once when a call ends the process,
//!   so a run that stops in an error window or a crash still leaves it. At
//!   most [`MAX_RAW_LINES`] lines; later calls are still counted.
//! - `<file>.<pid>.summary`: rewritten atomically every
//!   [`SUMMARY_EVERY`] flushes and at process exit: counts per (call,
//!   result, information class), the failing results first, then the last
//!   [`LAST_FAILS`] failing calls in order and the guest's log lines.
//!
//! A raw `syscall` (D953) reaches the gate through ntdll's `Zw*` stub of
//! its number, so it is traced as that call; a raw number with no export
//! never reaches the gate, but ntdll's one-time log line about it does, and
//! the summary lists those lines.

use std::collections::{HashMap, VecDeque};
use std::fmt::Write as _;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use nt_types::{NtStatus, Sysno};
use sys::gate::GateResult;

/// The host variable naming the trace's file.
pub const VAR: &str = "MINWINE_TRACE_CALLS";
/// The longest the raw lines wait in memory.
pub const FLUSH_EVERY: Duration = Duration::from_millis(250);
/// The summary is rewritten every this many flushes.
pub const SUMMARY_EVERY: u32 = 4;
/// Raw lines written at most; calls past them are only counted.
pub const MAX_RAW_LINES: u64 = 2_000_000;
/// Raw bytes held between flushes at most; lines past them are dropped
/// (and counted as dropped).
pub const MAX_PENDING: usize = 64 << 20;
/// Failing calls the summary lists in order.
pub const LAST_FAILS: usize = 200;
/// Guest log lines the summary keeps.
pub const MAX_LOGS: usize = 4096;

/// What a call is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Name {
    /// A call of the table, by its NT name.
    Known(&'static str),
    /// A record whose number is not in the table.
    Unknown(u32),
}

impl std::fmt::Display for Name {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Name::Known(n) => f.write_str(n),
            Name::Unknown(nr) => write!(f, "unknown#{nr}({nr:#x})"),
        }
    }
}

/// How a call ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Outcome {
    Status(u32),
    Exit(u32),
    ExitThread(u32),
}

impl From<GateResult> for Outcome {
    fn from(r: GateResult) -> Outcome {
        match r {
            GateResult::Return(s) => Outcome::Status(s),
            GateResult::Exit(c) => Outcome::Exit(c),
            GateResult::ExitThread(c) => Outcome::ExitThread(c),
        }
    }
}

impl Outcome {
    /// A status with the error or warning severity (`NT_SUCCESS` false).
    pub fn failed(self) -> bool {
        matches!(self, Outcome::Status(s) if (s as i32) < 0)
    }
}

impl std::fmt::Display for Outcome {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Outcome::Status(s) => write!(f, "{}", NtStatus(*s)),
            Outcome::Exit(c) => write!(f, "ExitProcess({c:#x})"),
            Outcome::ExitThread(c) => write!(f, "ExitThread({c:#x})"),
        }
    }
}

/// The argument slot holding the information class of call `nr`, for the
/// calls that take one.
pub fn class_slot(nr: Sysno) -> Option<usize> {
    Some(match nr {
        Sysno::NtQuerySystemInformation => 0,
        Sysno::NtQueryInformationProcess
        | Sysno::NtSetInformationProcess
        | Sysno::NtQueryInformationThread
        | Sysno::NtSetInformationThread
        | Sysno::NtQueryObject
        | Sysno::NtQueryInformationToken
        | Sysno::NtQueryKey => 1,
        Sysno::NtQueryVirtualMemory | Sysno::NtQueryValueKey => 2,
        Sysno::NtQueryInformationFile | Sysno::NtSetInformationFile | Sysno::NtQueryVolumeInformationFile => 4,
        _ => return None,
    })
}

/// One traced call.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Record {
    pub seq: u64,
    /// Nanoseconds since the trace opened, at the call's entry.
    pub start_ns: u64,
    pub elapsed_ns: u64,
    pub host_tid: u32,
    pub guest_tid: u32,
    pub name: Name,
    pub class: Option<u32>,
    pub outcome: Outcome,
}

/// The header line of the raw file.
pub const RAW_HEADER: &str = "# seq\tms\thost_tid\tguest_tid\tcall\tclass\tresult\telapsed_us";

impl Record {
    /// Its raw line, tab-separated, ending in a newline.
    pub fn line(&self, out: &mut String) {
        let class = self.class.map_or("-".to_string(), |c| c.to_string());
        let _ = writeln!(
            out,
            "{}\t{:.3}\t{}\t{}\t{}\t{class}\t{}\t{:.1}",
            self.seq,
            self.start_ns as f64 / 1e6,
            self.host_tid,
            self.guest_tid,
            self.name,
            self.outcome,
            self.elapsed_ns as f64 / 1e3
        );
    }
}

/// The counts and the in-memory raw lines; pure, host-testable.
#[derive(Debug, Default)]
pub struct Aggregate {
    pub counts: HashMap<(Name, Outcome, Option<u32>), u64>,
    pub last_fails: VecDeque<Record>,
    pub logs: Vec<String>,
    pub pending: String,
    pub raw_lines: u64,
    pub dropped: u64,
    pub total: u64,
}

impl Aggregate {
    pub fn add(&mut self, r: Record) {
        self.total += 1;
        *self.counts.entry((r.name, r.outcome, r.class)).or_default() += 1;
        if r.outcome.failed() {
            if self.last_fails.len() == LAST_FAILS {
                self.last_fails.pop_front();
            }
            self.last_fails.push_back(r);
        }
        if self.raw_lines >= MAX_RAW_LINES || self.pending.len() >= MAX_PENDING {
            self.dropped += 1;
            return;
        }
        self.raw_lines += 1;
        r.line(&mut self.pending);
    }

    /// A guest log line (`MinwineLog`), made by call `seq`.
    pub fn log(&mut self, seq: u64, text: &str) {
        if self.logs.len() < MAX_LOGS {
            self.logs.push(format!("{seq}\t{text}"));
        }
        if self.raw_lines < MAX_RAW_LINES && self.pending.len() < MAX_PENDING {
            self.raw_lines += 1;
            let _ = writeln!(self.pending, "{seq}\tlog\t{text}");
        }
    }

    /// The summary text under `header`.
    pub fn summary(&self, header: &str) -> String {
        let mut rows: Vec<_> = self.counts.iter().collect();
        // Failing results first, then by count, then by name.
        rows.sort_by(|(ka, ca), (kb, cb)| kb.1.failed().cmp(&ka.1.failed()).then(cb.cmp(ca)).then(ka.cmp(kb)));
        let mut out = String::new();
        let _ = writeln!(out, "{header}");
        let _ = writeln!(
            out,
            "# calls {}, raw lines {} (limit {MAX_RAW_LINES}), raw lines dropped {}",
            self.total, self.raw_lines, self.dropped
        );
        let mut failing = 0;
        for ((_, o, _), _) in &rows {
            if o.failed() {
                failing += 1;
            }
        }
        let _ = writeln!(out, "\n# failing results ({failing} rows): count\tcall\tclass\tresult");
        let mut shown_ok_header = false;
        for ((name, outcome, class), count) in rows {
            if !outcome.failed() && !shown_ok_header {
                let _ = writeln!(out, "\n# other results: count\tcall\tclass\tresult");
                shown_ok_header = true;
            }
            let class = class.map_or("-".to_string(), |c| c.to_string());
            let _ = writeln!(out, "{count}\t{name}\t{class}\t{outcome}");
        }
        let _ = writeln!(out, "\n# last {} failing calls, in order\n{RAW_HEADER}", self.last_fails.len());
        for r in &self.last_fails {
            r.line(&mut out);
        }
        let _ = writeln!(out, "\n# guest log lines ({}): seq of the MinwineLog call\ttext", self.logs.len());
        for l in &self.logs {
            let _ = writeln!(out, "{l}");
        }
        out
    }
}

pub struct CallTrace {
    opened_ns: u64,
    raw_path: PathBuf,
    summary_path: PathBuf,
    names: HashMap<u32, &'static str>,
    seq: AtomicU64,
    inner: Mutex<Aggregate>,
    /// The raw file, appended under its own lock.
    file: Mutex<Option<std::fs::File>>,
}

impl std::fmt::Debug for CallTrace {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CallTrace").field("raw_path", &self.raw_path).finish()
    }
}

static TRACE: std::sync::OnceLock<Option<Arc<CallTrace>>> = std::sync::OnceLock::new();

/// The process's trace, opened from the environment at the first call.
pub fn get() -> Option<&'static CallTrace> {
    TRACE.get_or_init(CallTrace::from_env).as_deref()
}

fn write_atomic(path: &Path, text: &str) {
    let tmp = PathBuf::from(format!("{}.tmp", path.display()));
    if std::fs::write(&tmp, text).is_ok() {
        let _ = std::fs::rename(&tmp, path);
    }
}

impl CallTrace {
    fn from_env() -> Option<Arc<CallTrace>> {
        let p = std::env::var_os(VAR).filter(|p| !p.is_empty())?;
        let path = std::path::absolute(Path::new(&p)).unwrap_or_else(|_| PathBuf::from(&p));
        let raw_path = PathBuf::from(format!("{}.{}", path.display(), std::process::id()));
        let summary_path = PathBuf::from(format!("{}.summary", raw_path.display()));
        let mut file = std::fs::File::create(&raw_path).ok()?;
        let _ = writeln!(file, "# minwine NT call trace (D999): host pid {}\n{RAW_HEADER}", std::process::id());
        let names = nt_types::SYSCALLS.iter().map(|d| (d.nr as u32, d.name)).collect();
        let t = Arc::new(CallTrace {
            opened_ns: sys::timer::monotonic_ns(),
            raw_path,
            summary_path,
            names,
            seq: AtomicU64::new(0),
            inner: Mutex::new(Aggregate::default()),
            file: Mutex::new(Some(file)),
        });
        let w = t.clone();
        std::thread::Builder::new().name("minwine-ctrace".into()).spawn(move || w.writer()).ok()?;
        Some(t)
    }

    fn lock(&self) -> MutexGuard<'_, Aggregate> {
        self.inner.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// The next sequence number and the entry time, taken at a call's entry.
    pub fn enter(&self) -> (u64, u64) {
        (self.seq.fetch_add(1, Ordering::Relaxed), sys::timer::monotonic_ns())
    }

    /// The name of raw number `nr`.
    pub fn name(&self, nr: u32) -> Name {
        self.names.get(&nr).map_or(Name::Unknown(nr), |n| Name::Known(n))
    }

    /// Record a call that entered at `entry` (from [`CallTrace::enter`]).
    pub fn record(&self, entry: (u64, u64), nr: u32, class: Option<u32>, guest_tid: u32, r: GateResult) {
        let now = sys::timer::monotonic_ns();
        let rec = Record {
            seq: entry.0,
            start_ns: entry.1.saturating_sub(self.opened_ns),
            elapsed_ns: now.saturating_sub(entry.1),
            host_tid: sys::thread::gettid_cached(),
            guest_tid,
            name: self.name(nr),
            class,
            outcome: r.into(),
        };
        self.lock().add(rec);
        if matches!(r, GateResult::Exit(_)) {
            self.flush(true);
        }
    }

    /// A guest log line made by call `seq`.
    pub fn log(&self, seq: u64, text: &str) {
        self.lock().log(seq, text);
    }

    fn writer(&self) {
        let mut tick = 0u32;
        loop {
            std::thread::sleep(FLUSH_EVERY);
            tick = tick.wrapping_add(1);
            self.flush(tick.is_multiple_of(SUMMARY_EVERY));
        }
    }

    /// Append the pending raw lines; with `summary`, rewrite the summary.
    pub fn flush(&self, summary: bool) {
        let (pending, text) = {
            let mut g = self.lock();
            let pending = std::mem::take(&mut g.pending);
            let text = summary.then(|| {
                g.summary(&format!(
                    "# minwine NT call trace summary (D999): host pid {}, written at {:.3} s",
                    std::process::id(),
                    sys::timer::monotonic_ns().saturating_sub(self.opened_ns) as f64 / 1e9
                ))
            });
            (pending, text)
        };
        {
            let mut f = self.file.lock().unwrap_or_else(|p| p.into_inner());
            if let Some(file) = f.as_mut()
                && !pending.is_empty()
                && file.write_all(pending.as_bytes()).is_err()
            {
                *f = None;
            }
        }
        if let Some(text) = text {
            write_atomic(&self.summary_path, &text);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rec(seq: u64, name: Name, outcome: Outcome, class: Option<u32>) -> Record {
        Record { seq, start_ns: 1_500_000, elapsed_ns: 2_000, host_tid: 7, guest_tid: 8, name, class, outcome }
    }

    #[test]
    fn call_trace_line_format() {
        let mut s = String::new();
        rec(3, Name::Known("NtQueryInformationProcess"), Outcome::Status(0xC000_0003), Some(36)).line(&mut s);
        assert_eq!(s, "3\t1.500\t7\t8\tNtQueryInformationProcess\t36\tSTATUS_INVALID_INFO_CLASS (0xc0000003)\t2.0\n");
        let mut s = String::new();
        rec(4, Name::Unknown(0x9999), Outcome::Exit(1), None).line(&mut s);
        assert!(s.contains("\tunknown#39321(0x9999)\t-\tExitProcess(0x1)\t"), "{s}");
    }

    #[test]
    fn call_trace_outcomes() {
        assert!(Outcome::Status(0xC000_0002).failed());
        assert!(Outcome::Status(0x8000_0005).failed());
        assert!(!Outcome::Status(0x103).failed());
        assert!(!Outcome::Exit(0xC000_0005).failed());
        assert_eq!(Outcome::from(GateResult::ExitThread(2)), Outcome::ExitThread(2));
    }

    #[test]
    fn call_trace_class_slots() {
        assert_eq!(class_slot(Sysno::NtQuerySystemInformation), Some(0));
        assert_eq!(class_slot(Sysno::NtQueryInformationThread), Some(1));
        assert_eq!(class_slot(Sysno::NtQueryVirtualMemory), Some(2));
        assert_eq!(class_slot(Sysno::NtQueryInformationFile), Some(4));
        assert_eq!(class_slot(Sysno::NtClose), None);
    }

    #[test]
    fn call_trace_summary_lists_failures_first() {
        let mut a = Aggregate::default();
        for i in 0..5 {
            a.add(rec(i, Name::Known("NtClose"), Outcome::Status(0), None));
        }
        a.add(rec(5, Name::Known("NtQuerySystemInformation"), Outcome::Status(0xC000_0003), Some(200)));
        a.add(rec(6, Name::Unknown(4000), Outcome::Status(0xC000_0002), None));
        a.add(rec(7, Name::Unknown(4000), Outcome::Status(0xC000_0002), None));
        a.log(8, "ntdll: raw syscall number 0x00000999 names no Zw export");
        let s = a.summary("# h");
        let fail = s.find("2\tunknown#4000").expect("unknown counted");
        let fail2 = s.find("1\tNtQuerySystemInformation\t200\t").expect("class kept");
        let ok = s.find("5\tNtClose\t-\tSTATUS_SUCCESS").expect("success counted");
        assert!(fail < fail2 && fail2 < ok, "{s}");
        assert!(s.contains("# failing results (2 rows)"), "{s}");
        assert!(s.contains("# last 3 failing calls"), "{s}");
        assert!(s.contains("8\tntdll: raw syscall number 0x00000999"), "{s}");
        assert!(s.contains("# calls 8,"), "{s}");
        assert_eq!(a.pending.lines().count(), 9);
    }

    #[test]
    fn call_trace_bounds_the_failure_ring() {
        let mut a = Aggregate::default();
        for i in 0..(LAST_FAILS as u64 + 10) {
            a.add(rec(i, Name::Known("NtOpenKey"), Outcome::Status(0xC000_0034), None));
        }
        assert_eq!(a.last_fails.len(), LAST_FAILS);
        assert_eq!(a.last_fails.front().map(|r| r.seq), Some(10));
        assert_eq!(a.counts.values().sum::<u64>(), LAST_FAILS as u64 + 10);
    }

    #[test]
    fn call_trace_raw_limit_keeps_counting() {
        let mut a = Aggregate { raw_lines: MAX_RAW_LINES, ..Aggregate::default() };
        a.add(rec(1, Name::Known("NtClose"), Outcome::Status(0), None));
        assert!(a.pending.is_empty());
        assert_eq!((a.dropped, a.total), (1, 1));
    }
}
