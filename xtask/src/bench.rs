//! Benchmark orchestration. Historical transport measurements and common
//! workload protocol smoke are distinct from the future pinned comparisons.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::conformance::{self, Gateways};
use crate::util::{self, Result};

const MANIFEST: &str = "tests/bench/manifest.txt";
const TIMEOUT: Duration = Duration::from_secs(60);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    Ready,
    Pending,
    Deferred,
}

#[derive(Debug)]
struct Workload {
    id: String,
    state: State,
    exe: String,
    operations: u64,
}

fn identifier(s: &str) -> bool {
    !s.is_empty()
        && s.split('-')
            .all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit()))
}

fn manifest(text: &str) -> Result<Vec<Workload>> {
    let mut ids = BTreeSet::new();
    let mut workloads = Vec::new();
    for (line, text) in util::data_lines(text) {
        let invalid = || format!("{MANIFEST}:{line}: expected id ready|pending|deferred exe operations");
        let fields: Vec<_> = text.split_whitespace().collect();
        let [id, state, exe, operations] = fields.as_slice() else { return Err(invalid()) };
        if !identifier(id) || !ids.insert(*id) {
            return Err(format!("{MANIFEST}:{line}: invalid or duplicate workload id {id:?}"));
        }
        let state = match *state {
            "ready" => State::Ready,
            "pending" => State::Pending,
            "deferred" => State::Deferred,
            _ => return Err(invalid()),
        };
        let operations = decimal(operations).ok_or_else(invalid)?;
        if state == State::Ready {
            if operations == 0
                || !exe.strip_suffix(".exe").is_some_and(|s| {
                    !s.is_empty() && s.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
                })
            {
                return Err(invalid());
            }
        } else if *exe != "-" || operations != 0 {
            return Err(invalid());
        }
        if *id == "printf" && state != State::Deferred {
            return Err(format!("{MANIFEST}:{line}: printf is deferred until M8b"));
        }
        workloads.push(Workload { id: id.to_string(), state, exe: exe.to_string(), operations });
    }
    if workloads.is_empty() {
        return Err(format!("{MANIFEST}: no workloads"));
    }
    Ok(workloads)
}

fn decimal(s: &str) -> Option<u64> {
    (!s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())).then(|| s.parse().ok()).flatten()
}

#[derive(Debug, PartialEq, Eq)]
struct Sample {
    operations: u64,
    ticks: u64,
    frequency: u64,
    checksum: u64,
}

fn sample(workload: &Workload, bytes: &[u8]) -> Result<Sample> {
    let invalid = || format!("{}: invalid MWBENCH 1 result", workload.id);
    let text = std::str::from_utf8(bytes).map_err(|_| invalid())?;
    let text = text.strip_suffix("\r\n").or_else(|| text.strip_suffix('\n')).ok_or_else(invalid)?;
    if !text.is_ascii() || text.contains(['\r', '\n']) {
        return Err(invalid());
    }
    let fields: Vec<_> = text.split(' ').collect();
    let ["MWBENCH", "1", id, operations, ticks, frequency, checksum] = fields.as_slice() else {
        return Err(invalid());
    };
    let value = |s: &str, key: &str| s.strip_prefix(key).and_then(decimal).ok_or_else(invalid);
    let result = Sample {
        operations: value(operations, "operations=")?,
        ticks: value(ticks, "ticks=")?,
        frequency: value(frequency, "frequency=")?,
        checksum: value(checksum, "checksum=")?,
    };
    if *id != workload.id
        || result.operations != workload.operations
        || result.checksum != workload.operations
        || result.ticks == 0
        || result.frequency == 0
    {
        return Err(invalid());
    }
    Ok(result)
}

fn load(root: &Path) -> Result<Vec<Workload>> {
    manifest(&util::read(&root.join(MANIFEST))?)
}

pub fn check(root: &Path) -> Result<()> {
    let workloads = load(root)?;
    for w in &workloads {
        println!("{}: {:?}", w.id, w.state);
    }
    println!("benchmark manifest: ok ({} workloads; pending/deferred entries are not results)", workloads.len());
    Ok(())
}

fn build_cli(root: &Path) -> Result<PathBuf> {
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    util::run(Command::new(&cargo).current_dir(root).args(["build", "--release", "-p", "cli"]))?;
    Ok(root.join("target/release/minwine"))
}

fn common_import(dll: &str, name: &str) -> bool {
    ["ntdll.dll", "kernel32.dll", "kernelbase.dll"].iter().any(|d| dll.eq_ignore_ascii_case(d))
        && !name.is_empty()
        && !name.to_ascii_lowercase().starts_with("minwine")
}

fn common_binary(path: &Path) -> Result<()> {
    let bytes =
        std::fs::read(path).map_err(|e| format!("{}: {e} (run `cargo xtask guest-progs` first)", path.display()))?;
    let pe = goblin::pe::PE::parse(&bytes).map_err(|e| format!("{}: {e}", path.display()))?;
    if pe.is_lib || !pe.is_64 || pe.imports.is_empty() || pe.imports.iter().any(|i| !common_import(i.dll, &i.name)) {
        return Err(format!(
            "{}: expected an x64 exe importing only common Windows APIs, not private calls",
            path.display()
        ));
    }
    Ok(())
}

fn hash(path: &Path) -> Result<String> {
    util::output(Command::new("sha256sum").arg(path))
}

fn metadata(root: &Path, minwine: &Path) -> Result<String> {
    let mut text = String::from("schema=1\nkind=protocol-smoke\ncomparison=false\n");
    for args in [
        vec!["git", "rev-parse", "HEAD"],
        vec!["git", "status", "--porcelain=v1"],
        vec!["uname", "-a"],
        vec!["rustc", "-Vv"],
        vec!["lscpu"],
    ] {
        let output = util::output(Command::new(args[0]).args(&args[1..]).current_dir(root))?;
        text.push_str(&format!("\ncommand={args:?}\n{output}"));
    }
    text.push_str(&format!("\ncli-sha256={}\nmanifest-sha256={}\n", hash(minwine)?, hash(&root.join(MANIFEST))?));
    for dll in ["ntdll.dll", "kernelbase.dll", "kernel32.dll"] {
        text.push_str(&format!("guest-dll-sha256={}\n", hash(&root.join("target/guest/system32").join(dll))?));
    }
    Ok(text)
}

/// File-backed output cannot fill a pipe. Always kill/reap our child on an
/// error or timeout; retain its files and status for diagnosis.
fn bounded(cmd: &mut Command, dir: &Path, timeout: Duration) -> Result<()> {
    util::write(&dir.join("command.txt"), &format!("{cmd:?}\n"))?;
    let create = |name| std::fs::File::create(dir.join(name)).map_err(|e| e.to_string());
    cmd.stdin(Stdio::null()).stdout(create("stdout")?).stderr(create("stderr")?);
    let result = match cmd.spawn() {
        Err(e) => Err(format!("launch failed: {e}")),
        Ok(mut child) => {
            let start = Instant::now();
            let result = loop {
                match child.try_wait() {
                    Ok(Some(status)) => break if status.success() { Ok(()) } else { Err(status.to_string()) },
                    Err(e) => break Err(e.to_string()),
                    Ok(None) if start.elapsed() >= timeout => break Err(format!("timed out after {timeout:?}")),
                    Ok(None) => std::thread::sleep(Duration::from_millis(5)),
                }
            };
            if result.is_err() {
                let _ = child.kill();
                let _ = child.wait();
            }
            result
        }
    };
    util::write(&dir.join("status.txt"), &format!("{result:?}\n"))?;
    result
}

fn validate_output(workload: &Workload, stdout: &[u8], stderr: &[u8]) -> Result<Sample> {
    let result = sample(workload, stdout)?;
    if !conformance::guest_stderr(stderr).is_empty() {
        return Err(format!("{}: unexpected guest stderr", workload.id));
    }
    Ok(result)
}

pub fn smoke(root: &Path, gateways: Gateways) -> Result<()> {
    let workloads = load(root)?;
    let ready: Vec<_> = workloads.iter().filter(|w| w.state == State::Ready).collect();
    if ready.is_empty() {
        return Err("no ready benchmark workloads; no smoke results".into());
    }
    let minwine = build_cli(root)?;
    let stamp = SystemTime::now().duration_since(UNIX_EPOCH).map_err(|e| e.to_string())?.as_nanos();
    let base = root.join("target/bench/smoke");
    std::fs::create_dir_all(&base).map_err(|e| e.to_string())?;
    let base = base.join(format!("{stamp}-{}", std::process::id()));
    std::fs::create_dir(&base).map_err(|e| e.to_string())?;
    println!("benchmark protocol smoke only (no Wine/Proton comparison): {}", base.display());
    util::write(&base.join("metadata.txt"), &metadata(root, &minwine)?)?;
    for w in ready {
        let exe = root.join("target/guest-progs").join(&w.exe);
        common_binary(&exe)?;
        util::write(&base.join(format!("{}.sha256", w.id)), &hash(&exe)?)?;
        for g in gateways.names() {
            let dir = base.join(g).join(&w.id);
            std::fs::create_dir_all(dir.join("work")).map_err(|e| e.to_string())?;
            let mut cmd = Command::new(&minwine);
            cmd.args(["run", "--unsandboxed", &format!("--gateway={g}"), "--system32"])
                .arg(root.join("target/guest/system32"))
                .arg("--work-dir")
                .arg(dir.join("work"))
                .arg(&exe)
                .current_dir(dir.join("work"));
            bounded(&mut cmd, &dir, TIMEOUT).map_err(|e| format!("{} [{g}]: {e}; logs: {}", w.id, dir.display()))?;
            let read = |name| std::fs::read(dir.join(name)).map_err(|e| e.to_string());
            let result = validate_output(w, &read("stdout")?, &read("stderr")?);
            util::write(&dir.join("validation.txt"), &format!("{result:?}\n"))?;
            let result = result.map_err(|e| format!("[{g}] {e}; logs: {}", dir.display()))?;
            println!("{} [{g}]: protocol ok ({} validated operations)", w.id, result.operations);
        }
    }
    Ok(())
}

/// Transitional D68 measurement. Do not present it as a Wine/Proton result.
pub fn historical(root: &Path, gateways: Gateways) -> Result<()> {
    println!("Historical ring/inproc microbenchmark only; not a Wine/Proton comparison.");
    let minwine = build_cli(root)?;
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

    fn workload() -> Workload {
        manifest("nt-query ready bench_nt_query.exe 100000").unwrap().pop().unwrap()
    }

    #[test]
    fn validates_checked_in_manifest_and_deferred_work() {
        let workloads = load(&util::root()).unwrap();
        assert_eq!(workloads.iter().filter(|w| w.state == State::Ready).count(), 1);
        assert!(workloads.iter().any(|w| w.id == "printf" && w.state == State::Deferred));
        assert!(manifest("# comment\nnt-query ready bench_nt_query.exe 100000 # work\nprintf deferred - 0").is_ok());
    }

    #[test]
    fn rejects_invalid_manifest_rows() {
        for text in [
            "",
            "x",
            "x ready x.exe 0",
            "x ready ../x.exe 1",
            "x ready /x.exe 1",
            "x ready x.exe +1",
            "x ready x.exe 18446744073709551616",
            "x pending x.exe 0",
            "x pending - 1",
            "x unknown - 0",
            "X ready x.exe 1",
            "x--y ready x.exe 1",
            "x pending - 0\nx pending - 0",
            "printf ready x.exe 1",
            "x ready x.exe 1 extra",
        ] {
            assert!(manifest(text).is_err(), "{text:?}");
        }
    }

    #[test]
    fn validates_protocol_work_and_clock() {
        let line = "MWBENCH 1 nt-query operations=100000 ticks=54321 frequency=10000000 checksum=100000\n";
        assert_eq!(
            sample(&workload(), line.as_bytes()).unwrap(),
            Sample { operations: 100000, ticks: 54321, frequency: 10000000, checksum: 100000 }
        );
        assert!(sample(&workload(), line.replace('\n', "\r\n").as_bytes()).is_ok());
        assert!(validate_output(&workload(), line.as_bytes(), b"minwine: host diagnostic\n").is_ok());
        assert!(validate_output(&workload(), line.as_bytes(), b"guest error\n").is_err());
        for (from, to) in [
            ("MWBENCH 1", "MWBENCH 2"),
            ("nt-query", "other"),
            ("operations=100000", "operations=1"),
            ("ticks=54321", "ticks=0"),
            ("ticks=54321", "ticks=NaN"),
            ("ticks=54321", "ticks=inf"),
            ("frequency=10000000", "frequency=0"),
            ("checksum=100000", "checksum=99999"),
            ("ticks=54321", "ticks=18446744073709551616"),
        ] {
            assert!(sample(&workload(), line.replace(from, to).as_bytes()).is_err(), "{from} -> {to}");
        }
        for bytes in [
            line.trim_end().as_bytes(),
            b"",
            b"\xff",
            format!("{line}{line}").as_bytes(),
            format!("debug\n{line}").as_bytes(),
        ] {
            assert!(sample(&workload(), bytes).is_err());
        }
    }

    #[test]
    fn refuses_private_imports_and_noncommon_dlls() {
        assert!(common_import("NTDLL.DLL", "NtQueryInformationProcess"));
        assert!(!common_import("ntdll.dll", "MinwineLog"));
        assert!(!common_import("kernel32.dll", "minwinePrivate"));
        assert!(!common_import("private.dll", "Query"));
        assert!(!common_import("ntdll.dll", ""));
    }

    #[test]
    fn bounded_launch_retains_output_and_rejects_failure_and_timeout() {
        let base = util::root().join("target/bench-tests").join(std::process::id().to_string());
        std::fs::create_dir_all(&base).unwrap();
        let run = |name, program, args: &[&str], timeout| {
            let dir = base.join(name);
            std::fs::create_dir(&dir).unwrap();
            let result = bounded(Command::new(program).args(args), &dir, timeout);
            assert!(dir.join("command.txt").is_file());
            assert!(dir.join("stdout").is_file());
            assert!(dir.join("stderr").is_file());
            assert!(dir.join("status.txt").is_file());
            result
        };
        assert!(run("success", "echo", &["protocol fixture"], TIMEOUT).is_ok());
        assert_eq!(std::fs::read(base.join("success/stdout")).unwrap(), b"protocol fixture\n");
        assert!(run("failure", "false", &[], TIMEOUT).is_err());
        assert!(run("launch-failure", "/no/such/minwine-benchmark", &[], TIMEOUT).is_err());
        assert!(run("timeout", "sleep", &["60"], Duration::from_millis(10)).is_err());
        std::fs::remove_dir_all(base).unwrap();
    }
}
