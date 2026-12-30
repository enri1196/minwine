//! `cargo xtask idle-window`: what an idle program costs
//! (`docs/plans/wayland-without-sdl-tasks.md`, T01).
//!
//! `idle_window.exe` waits in GetMessageW under the release build, on a
//! headless sway of the run's own: without a window, with one, and with one
//! and an open gamepad (a virtual one, by D454's test script). Two readings
//! of `/proc` give each thread's wakeups (voluntary context switches: it
//! slept and was woken) and its time on a CPU in between. The three programs
//! take turns, so a change of the host's speed reaches them all. The
//! environment reaches minwine, so a setting under test is compared by
//! running the command with and without it.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use crate::threadcpu::{self, Delta};
use crate::util::{self, Result};
use crate::{bench, conformance, guest, m9check, sway};

/// What the program has, by its argument, and whether it shows a window.
const CASES: [(&str, bool); 3] = [("none", false), ("window", true), ("pad", true)];
const TITLE: &str = "minwine idle window";
/// How long a program may take to say `ready`.
const READY: Duration = Duration::from_secs(30);
/// Between `ready` and the first reading: the show and the first frames.
const SETTLE: Duration = Duration::from_secs(2);
const PADS: &str = "attach p1 045e 028e wired rumble Idle Pad\nsync\n";

#[derive(Debug, PartialEq, Eq)]
pub struct Options {
    pub seconds: u32,
    pub samples: u32,
}

/// One reading of one program: per second, by thread name.
#[derive(Clone, Debug, Default, PartialEq)]
struct Rates {
    wakeups: f64,
    cpu_ms: f64,
    threads: BTreeMap<String, (f64, f64)>,
}

fn rates(deltas: &[Delta], seconds: f64) -> Rates {
    let mut r = Rates::default();
    for d in deltas {
        let (wakeups, cpu_ms) = (d.wakeups as f64 / seconds, d.cpu_ns as f64 / 1e6 / seconds);
        r.wakeups += wakeups;
        r.cpu_ms += cpu_ms;
        let t = r.threads.entry(d.thread.clone()).or_default();
        t.0 += wakeups;
        t.1 += cpu_ms;
    }
    r
}

/// The median, then the smallest and the largest.
fn spread(mut values: Vec<f64>) -> (f64, f64, f64) {
    values.sort_by(f64::total_cmp);
    (bench::quantile(&values, 0.5), values[0], values[values.len() - 1])
}

fn report(readings: &BTreeMap<&str, Vec<Rates>>, o: &Options) -> String {
    let mut s = format!(
        "# {} reading(s) of {} s each: the median, and the smallest to the largest in parentheses\n\
         program\tthread\twakeups/s\tCPU ms/s\n",
        o.samples, o.seconds
    );
    for (case, _) in CASES {
        let Some(all) = readings.get(case) else { continue };
        let mut line = |thread: &str, of: &dyn Fn(&Rates) -> (f64, f64)| {
            let w = spread(all.iter().map(|r| of(r).0).collect());
            let c = spread(all.iter().map(|r| of(r).1).collect());
            let _ = writeln!(
                s,
                "{case}\t{thread}\t{:.1} ({:.1} to {:.1})\t{:.3} ({:.3} to {:.3})",
                w.0, w.1, w.2, c.0, c.1, c.2
            );
        };
        line("all", &|r| (r.wakeups, r.cpu_ms));
        let mut names: Vec<&String> = all.iter().flat_map(|r| r.threads.keys()).collect();
        names.sort_unstable();
        names.dedup();
        for name in names {
            line(name, &|r| r.threads.get(name).copied().unwrap_or_default());
        }
    }
    s
}

/// A program under measurement; its process group ends with it.
struct Program(Child);

impl Drop for Program {
    fn drop(&mut self) {
        conformance::kill_exact(&conformance::group_members(self.0.id()));
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

struct Run<'a> {
    root: &'a Path,
    minwine: PathBuf,
    exe: PathBuf,
    dir: PathBuf,
    swaymsg: PathBuf,
    compositor: &'a sway::Sway,
}

impl Run<'_> {
    fn measure(&self, case: &str, window: bool, seconds: u32) -> Result<Rates> {
        let work = self.dir.join("work");
        std::fs::create_dir_all(&work).map_err(|e| e.to_string())?;
        let file = |name: &str| std::fs::File::create(self.dir.join(name)).map_err(|e| e.to_string());
        let mut cmd = Command::new(&self.minwine);
        cmd.args(["run", "--prefix"]).arg(self.dir.join("prefix"));
        cmd.arg("--system32").arg(self.root.join(guest::SYSTEM32)).arg("--work-dir").arg(&work);
        cmd.arg(&self.exe).arg(case).current_dir(&work);
        for k in sway::removed_vars() {
            cmd.env_remove(k);
        }
        cmd.envs(self.compositor.client_env()).env_remove("MINWINE_TEST_GAMEPADS");
        if case == "pad" {
            let pads = self.dir.join("gamepads.txt");
            util::write(&pads, PADS)?;
            cmd.env("MINWINE_TEST_GAMEPADS", pads);
        }
        cmd.stdin(Stdio::null()).stdout(file("stdout")?).stderr(file("stderr")?).process_group(0);
        let mut program = Program(cmd.spawn().map_err(|e| format!("{}: {e}", self.minwine.display()))?);
        let start = Instant::now();
        while util::read(&self.dir.join("stdout"))? != "ready\n" {
            let ended = program.0.try_wait().map_err(|e| e.to_string())?;
            if ended.is_some() || start.elapsed() > READY {
                return Err(format!(
                    "idle-window: {case} did not become ready ({ended:?}); logs: {}",
                    self.dir.display()
                ));
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        std::thread::sleep(SETTLE);
        // The compositor's word that there is a window, or none.
        let tree = sway::swaymsg(&self.swaymsg, self.compositor, &["-t", "get_tree"])?;
        if tree.contains(TITLE) != window {
            return Err(format!("idle-window: {case}: the compositor shows a window: {}", !window));
        }
        let pids = conformance::group_members(program.0.id());
        let (t0, before) = threadcpu::snapshot(&pids);
        std::thread::sleep(Duration::from_secs(seconds.into()));
        let (t1, after) = threadcpu::snapshot(&pids);
        if let Some(status) = program.0.try_wait().map_err(|e| e.to_string())? {
            return Err(format!("idle-window: {case} ended while it was measured ({status})"));
        }
        let (deltas, _) = threadcpu::window(&before, &after);
        Ok(rates(&deltas, (t1 - t0).as_secs_f64()))
    }
}

pub fn run(root: &Path, o: &Options) -> Result<()> {
    if o.seconds == 0 || o.samples == 0 {
        return Err("idle-window: --seconds and --samples need at least 1".into());
    }
    let swaymsg = m9check::on_path("swaymsg").ok_or("idle-window: needs sway and swaymsg")?;
    guest::build_dlls(root, true)?;
    let exe = guest::build_progs(root, &["idle_window".into()])?.pop().ok_or("idle-window: no program")?;
    let minwine = bench::build_cli(root)?;
    let dir = bench::create_run_dir(&root.join("target/idle-window"))?;
    util::write(&dir.join("metadata.txt"), &bench::metadata(root, &minwine, "idle-window")?)?;
    let compositor = bench::Compositor::start(&dir, &sway::Options::default())?;
    let sway = compositor.sway.as_ref().expect("started");
    let run = Run { root, minwine, exe, dir: dir.clone(), swaymsg, compositor: sway };
    let mut readings: BTreeMap<&str, Vec<Rates>> = BTreeMap::new();
    for _ in 0..o.samples {
        for (case, window) in CASES {
            readings.entry(case).or_default().push(run.measure(case, window, o.seconds)?);
        }
    }
    let text = report(&readings, o);
    util::write(&dir.join("report.txt"), &text)?;
    print!("{text}");
    println!("idle-window: {}", dir.display());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn delta(thread: &str, wakeups: u64, cpu_ns: u64) -> Delta {
        Delta {
            pid: 1,
            tid: 1,
            process: "p".into(),
            thread: thread.into(),
            cpu_ns,
            user_ticks: 0,
            sys_ticks: 0,
            wakeups,
            new: false,
        }
    }

    #[test]
    fn threads_of_one_name_add_up_and_rates_are_per_second() {
        let r = rates(&[delta("main", 250, 4_000_000), delta("w", 10, 0), delta("w", 30, 2_000_000)], 2.0);
        assert_eq!((r.wakeups, r.cpu_ms), (145.0, 3.0));
        assert_eq!(r.threads["w"], (20.0, 1.0));
    }

    #[test]
    fn the_report_has_the_median_and_the_range_and_counts_an_absent_thread_as_idle() {
        let at = |w| rates(&[delta("main", w, 0)], 1.0);
        let all = vec![at(5), at(1), rates(&[delta("main", 2, 0), delta("late", 3, 0)], 1.0)];
        let text = report(&BTreeMap::from([("window", all)]), &Options { seconds: 1, samples: 3 });
        assert!(text.contains("window\tall\t5.0 (1.0 to 5.0)\t"), "{text}");
        assert!(text.contains("window\tmain\t2.0 (1.0 to 5.0)\t"), "{text}");
        assert!(text.contains("window\tlate\t0.0 (0.0 to 3.0)\t"), "{text}");
        assert!(!text.contains("\nnone"), "{text}");
    }
}
