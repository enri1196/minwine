//! The supervised physical audio session of D477 item 3, D503 item 3 and
//! D529, which Task 48 owns since D530: the pieces `m9-check --profile
//! physical-audio` runs around its cases.
//!
//! - The preflight reads the user's session with `pactl` only (`LC_ALL=C`,
//!   each call bounded) and refuses to run unless the sink is the default,
//!   both active ports are the ones asked for and plugged, neither node is
//!   muted, no other stream plays to the sink and WirePlumber's state has
//!   settled. It changes nothing.
//! - Every stream started here carries properties that keep WirePlumber's
//!   `restore-stream` from storing or restoring anything
//!   ([`STREAM_PROPS`], [`MINWINE_PROPS`]), and the state directory is
//!   hashed before and after the run ([`snapshot`]).
//! - A step records the source (or, in the rehearsal, the owned sink's
//!   monitor) with `pw-record`, lets [`tone::LEAD_MS`] of lead-in pass,
//!   plays, and stops the recorder by its exact PID ([`take`]).
//! - The quiet probe ([`probe_signal`], D530 item 3) plays first: jack
//!   detection cannot tell a cable from headphones, so nothing loud plays
//!   until it reached the input.
//! - The reference ([`reference_signal`]) is `pw-cat`'s, before any
//!   fixture: each channel's gain and the levels verdict.
//! - A run that played something is filed under each case's
//!   `physical-evidence` folder as `r<N>/` ([`next_run`], [`file_evidence`]).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant, UNIX_EPOCH};

use crate::loopback::{self, Instance, Recorder};
use crate::tone::{self, Channel, Tone};
use crate::util::{self, Result};

/// The sink's active port the preflight requires by default: the user's
/// cable leaves the front headphone jack (D529 item 1).
pub const SINK_PORT: &str = "analog-output-headphones";
/// The source's active port the preflight requires by default: the cable
/// goes into the rear microphone jack (the user's answer, D530 item 2).
pub const SOURCE_PORT: &str = "analog-input-rear-mic";
/// The tools the physical session runs (the rehearsal needs the
/// `audio-loopback` ones too).
pub const TOOLS: [&str; 3] = ["pactl", "pw-record", "pw-cat"];
/// The bound on one `pactl` query.
const PACTL_LIMIT: Duration = Duration::from_secs(5);
/// The recorder's and the reference player's stream properties: on their
/// target only, and nothing stored or restored by WirePlumber (D529 item 6).
pub const STREAM_PROPS: &str =
    "{ node.dont-reconnect = true state.restore-props = false state.restore-target = false }";
/// The rehearsal's recorder: the owned sink's monitor.
pub const REHEARSAL_RECORD_PROPS: &str = "{ stream.capture.sink = true node.dont-reconnect = true state.restore-props = false state.restore-target = false }";
/// `PIPEWIRE_PROPS` for minwine: extra properties of its SDL stream
/// (`pipewire(1)`), so WirePlumber neither stores nor restores anything.
pub const MINWINE_PROPS: &str = "{ state.restore-props = false state.restore-target = false }";
/// Between two snapshots of WirePlumber's state before the run: it has
/// settled when two agree.
pub const STATE_SETTLE: Duration = Duration::from_secs(2);
/// How long the preflight waits for the state to settle.
pub const STATE_WAIT: Duration = Duration::from_secs(10);
/// After the last stream, before the last snapshot: WirePlumber saves its
/// state after a timeout.
pub const STATE_AFTER: Duration = Duration::from_secs(5);
/// The reference: left 1000 Hz and right 1500 Hz, both at 0.5, together.
pub const REFERENCE_MS: u32 = 1000;

/// One sink or source as `pactl list sinks|sources` prints it (`LC_ALL=C`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Node {
    pub index: u32,
    pub name: String,
    pub state: String,
    pub mute: Option<bool>,
    /// The `Volume:` line's value, its continuation (`balance`) appended.
    pub volume: String,
    pub base_volume: String,
    /// Each port's name and the rest of its line.
    pub ports: Vec<(String, String)>,
    pub active_port: Option<String>,
}

impl Node {
    /// The active port's line, if listed.
    fn active_line(&self) -> Option<&str> {
        let a = self.active_port.as_deref()?;
        self.ports.iter().find(|(n, _)| n == a).map(|(_, l)| l.as_str())
    }
}

/// The nodes of a `pactl list sinks` (`kind` "Sink") or `pactl list
/// sources` ("Source") output.
pub fn parse_nodes(text: &str, kind: &str) -> Vec<Node> {
    let mut out: Vec<Node> = Vec::new();
    let mut section = "";
    let mut last_key = "";
    for line in text.lines() {
        if let Some(n) = line.strip_prefix(kind).and_then(|r| r.strip_prefix(" #")) {
            out.push(Node { index: n.trim().parse().unwrap_or(u32::MAX), ..Node::default() });
            section = "";
            continue;
        }
        let Some(node) = out.last_mut() else { continue };
        let depth = line.len() - line.trim_start_matches('\t').len();
        let t = line.trim();
        if line.starts_with("\t ") {
            // The volume's continuation line (`balance 0.00`).
            if last_key == "Volume" {
                node.volume = format!("{}; {}", node.volume, t);
            }
        } else if depth == 1 {
            let (k, v) = t.split_once(':').map_or((t, ""), |(k, v)| (k, v.trim()));
            section = "";
            last_key = "";
            match k {
                "Name" => node.name = v.into(),
                "State" => node.state = v.into(),
                "Mute" => node.mute = Some(v == "yes"),
                "Volume" => {
                    node.volume = v.into();
                    last_key = "Volume";
                }
                "Base Volume" => node.base_volume = v.into(),
                "Active Port" => node.active_port = Some(v.into()),
                "Ports" => section = "Ports",
                _ => {}
            }
        } else if depth >= 2
            && section == "Ports"
            && let Some((name, rest)) = t.split_once(": ")
        {
            node.ports.push((name.into(), rest.into()));
        }
    }
    out
}

/// The sink inputs of a `pactl list sink-inputs`: their sink's index and
/// whether they are corked.
pub fn parse_sink_inputs(text: &str) -> Vec<(u32, bool)> {
    let mut out: Vec<(u32, bool)> = Vec::new();
    for line in text.lines() {
        if line.starts_with("Sink Input #") {
            out.push((u32::MAX, false));
        } else if let Some(last) = out.last_mut() {
            match line.trim().split_once(':') {
                Some(("Sink", v)) => last.0 = v.trim().parse().unwrap_or(u32::MAX),
                Some(("Corked", v)) => last.1 = v.trim() == "yes",
                _ => {}
            }
        }
    }
    out
}

/// What the preflight asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Wanted {
    pub sink: String,
    pub source: String,
    pub sink_port: String,
    pub source_port: String,
}

/// Judge the session from `pactl`'s answers. Returns the report's lines
/// (what was found, volumes included, evidence only) and the reasons to
/// refuse, empty when the run may go on.
pub fn judge(
    w: &Wanted,
    default_sink: &str,
    sinks: &[Node],
    sources: &[Node],
    inputs: &[(u32, bool)],
) -> (Vec<String>, Vec<String>) {
    let (mut report, mut refuse) = (Vec::new(), Vec::new());
    report.push(format!("default sink: {default_sink}"));
    if default_sink != w.sink {
        refuse.push(format!("the default sink is {default_sink}, not {}; select it as the output first", w.sink));
    }
    for (what, list, name, port) in
        [("sink", sinks, &w.sink, &w.sink_port), ("source", sources, &w.source, &w.source_port)]
    {
        let Some(n) = list.iter().find(|n| &n.name == name) else {
            refuse.push(format!("no {what} named {name}"));
            continue;
        };
        let active = n.active_port.as_deref().unwrap_or("none");
        report.push(format!("{what} {name}: state {}", n.state));
        report.push(format!("{what} {name}: active port {active} ({})", n.active_line().unwrap_or("not listed")));
        report.push(format!(
            "{what} {name}: volume {} (base volume {}), mute {} (evidence only; never changed)",
            n.volume,
            n.base_volume,
            match n.mute {
                Some(true) => "yes",
                Some(false) => "no",
                None => "unknown",
            }
        ));
        if active != port {
            refuse.push(format!("the {what}'s active port is {active}, not {port}; select {port} first"));
        } else if n.active_line().is_some_and(|l| l.contains("not available")) {
            refuse.push(format!("the {what}'s port {port} reports nothing plugged in; check the cable"));
        }
        if n.mute != Some(false) {
            refuse.push(format!("the {what} is muted (or its mute state is unknown); unmute it first"));
        }
    }
    if let Some(s) = sinks.iter().find(|n| n.name == w.sink) {
        let playing = inputs.iter().filter(|(sink, corked)| *sink == s.index && !corked).count();
        report.push(format!("other streams playing to the sink: {playing}"));
        if playing > 0 {
            refuse.push(format!("{playing} other stream(s) play to the sink; stop them first"));
        }
    }
    (report, refuse)
}

/// One `pactl` query in the user's session, `LC_ALL=C`, bounded.
fn pactl(dir: &Path, args: &[&str]) -> Result<String> {
    let name = args.join("-");
    let mut cmd = Command::new("pactl");
    cmd.env("LC_ALL", "C").args(args);
    let (ended, text) = loopback::bounded_output(&mut cmd, &dir.join(format!("pactl-{name}.out")), PACTL_LIMIT)?;
    if ended != crate::conformance::Ended::Exit(0) {
        return Err(format!("pactl {}: {ended}", args.join(" ")));
    }
    Ok(text)
}

/// The preflight in the user's session: `pactl`'s answers judged.
pub fn preflight(w: &Wanted, dir: &Path) -> Result<(Vec<String>, Vec<String>)> {
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let default_sink = pactl(dir, &["get-default-sink"])?.trim().to_string();
    let sinks = parse_nodes(&pactl(dir, &["list", "sinks"])?, "Sink");
    let sources = parse_nodes(&pactl(dir, &["list", "sources"])?, "Source");
    let inputs = parse_sink_inputs(&pactl(dir, &["list", "sink-inputs"])?);
    Ok(judge(w, &default_sink, &sinks, &sources, &inputs))
}

/// WirePlumber's state directory in the user's session.
pub fn user_state_dir() -> PathBuf {
    let base = std::env::var_os("XDG_STATE_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".local/state"));
    base.join("wireplumber")
}

/// Each file under a state directory: size, modification time (ns since
/// the epoch) and SHA-256, by relative path. A missing directory is empty.
pub type Snapshot = BTreeMap<String, (u64, u128, String)>;

pub fn snapshot(dir: &Path) -> Result<Snapshot> {
    let mut out = Snapshot::new();
    for f in util::walk(dir) {
        let m = std::fs::metadata(&f).map_err(|e| format!("{}: {e}", f.display()))?;
        let mtime = m.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_nanos());
        let rel = f.strip_prefix(dir).unwrap_or(&f).display().to_string();
        out.insert(rel, (m.len(), mtime, crate::corpus::sha256(&f)?));
    }
    Ok(out)
}

/// The files that differ between two snapshots: added, removed or changed.
pub fn changed(before: &Snapshot, after: &Snapshot) -> Vec<String> {
    let mut out = Vec::new();
    for (k, v) in before {
        match after.get(k) {
            None => out.push(format!("{k} removed")),
            Some(a) if a != v => out.push(format!("{k} changed")),
            _ => {}
        }
    }
    out.extend(after.keys().filter(|k| !before.contains_key(*k)).map(|k| format!("{k} added")));
    out
}

/// A snapshot as text, one file per line.
pub fn render(s: &Snapshot) -> String {
    if s.is_empty() {
        return "(no file)\n".into();
    }
    s.iter().map(|(k, (len, mtime, sha))| format!("{k} {len} bytes mtime-ns {mtime} sha256 {sha}\n")).collect()
}

/// Where the steps run: the user's session or an owned instance.
pub enum Session<'a> {
    User { sink: String, source: String },
    Rehearsal(&'a Instance),
}

impl Session<'_> {
    /// `program` for the session: the inherited environment in the user's,
    /// the instance's otherwise.
    pub fn command(&self, program: &str) -> Command {
        match self {
            Session::User { .. } => Command::new(program),
            Session::Rehearsal(inst) => inst.command(program),
        }
    }

    /// The sink the reference plays into.
    pub fn sink(&self) -> &str {
        match self {
            Session::User { sink, .. } => sink,
            Session::Rehearsal(_) => loopback::SINK,
        }
    }

    /// Start the recorder on the source (or the owned sink's monitor).
    pub fn recorder(&self, path: &Path) -> Result<Recorder> {
        let cmd = self.command("pw-record");
        match self {
            Session::User { source, .. } => Recorder::start_command(cmd, source, STREAM_PROPS, path),
            Session::Rehearsal(_) => Recorder::start_command(cmd, loopback::SINK, REHEARSAL_RECORD_PROPS, path),
        }
    }

    /// WirePlumber's state directory of the session.
    pub fn state_dir(&self) -> PathBuf {
        match self {
            Session::User { .. } => user_state_dir(),
            Session::Rehearsal(inst) => inst.wireplumber_state(),
        }
    }
}

/// One recorded step.
pub struct Take<R> {
    pub path: PathBuf,
    pub samples: Result<Vec<f32>>,
    pub played: R,
    pub problems: Vec<String>,
}

/// Record while `play` runs: the recorder starts, [`tone::LEAD_MS`] pass
/// after its file first holds data, `play` runs, and the recording goes on
/// until `record_ms` plus the latency slack and D476's margin from the end
/// of the lead-in; then the recorder is stopped by its exact PID.
pub fn take<R>(sess: &Session, path: &Path, record_ms: u32, play: impl FnOnce() -> R) -> Result<Take<R>> {
    if let Some(p) = path.parent() {
        std::fs::create_dir_all(p).map_err(|e| format!("{}: {e}", p.display()))?;
    }
    let rec = sess.recorder(path)?;
    let Some((at, bytes)) = rec.first_data(Duration::from_secs(5)) else {
        let (s, _) = rec.stop();
        return Err(format!("the recorder wrote nothing within 5 s (left {} process(es) behind)", s.leaked.len()));
    };
    // The capture's first sample is taken to be when its file first had
    // data, less the frames that data held (D476 item 7).
    let held = Duration::from_secs_f64(bytes as f64 / 8.0 / f64::from(tone::RATE));
    let origin = at.checked_sub(held).unwrap_or(at);
    let wait = |ms: u32| {
        let until = origin + Duration::from_millis(u64::from(ms));
        std::thread::sleep(until.saturating_duration_since(Instant::now()));
    };
    wait(tone::LEAD_MS);
    let played = play();
    wait(tone::LEAD_MS + record_ms + tone::LATENCY_SLACK_MS + loopback::RECORD_MARGIN_MS);
    let (s, samples) = rec.stop();
    let mut problems = Vec::new();
    if !s.leaked.is_empty() {
        problems.push(format!("the recorder left {} process(es) behind", s.leaked.len()));
    }
    Ok(Take { path: path.into(), samples, played, problems })
}

/// The reference's tones as played (both from its start).
pub fn reference_tones() -> Vec<Tone> {
    let t = |channel, hz| Tone { channel, hz, peak: 0.5, duration_ms: REFERENCE_MS, start_min_ms: 0, start_max_ms: 0 };
    vec![t(Channel::Left, 1000), t(Channel::Right, 1500)]
}

/// The reference's samples, with D476's silent tail.
pub fn reference_signal() -> Vec<f32> {
    tone::generate(&reference_tones(), loopback::TAIL_MS)
}

/// The reference's expected tones on the recording's clock.
pub fn reference_expect() -> Vec<Tone> {
    reference_tones().iter().map(|t| tone::on_recording_clock(t, tone::LEAD_MS)).collect()
}

/// Play the reference into the session's sink and wait for it.
pub fn play_reference(sess: &Session, file: &Path) -> Vec<String> {
    play(sess, file, &reference_signal(), "reference")
}

/// The quiet probe's samples (D530 item 3), with D476's silent tail.
pub fn probe_signal() -> Vec<f32> {
    tone::generate(&tone::probe_tones(), loopback::TAIL_MS)
}

/// Play the quiet probe into the session's sink and wait for it.
pub fn play_probe(sess: &Session, file: &Path) -> Vec<String> {
    play(sess, file, &probe_signal(), "probe")
}

/// What the run says when the probe did not reach the input (D530 item 3).
pub const PROBE_STOP: &str = "the quiet probe did not reach the input: is the cable connected from the output jack to \
                              the input jack? (headphones or a microphone plugged in instead hear only this quiet tone)";

fn play(sess: &Session, file: &Path, signal: &[f32], what: &str) -> Vec<String> {
    if let Err(e) = loopback::write_raw(file, signal) {
        return vec![e];
    }
    match loopback::play_command(sess.command("pw-cat"), sess.sink(), Some(STREAM_PROPS), file) {
        Ok(p) => loopback::finish_player(p, Duration::from_secs(10)),
        Err(e) => vec![format!("the {what} player did not start: {e}")],
    }
}

/// The probe's verdict as a text file.
pub fn probe_text(a: &tone::Probe) -> String {
    let mut t = "# The quiet probe (D530 item 3)\n# Relations\n".to_string();
    for l in &a.lines {
        t.push_str(l);
        t.push('\n');
    }
    t.push_str("# Measured levels, evidence only (D468)\n");
    for l in &a.evidence {
        t.push_str(l);
        t.push('\n');
    }
    t
}

/// An analysis as a text file: its relations, then its measurements.
pub fn analysis_text(title: &str, a: &tone::Physical) -> String {
    let mut t = format!("# {title} (D529 item 5)\n# Relations\n");
    for l in &a.lines {
        t.push_str(l);
        t.push('\n');
    }
    t.push_str("# Measured relations, evidence only (D468)\n");
    for l in &a.evidence {
        t.push_str(l);
        t.push('\n');
    }
    t
}

/// The next free run number over `dirs`: one more than the highest `r<N>`
/// in any of them.
pub fn next_run(root: &Path, dirs: &[String]) -> u32 {
    let mut n = 0;
    for d in dirs {
        let Ok(rd) = std::fs::read_dir(root.join(d)) else { continue };
        for e in rd.flatten() {
            if let Some(k) = e.file_name().to_str().and_then(|s| s.strip_prefix('r')).and_then(|s| s.parse().ok()) {
                n = n.max(k);
            }
        }
    }
    n + 1
}

/// File run `n` of the profile's output `out`: for each evidence folder,
/// the shared files and its own cases' files, under `r<n>/` (D529 item 8).
/// Returns the folders written.
pub fn file_evidence(root: &Path, out: &Path, plan: &BTreeMap<String, Vec<String>>, n: u32) -> Result<Vec<String>> {
    let mut written = Vec::new();
    let shared = [
        ("physical/preflight.txt", "preflight.txt"),
        ("physical/probe-analysis.txt", "probe-analysis.txt"),
        ("physical/reference-analysis.txt", "reference-analysis.txt"),
        ("physical/wireplumber-state.txt", "wireplumber-state.txt"),
        ("physical/captures-SHA256SUMS.txt", "captures-SHA256SUMS.txt"),
        ("results.json", "m9-check-results.json"),
        ("environment.json", "m9-check-environment.json"),
        ("commands.jsonl", "m9-check-commands.jsonl"),
    ];
    for (dir, cases) in plan {
        let dest = root.join(dir).join(format!("r{n}"));
        if dest.exists() {
            return Err(format!("{} exists; a run never overwrites another", dest.display()));
        }
        std::fs::create_dir_all(&dest).map_err(|e| format!("{}: {e}", dest.display()))?;
        let copy = |from: PathBuf, to: &str| -> Result<()> {
            if from.is_file() {
                std::fs::copy(&from, dest.join(to)).map_err(|e| format!("{}: {e}", from.display()))?;
            }
            Ok(())
        };
        for (from, to) in shared {
            copy(out.join(from), to)?;
        }
        for c in cases {
            copy(out.join("cases").join(c).join("stdout"), &format!("{c}-stdout.txt"))?;
            copy(out.join("cases").join(c).join("stderr"), &format!("{c}-stderr.txt"))?;
            copy(out.join("physical").join(format!("{c}-analysis.txt")), &format!("{c}-analysis.txt"))?;
        }
        written.push(format!("{dir}/r{n}"));
    }
    Ok(written)
}

#[cfg(test)]
mod tests {
    use super::*;

    // `pactl list sinks` / `sources` as the developer's desktop printed them
    // (`LC_ALL=C`, properties cut), with the cable in.
    const SINKS: &str = "Sink #53\n\tState: SUSPENDED\n\tName: hdmi-out\n\tMute: no\n\tVolume: front-left: 36045 /  55% / \
                         -15.58 dB,   front-right: 36045 /  55% / -15.58 dB\n\t        balance 0.00\n\tActive Port: hdmi-output-0\n\
                         Sink #54\n\tState: RUNNING\n\tName: alsa_output.analog-stereo\n\tDescription: Ryzen HD Audio \
                         Controller Analog Stereo\n\tMute: no\n\tVolume: front-left: 32113 /  49% / -18.59 dB,   \
                         front-right: 32113 /  49% / -18.59 dB\n\t        balance 0.00\n\tBase Volume: 65536 / 100% / 0.00 dB\n\
                         \tProperties:\n\t\tnode.name = \"alsa_output.analog-stereo\"\n\tPorts:\n\t\tanalog-output-lineout: \
                         Line Out (type: Line, priority: 9000, availability group: Legacy 4, not available)\n\t\t\
                         analog-output-headphones: Headphones (type: Headphones, priority: 9900, availability group: \
                         Legacy 5, available)\n\tActive Port: analog-output-headphones\n\tFormats:\n\t\tpcm\n";
    const SOURCES: &str = "Source #60\n\tState: SUSPENDED\n\tName: alsa_input.analog-stereo\n\tMute: no\n\tVolume: \
                           front-left: 17990 /  27% / -33.69 dB,   front-right: 17990 /  27% / -33.69 dB\n\t        balance \
                           0.00\n\tBase Volume: 6554 /  10% / -60.00 dB\n\tPorts:\n\t\tanalog-input-rear-mic: Rear \
                           Microphone (type: Mic, priority: 8200, availability group: Legacy 2, available)\n\t\t\
                           analog-input-linein: Line In (type: Line, priority: 8100, availability group: Legacy 3, \
                           available)\n\tActive Port: analog-input-rear-mic\n\tFormats:\n\t\tpcm\n";

    fn wanted() -> Wanted {
        Wanted {
            sink: "alsa_output.analog-stereo".into(),
            source: "alsa_input.analog-stereo".into(),
            sink_port: SINK_PORT.into(),
            source_port: SOURCE_PORT.into(),
        }
    }

    #[test]
    fn pactl_lists_are_parsed() {
        let sinks = parse_nodes(SINKS, "Sink");
        assert_eq!(sinks.len(), 2);
        let s = &sinks[1];
        assert_eq!((s.index, s.name.as_str(), s.state.as_str()), (54, "alsa_output.analog-stereo", "RUNNING"));
        assert_eq!(s.mute, Some(false));
        assert!(
            s.volume.starts_with("front-left: 32113 /  49%") && s.volume.ends_with("; balance 0.00"),
            "{}",
            s.volume
        );
        assert_eq!(s.base_volume, "65536 / 100% / 0.00 dB");
        assert_eq!(s.ports.len(), 2, "{:?}", s.ports);
        assert_eq!(s.active_port.as_deref(), Some("analog-output-headphones"));
        assert!(s.active_line().unwrap().ends_with("available)"));
        let src = parse_nodes(SOURCES, "Source");
        assert_eq!(src[0].active_port.as_deref(), Some("analog-input-rear-mic"));
        assert_eq!(
            parse_sink_inputs(
                "Sink Input #7\n\tDriver: PipeWire\n\tSink: 54\n\tCorked: yes\nSink Input #8\n\tSink: 54\n\tCorked: no\n"
            ),
            [(54, true), (54, false)]
        );
    }

    #[test]
    fn the_preflight_passes_the_right_setup_and_reports_volumes() {
        let (sinks, sources) = (parse_nodes(SINKS, "Sink"), parse_nodes(SOURCES, "Source"));
        let (report, refuse) = judge(&wanted(), "alsa_output.analog-stereo", &sinks, &sources, &[(54, true)]);
        assert!(refuse.is_empty(), "{refuse:?}");
        assert!(report.iter().any(|l| l.contains("volume front-left: 32113") && l.contains("never changed")));
        assert!(report.iter().any(|l| l == "other streams playing to the sink: 0"));
    }

    #[test]
    fn the_preflight_refuses_a_wrong_setup() {
        let (sinks, sources) = (parse_nodes(SINKS, "Sink"), parse_nodes(SOURCES, "Source"));
        let refusals = |w: &Wanted, default: &str, sinks: &[Node], sources: &[Node], inputs: &[(u32, bool)]| {
            judge(w, default, sinks, sources, inputs).1
        };
        let r = refusals(&wanted(), "hdmi-out", &sinks, &sources, &[]);
        assert!(r.iter().any(|l| l.starts_with("the default sink is hdmi-out")), "{r:?}");
        let mut w = wanted();
        w.sink_port = "analog-output-lineout".into();
        let r = refusals(&w, "alsa_output.analog-stereo", &sinks, &sources, &[]);
        assert!(r.iter().any(|l| l.contains("active port is analog-output-headphones, not analog-output-lineout")));
        let unplugged = parse_nodes(&SOURCES.replace("Legacy 2, available", "Legacy 2, not available"), "Source");
        let r = refusals(&wanted(), "alsa_output.analog-stereo", &sinks, &unplugged, &[]);
        assert!(r.iter().any(|l| l.contains("nothing plugged in")), "{r:?}");
        let muted = parse_nodes(&SOURCES.replace("Mute: no", "Mute: yes"), "Source");
        let r = refusals(&wanted(), "alsa_output.analog-stereo", &sinks, &muted, &[]);
        assert!(r.iter().any(|l| l.contains("source is muted")), "{r:?}");
        let r = refusals(&wanted(), "alsa_output.analog-stereo", &sinks, &sources, &[(54, false), (53, false)]);
        assert_eq!(r, ["1 other stream(s) play to the sink; stop them first"]);
        let mut w = wanted();
        w.source = "nope".into();
        let r = refusals(&w, "alsa_output.analog-stereo", &sinks, &sources, &[]);
        assert_eq!(r, ["no source named nope"]);
    }

    #[test]
    fn state_snapshots_name_changed_files_only() {
        let dir = std::env::temp_dir().join(format!("minwine-physical-state-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        assert!(snapshot(&dir).unwrap().is_empty(), "a missing directory is empty");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("stream-properties"), "a").unwrap();
        std::fs::write(dir.join("default-nodes"), "b").unwrap();
        let before = snapshot(&dir).unwrap();
        assert_eq!(changed(&before, &snapshot(&dir).unwrap()), Vec::<String>::new());
        std::fs::write(dir.join("stream-properties"), "ab").unwrap();
        std::fs::remove_file(dir.join("default-nodes")).unwrap();
        std::fs::write(dir.join("default-routes"), "c").unwrap();
        let after = snapshot(&dir).unwrap();
        assert_eq!(
            changed(&before, &after),
            ["default-nodes removed", "stream-properties changed", "default-routes added"]
        );
        assert!(render(&after).contains("stream-properties 2 bytes"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn every_stream_keeps_wireplumbers_state_untouched() {
        for p in [STREAM_PROPS, REHEARSAL_RECORD_PROPS, MINWINE_PROPS] {
            assert!(p.contains("state.restore-props = false") && p.contains("state.restore-target = false"), "{p}");
        }
        assert!(STREAM_PROPS.contains("node.dont-reconnect = true"));
        assert!(REHEARSAL_RECORD_PROPS.contains("stream.capture.sink = true"));
        assert!(!STREAM_PROPS.contains("capture.sink"), "the physical recorder records the source itself");
    }

    #[test]
    fn the_reference_is_two_tones_at_the_fixtures_highest_peak() {
        let s = reference_signal();
        assert_eq!(s.len(), (tone::RATE as usize * (REFERENCE_MS + loopback::TAIL_MS) as usize / 1000) * 2);
        let e = reference_expect();
        assert_eq!((e[0].start_min_ms, e[0].start_max_ms), (950, 1500));
        assert!(e.iter().all(|t| t.peak == 0.5));
    }

    #[test]
    fn the_probe_is_quiet_and_shorter_than_the_reference() {
        let s = probe_signal();
        assert_eq!(s.len(), (tone::RATE as usize * (tone::PROBE_MS + loopback::TAIL_MS) as usize / 1000) * 2);
        let peak = s.iter().fold(0f32, |m, v| m.max(v.abs()));
        assert!(peak <= 0.01 && peak > 0.0099, "{peak}");
        assert!(s.as_chunks::<2>().0.iter().take(100).all(|f| f[0] == f[1]), "both channels");
        assert_eq!(SOURCE_PORT, "analog-input-rear-mic");
        assert!(PROBE_STOP.contains("is the cable connected"));
    }

    #[test]
    fn run_numbers_continue_over_both_folders_and_never_overwrite() {
        let root = std::env::temp_dir().join(format!("minwine-physical-runs-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let dirs = vec!["a".to_string(), "b".to_string()];
        assert_eq!(next_run(&root, &dirs), 1);
        std::fs::create_dir_all(root.join("a/r1")).unwrap();
        std::fs::create_dir_all(root.join("b/r3")).unwrap();
        std::fs::create_dir_all(root.join("b/notes")).unwrap();
        assert_eq!(next_run(&root, &dirs), 4);
        let out = root.join("out");
        std::fs::create_dir_all(out.join("physical")).unwrap();
        std::fs::create_dir_all(out.join("cases/c")).unwrap();
        std::fs::write(out.join("physical/preflight.txt"), "p").unwrap();
        std::fs::write(out.join("cases/c/stdout"), "o").unwrap();
        let plan = BTreeMap::from([("a".to_string(), vec!["c".to_string()])]);
        assert_eq!(file_evidence(&root, &out, &plan, 4).unwrap(), ["a/r4"]);
        assert_eq!(std::fs::read_to_string(root.join("a/r4/preflight.txt")).unwrap(), "p");
        assert_eq!(std::fs::read_to_string(root.join("a/r4/c-stdout.txt")).unwrap(), "o");
        assert!(file_evidence(&root, &out, &plan, 4).is_err(), "r4 exists");
        std::fs::remove_dir_all(&root).unwrap();
    }
}
