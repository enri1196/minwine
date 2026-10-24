//! `cargo xtask conformance [--gateway inproc|ring|both] [--repeat N] [case...]`: run
//! the conformance cases under `minwine run --unsandboxed` and compare them
//! with the oracle's golden files (plan §6, golden tests; D34).
//!
//! - Only cases whose `since` milestone is at most [`IMPLEMENTED`] run; the
//!   others are listed as skipped.
//! - A case with `oracle = no` checks itself and must exit 0 (D49).
//! - `exit`, `stdout` and `stderr` are compared as the case's `compare` key
//!   says. Lines minwine itself writes to stderr (prefixed `minwine: `, or
//!   `minwine[guest]: ` for the guest runtime's, D66) are dropped before
//!   comparing.
//! - `C:\work` is a fresh directory per case (`--work-dir`), also the host
//!   working directory. If the golden has a `work/` tree, it must match
//!   file for file; otherwise it must stay empty.
//! - Each case runs under the chosen gateway, or both (the default, as in
//!   CI): then each run must pass, and the two must give identical results
//!   (D66). A run that takes longer than [`CASE_TIMEOUT`] is killed and
//!   fails.
//! - No process may outlive a run: once minwine has exited, nothing may
//!   still have the case's work directory as its working directory (the
//!   guest child inherits it), or the run fails (M6: process exit with
//!   threads running leaves nothing behind, D72).
//! - `--repeat N` runs each case N times in a row and stops it at the
//!   first failing run (the M6 exit criterion: 1000 runs, D75).
//!
//! Needs `cargo xtask guest-progs` first; builds the CLI itself.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use crate::oracle::{self, Case};
use crate::util::{self, Result};

/// The last finished milestone: cases with `since` up to this one must
/// pass.
pub const IMPLEMENTED: u32 = 7;

/// Longest a case may run, so a hang in the guest or the broker fails the
/// case instead of the job (D66).
pub const CASE_TIMEOUT: Duration = Duration::from_secs(60);

/// The gateways a run uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gateways {
    InProc,
    Ring,
    Both,
}

impl Gateways {
    pub fn parse(s: &str) -> Result<Gateways> {
        match s {
            "inproc" => Ok(Gateways::InProc),
            "ring" => Ok(Gateways::Ring),
            "both" => Ok(Gateways::Both),
            _ => Err(format!("--gateway takes inproc, ring or both, not {s:?}")),
        }
    }

    pub fn names(self) -> &'static [&'static str] {
        match self {
            Gateways::InProc => &["inproc"],
            Gateways::Ring => &["ring"],
            Gateways::Both => &["inproc", "ring"],
        }
    }
}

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
struct Run {
    /// The exit code, or how the process ended otherwise.
    exit: String,
    stdout: Vec<u8>,
    /// With minwine's own lines dropped.
    stderr: Vec<u8>,
    work: BTreeMap<PathBuf, Vec<u8>>,
    /// Processes still in the work directory after minwine exited.
    left: Vec<u32>,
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

/// The processes left in `dir`, after a moment's grace for ones exiting.
fn leftovers(dir: &Path) -> Vec<u32> {
    let deadline = Instant::now() + Duration::from_millis(500);
    loop {
        let left = processes_in(dir);
        if left.is_empty() || Instant::now() > deadline {
            return left;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Run one case under `gateway`.
fn execute(root: &Path, minwine: &Path, case: &Case, gateway: &str) -> Result<Run> {
    let exe = root.join("target/guest-progs").join(&case.exe);
    if !exe.is_file() {
        return Err(format!("{}: {} missing (run `cargo xtask guest-progs` first)", case.name, exe.display()));
    }
    let outs = root.join("target/conformance").join(gateway).join(&case.name);
    let work = outs.join("work");
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work).map_err(|e| e.to_string())?;
    let stdin = match &case.stdin {
        Some(p) => Stdio::from(std::fs::File::open(p).map_err(|e| format!("{}: {e}", p.display()))?),
        None => Stdio::null(),
    };
    // stdout and stderr go to files, as under the oracle, so the program
    // sees the same kind of handle (GetFileType) in both.
    let (out_path, err_path) = (outs.join("stdout"), outs.join("stderr"));
    let create = |p: &Path| std::fs::File::create(p).map_err(|e| format!("{}: {e}", p.display()));
    let mut child = Command::new(minwine)
        .args(["run", "--unsandboxed", &format!("--gateway={gateway}"), "--work-dir"])
        .arg(&work)
        .arg(&exe)
        .args(&case.args)
        .current_dir(&work)
        .stdin(stdin)
        .stdout(create(&out_path)?)
        .stderr(create(&err_path)?)
        .spawn()
        .map_err(|e| format!("{}: {e}", minwine.display()))?;
    let start = Instant::now();
    let status = loop {
        if let Some(s) = child.try_wait().map_err(|e| e.to_string())? {
            break Some(s);
        }
        if start.elapsed() > CASE_TIMEOUT {
            let _ = child.kill();
            let _ = child.wait();
            break None;
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    let work_dir = work.canonicalize().map_err(|e| format!("{}: {e}", work.display()))?;
    let left = leftovers(&work_dir);
    for pid in &left {
        // Exactly the processes found, so the next run starts clean.
        let _ = Command::new("kill").args(["-9", &pid.to_string()]).status();
    }
    let read = |p: &Path| std::fs::read(p).map_err(|e| format!("{}: {e}", p.display()));
    let exit = match status {
        Some(s) => s.code().map_or_else(|| s.to_string(), |c| c.to_string()),
        None => format!("timed out after {} s", CASE_TIMEOUT.as_secs()),
    };
    Ok(Run { exit, stdout: read(&out_path)?, stderr: guest_stderr(&read(&err_path)?), work: tree(&work)?, left })
}

/// Compare a run with the case's expectations; returns the differences.
fn check(case: &Case, out: &Run) -> Result<Vec<String>> {
    if !out.left.is_empty() {
        return Ok(vec![format!("processes left behind: {:?}", out.left)]);
    }
    if !case.oracle {
        // Self-checking (D49): it reports its own failures and exits 0 when
        // there are none.
        return Ok(if out.exit == "0" {
            Vec::new()
        } else {
            vec![format!("exit {} (expected 0), stdout: {}", out.exit, show(&out.stdout))]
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

/// What differs between two runs of the same case.
fn differences(a: &Run, b: &Run) -> Vec<&'static str> {
    let mut d = Vec::new();
    if a.exit != b.exit {
        d.push("exit");
    }
    if a.stdout != b.stdout {
        d.push("stdout");
    }
    if a.stderr != b.stderr {
        d.push("stderr");
    }
    if a.work != b.work {
        d.push("work/");
    }
    d
}

pub fn run(root: &Path, gateways: Gateways, repeat: u32, only: &[String]) -> Result<()> {
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    util::run(Command::new(&cargo).current_dir(root).args(["build", "-p", "cli"]))?;
    let minwine = root.join("target/debug/minwine");
    let cases = oracle::load_cases(root, only)?;
    if cases.is_empty() {
        return Err("no conformance cases selected".into());
    }
    let mut failed = 0;
    for case in &cases {
        if case.since > IMPLEMENTED {
            println!("{}: skipped (since M{}, implemented up to M{IMPLEMENTED})", case.name, case.since);
            continue;
        }
        let mut diffs = Vec::new();
        let mut passed = 0;
        while passed < repeat.max(1) && diffs.is_empty() {
            let mut runs = Vec::new();
            for &g in gateways.names() {
                let r = execute(root, &minwine, case, g)?;
                let d = check(case, &r)?;
                if !d.is_empty() {
                    diffs.extend(d.into_iter().map(|d| format!("[{g}] {d}")));
                    let raw = root.join("target/conformance").join(g).join(&case.name).join("stderr");
                    diffs.push(format!("[{g}] minwine stderr: {}", show(&std::fs::read(raw).unwrap_or_default())));
                }
                runs.push((g, r));
            }
            if let [(a, ra), (b, rb)] = &runs[..] {
                let d = differences(ra, rb);
                if !d.is_empty() {
                    diffs.push(format!("{a} and {b} differ in: {}", d.join(", ")));
                }
            }
            if diffs.is_empty() {
                passed += 1;
            } else if repeat > 1 {
                diffs.insert(0, format!("run {} of {repeat} failed, after {passed} passed", passed + 1));
            }
        }
        if diffs.is_empty() {
            if repeat > 1 {
                println!("{}: ok ({repeat} runs)", case.name);
            } else {
                println!("{}: ok", case.name);
            }
        } else {
            failed += 1;
            println!("{}: FAILED", case.name);
            for d in diffs {
                println!("  {d}");
            }
        }
    }
    if failed > 0 { Err(format!("conformance: {failed} case(s) failed")) } else { Ok(()) }
}

/// `cargo xtask bench`: run `bench_calls.exe` (a guest program, D66)
/// under each gateway with a release build of the CLI and print its ns per
/// call. Needs `cargo xtask guest-dlls` and `cargo xtask guest-progs`.
pub fn bench(root: &Path, gateways: Gateways) -> Result<()> {
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    util::run(Command::new(&cargo).current_dir(root).args(["build", "--release", "-p", "cli"]))?;
    let minwine = root.join("target/release/minwine");
    let exe = root.join("target/guest-progs/bench_calls.exe");
    if !exe.is_file() {
        return Err(format!("{} missing (run `cargo xtask guest-progs` first)", exe.display()));
    }
    let system32 = root.join("target/guest/system32");
    for &g in gateways.names() {
        let work = root.join("target/bench").join(g);
        let _ = std::fs::remove_dir_all(&work);
        std::fs::create_dir_all(&work).map_err(|e| e.to_string())?;
        let out = util::output(
            Command::new(&minwine)
                .args(["run", "--unsandboxed", &format!("--gateway={g}"), "--system32"])
                .arg(&system32)
                .arg("--work-dir")
                .arg(&work)
                .arg(&exe)
                .stderr(Stdio::null()),
        )?;
        for line in out.lines() {
            println!("{g:>6}  {line}");
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drops_only_minwine_lines() {
        let s = b"minwine: WARNING: x\nguest line\nminwine: fault\nminwine[guest]: dll\nminwine:no-space\nlast";
        assert_eq!(guest_stderr(s), b"guest line\nminwine:no-space\nlast");
    }

    #[test]
    fn gateway_names() {
        assert_eq!(Gateways::parse("both").unwrap().names(), &["inproc", "ring"]);
        assert_eq!(Gateways::parse("ring").unwrap(), Gateways::Ring);
        assert!(Gateways::parse("x").is_err());
    }

    #[test]
    fn runs_compare_field_by_field() {
        let r = |exit: &str| Run {
            exit: exit.into(),
            stdout: b"o".to_vec(),
            stderr: Vec::new(),
            work: BTreeMap::new(),
            left: Vec::new(),
        };
        assert!(differences(&r("0"), &r("0")).is_empty());
        assert_eq!(differences(&r("0"), &r("5")), vec!["exit"]);
    }

    #[test]
    fn finds_processes_left_in_a_directory() {
        let dir = std::env::temp_dir().join(format!("minwine-leftover-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let dir = dir.canonicalize().unwrap();
        assert!(processes_in(&dir).is_empty());
        let mut child = Command::new("sleep").arg("10").current_dir(&dir).spawn().unwrap();
        assert_eq!(processes_in(&dir), vec![child.id()]);
        child.kill().unwrap();
        child.wait().unwrap();
        assert!(processes_in(&dir).is_empty());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
