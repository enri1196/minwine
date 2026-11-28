//! `cargo xtask conformance [--corpus] [--repeat N] [case...]`: run
//! the conformance cases under `minwine run` and compare them
//! with the oracle's golden files (plan §6, golden tests; D34).
//!
//! - Only cases whose `since` milestone is at most [`IMPLEMENTED`] run; the
//!   others are listed as skipped, unless they are named on the command
//!   line (work on the milestone in progress). Naming an unknown case fails.
//! - `--corpus` runs every eligible corpus case whatever its `since`
//!   milestone (M8b, D112). Each needs a golden, every executable in the
//!   corpus manifest must have a case or a finished-future exclusion
//!   (`needs=`), and an absent asset fails the case. Named cases stay
//!   selectable, and gap checks apply only to a run without names.
//! - A case with `oracle = no` checks itself and must exit 0 (D49).
//! - `exit`, `stdout` and `stderr` are compared as the case's `compare` key
//!   says. Lines minwine itself writes to stderr (prefixed `minwine: `, or
//!   `minwine[guest]: ` for the guest runtime's, D66) are dropped before
//!   comparing.
//! - `C:\work` is a fresh directory per case (`--work-dir`), also the host
//!   working directory. If the golden has a `work/` tree, it must match
//!   file for file; otherwise it must stay empty.
//! - Each case runs through the default in-process path. A run that takes
//!   longer than its `timeout-seconds` (default [`CASE_TIMEOUT`]) is killed
//!   and fails.
//! - No process may outlive a run: once minwine has exited, nothing may
//!   still have the case's work directory as its working directory (the
//!   runtime inherits it), or the run fails (M6: process exit with
//!   threads running leaves nothing behind, D72). minwine starts in a
//!   process group of its own, and a process left in that group fails the
//!   run too, wherever its working directory is. Each leftover is killed
//!   by its exact PID.
//! - `--repeat N` runs each case N times in a row and stops it at the
//!   first failing run (the M6 exit criterion: 1000 runs, D75).
//!
//! Needs `cargo xtask guest-progs` first; builds the CLI itself.

use std::collections::{BTreeMap, BTreeSet};
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use crate::corpus::{self, Source};
use crate::oracle::{self, Case};
use crate::util::{self, Result};

/// The last finished milestone: cases with `since` up to this one must
/// pass.
pub const IMPLEMENTED: u32 = 8;

/// Longest a case may run by default, so a hang in the guest or the broker
/// fails the case instead of the job (D66). A case may ask for more with
/// `timeout-seconds`.
pub const CASE_TIMEOUT: Duration = Duration::from_secs(60);

/// Drop the diagnostics minwine itself writes to stderr: the broker's
/// (`minwine: `) and the guest runtime's (`minwine[guest]: `, D66).
pub fn guest_stderr(stderr: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    for line in stderr.split_inclusive(|&b| b == b'\n') {
        if !line.starts_with(b"minwine: ") && !line.starts_with(b"minwine[guest]: ") {
            out.extend_from_slice(line);
        }
    }
    out
}

/// How a bounded child ended.
#[derive(Debug, PartialEq, Eq)]
pub enum Ended {
    /// The exit code. Unix keeps its low eight bits.
    Exit(i32),
    /// The signal that killed it.
    Signal(i32),
    /// It was still running after this long, and has been killed.
    TimedOut(Duration),
}

impl std::fmt::Display for Ended {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Exit(code) => write!(f, "{code}"),
            Self::Signal(sig) => write!(f, "killed by signal {sig}"),
            Self::TimedOut(limit) => write!(f, "timed out after {} s", limit.as_secs()),
        }
    }
}

/// Wait for `child` for at most `limit`, and kill it once that passes.
pub fn run_bounded(child: &mut Child, limit: Duration) -> Result<Ended> {
    let start = Instant::now();
    loop {
        if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
            return Ok(match status.code() {
                Some(code) => Ended::Exit(code),
                None => Ended::Signal(status.signal().unwrap_or(0)),
            });
        }
        if start.elapsed() > limit {
            let _ = child.kill();
            let _ = child.wait();
            return Ok(Ended::TimedOut(limit));
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Every file under `dir`, by path relative to it.
fn tree(dir: &Path) -> Result<BTreeMap<PathBuf, Vec<u8>>> {
    let mut out = BTreeMap::new();
    if dir.is_dir() {
        for f in util::walk(dir) {
            let bytes = std::fs::read(&f).map_err(|e| format!("{}: {e}", f.display()))?;
            out.insert(f.strip_prefix(dir).unwrap().to_path_buf(), bytes);
        }
    }
    Ok(out)
}

fn show(b: &[u8]) -> String {
    let s = String::from_utf8_lossy(b);
    if s.len() > 400 { format!("{:?}...", &s[..400]) } else { format!("{s:?}") }
}

/// What one run of a case produced.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Run {
    /// The exit code, or how the process ended otherwise.
    pub(crate) exit: String,
    /// True when the run was killed at its time limit.
    pub(crate) timed_out: bool,
    pub(crate) stdout: Vec<u8>,
    /// With minwine's own lines dropped.
    pub(crate) stderr: Vec<u8>,
    /// As minwine wrote it, for `stderr-has` (D262).
    pub(crate) raw_stderr: Vec<u8>,
    pub(crate) work: BTreeMap<PathBuf, Vec<u8>>,
    /// Processes still in the work directory or minwine's process group
    /// after minwine exited. They have been killed.
    pub(crate) left: Vec<u32>,
    /// The staged program that ran.
    pub(crate) exe: PathBuf,
}

/// How [`execute`] runs a case: where its files go and what host
/// environment minwine gets. The guest environment is the fixture one in
/// every case.
pub(crate) struct Exec {
    /// The case's output directory (prefix, work, stdout, stderr). The
    /// runner owns it and replaces it on each run.
    pub(crate) outs: PathBuf,
    /// Host variables removed from minwine's environment.
    pub(crate) env_remove: Vec<String>,
    /// Host variables set in minwine's environment.
    pub(crate) env_set: Vec<(String, String)>,
}

impl Exec {
    /// The plain conformance run: `target/conformance/<case>`, inherited host
    /// environment.
    fn conformance(root: &Path, case: &Case) -> Self {
        Self { outs: root.join("target/conformance").join(&case.name), env_remove: Vec::new(), env_set: Vec::new() }
    }
}

/// The processes whose working directory is `dir`.
fn processes_in(dir: &Path) -> Vec<u32> {
    let Ok(entries) = std::fs::read_dir("/proc") else { return Vec::new() };
    entries
        .flatten()
        .filter_map(|e| e.file_name().to_str()?.parse::<u32>().ok())
        .filter(|pid| std::fs::read_link(format!("/proc/{pid}/cwd")).is_ok_and(|cwd| cwd == dir))
        .collect()
}

/// The live (not zombie) processes in process group `pgid`.
pub(crate) fn group_members(pgid: u32) -> Vec<u32> {
    let Ok(entries) = std::fs::read_dir("/proc") else { return Vec::new() };
    entries
        .flatten()
        .filter_map(|e| e.file_name().to_str()?.parse::<u32>().ok())
        .filter(|pid| {
            let Ok(stat) = std::fs::read_to_string(format!("/proc/{pid}/stat")) else { return false };
            // `pid (comm) state ppid pgrp ...`; comm may hold spaces and parentheses.
            let Some((_, rest)) = stat.rsplit_once(')') else { return false };
            let f: Vec<&str> = rest.split_whitespace().collect();
            f.len() > 2 && f[0] != "Z" && f[2].parse::<u32>().ok() == Some(pgid)
        })
        .collect()
}

/// The processes left in `dir` or in group `pgid`, after a moment's grace
/// for ones exiting.
pub(crate) fn leftovers(dir: &Path, pgid: Option<u32>) -> Vec<u32> {
    let deadline = Instant::now() + Duration::from_millis(500);
    loop {
        let mut left = processes_in(dir);
        if let Some(g) = pgid {
            left.extend(group_members(g));
        }
        left.sort_unstable();
        left.dedup();
        left.retain(|&p| p != std::process::id());
        if left.is_empty() || Instant::now() > deadline {
            return left;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Kill exactly these processes, each by its PID.
pub(crate) fn kill_exact(pids: &[u32]) {
    for pid in pids {
        let _ = Command::new("kill").args(["-9", &pid.to_string()]).stderr(Stdio::null()).status();
    }
}

/// Run one case through the default runtime.
pub(crate) fn execute(root: &Path, minwine: &Path, case: &Case, exec: &Exec) -> Result<Run> {
    let outs = &exec.outs;
    let prefix = outs.join("prefix");
    // This path is owned by the conformance runner, never supplied by a user.
    let _ = std::fs::remove_dir_all(&prefix);
    let app = prefix.join("drive_c/app");
    std::fs::create_dir_all(&app).map_err(|e| e.to_string())?;
    let exe = corpus::stage(root, case, &app)?;
    let work = outs.join("work");
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work).map_err(|e| e.to_string())?;
    corpus::copy_inputs(case, &work)?;
    let stdin = match &case.stdin {
        Some(p) => Stdio::from(std::fs::File::open(p).map_err(|e| format!("{}: {e}", p.display()))?),
        None => Stdio::null(),
    };
    // stdout and stderr go to files, as under the oracle, so the program
    // sees the same kind of handle (GetFileType) in both.
    let (out_path, err_path) = (outs.join("stdout"), outs.join("stderr"));
    let create = |p: &Path| std::fs::File::create(p).map_err(|e| format!("{}: {e}", p.display()));
    let mut command = Command::new(minwine);
    command.arg("run").arg("--prefix").arg(&prefix).arg("--system32").arg(root.join("target/guest/system32"));
    let mut env = oracle::fixture_environment();
    if case.name == "prefix_namespace" {
        env.extend(oracle::namespace_fixture(&prefix)?);
    }
    for (k, v) in env {
        command.arg("--env").arg(format!("{k}={v}"));
    }
    for k in &exec.env_remove {
        command.env_remove(k);
    }
    command.envs(exec.env_set.iter().map(|(k, v)| (k, v)));
    // The case's own host variables (D262) come last.
    command.envs(case.host_env.iter().map(|(k, v)| (k, v)));
    let mut child = command
        .arg("--work-dir")
        .arg(&work)
        .arg(&exe)
        .args(&case.args)
        .current_dir(&work)
        .stdin(stdin)
        .stdout(create(&out_path)?)
        .stderr(create(&err_path)?)
        // A group of its own, so a process minwine leaves behind is found
        // even outside the work directory.
        .process_group(0)
        .spawn()
        .map_err(|e| format!("{}: {e}", minwine.display()))?;
    let pgid = child.id();
    let ended = run_bounded(&mut child, case.timeout)?;
    let work_dir = work.canonicalize().map_err(|e| format!("{}: {e}", work.display()))?;
    let left = leftovers(&work_dir, Some(pgid));
    // Exactly the processes found, so the next run starts clean.
    kill_exact(&left);
    let read = |p: &Path| std::fs::read(p).map_err(|e| format!("{}: {e}", p.display()));
    let raw_stderr = read(&err_path)?;
    Ok(Run {
        exit: ended.to_string(),
        timed_out: matches!(ended, Ended::TimedOut(_)),
        stdout: read(&out_path)?,
        stderr: guest_stderr(&raw_stderr),
        raw_stderr,
        work: tree(&work)?,
        left,
        exe,
    })
}

/// Compare a run with the case's expectations; returns the differences.
pub(crate) fn check(case: &Case, out: &Run) -> Result<Vec<String>> {
    if !out.left.is_empty() {
        return Ok(vec![format!("processes left behind: {:?}", out.left)]);
    }
    // Lines minwine itself must have written (D262).
    let missing: Vec<String> = case
        .stderr_has
        .iter()
        .filter(|want| !out.raw_stderr.split(|&b| b == b'\n').any(|l| l.starts_with(want.as_bytes())))
        .map(|want| format!("stderr has no line starting with {want:?}"))
        .collect();
    if !missing.is_empty() {
        return Ok(missing);
    }
    // Lines it must not have written (a test's own failures, D454).
    let present: Vec<String> = out
        .raw_stderr
        .split(|&b| b == b'\n')
        .filter(|l| case.stderr_lacks.iter().any(|bad| l.starts_with(bad.as_bytes())))
        .map(|l| format!("stderr has the line {:?}", String::from_utf8_lossy(l)))
        .collect();
    if !present.is_empty() {
        return Ok(present);
    }
    if !case.oracle {
        // Self-checking (D49): it reports its own failures and exits 0 when
        // there are none, or with its `expect-exit` code, whose low byte is
        // what a Unix exit status holds.
        let want = (case.expected_exit() & 0xFF).to_string();
        return Ok(if out.exit == want {
            Vec::new()
        } else {
            vec![format!("exit {} (expected {want}), stdout: {}", out.exit, show(&out.stdout))]
        });
    }
    let expected = case.dir.join("expected");
    let golden = |f: &str| std::fs::read(expected.join(f)).map_err(|e| format!("{}/expected/{f}: {e}", case.name));
    let mut diffs = Vec::new();
    for what in &case.compare {
        match what.as_str() {
            "exit" => {
                let want = String::from_utf8_lossy(&golden("exit")?).trim().to_string();
                if want != out.exit {
                    diffs.push(format!("exit: expected {want}, got {}", out.exit));
                }
            }
            "stdout" => {
                if golden("stdout")? != out.stdout {
                    diffs.push(format!("stdout: expected {}, got {}", show(&golden("stdout")?), show(&out.stdout)));
                }
            }
            "stderr" => {
                if golden("stderr")? != out.stderr {
                    diffs.push(format!("stderr: expected {}, got {}", show(&golden("stderr")?), show(&out.stderr)));
                }
            }
            other => unreachable!("checked when loading: {other}"),
        }
    }
    let want = tree(&expected.join("work"))?;
    if want != out.work {
        let names = |t: &BTreeMap<PathBuf, Vec<u8>>| t.keys().map(|p| p.display().to_string()).collect::<Vec<_>>();
        diffs.push(format!("work/: expected {:?}, got {:?} (or contents differ)", names(&want), names(&out.work)));
    }
    Ok(diffs)
}

/// The golden files a case is compared with that are not recorded yet.
/// A self-checking case has none.
pub(crate) fn missing_goldens(case: &Case) -> Vec<String> {
    if !case.oracle {
        return Vec::new();
    }
    let mut wanted: BTreeSet<&str> = case.compare.iter().map(String::as_str).collect();
    wanted.insert("exit");
    let expected = case.dir.join("expected");
    wanted.into_iter().filter(|f| !expected.join(f).is_file()).map(String::from).collect()
}

/// One entry of a run's plan: a case to execute, or a skip with its reason.
enum Pick<'a> {
    Run(&'a Case),
    Skip(String),
}

/// What a run executes, in case order. Named cases always run, even past
/// [`IMPLEMENTED`]. A corpus run without names takes the corpus cases only.
/// A corpus program whose `needs=` milestone is still ahead is skipped with
/// its reason, so the exclusion is visible in the output.
fn plan<'a>(all: &'a [Case], manifest: &[corpus::Entry], only: &[String], corpus_run: bool) -> Vec<Pick<'a>> {
    let named = !only.is_empty();
    let mut picks = Vec::new();
    for case in all {
        if (named && !only.contains(&case.name)) || (!named && corpus_run && case.source != Source::Corpus) {
            continue;
        }
        let needs = match case.source {
            Source::Corpus => manifest.iter().find(|e| e.name == case.exe).and_then(|e| e.needs),
            Source::GuestProgs => None,
        };
        if let Some(m) = needs.filter(|&m| m > IMPLEMENTED) {
            picks.push(Pick::Skip(format!("{}: excluded, needs M{m}", case.name)));
        } else if !named && !corpus_run && case.since > IMPLEMENTED {
            picks.push(Pick::Skip(format!(
                "{}: skipped (since M{}, implemented up to M{IMPLEMENTED})",
                case.name, case.since
            )));
        } else {
            picks.push(Pick::Run(case));
        }
    }
    picks
}

/// Run a case up to `repeat` times, stopping at the first failing run;
/// returns the differences of that run (empty when all passed).
fn run_case(root: &Path, minwine: &Path, case: &Case, repeat: u32) -> Result<Vec<String>> {
    let mut diffs = Vec::new();
    let mut passed = 0;
    while passed < repeat.max(1) && diffs.is_empty() {
        let r = execute(root, minwine, case, &Exec::conformance(root, case))?;
        diffs = check(case, &r)?;
        if !diffs.is_empty() {
            let raw = root.join("target/conformance").join(&case.name).join("stderr");
            diffs.push(format!("minwine stderr: {}", show(&std::fs::read(raw).unwrap_or_default())));
        }
        if diffs.is_empty() {
            passed += 1;
        } else if repeat > 1 {
            diffs.insert(0, format!("run {} of {repeat} failed, after {passed} passed", passed + 1));
        }
    }
    Ok(diffs)
}

pub fn run(root: &Path, repeat: u32, only: &[String], corpus_run: bool) -> Result<()> {
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    util::run(Command::new(&cargo).current_dir(root).args(["build", "-p", "cli"]))?;
    let minwine = root.join("target/debug/minwine");
    let all = oracle::load_cases(root, &[])?;
    oracle::check_names(&all, only)?;
    let manifest = corpus::load_manifest(root)?;
    corpus::check_cases(&manifest, &all)?;
    let gaps = corpus::gaps(&manifest, &all, IMPLEMENTED);
    if corpus_run && only.is_empty() && !gaps.is_empty() {
        return Err(format!("corpus: {} eligibility gap(s):\n  {}", gaps.len(), gaps.join("\n  ")));
    }
    if !corpus_run && !gaps.is_empty() {
        println!("corpus: {} eligibility gap(s); `conformance --corpus` requires them closed", gaps.len());
    }
    let picks = plan(&all, &manifest, only, corpus_run);
    if !picks.iter().any(|p| matches!(p, Pick::Run(_))) {
        return Err(if corpus_run { "no corpus cases selected" } else { "no conformance cases selected" }.into());
    }
    let mut failed = 0;
    for pick in picks {
        let case = match pick {
            Pick::Skip(reason) => {
                println!("{reason}");
                continue;
            }
            Pick::Run(case) => case,
        };
        let missing = missing_goldens(case);
        if !missing.is_empty() {
            failed += 1;
            println!("{}: FAILED", case.name);
            println!("  no golden for {}; record it with `cargo xtask oracle {}`", missing.join(", "), case.name);
            continue;
        }
        match run_case(root, &minwine, case, repeat) {
            Ok(diffs) if diffs.is_empty() => {
                if repeat > 1 {
                    println!("{}: ok ({repeat} runs)", case.name);
                } else {
                    println!("{}: ok", case.name);
                }
            }
            Ok(diffs) => {
                failed += 1;
                println!("{}: FAILED", case.name);
                for d in diffs {
                    println!("  {d}");
                }
            }
            // A harness error (absent asset, unreadable file) fails this case
            // with its message; the other cases still run.
            Err(e) => {
                failed += 1;
                println!("{}: FAILED", case.name);
                println!("  {e}");
            }
        }
    }
    if failed > 0 { Err(format!("conformance: {failed} case(s) failed")) } else { Ok(()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("minwine-conf-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn case(name: &str, dir: PathBuf, source: Source, exe: &str, since: u32, oracle: bool) -> Case {
        Case {
            name: name.into(),
            dir,
            exe: exe.into(),
            since,
            args: Vec::new(),
            stdin: None,
            compare: ["exit", "stdout", "stderr"].map(String::from).to_vec(),
            oracle,
            files: Vec::new(),
            source,
            inputs: Vec::new(),
            timeout: CASE_TIMEOUT,
            host: crate::oracle::HostMeta::default(),
            expect_exit: None,
            host_env: Vec::new(),
            stderr_has: Vec::new(),
            stderr_lacks: Vec::new(),
            audio: Default::default(),
        }
    }

    fn run_of(exit: &str, stdout: &[u8], work: &[(&str, &str)]) -> Run {
        Run {
            exit: exit.into(),
            timed_out: false,
            stdout: stdout.to_vec(),
            stderr: Vec::new(),
            raw_stderr: Vec::new(),
            work: work.iter().map(|(k, v)| (PathBuf::from(k), v.as_bytes().to_vec())).collect(),
            left: Vec::new(),
            exe: PathBuf::new(),
        }
    }

    fn golden(dir: &Path, exit: &str, stdout: &[u8], work: &[(&str, &str)]) {
        let e = dir.join("expected");
        std::fs::create_dir_all(e.join("work")).unwrap();
        std::fs::write(e.join("exit"), format!("{exit}\n")).unwrap();
        std::fs::write(e.join("stdout"), stdout).unwrap();
        std::fs::write(e.join("stderr"), b"").unwrap();
        for (k, v) in work {
            std::fs::write(e.join("work").join(k), v).unwrap();
        }
    }

    #[test]
    fn stderr_has_looks_at_the_raw_lines() {
        let mut c = case("sh", PathBuf::new(), Source::GuestProgs, "s.exe", 9, false);
        c.stderr_has = vec!["minwine[guest]: io_uring is disabled".into()];
        let mut r = run_of("0", b"", &[]);
        r.raw_stderr = b"guest\nminwine[guest]: io_uring is disabled (MINWINE_IO_URING=off): ...\n".to_vec();
        assert!(check(&c, &r).unwrap().is_empty());
        r.raw_stderr = b"guest\n  minwine[guest]: io_uring is disabled\n".to_vec();
        assert_eq!(check(&c, &r).unwrap().len(), 1, "a line must start with it");
        r.raw_stderr = Vec::new();
        assert_eq!(check(&c, &r).unwrap().len(), 1);
        // stderr-lacks: any line starting with it fails the case.
        let mut c = case("sl", PathBuf::new(), Source::GuestProgs, "s.exe", 9, false);
        c.stderr_lacks = vec!["minwine[guest]: gamepad-test FAIL".into()];
        r.raw_stderr = b"minwine[guest]: gamepad: ok\n".to_vec();
        assert!(check(&c, &r).unwrap().is_empty());
        r.raw_stderr = b"x\nminwine[guest]: gamepad-test FAIL rumble p1 1 2 (rumble 0 0)\n".to_vec();
        assert_eq!(check(&c, &r).unwrap().len(), 1);
    }

    #[test]
    fn a_case_claiming_native_evidence_keeps_its_stderr_checks_under_minwine() {
        use crate::m9check::Profile;
        // D521: the native replay skips them; a minwine run still applies them.
        let mut c = case("nw", PathBuf::new(), Source::GuestProgs, "n.exe", 9, false);
        c.host.profiles = vec![Profile::AudioLoopback, Profile::NativeWindows];
        c.host.windows_evidence = Some("docs/m9-evidence/x".into());
        c.stderr_has = vec!["minwine[guest]: restriction winmm-acm".into()];
        c.stderr_lacks = vec!["minwine[guest]: winmm:".into()];
        let mut r = run_of("0", b"", &[]);
        r.raw_stderr = b"minwine[guest]: restriction winmm-acm absent: waveOutOpen\n".to_vec();
        assert!(check(&c, &r).unwrap().is_empty());
        r.raw_stderr = Vec::new();
        assert_eq!(
            check(&c, &r).unwrap(),
            vec!["stderr has no line starting with \"minwine[guest]: restriction winmm-acm\""]
        );
        r.raw_stderr = b"minwine[guest]: restriction winmm-acm absent\nminwine[guest]: winmm: table full\n".to_vec();
        assert_eq!(check(&c, &r).unwrap().len(), 1);
    }

    #[test]
    fn drops_only_minwine_lines() {
        let s = b"minwine: WARNING: x\nguest line\nminwine: fault\nminwine[guest]: dll\nminwine:no-space\nlast";
        assert_eq!(guest_stderr(s), b"guest line\nminwine:no-space\nlast");
    }

    #[test]
    fn finds_processes_left_in_a_directory() {
        let dir = scratch("leftover");
        let dir = dir.canonicalize().unwrap();
        assert!(processes_in(&dir).is_empty());
        let mut child = Command::new("sleep").arg("10").current_dir(&dir).spawn().unwrap();
        assert_eq!(processes_in(&dir), vec![child.id()]);
        child.kill().unwrap();
        child.wait().unwrap();
        assert!(processes_in(&dir).is_empty());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn leaked_group_members_are_found_and_killed_by_pid() {
        let dir = scratch("group-leak").canonicalize().unwrap();
        // The parent exits at once and leaves a sleeper behind in its group,
        // with a working directory outside `dir`, as a leaked guest helper would.
        let mut parent = Command::new("sh")
            .args(["-c", "(cd / && exec sleep 30) & exit 0"])
            .current_dir(&dir)
            .process_group(0)
            .spawn()
            .unwrap();
        let pgid = parent.id();
        assert_eq!(run_bounded(&mut parent, Duration::from_secs(10)).unwrap(), Ended::Exit(0));
        assert!(processes_in(&dir).is_empty(), "the sleeper is not in the work directory");
        let left = leftovers(&dir, Some(pgid));
        assert_eq!(left.len(), 1, "one group member left: {left:?}");
        kill_exact(&left);
        let deadline = Instant::now() + Duration::from_secs(10);
        while !group_members(pgid).is_empty() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(group_members(pgid).is_empty(), "the leftover was killed");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn bounded_children_report_exit_signal_and_timeout() {
        let mut exit = Command::new("sh").args(["-c", "exit 3"]).spawn().unwrap();
        assert_eq!(run_bounded(&mut exit, Duration::from_secs(10)).unwrap(), Ended::Exit(3));
        let mut killed = Command::new("sh").args(["-c", "kill -9 $$"]).spawn().unwrap();
        assert_eq!(run_bounded(&mut killed, Duration::from_secs(10)).unwrap(), Ended::Signal(9));
        let mut slow = Command::new("sleep").arg("30").spawn().unwrap();
        let limit = Duration::from_secs(1);
        let started = Instant::now();
        assert_eq!(run_bounded(&mut slow, limit).unwrap(), Ended::TimedOut(limit));
        assert!(started.elapsed() < Duration::from_secs(20), "the child was not killed");
        assert_eq!(Ended::TimedOut(limit).to_string(), "timed out after 1 s");
    }

    #[test]
    fn self_checking_cases_must_exit_zero() {
        let c = case("s", PathBuf::new(), Source::GuestProgs, "s.exe", 7, false);
        assert!(check(&c, &run_of("0", b"", &[])).unwrap().is_empty());
        assert_eq!(check(&c, &run_of("1", b"x", &[])).unwrap().len(), 1);
        // With expect-exit, the low byte a Unix exit status holds.
        let three =
            Case { expect_exit: Some(0x0103), ..case("s", PathBuf::new(), Source::GuestProgs, "s.exe", 9, false) };
        assert!(check(&three, &run_of("3", b"", &[])).unwrap().is_empty());
        assert_eq!(check(&three, &run_of("0", b"", &[])).unwrap().len(), 1);
        let unhandled = Case { expect_exit: Some(0xE042_4200), ..three };
        assert!(check(&unhandled, &run_of("0", b"", &[])).unwrap().is_empty());
    }

    #[test]
    fn goldens_compare_exit_bytes_and_work_tree() {
        let root = scratch("compare");
        golden(&root, "0", &[0xff, 0x00, b'x'], &[("a.txt", "1")]);
        let c = case("g", root.clone(), Source::GuestProgs, "g.exe", 7, true);
        let same = run_of("0", &[0xff, 0x00, b'x'], &[("a.txt", "1")]);
        assert!(check(&c, &same).unwrap().is_empty(), "binary stdout should match");
        assert_eq!(check(&c, &run_of("0", &[0xff, 0x00, b'y'], &[("a.txt", "1")])).unwrap().len(), 1, "changed stdout");
        assert_eq!(check(&c, &run_of("3", &[0xff, 0x00, b'x'], &[("a.txt", "1")])).unwrap().len(), 1, "changed exit");
        assert_eq!(check(&c, &run_of("0", &[0xff, 0x00, b'x'], &[])).unwrap().len(), 1, "missing work file");
        assert_eq!(
            check(&c, &run_of("0", &[0xff, 0x00, b'x'], &[("a.txt", "1"), ("b.txt", "2")])).unwrap().len(),
            1,
            "extra work file"
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn missing_goldens_are_named() {
        let root = scratch("missing");
        let c = case("m", root.clone(), Source::GuestProgs, "m.exe", 7, true);
        assert_eq!(missing_goldens(&c), vec!["exit", "stderr", "stdout"]);
        golden(&root, "0", b"", &[]);
        assert!(missing_goldens(&c).is_empty());
        let selfcheck = case("s", root.clone(), Source::GuestProgs, "s.exe", 7, false);
        assert!(missing_goldens(&selfcheck).is_empty());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn plan_runs_cases_through_implemented_milestone() {
        let manifest = corpus::parse_manifest(&format!(
            "a.exe ucrt {h} x a.exe needs=M9\nb.exe ucrt {h} x b.exe\n",
            h = "0".repeat(64)
        ))
        .unwrap();
        let all = vec![
            case("guest_m7", PathBuf::new(), Source::GuestProgs, "g.exe", 7, true),
            case("guest_m8", PathBuf::new(), Source::GuestProgs, "g.exe", 8, true),
            case("corpus_a", PathBuf::new(), Source::Corpus, "a.exe", 8, true),
            case("corpus_b", PathBuf::new(), Source::Corpus, "b.exe", 8, true),
        ];
        let labels = |picks: Vec<Pick>| -> Vec<String> {
            picks
                .into_iter()
                .map(|p| match p {
                    Pick::Run(c) => format!("run {}", c.name),
                    Pick::Skip(s) => s,
                })
                .collect()
        };
        assert_eq!(
            labels(plan(&all, &manifest, &[], false)),
            vec!["run guest_m7", "run guest_m8", "corpus_a: excluded, needs M9", "run corpus_b",]
        );
        assert_eq!(labels(plan(&all, &manifest, &[], true)), vec!["corpus_a: excluded, needs M9", "run corpus_b",]);
        assert_eq!(labels(plan(&all, &manifest, &["guest_m8".into()], false)), vec!["run guest_m8"]);
    }
}
