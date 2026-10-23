//! `cargo xtask conformance [case...]`: run the conformance cases under
//! `minwine run --unsandboxed` and compare them with the oracle's golden
//! files (plan §6, golden tests; D34).
//!
//! - Only cases whose `since` milestone is at most [`IMPLEMENTED`] run; the
//!   others are listed as skipped.
//! - A case with `oracle = no` checks itself and must exit 0 (D49).
//! - `exit`, `stdout` and `stderr` are compared as the case's `compare` key
//!   says. Lines minwine itself writes to stderr (prefixed `minwine: `) are
//!   dropped before comparing.
//! - `C:\work` is a fresh directory per case (`--work-dir`), also the host
//!   working directory. If the golden has a `work/` tree, it must match
//!   file for file; otherwise it must stay empty.
//!
//! Needs `cargo xtask guest-progs` first; builds the CLI itself.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::oracle::{self, Case};
use crate::util::{self, Result};

/// The last finished milestone: cases with `since` up to this one must
/// pass.
pub const IMPLEMENTED: u32 = 4;

/// Drop the diagnostics minwine itself writes to stderr.
pub fn guest_stderr(stderr: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    for line in stderr.split_inclusive(|&b| b == b'\n') {
        if !line.starts_with(b"minwine: ") {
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

/// Run one case; returns the differences from its golden files.
fn check(root: &Path, minwine: &Path, case: &Case) -> Result<Vec<String>> {
    let exe = root.join("target/guest-progs").join(&case.exe);
    if !exe.is_file() {
        return Err(format!("{}: {} missing (run `cargo xtask guest-progs` first)", case.name, exe.display()));
    }
    let work = root.join("target/conformance").join(&case.name).join("work");
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work).map_err(|e| e.to_string())?;
    let stdin = match &case.stdin {
        Some(p) => Stdio::from(std::fs::File::open(p).map_err(|e| format!("{}: {e}", p.display()))?),
        None => Stdio::null(),
    };
    // stdout and stderr go to files, as under the oracle, so the program
    // sees the same kind of handle (GetFileType) in both.
    let outs = root.join("target/conformance").join(&case.name);
    let (out_path, err_path) = (outs.join("stdout"), outs.join("stderr"));
    let create = |p: &Path| std::fs::File::create(p).map_err(|e| format!("{}: {e}", p.display()));
    let status = Command::new(minwine)
        .args(["run", "--unsandboxed", "--work-dir"])
        .arg(&work)
        .arg(&exe)
        .args(&case.args)
        .current_dir(&work)
        .stdin(stdin)
        .stdout(create(&out_path)?)
        .stderr(create(&err_path)?)
        .status()
        .map_err(|e| format!("{}: {e}", minwine.display()))?;
    let read = |p: &Path| std::fs::read(p).map_err(|e| format!("{}: {e}", p.display()));
    let out = std::process::Output { status, stdout: read(&out_path)?, stderr: read(&err_path)? };

    if !case.oracle {
        // Self-checking (D49): it reports its own failures and exits 0 when
        // there are none.
        return Ok(if out.status.code() == Some(0) {
            Vec::new()
        } else {
            vec![format!("exit {:?} (expected 0), stdout: {}", out.status.code(), show(&out.stdout))]
        });
    }
    let expected = case.dir.join("expected");
    let golden = |f: &str| std::fs::read(expected.join(f)).map_err(|e| format!("{}/expected/{f}: {e}", case.name));
    let mut diffs = Vec::new();
    for what in &case.compare {
        match what.as_str() {
            "exit" => {
                let want = String::from_utf8_lossy(&golden("exit")?).trim().to_string();
                let got = out.status.code().map_or_else(|| format!("{}", out.status), |c| c.to_string());
                if want != got {
                    diffs.push(format!("exit: expected {want}, got {got}"));
                }
            }
            "stdout" => {
                if golden("stdout")? != out.stdout {
                    diffs.push(format!("stdout: expected {}, got {}", show(&golden("stdout")?), show(&out.stdout)));
                }
            }
            "stderr" => {
                let got = guest_stderr(&out.stderr);
                if golden("stderr")? != got {
                    diffs.push(format!("stderr: expected {}, got {}", show(&golden("stderr")?), show(&got)));
                }
            }
            other => unreachable!("checked when loading: {other}"),
        }
    }
    let (want, got) = (tree(&expected.join("work"))?, tree(&work)?);
    if want != got {
        let names = |t: &BTreeMap<PathBuf, Vec<u8>>| t.keys().map(|p| p.display().to_string()).collect::<Vec<_>>();
        diffs.push(format!("work/: expected {:?}, got {:?} (or contents differ)", names(&want), names(&got)));
    }
    if !diffs.is_empty() {
        diffs.push(format!("minwine stderr: {}", show(&out.stderr)));
    }
    Ok(diffs)
}

pub fn run(root: &Path, only: &[String]) -> Result<()> {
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
        let diffs = check(root, &minwine, case)?;
        if diffs.is_empty() {
            println!("{}: ok", case.name);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drops_only_minwine_lines() {
        let s = b"minwine: WARNING: x\nguest line\nminwine: fault\nminwine:no-space\nlast";
        assert_eq!(guest_stderr(s), b"guest line\nminwine:no-space\nlast");
    }
}
