//! CPU time per thread of an engine's processes over a measured window
//! (D827): what a frame costs the engine, not the whole system.
//!
//! MangoHud's `cpu_load` is the system's load, compositor and runner
//! included. This module reads each thread of the run's own processes
//! (those holding the run's mark, Proton's wineserver among them) from
//! `/proc`: the time on a CPU from `schedstat` (nanoseconds) and the user
//! and system split from `stat` (clock ticks). Two samples, at the start
//! and the end of MangoHud's log, give each thread's CPU in the window;
//! divided by the log's frames, the CPU time per frame.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::time::Instant;

/// One thread at one moment.
#[derive(Clone, Debug, PartialEq)]
pub struct Sample {
    pub pid: u32,
    pub tid: u32,
    /// The process's and the thread's `comm`.
    pub process: String,
    pub thread: String,
    /// Time on a CPU (`schedstat`'s first field), ns.
    pub cpu_ns: u64,
    /// `stat`'s utime and stime, in clock ticks.
    pub user_ticks: u64,
    pub sys_ticks: u64,
    /// Voluntary context switches: how often it slept, and so was woken.
    pub wakeups: u64,
}

/// Every thread of `pids` now, and when.
pub fn snapshot(pids: &[u32]) -> (Instant, Vec<Sample>) {
    let at = Instant::now();
    let mut out = Vec::new();
    for &pid in pids {
        let process = comm(&format!("/proc/{pid}/comm"));
        let Ok(rd) = std::fs::read_dir(format!("/proc/{pid}/task")) else { continue };
        for e in rd.flatten() {
            let Some(tid) = e.file_name().to_str().and_then(|s| s.parse::<u32>().ok()) else { continue };
            let base = format!("/proc/{pid}/task/{tid}");
            let Some(cpu_ns) = std::fs::read_to_string(format!("{base}/schedstat"))
                .ok()
                .and_then(|s| s.split_whitespace().next()?.parse().ok())
            else {
                continue;
            };
            let (user_ticks, sys_ticks) =
                std::fs::read_to_string(format!("{base}/stat")).ok().and_then(|s| ticks(&s)).unwrap_or((0, 0));
            out.push(Sample {
                pid,
                tid,
                process: process.clone(),
                thread: comm(&format!("{base}/comm")),
                cpu_ns,
                user_ticks,
                sys_ticks,
                wakeups: std::fs::read_to_string(format!("{base}/status")).ok().and_then(|s| wakeups(&s)).unwrap_or(0),
            });
        }
    }
    (at, out)
}

fn comm(path: &str) -> String {
    std::fs::read_to_string(path).map(|s| s.trim_end().to_string()).unwrap_or_else(|_| "?".into())
}

/// `stat`'s utime and stime (fields 14 and 15), after the `comm` in
/// parentheses, which may hold spaces.
fn ticks(stat: &str) -> Option<(u64, u64)> {
    let rest = stat.rsplit_once(')')?.1;
    let f: Vec<&str> = rest.split_whitespace().collect();
    // rest[0] is field 3 (state): utime is field 14, stime 15.
    Some((f.get(11)?.parse().ok()?, f.get(12)?.parse().ok()?))
}

/// `status`'s count of voluntary context switches.
fn wakeups(status: &str) -> Option<u64> {
    status.lines().find_map(|l| l.strip_prefix("voluntary_ctxt_switches:"))?.trim().parse().ok()
}

/// One thread's share of the window.
#[derive(Clone, Debug, PartialEq)]
pub struct Delta {
    pub pid: u32,
    pub tid: u32,
    pub process: String,
    /// The name at the window's end.
    pub thread: String,
    pub cpu_ns: u64,
    pub user_ticks: u64,
    pub sys_ticks: u64,
    pub wakeups: u64,
    /// The thread started within the window.
    pub new: bool,
}

/// The window between two samples. A thread that started in it counts from
/// zero; one that ended in it is lost (its time is not in `/proc` any
/// more), and is counted in the second value.
pub fn window(start: &[Sample], end: &[Sample]) -> (Vec<Delta>, usize) {
    let before: BTreeMap<(u32, u32), &Sample> = start.iter().map(|s| ((s.pid, s.tid), s)).collect();
    let mut out = Vec::new();
    for e in end {
        let b = before.get(&(e.pid, e.tid));
        let (c0, u0, s0, w0) = b.map_or((0, 0, 0, 0), |b| (b.cpu_ns, b.user_ticks, b.sys_ticks, b.wakeups));
        out.push(Delta {
            pid: e.pid,
            tid: e.tid,
            process: e.process.clone(),
            thread: e.thread.clone(),
            cpu_ns: e.cpu_ns.saturating_sub(c0),
            user_ticks: e.user_ticks.saturating_sub(u0),
            sys_ticks: e.sys_ticks.saturating_sub(s0),
            wakeups: e.wakeups.saturating_sub(w0),
            new: b.is_none(),
        });
    }
    let after: std::collections::BTreeSet<(u32, u32)> = end.iter().map(|s| (s.pid, s.tid)).collect();
    let lost = start.iter().filter(|s| !after.contains(&(s.pid, s.tid))).count();
    out.sort_by(|a, b| b.cpu_ns.cmp(&a.cpu_ns).then(a.tid.cmp(&b.tid)));
    (out, lost)
}

/// The engine's CPU over a window of `frames` frames and `seconds` of wall
/// time.
#[derive(Clone, Debug, PartialEq)]
pub struct Totals {
    /// All threads' CPU per frame, ms.
    pub ms_per_frame: f64,
    /// All threads' CPU over the wall time: cores kept busy.
    pub cores: f64,
    /// The busiest thread's CPU per frame, ms.
    pub top_ms_per_frame: f64,
}

pub fn totals(deltas: &[Delta], frames: usize, seconds: f64) -> Totals {
    let total: u64 = deltas.iter().map(|d| d.cpu_ns).sum();
    let top = deltas.iter().map(|d| d.cpu_ns).max().unwrap_or(0);
    let per_frame = |ns: u64| if frames == 0 { f64::NAN } else { ns as f64 / 1e6 / frames as f64 };
    Totals {
        ms_per_frame: per_frame(total),
        cores: if seconds > 0.0 { total as f64 / 1e9 / seconds } else { f64::NAN },
        top_ms_per_frame: per_frame(top),
    }
}

/// `threads.tsv`: each thread's CPU in the window, busiest first, then the
/// same summed by process and by (process, thread name).
pub fn table(deltas: &[Delta], lost: usize, frames: usize, seconds: f64) -> String {
    let tick = ticks_per_second() as f64;
    let us_per_frame = |ns: u64| if frames == 0 { f64::NAN } else { ns as f64 / 1e3 / frames as f64 };
    let mut s = format!(
        "# engine threads over the measured window: {frames} frames in {seconds:.3} s; {lost} thread(s) ended \
         in the window and are not counted\n\
         pid\ttid\tprocess\tthread\tcpu_ms\tuser_ms\tsys_ms\tus_per_frame\tcores\tnew\n"
    );
    for d in deltas {
        let _ = writeln!(
            s,
            "{}\t{}\t{}\t{}\t{:.3}\t{:.0}\t{:.0}\t{:.2}\t{:.3}\t{}",
            d.pid,
            d.tid,
            d.process,
            d.thread,
            d.cpu_ns as f64 / 1e6,
            d.user_ticks as f64 * 1000.0 / tick,
            d.sys_ticks as f64 * 1000.0 / tick,
            us_per_frame(d.cpu_ns),
            d.cpu_ns as f64 / 1e9 / seconds,
            if d.new { "yes" } else { "no" }
        );
    }
    let mut by_name: BTreeMap<(String, String), (u64, usize)> = BTreeMap::new();
    let mut by_process: BTreeMap<String, u64> = BTreeMap::new();
    for d in deltas {
        let e = by_name.entry((d.process.clone(), d.thread.clone())).or_default();
        e.0 += d.cpu_ns;
        e.1 += 1;
        *by_process.entry(d.process.clone()).or_default() += d.cpu_ns;
    }
    let mut names: Vec<_> = by_name.into_iter().collect();
    names.sort_by_key(|a| std::cmp::Reverse(a.1.0));
    let _ = writeln!(s, "\n# by thread name\nprocess\tthread\tthreads\tcpu_ms\tus_per_frame");
    for ((p, t), (ns, n)) in names {
        let _ = writeln!(s, "{p}\t{t}\t{n}\t{:.3}\t{:.2}", ns as f64 / 1e6, us_per_frame(ns));
    }
    let mut procs: Vec<_> = by_process.into_iter().collect();
    procs.sort_by_key(|a| std::cmp::Reverse(a.1));
    let _ = writeln!(s, "\n# by process\nprocess\tcpu_ms\tus_per_frame");
    for (p, ns) in procs {
        let _ = writeln!(s, "{p}\t{:.3}\t{:.2}", ns as f64 / 1e6, us_per_frame(ns));
    }
    let t = totals(deltas, frames, seconds);
    let _ = writeln!(
        s,
        "\n# total\ncpu_ms_per_frame\t{:.4}\ncores\t{:.3}\ntop_thread_ms_per_frame\t{:.4}",
        t.ms_per_frame, t.cores, t.top_ms_per_frame
    );
    s
}

/// `USER_HZ`, the unit of `stat`'s times: 100 on x86-64 Linux, whatever
/// the kernel's own tick rate.
fn ticks_per_second() -> u64 {
    100
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(pid: u32, tid: u32, thread: &str, cpu_ns: u64) -> Sample {
        Sample {
            pid,
            tid,
            process: "p".into(),
            thread: thread.into(),
            cpu_ns,
            user_ticks: cpu_ns / 10_000_000,
            sys_ticks: 0,
            wakeups: cpu_ns / 10,
        }
    }

    #[test]
    fn stat_fields_after_a_comm_with_spaces() {
        let stat = "1234 (a b) c) S 1 1 1 0 -1 4194304 10 0 0 0 77 33 0 0 20 0 1 0 5 0 0";
        assert_eq!(ticks(stat), Some((77, 33)));
    }

    #[test]
    fn wakeups_are_the_voluntary_switches_alone() {
        let status = "Name:\tx\nvoluntary_ctxt_switches:\t150\nnonvoluntary_ctxt_switches:\t545\n";
        assert_eq!(wakeups(status), Some(150));
        assert_eq!(wakeups("nonvoluntary_ctxt_switches:\t545\n"), None);
    }

    #[test]
    fn the_window_counts_new_threads_from_zero_and_reports_lost_ones() {
        let a = [s(1, 1, "main", 100), s(1, 2, "cs", 50), s(1, 3, "gone", 7)];
        let b = [s(1, 1, "main", 400), s(1, 2, "cs", 250), s(1, 4, "late", 30)];
        let (d, lost) = window(&a, &b);
        assert_eq!(lost, 1);
        let got: Vec<(u32, u64, bool)> = d.iter().map(|d| (d.tid, d.cpu_ns, d.new)).collect();
        assert_eq!(got, [(1, 300, false), (2, 200, false), (4, 30, true)], "busiest first");
        assert_eq!(d.iter().map(|d| d.wakeups).collect::<Vec<_>>(), [30, 20, 3]);
        let t = totals(&d, 10, 1.0);
        assert!((t.ms_per_frame - 530e-6 / 10.0).abs() < 1e-12);
        assert!((t.top_ms_per_frame - 300e-6 / 10.0).abs() < 1e-12);
        let text = table(&d, lost, 10, 1.0);
        assert!(text.contains("# by thread name"), "{text}");
        assert!(text.contains("cpu_ms_per_frame\t0.0001"), "{text}");
    }

    #[test]
    fn this_process_samples_itself() {
        let (_, v) = snapshot(&[std::process::id()]);
        assert!(v.iter().any(|t| t.tid == std::process::id()), "the main thread");
    }
}
