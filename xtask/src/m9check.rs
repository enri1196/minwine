//! `cargo xtask m9-check --profile <name> [options] [case...]`: run the M9
//! cases under one host profile and write versioned, machine-readable
//! evidence (M9 Task 05; `docs/m9-validation-matrix.md` §3.1).
//!
//! - A case declares its profiles in `case.txt` (`profiles`,
//!   `release-profiles`, `windows-evidence`; see `oracle`). Without names,
//!   the M9 cases (`since = M9`) that declare the profile are taken; a named
//!   case must declare it. `unit-mock` runs the host unit tests of
//!   [`UNIT_PACKAGES`] instead of guest programs.
//! - Each result is `pass`, `fail`, `timeout`, `error`, `skip-feature-absent`
//!   or `not-run`. Feature absence is never a failure and never a pass: a
//!   result that a release needs (`release-profiles`) and that did not pass
//!   makes the verdict `incomplete`, and the command fails.
//! - `nested-wayland` runs cases only under a nested compositor this command
//!   starts in a directory it owns (cosmic-comp, D238). Its nested operation
//!   is not verified on the development host, so it starts only with
//!   `--start-compositor`; otherwise the profile is absent. No input is sent.
//!   A case's `capture` lines grab that compositor's output with `grim`
//!   while the program runs, and `--reference <dir>` (an earlier run's
//!   `cases` folder) compares each grab with the same one of that run
//!   (D1031). Nothing is captured from any other display.
//! - `physical-desktop` runs only with `--allow-physical-desktop`, in the
//!   session the command was started from; it never injects input.
//! - `audio-loopback` starts its own PipeWire and WirePlumber, never the
//!   user's session (`loopback`, D470, D476): it is absent only when the
//!   tools are missing, and an instance that does not come up is an
//!   `error`. Inside it run the analyser's self-test, the real-PipeWire tests of
//!   `sys` and `platform`, then the guest cases, each with the recorder and
//!   injector its `case.txt` declares and the capture analysed (`tone`).
//! - `physical-audio` joins the user's PipeWire session as a client only
//!   with `--allow-physical-audio`, `--sink` and `--source`, with the user
//!   present (`physical`, D529): a read-only preflight, a reference through
//!   the loopback cable, each case recorded from the analog input and
//!   judged against the reference's gains, and WirePlumber's state hashed
//!   before and after. `--rehearse` runs the same inside an owned instance.
//! - `native-windows` never executes here. It replays a recorded native run
//!   (`windows-evidence`, or `--evidence <dir>` for one case): the files are
//!   checked against `SHA256SUMS`, the OS build in the observation against
//!   the build capture, and the outputs against the case's expectations. The
//!   observation is `observation-<case>.txt` when the folder has one (a run
//!   of several claimed cases), else `observation.txt`.
//! - The case runs go through `conformance`'s runner: lossless argv, staged
//!   and hash-checked programs, fixtures, file-effect comparison, bounded
//!   time and process-group cleanup by exact PID.
//!
//! Output, replaced on each run: `target/m9/task-05/check/<profile>/`
//! with `results.json` (deterministic: no times, PIDs or absolute paths),
//! `environment.json`, `commands.jsonl`, `logs/` and `cases/<case>/`.

use std::collections::BTreeMap;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use crate::conformance::{self, Ended, Exec};
use crate::corpus;
use crate::loopback::{self, CaseAudio, Instance};
use crate::oracle::{self, Case};
use crate::physical::{self, Session};
use crate::tone;
use crate::util::{self, Result};

/// Schema of `results.json`.
pub const RESULT_SCHEMA: &str = "minwine-m9-results/1";
/// Schema of `environment.json`.
pub const ENVIRONMENT_SCHEMA: &str = "minwine-m9-environment/1";
/// Schema line of a native Windows `observation.txt`.
pub const OBSERVATION_SCHEMA: &str = "minwine-m9-observation/1";
/// Where `m9-check` writes, one directory per profile.
pub const OUT_DIR: &str = "target/m9/task-05/check";
/// The host test packages the `unit-mock` profile runs.
pub const UNIT_PACKAGES: [&str; 4] = ["xtask", "nt-layer", "platform", "registry"];
/// The bound on one `unit-mock` package run.
const UNIT_TIMEOUT: Duration = Duration::from_secs(1800);
/// The bound on one real-PipeWire host test run of `audio-loopback`.
const HOST_TEST_TIMEOUT: Duration = Duration::from_secs(600);
/// The real-PipeWire host tests `audio-loopback` runs inside its instance (D470).
pub const LOOPBACK_HOST_TESTS: [&str; 2] = ["sys", "platform"];
/// How long a nested compositor may take to create its socket.
pub(crate) const COMPOSITOR_START: Duration = Duration::from_secs(15);
/// Host variables that would reach the user's display or session bus.
pub(crate) const DISPLAY_VARS: [&str; 4] = ["WAYLAND_DISPLAY", "WAYLAND_SOCKET", "DISPLAY", "DBUS_SESSION_BUS_ADDRESS"];

/// An M9 host profile (`docs/m9-validation-matrix.md` §3.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Profile {
    UnitMock,
    NoDisplay,
    NestedWayland,
    PhysicalDesktop,
    Controller,
    AudioLoopback,
    PhysicalAudio,
    NativeWindows,
}

impl Profile {
    pub const ALL: [Profile; 8] = [
        Self::UnitMock,
        Self::NoDisplay,
        Self::NestedWayland,
        Self::PhysicalDesktop,
        Self::Controller,
        Self::AudioLoopback,
        Self::PhysicalAudio,
        Self::NativeWindows,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::UnitMock => "unit-mock",
            Self::NoDisplay => "no-display",
            Self::NestedWayland => "nested-wayland",
            Self::PhysicalDesktop => "physical-desktop",
            Self::Controller => "controller",
            Self::AudioLoopback => "audio-loopback",
            Self::PhysicalAudio => "physical-audio",
            Self::NativeWindows => "native-windows",
        }
    }

    pub fn parse(s: &str) -> Result<Self> {
        Self::ALL
            .into_iter()
            .find(|p| p.name() == s)
            .ok_or_else(|| format!("unknown profile {s:?}; one of {}", Self::ALL.map(Self::name).join(", ")))
    }

    /// The host capabilities the profile needs, by name.
    pub fn capabilities(self) -> &'static [&'static str] {
        match self {
            Self::UnitMock => &["host-build"],
            Self::NoDisplay => &["host-build", "display-variables-removed"],
            Self::NestedWayland => &["owned-nested-compositor", "wayland-xdg-shell"],
            Self::PhysicalDesktop => &["user-session", "wayland-xdg-shell", "user-consent"],
            Self::Controller => &["sdl-visible-gamepad"],
            Self::AudioLoopback => &["owned-audio-sink", "pipewire"],
            Self::PhysicalAudio => &["user-pipewire-session", "loopback-cable", "user-consent"],
            Self::NativeWindows => &["windows-host-or-recorded-run"],
        }
    }

    /// The result for a case when the profile cannot run here: absence of a
    /// device or service, or a profile that is never run unattended.
    fn absent_status(self) -> Status {
        match self {
            Self::PhysicalDesktop | Self::PhysicalAudio | Self::NativeWindows => Status::NotRun,
            _ => Status::SkipFeatureAbsent,
        }
    }
}

/// One result.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Pass,
    Fail,
    Timeout,
    /// The harness could not evaluate the case (unreadable or inconsistent
    /// evidence, a missing program).
    Error,
    SkipFeatureAbsent,
    NotRun,
}

impl Status {
    pub const ALL: [Status; 6] =
        [Self::Pass, Self::Fail, Self::Timeout, Self::Error, Self::SkipFeatureAbsent, Self::NotRun];

    pub fn name(self) -> &'static str {
        match self {
            Self::Pass => "pass",
            Self::Fail => "fail",
            Self::Timeout => "timeout",
            Self::Error => "error",
            Self::SkipFeatureAbsent => "skip-feature-absent",
            Self::NotRun => "not-run",
        }
    }

    fn is_failure(self) -> bool {
        matches!(self, Self::Fail | Self::Timeout | Self::Error)
    }
}

/// How a result was obtained.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Execution {
    /// Run on this host by this command.
    Local,
    /// Read from a recorded native run.
    Recorded,
    /// Not executed.
    None,
}

impl Execution {
    fn name(self) -> &'static str {
        match self {
            Self::Local => "local",
            Self::Recorded => "recorded",
            Self::None => "none",
        }
    }
}

/// The outcome of one case under one profile.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outcome {
    pub case: String,
    pub status: Status,
    pub execution: Execution,
    pub release_required: bool,
    /// Differences or reasons, in a stable order.
    pub details: Vec<String>,
    /// Further fields in the order they are written (exit, hashes, evidence).
    pub fields: Vec<(String, Json)>,
}

impl Outcome {
    fn new(case: &str, status: Status, execution: Execution, release_required: bool) -> Self {
        Self { case: case.into(), status, execution, release_required, details: Vec::new(), fields: Vec::new() }
    }
}

/// The verdict over a profile's results.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    Pass,
    Fail,
    /// Nothing failed, but something a release needs did not pass, or
    /// nothing ran at all. Never a pass.
    Incomplete,
}

impl Verdict {
    pub fn name(self) -> &'static str {
        match self {
            Self::Pass => "pass",
            Self::Fail => "fail",
            Self::Incomplete => "incomplete",
        }
    }
}

pub fn verdict(outcomes: &[Outcome]) -> Verdict {
    if outcomes.iter().any(|o| o.status.is_failure()) {
        Verdict::Fail
    } else if outcomes.iter().any(|o| o.release_required && o.status != Status::Pass)
        || !outcomes.iter().any(|o| o.status == Status::Pass)
    {
        Verdict::Incomplete
    } else {
        Verdict::Pass
    }
}

/// A JSON value. Objects keep their insertion order, so a rendering is
/// deterministic.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Json {
    Null,
    Bool(bool),
    Num(i64),
    Str(String),
    Arr(Vec<Json>),
    Obj(Vec<(String, Json)>),
}

impl Json {
    pub fn str(s: impl Into<String>) -> Self {
        Self::Str(s.into())
    }

    pub(crate) fn obj(fields: &[(&str, Json)]) -> Self {
        Self::Obj(fields.iter().map(|(k, v)| (k.to_string(), v.clone())).collect())
    }

    pub(crate) fn strs<S: AsRef<str>>(items: &[S]) -> Self {
        Self::Arr(items.iter().map(|s| Self::str(s.as_ref())).collect())
    }

    /// Pretty-printed with two-space indentation and a final newline.
    pub fn render(&self) -> String {
        let mut out = String::new();
        self.write(&mut out, 0);
        out.push('\n');
        out
    }

    /// On one line, for JSON Lines files.
    pub fn render_line(&self) -> String {
        let mut out = String::new();
        self.write(&mut out, usize::MAX);
        out.push('\n');
        out
    }

    fn write(&self, out: &mut String, indent: usize) {
        let pretty = indent != usize::MAX;
        let pad = |out: &mut String, n: usize| {
            if pretty {
                out.push('\n');
                out.push_str(&"  ".repeat(n));
            }
        };
        let inner = if pretty { indent + 1 } else { indent };
        match self {
            Self::Null => out.push_str("null"),
            Self::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
            Self::Num(n) => out.push_str(&n.to_string()),
            Self::Str(s) => quote(out, s),
            Self::Arr(items) if items.is_empty() => out.push_str("[]"),
            Self::Obj(fields) if fields.is_empty() => out.push_str("{}"),
            Self::Arr(items) => {
                out.push('[');
                for (i, v) in items.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                        if !pretty {
                            out.push(' ');
                        }
                    }
                    pad(out, inner);
                    v.write(out, inner);
                }
                pad(out, indent);
                out.push(']');
            }
            Self::Obj(fields) => {
                out.push('{');
                for (i, (k, v)) in fields.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                        if !pretty {
                            out.push(' ');
                        }
                    }
                    pad(out, inner);
                    quote(out, k);
                    out.push_str(": ");
                    v.write(out, inner);
                }
                pad(out, indent);
                out.push('}');
            }
        }
    }
}

fn quote(out: &mut String, s: &str) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
}

/// Whether a profile can run here, and why.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Availability {
    Available(String),
    Absent(String),
}

/// Command-line options of `m9-check`.
#[derive(Debug, Default)]
pub struct Options {
    pub profile: Option<Profile>,
    pub start_compositor: bool,
    pub allow_physical_desktop: bool,
    /// `physical-audio` (D529): the user is present and consents.
    pub allow_physical_audio: bool,
    /// `physical-audio` inside an owned instance instead (D529 item 7).
    pub rehearse: bool,
    pub sink: Option<String>,
    pub source: Option<String>,
    pub sink_port: Option<String>,
    pub source_port: Option<String>,
    pub evidence: Option<String>,
    /// `nested-wayland`: an earlier run's `cases` folder whose captures this
    /// run's must equal (D1031).
    pub reference: Option<String>,
    pub only: Vec<String>,
}

pub fn parse_options(args: &[String]) -> Result<Options> {
    let mut o = Options::default();
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--profile" => {
                let v = it.next().ok_or("--profile needs a name")?;
                o.profile = Some(Profile::parse(v)?);
            }
            "--start-compositor" => o.start_compositor = true,
            "--allow-physical-desktop" => o.allow_physical_desktop = true,
            "--allow-physical-audio" => o.allow_physical_audio = true,
            "--rehearse" => o.rehearse = true,
            "--sink" => o.sink = Some(it.next().ok_or("--sink needs a node name")?.clone()),
            "--source" => o.source = Some(it.next().ok_or("--source needs a node name")?.clone()),
            "--sink-port" => o.sink_port = Some(it.next().ok_or("--sink-port needs a port name")?.clone()),
            "--source-port" => o.source_port = Some(it.next().ok_or("--source-port needs a port name")?.clone()),
            "--evidence" => o.evidence = Some(it.next().ok_or("--evidence needs a directory")?.clone()),
            "--reference" => o.reference = Some(it.next().ok_or("--reference needs a directory")?.clone()),
            s if s.starts_with('-') => return Err(format!("m9-check: unknown option {s}")),
            name => o.only.push(name.to_string()),
        }
    }
    if o.profile.is_none() {
        return Err(format!("m9-check: --profile is required; one of {}", Profile::ALL.map(Profile::name).join(", ")));
    }
    if o.evidence.is_some() && (o.profile != Some(Profile::NativeWindows) || o.only.len() != 1) {
        return Err("m9-check: --evidence applies to --profile native-windows with exactly one case".into());
    }
    if o.reference.is_some() && o.profile != Some(Profile::NestedWayland) {
        return Err("m9-check: --reference applies to --profile nested-wayland (D1031)".into());
    }
    let physical = o.allow_physical_audio
        || o.rehearse
        || o.sink.is_some()
        || o.source.is_some()
        || o.sink_port.is_some()
        || o.source_port.is_some();
    if physical && o.profile != Some(Profile::PhysicalAudio) {
        return Err("m9-check: --allow-physical-audio, --rehearse, --sink, --source and the port options apply to \
                    --profile physical-audio only"
            .into());
    }
    if o.rehearse && (o.allow_physical_audio || o.sink.is_some() || o.source.is_some()) {
        return Err("m9-check: --rehearse runs in an owned instance and takes no session options (D529 item 7)".into());
    }
    if o.allow_physical_audio && (o.sink.is_none() || o.source.is_none()) {
        return Err("m9-check: physical-audio needs --sink <node.name> and --source <node.name> (D529)".into());
    }
    Ok(o)
}

/// The executable `name` on `PATH`.
pub(crate) fn on_path(name: &str) -> Option<PathBuf> {
    std::env::var_os("PATH").and_then(|p| std::env::split_paths(&p).map(|d| d.join(name)).find(|c| c.is_file()))
}

/// Gamepads the kernel exposes through a joystick handler (read only).
fn joysticks() -> Vec<String> {
    let Ok(text) = std::fs::read_to_string("/proc/bus/input/devices") else { return Vec::new() };
    let mut out = Vec::new();
    for block in text.split("\n\n") {
        let name = block.lines().find_map(|l| l.strip_prefix("N: Name=")).map(|n| n.trim_matches('"').to_string());
        let js = block
            .lines()
            .filter_map(|l| l.strip_prefix("H: Handlers="))
            .any(|h| h.split_whitespace().any(|w| w.starts_with("js")));
        if let (true, Some(n)) = (js, name) {
            out.push(n);
        }
    }
    out.sort();
    out
}

/// Whether `profile` can run on this host. Reads the host only; starts
/// nothing.
pub fn probe(profile: Profile, opts: &Options) -> Availability {
    use Availability::*;
    match profile {
        Profile::UnitMock => Available("host unit tests need only the build".into()),
        Profile::NoDisplay => Available(format!("{} are removed from minwine's environment", DISPLAY_VARS.join(", "))),
        Profile::NestedWayland => {
            if on_path("cosmic-comp").is_none() {
                Absent("cosmic-comp (D238) is not on PATH".into())
            } else if !opts.start_compositor {
                Absent(
                    "cosmic-comp's nested operation is not verified on this host (D238); the harness starts it \
                     only with --start-compositor, from a spare VT or session"
                        .into(),
                )
            } else {
                Available("cosmic-comp, started in an owned runtime directory".into())
            }
        }
        Profile::PhysicalDesktop => {
            if std::env::var_os("WAYLAND_DISPLAY").is_none() {
                Absent("no Wayland session in this environment".into())
            } else if !opts.allow_physical_desktop {
                Absent("runs only with --allow-physical-desktop, in a session the user controls".into())
            } else {
                Available("the session this command was started from; no input is injected".into())
            }
        }
        Profile::Controller => match joysticks().as_slice() {
            [] => Absent("no joystick handler in /proc/bus/input/devices".into()),
            names => Available(format!("gamepads: {}", names.join(", "))),
        },
        Profile::AudioLoopback => match loopback::missing_tools().as_slice() {
            [] => {
                Available("an owned PipeWire instance started by the profile, outside the user's session (D470)".into())
            }
            missing => Absent(format!("not on PATH: {} (D470, D476)", missing.join(", "))),
        },
        Profile::PhysicalAudio => {
            let missing: Vec<&str> = physical::TOOLS.into_iter().filter(|t| on_path(t).is_none()).collect();
            if !missing.is_empty() {
                Absent(format!("not on PATH: {} (D529)", missing.join(", ")))
            } else if opts.rehearse {
                match loopback::missing_tools().as_slice() {
                    [] => Available(
                        "a rehearsal inside an owned PipeWire instance, never the user's session (D529 item 7)".into(),
                    ),
                    missing => Absent(format!("not on PATH: {} (D470, D476)", missing.join(", "))),
                }
            } else if !opts.allow_physical_audio {
                Absent(
                    "runs only with --allow-physical-audio, --sink and --source, with the user present (D477 item 3, \
                     D529)"
                        .into(),
                )
            } else if !std::env::var_os("XDG_RUNTIME_DIR").is_some_and(|d| Path::new(&d).join("pipewire-0").exists()) {
                Absent("no PipeWire session in this environment".into())
            } else {
                Available(format!(
                    "the user's PipeWire session, as a client: sink {}, source {} (D529)",
                    opts.sink.as_deref().unwrap_or_default(),
                    opts.source.as_deref().unwrap_or_default()
                ))
            }
        }
        Profile::NativeWindows => {
            Available("this host is Linux: native Windows results come only from recorded runs".into())
        }
    }
}

/// A nested compositor this command started. Dropping it kills its
/// process group, member by member.
pub struct Compositor {
    child: Child,
    pgid: u32,
    /// The owned `XDG_RUNTIME_DIR` holding its socket.
    pub runtime: PathBuf,
    /// Its `WAYLAND_DISPLAY` name inside `runtime`.
    pub display: String,
    /// `runtime` is a short directory of the temporary one, removed with
    /// the compositor.
    temporary: bool,
}

impl Drop for Compositor {
    fn drop(&mut self) {
        let mut pids = conformance::group_members(self.pgid);
        pids.push(self.child.id());
        pids.sort_unstable();
        pids.dedup();
        conformance::kill_exact(&pids);
        let _ = self.child.wait();
        let deadline = Instant::now() + Duration::from_secs(5);
        while !conformance::group_members(self.pgid).is_empty() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        if self.temporary {
            let _ = std::fs::remove_dir_all(&self.runtime);
        }
    }
}

/// The longest Unix socket path (`sun_path` less its NUL).
const SOCKET_PATH_MAX: usize = 107;

/// A Wayland socket in `dir`: `wayland-*` without the `.lock` suffix.
fn wayland_socket(dir: &Path) -> Option<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| n.starts_with("wayland-") && !n.ends_with(".lock"))
        .collect();
    names.sort();
    names.into_iter().next()
}

/// Start `program` as a nested compositor in `dir`, which the caller owns.
/// It gets a fresh `XDG_RUNTIME_DIR` (mode 0700) inside `dir`; when the
/// parent session has a display, `WAYLAND_DISPLAY` names that socket by
/// absolute path, so the compositor appears as one window there and its own
/// socket is created only inside `dir`. X11 and the session bus are removed.
/// `args` go to the compositor (`run` passes `--no-xwayland`).
/// An `Err` is the reason the profile is absent.
pub fn start_compositor(
    program: &Path,
    args: &[&str],
    dir: &Path,
    limit: Duration,
) -> std::result::Result<Compositor, String> {
    // A checkout at a long path (a git worktree) would make the socket's
    // path too long: the runtime directory is then a short one under the
    // temporary directory, as bench's sway has (D827).
    let mut runtime = dir.join("runtime");
    let temporary = runtime.as_os_str().len() + "/wayland-99".len() > SOCKET_PATH_MAX;
    if temporary {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        runtime = std::env::temp_dir().join(format!("minwine-m9-{}", std::process::id()));
    }
    let _ = std::fs::remove_dir_all(&runtime);
    std::fs::create_dir_all(&runtime).map_err(|e| format!("{}: {e}", runtime.display()))?;
    std::fs::set_permissions(&runtime, std::fs::Permissions::from_mode(0o700))
        .map_err(|e| format!("{}: {e}", runtime.display()))?;
    let log = dir.join("compositor.log");
    let file = std::fs::File::create(&log).map_err(|e| format!("{}: {e}", log.display()))?;
    let mut cmd = Command::new(program);
    cmd.args(args);
    for k in DISPLAY_VARS {
        cmd.env_remove(k);
    }
    if let (Some(rt), Some(wd)) = (std::env::var_os("XDG_RUNTIME_DIR"), std::env::var_os("WAYLAND_DISPLAY")) {
        let parent = PathBuf::from(&wd);
        let parent = if parent.is_absolute() { parent } else { PathBuf::from(rt).join(parent) };
        cmd.env("WAYLAND_DISPLAY", parent);
    }
    cmd.env("XDG_RUNTIME_DIR", &runtime)
        .current_dir(dir)
        .stdin(Stdio::null())
        .stdout(file.try_clone().map_err(|e| e.to_string())?)
        .stderr(file)
        .process_group(0);
    let child = cmd.spawn().map_err(|e| format!("{}: {e}", program.display()))?;
    let pgid = child.id();
    let mut comp = Compositor { child, pgid, runtime: runtime.clone(), display: String::new(), temporary };
    let start = Instant::now();
    loop {
        if let Some(status) = comp.child.try_wait().map_err(|e| e.to_string())? {
            return Err(format!(
                "{} exited before creating a socket ({status}); log {}",
                program.display(),
                log.display()
            ));
        }
        if let Some(name) = wayland_socket(&runtime) {
            comp.display = name;
            return Ok(comp);
        }
        if start.elapsed() > limit {
            // `comp` is dropped here, which kills the group.
            return Err(format!(
                "{} created no Wayland socket in {} within {} s; log {}",
                program.display(),
                runtime.display(),
                limit.as_secs(),
                log.display()
            ));
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Values in `stdout` that look absolute (`0x` and eight or more hex
/// digits: a handle, an address or a raw time). Deterministic M9 outputs
/// print relations instead.
pub fn absolute_values(stdout: &[u8]) -> Vec<String> {
    let text = String::from_utf8_lossy(stdout);
    let mut out = Vec::new();
    for word in text.split(|c: char| !c.is_ascii_alphanumeric()) {
        if let Some(hex) = word.strip_prefix("0x").or_else(|| word.strip_prefix("0X"))
            && hex.len() >= 8
            && hex.chars().all(|c| c.is_ascii_hexdigit())
        {
            out.push(word.to_string());
        }
    }
    out
}

/// A parsed `observation.txt`: single-valued keys plus repeated `assert`
/// and `not-retained` lines.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Observation {
    pub fields: BTreeMap<String, String>,
    pub asserts: Vec<String>,
    pub not_retained: Vec<String>,
}

/// Keys every observation needs.
const OBSERVATION_KEYS: [&str; 18] = [
    "schema",
    "case",
    "host",
    "recorded",
    "os-version",
    "os-build",
    "os-ubr",
    "product",
    "build-capture",
    "source",
    "source-revision",
    "source-revision-basis",
    "exe",
    "exe-sha256",
    "runner",
    "stdout",
    "stderr",
    "exit",
];

pub fn parse_observation(text: &str) -> Result<Observation> {
    let mut o = Observation::default();
    for (n, line) in util::data_lines(text) {
        let (k, v) = line.split_once('=').ok_or_else(|| format!("observation.txt:{n}: expected key = value"))?;
        let (k, v) = (k.trim(), v.trim().to_string());
        match k {
            "assert" => o.asserts.push(v),
            "not-retained" => o.not_retained.push(v),
            k if OBSERVATION_KEYS.contains(&k) || k == "display-version" => {
                if o.fields.insert(k.to_string(), v).is_some() {
                    return Err(format!("observation.txt:{n}: {k} given twice"));
                }
            }
            other => return Err(format!("observation.txt:{n}: unknown key {other:?}")),
        }
    }
    if let Some(k) = OBSERVATION_KEYS.iter().find(|k| !o.fields.contains_key(**k)) {
        return Err(format!("observation.txt: missing {k}"));
    }
    if o.fields["schema"] != OBSERVATION_SCHEMA {
        return Err(format!("observation.txt: schema {:?}, expected {OBSERVATION_SCHEMA}", o.fields["schema"]));
    }
    Ok(o)
}

/// The Windows build a `ver` + `reg query` capture reports: (version,
/// CurrentBuild, UBR in decimal).
pub fn parse_build_capture(text: &str) -> Result<(String, String, String)> {
    let version = text
        .lines()
        .find_map(|l| l.split_once("[Version ")?.1.split_once(']').map(|(v, _)| v.trim().to_string()))
        .ok_or("build capture: no `[Version ...]` line")?;
    let value = |key: &str| {
        text.lines().find_map(|l| {
            let f: Vec<&str> = l.split_whitespace().collect();
            (f.len() == 3 && f[0] == key).then(|| f[2].to_string())
        })
    };
    let build = value("CurrentBuild").ok_or("build capture: no CurrentBuild")?;
    let ubr = value("UBR").ok_or("build capture: no UBR")?;
    let ubr = match ubr.strip_prefix("0x") {
        Some(hex) => u64::from_str_radix(hex, 16).map_err(|_| format!("build capture: bad UBR {ubr}"))?.to_string(),
        None => ubr,
    };
    Ok((version, build, ubr))
}

/// `SHA256SUMS`: file name to hash.
fn parse_sums(text: &str) -> Result<BTreeMap<String, String>> {
    let mut out = BTreeMap::new();
    for (n, line) in util::data_lines(text) {
        let (hash, name) = line.split_once(char::is_whitespace).ok_or(format!("SHA256SUMS:{n}: expected hash name"))?;
        let name = name.trim().trim_start_matches('*');
        if hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(format!("SHA256SUMS:{n}: bad hash"));
        }
        corpus::safe_relative(name).map_err(|e| format!("SHA256SUMS:{n}: {e}"))?;
        out.insert(name.to_string(), hash.to_ascii_lowercase());
    }
    Ok(out)
}

/// Replay one recorded native Windows run of `case` from `dir` (relative
/// to `root`). Inconsistent evidence is an `Error`, never a pass.
pub fn replay_native(root: &Path, case: &Case, dir: &str, release_required: bool) -> Outcome {
    let mut o = Outcome::new(&case.name, Status::Error, Execution::Recorded, release_required);
    match replay_inner(root, case, dir) {
        Ok((status, details, fields)) => {
            o.status = status;
            o.details = details;
            o.fields = fields;
        }
        Err(e) => {
            o.details.push(e);
            o.fields.push(("evidence".into(), Json::obj(&[("dir", Json::str(dir))])));
        }
    }
    o
}

type Replayed = (Status, Vec<String>, Vec<(String, Json)>);

/// The detail a replay adds for a case with `stderr-has` or `stderr-lacks`
/// lines (D521); informational, it never fails the case.
pub const STDERR_NOT_APPLIED: &str = "stderr-has and stderr-lacks not applied: they check minwine's own log (D521)";

/// The observation of `case` in the evidence folder `base`: its own
/// `observation-<case>.txt` when the folder records several claimed cases,
/// else the folder's `observation.txt`.
fn observation_file(base: &Path, case: &Case) -> String {
    let own = format!("observation-{}.txt", case.name);
    if base.join(&own).is_file() { own } else { "observation.txt".into() }
}

fn replay_inner(root: &Path, case: &Case, dir: &str) -> Result<Replayed> {
    corpus::safe_relative(dir)?;
    let base = root.join(dir);
    let obs = parse_observation(&util::read(&base.join(observation_file(&base, case)))?)?;
    let f = |k: &str| obs.fields[k].as_str();
    if f("case") != case.name {
        return Err(format!("observation is for case {}, not {}", f("case"), case.name));
    }
    if f("exe") != case.exe {
        return Err(format!("observation ran {}, the case runs {}", f("exe"), case.exe));
    }
    let sums = parse_sums(&util::read(&base.join("SHA256SUMS"))?)?;
    for (name, want) in &sums {
        let path = corpus::resolve(&base, name);
        match path {
            Ok(p) => {
                let got = corpus::sha256(&p)?;
                if &got != want {
                    return Err(format!("{name}: sha256 {got}, SHA256SUMS says {want}"));
                }
            }
            Err(_) if obs.not_retained.contains(name) => {}
            Err(e) => return Err(format!("{name}: listed in SHA256SUMS but not readable ({e})")),
        }
    }
    for key in ["build-capture", "runner", "stdout", "stderr", "exit"] {
        let name = f(key);
        if !sums.contains_key(name) || obs.not_retained.iter().any(|n| n == name) {
            return Err(format!("{key} file {name} must be retained and listed in SHA256SUMS"));
        }
    }
    if sums.get(f("exe")).map(String::as_str) != Some(f("exe-sha256")) {
        return Err(format!("exe-sha256 does not match the SHA256SUMS line for {}", f("exe")));
    }
    let (version, build, ubr) = parse_build_capture(&util::read(&base.join(f("build-capture")))?)?;
    if (version.as_str(), build.as_str(), ubr.as_str()) != (f("os-version"), f("os-build"), f("os-ubr")) {
        return Err(format!(
            "observation says {} build {} UBR {}, the capture says {version} build {build} UBR {ubr}",
            f("os-version"),
            f("os-build"),
            f("os-ubr")
        ));
    }
    let read = |k: &str| std::fs::read(base.join(f(k))).map_err(|e| format!("{}: {e}", f(k)));
    let (stdout, stderr) = (read("stdout")?, read("stderr")?);
    let exit_text = String::from_utf8_lossy(&read("exit")?).trim().to_string();
    let exit = exit_text.strip_prefix("exit=").unwrap_or(&exit_text).trim().to_string();
    let Ok(code) = exit.parse::<i64>() else {
        return Err(format!("exit file holds {exit_text:?}, not exit=<code>"));
    };
    let mut details = Vec::new();
    if case.oracle {
        // Native outputs against the Wine goldens: a difference is a
        // Windows/Wine disagreement to record, and fails here. File effects
        // are not part of a recording.
        let expected = case.expected_dir();
        for what in &case.compare {
            let golden = std::fs::read(expected.join(what)).map_err(|e| format!("expected/{what}: {e}"))?;
            let golden = if what == "stdout" { case.golden_stdout(golden)? } else { golden };
            let got = match what.as_str() {
                "exit" => format!("{exit}\n").into_bytes(),
                "stdout" => stdout.clone(),
                _ => stderr.clone(),
            };
            if String::from_utf8_lossy(&golden).trim_end() != String::from_utf8_lossy(&got).trim_end() {
                details.push(format!("{what}: native run differs from the golden"));
            }
        }
        details.push("work/ effects are not part of a recorded run".into());
    } else if code != oracle::signed_exit(case.expected_exit()) {
        // `cmd` records %ERRORLEVEL% as a signed 32-bit decimal.
        details.push(match case.expect_exit {
            None => format!("exit {exit} (a self-checking case must exit 0)"),
            Some(want) => format!("exit {exit} (expect-exit is {want:#X}, recorded as {})", oracle::signed_exit(want)),
        });
    }
    let absolute = absolute_values(&stdout);
    if !absolute.is_empty() {
        details.push(format!("stdout prints absolute values {absolute:?}; print relations instead"));
    }
    let failed = details.iter().any(|d| !d.starts_with("work/ effects"));
    let status = if failed { Status::Fail } else { Status::Pass };
    // These lines check minwine's own log; a native run's stderr is the
    // program's, so they are reported as not applied, never judged (D521).
    let not_applied: Vec<String> = case
        .stderr_has
        .iter()
        .map(|l| format!("stderr-has = {l}"))
        .chain(case.stderr_lacks.iter().map(|l| format!("stderr-lacks = {l}")))
        .collect();
    if !not_applied.is_empty() {
        details.push(STDERR_NOT_APPLIED.into());
    }
    let mut evidence = vec![("dir".to_string(), Json::str(dir))];
    for k in [
        "host",
        "recorded",
        "product",
        "display-version",
        "os-version",
        "os-build",
        "os-ubr",
        "source",
        "source-revision",
        "source-revision-basis",
        "exe-sha256",
        "runner",
    ] {
        if let Some(v) = obs.fields.get(k) {
            evidence.push((k.replace('-', "_"), Json::str(v)));
        }
    }
    let verified = sums.keys().filter(|n| !obs.not_retained.contains(n)).count();
    evidence.push(("files_verified".into(), Json::Num(verified as i64)));
    evidence.push(("not_retained".into(), Json::strs(&obs.not_retained)));
    evidence.push(("asserts".into(), Json::strs(&obs.asserts)));
    let mut fields = vec![
        ("exit".to_string(), Json::str(exit)),
        ("stdout_sha256".to_string(), Json::str(&sums[f("stdout")])),
        ("stderr_sha256".to_string(), Json::str(&sums[f("stderr")])),
        ("evidence".to_string(), Json::Obj(evidence)),
    ];
    if !not_applied.is_empty() {
        fields.push(("not_applied".to_string(), Json::strs(&not_applied)));
    }
    Ok((status, details, fields))
}

/// Render `results.json`. Only the inputs decide the bytes.
pub fn render_results(profile: Profile, availability: &Availability, outcomes: &[Outcome]) -> String {
    let (avail, why) = match availability {
        Availability::Available(s) => ("available", s),
        Availability::Absent(s) => ("absent", s),
    };
    let mut sorted: Vec<&Outcome> = outcomes.iter().collect();
    sorted.sort_by(|a, b| a.case.cmp(&b.case));
    let counts = Status::ALL
        .iter()
        .map(|s| (s.name().to_string(), Json::Num(outcomes.iter().filter(|o| o.status == *s).count() as i64)))
        .collect();
    let results = sorted
        .iter()
        .map(|o| {
            let mut f = vec![
                ("case".to_string(), Json::str(&o.case)),
                ("status".to_string(), Json::str(o.status.name())),
                ("execution".to_string(), Json::str(o.execution.name())),
                ("release_required".to_string(), Json::Bool(o.release_required)),
                ("details".to_string(), Json::strs(&o.details)),
            ];
            f.extend(o.fields.iter().cloned());
            Json::Obj(f)
        })
        .collect();
    Json::obj(&[
        ("schema", Json::str(RESULT_SCHEMA)),
        ("profile", Json::str(profile.name())),
        ("capabilities", Json::strs(profile.capabilities())),
        ("availability", Json::str(avail)),
        ("availability_detail", Json::str(why)),
        ("verdict", Json::str(verdict(outcomes).name())),
        ("counts", Json::Obj(counts)),
        ("results", Json::Arr(results)),
    ])
    .render()
}

pub(crate) fn command_text(root: &Path, args: &[&str]) -> Option<String> {
    let out = Command::new(args[0]).args(&args[1..]).current_dir(root).stderr(Stdio::null()).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// Render `environment.json`: the revision, kernel, session, compositor,
/// GPUs, gamepads and audio service of this host. Reads only.
pub fn environment(
    root: &Path,
    out: &Path,
    profile: Profile,
    availability: &Availability,
    owned_sink: bool,
) -> Result<String> {
    let opt = |v: Option<String>| v.map_or(Json::Null, Json::Str);
    let var = |k: &str| opt(std::env::var(k).ok());
    let diff = Command::new("git").args(["diff", "HEAD"]).current_dir(root).output().map_err(|e| e.to_string())?;
    let diff_file = out.join("worktree.diff");
    std::fs::write(&diff_file, &diff.stdout).map_err(|e| e.to_string())?;
    let status = command_text(root, &["git", "status", "--porcelain"]).unwrap_or_default();
    let mut gpus = Vec::new();
    if let Ok(rd) = std::fs::read_dir("/sys/class/drm") {
        let mut cards: Vec<String> = rd
            .flatten()
            .filter_map(|e| e.file_name().into_string().ok())
            .filter(|n| n.starts_with("card") && !n.contains('-'))
            .collect();
        cards.sort();
        for c in cards {
            let id = |f: &str| {
                std::fs::read_to_string(format!("/sys/class/drm/{c}/device/{f}")).ok().map(|s| s.trim().to_string())
            };
            gpus.push(Json::obj(&[
                ("card", Json::str(&c)),
                ("vendor", opt(id("vendor"))),
                ("device", opt(id("device"))),
            ]));
        }
    }
    let compositor = on_path("cosmic-comp");
    let package = compositor.as_ref().and_then(|_| command_text(root, &["pacman", "-Q", "cosmic-comp"]));
    let pipewire = std::env::var_os("XDG_RUNTIME_DIR").is_some_and(|d| Path::new(&d).join("pipewire-0").exists());
    let (avail, why) = match availability {
        Availability::Available(s) => ("available", s.as_str()),
        Availability::Absent(s) => ("absent", s.as_str()),
    };
    Ok(Json::obj(&[
        ("schema", Json::str(ENVIRONMENT_SCHEMA)),
        ("generated_utc", opt(command_text(root, &["date", "-u", "+%Y-%m-%dT%H:%M:%SZ"]))),
        ("profile", Json::str(profile.name())),
        ("availability", Json::str(avail)),
        ("availability_detail", Json::str(why)),
        ("revision", opt(command_text(root, &["git", "rev-parse", "HEAD"]))),
        ("worktree_dirty", Json::Bool(!status.is_empty())),
        ("worktree_diff_sha256", Json::str(corpus::sha256(&diff_file)?)),
        ("kernel", opt(std::fs::read_to_string("/proc/sys/kernel/osrelease").ok().map(|s| s.trim().to_string()))),
        ("arch", Json::str(std::env::consts::ARCH)),
        ("rustc", opt(command_text(root, &["rustc", "--version"]))),
        ("sdl_pin", Json::str(crate::deps::load(root)?.sdl3.archive.label())),
        (
            "session",
            Json::obj(&[
                ("xdg_session_type", var("XDG_SESSION_TYPE")),
                ("xdg_current_desktop", var("XDG_CURRENT_DESKTOP")),
                ("wayland_display_set", Json::Bool(std::env::var_os("WAYLAND_DISPLAY").is_some())),
                // Whose windows the cases get (D1647); null is SDL's.
                ("minwine_windows", var("MINWINE_WINDOWS")),
            ]),
        ),
        (
            "compositor",
            Json::obj(&[
                ("name", Json::str("cosmic-comp")),
                ("path", opt(compositor.map(|p| p.display().to_string()))),
                ("package", opt(package)),
                ("nested_verified", Json::Bool(false)),
            ]),
        ),
        ("gpus", Json::Arr(gpus)),
        ("gamepads", Json::strs(&joysticks())),
        ("audio", Json::obj(&[("pipewire_socket", Json::Bool(pipewire)), ("owned_sink", Json::Bool(owned_sink))])),
    ])
    .render())
}

/// Appends one line per command to `commands.jsonl`.
struct CommandLog {
    path: PathBuf,
    text: String,
}

impl CommandLog {
    fn record(&mut self, command: String, ended: &str, started: Instant, log: &str) -> Result<()> {
        let line = Json::obj(&[
            ("command", Json::Str(command)),
            ("exit", Json::str(ended)),
            ("duration_ms", Json::Num(started.elapsed().as_millis() as i64)),
            ("log", Json::str(log)),
        ]);
        self.text.push_str(&line.render_line());
        util::write(&self.path, &self.text)
    }
}

/// The repository-relative form of a path under `root`.
fn rel(root: &Path, p: &Path) -> String {
    p.strip_prefix(root).unwrap_or(p).display().to_string()
}

/// Run one host test package for `unit-mock`.
fn unit_package(root: &Path, out: &Path, pkg: &str, log: &mut CommandLog) -> Result<Outcome> {
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let log_path = out.join("logs").join(format!("unit-{pkg}.log"));
    let file = std::fs::File::create(&log_path).map_err(|e| e.to_string())?;
    let mut cmd = Command::new(&cargo);
    cmd.current_dir(root)
        .args(["test", "-p", pkg])
        .stdin(Stdio::null())
        .stdout(file.try_clone().map_err(|e| e.to_string())?)
        .stderr(file)
        .process_group(0);
    let started = Instant::now();
    let mut child = cmd.spawn().map_err(|e| format!("{cargo}: {e}"))?;
    let pgid = child.id();
    let ended = conformance::run_bounded(&mut child, UNIT_TIMEOUT)?;
    let left = conformance::leftovers(Path::new("/nonexistent-m9-check"), Some(pgid));
    conformance::kill_exact(&left);
    log.record(format!("cargo test -p {pkg}"), &ended.to_string(), started, &rel(root, &log_path))?;
    let status = match ended {
        Ended::Exit(0) if left.is_empty() => Status::Pass,
        Ended::TimedOut(_) => Status::Timeout,
        _ => Status::Fail,
    };
    let mut o = Outcome::new(&format!("unit:{pkg}"), status, Execution::Local, true);
    if status != Status::Pass {
        o.details.push(format!("cargo test -p {pkg}: {ended}; log {}", rel(root, &log_path)));
    }
    if !left.is_empty() {
        o.details.push(format!("{} process(es) left behind and killed", left.len()));
    }
    o.fields.push(("exit".into(), Json::str(ended.to_string())));
    Ok(o)
}

/// Run one case locally with `exec` and turn the run into an outcome.
fn local_case(root: &Path, minwine: &Path, case: &Case, exec: &Exec, release: bool, log: &mut CommandLog) -> Outcome {
    let mut o = Outcome::new(&case.name, Status::Error, Execution::Local, release);
    let missing = conformance::missing_goldens(case);
    if !missing.is_empty() {
        o.details.push(format!(
            "no golden for {}; record it with `cargo xtask oracle {}`",
            missing.join(", "),
            case.name
        ));
        return o;
    }
    let started = Instant::now();
    let run = match conformance::execute(root, minwine, case, exec) {
        Ok(run) => run,
        Err(e) => {
            o.details.push(e);
            return o;
        }
    };
    let stdout_log = exec.outs.join("stdout");
    let _ = log.record(
        format!("minwine run {} {}", case.exe, case.args.join(" ")).trim_end().to_string(),
        &run.exit,
        started,
        &rel(root, &stdout_log),
    );
    let diffs = match conformance::check(case, &run) {
        Ok(d) => d,
        Err(e) => {
            o.details.push(e);
            return o;
        }
    };
    o.details = diffs;
    let absolute = absolute_values(&run.stdout);
    if case.since >= 9 && !absolute.is_empty() {
        o.details.push(format!("stdout prints absolute values {absolute:?}; print relations instead"));
    }
    o.status = if run.timed_out {
        Status::Timeout
    } else if o.details.is_empty() {
        Status::Pass
    } else {
        Status::Fail
    };
    let hash = |p: &Path| corpus::sha256(p).map_or(Json::Null, Json::Str);
    o.fields = vec![
        ("exit".into(), Json::str(&run.exit)),
        ("exe_sha256".into(), hash(&run.exe)),
        ("stdout_sha256".into(), hash(&stdout_log)),
        ("stderr_sha256".into(), hash(&exec.outs.join("stderr"))),
        ("leftover_processes".into(), Json::Num(run.left.len() as i64)),
    ];
    o
}

/// The capture thread: each grab's name and its file or why there is none.
type Grabs = std::thread::JoinHandle<Vec<(String, Result<PathBuf>)>>;

/// A case's `capture` grabs (D1031), on a thread of their own: each at its
/// time after now (the program's start, within the runner's few ms) with
/// `grim -t ppm` against the owned compositor, into `captures/<name>.ppm`
/// of the case's output folder. Each result is the file or why there is
/// none. `None` when the case has no `capture` line.
fn start_captures(case: &Case, exec: &Exec) -> Option<Grabs> {
    if case.captures.is_empty() {
        return None;
    }
    let captures = case.captures.clone();
    let dir = exec.outs.join("captures");
    let (env_remove, env_set) = (exec.env_remove.clone(), exec.env_set.clone());
    let start = Instant::now();
    Some(std::thread::spawn(move || {
        let _ = std::fs::remove_dir_all(&dir);
        let made = std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()));
        let mut out = Vec::new();
        for c in captures {
            let at = start + Duration::from_millis(u64::from(c.at_ms));
            std::thread::sleep(at.saturating_duration_since(Instant::now()));
            let file = dir.join(format!("{}.ppm", c.name));
            let r = made.clone().and_then(|()| {
                let mut cmd = Command::new("grim");
                cmd.args(["-t", "ppm"]).arg(&file).stdin(Stdio::null()).stdout(Stdio::null());
                for k in &env_remove {
                    cmd.env_remove(k);
                }
                cmd.envs(env_set.iter().map(|(k, v)| (k, v)));
                let o = cmd.output().map_err(|e| format!("grim: {e}"))?;
                if !o.status.success() {
                    return Err(format!("grim: {} {}", o.status, String::from_utf8_lossy(&o.stderr).trim()));
                }
                Ok(file.clone())
            });
            out.push((c.name, r));
        }
        out
    }))
}

/// Add the captures' results to `o` (D1031): a grab that failed fails the
/// case; with a reference, a grab that differs from the reference's
/// `captures/<name>.ppm` fails it with the mean difference and the number
/// of pixels that differ. A reference without that grab is a detail only.
fn judge_captures(o: &mut Outcome, grabs: Grabs, reference: Option<&Path>) {
    use crate::target_run::Ppm;
    let read = |p: &Path| std::fs::read(p).map_err(|e| format!("{}: {e}", p.display())).and_then(|b| Ppm::parse(&b));
    let results = grabs.join().unwrap_or_else(|_| vec![("captures".into(), Err("the capture thread panicked".into()))]);
    let mut failed = false;
    for (name, r) in results {
        let file = match r {
            Ok(f) => f,
            Err(e) => {
                o.details.push(format!("capture {name}: {e}"));
                failed = true;
                continue;
            }
        };
        let Some(dir) = reference else { continue };
        let want = dir.join("captures").join(format!("{name}.ppm"));
        if !want.is_file() {
            o.details.push(format!("capture {name}: no reference at {}", want.display()));
            continue;
        }
        match (read(&file), read(&want)) {
            (Ok(got), Ok(want)) => match got.difference(&want) {
                Ok(0.0) => {}
                Ok(d) => {
                    let n = got
                        .rgb
                        .as_chunks::<3>()
                        .0
                        .iter()
                        .zip(want.rgb.as_chunks::<3>().0)
                        .filter(|(a, b)| a != b)
                        .count();
                    o.details.push(format!("capture {name}: differs from the reference (mean {d:.3}, {n} pixels)"));
                    failed = true;
                }
                Err(e) => {
                    o.details.push(format!("capture {name}: {e}"));
                    failed = true;
                }
            },
            (Err(e), _) | (_, Err(e)) => {
                o.details.push(format!("capture {name}: {e}"));
                failed = true;
            }
        }
    }
    if failed && o.status == Status::Pass {
        o.status = Status::Fail;
    }
}

/// The outcomes `audio-loopback` reports before its guest cases (D476 item 1).
pub const LOOPBACK_OUTCOMES: [&str; 4] =
    ["host:pipewire-instance", "host:analyser-smoke", "host:sys/pipewire_audio", "host:platform/pipewire_audio"];

/// Run `audio-loopback`: start the owned instance, run the analyser's
/// self-test and the PipeWire host tests inside it, then each guest case
/// with its recorder and injector, and stop the instance (D470, D476).
fn audio_loopback(
    root: &Path,
    out: &Path,
    cases: &[&Case],
    availability: &Availability,
    log: &mut CommandLog,
    owned_sink: &mut bool,
) -> Result<Vec<Outcome>> {
    let profile = Profile::AudioLoopback;
    let every = |status: Status, why: &str| {
        let mut v: Vec<Outcome> = LOOPBACK_OUTCOMES
            .iter()
            .map(|n| Outcome::new(n, status, Execution::None, true))
            .chain(
                cases.iter().map(|c| Outcome::new(&c.name, status, Execution::None, c.host.release.contains(&profile))),
            )
            .collect();
        for o in &mut v {
            o.details.push(why.to_string());
        }
        v
    };
    if let Availability::Absent(why) = availability {
        return Ok(every(profile.absent_status(), why));
    }
    // Build first, outside the instance, so it runs only for the tests.
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    for pkg in LOOPBACK_HOST_TESTS {
        util::run(Command::new(&cargo).current_dir(root).args([
            "test",
            "-q",
            "-p",
            pkg,
            "--test",
            "pipewire_audio",
            "--no-run",
        ]))?;
    }
    if !cases.is_empty() {
        util::run(Command::new(&cargo).current_dir(root).args(["build", "-q", "-p", "cli"]))?;
    }
    let evidence = root.join(loopback::EVIDENCE_DIR);
    let _ = std::fs::remove_dir_all(&evidence);
    std::fs::create_dir_all(&evidence).map_err(|e| e.to_string())?;
    // Each step gets a fresh instance: WirePlumber remembers a configured
    // default by node name, so one test's `wpctl set-default` would leak
    // into the next (D476 item 2).
    let mut steps = vec!["smoke"];
    steps.extend(LOOPBACK_HOST_TESTS);
    if !cases.is_empty() {
        steps.push("cases");
    }
    let mut outcomes = Vec::new();
    let mut instance = Outcome::new("host:pipewire-instance", Status::Pass, Execution::Local, true);
    let mut leaked = 0;
    for step in steps {
        let started = Instant::now();
        let mut inst = match Instance::start(&out.join("pw"), &out.join("logs"), step) {
            Ok(i) => i,
            Err(e) => {
                log.record(format!("pipewire + wireplumber (owned instance, {step})"), "not ready", started, "logs")?;
                instance.status = Status::Error;
                instance.details.push(format!("{step}: {e}"));
                let mut failed: Vec<Outcome> = match step {
                    "smoke" => vec![Outcome::new("host:analyser-smoke", Status::Error, Execution::None, true)],
                    "cases" => cases
                        .iter()
                        .map(|c| {
                            Outcome::new(&c.name, Status::Error, Execution::None, c.host.release.contains(&profile))
                        })
                        .collect(),
                    pkg => {
                        vec![Outcome::new(&format!("host:{pkg}/pipewire_audio"), Status::Error, Execution::None, true)]
                    }
                };
                for o in &mut failed {
                    o.details.push(e.clone());
                }
                outcomes.extend(failed);
                continue;
            }
        };
        log.record(format!("pipewire + wireplumber (owned instance, {step})"), "ready", started, "logs")?;
        *owned_sink = true;
        match step {
            "smoke" => outcomes.push(analyser_smoke(root, &inst, &evidence, log)),
            "cases" => {
                let minwine = root.join("target/debug/minwine");
                let mut env_remove: Vec<String> = DISPLAY_VARS.iter().map(|s| s.to_string()).collect();
                env_remove.extend(loopback::CLEARED.iter().map(|s| s.to_string()));
                for c in cases {
                    let outs = out.join("cases").join(&c.name);
                    let exec =
                        Exec { outs, env_remove: env_remove.clone(), env_set: inst.env_set(), keep_prefix: false };
                    outcomes.push(audio_case(root, &minwine, c, &exec, &inst, &evidence, log));
                }
            }
            pkg => outcomes.push(host_test(root, out, &inst, pkg, log)?),
        }
        let stop = inst.stop();
        if !stop.forced.is_empty() {
            instance.details.push(format!("{step}: {} needed SIGKILL after 5 s", stop.forced.join(", ")));
        }
        if !stop.leaked.is_empty() {
            if instance.status == Status::Pass {
                instance.status = Status::Fail;
            }
            instance
                .details
                .push(format!("{step}: {} process(es) left behind and killed by exact PID", stop.leaked.len()));
        }
        leaked += stop.leaked.len();
    }
    instance.fields.push(("leftover_processes".into(), Json::Num(leaked as i64)));
    outcomes.insert(0, instance);
    loopback::write_sums(&evidence)?;
    Ok(outcomes)
}

/// `host:analyser-smoke` (D476 item 6). The delays go to `delay.txt` in
/// the evidence folder, never into `results.json`.
fn analyser_smoke(root: &Path, inst: &Instance, evidence: &Path, log: &mut CommandLog) -> Outcome {
    let started = Instant::now();
    let mut o = Outcome::new("host:analyser-smoke", Status::Error, Execution::Local, true);
    match loopback::smoke(inst, &evidence.join("smoke")) {
        Ok(s) => {
            o.status = if s.ok { Status::Pass } else { Status::Fail };
            if s.ok {
                o.fields.push(("audio_checks".into(), Json::strs(&s.lines)));
            } else {
                o.details = s.lines.clone();
            }
            let delays: Vec<String> = s.delays_ms.iter().map(|d| format!("{d:.1}")).collect();
            let text = format!(
                "# Player (pw-cat) spawn to the tone's onset in the capture, in ms (D476 item 7).\n\
                 # The capture's origin is when its file first held data, less the frames it held.\n\
                 # Evidence only; never an API answer (D468).\n\
                 sink-monitor = {}\nmic = {}\n",
                delays.first().map_or("unmeasured", String::as_str),
                delays.get(1).map_or("unmeasured", String::as_str),
            );
            if let Err(e) = util::write(&evidence.join("delay.txt"), &text) {
                o.details.push(e);
            }
            println!("audio-loopback: write-to-capture delay (evidence only): {} ms", delays.join(" ms, "));
        }
        Err(e) => o.details.push(e),
    }
    let _ = log.record("analyser smoke (pw-cat, pw-record)".into(), o.status.name(), started, &rel(root, evidence));
    o
}

/// Run one PipeWire host test inside the instance. A pass needs exit 0,
/// its `pipewire_audio: ok` line and nothing left behind; a skip is a failure
/// here (D476 item 1).
fn host_test(root: &Path, out: &Path, inst: &Instance, pkg: &str, log: &mut CommandLog) -> Result<Outcome> {
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let log_path = out.join("logs").join(format!("host-{pkg}-pipewire_audio.log"));
    let file = std::fs::File::create(&log_path).map_err(|e| e.to_string())?;
    let mut cmd = inst.command(&cargo);
    cmd.current_dir(root)
        .args(["test", "-p", pkg, "--test", "pipewire_audio", "--", "--ignored"])
        .stdin(Stdio::null())
        .stdout(file.try_clone().map_err(|e| e.to_string())?)
        .stderr(file)
        .process_group(0);
    let started = Instant::now();
    let mut child = cmd.spawn().map_err(|e| format!("{cargo}: {e}"))?;
    let pgid = child.id();
    let ended = conformance::run_bounded(&mut child, HOST_TEST_TIMEOUT)?;
    let left = conformance::leftovers(Path::new("/nonexistent-m9-check"), Some(pgid));
    conformance::kill_exact(&left);
    let command = format!("cargo test -p {pkg} --test pipewire_audio -- --ignored (in the owned instance)");
    log.record(command, &ended.to_string(), started, &rel(root, &log_path))?;
    let text = std::fs::read_to_string(&log_path).unwrap_or_default();
    let ran = text.lines().any(|l| l.trim() == "pipewire_audio: ok");
    let status = match ended {
        Ended::Exit(0) if ran && left.is_empty() => Status::Pass,
        Ended::TimedOut(_) => Status::Timeout,
        _ => Status::Fail,
    };
    let mut o = Outcome::new(&format!("host:{pkg}/pipewire_audio"), status, Execution::Local, true);
    if !ran {
        o.details.push("no `pipewire_audio: ok` line: the test failed or skipped".into());
    }
    if status != Status::Pass {
        o.details.push(format!("cargo test -p {pkg} --test pipewire_audio: {ended}; log {}", rel(root, &log_path)));
    }
    if !left.is_empty() {
        o.details.push(format!("{} process(es) left behind and killed", left.len()));
    }
    o.fields.push(("exit".into(), Json::str(ended.to_string())));
    Ok(o)
}

/// Run one guest case inside the instance: the recorder and the injector
/// it declares around the run, then the capture analysed (D476 item 4).
fn audio_case(
    root: &Path,
    minwine: &Path,
    case: &Case,
    exec: &Exec,
    inst: &Instance,
    evidence: &Path,
    log: &mut CommandLog,
) -> Outcome {
    let release = case.host.release.contains(&Profile::AudioLoopback);
    let session = match CaseAudio::begin(inst, &case.audio, &evidence.join("cases").join(&case.name)) {
        Ok(s) => s,
        Err(e) => {
            let mut o = Outcome::new(&case.name, Status::Error, Execution::Local, release);
            o.details.push(format!("the recorder or injector did not start: {e}"));
            return o;
        }
    };
    let mut o = local_case(root, minwine, case, exec, release, log);
    let end = session.end();
    let mut failed = !end.problems.is_empty();
    o.details.extend(end.problems);
    if let Some((path, samples)) = end.capture {
        let a = tone::analyse(&samples, &case.audio.expect);
        o.fields.push(("capture".into(), Json::str(rel(root, &path))));
        if a.ok {
            o.fields.push(("audio_checks".into(), Json::strs(&a.lines)));
        } else {
            failed = true;
            o.details.extend(a.lines.into_iter().filter(|l| !l.ends_with(": ok")));
        }
    }
    if failed && o.status == Status::Pass {
        o.status = Status::Fail;
    }
    o
}

/// The outcomes `physical-audio` reports around its cases (D529, D530).
pub const PHYSICAL_OUTCOMES: [&str; 4] = ["host:preflight", "host:probe", "host:reference", "host:wireplumber-state"];

/// Each evidence folder's cases, once a `physical-audio` run played
/// something (D529 item 8).
type EvidencePlan = Option<BTreeMap<String, Vec<String>>>;

/// Run `physical-audio` (D529, D530): the read-only preflight, the quiet
/// probe, the reference through the cable (only once the probe reached
/// the input), each case recorded and analysed against the reference's
/// gains, and WirePlumber's state compared before and after.
/// In the user's session, or with `--rehearse` inside an owned instance.
fn physical_audio(
    root: &Path,
    out: &Path,
    cases: &[&Case],
    availability: &Availability,
    opts: &Options,
    log: &mut CommandLog,
) -> Result<(Vec<Outcome>, EvidencePlan)> {
    let profile = Profile::PhysicalAudio;
    let release = |c: &Case| c.host.release.contains(&profile);
    let host = |name: &str, status: Status| Outcome::new(name, status, Execution::Local, true);
    let not_run = |names: &[&str], why: &str| -> Vec<Outcome> {
        let mut v: Vec<Outcome> = names
            .iter()
            .map(|n| Outcome::new(n, Status::NotRun, Execution::None, true))
            .chain(cases.iter().map(|c| Outcome::new(&c.name, Status::NotRun, Execution::None, release(c))))
            .collect();
        for o in &mut v {
            o.details.push(why.to_string());
        }
        v
    };
    if let Availability::Absent(why) = availability {
        return Ok((not_run(&PHYSICAL_OUTCOMES, why), None));
    }
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    util::run(Command::new(&cargo).current_dir(root).args(["build", "-q", "-p", "cli"]))?;
    let minwine = root.join("target/debug/minwine");
    let dir = out.join("physical");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let inst = if opts.rehearse {
        let started = Instant::now();
        match Instance::start(&out.join("pw"), &out.join("logs"), "rehearsal") {
            Ok(i) => {
                log.record("pipewire + wireplumber (owned instance, rehearsal)".into(), "ready", started, "logs")?;
                Some(i)
            }
            Err(e) => {
                let mut v = not_run(&PHYSICAL_OUTCOMES[1..], "the owned instance did not come up");
                let mut o = host("host:preflight", Status::Error);
                o.details.push(e);
                v.insert(0, o);
                return Ok((v, None));
            }
        }
    } else {
        None
    };
    let sess = match &inst {
        Some(i) => Session::Rehearsal(i),
        None => Session::User {
            sink: opts.sink.clone().expect("checked by parse_options"),
            source: opts.source.clone().expect("checked by parse_options"),
        },
    };
    let mut outcomes = Vec::new();

    // The preflight: read only (D529 item 4).
    let started = Instant::now();
    let mut report = vec![format!(
        "# physical-audio preflight (D529 item 4): {}",
        if opts.rehearse {
            "a rehearsal inside an owned instance; no port is checked"
        } else {
            "the user's PipeWire session, read with pactl only"
        }
    )];
    let mut refuse = Vec::new();
    if let Session::User { sink, source } = &sess {
        let wanted = physical::Wanted {
            sink: sink.clone(),
            source: source.clone(),
            sink_port: opts.sink_port.clone().unwrap_or_else(|| physical::SINK_PORT.into()),
            source_port: opts.source_port.clone().unwrap_or_else(|| physical::SOURCE_PORT.into()),
        };
        report.push(format!("wanted: sink port {}, source port {}", wanted.sink_port, wanted.source_port));
        match physical::preflight(&wanted, &dir.join("pactl")) {
            Ok((r, f)) => {
                report.extend(r);
                refuse.extend(f);
            }
            Err(e) => refuse.push(e),
        }
    }
    let state_dir = sess.state_dir();
    // Settled: two snapshots STATE_SETTLE apart agree, within STATE_WAIT.
    let mut before = physical::snapshot(&state_dir)?;
    let waiting = Instant::now();
    loop {
        std::thread::sleep(physical::STATE_SETTLE);
        let next = physical::snapshot(&state_dir)?;
        let moved = physical::changed(&before, &next);
        before = next;
        if moved.is_empty() {
            break;
        }
        if waiting.elapsed() > physical::STATE_WAIT {
            refuse.push(format!(
                "WirePlumber's state is still being written after {} s ({}); wait and run again",
                physical::STATE_WAIT.as_secs(),
                moved.join(", ")
            ));
            break;
        }
    }
    report.extend(refuse.iter().map(|r| format!("refused: {r}")));
    report.push(if refuse.is_empty() { "preflight: ok".into() } else { "preflight: refused".into() });
    util::write(&dir.join("preflight.txt"), &(report.join("\n") + "\n"))?;
    let mut pre = host("host:preflight", Status::Pass);
    log.record(
        "preflight (pactl, read only; WirePlumber state hashed)".into(),
        pre.status.name(),
        started,
        &rel(root, &dir),
    )?;
    if !refuse.is_empty() {
        pre.status = Status::Fail;
        pre.details = refuse;
        let mut v = not_run(&PHYSICAL_OUTCOMES[1..], "the preflight refused the run; nothing was played");
        v.insert(0, pre);
        return Ok((v, None));
    }
    outcomes.push(pre);

    // The quiet probe (D530 item 3): jack detection cannot tell a cable
    // from headphones, so nothing loud plays until the probe reached the
    // input on both channels.
    let mut captures = Vec::new();
    let started = Instant::now();
    let mut probe = host("host:probe", Status::Error);
    match physical::take(&sess, &dir.join("probe.f32"), tone::PROBE_MS + loopback::TAIL_MS, || {
        physical::play_probe(&sess, &dir.join("probe-signal.f32"))
    }) {
        Ok(t) => {
            probe.details.extend(t.played);
            probe.details.extend(t.problems);
            captures.push(t.path.clone());
            match t.samples {
                Ok(samples) => {
                    let a = tone::detect_probe(&samples, tone::LEAD_MS);
                    util::write(&dir.join("probe-analysis.txt"), &physical::probe_text(&a))?;
                    if a.ok && probe.details.is_empty() {
                        probe.status = Status::Pass;
                        probe.fields.push(("audio_checks".into(), Json::strs(&a.lines)));
                    } else {
                        probe.status = Status::Fail;
                        if !a.ok {
                            probe.details.push(physical::PROBE_STOP.into());
                        }
                        probe.details.extend(a.lines.into_iter().filter(|l| !l.ends_with("reached the input")));
                    }
                }
                Err(e) => probe.details.push(format!("no capture: {e}")),
            }
        }
        Err(e) => probe.details.push(e),
    }
    log.record("quiet probe (pw-cat, pw-record)".into(), probe.status.name(), started, &rel(root, &dir))?;
    let probed = probe.status == Status::Pass;
    outcomes.push(probe);

    // The reference (D529 item 4): the gains and the levels verdict.
    let weakest = cases.iter().flat_map(|c| c.audio.expect.iter().map(|t| t.peak)).fold(1.0, f64::min);
    let started = Instant::now();
    let mut reference = host("host:reference", Status::Error);
    let mut gains = None;
    let taken = if probed {
        Some(physical::take(&sess, &dir.join("reference.f32"), physical::REFERENCE_MS + loopback::TAIL_MS, || {
            physical::play_reference(&sess, &dir.join("reference-signal.f32"))
        }))
    } else {
        reference.status = Status::NotRun;
        reference.execution = Execution::None;
        reference.details.push("the quiet probe did not pass; nothing loud was played (D530 item 3)".into());
        None
    };
    match taken {
        None => {}
        Some(Ok(t)) => {
            reference.details.extend(t.played);
            reference.details.extend(t.problems);
            captures.push(t.path.clone());
            match t.samples {
                Ok(samples) => {
                    let cal = tone::Calibration { gains: None, weakest };
                    let a = tone::analyse_physical(&samples, &physical::reference_expect(), tone::LEAD_MS, &cal);
                    util::write(&dir.join("reference-analysis.txt"), &physical::analysis_text("The reference", &a))?;
                    if a.ok && reference.details.is_empty() {
                        reference.status = Status::Pass;
                        reference.fields.push(("audio_checks".into(), Json::strs(&a.lines)));
                        gains = a.gains[0].zip(a.gains[1]).map(|(l, r)| [l, r]);
                    } else {
                        reference.status = Status::Fail;
                        reference.details.extend(a.lines.into_iter().filter(|l| !l.ends_with(": ok")));
                    }
                }
                Err(e) => reference.details.push(format!("no capture: {e}")),
            }
        }
        Some(Err(e)) => reference.details.push(e),
    }
    if probed {
        log.record("reference (pw-cat, pw-record)".into(), reference.status.name(), started, &rel(root, &dir))?;
    }
    outcomes.push(reference);

    // The cases, each against the reference's gains.
    let mut env_remove: Vec<String> = DISPLAY_VARS.iter().map(|s| s.to_string()).collect();
    let mut env_set = vec![("PIPEWIRE_PROPS".to_string(), physical::MINWINE_PROPS.to_string())];
    if let Some(i) = &inst {
        env_remove.extend(loopback::CLEARED.iter().map(|s| s.to_string()));
        env_set.extend(i.env_set());
    }
    for c in cases {
        let Some(g) = gains else {
            let mut o = Outcome::new(&c.name, Status::NotRun, Execution::None, release(c));
            o.details.push(if probed {
                "the reference did not pass; see reference-analysis.txt".into()
            } else {
                "the quiet probe did not pass; nothing loud was played (D530 item 3)".into()
            });
            outcomes.push(o);
            continue;
        };
        let Some(record_ms) = c.audio.record_ms.filter(|_| !c.audio.expect.is_empty()) else {
            let mut o = Outcome::new(&c.name, Status::Error, Execution::None, release(c));
            o.details.push("a physical-audio case declares audio-tone and audio-record-ms (D529 item 3)".into());
            outcomes.push(o);
            continue;
        };
        let exec = Exec {
            outs: out.join("cases").join(&c.name),
            env_remove: env_remove.clone(),
            env_set: env_set.clone(),
            keep_prefix: false,
        };
        let path = dir.join(format!("{}.f32", c.name));
        let o = match physical::take(&sess, &path, record_ms, || local_case(root, &minwine, c, &exec, release(c), log))
        {
            Ok(t) => {
                captures.push(t.path.clone());
                let mut o = t.played;
                let mut failed = !t.problems.is_empty();
                o.details.extend(t.problems);
                match t.samples {
                    Ok(samples) => {
                        let expect: Vec<_> =
                            c.audio.expect.iter().map(|t| tone::on_recording_clock(t, tone::LEAD_MS)).collect();
                        let cal = tone::Calibration { gains: Some(g), weakest };
                        let a = tone::analyse_physical(&samples, &expect, tone::LEAD_MS, &cal);
                        let title = format!("Case {}", c.name);
                        util::write(
                            &dir.join(format!("{}-analysis.txt", c.name)),
                            &physical::analysis_text(&title, &a),
                        )?;
                        o.fields.push(("capture".into(), Json::str(rel(root, &path))));
                        if a.ok {
                            o.fields.push(("audio_checks".into(), Json::strs(&a.lines)));
                        } else {
                            failed = true;
                            o.details.extend(a.lines.into_iter().filter(|l| !l.ends_with(": ok")));
                        }
                    }
                    Err(e) => {
                        failed = true;
                        o.details.push(format!("no capture: {e}"));
                    }
                }
                if failed && o.status == Status::Pass {
                    o.status = Status::Fail;
                }
                o
            }
            Err(e) => {
                let mut o = Outcome::new(&c.name, Status::Error, Execution::Local, release(c));
                o.details.push(e);
                o
            }
        };
        outcomes.push(o);
    }

    // WirePlumber's state, after its delayed save (D529 item 6).
    std::thread::sleep(physical::STATE_AFTER);
    let after = physical::snapshot(&state_dir)?;
    let changes = physical::changed(&before, &after);
    let mut state = host("host:wireplumber-state", if changes.is_empty() { Status::Pass } else { Status::Fail });
    state.details.extend(changes.iter().map(|c| format!("WirePlumber's state file {c} during the run")));
    util::write(
        &dir.join("wireplumber-state.txt"),
        &format!(
            "# WirePlumber's state directory ({}), before and after the run (D529 item 6)\n# Before\n{}# After\n{}# \
             Changes\n{}\n",
            if opts.rehearse { "the owned instance's" } else { "the user's" },
            physical::render(&before),
            physical::render(&after),
            if changes.is_empty() { "none".to_string() } else { changes.join("\n") }
        ),
    )?;
    if let Some(mut i) = inst {
        let stop = i.stop();
        if !stop.leaked.is_empty() {
            state.status = Status::Fail;
            state.details.push(format!("the owned instance left {} process(es) behind", stop.leaked.len()));
        }
    }
    outcomes.push(state);
    let mut sums = String::new();
    for p in &captures {
        if p.is_file() {
            sums.push_str(&format!(
                "{}  {}\n",
                corpus::sha256(p)?,
                p.file_name().unwrap_or_default().to_string_lossy()
            ));
        }
    }
    util::write(&dir.join("captures-SHA256SUMS.txt"), &sums)?;
    let plan = (!opts.rehearse).then(|| {
        let mut plan: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for c in cases {
            if let Some(d) = &c.host.physical_evidence {
                plan.entry(d.clone()).or_default().push(c.name.clone());
            }
        }
        plan
    });
    Ok((outcomes, plan))
}

/// The cases a run takes: the M9 cases declaring `profile`, or the named
/// ones, each of which must declare it.
pub fn select<'a>(all: &'a [Case], profile: Profile, only: &[String]) -> Result<Vec<&'a Case>> {
    if only.is_empty() {
        return Ok(all.iter().filter(|c| c.since >= 9 && c.host.profiles.contains(&profile)).collect());
    }
    oracle::check_names(all, only)?;
    let picked: Vec<&Case> = all.iter().filter(|c| only.contains(&c.name)).collect();
    match picked.iter().find(|c| !c.host.profiles.contains(&profile)) {
        Some(c) => Err(format!(
            "{} does not declare the {} profile (profiles = {})",
            c.name,
            profile.name(),
            c.host.profiles.iter().map(|p| p.name()).collect::<Vec<_>>().join(" ")
        )),
        None => Ok(picked),
    }
}

pub fn run(root: &Path, args: &[String]) -> Result<()> {
    let opts = parse_options(args)?;
    let profile = opts.profile.expect("checked by parse_options");
    let out = root.join(OUT_DIR).join(profile.name());
    // This directory belongs to the command: replaced on each run.
    let _ = std::fs::remove_dir_all(&out);
    std::fs::create_dir_all(out.join("logs")).map_err(|e| e.to_string())?;
    let mut log = CommandLog { path: out.join("commands.jsonl"), text: String::new() };
    let mut availability = probe(profile, &opts);
    let mut outcomes = Vec::new();
    let mut owned_sink = false;
    let mut evidence_plan = None;

    if profile == Profile::UnitMock {
        if !opts.only.is_empty() {
            return Err("m9-check: unit-mock takes no case names".into());
        }
        for pkg in UNIT_PACKAGES {
            outcomes.push(unit_package(root, &out, pkg, &mut log)?);
        }
    } else {
        let all = oracle::load_cases(root, &[])?;
        let cases = select(&all, profile, &opts.only)?;
        // `audio-loopback` has its host tests even before a guest case
        // declares it (D476 item 1).
        if cases.is_empty() && profile != Profile::AudioLoopback {
            return Err(format!("m9-check: no M9 case declares the {} profile", profile.name()));
        }
        let release = |c: &Case| c.host.release.contains(&profile);
        if profile == Profile::NativeWindows {
            for c in &cases {
                let dir = opts.evidence.clone().or_else(|| c.host.windows_evidence.clone());
                outcomes.push(match dir {
                    Some(d) => replay_native(root, c, &d, release(c)),
                    None => {
                        let mut o = Outcome::new(&c.name, Status::NotRun, Execution::None, release(c));
                        o.details.push("no recorded native Windows run (windows-evidence)".into());
                        o
                    }
                });
            }
        } else if profile == Profile::AudioLoopback {
            outcomes = audio_loopback(root, &out, &cases, &availability, &mut log, &mut owned_sink)?;
        } else if profile == Profile::PhysicalAudio {
            (outcomes, evidence_plan) = physical_audio(root, &out, &cases, &availability, &opts, &mut log)?;
            owned_sink = opts.rehearse;
        } else {
            // Start what the profile needs; a failure to start makes it absent.
            let mut compositor = None;
            if let (Profile::NestedWayland, Availability::Available(_)) = (profile, &availability) {
                let program = on_path("cosmic-comp").expect("probe found it");
                // minwine is Wayland-only (D217): no Xwayland, so the nested
                // instance leaves no /tmp/.X11-unix socket or lock behind.
                match start_compositor(&program, &["--no-xwayland"], &out.join("compositor"), COMPOSITOR_START) {
                    Ok(c) => compositor = Some(c),
                    Err(e) => availability = Availability::Absent(e),
                }
            }
            if let Availability::Absent(why) = &availability {
                for c in &cases {
                    let mut o = Outcome::new(&c.name, profile.absent_status(), Execution::None, release(c));
                    o.details.push(why.clone());
                    outcomes.push(o);
                }
            } else {
                let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
                util::run(Command::new(&cargo).current_dir(root).args(["build", "-q", "-p", "cli"]))?;
                let minwine = root.join("target/debug/minwine");
                let (env_remove, env_set) = match (&compositor, profile) {
                    (Some(c), _) => (
                        DISPLAY_VARS.iter().map(|s| s.to_string()).collect(),
                        vec![
                            ("XDG_RUNTIME_DIR".to_string(), c.runtime.display().to_string()),
                            ("WAYLAND_DISPLAY".to_string(), c.display.clone()),
                        ],
                    ),
                    (None, Profile::PhysicalDesktop) => (Vec::new(), Vec::new()),
                    (None, _) => (DISPLAY_VARS.iter().map(|s| s.to_string()).collect(), Vec::new()),
                };
                for c in &cases {
                    let exec = Exec {
                        outs: out.join("cases").join(&c.name),
                        env_remove: env_remove.clone(),
                        env_set: env_set.clone(),
                        keep_prefix: false,
                    };
                    let grabs = compositor.as_ref().and_then(|_| start_captures(c, &exec));
                    let mut o = local_case(root, &minwine, c, &exec, release(c), &mut log);
                    if let Some(grabs) = grabs {
                        let reference = opts.reference.as_ref().map(|r| Path::new(r).join(&c.name));
                        judge_captures(&mut o, grabs, reference.as_deref());
                    }
                    outcomes.push(o);
                }
            }
            drop(compositor);
        }
    }

    let results = render_results(profile, &availability, &outcomes);
    util::write(&out.join("results.json"), &results)?;
    util::write(&out.join("environment.json"), &environment(root, &out, profile, &availability, owned_sink)?)?;
    if let Some(plan) = evidence_plan {
        let dirs: Vec<String> = plan.keys().cloned().collect();
        let n = physical::next_run(root, &dirs);
        for d in physical::file_evidence(root, &out, &plan, n)? {
            println!("physical-audio: run r{n} filed in {d}");
        }
    }
    let mut sorted: Vec<&Outcome> = outcomes.iter().collect();
    sorted.sort_by(|a, b| a.case.cmp(&b.case));
    for o in sorted {
        println!("{}: {} ({})", o.case, o.status.name(), o.execution.name());
        for d in &o.details {
            println!("  {d}");
        }
    }
    let v = verdict(&outcomes);
    println!("m9-check {}: {} (results in {})", profile.name(), v.name(), rel(root, &out.join("results.json")));
    match v {
        Verdict::Pass => Ok(()),
        Verdict::Fail => Err(format!("m9-check {}: fail", profile.name())),
        Verdict::Incomplete => Err(format!(
            "m9-check {}: incomplete; skipped or not-run results are not a pass for a release profile",
            profile.name()
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::corpus::Source;
    use crate::oracle::HostMeta;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("minwine-m9check-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir.canonicalize().unwrap()
    }

    fn outcome(case: &str, status: Status, release: bool) -> Outcome {
        Outcome::new(case, status, Execution::Local, release)
    }

    fn case(name: &str, oracle: bool, host: HostMeta) -> Case {
        Case {
            name: name.into(),
            dir: PathBuf::new(),
            exe: format!("{name}.exe"),
            since: 9,
            args: Vec::new(),
            stdin: None,
            compare: ["exit", "stdout", "stderr"].map(String::from).to_vec(),
            oracle,
            golden_of: None,
            golden_lines: Vec::new(),
            files: Vec::new(),
            source: Source::GuestProgs,
            inputs: Vec::new(),
            timeout: conformance::CASE_TIMEOUT,
            host,
            expect_exit: None,
            host_env: Vec::new(),
            stderr_has: Vec::new(),
            xfail: Vec::new(),
            second_launch: None,
            stderr_lacks: Vec::new(),
            audio: Default::default(),
            captures: Vec::new(),
            serial: false,
        }
    }

    #[test]
    fn profiles_round_trip_and_unknown_names_fail() {
        for p in Profile::ALL {
            assert_eq!(Profile::parse(p.name()).unwrap(), p);
            assert!(!p.capabilities().is_empty());
        }
        assert!(Profile::parse("gui-wayland").is_err());
    }

    #[test]
    fn skip_fail_and_timeout_are_distinct() {
        use Status::*;
        let names: Vec<&str> = Status::ALL.iter().map(|s| s.name()).collect();
        assert_eq!(names, ["pass", "fail", "timeout", "error", "skip-feature-absent", "not-run"]);
        // A failure of any kind wins.
        for bad in [Fail, Timeout, Error] {
            assert_eq!(verdict(&[outcome("a", Pass, true), outcome("b", bad, false)]), Verdict::Fail);
        }
        // Absence on a release profile is never a pass.
        assert_eq!(verdict(&[outcome("a", Pass, true), outcome("b", SkipFeatureAbsent, true)]), Verdict::Incomplete);
        assert_eq!(verdict(&[outcome("a", NotRun, true)]), Verdict::Incomplete);
        // Absence outside the release profiles does not block, but nothing
        // run at all is not a pass either.
        assert_eq!(verdict(&[outcome("a", Pass, true), outcome("b", SkipFeatureAbsent, false)]), Verdict::Pass);
        assert_eq!(verdict(&[outcome("a", SkipFeatureAbsent, false)]), Verdict::Incomplete);
        assert_eq!(verdict(&[]), Verdict::Incomplete);
        assert_eq!(Profile::NestedWayland.absent_status(), SkipFeatureAbsent);
        assert_eq!(Profile::NativeWindows.absent_status(), NotRun);
        assert_eq!(Profile::PhysicalDesktop.absent_status(), NotRun);
    }

    #[test]
    fn json_is_escaped_and_deterministic() {
        let v = Json::obj(&[
            ("s", Json::str("a\"b\\c\nd\u{1}")),
            ("n", Json::Num(-3)),
            ("e", Json::Arr(Vec::new())),
            ("o", Json::obj(&[("t", Json::Bool(true)), ("z", Json::Null)])),
        ]);
        assert_eq!(
            v.render(),
            "{\n  \"s\": \"a\\\"b\\\\c\\nd\\u0001\",\n  \"n\": -3,\n  \"e\": [],\n  \"o\": {\n    \"t\": true,\n    \"z\": null\n  }\n}\n"
        );
        assert_eq!(Json::obj(&[("a", Json::strs(&["x", "y"]))]).render_line(), "{\"a\": [\"x\", \"y\"]}\n");
    }

    #[test]
    fn results_render_the_same_whatever_the_order() {
        let mut a = outcome("b", Status::Pass, true);
        a.fields.push(("exit".into(), Json::str("0")));
        let b = outcome("a", Status::SkipFeatureAbsent, true);
        let avail = Availability::Absent("why".into());
        let one = render_results(Profile::NestedWayland, &avail, &[a.clone(), b.clone()]);
        let two = render_results(Profile::NestedWayland, &avail, &[b, a]);
        assert_eq!(one, two);
        assert!(one.contains("\"schema\": \"minwine-m9-results/1\""));
        assert!(one.contains("\"verdict\": \"incomplete\""));
        assert!(one.contains("\"skip-feature-absent\": 1"));
        assert!(one.find("\"case\": \"a\"").unwrap() < one.find("\"case\": \"b\"").unwrap());
    }

    #[test]
    fn options_need_a_profile_and_scope_evidence() {
        let s = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert!(parse_options(&s(&[])).is_err());
        assert!(parse_options(&s(&["--profile", "nope"])).is_err());
        assert!(parse_options(&s(&["--profile", "no-display", "--bogus"])).is_err());
        let o = parse_options(&s(&["--profile", "nested-wayland", "--start-compositor", "m9_window"])).unwrap();
        assert_eq!(o.profile, Some(Profile::NestedWayland));
        assert!(o.start_compositor && !o.allow_physical_desktop);
        assert_eq!(o.only, vec!["m9_window"]);
        assert!(parse_options(&s(&["--profile", "no-display", "--evidence", "d", "c"])).is_err());
        assert!(parse_options(&s(&["--profile", "native-windows", "--evidence", "d"])).is_err());
        assert!(parse_options(&s(&["--profile", "native-windows", "--evidence", "d", "c"])).is_ok());
        let o = parse_options(&s(&["--profile", "nested-wayland", "--reference", "r"])).unwrap();
        assert_eq!(o.reference.as_deref(), Some("r"));
        assert!(parse_options(&s(&["--profile", "no-display", "--reference", "r"])).is_err());
        assert!(parse_options(&s(&["--profile", "nested-wayland", "--reference"])).is_err());
    }

    #[test]
    fn physical_audio_options_are_scoped_and_need_both_nodes() {
        let s = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let full = ["--profile", "physical-audio", "--allow-physical-audio", "--sink", "out", "--source", "in"];
        let o = parse_options(&s(&full)).unwrap();
        assert!(o.allow_physical_audio && !o.rehearse);
        assert_eq!((o.sink.as_deref(), o.source.as_deref(), o.sink_port), (Some("out"), Some("in"), None));
        let o = parse_options(&s(&[&full[..], &["--sink-port", "a", "--source-port", "b"]].concat())).unwrap();
        assert_eq!((o.sink_port.as_deref(), o.source_port.as_deref()), (Some("a"), Some("b")));
        assert!(parse_options(&s(&full[..5])).is_err(), "--source is required");
        assert!(parse_options(&s(&["--profile", "audio-loopback", "--sink", "out"])).is_err(), "only physical-audio");
        assert!(parse_options(&s(&["--profile", "physical-audio", "--rehearse"])).is_ok());
        assert!(parse_options(&s(&["--profile", "physical-audio", "--rehearse", "--sink", "out"])).is_err());
        // Without the flag the profile is absent, and never a pass.
        let o = parse_options(&s(&["--profile", "physical-audio"])).unwrap();
        if physical::TOOLS.iter().all(|t| on_path(t).is_some()) {
            match probe(Profile::PhysicalAudio, &o) {
                Availability::Absent(why) => assert!(why.contains("--allow-physical-audio"), "{why}"),
                other => panic!("{other:?}"),
            }
        }
        assert_eq!(Profile::PhysicalAudio.absent_status(), Status::NotRun);
    }

    #[test]
    fn nested_profile_is_absent_without_consent() {
        let opts = Options::default();
        if on_path("cosmic-comp").is_some() {
            match probe(Profile::NestedWayland, &opts) {
                Availability::Absent(why) => assert!(why.contains("--start-compositor")),
                other => panic!("{other:?}"),
            }
        }
        // Absent only when a tool is missing; never started by a probe.
        assert_eq!(
            matches!(probe(Profile::AudioLoopback, &opts), Availability::Absent(_)),
            !loopback::missing_tools().is_empty()
        );
        assert!(matches!(probe(Profile::UnitMock, &opts), Availability::Available(_)));
        if std::env::var_os("WAYLAND_DISPLAY").is_some() {
            assert!(matches!(probe(Profile::PhysicalDesktop, &opts), Availability::Absent(_)));
        }
    }

    fn script(dir: &Path, name: &str, body: &str) -> PathBuf {
        let p = dir.join(name);
        std::fs::write(&p, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
        p
    }

    #[test]
    fn owned_compositor_starts_in_its_directory_and_is_cleaned_up() {
        let dir = scratch("compositor");
        let bin = scratch("compositor-bin");
        // A stand-in: creates its socket name in the runtime directory it was
        // given, and leaves a child behind in its process group.
        let fake = script(&bin, "fake-comp", ": > \"$XDG_RUNTIME_DIR/wayland-7\"\nsleep 30 &\nexec sleep 30");
        let comp = start_compositor(&fake, &[], &dir, Duration::from_secs(10)).unwrap();
        assert_eq!(comp.display, "wayland-7");
        // Inside `dir` unless the socket's path would be too long there.
        let fits = dir.join("runtime/wayland-99").as_os_str().len() <= SOCKET_PATH_MAX;
        assert_eq!(comp.runtime.starts_with(&dir), fits);
        assert_eq!(std::fs::metadata(&comp.runtime).unwrap().permissions().mode() & 0o777, 0o700);
        let runtime = comp.runtime.clone();
        let pgid = comp.pgid;
        let deadline = Instant::now() + Duration::from_secs(5);
        while conformance::group_members(pgid).len() < 2 && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(conformance::group_members(pgid).len(), 2, "the stand-in and its child");
        drop(comp);
        assert!(conformance::group_members(pgid).is_empty(), "no process outlives the compositor");
        assert_eq!(runtime.exists(), fits, "a temporary runtime directory goes with the compositor");

        let early = script(&bin, "early-exit", "exit 3");
        let e = start_compositor(&early, &[], &dir, Duration::from_secs(10)).err().unwrap();
        assert!(e.contains("exited before creating a socket"), "{e}");
        let silent = script(&bin, "silent", "exec sleep 30");
        let e = start_compositor(&silent, &[], &dir, Duration::from_secs(1)).err().unwrap();
        assert!(e.contains("created no Wayland socket"), "{e}");
        std::fs::remove_dir_all(dir).unwrap();
        std::fs::remove_dir_all(bin).unwrap();
    }

    #[test]
    fn absolute_values_are_found() {
        assert!(absolute_values(b"m9 window: pass\nmatches: yes\n").is_empty());
        assert_eq!(absolute_values(b"hwnd=0x00000000000a01b2 x\n"), vec!["0x00000000000a01b2"]);
        assert!(absolute_values(b"code 0x1234\n").is_empty(), "short constants are fine");
    }

    #[test]
    fn build_captures_are_parsed() {
        let text = "\nMicrosoft Windows [Version 10.0.26300.9457]\n\nHKEY_LOCAL_MACHINE\\x\n    CurrentBuild    REG_SZ    26300\n\n    UBR    REG_DWORD    0x24f1\n";
        assert_eq!(
            parse_build_capture(text).unwrap(),
            ("10.0.26300.9457".to_string(), "26300".to_string(), "9457".to_string())
        );
        assert!(parse_build_capture("no version").is_err());
    }

    /// A self-contained evidence directory under `root`.
    fn evidence(root: &Path, exit: &str, stdout: &str, build: &str) -> String {
        let dir = root.join("ev");
        std::fs::create_dir_all(&dir).unwrap();
        let files = [
            (
                "winver.txt",
                format!(
                    "Microsoft Windows [Version 10.0.{build}.9457]\n    CurrentBuild    REG_SZ    {build}\n    UBR    REG_DWORD    0x24f1\n"
                ),
            ),
            ("run.cmd", "@echo off\n".to_string()),
            ("out.txt", stdout.to_string()),
            ("err.txt", String::new()),
            ("exit.txt", format!("exit={exit} \n")),
        ];
        let mut sums = String::new();
        for (name, body) in &files {
            std::fs::write(dir.join(name), body).unwrap();
            sums.push_str(&format!("{}  {name}\n", corpus::sha256(&dir.join(name)).unwrap()));
        }
        sums.push_str(&format!("{}  t.exe\n", "ab".repeat(32)));
        std::fs::write(dir.join("SHA256SUMS"), sums).unwrap();
        std::fs::write(
            dir.join("observation.txt"),
            format!(
                "schema = {OBSERVATION_SCHEMA}\ncase = t\nhost = test VM\nrecorded = 2026-11-09\n\
                 os-version = 10.0.26300.9457\nos-build = 26300\nos-ubr = 9457\nproduct = Windows\n\
                 build-capture = winver.txt\nsource = tests/guest-progs/t.c\nsource-revision = 0123abc\n\
                 source-revision-basis = test\nexe = t.exe\nexe-sha256 = {}\nrunner = run.cmd\n\
                 stdout = out.txt\nstderr = err.txt\nexit = exit.txt\nnot-retained = t.exe\n\
                 assert = WM_NCCREATE precedes WM_CREATE\n",
                "ab".repeat(32)
            ),
        )
        .unwrap();
        "ev".into()
    }

    #[test]
    fn native_replay_passes_fails_and_rejects_inconsistent_evidence() {
        let host = HostMeta {
            profiles: vec![Profile::NativeWindows],
            release: vec![Profile::NativeWindows],
            windows_evidence: None,
            physical_evidence: None,
        };
        let c = case("t", false, host);

        let root = scratch("replay-pass");
        let dir = evidence(&root, "0", "t: pass\n", "26300");
        let o = replay_native(&root, &c, &dir, true);
        assert_eq!((o.status, o.execution), (Status::Pass, Execution::Recorded), "{:?}", o.details);
        // Deterministic replay: the same evidence renders the same bytes.
        let avail = Availability::Available("recorded".into());
        let first = render_results(Profile::NativeWindows, &avail, &[o]);
        let again = render_results(Profile::NativeWindows, &avail, &[replay_native(&root, &c, &dir, true)]);
        assert_eq!(first, again);
        assert!(first.contains("\"os_build\": \"26300\"") && first.contains("\"source_revision\": \"0123abc\""));

        let root = scratch("replay-fail");
        let dir = evidence(&root, "1", "t: FAIL\n", "26300");
        assert_eq!(replay_native(&root, &c, &dir, true).status, Status::Fail);

        // The build capture contradicts the observation.
        let root = scratch("replay-build");
        let dir = evidence(&root, "0", "t: pass\n", "19045");
        assert_eq!(replay_native(&root, &c, &dir, true).status, Status::Error);

        // A file changed after hashing.
        let root = scratch("replay-hash");
        let dir = evidence(&root, "0", "t: pass\n", "26300");
        std::fs::write(root.join("ev/out.txt"), "t: pass, edited\n").unwrap();
        let o = replay_native(&root, &c, &dir, true);
        assert_eq!(o.status, Status::Error);
        assert!(o.details[0].contains("sha256"), "{:?}", o.details);

        // Evidence for another case.
        let other = case("u", false, HostMeta::default());
        assert_eq!(replay_native(&root, &other, &dir, true).status, Status::Error);
        for d in ["replay-pass", "replay-fail", "replay-build", "replay-hash"] {
            let _ = std::fs::remove_dir_all(
                std::env::temp_dir().join(format!("minwine-m9check-{d}-{}", std::process::id())),
            );
        }
    }

    #[test]
    fn native_replay_reads_a_per_case_observation_first() {
        let host = HostMeta {
            profiles: vec![Profile::NativeWindows],
            release: vec![Profile::NativeWindows],
            windows_evidence: None,
            physical_evidence: None,
        };
        let t = case("t", false, host.clone());
        let u = Case { exe: "t.exe".into(), ..case("u", false, host) };
        let root = scratch("replay-per-case");
        let dir = evidence(&root, "0", "t: pass\n", "26300");
        let ev = root.join(&dir);
        let shared = std::fs::read_to_string(ev.join("observation.txt")).unwrap();
        // Without its own file, u reads observation.txt, which is t's.
        assert_eq!(replay_native(&root, &u, &dir, true).status, Status::Error);
        // u's own file wins; t still reads observation.txt.
        std::fs::write(ev.join("observation-u.txt"), shared.replace("case = t", "case = u")).unwrap();
        let o = replay_native(&root, &u, &dir, true);
        assert_eq!(o.status, Status::Pass, "{:?}", o.details);
        assert_eq!(replay_native(&root, &t, &dir, true).status, Status::Pass);
        // t's own file is read in preference to observation.txt, even when wrong.
        std::fs::write(ev.join("observation-t.txt"), shared.replace("case = t", "case = u")).unwrap();
        let o = replay_native(&root, &t, &dir, true);
        assert_eq!(o.status, Status::Error);
        assert!(o.details[0].contains("for case u"), "{:?}", o.details);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn native_replay_accepts_the_expected_exit_code() {
        let host = HostMeta {
            profiles: vec![Profile::NativeWindows],
            release: vec![Profile::NativeWindows],
            windows_evidence: None,
            physical_evidence: None,
        };
        let plain = case("t", false, host.clone());
        let expecting = Case { expect_exit: Some(0xE042_4200), ..case("t", false, host.clone()) };
        let zero = Case { expect_exit: Some(0), ..case("t", false, host) };
        let unhandled = "t unhandled: raising\n";

        // cmd records 0xE0424200 as the signed -532528640.
        let root = scratch("replay-expect");
        let dir = evidence(&root, "-532528640", unhandled, "26300");
        let o = replay_native(&root, &expecting, &dir, true);
        assert_eq!(o.status, Status::Pass, "{:?}", o.details);
        let o = replay_native(&root, &plain, &dir, true);
        assert_eq!(o.status, Status::Fail, "without expect-exit, exit 0 is required");
        assert!(o.details[0].contains("must exit 0"), "{:?}", o.details);
        assert_eq!(replay_native(&root, &zero, &dir, true).status, Status::Fail);
        // The unsigned spelling is not what cmd writes.
        let root = scratch("replay-expect-unsigned");
        let dir = evidence(&root, "3762438656", unhandled, "26300");
        assert_eq!(replay_native(&root, &expecting, &dir, true).status, Status::Fail);
        // Exit 0 when the code was expected: a failure that names both.
        let root = scratch("replay-expect-zero");
        let dir = evidence(&root, "0", unhandled, "26300");
        let o = replay_native(&root, &expecting, &dir, true);
        assert_eq!(o.status, Status::Fail);
        assert!(o.details[0].contains("0xE0424200") && o.details[0].contains("-532528640"), "{:?}", o.details);
        assert_eq!(replay_native(&root, &zero, &dir, true).status, Status::Pass, "expect-exit = 0 is the default");
        assert_eq!(replay_native(&root, &plain, &dir, true).status, Status::Pass);
        for d in ["replay-expect", "replay-expect-unsigned", "replay-expect-zero"] {
            let _ = std::fs::remove_dir_all(
                std::env::temp_dir().join(format!("minwine-m9check-{d}-{}", std::process::id())),
            );
        }
    }

    #[test]
    fn native_replay_skips_stderr_lines_and_says_so() {
        let host = HostMeta {
            profiles: vec![Profile::AudioLoopback, Profile::NativeWindows],
            release: vec![Profile::AudioLoopback, Profile::NativeWindows],
            windows_evidence: None,
            physical_evidence: None,
        };
        let c = Case {
            stderr_has: vec!["minwine[guest]: restriction winmm-acm absent: waveOutOpen".into()],
            stderr_lacks: vec!["minwine[guest]: winmm:".into()],
            ..case("t", false, host.clone())
        };
        // A pass stays a pass: the lines are listed as not applied (D521).
        let root = scratch("replay-stderr");
        let dir = evidence(&root, "0", "t: pass\n", "26300");
        let o = replay_native(&root, &c, &dir, true);
        assert_eq!(o.status, Status::Pass, "{:?}", o.details);
        assert_eq!(o.details, vec![STDERR_NOT_APPLIED.to_string()]);
        let text = render_results(Profile::NativeWindows, &Availability::Available("recorded".into()), &[o]);
        assert!(text.contains("\"not_applied\": ["), "{text}");
        assert!(text.contains("stderr-has = minwine[guest]: restriction winmm-acm absent: waveOutOpen"));
        assert!(text.contains("stderr-lacks = minwine[guest]: winmm:"));
        // The note never decides the status: a failed run still fails.
        let root = scratch("replay-stderr-fail");
        let dir = evidence(&root, "1", "t: FAIL\n", "26300");
        let o = replay_native(&root, &c, &dir, true);
        assert_eq!(o.status, Status::Fail);
        assert!(o.details.contains(&STDERR_NOT_APPLIED.to_string()), "{:?}", o.details);
        // A case without stderr lines gets neither the note nor the field.
        let plain = replay_native(&root, &case("t", false, host), &dir, true);
        assert!(!plain.details.iter().any(|d| d == STDERR_NOT_APPLIED));
        assert!(!plain.fields.iter().any(|(k, _)| k == "not_applied"));
        for d in ["replay-stderr", "replay-stderr-fail"] {
            let _ = std::fs::remove_dir_all(
                std::env::temp_dir().join(format!("minwine-m9check-{d}-{}", std::process::id())),
            );
        }
    }

    /// The audio cases that claim native runs (D521) replay as recorded
    /// passes with their stderr lines not applied.
    #[test]
    fn audio_cases_with_stderr_lines_replay_their_native_runs() {
        let root = util::root();
        let names =
            ["m9_mmdevice", "m9_wasapi_activate", "m9_wasapi_capture", "m9_waveout", "m9_winmm", "m9_winmm_nodevice"]
                .map(String::from)
                .to_vec();
        let cases = oracle::load_cases(&root, &names).unwrap();
        assert_eq!(cases.len(), names.len());
        for c in &cases {
            assert!(!c.stderr_has.is_empty() || !c.stderr_lacks.is_empty(), "{}", c.name);
            assert!(c.host.release.contains(&Profile::NativeWindows), "{}", c.name);
            let dir = c.host.windows_evidence.clone().unwrap_or_else(|| panic!("{} claims no run", c.name));
            let o = replay_native(&root, c, &dir, true);
            assert_eq!((o.status, o.execution), (Status::Pass, Execution::Recorded), "{}: {:?}", c.name, o.details);
            assert_eq!(o.details, vec![STDERR_NOT_APPLIED.to_string()], "{}", c.name);
        }
    }

    #[test]
    fn task04_windows_evidence_replays_as_a_recorded_pass() {
        let root = util::root();
        let cases = oracle::load_cases(&root, &["m9_window".to_string()]).unwrap();
        let c = &cases[0];
        let dir = c.host.windows_evidence.clone().unwrap();
        let o = replay_native(&root, c, &dir, c.host.release.contains(&Profile::NativeWindows));
        assert_eq!(o.status, Status::Pass, "{:?}", o.details);
        assert_eq!(o.execution, Execution::Recorded);
        assert!(o.release_required);
        let text = render_results(Profile::NativeWindows, &probe(Profile::NativeWindows, &Options::default()), &[o]);
        assert!(text.contains("\"os_version\": \"10.0.26300.9457\""));
        assert!(text.contains("\"verdict\": \"pass\""));
    }

    #[test]
    fn selection_takes_declared_m9_cases_and_checks_named_ones() {
        let nested = HostMeta {
            profiles: vec![Profile::NestedWayland],
            release: Vec::new(),
            windows_evidence: None,
            physical_evidence: None,
        };
        let mut old = case("old", true, HostMeta::default());
        old.since = 8;
        let all = vec![case("w", false, nested), case("n", false, HostMeta::default()), old];
        let names = |v: Vec<&Case>| v.iter().map(|c| c.name.clone()).collect::<Vec<_>>();
        assert_eq!(names(select(&all, Profile::NestedWayland, &[]).unwrap()), ["w"]);
        assert_eq!(names(select(&all, Profile::NoDisplay, &[]).unwrap()), ["n"], "M8 cases stay with conformance");
        assert_eq!(names(select(&all, Profile::NoDisplay, &["old".into()]).unwrap()), ["old"]);
        assert!(select(&all, Profile::NoDisplay, &["w".into()]).is_err(), "w does not declare no-display");
        assert!(select(&all, Profile::NoDisplay, &["missing".into()]).is_err());
    }
}
