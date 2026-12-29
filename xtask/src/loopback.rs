//! The owned PipeWire instance of the `audio-loopback` profile (M9 Task 31,
//! D470, D476), and the recorder and injector that run inside it.
//!
//! - The instance is a `pipewire` and a `wireplumber` started here, in
//!   fresh directories under the profile's output folder, with the user's
//!   session variables removed: two null sinks (`minwine test sink`,
//!   `minwine mic feed`) and a loopback microphone (`minwine test mic`), no
//!   hardware monitor, no D-Bus. It never joins the user's session.
//! - Every process started here is in a process group of its own and is
//!   stopped by its exact PID: SIGTERM, then SIGKILL after 5 s. A process
//!   left in the group afterwards is a leak, killed by its exact PID.
//! - The recorder is `pw-record --raw` on the sink's monitor; the injector
//!   is `pw-cat -p --raw` into the microphone feed. Both use 32-bit float
//!   stereo at 48000 Hz ([`tone::RATE`]).
//! - A case's `audio-hotplug` actions add and remove `minwine hotplug sink`
//!   with `pw-cli`, and its `audio-default` actions make a sink the default
//!   with `pw-metadata`, inside the instance, at their times (D491, D495).

use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crate::conformance::{self, Ended};
use crate::tone::{self, AudioCase, Channel, Tone};
use crate::util::{self, Result};

/// What the profile runs; all must be on `PATH` (D476 item 2, D495).
pub const TOOLS: [&str; 7] = ["pipewire", "wireplumber", "pw-cli", "pw-record", "pw-cat", "wpctl", "pw-metadata"];
/// A Unix socket path, with its final NUL, must fit in this many bytes.
pub const SOCKET_LIMIT: usize = 108;
/// How long the instance may take to list its nodes.
const READY: Duration = Duration::from_secs(15);
/// How long a process has between SIGTERM and SIGKILL.
const STOP_GRACE: Duration = Duration::from_secs(5);
/// Added to a case's `audio-record-ms`.
pub const RECORD_MARGIN_MS: u32 = 1000;
/// Silence after an injected or played tone: `pw-cat` exits before its
/// last quantum is played (D476 item 4).
pub const TAIL_MS: u32 = 200;
/// Where captures, generated signals and their hashes go (D470).
pub const EVIDENCE_DIR: &str = "target/m9/task-31/loopback";
/// The sink whose monitor is recorded.
pub const SINK: &str = "minwine-test-sink";
/// The sink feeding the loopback microphone.
pub const MIC_FEED: &str = "minwine-mic-feed";
/// The loopback microphone.
pub const MIC: &str = "minwine-test-mic";
/// The sink `audio-hotplug` adds and removes (D491).
pub const HOTPLUG_SINK: &str = "minwine-hotplug-sink";
/// How long one `pw-cli` of a hotplug action, or one `pw-metadata` of a
/// default action, may take.
const HOTPLUG_LIMIT: Duration = Duration::from_secs(5);
/// The variables removed from everything run in the instance (D470).
pub const CLEARED: [&str; 6] =
    ["DBUS_SESSION_BUS_ADDRESS", "PULSE_SERVER", "PIPEWIRE_REMOTE", "WAYLAND_DISPLAY", "WAYLAND_SOCKET", "DISPLAY"];

/// The `pipewire.conf.d` fragment: two null sinks at 48000 Hz and the
/// loopback microphone fed from the second (D470).
const PIPEWIRE_CONF: &str = r#"# minwine audio-loopback instance (D470): two null sinks and a loopback mic.
context.objects = [
  { factory = adapter args = { factory.name = support.null-audio-sink node.name = "minwine-test-sink" node.description = "minwine test sink" media.class = "Audio/Sink" audio.position = [ FL FR ] audio.rate = 48000 monitor.channel-volumes = true } }
  { factory = adapter args = { factory.name = support.null-audio-sink node.name = "minwine-mic-feed" node.description = "minwine mic feed" media.class = "Audio/Sink" audio.position = [ FL FR ] audio.rate = 48000 monitor.channel-volumes = true } }
]
context.modules = [
  { name = libpipewire-module-loopback
    args = {
      node.description = "minwine test mic"
      audio.position = [ FL FR ]
      capture.props = {
        node.name = "minwine-test-mic-capture"
        stream.capture.sink = true
        target.object = "minwine-mic-feed"
        node.passive = true
        node.dont-reconnect = true
      }
      playback.props = {
        node.name = "minwine-test-mic"
        node.description = "minwine test mic"
        media.class = "Audio/Source"
        audio.position = [ FL FR ]
      }
    }
  }
]
"#;

/// The `wireplumber.conf.d` fragment: every hardware monitor and session
/// support feature off (D470).
const WIREPLUMBER_CONF: &str = r#"# minwine audio-loopback instance (D470): no hardware, no D-Bus.
wireplumber.profiles = {
  main = {
    monitor.alsa = disabled
    monitor.alsa-midi = disabled
    monitor.bluez = disabled
    monitor.bluez-midi = disabled
    monitor.v4l2 = disabled
    monitor.libcamera = disabled
    support.dbus = disabled
    support.reserve-device = disabled
    support.logind = disabled
    monitor.bluez.seat-monitoring = disabled
  }
}
"#;

/// The tools of [`TOOLS`] not on `PATH`.
pub fn missing_tools() -> Vec<&'static str> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    TOOLS.into_iter().filter(|t| !std::env::split_paths(&path).any(|d| d.join(t).is_file())).collect()
}

/// A process started here, in a process group of its own.
pub struct Owned {
    child: Child,
    pgid: u32,
    name: String,
}

/// How an owned process was stopped.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Stopped {
    /// It was still running 5 s after SIGTERM and was killed.
    pub forced: bool,
    /// Processes left in its group, killed by their exact PIDs.
    pub leaked: Vec<u32>,
}

fn spawn(cmd: &mut Command, name: &str, log: &Path) -> Result<Owned> {
    let file = std::fs::File::create(log).map_err(|e| format!("{}: {e}", log.display()))?;
    let child = cmd
        .stdin(Stdio::null())
        .stdout(file.try_clone().map_err(|e| e.to_string())?)
        .stderr(file)
        .process_group(0)
        .spawn()
        .map_err(|e| format!("{name}: {e}"))?;
    let pgid = child.id();
    Ok(Owned { child, pgid, name: name.into() })
}

impl Owned {
    /// Whether it has exited.
    fn exited(&mut self) -> bool {
        !matches!(self.child.try_wait(), Ok(None))
    }

    /// Wait up to `limit` for it to exit by itself.
    fn wait(&mut self, limit: Duration) -> Option<std::process::ExitStatus> {
        let start = Instant::now();
        loop {
            if let Ok(Some(st)) = self.child.try_wait() {
                return Some(st);
            }
            if start.elapsed() > limit {
                return None;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// SIGTERM, then SIGKILL after [`STOP_GRACE`], each by its exact PID;
    /// then whatever is left in its group is a leak.
    pub fn stop(&mut self) -> Stopped {
        let mut s = Stopped::default();
        if !self.exited() {
            let pid = self.child.id().to_string();
            let _ = Command::new("kill").args(["-TERM", &pid]).stderr(Stdio::null()).status();
            if self.wait(STOP_GRACE).is_none() {
                s.forced = true;
                let _ = self.child.kill();
                let _ = self.child.wait();
            }
        }
        s.leaked = conformance::leftovers(Path::new("/nonexistent-loopback"), Some(self.pgid));
        conformance::kill_exact(&s.leaked);
        s
    }
}

/// Run `cmd` (already set up for the instance) to completion within
/// `limit`, with its output in `out`.
pub(crate) fn bounded_output(cmd: &mut Command, out: &Path, limit: Duration) -> Result<(Ended, String)> {
    let file = std::fs::File::create(out).map_err(|e| format!("{}: {e}", out.display()))?;
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(file)
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()
        .map_err(|e| format!("{cmd:?}: {e}"))?;
    let pgid = child.id();
    let ended = conformance::run_bounded(&mut child, limit)?;
    conformance::kill_exact(&conformance::group_members(pgid));
    Ok((ended, std::fs::read_to_string(out).unwrap_or_default()))
}

/// The owned PipeWire instance.
pub struct Instance {
    dir: PathBuf,
    run: PathBuf,
    config: PathBuf,
    state: PathBuf,
    data: PathBuf,
    logs: PathBuf,
    label: String,
    pipewire: Option<Owned>,
    wireplumber: Option<Owned>,
}

/// How the instance stopped.
#[derive(Debug, Default)]
pub struct InstanceStop {
    /// Names of the processes that needed SIGKILL.
    pub forced: Vec<String>,
    /// PIDs left behind, killed.
    pub leaked: Vec<u32>,
}

impl Instance {
    /// Start the instance in `dir` (replaced), with its logs copied to
    /// `logs` as `<label>-pipewire.log` and `<label>-wireplumber.log` when it
    /// stops. An `Err` says why it did not come up; whatever
    /// was started has been stopped and `dir` removed.
    pub fn start(dir: &Path, logs: &Path, label: &str) -> Result<Instance> {
        let _ = std::fs::remove_dir_all(dir);
        let mut inst = Instance {
            dir: dir.into(),
            run: dir.join("run"),
            config: dir.join("config"),
            state: dir.join("state"),
            data: dir.join("data"),
            logs: logs.into(),
            label: label.into(),
            pipewire: None,
            wireplumber: None,
        };
        let socket = inst.run.join("pipewire-0-manager");
        let len = socket.as_os_str().len();
        if len + 1 > SOCKET_LIMIT {
            return Err(format!(
                "the instance's socket path {} has {len} bytes, and a Unix socket path must fit in {SOCKET_LIMIT} \
                 bytes with its final NUL (D470); run from a shorter checkout path",
                socket.display()
            ));
        }
        for d in [&inst.run, &inst.config, &inst.state, &inst.data] {
            std::fs::create_dir_all(d).map_err(|e| format!("{}: {e}", d.display()))?;
        }
        std::fs::set_permissions(&inst.run, std::fs::Permissions::from_mode(0o700))
            .map_err(|e| format!("{}: {e}", inst.run.display()))?;
        util::write(&inst.config.join("pipewire/pipewire.conf.d/10-minwine.conf"), PIPEWIRE_CONF)?;
        util::write(&inst.config.join("wireplumber/wireplumber.conf.d/10-minwine.conf"), WIREPLUMBER_CONF)?;
        let start = Instant::now();
        inst.pipewire = Some(spawn(&mut inst.command("pipewire"), "pipewire", &dir.join("pipewire.log"))?);
        while !inst.run.join("pipewire-0").exists() {
            if inst.pipewire.as_mut().is_some_and(Owned::exited) {
                return Err(inst.not_ready("pipewire exited before creating its socket"));
            }
            if start.elapsed() > READY {
                return Err(inst.not_ready("pipewire created no socket"));
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        inst.wireplumber = Some(spawn(&mut inst.command("wireplumber"), "wireplumber", &dir.join("wireplumber.log"))?);
        loop {
            let (_, nodes) = bounded_output(
                inst.command("pw-cli").args(["ls", "Node"]),
                &dir.join("pw-cli.out"),
                Duration::from_secs(5),
            )?;
            let mut missing: Vec<&str> = [SINK, MIC_FEED, MIC]
                .into_iter()
                .filter(|n| !nodes.contains(&format!("node.name = \"{n}\"")))
                .collect();
            if missing.is_empty() {
                // WirePlumber's policy is up once it has chosen the defaults
                // the real-PipeWire tests rely on.
                for (what, node) in [("a default sink", SINK), ("a default source", MIC)] {
                    let target = if node == SINK { "@DEFAULT_AUDIO_SINK@" } else { "@DEFAULT_AUDIO_SOURCE@" };
                    let (ended, text) = bounded_output(
                        inst.command("wpctl").args(["inspect", target]),
                        &dir.join("wpctl.out"),
                        Duration::from_secs(5),
                    )?;
                    if ended != Ended::Exit(0) || !text.contains(&format!("node.name = \"{node}\"")) {
                        missing.push(what);
                    }
                }
            }
            if missing.is_empty() {
                return Ok(inst);
            }
            let exited = [("pipewire", &mut inst.pipewire), ("wireplumber", &mut inst.wireplumber)]
                .into_iter()
                .find_map(|(name, p)| p.as_mut().is_some_and(Owned::exited).then_some(name));
            if let Some(name) = exited {
                return Err(inst.not_ready(&format!("{name} exited")));
            }
            if start.elapsed() > READY {
                return Err(inst.not_ready(&format!("missing {}", missing.join(", "))));
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    /// Stop what started and say why the instance is not ready.
    fn not_ready(&mut self, why: &str) -> String {
        let stop = self.stop();
        let label = &self.label;
        format!(
            "the owned PipeWire instance did not come up within {} s: {why}; see logs/{label}-pipewire.log and \
             logs/{label}-wireplumber.log{}",
            READY.as_secs(),
            if stop.leaked.is_empty() { String::new() } else { format!("; {} process(es) leaked", stop.leaked.len()) }
        )
    }

    /// The variables set for everything run in the instance.
    pub fn env_set(&self) -> Vec<(String, String)> {
        let s = |p: &Path| p.display().to_string();
        [
            ("XDG_RUNTIME_DIR", s(&self.run)),
            ("PIPEWIRE_RUNTIME_DIR", s(&self.run)),
            ("XDG_CONFIG_HOME", s(&self.config)),
            ("XDG_STATE_HOME", s(&self.state)),
            ("XDG_DATA_HOME", s(&self.data)),
            ("MINWINE_AUDIO_LOOPBACK", s(&self.run)),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_string(), v))
        .collect()
    }

    /// WirePlumber's state directory inside the instance (D529 item 7).
    pub fn wireplumber_state(&self) -> PathBuf {
        self.state.join("wireplumber")
    }

    /// `program` with the instance's environment.
    pub fn command(&self, program: impl AsRef<std::ffi::OsStr>) -> Command {
        let mut cmd = Command::new(program);
        for k in CLEARED {
            cmd.env_remove(k);
        }
        cmd.envs(self.env_set());
        cmd.current_dir(&self.dir);
        cmd
    }

    /// Stop WirePlumber, then PipeWire, by exact PID; copy the logs; remove
    /// the directories. Idempotent.
    pub fn stop(&mut self) -> InstanceStop {
        let mut out = InstanceStop::default();
        for p in [self.wireplumber.take(), self.pipewire.take()].into_iter().flatten() {
            let mut p = p;
            let s = p.stop();
            if s.forced {
                out.forced.push(p.name.clone());
            }
            out.leaked.extend(s.leaked);
        }
        if self.dir.exists() {
            let _ = std::fs::create_dir_all(&self.logs);
            for log in ["pipewire.log", "wireplumber.log"] {
                let _ = std::fs::copy(self.dir.join(log), self.logs.join(format!("{}-{log}", self.label)));
            }
            let _ = std::fs::remove_dir_all(&self.dir);
        }
        out
    }
}

impl Drop for Instance {
    fn drop(&mut self) {
        self.stop();
    }
}

/// `pw-record`'s node properties for a sink's monitor and for a source.
const RECORD_MONITOR_PROPS: &str = "{ stream.capture.sink = true node.dont-reconnect = true }";
const RECORD_PROPS: &str = "{ node.dont-reconnect = true }";

/// A running `pw-record`.
pub struct Recorder {
    owned: Owned,
    pub path: PathBuf,
}

impl Recorder {
    /// Record `target` to `path`: the monitor of a sink (`monitor` true,
    /// `stream.capture.sink`) or a source.
    pub fn start(inst: &Instance, target: &str, monitor: bool, path: &Path) -> Result<Recorder> {
        // `node.dont-reconnect` keeps it on its target: WirePlumber's
        // `linking.follow-default-target` would otherwise move a stream on
        // the default sink to the next default (D495 item 3).
        Self::start_command(
            inst.command("pw-record"),
            target,
            if monitor { RECORD_MONITOR_PROPS } else { RECORD_PROPS },
            path,
        )
    }

    /// Record `target` to `path` with `cmd` (a `pw-record` set up for its
    /// PipeWire session) and the stream properties `props` (D529: the
    /// physical session's own).
    pub fn start_command(mut cmd: Command, target: &str, props: &str, path: &Path) -> Result<Recorder> {
        cmd.args(["--raw", "--format", "f32", "--rate", &tone::RATE.to_string(), "--channels", "2"]);
        cmd.args(["--target", target, "-P", props]);
        cmd.arg(path);
        let owned = spawn(&mut cmd, "pw-record", &path.with_extension("record.log"))?;
        Ok(Recorder { owned, path: path.into() })
    }

    /// When the capture file first holds data, and how many bytes it held
    /// then; `None` within `limit`.
    pub fn first_data(&self, limit: Duration) -> Option<(Instant, u64)> {
        let start = Instant::now();
        while start.elapsed() < limit {
            let len = std::fs::metadata(&self.path).map_or(0, |m| m.len());
            if len > 0 {
                return Some((Instant::now(), len));
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        None
    }

    /// Stop it by its exact PID and read the capture.
    pub fn stop(mut self) -> (Stopped, Result<Vec<f32>>) {
        let s = self.owned.stop();
        let samples = std::fs::read(&self.path)
            .map(|b| tone::from_bytes(&b))
            .map_err(|e| format!("{}: {e}", self.path.display()));
        (s, samples)
    }
}

/// Start `pw-cat` playing the raw file `file` into `target`.
pub fn play(inst: &Instance, target: &str, file: &Path) -> Result<Owned> {
    play_command(inst.command("pw-cat"), target, None, file)
}

/// Start `cmd` (a `pw-cat` set up for its PipeWire session) playing the raw
/// file `file` into `target`, with the stream properties `props` if given.
pub fn play_command(mut cmd: Command, target: &str, props: Option<&str>, file: &Path) -> Result<Owned> {
    cmd.args(["-p", "--raw", "--format", "f32", "--rate", &tone::RATE.to_string(), "--channels", "2"]);
    cmd.args(["--target", target]);
    if let Some(p) = props {
        cmd.args(["-P", p]);
    }
    cmd.arg(file);
    spawn(&mut cmd, "pw-cat", &file.with_extension("play.log"))
}

/// Wait for a player to finish within `limit`; stop it otherwise. Returns
/// the problems seen.
pub fn finish_player(mut p: Owned, limit: Duration) -> Vec<String> {
    let mut problems = Vec::new();
    match p.wait(limit) {
        Some(st) if st.success() => {}
        Some(st) => problems.push(format!("the injector (pw-cat) ended with {st}")),
        None => problems.push(format!("the injector (pw-cat) still ran after {} s", limit.as_secs())),
    }
    let s = p.stop();
    if !s.leaked.is_empty() {
        problems.push(format!("the injector left {} process(es) behind", s.leaked.len()));
    }
    problems
}

/// `pw-cli`'s arguments for a hotplug action (D491 item 2): a lingering null
/// sink, or its removal.
pub fn hotplug_args(add: bool) -> Vec<String> {
    if add {
        vec![
            "create-node".into(),
            "adapter".into(),
            format!(
                "{{ factory.name=support.null-audio-sink node.name={HOTPLUG_SINK} \
                 node.description=\"minwine hotplug sink\" media.class=Audio/Sink audio.position=[FL FR] \
                 audio.rate=48000 object.linger=true }}"
            ),
        ]
    } else {
        vec!["destroy".into(), HOTPLUG_SINK.into()]
    }
}

/// `pw-metadata`'s arguments for a default action (D495 item 2): the
/// configured default sink, as `wpctl set-default` writes it, by node name.
pub fn default_args(hotplug: bool) -> Vec<String> {
    let node = if hotplug { HOTPLUG_SINK } else { SINK };
    vec![
        "-n".into(),
        "default".into(),
        "0".into(),
        "default.configured.audio.sink".into(),
        format!("{{ \"name\": \"{node}\" }}"),
        "Spa:String:JSON".into(),
    ]
}

/// The hotplug and default actions of a case, merged in time order: the
/// time, what to name in a problem, and the command (D491, D495).
fn actions(inst: &Instance, audio: &AudioCase) -> Vec<(u32, String, Command)> {
    let mut out: Vec<(u32, String, Command)> = Vec::new();
    for h in &audio.hotplug {
        let mut c = inst.command("pw-cli");
        c.args(hotplug_args(h.add));
        out.push((h.at_ms, format!("audio-hotplug {} at {} ms", if h.add { "add" } else { "remove" }, h.at_ms), c));
    }
    for d in &audio.default {
        let mut c = inst.command("pw-metadata");
        c.args(default_args(d.hotplug));
        out.push((
            d.at_ms,
            format!("audio-default {} at {} ms", if d.hotplug { "hotplug" } else { "test" }, d.at_ms),
            c,
        ));
    }
    out.sort_by_key(|a| a.0);
    out
}

/// Run the actions at their times from `clock`: each command in a process
/// group of its own, bounded, its group's leftovers killed by exact PID.
/// The problems seen.
fn run_actions(cmds: Vec<(u32, String, Command)>, clock: Instant, dir: &Path) -> Vec<String> {
    let mut problems = Vec::new();
    for (i, (at_ms, what, mut cmd)) in cmds.into_iter().enumerate() {
        std::thread::sleep((clock + Duration::from_millis(u64::from(at_ms))).saturating_duration_since(Instant::now()));
        let tool = cmd.get_program().to_string_lossy().into_owned();
        match bounded_output(&mut cmd, &dir.join(format!("action-{i}.out")), HOTPLUG_LIMIT) {
            Ok((Ended::Exit(0), _)) => {}
            Ok((ended, _)) => problems.push(format!("{what}: {tool} {ended}")),
            Err(e) => problems.push(format!("{what}: {e}")),
        }
    }
    problems
}

/// Write `samples` as a raw file.
pub(crate) fn write_raw(path: &Path, samples: &[f32]) -> Result<()> {
    if let Some(p) = path.parent() {
        std::fs::create_dir_all(p).map_err(|e| format!("{}: {e}", p.display()))?;
    }
    std::fs::write(path, tone::to_bytes(samples)).map_err(|e| format!("{}: {e}", path.display()))
}

/// The recording and injection around one guest case (D476 item 4).
pub struct CaseAudio {
    recorder: Option<Recorder>,
    injector: Option<JoinHandle<Vec<String>>>,
    hotplug: Option<JoinHandle<Vec<String>>>,
    record_until: Option<Instant>,
}

/// What a case's audio left: the capture, if any, and problems with the
/// tools.
pub struct CaseAudioEnd {
    pub capture: Option<(PathBuf, Vec<f32>)>,
    pub problems: Vec<String>,
}

impl CaseAudio {
    /// Start the recorder (the case clock starts now) and schedule the
    /// injection. Files go to `dir`.
    pub fn begin(inst: &Instance, audio: &AudioCase, dir: &Path) -> Result<CaseAudio> {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        let clock = Instant::now();
        let mut out = CaseAudio { recorder: None, injector: None, hotplug: None, record_until: None };
        if let Some(ms) = audio.record_ms {
            out.recorder = Some(Recorder::start(inst, SINK, true, &dir.join("capture.f32"))?);
            out.record_until = Some(clock + Duration::from_millis(u64::from(ms + RECORD_MARGIN_MS)));
        }
        if !audio.inject.is_empty() {
            let file = dir.join("inject.f32");
            write_raw(&file, &tone::generate(&audio.inject, TAIL_MS))?;
            let offset = audio.inject.iter().map(|t| t.start_min_ms).min().unwrap_or(0);
            let end = audio.inject.iter().map(|t| t.start_min_ms + t.duration_ms).max().unwrap_or(0);
            let limit = Duration::from_millis(u64::from(end - offset + TAIL_MS)) + Duration::from_secs(10);
            let mut cmd = inst.command("pw-cat");
            cmd.args(["-p", "--raw", "--format", "f32", "--rate", &tone::RATE.to_string(), "--channels", "2"]);
            cmd.args(["--target", MIC_FEED]).arg(&file);
            let log = dir.join("inject.log");
            out.injector = Some(std::thread::spawn(move || {
                let at = clock + Duration::from_millis(u64::from(offset));
                std::thread::sleep(at.saturating_duration_since(Instant::now()));
                match spawn(&mut cmd, "pw-cat", &log) {
                    Ok(p) => finish_player(p, limit),
                    Err(e) => vec![format!("the injector did not start: {e}")],
                }
            }));
        }
        if !audio.hotplug.is_empty() || !audio.default.is_empty() {
            let cmds = actions(inst, audio);
            let dir = dir.to_path_buf();
            out.hotplug = Some(std::thread::spawn(move || run_actions(cmds, clock, &dir)));
        }
        Ok(out)
    }

    /// After the case: wait for the injection and the hotplug actions, let
    /// the recording run its declared time plus the margin, and stop the
    /// recorder.
    pub fn end(mut self) -> CaseAudioEnd {
        let mut problems = Vec::new();
        if let Some(h) = self.injector.take() {
            problems.extend(h.join().unwrap_or_else(|_| vec!["the injector thread panicked".into()]));
        }
        if let Some(h) = self.hotplug.take() {
            problems.extend(h.join().unwrap_or_else(|_| vec!["the hotplug and default thread panicked".into()]));
        }
        let mut capture = None;
        if let (Some(r), Some(until)) = (self.recorder.take(), self.record_until) {
            std::thread::sleep(until.saturating_duration_since(Instant::now()));
            let path = r.path.clone();
            let (s, samples) = r.stop();
            if !s.leaked.is_empty() {
                problems.push(format!("the recorder left {} process(es) behind", s.leaked.len()));
            }
            match samples {
                Ok(x) => capture = Some((path, x)),
                Err(e) => problems.push(format!("no capture: {e}")),
            }
        }
        CaseAudioEnd { capture, problems }
    }
}

/// The analyser self-test's result (D476 item 6).
pub struct Smoke {
    pub ok: bool,
    /// Relations, one per step.
    pub lines: Vec<String>,
    /// Player spawn to onset in the capture, in ms (evidence only).
    pub delays_ms: Vec<f64>,
}

/// The self-test's expectation: 1000 Hz at 0.5 left, 1500 Hz at 0.25
/// right, 500 ms, starting in 300..1500 ms.
fn smoke_expect() -> Vec<Tone> {
    let t = |channel, hz, peak| Tone { channel, hz, peak, duration_ms: 500, start_min_ms: 300, start_max_ms: 1500 };
    vec![t(Channel::Left, 1000, 0.5), t(Channel::Right, 1500, 0.25)]
}

/// One self-test step: record `target`, play `signal` into `play_to` 500 ms
/// after the recorder started, record for 2 s plus the margin, analyse.
fn smoke_step(
    inst: &Instance,
    dir: &Path,
    name: &str,
    signal: &[f32],
    play_to: &str,
    target: &str,
    monitor: bool,
) -> Result<(tone::Analysis, Option<f64>)> {
    let played = dir.join(format!("{name}-signal.f32"));
    write_raw(&played, signal)?;
    let clock = Instant::now();
    let rec = Recorder::start(inst, target, monitor, &dir.join(format!("{name}-capture.f32")))?;
    let first = rec.first_data(Duration::from_secs(3));
    std::thread::sleep((clock + Duration::from_millis(500)).saturating_duration_since(Instant::now()));
    let spawned = Instant::now();
    let player = play(inst, play_to, &played)?;
    let problems = finish_player(player, Duration::from_secs(10));
    std::thread::sleep(
        (clock + Duration::from_millis(2000 + u64::from(RECORD_MARGIN_MS))).saturating_duration_since(Instant::now()),
    );
    let (s, samples) = rec.stop();
    if !problems.is_empty() || !s.leaked.is_empty() {
        return Err(format!("{name}: {} (recorder leaked {})", problems.join("; "), s.leaked.len()));
    }
    let samples = samples?;
    let a = tone::analyse(&samples, &smoke_expect());
    // The capture's first sample is taken to be when its file first had
    // data, less the frames that data held (D476 item 7).
    let rate = f64::from(tone::RATE);
    let since = |t: Instant| t.duration_since(clock).as_secs_f64();
    let delay = first.and_then(|(at, bytes)| {
        let onset = a.onsets.iter().map(|(_, f)| *f).min()?;
        let origin = since(at) - bytes as f64 / 8.0 / rate;
        Some((origin + onset as f64 / rate - since(spawned)) * 1000.0)
    });
    Ok((a, delay))
}

/// The self-test: a known two-tone signal through `minwine test sink`
/// passes, the same signal swapped fails as a swap, and the injector's
/// tone reaches `minwine test mic`.
pub fn smoke(inst: &Instance, dir: &Path) -> Result<Smoke> {
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let at = |channel, hz, peak| Tone { channel, hz, peak, duration_ms: 500, start_min_ms: 0, start_max_ms: 0 };
    let pair = tone::generate(&[at(Channel::Left, 1000, 0.5), at(Channel::Right, 1500, 0.25)], TAIL_MS);
    let swapped = tone::generate(&[at(Channel::Left, 1500, 0.5), at(Channel::Right, 1000, 0.25)], TAIL_MS);
    let mut s = Smoke { ok: true, lines: Vec::new(), delays_ms: Vec::new() };

    let (a, delay) = smoke_step(inst, dir, "sink", &pair, SINK, SINK, true)?;
    s.delays_ms.extend(delay);
    s.ok &= a.ok;
    s.lines.extend(a.lines.iter().map(|l| format!("sink: {l}")));

    let (a, _) = smoke_step(inst, dir, "swapped", &swapped, SINK, SINK, true)?;
    let both =
        ["left", "right"].iter().all(|c| a.lines.iter().any(|l| l.starts_with(c) && l.contains("channels swapped")));
    s.ok &= !a.ok && both;
    s.lines.push(if !a.ok && both {
        "swapped: fails as a swap on both channels: ok".into()
    } else {
        format!("swapped: not caught as a swap: {}", a.lines.join("; "))
    });

    let (a, delay) = smoke_step(inst, dir, "mic", &pair, MIC_FEED, MIC, false)?;
    s.delays_ms.extend(delay);
    s.ok &= a.ok;
    s.lines.extend(a.lines.iter().map(|l| format!("mic: {l}")));
    Ok(s)
}

/// Write `SHA256SUMS` over every file under `dir`.
pub fn write_sums(dir: &Path) -> Result<()> {
    let mut text = String::new();
    for f in util::walk(dir) {
        let rel = f.strip_prefix(dir).unwrap().display().to_string();
        if rel != "SHA256SUMS" {
            text.push_str(&format!("{}  {rel}\n", crate::corpus::sha256(&f)?));
        }
    }
    util::write(&dir.join("SHA256SUMS"), &text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_fragments_name_the_nodes_and_turn_the_monitors_off() {
        for n in [SINK, MIC_FEED, MIC] {
            assert!(PIPEWIRE_CONF.contains(&format!("node.name = \"{n}\"")), "{n}");
        }
        assert!(PIPEWIRE_CONF.contains("libpipewire-module-loopback"));
        assert_eq!(PIPEWIRE_CONF.matches("audio.rate = 48000").count(), 2);
        for f in [
            "monitor.alsa",
            "monitor.alsa-midi",
            "monitor.bluez",
            "monitor.bluez-midi",
            "monitor.v4l2",
            "monitor.libcamera",
            "support.dbus",
            "support.reserve-device",
            "support.logind",
            "monitor.bluez.seat-monitoring",
        ] {
            assert!(WIREPLUMBER_CONF.contains(&format!("    {f} = disabled\n")), "{f}");
        }
    }

    #[test]
    fn hotplug_actions_make_a_lingering_null_sink_and_destroy_it() {
        let add = hotplug_args(true);
        assert_eq!(&add[..2], ["create-node", "adapter"]);
        for part in [
            "factory.name=support.null-audio-sink",
            "node.name=minwine-hotplug-sink",
            "node.description=\"minwine hotplug sink\"",
            "media.class=Audio/Sink",
            "audio.position=[FL FR]",
            "audio.rate=48000",
            "object.linger=true",
        ] {
            assert!(add[2].contains(part), "{part} in {}", add[2]);
        }
        assert!(add[2].starts_with("{ ") && add[2].ends_with(" }"));
        assert_eq!(hotplug_args(false), ["destroy", "minwine-hotplug-sink"]);
    }

    #[test]
    fn default_actions_set_the_configured_default_by_node_name() {
        let hot = default_args(true);
        assert_eq!(
            hot,
            [
                "-n",
                "default",
                "0",
                "default.configured.audio.sink",
                "{ \"name\": \"minwine-hotplug-sink\" }",
                "Spa:String:JSON"
            ]
        );
        assert_eq!(default_args(false)[4], "{ \"name\": \"minwine-test-sink\" }");
        assert!(TOOLS.contains(&"pw-metadata"), "the profile needs the tool (D495)");
        // The recorder never follows a default change (D495 item 3).
        assert!(RECORD_MONITOR_PROPS.contains("stream.capture.sink = true"));
        assert!(RECORD_MONITOR_PROPS.contains("node.dont-reconnect = true"));
        assert!(RECORD_PROPS.contains("node.dont-reconnect = true"));
    }

    #[test]
    fn a_long_socket_path_is_an_error_naming_the_limit() {
        let long = std::env::temp_dir().join("x".repeat(100));
        let e = Instance::start(&long, &long.join("logs"), "t").err().unwrap();
        assert!(e.contains("108 bytes"), "{e}");
        assert!(!long.exists(), "nothing was created");
    }

    #[test]
    fn an_owned_process_is_stopped_by_pid_and_its_leftovers_are_leaks() {
        let dir = std::env::temp_dir().join(format!("minwine-loopback-stop-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // Ends on SIGTERM.
        let mut p = spawn(Command::new("sleep").arg("30"), "sleep", &dir.join("a.log")).unwrap();
        assert_eq!(p.stop(), Stopped::default());
        // Ignores SIGTERM: SIGKILL after the grace.
        let mut p = spawn(
            Command::new("sh").args(["-c", "trap '' TERM; while :; do sleep 0.1; done"]),
            "sh",
            &dir.join("b.log"),
        )
        .unwrap();
        std::thread::sleep(Duration::from_millis(200));
        let s = p.stop();
        assert!(s.forced, "{s:?}");
        // Leaves a child in its group.
        let mut p =
            spawn(Command::new("sh").args(["-c", "sleep 30 & exec sleep 30"]), "sh", &dir.join("c.log")).unwrap();
        let pgid = p.pgid;
        let deadline = Instant::now() + Duration::from_secs(5);
        while conformance::group_members(pgid).len() < 2 && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        let s = p.stop();
        assert_eq!(s.leaked.len(), 1, "{s:?}");
        assert!(conformance::group_members(pgid).is_empty());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
