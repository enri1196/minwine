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
use crate::{m9check, sway};

const MANIFEST: &str = "tests/bench/manifest.txt";
const ENGINES: &str = "tests/bench/engines.txt";
/// Where pinned engines are unpacked, one directory per pin name.
const ENGINE_DIR: &str = "target/bench/engines";
/// The `bench-results` branch's worktree.
const RESULTS_WORKTREE: &str = "target/bench-results";
const RESULTS_BRANCH: &str = "bench-results";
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

pub(crate) fn build_cli(root: &Path) -> Result<PathBuf> {
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    util::run(Command::new(&cargo).current_dir(root).args(["build", "--release", "-p", "cli"]))?;
    Ok(root.join("target/release/minwine"))
}

/// Which DLLs beyond ntdll, kernel32 and kernelbase a workload may import:
/// the CRT for `printf`, advapi32 for the `registry-*` workloads, user32
/// for the window-message workloads (D547) and `gdi-window-present`
/// (D1031), gdi32 for the `gdi-*` workloads (D741), both for `gl-*`.
#[derive(Clone, Copy)]
struct Extra {
    crt: bool,
    advapi: bool,
    user: bool,
    gdi: bool,
}

/// The workloads that time window messages (D547) and the empty peek of a
/// message loop.
const WINDOW_MESSAGE_WORKLOADS: [&str; 5] =
    ["post-message", "send-message-thread", "send-message-process", "copydata-process", "peek-message-empty"];

impl Extra {
    fn of(id: &str) -> Extra {
        Extra {
            crt: id == "printf",
            advapi: id.starts_with("registry-"),
            // `gdi-window-present` draws to a shown window (D1031).
            user: WINDOW_MESSAGE_WORKLOADS.contains(&id) || id == "gdi-window-present" || id.starts_with("gl-"),
            gdi: id.starts_with("gdi-") || id.starts_with("gl-"),
        }
    }
}

fn common_import(dll: &str, name: &str, extra: Extra) -> bool {
    let dll = dll.to_ascii_lowercase();
    (["ntdll.dll", "kernel32.dll", "kernelbase.dll"].contains(&dll.as_str())
        || (extra.crt && (dll == "ucrtbase.dll" || (dll.starts_with("api-ms-win-crt-") && dll.ends_with(".dll"))))
        || (extra.advapi && dll == "advapi32.dll")
        || (extra.user && dll == "user32.dll")
        || (extra.gdi && dll == "gdi32.dll"))
        && !name.is_empty()
        && !name.to_ascii_lowercase().starts_with("minwine")
}

/// A workload in a 32-bit program (D1169).
fn is_x86(id: &str) -> bool {
    id.ends_with("-x86")
}

fn common_binary(path: &Path, workload: &Workload) -> Result<()> {
    let bytes =
        std::fs::read(path).map_err(|e| format!("{}: {e} (run `cargo xtask guest-progs` first)", path.display()))?;
    let pe = goblin::pe::PE::parse(&bytes).map_err(|e| format!("{}: {e}", path.display()))?;
    if pe.is_lib
        || pe.is_64 == is_x86(&workload.id)
        || pe.imports.is_empty()
        || pe.imports.iter().any(|i| !common_import(i.dll, &i.name, Extra::of(&workload.id)))
    {
        return Err(format!(
            "{}: expected an {} exe importing only common Windows APIs, not private calls",
            path.display(),
            if is_x86(&workload.id) { "x86" } else { "x64" }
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
        "governor={}\nepp={}\nboost={}\nloadavg={}\n",
        read("/sys/devices/system/cpu/cpu0/cpufreq/scaling_governor"),
        read("/sys/devices/system/cpu/cpu0/cpufreq/energy_performance_preference"),
        read("/sys/devices/system/cpu/cpufreq/boost"),
        read("/proc/loadavg"),
    )
}

pub(crate) fn metadata(root: &Path, minwine: &Path, kind: &str) -> Result<String> {
    let mut text = format!("schema=2\nkind={kind}\n");
    for args in
        [vec!["git", "rev-parse", "HEAD"], STATUS.to_vec(), vec!["uname", "-a"], vec!["rustc", "-Vv"], vec!["lscpu"]]
    {
        let output = util::output(Command::new(args[0]).args(&args[1..]).current_dir(root))?;
        text.push_str(&format!("\ncommand={args:?}\n{output}"));
    }
    text.push_str(&format!("\ncli-sha256={}\nmanifest-sha256={}\n", hash(minwine)?, hash(&root.join(MANIFEST))?));
    for dll in ["ntdll.dll", "kernelbase.dll", "kernel32.dll"] {
        text.push_str(&format!("guest-dll-sha256={}\n", hash(&root.join("target/guest/system32").join(dll))?));
    }
    // D821: the guest DLL set's marker (`target/guest/system32.profile`).
    for (key, value) in guest::record(&root.join(guest::SYSTEM32)) {
        text.push_str(&format!("guest-set-{}={}\n", key.replace('_', "-"), value.as_deref().unwrap_or("-")));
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

pub(crate) fn create_run_dir(base: &Path) -> Result<PathBuf> {
    let stamp = SystemTime::now().duration_since(UNIX_EPOCH).map_err(|e| e.to_string())?.as_nanos();
    std::fs::create_dir_all(base).map_err(|e| e.to_string())?;
    let dir = base.join(format!("{stamp}-{}", std::process::id()));
    std::fs::create_dir(&dir).map_err(|e| e.to_string())?;
    Ok(dir)
}

/// Where a `gl-*` workload writes its GL_RENDERER and GL_VERSION, in its work
/// directory.
const RENDERER: &str = "renderer.txt";

/// Which driver drew a `gl-*` workload, as one metadata line.
fn renderer(work: &Path, engine: &str, id: &str) -> Result<String> {
    let text = util::read(&work.join(RENDERER))?;
    Ok(format!("renderer {engine} {id} {}\n", text.trim_end().lines().collect::<Vec<_>>().join(" | ")))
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
        common_binary(&exe, w)?;
        if needs_window(&w.exe) {
            println!("{}: not in the smoke (needs a display and `cargo xtask mesa-stage`)", w.id);
            continue;
        }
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
pub(crate) enum Kind {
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
pub(crate) struct Engine {
    kind: Kind,
    pub(crate) program: PathBuf,
    /// `--system32` for minwine.
    system32: PathBuf,
    pub(crate) prefix: PathBuf,
    pub(crate) env: Vec<(String, String)>,
    /// The pin this engine's program comes from, if any.
    pin: Option<Pin>,
    /// How the report names this engine's build.
    reference: String,
    /// Metadata lines describing the build (D102 for the installed Wine).
    build: String,
    /// The run's own headless compositor's socket, for a `vk-*` workload
    /// under Wine or Proton (D827) and a `gl-*` one under any engine.
    wayland: Option<PathBuf>,
    /// The run has `gl-*` workloads: the prefix is made on that compositor
    /// too. Wine picks the desktop's display driver once, and the persistent
    /// server keeps it.
    windows: bool,
}

/// A headless sway owned by the run (D827). A Unix socket path has at most
/// 107 bytes, so its directory is a short one under the temporary
/// directory; its log is copied into the run directory when it stops.
pub(crate) struct Compositor {
    pub(crate) sway: Option<sway::Sway>,
    dir: PathBuf,
    log: PathBuf,
}

/// A workload that draws in a shown window: every engine gets the run's own
/// compositor, never the user's.
fn needs_window(exe: &str) -> bool {
    exe.starts_with("bench_gl_")
}

impl Compositor {
    pub(crate) fn start(run: &Path, opts: &sway::Options) -> Result<Compositor> {
        use std::os::unix::fs::PermissionsExt;
        let sway_program = m9check::on_path("sway")
            .ok_or("bench: the vk-* workloads under Wine or Proton and the gl-* ones need sway")?;
        let swaymsg_program =
            m9check::on_path("swaymsg").ok_or("bench: the vk-* and gl-* workloads need swaymsg (sway)")?;
        let dir = std::env::temp_dir().join(format!("minwine-bench-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).map_err(|e| e.to_string())?;
        let mut c = Compositor { sway: None, dir, log: run.join("compositor.log") };
        c.sway = Some(sway::start(&sway_program, &swaymsg_program, &c.dir, opts, sway::START)?);
        Ok(c)
    }

    fn socket(&self) -> Option<PathBuf> {
        self.sway.as_ref().map(sway::Sway::socket)
    }
}

impl Drop for Compositor {
    fn drop(&mut self) {
        drop(self.sway.take());
        let _ = std::fs::copy(self.dir.join("sway.log"), &self.log);
        let _ = std::fs::remove_dir_all(&self.dir);
    }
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

/// An absolute path for a program given by path, or found on PATH.
fn resolve_program(p: &Path) -> Result<PathBuf> {
    if p.components().count() > 1 {
        return std::fs::canonicalize(p).map_err(|e| format!("{}: {e}", p.display()));
    }
    let found = util::output(Command::new("sh").args(["-c", "command -v \"$0\""]).arg(p))?;
    std::fs::canonicalize(found.trim()).map_err(|e| format!("{}: {e}", p.display()))
}

/// The Wine reference is the installed build (D102): the package that owns
/// the program, by name, version, repository and architecture (`pacman`),
/// and the hashes of its main files. Returns the report's label for it and
/// the metadata lines.
fn wine_build(program: &Path) -> Result<(String, String)> {
    let program = resolve_program(program)?;
    // "/usr/bin/wine is owned by wine 11.20-1.1"; a file no package owns
    // is still recorded, by its hashes alone.
    let owner = util::output(Command::new("pacman").arg("-Qo").arg(&program)).unwrap_or_default();
    let owned = owner.trim().rsplit_once(" by ").and_then(|(_, p)| p.split_whitespace().next());
    let mut text = String::new();
    let reference = match owned {
        Some(name) => {
            let info = util::output(Command::new("pacman").args(["-Qi", name]))?;
            let field = |key: &str| {
                info.lines()
                    .find_map(|l| l.split_once(':').filter(|(k, _)| k.trim() == key).map(|(_, v)| v.trim().to_string()))
                    .ok_or_else(|| format!("pacman -Qi {name}: no {key}"))
            };
            // CachyOS's pacman prints "Installed From"; stock Arch's does
            // not, and its sync database's "Repository" names the same.
            let repo = field("Installed From").or_else(|e| {
                let sync = util::output(Command::new("pacman").args(["-Si", name])).map_err(|_| e.clone())?;
                sync.lines()
                    .find_map(|l| {
                        l.split_once(':').filter(|(k, _)| k.trim() == "Repository").map(|(_, v)| v.trim().to_string())
                    })
                    .ok_or(e)
            })?;
            let (version, arch) = (field("Version")?, field("Architecture")?);
            text.push_str(&format!("package={name}\npackage-version={version}\npackage-repository={repo}\n"));
            text.push_str(&format!("package-architecture={arch}\n"));
            let label = if arch == "x86_64_v4" { "znver4 build" } else { "build" };
            format!("{label} ({name} {version} from {repo}, {arch}; not pinned)")
        }
        None => {
            text.push_str("package=none (not owned by a pacman package)\n");
            "unowned build (not pinned)".to_string()
        }
    };
    let usr = program.parent().and_then(Path::parent).ok_or_else(|| format!("{}: no prefix", program.display()))?;
    let lib = usr.join("lib/wine");
    let files = [
        program.clone(),
        program.with_file_name("wineserver"),
        lib.join("x86_64-unix/wine-preloader"),
        lib.join("x86_64-unix/ntdll.so"),
        lib.join("x86_64-windows/ntdll.dll"),
    ];
    for f in files {
        text.push_str(&format!("file-sha256={}", hash(&f)?));
    }
    Ok((reference, text))
}

impl Engine {
    fn minwine(root: &Path, cli: &Path, run: &Path) -> Engine {
        Engine {
            kind: Kind::Minwine,
            program: cli.to_path_buf(),
            system32: root.join("target/guest/system32"),
            prefix: run.join("engines/minwine/prefix"),
            // Mesa's RADV writes a notice to stderr for a GPU it does not
            // count as conformant (an APU's, D827); minwine's stderr is
            // validated, and the notice is the host driver's, not the
            // workload's.
            env: vec![("MESA_VK_IGNORE_CONFORMANCE_WARNING".into(), "1".into())],
            pin: None,
            reference: "this build".into(),
            build: String::new(),
            wayland: None,
            windows: false,
        }
    }

    /// Wine's `reference` and `build` are set by the caller (`wine_build`).
    fn wine(program: PathBuf, run: &Path) -> Engine {
        let prefix = run.join("engines/wine/prefix");
        Engine {
            kind: Kind::Wine,
            program,
            system32: PathBuf::new(),
            env: wine_env(&prefix),
            prefix,
            pin: None,
            reference: String::new(),
            build: String::new(),
            wayland: None,
            windows: false,
        }
    }

    /// Proton through its own `proton` script and its `runinprefix` verb,
    /// without Steam: a compatibility-data directory owned by the run and a
    /// stand-in client directory (D101).
    pub(crate) fn proton(script: PathBuf, run: &Path) -> Engine {
        let data = run.join("engines/proton/compatdata");
        let mut env = wine_env(&data.join("pfx"));
        env.retain(|(k, _)| k != "WINEPREFIX");
        env.push(("STEAM_COMPAT_DATA_PATH".into(), data.display().to_string()));
        env.push(("STEAM_COMPAT_CLIENT_INSTALL_PATH".into(), run.join("engines/proton/client").display().to_string()));
        Engine {
            kind: Kind::Proton,
            program: script,
            system32: PathBuf::new(),
            prefix: data,
            env,
            pin: None,
            reference: String::new(),
            build: String::new(),
            wayland: None,
            windows: false,
        }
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
            // `run` goes through Proton's steam.exe, which needs a running
            // Steam client; `runinprefix` starts the program with Proton's
            // Wine, prefix and environment directly (D101).
            Kind::Proton => {
                cmd.arg("runinprefix");
            }
        }
        cmd.arg(exe).current_dir(work).envs(self.env.iter().map(|(k, v)| (k, v)));
        let name = exe.file_name().and_then(|n| n.to_str()).unwrap_or_default();
        if self.kind != Kind::Minwine || needs_window(name) {
            cmd.env_remove("DISPLAY").env_remove("WAYLAND_DISPLAY");
            // winevulkan needs a display driver even for a device without a
            // surface (D827): a `vk-*` workload gets the run's own headless
            // compositor, by its socket's absolute path, never the user's.
            let display = name.starts_with("bench_vk_") || needs_window(name);
            if let (true, Some(socket)) = (display, &self.wayland) {
                cmd.env("WAYLAND_DISPLAY", socket);
            }
        }
        cmd
    }

    /// The `wineserver` next to a Wine engine's `wine`, else on PATH;
    /// Proton's own under `files/bin`.
    pub(crate) fn wineserver(&self) -> PathBuf {
        let dir = self.program.parent();
        let sibling = match self.kind {
            Kind::Proton => dir.map(|d| d.join("files/bin/wineserver")),
            _ => dir.map(|d| d.join("wineserver")),
        };
        sibling.filter(|p| p.is_file()).unwrap_or_else(|| PathBuf::from("wineserver"))
    }

    /// The environment of this engine's `wineserver`: Proton's prefix is
    /// `pfx` inside its data directory.
    pub(crate) fn server_env(&self) -> Vec<(String, String)> {
        let mut env = self.env.clone();
        if self.kind == Kind::Proton {
            env.push(("WINEPREFIX".into(), self.prefix.join("pfx").display().to_string()));
        }
        env
    }

    /// The display of a prefix's first launch, never the user's.
    fn boot_display(&self, cmd: &mut Command) {
        cmd.env_remove("DISPLAY").env_remove("WAYLAND_DISPLAY");
        if let (true, Some(socket)) = (self.windows, &self.wayland) {
            cmd.env("WAYLAND_DISPLAY", socket);
        }
    }

    /// Start a persistent server for the engine's prefix, so every sample
    /// sees a warm one. A server still running for the prefix is waited
    /// out first: `-p` cannot convert it.
    fn persistent_server(&self) -> Result<()> {
        let log = |name: &str| {
            std::fs::File::create(self.prefix.with_file_name(name)).map(Stdio::from).map_err(|e| e.to_string())
        };
        let env = self.server_env();
        let mut wait = Command::new(self.wineserver());
        util::run(wait.arg("-w").envs(env.iter().map(|(k, v)| (k, v))))?;
        let mut c = Command::new(self.wineserver());
        c.arg("-p").envs(env.iter().map(|(k, v)| (k, v)));
        util::run(c.stdout(log("wineserver.log")?).stderr(log("wineserver.err")?))
    }

    /// Prefix initialization and the server, outside timing. Wine gets a
    /// persistent server, so every sample sees a warm one (recorded).
    /// Returns the engine's metadata.
    fn setup(&self) -> Result<String> {
        std::fs::create_dir_all(&self.prefix).map_err(|e| e.to_string())?;
        let program = resolve_program(&self.program).map_err(|e| format!("{} unavailable: {e}", self.kind.name()))?;
        let mut text =
            format!("engine={}\nprogram={}\nsha256={}", self.kind.name(), program.display(), hash(&program)?);
        match &self.pin {
            Some(p) => text.push_str(&format!("pinned=yes {} sha512={} url={}\n", p.name, p.sha512, p.url)),
            None if self.kind == Kind::Minwine => text.push_str("pinned=this build\n"),
            None => text.push_str("pinned=no\n"),
        }
        for (k, v) in &self.env {
            text.push_str(&format!("env {k}={v}\n"));
        }
        match self.kind {
            Kind::Minwine => text.push_str("server=none (single process)\n"),
            Kind::Wine => {
                text.push_str(&self.build);
                let version = util::output(Command::new(&program).arg("--version"))
                    .map_err(|e| format!("wine unavailable: {e}"))?;
                text.push_str(&format!("version={}\n", version.trim()));
                if let Some(p) = &self.pin
                    && version.trim() != p.name
                {
                    return Err(format!("wine: --version says {:?}, pin is {}", version.trim(), p.name));
                }
                let server = self.wineserver();
                text.push_str(&format!("wineserver-sha256={}", hash(&resolve_program(&server)?)?));
                // The persistent server first: wineboot would otherwise
                // start an ordinary one.
                self.persistent_server()?;
                let log = |name: &str| {
                    std::fs::File::create(self.prefix.with_file_name(name)).map(Stdio::from).map_err(|e| e.to_string())
                };
                let mut boot = Command::new(&program);
                boot.args(["wineboot", "-i"]).envs(self.env.iter().map(|(k, v)| (k, v)));
                self.boot_display(&mut boot);
                util::run(boot.stdout(log("wineboot.log")?).stderr(log("wineboot.err")?))?;
                text.push_str("server=persistent wineserver started before wineboot and timing (warm)\n");
            }
            Kind::Proton => {
                std::fs::create_dir_all(self.prefix.parent().expect("data dir parent").join("client"))
                    .map_err(|e| e.to_string())?;
                let version = program.parent().map(|d| d.join("version")).filter(|p| p.is_file());
                let version = version.map(|p| util::read(&p)).transpose()?.unwrap_or_else(|| "unknown".into());
                text.push_str(&format!("version={}\n", version.trim()));
                if let Some(p) = &self.pin
                    && version.split_whitespace().nth(1) != Some(p.name.as_str())
                {
                    return Err(format!("proton: version file says {:?}, pin is {}", version.trim(), p.name));
                }
                // Proton creates and updates the prefix on its first
                // launch: do that untimed, then keep its server warm.
                let log = |name: &str| {
                    std::fs::File::create(self.prefix.with_file_name(name)).map(Stdio::from).map_err(|e| e.to_string())
                };
                let mut init = Command::new(&program);
                init.args(["runinprefix", "cmd", "/c", "exit"]).envs(self.env.iter().map(|(k, v)| (k, v)));
                self.boot_display(&mut init);
                util::run(init.stdout(log("proton-init.log")?).stderr(log("proton-init.err")?))?;
                self.persistent_server()?;
                text.push_str(&format!("wineserver-sha256={}", hash(&resolve_program(&self.wineserver())?)?));
                text.push_str("verb=runinprefix (no steam.exe client bridge)\n");
                text.push_str("server=persistent wineserver started after prefix creation, before timing (warm)\n");
            }
        }
        Ok(text)
    }

    fn teardown(&self) {
        if self.kind != Kind::Minwine {
            let mut c = Command::new(self.wineserver());
            let _ = c.arg("-k").envs(self.server_env().iter().map(|(k, v)| (k, v))).status();
        }
    }
}

/// One pinned engine build from `tests/bench/engines.txt` (D101).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Pin {
    pub(crate) engine: Kind,
    pub(crate) name: String,
    /// The archive's single top-level directory.
    dir: String,
    pub(crate) url: String,
    pub(crate) sha512: String,
}

impl Pin {
    fn root(&self, root: &Path) -> PathBuf {
        root.join(ENGINE_DIR).join(&self.name)
    }

    /// The fetch marker: the pin line the directory was verified against.
    fn marker(&self, root: &Path) -> PathBuf {
        root.join(ENGINE_DIR).join(format!("{}.pin", self.name))
    }

    pub(crate) fn program(&self, root: &Path) -> PathBuf {
        match self.engine {
            Kind::Proton => self.root(root).join("proton"),
            _ => self.root(root).join("bin/wine"),
        }
    }

    fn line(&self) -> String {
        format!("{} {} {} {} {}\n", self.engine.name(), self.name, self.dir, self.url, self.sha512)
    }
}

fn parse_pins(text: &str) -> Result<Vec<Pin>> {
    let name_ok = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b));
    let mut pins: Vec<Pin> = Vec::new();
    for (line, text) in util::data_lines(text) {
        let invalid = |why: &str| format!("{ENGINES}:{line}: {why}");
        let fields: Vec<_> = text.split_whitespace().collect();
        let [engine, name, dir, url, sha512] = fields.as_slice() else {
            return Err(invalid("expected engine name directory url sha512"));
        };
        let engine = Kind::parse(engine)?;
        if engine == Kind::Minwine {
            return Err(invalid("minwine is this build, not a pinned engine"));
        }
        if !name_ok(name) || !name_ok(dir) || name.starts_with('.') || dir.starts_with('.') {
            return Err(invalid("bad name or directory"));
        }
        if !url.starts_with("https://") || url.contains(char::is_whitespace) {
            return Err(invalid("the URL must be https"));
        }
        if sha512.len() != 128 || !sha512.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)) {
            return Err(invalid("expected a lower-case hex SHA-512"));
        }
        if pins.iter().any(|p| p.engine == engine || p.name == *name) {
            return Err(invalid("one pin per engine and name"));
        }
        let (name, dir, url, sha512) = (name.to_string(), dir.to_string(), url.to_string(), sha512.to_string());
        pins.push(Pin { engine, name, dir, url, sha512 });
    }
    Ok(pins)
}

pub(crate) fn pins(root: &Path) -> Result<Vec<Pin>> {
    parse_pins(&util::read(&root.join(ENGINES))?)
}

/// An unpacked engine's own identity check: Proton's `version` file names
/// the release (`<build> GE-Proton11-7`); Wine's `bin/wine --version`
/// prints the pin name (`wine-11.20`) and `bin/wineserver` is beside it.
fn check_unpacked(pin: &Pin, dir: &Path) -> Result<()> {
    let (version, ok) = match pin.engine {
        Kind::Proton => {
            let version = util::read(&dir.join("version"))?;
            let ok = version.split_whitespace().nth(1) == Some(pin.name.as_str()) && dir.join("proton").is_file();
            (version, ok)
        }
        _ => {
            let version = util::output(Command::new(dir.join("bin/wine")).arg("--version"))?;
            let ok = version.trim() == pin.name && dir.join("bin/wineserver").is_file();
            (version, ok)
        }
    };
    if !ok {
        return Err(format!("{}: unpacked archive is not {} (version {:?})", dir.display(), pin.name, version.trim()));
    }
    Ok(())
}

/// `cargo xtask bench-engines`: download every pinned engine, verify the
/// archive's SHA-512 and the unpacked engine's identity, and unpack it to
/// `target/bench/engines/<name>/`. A directory already verified against
/// the same pin line is kept. Work happens in a fresh directory that is
/// renamed into place only when complete.
pub fn fetch_engines(root: &Path) -> Result<()> {
    for pin in pins(root)? {
        let dest = pin.root(root);
        if dest.is_dir() && util::read(&pin.marker(root)).ok().as_deref() == Some(pin.line().as_str()) {
            check_unpacked(&pin, &dest)?;
            println!("{}: already fetched and verified ({})", pin.name, dest.display());
            continue;
        }
        let tmp = root.join(ENGINE_DIR).join(format!(".fetch-{}-{}", pin.name, std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(tmp.join("extract")).map_err(|e| e.to_string())?;
        // tar detects the compression (gzip, xz) itself.
        let archive = tmp.join("archive");
        println!("{}: downloading {}", pin.name, pin.url);
        util::run(Command::new("curl").args(["-fsSL", "--retry", "3", "-o"]).arg(&archive).arg(&pin.url))?;
        let sum = util::output(Command::new("sha512sum").arg(&archive))?;
        if sum.split_whitespace().next() != Some(pin.sha512.as_str()) {
            return Err(format!("{}: SHA-512 mismatch (got {}); kept in {}", pin.name, sum.trim(), tmp.display()));
        }
        let extract = tmp.join("extract");
        util::run(Command::new("tar").arg("-xf").arg(&archive).args(["--no-same-owner", "-C"]).arg(&extract))?;
        let top: Vec<String> = std::fs::read_dir(&extract)
            .map_err(|e| e.to_string())?
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        if top != [pin.dir.clone()] {
            return Err(format!("{}: expected one top-level directory {}, found {top:?}", pin.name, pin.dir));
        }
        check_unpacked(&pin, &extract.join(&pin.dir))?;
        let _ = std::fs::remove_file(pin.marker(root));
        if dest.exists() {
            std::fs::remove_dir_all(&dest).map_err(|e| format!("{}: {e}", dest.display()))?;
        }
        std::fs::rename(extract.join(&pin.dir), &dest).map_err(|e| e.to_string())?;
        util::write(&pin.marker(root), &pin.line())?;
        std::fs::remove_dir_all(&tmp).map_err(|e| e.to_string())?;
        println!("{}: verified and unpacked to {}", pin.name, dest.display());
    }
    Ok(())
}

/// The files a published run must have; launch logs stay local.
const PUBLISHED: [&str; 4] = ["metadata.txt", "samples.tsv", "summary.tsv", "report.md"];

/// A finished run's commit, host and id, from its place under
/// `target/bench/`. Runs of a dirty tree are refused: a result must belong
/// to a commit.
fn run_identity(root: &Path, run: &Path) -> Result<(String, String, String)> {
    let base = std::fs::canonicalize(root.join("target/bench")).map_err(|e| e.to_string())?;
    let run = std::fs::canonicalize(run).map_err(|e| format!("{}: {e}", run.display()))?;
    let rel = run.strip_prefix(&base).map_err(|_| format!("{}: not a run under target/bench/", run.display()))?;
    let parts: Vec<String> = rel.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect();
    let [sha, host, id] = parts.as_slice() else {
        return Err(format!("{}: expected target/bench/<commit>/<host>/<run>/", run.display()));
    };
    if sha.ends_with("-dirty") {
        return Err(format!("{}: a run of a dirty tree cannot be published; commit and rerun", run.display()));
    }
    if sha.len() != 12 || !sha.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(format!("{}: {sha:?} is not a commit", run.display()));
    }
    for f in PUBLISHED {
        if !run.join(f).is_file() {
            return Err(format!("{}: no {f}; only complete runs are published", run.display()));
        }
    }
    Ok((sha.clone(), host.clone(), id.clone()))
}

/// The newest run of the current commit on this host.
fn newest_run(root: &Path) -> Result<PathBuf> {
    let rev = short_revision(root)?;
    let dir = root.join("target/bench").join(&rev).join(host_name()?);
    let mut runs: Vec<PathBuf> = std::fs::read_dir(&dir)
        .map_err(|_| format!("no benchmark runs for {rev} in {}", dir.display()))?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.join("summary.tsv").is_file())
        .collect();
    runs.sort();
    runs.pop().ok_or_else(|| format!("no complete benchmark run in {}", dir.display()))
}

/// The `bench-results` worktree, creating the orphan branch on first use.
fn results_worktree(root: &Path) -> Result<PathBuf> {
    let wt = root.join(RESULTS_WORKTREE);
    if wt.join(".git").exists() {
        let branch = util::output(Command::new("git").current_dir(&wt).args(["rev-parse", "--abbrev-ref", "HEAD"]))?;
        if branch.trim() != RESULTS_BRANCH {
            return Err(format!("{} is on {:?}, not {RESULTS_BRANCH}", wt.display(), branch.trim()));
        }
        return Ok(wt);
    }
    let exists = Command::new("git")
        .current_dir(root)
        .args(["rev-parse", "--verify", "--quiet", &format!("refs/heads/{RESULTS_BRANCH}")])
        .stdout(Stdio::null())
        .status()
        .map_err(|e| e.to_string())?
        .success();
    let mut add = Command::new("git");
    add.current_dir(root).args(["worktree", "add", "--quiet"]);
    if exists {
        util::run(add.arg(&wt).arg(RESULTS_BRANCH))?;
    } else {
        util::run(add.args(["--orphan", "-b", RESULTS_BRANCH]).arg(&wt))?;
        util::write(
            &wt.join("README.md"),
            "# minwine benchmark results\n\nThe durable per-commit store of `cargo xtask bench` (D101). Each run is\n\
             `results/<commit>/<host>/<run>/` with `metadata.txt`, `samples.tsv`,\n\
             `summary.tsv` and `report.md`, added by `cargo xtask bench-publish` from a\n\
             clean checkout; `index.tsv` lists them. Launch logs stay with the run.\n",
        )?;
        util::write(&wt.join("index.tsv"), "# schema=1 commit host run engines\n")?;
    }
    Ok(wt)
}

/// `cargo xtask bench-publish [RUN]`: add a complete run of a clean commit
/// (default: the newest run of HEAD on this host) to the `bench-results`
/// branch and commit it there. Nothing is pushed.
pub fn publish(root: &Path, run: Option<PathBuf>) -> Result<()> {
    let run = match run {
        Some(r) => r,
        None => newest_run(root)?,
    };
    let (sha, host, id) = run_identity(root, &run)?;
    let wt = results_worktree(root)?;
    let dest = wt.join("results").join(&sha).join(&host).join(&id);
    if dest.exists() {
        return Err(format!("{sha}/{host}/{id} is already published"));
    }
    std::fs::create_dir_all(&dest).map_err(|e| e.to_string())?;
    for f in PUBLISHED.iter().chain(&["final-conditions.txt"]) {
        if run.join(f).is_file() {
            std::fs::copy(run.join(f), dest.join(f)).map_err(|e| e.to_string())?;
        }
    }
    let meta = util::read(&run.join("metadata.txt"))?;
    let mut engines = Vec::new();
    let mut current = None;
    for line in meta.lines() {
        if let Some(e) = line.strip_prefix("engine=") {
            current = Some(e.to_string());
        } else if let Some(p) = line.strip_prefix("pinned=")
            && let Some(e) = current.take()
        {
            let label = match p.strip_prefix("yes ") {
                Some(rest) => rest.split_whitespace().next().unwrap_or("yes").to_string(),
                None => p.replace(' ', "-"),
            };
            engines.push(format!("{e}:{label}"));
        }
    }
    let index = wt.join("index.tsv");
    let mut text = util::read(&index)?;
    text.push_str(&format!("{sha} {host} {id} {}\n", engines.join(",")));
    util::write(&index, &text)?;
    util::run(Command::new("git").current_dir(&wt).args(["add", "-A"]))?;
    util::run(
        Command::new("git")
            .current_dir(&wt)
            .args(["commit", "--quiet", "-m"])
            .arg(format!("Add benchmark run {sha} {host} {id}")),
    )?;
    println!(
        "published {sha}/{host}/{id} to {RESULTS_BRANCH} ({}); push it with `git push origin {RESULTS_BRANCH}`",
        wt.display()
    );
    Ok(())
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

pub(crate) fn quantile(sorted: &[f64], q: f64) -> f64 {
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

/// Tracked changes only: untracked files (notes, scratch) are not part of
/// the commit and do not make a run dirty.
const STATUS: [&str; 4] = ["git", "status", "--porcelain=v1", "--untracked-files=no"];

fn short_revision(root: &Path) -> Result<String> {
    let sha = util::output(Command::new("git").args(["rev-parse", "--short=12", "HEAD"]).current_dir(root))?;
    let dirty = !util::output(Command::new(STATUS[0]).args(&STATUS[1..]).current_dir(root))?.is_empty();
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
    // D821: the set just built is the release one its marker names.
    guest::require_release(&root.join(guest::SYSTEM32), "bench")?;
    guest::build_progs(root, &[])?;
    let run = create_run_dir(&root.join("target/bench").join(short_revision(root)?).join(host_name()?))?;
    let pins = pins(root)?;
    // Proton is the pinned build unless another program is given; a given
    // program counts as pinned only if it is the pinned one. Wine is the
    // installed build (D102) unless another program is given.
    let program = |kind: Kind, given: &Option<String>, var: &str| -> Result<(PathBuf, Option<Pin>)> {
        let pin = pins.iter().find(|p| p.engine == kind).cloned();
        let pinned = pin.as_ref().map(|p| p.program(root)).filter(|p| p.is_file());
        let given = given.clone().or_else(|| std::env::var(var).ok()).map(PathBuf::from);
        let program = given.or(pinned.clone()).ok_or_else(|| {
            format!("{} needs the pinned engine (`cargo xtask bench-engines`), --{0} PATH or ${var}", kind.name())
        })?;
        let same = |a: &Path, b: &Path| std::fs::canonicalize(a).ok() == std::fs::canonicalize(b).ok();
        let pin = pin.filter(|_| pinned.as_deref().is_some_and(|p| same(p, &program)));
        Ok((program, pin))
    };
    let engines: Vec<Engine> = kinds
        .iter()
        .map(|k| -> Result<Engine> {
            Ok(match k {
                Kind::Minwine => Engine::minwine(root, &minwine, &run),
                Kind::Wine => {
                    let program = opts.wine.clone().or_else(|| std::env::var("WINE").ok());
                    let program = program.map_or_else(|| PathBuf::from("wine"), PathBuf::from);
                    let (reference, build) = wine_build(&program)?;
                    Engine { reference, build, ..Engine::wine(program, &run) }
                }
                Kind::Proton => {
                    let (script, pin) = program(Kind::Proton, &opts.proton, "PROTON")?;
                    let reference = match &pin {
                        Some(p) => format!("pinned to {}", p.name),
                        None => "**not pinned**".to_string(),
                    };
                    Engine { pin, reference, ..Engine::proton(script, &run) }
                }
            })
        })
        .collect::<Result<_>>()?;
    println!("benchmark run: {}", run.display());
    // D827: winevulkan needs a display even for a device without a
    // surface; the run owns a headless sway for the `vk-*` workloads. The
    // `gl-*` ones need its real window for every engine: full HD, and
    // composed on the graphics card, which takes the drivers' own buffers.
    let vk = workloads.iter().any(|w| w.exe.starts_with("bench_vk_")) && kinds.iter().any(|&k| k != Kind::Minwine);
    let gl = workloads.iter().any(|w| needs_window(&w.exe));
    let options = if gl {
        sway::Options { renderer: "gles2".into(), size: (1920, 1080), floating: true, ..Default::default() }
    } else {
        sway::Options::default()
    };
    let sway = if vk || gl { Some(Compositor::start(&run, &options)?) } else { None };
    let engines: Vec<Engine> = engines
        .into_iter()
        .map(|e| Engine { wayland: sway.as_ref().and_then(Compositor::socket), windows: gl, ..e })
        .collect();
    let mut meta = metadata(root, &minwine, "comparison")?;
    meta.push_str(&format!(
        "warmups={warmups}\nsamples={samples}\norder=rotating per round\ntimeout={TIMEOUT:?}\nfirst-timeout={FIRST_TIMEOUT:?}\n"
    ));
    if gl {
        // wlroots reads it; Wine's OpenGL draws on the compositor's card.
        let node = std::env::var("WLR_RENDER_DRM_DEVICE").unwrap_or_else(|_| "wlroots' choice".into());
        meta.push_str(&format!("compositor={} {:?} render-node={node}\n", options.renderer, options.size));
    }
    for w in &workloads {
        let exe = root.join("target/guest-progs").join(&w.exe);
        common_binary(&exe, w)?;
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
        for w in workloads.iter().filter(|w| needs_window(&w.exe)) {
            for e in &engines {
                meta.push_str(&renderer(&run.join("work").join(e.kind.name()).join(&w.id), e.kind.name(), &w.id)?);
            }
        }
        util::write(&run.join("metadata.txt"), &meta)?;
        util::write(&run.join("samples.tsv"), &samples_tsv(&records))?;
        let s = summaries(&records, samples as usize)?;
        util::write(&run.join("summary.tsv"), &summary_tsv(&s))?;
        let references: Vec<String> = engines
            .iter()
            .filter(|e| e.kind != Kind::Minwine)
            .map(|e| format!("{} {}", e.kind.name(), e.reference))
            .collect();
        let header = format!(
            "Revision {}, host {}, {warmups} warmups and {samples} samples per engine and workload. \
             Engines: {} (D101, D102; see metadata.txt). ns-per-op comes from the guest's own QPC-timed \
             batch, including validation and loop overhead; entry-ms is launch to the CRT-less entry \
             point's first output, lifetime-ms launch to exit, both host-measured. Wine and Proton \
             run with a warm persistent wineserver; Proton through `proton runinprefix`.",
            short_revision(root)?,
            host_name()?,
            if references.is_empty() { "minwine only".to_string() } else { references.join(", ") }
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
    fn validates_checked_in_manifest_and_unready_work() {
        let workloads = load(&util::root()).unwrap();
        assert_eq!(workloads.iter().filter(|w| w.state == State::Ready).count(), 81);
        assert!(workloads.iter().any(|w| w.id == "heap-contention"
            && w.state == State::Ready
            && w.exe == "bench_heap_contention.exe"
            && w.operations == 800000));
        assert!(workloads.iter().any(|w| w.id == "printf"
            && w.state == State::Ready
            && w.timing == Some(Timing::Guest)
            && w.exe == "bench_printf.exe"
            && w.operations == 100000));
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
        assert_eq!(args(&p), ["runinprefix", "/p/bench.exe"], "no steam.exe bridge (D101)");
        assert_eq!(env(&p, "STEAM_COMPAT_DATA_PATH").as_deref(), Some("/run/engines/proton/compatdata"));
        assert_eq!(env(&p, "STEAM_COMPAT_CLIENT_INSTALL_PATH").as_deref(), Some("/run/engines/proton/client"));
        assert_eq!(env(&p, "WINEPREFIX"), None, "Proton chooses its prefix inside the data path");
        // A shown window: the run's compositor for every engine, or no display.
        let gl = Path::new("/p/bench_gl_draws.exe");
        for wayland in [None, Some(PathBuf::from("/tmp/run/wayland-1"))] {
            let want = wayland.as_ref().map(|p| p.display().to_string());
            for e in [
                Engine::minwine(Path::new("/root"), Path::new("/cli"), run),
                Engine::wine("/opt/wine/bin/wine".into(), run),
            ] {
                let c = Engine { wayland: wayland.clone(), ..e }.command(gl, work);
                assert_eq!(env(&c, "WAYLAND_DISPLAY"), want);
                assert!(c.get_envs().any(|(n, v)| n == "DISPLAY" && v.is_none()), "never the user's");
            }
        }
        assert_eq!(Engine::wine("/opt/wine/bin/wine".into(), run).wineserver(), PathBuf::from("wineserver"));
        assert!(Kind::parse("ring").is_err());
    }

    #[test]
    fn proton_servers_use_the_prefix_inside_the_data_path() {
        let e = Engine::proton("/opt/proton/proton".into(), Path::new("/run"));
        assert_eq!(e.wineserver(), PathBuf::from("wineserver"), "falls back to PATH when files/bin is absent");
        let env = e.server_env();
        assert!(env.iter().any(|(k, v)| k == "WINEPREFIX" && v == "/run/engines/proton/compatdata/pfx"), "{env:?}");
        let w = Engine::wine("/opt/wine/bin/wine".into(), Path::new("/run"));
        assert_eq!(w.server_env(), w.env, "Wine's environment already names its prefix");
    }

    const SHA: &str = "7db87e9787e20c35cbdac26018431d5794626b626e4067b050684e45a88cc2ca229d7d263519eafb2e168cde5bef57611065d159d3685aaec152ccb9abe3073f";

    #[test]
    fn parses_the_checked_in_pins_and_refuses_bad_ones() {
        let pins = pins(&util::root()).unwrap();
        assert_eq!(pins.len(), 1, "Wine is the installed build, not a pin (D102)");
        assert_eq!(
            (pins[0].engine, pins[0].name.as_str(), pins[0].dir.as_str()),
            (Kind::Proton, "GE-Proton11-7", "GE-Proton11-7-x86_64")
        );
        assert_eq!(pins[0].program(Path::new("/r")), PathBuf::from("/r/target/bench/engines/GE-Proton11-7/proton"));
        let ok = format!("proton GE-Proton11-7 GE-Proton11-7-x86_64 https://example.org/a.tar.gz {SHA}");
        assert_eq!(parse_pins(&ok).unwrap()[0].line(), format!("{ok}\n"));
        for bad in [
            format!("minwine x x https://e/a {SHA}"),
            format!("ring x x https://e/a {SHA}"),
            format!("proton x x http://e/a {SHA}"),
            format!("proton ../x x https://e/a {SHA}"),
            format!("proton .x x https://e/a {SHA}"),
            format!("proton x x/y https://e/a {SHA}"),
            "proton x x https://e/a abc".to_string(),
            format!("proton x x https://e/a {}", SHA.to_uppercase()),
            format!("proton x x https://e/a {SHA} extra"),
            format!("{ok}\nproton y y https://e/b {SHA}"),
        ] {
            assert!(parse_pins(&bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn unpacked_proton_must_name_its_pin() {
        let base = scratch("unpacked");
        let pin = parse_pins(&format!("proton GE-Proton11-7 d https://e/a {SHA}")).unwrap().remove(0);
        assert!(check_unpacked(&pin, &base).is_err(), "no version file");
        std::fs::write(base.join("version"), "1789520217 GE-Proton11-7\n").unwrap();
        assert!(check_unpacked(&pin, &base).is_err(), "no proton script");
        std::fs::write(base.join("proton"), "").unwrap();
        assert!(check_unpacked(&pin, &base).is_ok());
        std::fs::write(base.join("version"), "1789520217 GE-Proton11-6\n").unwrap();
        assert!(check_unpacked(&pin, &base).is_err(), "another release");
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn unpacked_wine_must_report_its_pin() {
        use std::os::unix::fs::PermissionsExt;
        let base = scratch("unpacked-wine");
        let pin = parse_pins(&format!("wine wine-11.20 d https://e/a {SHA}")).unwrap().remove(0);
        assert!(check_unpacked(&pin, &base).is_err(), "no bin/wine");
        std::fs::create_dir(base.join("bin")).unwrap();
        let wine = |version: &str| {
            std::fs::write(base.join("bin/wine"), format!("#!/bin/sh\necho {version}\n")).unwrap();
            std::fs::set_permissions(base.join("bin/wine"), std::fs::Permissions::from_mode(0o755)).unwrap();
            // A concurrent test's fork can briefly hold the new file open
            // for writing (ETXTBSY): wait until it executes.
            for _ in 0..100 {
                if Command::new(base.join("bin/wine")).output().is_ok() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
        };
        wine("wine-11.20");
        assert!(check_unpacked(&pin, &base).is_err(), "no wineserver");
        std::fs::write(base.join("bin/wineserver"), "").unwrap();
        assert!(check_unpacked(&pin, &base).is_ok());
        wine("wine-11.19");
        assert!(check_unpacked(&pin, &base).is_err(), "another release");
        std::fs::remove_dir_all(base).unwrap();
    }

    fn git(dir: &Path, args: &[&str]) -> String {
        util::output(Command::new("git").current_dir(dir).args(args)).unwrap()
    }

    /// A scratch repository with one commit and a complete run of it.
    fn repo_with_run(name: &str) -> (PathBuf, PathBuf, String) {
        let root = scratch(name);
        git(&root, &["init", "--quiet", "-b", "master"]);
        git(&root, &["config", "user.email", "bench@example.org"]);
        git(&root, &["config", "user.name", "bench test"]);
        std::fs::write(root.join(".gitignore"), "target/\n").unwrap();
        git(&root, &["add", "."]);
        git(&root, &["commit", "--quiet", "-m", "base"]);
        let sha = short_revision(&root).unwrap();
        let run = root.join("target/bench").join(&sha).join(host_name().unwrap()).join("100-1");
        std::fs::create_dir_all(run.join("launches/x")).unwrap();
        let meta = "schema=2\nengine=minwine\nprogram=/m\nsha256=1\npinned=this build\n\
                    engine=wine\nprogram=/w\nsha256=2\npinned=no\nengine=proton\nprogram=/p\nsha256=3\n\
                    pinned=yes GE-Proton11-7 sha512=x url=y\n";
        for (f, text) in [("metadata.txt", meta), ("samples.tsv", "s\n"), ("summary.tsv", "t\n"), ("report.md", "r\n")]
        {
            std::fs::write(run.join(f), text).unwrap();
        }
        std::fs::write(run.join("launches/x/stdout"), "log\n").unwrap();
        (root, run, sha)
    }

    #[test]
    fn run_identity_needs_a_clean_complete_run_under_target_bench() {
        let (root, run, sha) = repo_with_run("identity");
        let (s, _, id) = run_identity(&root, &run).unwrap();
        assert_eq!((s.as_str(), id.as_str()), (sha.as_str(), "100-1"));
        std::fs::write(root.join("notes.md"), "untracked\n").unwrap();
        assert_eq!(short_revision(&root).unwrap(), sha, "an untracked file is not a change");
        std::fs::write(root.join(".gitignore"), "target/\nother/\n").unwrap();
        assert_eq!(short_revision(&root).unwrap(), format!("{sha}-dirty"), "a tracked change is");
        git(&root, &["checkout", "--quiet", ".gitignore"]);
        assert_eq!(newest_run(&root).unwrap(), run);
        let dirty = root.join("target/bench").join(format!("{sha}-dirty/h/1"));
        std::fs::create_dir_all(&dirty).unwrap();
        for f in PUBLISHED {
            std::fs::write(dirty.join(f), "x").unwrap();
        }
        assert!(run_identity(&root, &dirty).unwrap_err().contains("dirty"));
        std::fs::remove_file(run.join("summary.tsv")).unwrap();
        assert!(run_identity(&root, &run).unwrap_err().contains("summary.tsv"));
        assert!(run_identity(&root, &root).is_err(), "not a run directory");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn publishing_commits_the_run_to_an_orphan_branch() {
        let (root, run, sha) = repo_with_run("publish");
        publish(&root, None).unwrap();
        let wt = root.join(RESULTS_WORKTREE);
        let files = git(&wt, &["ls-files"]);
        let host = host_name().unwrap();
        for f in PUBLISHED {
            assert!(files.contains(&format!("results/{sha}/{host}/100-1/{f}")), "{files}");
        }
        assert!(!files.contains("launches"), "launch logs stay local");
        assert!(files.contains("README.md") && files.contains("index.tsv"));
        let index = std::fs::read_to_string(wt.join("index.tsv")).unwrap();
        assert!(
            index.ends_with(&format!("{sha} {host} 100-1 minwine:this-build,wine:no,proton:GE-Proton11-7\n")),
            "{index}"
        );
        assert_eq!(git(&wt, &["rev-list", "--count", "HEAD"]).trim(), "1", "an orphan branch: no source history");
        assert_eq!(git(&root, &["rev-parse", "--abbrev-ref", "HEAD"]).trim(), "master", "the checkout is untouched");
        assert!(publish(&root, Some(run.clone())).unwrap_err().contains("already published"));
        // A second run reuses the worktree and the branch.
        let second = run.with_file_name("200-1");
        std::fs::create_dir_all(&second).unwrap();
        for f in PUBLISHED {
            std::fs::copy(run.join(f), second.join(f)).unwrap();
        }
        publish(&root, Some(second)).unwrap();
        assert_eq!(git(&wt, &["rev-list", "--count", "HEAD"]).trim(), "2");
        git(&root, &["worktree", "remove", "--force", wt.to_str().unwrap()]);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn refuses_private_imports_and_noncommon_dlls() {
        let none = Extra { crt: false, advapi: false, user: false, gdi: false };
        let crt_only = Extra { crt: true, advapi: false, user: false, gdi: false };
        for crt in [none, crt_only, Extra::of("registry-query"), Extra::of("send-message-process")] {
            assert!(common_import("NTDLL.DLL", "NtQueryInformationProcess", crt));
            assert!(!common_import("ntdll.dll", "MinwineLog", crt));
            assert!(!common_import("kernel32.dll", "minwinePrivate", crt));
            assert!(!common_import("private.dll", "Query", crt));
            assert!(!common_import("ntdll.dll", "", crt));
            assert!(!common_import("msvcrt.dll", "fprintf", crt));
        }
        for dll in ["UCRTBASE.DLL", "api-ms-win-crt-stdio-l1-1-0.dll"] {
            assert!(common_import(dll, "fprintf", crt_only));
            assert!(!common_import(dll, "fprintf", none));
            assert!(!common_import(dll, "MinwinePrivate", crt_only));
            assert!(!common_import(dll, "", crt_only));
        }
        assert!(common_import("ADVAPI32.dll", "RegOpenKeyExW", Extra::of("registry-hkcr")));
        assert!(!common_import("advapi32.dll", "RegOpenKeyExW", Extra::of("printf")));
        assert!(!common_import("advapi32.dll", "MinwineQueryKeySecurity", Extra::of("registry-query")));
        for id in WINDOW_MESSAGE_WORKLOADS {
            assert!(common_import("USER32.dll", "SendMessageW", Extra::of(id)));
            assert!(!common_import("user32.dll", "MinwineWindowPrivate", Extra::of(id)));
            assert!(!common_import("advapi32.dll", "RegOpenKeyExW", Extra::of(id)));
        }
        assert!(!common_import("user32.dll", "SendMessageW", Extra::of("create-process")));
        assert!(!common_import("user32.dll", "SendMessageW", Extra::of("registry-query")));
        for id in ["gdi-bitblt", "gdi-stretchdib-8bpp"] {
            assert!(common_import("GDI32.dll", "BitBlt", Extra::of(id)));
            assert!(!common_import("gdi32.dll", "MinwineGdiPrivate", Extra::of(id)));
            assert!(!common_import("user32.dll", "GetDC", Extra::of(id)));
        }
        assert!(!common_import("gdi32.dll", "BitBlt", Extra::of("post-message")));
        for (dll, name) in [("user32.dll", "GetDC"), ("gdi32.dll", "SwapBuffers")] {
            assert!(common_import(dll, name, Extra::of("gl-draws")));
        }
        assert!(!common_import("opengl32.dll", "glClear", Extra::of("gl-draws")), "found at run time");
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
        let held = run("held", "sleep 8 & echo $! >&2; echo started", TIMEOUT).unwrap_err();
        assert!(held.contains("stdout stayed open"), "{held}");
        // Kill the descendant by its PID (on stderr), so the test leaves nothing behind.
        let pid = std::fs::read_to_string(base.join("held/stderr")).unwrap();
        let _ = Command::new("kill").args(["-9", pid.trim()]).status();
        std::fs::remove_dir_all(base).unwrap();
    }
}
