//! Common Windows workloads (D91, D99): `--smoke` validates the protocol
//! under minwine; the default mode samples every ready workload under
//! minwine, Wine and Proton and writes raw samples, statistics and metadata.

use std::collections::{BTreeMap, BTreeSet};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::conformance;
use crate::guest;
use crate::util::{self, Result};

const MANIFEST: &str = "tests/bench/manifest.txt";
const TIMEOUT: Duration = Duration::from_secs(60);
/// The first launch under an engine may initialize its prefix (Proton).
const FIRST_TIMEOUT: Duration = Duration::from_secs(600);
/// How long stdout may stay open after the engine's process has exited.
const DRAIN_TIMEOUT: Duration = Duration::from_secs(5);
const DEFAULT_WARMUPS: u32 = 5;
const DEFAULT_SAMPLES: u32 = 30;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    Ready,
    Pending,
    Deferred,
}

/// Who measures a workload: the guest's own QPC-timed batch, or the host's
/// launch-to-entry and launch-to-exit times.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Timing {
    Guest,
    Host,
}

#[derive(Debug)]
struct Workload {
    id: String,
    state: State,
    timing: Option<Timing>,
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
        let invalid = || format!("{MANIFEST}:{line}: expected id ready|pending|deferred guest|host|- exe operations");
        let fields: Vec<_> = text.split_whitespace().collect();
        let [id, state, timing, exe, operations] = fields.as_slice() else { return Err(invalid()) };
        if !identifier(id) || !ids.insert(*id) {
            return Err(format!("{MANIFEST}:{line}: invalid or duplicate workload id {id:?}"));
        }
        let state = match *state {
            "ready" => State::Ready,
            "pending" => State::Pending,
            "deferred" => State::Deferred,
            _ => return Err(invalid()),
        };
        let timing = match *timing {
            "guest" => Some(Timing::Guest),
            "host" => Some(Timing::Host),
            "-" => None,
            _ => return Err(invalid()),
        };
        let operations = decimal(operations).ok_or_else(invalid)?;
        if state == State::Ready {
            let exe_ok = exe.strip_suffix(".exe").is_some_and(|s| {
                !s.is_empty() && s.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
            });
            // A host-timed sample is one launch.
            let ops_ok = match timing {
                Some(Timing::Guest) => operations > 0,
                Some(Timing::Host) => operations == 1,
                None => false,
            };
            if !exe_ok || !ops_ok {
                return Err(invalid());
            }
        } else if timing.is_some() || *exe != "-" || operations != 0 {
            return Err(invalid());
        }
        if *id == "printf" && state != State::Deferred {
            return Err(format!("{MANIFEST}:{line}: printf is deferred until M8b"));
        }
        workloads.push(Workload { id: id.to_string(), state, timing, exe: exe.to_string(), operations });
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

/// What a ready workload printed: a guest-timed batch, or a host-timed
/// workload's entry marker.
#[derive(Debug, PartialEq, Eq)]
enum Output {
    Batch(Sample),
    Entry,
}

fn sample(workload: &Workload, bytes: &[u8]) -> Result<Output> {
    let invalid = || format!("{}: invalid MWBENCH 1 result", workload.id);
    let text = std::str::from_utf8(bytes).map_err(|_| invalid())?;
    let text = text.strip_suffix("\r\n").or_else(|| text.strip_suffix('\n')).ok_or_else(invalid)?;
    if !text.is_ascii() || text.contains(['\r', '\n']) {
        return Err(invalid());
    }
    let fields: Vec<_> = text.split(' ').collect();
    if workload.timing == Some(Timing::Host) {
        return match fields.as_slice() {
            ["MWBENCH", "1", id, "entry"] if *id == workload.id => Ok(Output::Entry),
            _ => Err(invalid()),
        };
    }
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
    Ok(Output::Batch(result))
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

/// Files a workload needs in its current directory, created before any
/// timing.
fn fixtures(id: &str) -> Vec<(&'static str, Vec<u8>)> {
    match id {
        "file-open-read-close" => vec![("bench_file.dat", (0..4096u32).map(|i| (i * 31 + 7) as u8).collect())],
        _ => Vec::new(),
    }
}

/// Machine state that affects timings, read without changing anything.
fn host_conditions() -> String {
    let read = |p: &str| std::fs::read_to_string(p).map(|s| s.trim().to_string()).unwrap_or_else(|_| "unknown".into());
    format!(
        "governor={}\nepp={}\nboost={}\nloadavg={}\nntsync-device={}\n",
        read("/sys/devices/system/cpu/cpu0/cpufreq/scaling_governor"),
        read("/sys/devices/system/cpu/cpu0/cpufreq/energy_performance_preference"),
        read("/sys/devices/system/cpu/cpufreq/boost"),
        read("/proc/loadavg"),
        Path::new("/dev/ntsync").exists(),
    )
}

fn metadata(root: &Path, minwine: &Path, kind: &str) -> Result<String> {
    let mut text = format!("schema=2\nkind={kind}\n");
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
    text.push_str(&host_conditions());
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

/// A finished launch: stdout, and when its first byte arrived and when the
/// process exited, after spawning.
#[derive(Debug)]
struct Launch {
    stdout: Vec<u8>,
    first_output: Option<Duration>,
    exit: Duration,
}

/// Launch with stdout on a pipe drained by a thread, which timestamps the
/// first byte, while another thread blocks in `wait` and timestamps the
/// exit. Neither is polled. Our child is killed on a timeout. A descendant
/// holding stdout open after the exit is an error, not a hang. stdout,
/// stderr, the command and the status are kept in `dir`.
fn timed(cmd: &mut Command, dir: &Path, timeout: Duration) -> Result<Launch> {
    util::write(&dir.join("command.txt"), &format!("{cmd:?}\n"))?;
    let stderr = std::fs::File::create(dir.join("stderr")).map_err(|e| e.to_string())?;
    cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(stderr);
    let result = (|| {
        let start = Instant::now();
        let mut child = cmd.spawn().map_err(|e| format!("launch failed: {e}"))?;
        let pid = child.id();
        let mut pipe = child.stdout.take().expect("piped");
        let (out_tx, out_rx) = mpsc::channel();
        std::thread::spawn(move || {
            let (mut bytes, mut first, mut chunk) = (Vec::new(), None, [0u8; 4096]);
            loop {
                match pipe.read(&mut chunk) {
                    Ok(0) => break,
                    Ok(n) => {
                        first.get_or_insert_with(Instant::now);
                        bytes.extend_from_slice(&chunk[..n]);
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                    Err(_) => break,
                }
            }
            let _ = out_tx.send((bytes, first));
        });
        let (exit_tx, exit_rx) = mpsc::channel();
        std::thread::spawn(move || {
            let status = child.wait();
            let _ = exit_tx.send((status, Instant::now()));
        });
        let (status, exited) = match exit_rx.recv_timeout(timeout) {
            Ok(v) => v,
            Err(_) => {
                let _ = Command::new("kill").args(["-KILL", &pid.to_string()]).status();
                let _ = exit_rx.recv();
                return Err(format!("timed out after {timeout:?}"));
            }
        };
        let status = status.map_err(|e| e.to_string())?;
        let (stdout, first) = out_rx
            .recv_timeout(DRAIN_TIMEOUT)
            .map_err(|_| "stdout stayed open after exit (held by a descendant)".to_string())?;
        std::fs::write(dir.join("stdout"), &stdout).map_err(|e| e.to_string())?;
        if !status.success() {
            return Err(status.to_string());
        }
        Ok(Launch { stdout, first_output: first.map(|f| f - start), exit: exited - start })
    })();
    util::write(&dir.join("status.txt"), &format!("{:?}\n", result.as_ref().map(|l| (l.first_output, l.exit))))?;
    result
}

fn validate_output(workload: &Workload, stdout: &[u8], stderr: &[u8]) -> Result<Output> {
    let result = sample(workload, stdout)?;
    if !conformance::guest_stderr(stderr).is_empty() {
        return Err(format!("{}: unexpected guest stderr", workload.id));
    }
    Ok(result)
}

fn ready(root: &Path, only: &[String]) -> Result<Vec<Workload>> {
    let workloads = load(root)?;
    for id in only {
        match workloads.iter().find(|w| &w.id == id) {
            Some(w) if w.state == State::Ready => {}
            Some(w) => return Err(format!("{id}: workload is {:?}, not ready; no result", w.state)),
            None => return Err(format!("{id}: no such workload in {MANIFEST}")),
        }
    }
    let ready: Vec<_> = workloads
        .into_iter()
        .filter(|w| w.state == State::Ready && (only.is_empty() || only.contains(&w.id)))
        .collect();
    if ready.is_empty() {
        return Err("no ready benchmark workloads; no results".into());
    }
    Ok(ready)
}

fn create_run_dir(base: &Path) -> Result<PathBuf> {
    let stamp = SystemTime::now().duration_since(UNIX_EPOCH).map_err(|e| e.to_string())?.as_nanos();
    std::fs::create_dir_all(base).map_err(|e| e.to_string())?;
    let dir = base.join(format!("{stamp}-{}", std::process::id()));
    std::fs::create_dir(&dir).map_err(|e| e.to_string())?;
    Ok(dir)
}

fn prepare_work(dir: &Path, w: &Workload) -> Result<()> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    for (name, bytes) in fixtures(&w.id) {
        std::fs::write(dir.join(name), bytes).map_err(|e| e.to_string())?;
    }
    Ok(())
}

pub fn smoke(root: &Path) -> Result<()> {
    let ready = ready(root, &[])?;
    let minwine = build_cli(root)?;
    let base = create_run_dir(&root.join("target/bench/smoke"))?;
    println!("benchmark protocol smoke only (no Wine/Proton comparison): {}", base.display());
    util::write(&base.join("metadata.txt"), &metadata(root, &minwine, "protocol-smoke\ncomparison=false")?)?;
    let engine = Engine::minwine(root, &minwine, &base);
    for w in &ready {
        let exe = root.join("target/guest-progs").join(&w.exe);
        common_binary(&exe)?;
        util::write(&base.join(format!("{}.sha256", w.id)), &hash(&exe)?)?;
        let dir = base.join(&w.id);
        let work = dir.join("work");
        prepare_work(&work, w)?;
        let mut cmd = engine.command(&exe, &work);
        bounded(&mut cmd, &dir, TIMEOUT).map_err(|e| format!("{}: {e}; logs: {}", w.id, dir.display()))?;
        let read = |name| std::fs::read(dir.join(name)).map_err(|e| e.to_string());
        let result = validate_output(w, &read("stdout")?, &read("stderr")?);
        util::write(&dir.join("validation.txt"), &format!("{result:?}\n"))?;
        result.map_err(|e| format!("{e}; logs: {}", dir.display()))?;
        println!("{}: protocol ok ({} validated operations)", w.id, w.operations);
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Kind {
    Minwine,
    Wine,
    Proton,
}

impl Kind {
    fn name(self) -> &'static str {
        match self {
            Kind::Minwine => "minwine",
            Kind::Wine => "wine",
            Kind::Proton => "proton",
        }
    }

    fn parse(s: &str) -> Result<Kind> {
        match s {
            "minwine" => Ok(Kind::Minwine),
            "wine" => Ok(Kind::Wine),
            "proton" => Ok(Kind::Proton),
            _ => Err(format!("unknown benchmark engine {s:?} (minwine, wine, proton)")),
        }
    }
}

/// How to launch one engine. Each has its own runner-owned prefix; only
/// the minwine engine gets the build's guest DLLs.
#[derive(Debug)]
struct Engine {
    kind: Kind,
    program: PathBuf,
    /// `--system32` for minwine.
    system32: PathBuf,
    prefix: PathBuf,
    env: Vec<(String, String)>,
}

/// The environment a Wine-based engine runs with; the same values as the
/// oracle where they apply (no display, no debug channels, no Gecko/Mono).
fn wine_env(prefix: &Path) -> Vec<(String, String)> {
    let mut env = vec![
        ("WINEDEBUG".to_string(), "-all".to_string()),
        ("WINEDLLOVERRIDES".to_string(), "mscoree,mshtml=;winedbg.exe=d".to_string()),
        ("LANG".to_string(), "C.UTF-8".to_string()),
        ("LC_ALL".to_string(), "C.UTF-8".to_string()),
        ("TZ".to_string(), "UTC".to_string()),
    ];
    env.push(("WINEPREFIX".to_string(), prefix.display().to_string()));
    env
}

impl Engine {
    fn minwine(root: &Path, cli: &Path, run: &Path) -> Engine {
        Engine {
            kind: Kind::Minwine,
            program: cli.to_path_buf(),
            system32: root.join("target/guest/system32"),
            prefix: run.join("engines/minwine/prefix"),
            env: Vec::new(),
        }
    }

    fn wine(program: PathBuf, run: &Path) -> Engine {
        let prefix = run.join("engines/wine/prefix");
        Engine { kind: Kind::Wine, program, system32: PathBuf::new(), env: wine_env(&prefix), prefix }
    }

    /// Proton through its own `proton` script, without Steam: a
    /// compatibility-data directory owned by the run and a stand-in client
    /// directory.
    fn proton(script: PathBuf, run: &Path) -> Engine {
        let data = run.join("engines/proton/compatdata");
        let mut env = wine_env(&data.join("pfx"));
        env.retain(|(k, _)| k != "WINEPREFIX");
        env.push(("STEAM_COMPAT_DATA_PATH".into(), data.display().to_string()));
        env.push(("STEAM_COMPAT_CLIENT_INSTALL_PATH".into(), run.join("engines/proton/client").display().to_string()));
        Engine { kind: Kind::Proton, program: script, system32: PathBuf::new(), prefix: data, env }
    }

    fn command(&self, exe: &Path, work: &Path) -> Command {
        let mut cmd = Command::new(&self.program);
        match self.kind {
            Kind::Minwine => {
                cmd.args(["run", "--prefix"])
                    .arg(&self.prefix)
                    .arg("--system32")
                    .arg(&self.system32)
                    .arg("--work-dir")
                    .arg(work);
            }
            Kind::Wine => {}
            Kind::Proton => {
                cmd.arg("run");
            }
        }
        cmd.arg(exe).current_dir(work).envs(self.env.iter().map(|(k, v)| (k, v)));
        if self.kind != Kind::Minwine {
            cmd.env_remove("DISPLAY").env_remove("WAYLAND_DISPLAY");
        }
        cmd
    }

    /// The `wineserver` next to a Wine engine's `wine`, else on PATH.
    fn wineserver(&self) -> PathBuf {
        let sibling = self.program.parent().map(|d| d.join("wineserver"));
        sibling.filter(|p| p.is_file()).unwrap_or_else(|| PathBuf::from("wineserver"))
    }

    /// Prefix initialization and the server, outside timing. Wine gets a
    /// persistent server, so every sample sees a warm one (recorded).
    /// Returns the engine's metadata.
    fn setup(&self) -> Result<String> {
        std::fs::create_dir_all(&self.prefix).map_err(|e| e.to_string())?;
        let resolved = |p: &Path| -> Result<PathBuf> {
            if p.components().count() > 1 {
                return std::fs::canonicalize(p).map_err(|e| format!("{}: {e}", p.display()));
            }
            let found = util::output(Command::new("sh").args(["-c", "command -v \"$0\""]).arg(p))?;
            std::fs::canonicalize(found.trim()).map_err(|e| format!("{}: {e}", p.display()))
        };
        let program = resolved(&self.program).map_err(|e| format!("{} unavailable: {e}", self.kind.name()))?;
        let mut text =
            format!("engine={}\nprogram={}\nsha256={}", self.kind.name(), program.display(), hash(&program)?);
        for (k, v) in &self.env {
            text.push_str(&format!("env {k}={v}\n"));
        }
        match self.kind {
            Kind::Minwine => text.push_str("server=none (single process)\n"),
            Kind::Wine => {
                let version = util::output(Command::new(&program).arg("--version"))
                    .map_err(|e| format!("wine unavailable: {e}"))?;
                text.push_str(&format!("version={}\n", version.trim()));
                let server = self.wineserver();
                text.push_str(&format!("wineserver-sha256={}", hash(&resolved(&server)?)?));
                // The persistent server first: wineboot would otherwise
                // start an ordinary one, and `-p` cannot convert it.
                let log = |name: &str| {
                    std::fs::File::create(self.prefix.with_file_name(name)).map(Stdio::from).map_err(|e| e.to_string())
                };
                let mut c = Command::new(&server);
                c.arg("-p").envs(self.env.iter().map(|(k, v)| (k, v)));
                util::run(c.stdout(log("wineserver.log")?).stderr(log("wineserver.err")?))?;
                let mut boot = Command::new(&program);
                boot.args(["wineboot", "-i"]).envs(self.env.iter().map(|(k, v)| (k, v)));
                boot.env_remove("DISPLAY").env_remove("WAYLAND_DISPLAY");
                util::run(boot.stdout(log("wineboot.log")?).stderr(log("wineboot.err")?))?;
                text.push_str("server=persistent wineserver started before wineboot and timing (warm)\n");
            }
            Kind::Proton => {
                std::fs::create_dir_all(self.prefix.parent().expect("data dir parent").join("client"))
                    .map_err(|e| e.to_string())?;
                let version = program.parent().map(|d| d.join("version")).filter(|p| p.is_file());
                let version = version.map(|p| util::read(&p)).transpose()?.unwrap_or_else(|| "unknown".into());
                text.push_str(&format!("version={}\n", version.trim()));
                text.push_str("server=as the proton script manages it; prefix initialized by the first warmup\n");
            }
        }
        Ok(text)
    }

    fn teardown(&self) {
        if self.kind == Kind::Wine {
            let mut c = Command::new(self.wineserver());
            let _ = c.arg("-k").envs(self.env.iter().map(|(k, v)| (k, v))).status();
        }
    }
}

/// Options of a comparison run.
#[derive(Debug)]
pub struct Options {
    pub engines: Vec<String>,
    pub wine: Option<String>,
    pub proton: Option<String>,
    pub warmups: Option<u32>,
    pub samples: Option<u32>,
    pub only: Vec<String>,
}

/// One measured value.
#[derive(Clone, Debug, PartialEq)]
struct Record {
    round: u32,
    warmup: bool,
    engine: Kind,
    workload: String,
    metric: &'static str,
    value: f64,
}

fn values(w: &Workload, output: &Output, launch: &Launch) -> Result<Vec<(&'static str, f64)>> {
    let ms = |d: Duration| d.as_secs_f64() * 1e3;
    let mut v = Vec::new();
    match output {
        Output::Batch(s) => {
            v.push(("ns-per-op", s.ticks as f64 * 1e9 / s.frequency as f64 / s.operations as f64));
        }
        Output::Entry => {
            let first = launch.first_output.ok_or_else(|| format!("{}: no entry marker time", w.id))?;
            v.push(("entry-ms", ms(first)));
        }
    }
    v.push(("lifetime-ms", ms(launch.exit)));
    Ok(v)
}

/// Engine order for a round: rotated each round, so no engine always runs
/// first (or right after another one) for a workload.
fn order(engines: usize, round: u32) -> Vec<usize> {
    (0..engines).map(|i| (i + round as usize) % engines).collect()
}

/// Sample statistics. Quantiles interpolate linearly between order
/// statistics; MAD is the median absolute deviation, unscaled.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Summary {
    n: usize,
    median: f64,
    q1: f64,
    q3: f64,
    mad: f64,
    p95: f64,
    min: f64,
    max: f64,
}

fn quantile(sorted: &[f64], q: f64) -> f64 {
    let h = (sorted.len() - 1) as f64 * q;
    let lo = h.floor() as usize;
    let hi = (lo + 1).min(sorted.len() - 1);
    sorted[lo] + (h - lo as f64) * (sorted[hi] - sorted[lo])
}

fn summarize(values: &[f64]) -> Result<Summary> {
    if values.is_empty() || values.iter().any(|v| !v.is_finite() || *v < 0.0) {
        return Err(format!("invalid samples {values:?}"));
    }
    let mut sorted = values.to_vec();
    sorted.sort_by(f64::total_cmp);
    let median = quantile(&sorted, 0.5);
    let mut deviations: Vec<f64> = sorted.iter().map(|v| (v - median).abs()).collect();
    deviations.sort_by(f64::total_cmp);
    Ok(Summary {
        n: sorted.len(),
        median,
        q1: quantile(&sorted, 0.25),
        q3: quantile(&sorted, 0.75),
        mad: quantile(&deviations, 0.5),
        p95: quantile(&sorted, 0.95),
        min: sorted[0],
        max: sorted[sorted.len() - 1],
    })
}

type Key = (String, &'static str, Kind);

/// Statistics per workload, metric and engine over the measured (not
/// warmup) records, refusing an incomplete set.
fn summaries(records: &[Record], expected: usize) -> Result<BTreeMap<Key, Summary>> {
    let mut groups: BTreeMap<Key, Vec<f64>> = BTreeMap::new();
    for r in records.iter().filter(|r| !r.warmup) {
        groups.entry((r.workload.clone(), r.metric, r.engine)).or_default().push(r.value);
    }
    let mut out = BTreeMap::new();
    for (key, values) in groups {
        if values.len() != expected {
            return Err(format!("{key:?}: {} samples, expected {expected}", values.len()));
        }
        let s = summarize(&values).map_err(|e| format!("{key:?}: {e}"))?;
        out.insert(key, s);
    }
    Ok(out)
}

fn samples_tsv(records: &[Record]) -> String {
    let mut text = String::from("# schema=1 round phase engine workload metric value\n");
    for r in records {
        let phase = if r.warmup { "warmup" } else { "sample" };
        text.push_str(&format!("{} {phase} {} {} {} {}\n", r.round, r.engine.name(), r.workload, r.metric, r.value));
    }
    text
}

/// `ratio` is the engine's median over minwine's: above 1, minwine is
/// faster.
fn summary_tsv(s: &BTreeMap<Key, Summary>) -> String {
    let mut text = String::from("# schema=1 workload metric engine n median q1 q3 iqr mad p95 min max ratio\n");
    for ((w, m, e), v) in s {
        let ratio =
            s.get(&(w.clone(), m, Kind::Minwine)).map_or("-".to_string(), |b| format!("{:.4}", v.median / b.median));
        text.push_str(&format!(
            "{w} {m} {} {} {} {} {} {} {} {} {} {} {ratio}\n",
            e.name(),
            v.n,
            v.median,
            v.q1,
            v.q3,
            v.q3 - v.q1,
            v.mad,
            v.p95,
            v.min,
            v.max
        ));
    }
    text
}

fn report_md(s: &BTreeMap<Key, Summary>, engines: &[Kind], header: &str) -> String {
    let mut text = format!("# Benchmark report\n\n{header}\n\n| workload | metric |");
    for e in engines {
        text.push_str(&format!(" {} median (IQR) |", e.name()));
    }
    for e in engines.iter().filter(|e| **e != Kind::Minwine) {
        text.push_str(&format!(" {}/minwine |", e.name()));
    }
    text.push_str("\n|---|---|");
    text.push_str(&"---:|".repeat(engines.len() * 2 - usize::from(engines.contains(&Kind::Minwine))));
    text.push('\n');
    let rows: BTreeSet<(String, &'static str)> = s.keys().map(|(w, m, _)| (w.clone(), *m)).collect();
    for (w, m) in rows {
        text.push_str(&format!("| {w} | {m} |"));
        let get = |e: Kind| s.get(&(w.clone(), m, e));
        for e in engines {
            match get(*e) {
                Some(v) => text.push_str(&format!(" {:.3} ({:.3}) |", v.median, v.q3 - v.q1)),
                None => text.push_str(" - |"),
            }
        }
        for e in engines.iter().filter(|e| **e != Kind::Minwine) {
            match (get(*e), get(Kind::Minwine)) {
                (Some(v), Some(b)) => text.push_str(&format!(" {:.2} |", v.median / b.median)),
                _ => text.push_str(" - |"),
            }
        }
        text.push('\n');
    }
    text
}

fn short_revision(root: &Path) -> Result<String> {
    let sha = util::output(Command::new("git").args(["rev-parse", "--short=12", "HEAD"]).current_dir(root))?;
    let dirty = !util::output(Command::new("git").args(["status", "--porcelain=v1"]).current_dir(root))?.is_empty();
    Ok(format!("{}{}", sha.trim(), if dirty { "-dirty" } else { "" }))
}

fn host_name() -> Result<String> {
    let name = util::output(Command::new("uname").arg("-n"))?;
    let name: String = name.trim().chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-').collect();
    Ok(if name.is_empty() { "host".into() } else { name })
}

/// `cargo xtask bench`: every ready workload, `warmups + samples` rounds,
/// each engine once per workload and round in a rotating order. Builds the
/// release CLI, release guest DLLs and the guest programs first. Any failed
/// launch or invalid output ends the run without a summary.
pub fn compare(root: &Path, opts: Options) -> Result<()> {
    let warmups = opts.warmups.unwrap_or(DEFAULT_WARMUPS);
    let samples = opts.samples.unwrap_or(DEFAULT_SAMPLES);
    if samples == 0 {
        return Err("--samples must be at least 1".into());
    }
    let mut kinds = Vec::new();
    for e in &opts.engines {
        let k = Kind::parse(e)?;
        if kinds.contains(&k) {
            return Err(format!("engine {e} given twice"));
        }
        kinds.push(k);
    }
    let workloads = ready(root, &opts.only)?;
    let minwine = build_cli(root)?;
    guest::build_dlls(root, true)?;
    guest::build_progs(root)?;
    let run = create_run_dir(&root.join("target/bench").join(short_revision(root)?).join(host_name()?))?;
    let engines: Vec<Engine> = kinds
        .iter()
        .map(|k| -> Result<Engine> {
            Ok(match k {
                Kind::Minwine => Engine::minwine(root, &minwine, &run),
                Kind::Wine => Engine::wine(
                    PathBuf::from(opts.wine.clone().or_else(|| std::env::var("WINE").ok()).unwrap_or("wine".into())),
                    &run,
                ),
                Kind::Proton => Engine::proton(
                    PathBuf::from(
                        opts.proton
                            .clone()
                            .or_else(|| std::env::var("PROTON").ok())
                            .ok_or("proton needs --proton PATH (the proton script) or $PROTON")?,
                    ),
                    &run,
                ),
            })
        })
        .collect::<Result<_>>()?;
    println!("benchmark run: {}", run.display());
    let mut meta = metadata(root, &minwine, "comparison")?;
    meta.push_str(&format!(
        "warmups={warmups}\nsamples={samples}\norder=rotating per round\ntimeout={TIMEOUT:?}\nfirst-timeout={FIRST_TIMEOUT:?}\npinned=no (D99: pins not yet chosen)\n"
    ));
    for w in &workloads {
        let exe = root.join("target/guest-progs").join(&w.exe);
        common_binary(&exe)?;
        meta.push_str(&format!("workload {} {:?} sha256={}", w.id, w.timing.expect("ready"), hash(&exe)?));
        for (name, bytes) in fixtures(&w.id) {
            let path = run.join("fixtures").join(&w.id).join(name);
            std::fs::create_dir_all(path.parent().expect("parent")).map_err(|e| e.to_string())?;
            std::fs::write(&path, bytes).map_err(|e| e.to_string())?;
            meta.push_str(&format!("fixture {} {}", w.id, hash(&path)?));
        }
    }
    let result = (|| {
        for e in &engines {
            meta.push_str(&format!("\n{}", e.setup()?));
            for w in &workloads {
                prepare_work(&run.join("work").join(e.kind.name()).join(&w.id), w)?;
            }
        }
        util::write(&run.join("metadata.txt"), &meta)?;
        let mut records = Vec::new();
        let mut first = vec![true; engines.len()];
        for round in 0..warmups + samples {
            let warmup = round < warmups;
            for w in &workloads {
                let exe = root.join("target/guest-progs").join(&w.exe);
                for i in order(engines.len(), round) {
                    let e = &engines[i];
                    let dir = run.join("launches").join(format!("{round:03}-{}-{}", w.id, e.kind.name()));
                    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
                    let mut cmd = e.command(&exe, &run.join("work").join(e.kind.name()).join(&w.id));
                    let timeout = if std::mem::take(&mut first[i]) { FIRST_TIMEOUT } else { TIMEOUT };
                    let fail = |m: String| format!("{} under {}: {m}; logs: {}", w.id, e.kind.name(), dir.display());
                    let launch = timed(&mut cmd, &dir, timeout).map_err(fail)?;
                    // Only minwine's stderr is checked: Wine and Proton
                    // write their own diagnostics there. stdout is strict.
                    let output = if e.kind == Kind::Minwine {
                        let stderr = std::fs::read(dir.join("stderr")).map_err(|e| e.to_string())?;
                        validate_output(w, &launch.stdout, &stderr)
                    } else {
                        sample(w, &launch.stdout)
                    }
                    .map_err(fail)?;
                    for (metric, value) in values(w, &output, &launch).map_err(fail)? {
                        records.push(Record { round, warmup, engine: e.kind, workload: w.id.clone(), metric, value });
                    }
                }
            }
            println!("round {}/{}{}", round + 1, warmups + samples, if warmup { " (warmup)" } else { "" });
        }
        util::write(&run.join("samples.tsv"), &samples_tsv(&records))?;
        let s = summaries(&records, samples as usize)?;
        util::write(&run.join("summary.tsv"), &summary_tsv(&s))?;
        let header = format!(
            "Revision {}, host {}, {warmups} warmups and {samples} samples per engine and workload. \
             Engines are **not pinned** yet (D99); see metadata.txt. ns-per-op comes from the guest's \
             own QPC-timed batch, including validation and loop overhead; entry-ms is launch to the \
             CRT-less entry point's first output, lifetime-ms launch to exit, both host-measured. \
             Wine runs with a warm persistent wineserver.",
            short_revision(root)?,
            host_name()?
        );
        let md = report_md(&s, &kinds, &header);
        util::write(&run.join("report.md"), &md)?;
        print!("{md}");
        Ok(())
    })();
    for e in &engines {
        e.teardown();
    }
    let _ = util::write(&run.join("final-conditions.txt"), &host_conditions());
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn workload() -> Workload {
        manifest("nt-query ready guest bench_nt_query.exe 100000").unwrap().pop().unwrap()
    }

    fn startup() -> Workload {
        manifest("startup-entry ready host bench_startup.exe 1").unwrap().pop().unwrap()
    }

    #[test]
    fn validates_checked_in_manifest_and_deferred_work() {
        let workloads = load(&util::root()).unwrap();
        assert_eq!(workloads.iter().filter(|w| w.state == State::Ready).count(), 10);
        assert!(workloads.iter().any(|w| w.id == "printf" && w.state == State::Deferred));
        assert!(workloads.iter().any(|w| w.id == "startup-entry" && w.timing == Some(Timing::Host)));
        assert!(
            manifest("# comment\nnt-query ready guest bench_nt_query.exe 100000 # work\nprintf deferred - - 0").is_ok()
        );
    }

    #[test]
    fn rejects_invalid_manifest_rows() {
        for text in [
            "",
            "x",
            "x ready guest x.exe 0",
            "x ready guest ../x.exe 1",
            "x ready guest /x.exe 1",
            "x ready guest x.exe +1",
            "x ready guest x.exe 18446744073709551616",
            "x ready - x.exe 1",
            "x ready host x.exe 2",
            "x ready clock x.exe 1",
            "x pending - x.exe 0",
            "x pending - - 1",
            "x pending guest - 0",
            "x unknown - - 0",
            "X ready guest x.exe 1",
            "x--y ready guest x.exe 1",
            "x pending - - 0\nx pending - - 0",
            "printf ready guest x.exe 1",
            "x ready guest x.exe 1 extra",
            "x ready x.exe 1",
        ] {
            assert!(manifest(text).is_err(), "{text:?}");
        }
    }

    #[test]
    fn validates_protocol_work_and_clock() {
        let line = "MWBENCH 1 nt-query operations=100000 ticks=54321 frequency=10000000 checksum=100000\n";
        assert_eq!(
            sample(&workload(), line.as_bytes()).unwrap(),
            Output::Batch(Sample { operations: 100000, ticks: 54321, frequency: 10000000, checksum: 100000 })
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
    fn host_timed_workloads_print_only_their_entry_marker() {
        assert_eq!(sample(&startup(), b"MWBENCH 1 startup-entry entry\n").unwrap(), Output::Entry);
        for bytes in [
            &b"MWBENCH 1 startup-entry entry"[..],
            b"MWBENCH 1 nt-query entry\n",
            b"MWBENCH 1 startup-entry entry extra\n",
            b"MWBENCH 1 startup-entry operations=1 ticks=1 frequency=1 checksum=1\n",
            b"MWBENCH 1 startup-entry entry\nMWBENCH 1 startup-entry entry\n",
        ] {
            assert!(sample(&startup(), bytes).is_err(), "{:?}", String::from_utf8_lossy(bytes));
        }
        assert!(sample(&workload(), b"MWBENCH 1 nt-query entry\n").is_err(), "a batch workload needs a batch");
    }

    #[test]
    fn metrics_normalize_batches_and_need_an_entry_time() {
        let launch =
            Launch { stdout: Vec::new(), first_output: Some(Duration::from_millis(3)), exit: Duration::from_millis(5) };
        let batch = Output::Batch(Sample { operations: 1000, ticks: 20_000, frequency: 10_000_000, checksum: 1000 });
        let v = values(&workload(), &batch, &launch).unwrap();
        assert_eq!(v[0].0, "ns-per-op");
        assert!((v[0].1 - 2000.0).abs() < 1e-9, "2 ms for 1000 operations");
        assert!((v[1].1 - 5.0).abs() < 1e-9);
        let v = values(&startup(), &Output::Entry, &launch).unwrap();
        assert_eq!((v[0].0, v[1].0), ("entry-ms", "lifetime-ms"));
        assert!((v[0].1 - 3.0).abs() < 1e-9);
        let silent = Launch { first_output: None, ..launch };
        assert!(values(&startup(), &Output::Entry, &silent).is_err());
    }

    #[test]
    fn statistics() {
        let s = summarize(&[5.0, 1.0, 4.0, 2.0, 3.0]).unwrap();
        assert_eq!((s.n, s.median, s.q1, s.q3, s.min, s.max), (5, 3.0, 2.0, 4.0, 1.0, 5.0));
        assert_eq!(s.mad, 1.0);
        assert!((s.p95 - 4.8).abs() < 1e-12);
        let s = summarize(&[1.0, 2.0, 3.0, 100.0]).unwrap();
        assert_eq!(s.median, 2.5, "even count interpolates");
        assert_eq!(s.mad, 1.0, "an outlier does not move the MAD");
        assert_eq!(summarize(&[7.0]).unwrap().p95, 7.0);
        for bad in [&[][..], &[f64::NAN], &[1.0, f64::INFINITY], &[-1.0]] {
            assert!(summarize(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn summaries_refuse_missing_samples_and_compute_ratios() {
        let r = |round, warmup, engine, value| Record {
            round,
            warmup,
            engine,
            workload: "qpc".into(),
            metric: "ns-per-op",
            value,
        };
        let records = vec![
            r(0, true, Kind::Minwine, 1000.0),
            r(1, false, Kind::Minwine, 10.0),
            r(2, false, Kind::Minwine, 12.0),
            r(1, false, Kind::Wine, 30.0),
            r(2, false, Kind::Wine, 34.0),
        ];
        let s = summaries(&records, 2).unwrap();
        assert_eq!(s[&("qpc".into(), "ns-per-op", Kind::Minwine)].median, 11.0, "warmups are excluded");
        let tsv = summary_tsv(&s);
        assert!(tsv.lines().any(|l| l.starts_with("qpc ns-per-op wine 2 32 ") && l.ends_with(" 2.9091")), "{tsv}");
        assert!(tsv.lines().any(|l| l.starts_with("qpc ns-per-op minwine ") && l.ends_with(" 1.0000")), "{tsv}");
        let md = report_md(&s, &[Kind::Minwine, Kind::Wine], "h");
        assert!(md.contains("| qpc | ns-per-op | 11.000 (1.000) | 32.000 (2.000) | 2.91 |"), "{md}");
        assert!(summaries(&records[..4], 2).is_err(), "a missing sample is an error");
        assert!(samples_tsv(&records).contains("0 warmup minwine qpc ns-per-op 1000\n"));
    }

    #[test]
    fn engine_order_rotates() {
        assert_eq!(order(3, 0), [0, 1, 2]);
        assert_eq!(order(3, 1), [1, 2, 0]);
        assert_eq!(order(3, 5), [2, 0, 1]);
        assert_eq!(order(1, 7), [0]);
    }

    #[test]
    fn engine_commands() {
        let run = Path::new("/run");
        let (exe, work) = (Path::new("/p/bench.exe"), Path::new("/w"));
        let args = |c: &Command| c.get_args().map(|a| a.to_string_lossy().into_owned()).collect::<Vec<_>>();
        let env = |c: &Command, k: &str| {
            c.get_envs().find(|(n, _)| *n == k).and_then(|(_, v)| v.map(|v| v.to_string_lossy().into_owned()))
        };
        let m = Engine::minwine(Path::new("/root"), Path::new("/cli"), run).command(exe, work);
        assert_eq!(
            args(&m),
            [
                "run",
                "--prefix",
                "/run/engines/minwine/prefix",
                "--system32",
                "/root/target/guest/system32",
                "--work-dir",
                "/w",
                "/p/bench.exe"
            ]
        );
        assert_eq!(m.get_current_dir(), Some(work));
        let w = Engine::wine("/opt/wine/bin/wine".into(), run).command(exe, work);
        assert_eq!(args(&w), ["/p/bench.exe"]);
        assert_eq!(env(&w, "WINEPREFIX").as_deref(), Some("/run/engines/wine/prefix"));
        assert_eq!(env(&w, "WINEDEBUG").as_deref(), Some("-all"));
        assert!(w.get_envs().any(|(n, v)| n == "DISPLAY" && v.is_none()), "no display");
        let p = Engine::proton("/opt/proton/proton".into(), run).command(exe, work);
        assert_eq!(args(&p), ["run", "/p/bench.exe"]);
        assert_eq!(env(&p, "STEAM_COMPAT_DATA_PATH").as_deref(), Some("/run/engines/proton/compatdata"));
        assert_eq!(env(&p, "STEAM_COMPAT_CLIENT_INSTALL_PATH").as_deref(), Some("/run/engines/proton/client"));
        assert_eq!(env(&p, "WINEPREFIX"), None, "Proton chooses its prefix inside the data path");
        assert_eq!(Engine::wine("/opt/wine/bin/wine".into(), run).wineserver(), PathBuf::from("wineserver"));
        assert!(Kind::parse("ring").is_err());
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
    fn fixtures_are_deterministic() {
        let f = fixtures("file-open-read-close");
        assert_eq!(f.len(), 1);
        assert_eq!((f[0].0, f[0].1.len(), f[0].1[0], f[0].1[1], f[0].1[4095]), ("bench_file.dat", 4096, 7, 38, 0xE8));
        assert!(fixtures("qpc").is_empty());
    }

    fn scratch(name: &str) -> PathBuf {
        let base = util::root().join("target/bench-tests").join(format!("{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        base
    }

    #[test]
    fn bounded_launch_retains_output_and_rejects_failure_and_timeout() {
        let base = scratch("bounded");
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

    #[test]
    fn timed_launch_stamps_entry_and_exit() {
        let base = scratch("timed");
        let run = |name, script: &str, timeout| {
            let dir = base.join(name);
            std::fs::create_dir(&dir).unwrap();
            let result = timed(Command::new("sh").args(["-c", script]), &dir, timeout);
            assert!(dir.join("status.txt").is_file() && dir.join("stderr").is_file());
            result
        };
        let l = run("ok", "echo marker; sleep 0.2", TIMEOUT).unwrap();
        assert_eq!(l.stdout, b"marker\n");
        let first = l.first_output.unwrap();
        assert!(first < Duration::from_millis(150) && l.exit >= Duration::from_millis(200), "{l:?}");
        assert_eq!(std::fs::read(base.join("ok/stdout")).unwrap(), b"marker\n");
        assert_eq!(run("silent", "true", TIMEOUT).unwrap().first_output, None);
        assert!(run("failure", "echo x; exit 3", TIMEOUT).is_err());
        assert!(run("timeout", "sleep 60", Duration::from_millis(50)).unwrap_err().contains("timed out"));
        // A descendant keeps stdout open after the child exits.
        let held = run("held", "sleep 8 & echo started", TIMEOUT).unwrap_err();
        assert!(held.contains("stdout stayed open"), "{held}");
        std::fs::remove_dir_all(base).unwrap();
    }
}
