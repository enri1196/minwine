//! `cargo xtask oracle`: record golden outputs by running the guest test
//! programs under a pinned Wine (plan M0). Wine is a test oracle only, never
//! a dependency; CI compares against the committed golden files and never
//! needs Wine.
//!
//! Case layout:
//!
//! ```text
//! tests/conformance/<case>/case.txt      exe = hello.exe
//!                                        since = M4            (the milestone from which minwine
//!                                                               must match; see `conformance`)
//!                                        args = one two        (optional, whitespace-split)
//!                                        stdin = input.txt     (optional, relative to the case dir)
//!                                        compare = exit stdout (optional, default `exit stdout stderr`;
//!                                                               what `conformance` compares)
//!                                        files = a.dll b.dll   (optional: more programs copied next
//!                                                               to the exe, e.g. test DLLs)
//!                                        oracle = no           (optional: a self-checking program for
//!                                                               functions the installed Wine lacks; it has
//!                                                               no goldens and must exit 0, D49)
//!                                        golden-of = msvcrt_stdio
//!                                                              (optional: the goldens are that case's, recorded
//!                                                               from the same program's x64 build; a 32-bit
//!                                                               twin must print what it does, D1150)
//!                                        golden-line = stride 48 => stride 32
//!                                                              (optional, repeatable: a line of the golden
//!                                                               stdout, without its indentation, and what is
//!                                                               printed for it: with `golden-of` where the
//!                                                               pointer's size changes it, else where a native
//!                                                               run shows that Windows is not Wine, D1431)
//!                                        profiles = nested-wayland native-windows
//!                                                              (optional, default `no-display`: the M9 host
//!                                                               profiles the case is valid under, see
//!                                                               `m9check::Profile`; `cargo xtask m9-check`)
//!                                        release-profiles = native-windows
//!                                                              (optional: the profiles whose result a release
//!                                                               needs; a subset of `profiles`)
//!                                        windows-evidence = docs/m9-evidence/<dir>
//!                                                              (optional: recorded native Windows run, with
//!                                                               its `observation.txt`; needs `native-windows`)
//!                                        expect-exit = 0xE0424200
//!                                                              (optional, `oracle = no` only: the Windows exit
//!                                                               code the self-checking program must end with,
//!                                                               decimal or 0x hex; default 0)
//!                                        host-env = NAME=VALUE (optional, repeatable: set in minwine's host
//!                                                               environment for this case; not with
//!                                                               `native-windows`, D262)
//!                                        stderr-has = TEXT     (optional, repeatable: a line of minwine's raw
//!                                                               stderr must start with TEXT; not with
//!                                                               `native-windows`, D262)
//!                                        second-launch = second
//!                                                              (optional, `oracle = no` only: the arguments of
//!                                                               a second, independent `minwine run` of the
//!                                                               program in the same prefix, started with the
//!                                                               first; its output follows the first's, D537)
//!                                        xfail = B3 B4         (optional, repeatable, `oracle = no` only, not
//!                                                               with `expect-exit`: check ids expected to fail
//!                                                               under minwine; the verdict then comes from the
//!                                                               program's `check <id> pass|fail` lines, an
//!                                                               unexpected pass fails; native runs ignore it,
//!                                                               D533)
//!                                        audio-record-ms = 3000
//!                                                              (optional, `audio-loopback` only: how long the
//!                                                               recorder captures `minwine test sink`'s monitor,
//!                                                               from the case clock; a margin is added; D476)
//!                                        audio-tone = left 1000 0.5 500 100..800
//!                                                              (optional, repeatable: a tone expected there:
//!                                                               channel, Hz, linear peak, duration ms, start
//!                                                               window ms on the case clock; one channel's
//!                                                               tones apart in time, tones at the same time
//!                                                               on the two channels more than 2 % apart)
//!                                        audio-inject = right 440 0.5 300 200
//!                                                              (optional, one per channel: a tone played into
//!                                                               `minwine mic feed`: channel, Hz, peak, duration
//!                                                               ms, offset ms on the case clock)
//!                                        audio-hotplug = add 1500
//!                                                              (optional, repeatable, at most 8: add or remove
//!                                                               `minwine hotplug sink` inside the owned instance
//!                                                               at ms on the case clock; in time order,
//!                                                               alternating, starting with add; D491)
//!                                        audio-default = hotplug 2000
//!                                                              (optional, repeatable, at most 8: make `minwine
//!                                                               test sink` or `minwine hotplug sink` the
//!                                                               instance's default sink at ms on the case clock;
//!                                                               in time order, never at an audio-hotplug time,
//!                                                               hotplug only while it exists, the last one
//!                                                               test; D495)
//!                                        serial = loopback     (optional, `oracle = no` only: a pseudoterminal
//!                                                               that sends back what it gets is the program's
//!                                                               last argument, as a path on drive Z, and must
//!                                                               have its settings again afterwards; D1305)
//! tests/conformance/<case>/expected/     stdout, stderr, exit, wine-version, work/** (written by this command)
//! ```
//!
//! The profile keys do not change what `conformance` runs; `m9-check` reads
//! them.
//!
//! Determinism: the Wine that runs is the installed one, whose version is
//! recorded with the goldens (D172), fresh prefix
//! per invocation, the program started by a launcher with minwine's fixed
//! environment (`loader::process::environment`, D41), `WINEDEBUG=-all`, `LANG=C.UTF-8`, `TZ=UTC`, Windows
//! version minwine's (10.0.26100: no `Version` setting, the prefix
//! registry's `CurrentVersion` build values, D602), Vulkan drivers disabled (Mesa prints
//! host-specific warnings to stderr otherwise), `winedbg.exe` disabled (on
//! an unhandled exception it dumps registers, host library addresses and
//! the host kernel version to stdout), stdout/stderr
//! redirected to files (never a tty). Unix exit statuses are 8 bits, so
//! `exit` holds the low byte of the Windows exit code; tests that need the
//! full code must print it.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use crate::conformance::{self, CASE_TIMEOUT, Ended};
use crate::corpus::{self, Source};
use crate::m9check::Profile;
use crate::tone::{self, AudioCase, Channel, DefaultSink, Hotplug, Tone};
use crate::util::{self, Result, data_lines};

/// Longest Wine's setup may take, and the longest its server may take to
/// shut down; each is bounded on its own.
const SETUP_LIMIT: Duration = Duration::from_secs(300);
const SHUTDOWN_LIMIT: Duration = Duration::from_secs(60);

/// Run a setup command with its output discarded. A non-zero exit, a signal
/// or a timeout fails.
fn bounded(cmd: &mut Command, limit: Duration) -> Result<()> {
    let mut child = cmd.stdout(Stdio::null()).stderr(Stdio::null()).spawn().map_err(|e| format!("{cmd:?}: {e}"))?;
    match conformance::run_bounded(&mut child, limit)? {
        Ended::Exit(0) => Ok(()),
        ended => Err(format!("{cmd:?}: {ended}")),
    }
}

/// Naming a case that does not exist is an error, not a silent no-op.
pub fn check_names(cases: &[Case], only: &[String]) -> Result<()> {
    match only.iter().find(|name| !cases.iter().any(|c| &c.name == *name)) {
        Some(name) => Err(format!("unknown case {name}")),
        None => Ok(()),
    }
}

pub struct Case {
    pub name: String,
    pub dir: PathBuf,
    pub exe: String,
    /// The milestone (`M2` -> 2) from which minwine must match the golden.
    pub since: u32,
    pub args: Vec<String>,
    pub stdin: Option<PathBuf>,
    /// The outputs `conformance` compares: a subset of exit, stdout, stderr.
    pub compare: Vec<String>,
    /// False for a self-checking case with no goldens (D49).
    pub oracle: bool,
    /// The case whose goldens this one's output is compared with
    /// (`golden-of`, D1150) when it has none of its own.
    pub golden_of: Option<PathBuf>,
    /// The lines of the golden stdout that differ here (`golden-line`).
    pub golden_lines: Vec<(String, String)>,
    /// More files of the source that go next to the exe in `C:\app` (test
    /// DLLs, corpus companions), at their own relative paths.
    pub files: Vec<String>,
    /// Where `exe` and `files` come from.
    pub source: Source,
    /// Fixtures copied into the work directory before the run, as (path
    /// under the case directory, path under the work directory).
    pub inputs: Vec<(String, String)>,
    /// The longest the run may take (`timeout-seconds`).
    pub timeout: Duration,
    /// The M9 host metadata (`profiles`, `release-profiles`, `windows-evidence`).
    pub host: HostMeta,
    /// The Windows exit code a self-checking case must end with
    /// (`expect-exit`); `None` is 0.
    pub expect_exit: Option<u32>,
    /// Variables set in minwine's host environment (`host-env`, D262).
    pub host_env: Vec<(String, String)>,
    /// Starts of lines minwine's raw stderr must hold (`stderr-has`, D262);
    /// a native-windows replay does not apply them (D521).
    pub stderr_has: Vec<String>,
    /// Check ids a self-checking case is expected to fail under minwine
    /// (`xfail`, D533). Non-empty: the verdict comes from the `check` lines.
    pub xfail: Vec<String>,
    /// The arguments of a second, independent `minwine run` of the same
    /// program in the same prefix, started with the first (`second-launch`,
    /// D537). `oracle = no` only.
    pub second_launch: Option<Vec<String>>,
    /// Starts of lines minwine's raw stderr must not hold (`stderr-lacks`:
    /// a test's own failure lines, D454's `gamepad-test FAIL`); not applied
    /// by a native-windows replay either (D521).
    pub stderr_lacks: Vec<String>,
    /// The recording, expected tones and injected tones of an
    /// `audio-loopback` case (D476).
    pub audio: AudioCase,
    /// Grabs of the owned compositor's output while the program runs
    /// (`capture`, D1031), in time order; `nested-wayland` only.
    pub captures: Vec<Capture>,
    /// The program's last argument is a serial port that sends back what it
    /// gets (`serial`, D1305): [`crate::serialport::Loopback`].
    pub serial: bool,
}

/// One `capture = <ms> <name>` line: `m9-check --profile nested-wayland`
/// grabs the nested compositor's output `at_ms` after the program starts
/// into `captures/<name>.ppm` and compares it with `--reference` (D1031).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Capture {
    pub at_ms: u32,
    pub name: String,
}

/// A `capture` value: whole milliseconds after the start and a name of
/// letters, digits, `-` and `_`.
pub fn parse_capture(v: &str) -> Result<Capture> {
    let f: Vec<&str> = v.split_whitespace().collect();
    let [ms, name] = f.as_slice() else { return Err("capture takes <ms> <name>".into()) };
    let at_ms: u32 = ms.parse().map_err(|_| format!("capture: {ms:?} is not whole ms"))?;
    if !is_check_id(name) {
        return Err(format!("capture: bad name {name:?} (letters, digits, - and _)"));
    }
    Ok(Capture { at_ms, name: name.to_string() })
}

impl Case {
    /// The directory of the goldens: the case's own, or its `golden-of`'s.
    pub fn expected_dir(&self) -> PathBuf {
        self.golden_of.as_ref().unwrap_or(&self.dir).join("expected")
    }

    /// The golden stdout `text` with the `golden-line` lines replaced; each
    /// must be there.
    pub fn golden_stdout(&self, text: Vec<u8>) -> Result<Vec<u8>> {
        if self.golden_lines.is_empty() {
            return Ok(text);
        }
        let mut lines: Vec<Vec<u8>> = text.split_inclusive(|&b| b == b'\n').map(<[u8]>::to_vec).collect();
        for (from, to) in &self.golden_lines {
            let mut found = false;
            for line in &mut lines {
                // An indented line keeps its indentation.
                let start = line.iter().take_while(|&&b| b == b' ').count();
                let end = line.iter().rposition(|b| !b"\r\n".contains(b)).map_or(0, |i| i + 1).max(start);
                if line[start..end] == *from.as_bytes() {
                    line.splice(start..end, to.bytes());
                    found = true;
                }
            }
            if !found {
                return Err(format!("{}/case.txt: golden-line: no line {from:?} in the golden stdout", self.name));
            }
        }
        Ok(lines.concat())
    }

    /// The Windows exit code a self-checking run must end with.
    pub fn expected_exit(&self) -> u32 {
        self.expect_exit.unwrap_or(0)
    }
}

/// A check id of a `check <id> pass|fail` line (D533): letters, digits,
/// `-` and `_`.
pub fn is_check_id(id: &str) -> bool {
    !id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// An `expect-exit` value: a 32-bit code in decimal or `0x` hex.
pub fn parse_exit_code(v: &str) -> Result<u32> {
    let v = v.trim();
    let parsed = match v.strip_prefix("0x").or_else(|| v.strip_prefix("0X")) {
        Some(hex) => u32::from_str_radix(hex, 16),
        None => v.parse::<u32>(),
    };
    parsed.map_err(|_| format!("expect-exit takes a 32-bit code in decimal or 0x hex, not {v:?}"))
}

/// `code` as `cmd` prints `%ERRORLEVEL%`: the 32-bit value as a signed
/// decimal, so 0xE0424200 is -532528640.
pub fn signed_exit(code: u32) -> i64 {
    i64::from(code as i32)
}

/// Where a case may run and what evidence a release needs from it (M9 Task 05).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HostMeta {
    /// The profiles the case is valid under, in declaration order, no duplicates.
    pub profiles: Vec<Profile>,
    /// The profiles whose result a release needs; each one is in `profiles`.
    pub release: Vec<Profile>,
    /// A recorded native Windows run, relative to the repository root.
    pub windows_evidence: Option<String>,
    /// Where a `physical-audio` run files this case's evidence, relative to
    /// the repository root (D529 item 3).
    pub physical_evidence: Option<String>,
}

impl Default for HostMeta {
    fn default() -> Self {
        Self {
            profiles: vec![Profile::NoDisplay],
            release: Vec::new(),
            windows_evidence: None,
            physical_evidence: None,
        }
    }
}

/// A list of profile names: at least one, each known, none twice.
fn parse_profiles(v: &str) -> Result<Vec<Profile>> {
    let mut out = Vec::new();
    for name in v.split_whitespace() {
        let p = Profile::parse(name)?;
        if out.contains(&p) {
            return Err(format!("profile {name} is listed twice"));
        }
        out.push(p);
    }
    if out.is_empty() { Err("expected at least one profile".into()) } else { Ok(out) }
}

/// What `compare` may name.
pub const OUTPUTS: [&str; 3] = ["exit", "stdout", "stderr"];

/// The largest `timeout-seconds` a case may ask for.
const MAX_TIMEOUT_SECS: u64 = 3600;

/// The value of an `arg = ...` line, as one argument. Unquoted text is taken
/// as written, with surrounding spaces removed; backslashes are literal. A
/// value in double quotes is taken between its quotes, where `\"` is a quote
/// and `\\` a backslash, so it may hold spaces or be empty (`""`).
pub fn parse_argument(value: &str) -> Result<String> {
    let v = value.trim();
    let Some(rest) = v.strip_prefix('"') else { return Ok(v.to_string()) };
    let mut out = String::new();
    let mut chars = rest.chars();
    loop {
        match chars.next() {
            None => return Err("unterminated quoted argument".into()),
            Some('"') => break,
            Some('\\') => match chars.as_str().chars().next() {
                Some(c @ ('"' | '\\')) => {
                    out.push(c);
                    chars.next();
                }
                _ => out.push('\\'),
            },
            Some(c) => out.push(c),
        }
    }
    if chars.as_str().is_empty() { Ok(out) } else { Err("text after the closing quote".into()) }
}

/// The longest `audio-record-ms`.
const MAX_RECORD_MS: u32 = 60_000;

/// An `audio-tone` (`inject` false: `<channel> <Hz> <peak> <ms> <from>..<to>`)
/// or `audio-inject` (`<channel> <Hz> <peak> <ms> <offset>`) value (D476).
pub fn parse_tone(value: &str, inject: bool) -> Result<Tone> {
    let key = if inject { "audio-inject" } else { "audio-tone" };
    let form =
        if inject { "<left|right> <Hz> <peak> <ms> <offset-ms>" } else { "<left|right> <Hz> <peak> <ms> <from>..<to>" };
    let f: Vec<&str> = value.split_whitespace().collect();
    let [c, hz, peak, ms, when] = f.as_slice() else { return Err(format!("{key} takes {form}")) };
    let channel = Channel::parse(c).ok_or_else(|| format!("{key}: channel must be left or right, not {c:?}"))?;
    let hz: u32 = hz.parse().map_err(|_| format!("{key}: frequency must be a whole number of Hz, not {hz:?}"))?;
    if !(20..=20_000).contains(&hz) {
        return Err(format!("{key}: frequency must be 20 to 20000 Hz"));
    }
    let peak: f64 = peak.parse().map_err(|_| format!("{key}: peak must be a number, not {peak:?}"))?;
    if !(peak > 0.0 && peak <= 1.0) {
        return Err(format!("{key}: peak must be above 0 and at most 1"));
    }
    let duration_ms: u32 = ms.parse().map_err(|_| format!("{key}: duration must be whole ms, not {ms:?}"))?;
    if !(100..=MAX_RECORD_MS).contains(&duration_ms) {
        return Err(format!("{key}: duration must be 100 to {MAX_RECORD_MS} ms"));
    }
    let whole = |s: &str| s.parse::<u32>().map_err(|_| format!("{key}: {s:?} is not whole ms"));
    let (start_min_ms, start_max_ms) = if inject {
        let at = whole(when)?;
        (at, at)
    } else {
        let (from, to) = when.split_once("..").ok_or_else(|| format!("{key}: the start window is <from>..<to>"))?;
        let (from, to) = (whole(from)?, whole(to)?);
        if from > to {
            return Err(format!("{key}: the start window {from}..{to} is empty"));
        }
        (from, to)
    };
    Ok(Tone { channel, hz, peak, duration_ms, start_min_ms, start_max_ms })
}

/// The most `audio-hotplug` lines of a case (D491).
const MAX_HOTPLUG: usize = 8;

/// An `audio-hotplug` value: `<add|remove> <ms>` (D491).
pub fn parse_hotplug(value: &str) -> Result<Hotplug> {
    let f: Vec<&str> = value.split_whitespace().collect();
    let [action, ms] = f.as_slice() else { return Err("audio-hotplug takes <add|remove> <ms>".into()) };
    let add = match *action {
        "add" => true,
        "remove" => false,
        other => return Err(format!("audio-hotplug: the action is add or remove, not {other:?}")),
    };
    let at_ms: u32 = ms.parse().map_err(|_| format!("audio-hotplug: {ms:?} is not whole ms"))?;
    if at_ms > MAX_RECORD_MS {
        return Err(format!("audio-hotplug: {at_ms} ms is past {MAX_RECORD_MS} ms"));
    }
    Ok(Hotplug { add, at_ms })
}

/// The rules across a case's `audio-hotplug` lines (D491 item 1).
fn check_hotplug(h: &[Hotplug]) -> Result<()> {
    if h.len() > MAX_HOTPLUG {
        return Err(format!("at most {MAX_HOTPLUG} audio-hotplug lines"));
    }
    for (i, x) in h.iter().enumerate() {
        if x.add != (i % 2 == 0) {
            return Err("audio-hotplug lines alternate, starting with add".into());
        }
        if i > 0 && x.at_ms <= h[i - 1].at_ms {
            return Err(format!("audio-hotplug at {} ms is not after the line before it", x.at_ms));
        }
    }
    Ok(())
}

/// The most `audio-default` lines of a case (D495).
const MAX_DEFAULT: usize = 8;

/// An `audio-default` value: `<test|hotplug> <ms>` (D495).
pub fn parse_default(value: &str) -> Result<DefaultSink> {
    let f: Vec<&str> = value.split_whitespace().collect();
    let [sink, ms] = f.as_slice() else { return Err("audio-default takes <test|hotplug> <ms>".into()) };
    let hotplug = match *sink {
        "test" => false,
        "hotplug" => true,
        other => return Err(format!("audio-default: the sink is test or hotplug, not {other:?}")),
    };
    let at_ms: u32 = ms.parse().map_err(|_| format!("audio-default: {ms:?} is not whole ms"))?;
    if at_ms > MAX_RECORD_MS {
        return Err(format!("audio-default: {at_ms} ms is past {MAX_RECORD_MS} ms"));
    }
    Ok(DefaultSink { hotplug, at_ms })
}

/// The rules across a case's `audio-default` lines and its `audio-hotplug`
/// lines (D495 item 1).
fn check_default(d: &[DefaultSink], h: &[Hotplug]) -> Result<()> {
    if d.len() > MAX_DEFAULT {
        return Err(format!("at most {MAX_DEFAULT} audio-default lines"));
    }
    for (i, x) in d.iter().enumerate() {
        if i > 0 && x.at_ms <= d[i - 1].at_ms {
            return Err(format!("audio-default at {} ms is not after the line before it", x.at_ms));
        }
        if h.iter().any(|p| p.at_ms == x.at_ms) {
            return Err(format!("audio-default at {} ms has the time of an audio-hotplug line", x.at_ms));
        }
        // The hotplug sink exists after its last add before this time, and
        // until the remove after it.
        let present = h.iter().rev().find(|p| p.at_ms < x.at_ms).is_some_and(|p| p.add);
        if x.hotplug && !present {
            return Err(format!("audio-default = hotplug at {} ms: the hotplug sink does not exist then", x.at_ms));
        }
    }
    if d.last().is_some_and(|x| x.hotplug) {
        return Err("the last audio-default line must name test (the instance is shared by the cases)".into());
    }
    Ok(())
}

/// The rules across the audio keys of one case (D476 item 3, D491, D495).
fn check_audio(a: &AudioCase, profiles: &[Profile]) -> Result<()> {
    if a.is_empty() {
        return Ok(());
    }
    if !profiles.contains(&Profile::AudioLoopback) {
        return Err("audio keys need the audio-loopback profile".into());
    }
    check_hotplug(&a.hotplug)?;
    check_default(&a.default, &a.hotplug)?;
    if a.inject.len() == 2 && a.inject[0].channel == a.inject[1].channel {
        return Err(format!("audio-inject names the {} channel twice", a.inject[0].channel.name()));
    }
    for (i, x) in a.expect.iter().enumerate() {
        for y in &a.expect[i + 1..] {
            if !tone::overlap(x, y) {
                continue;
            }
            if x.channel == y.channel {
                return Err(format!(
                    "audio-tone: the {} channel's tones at {}..{} ms and {}..{} ms overlap (a channel's tones \
                     must be apart: each one's latest end before the next one's earliest start)",
                    x.channel.name(),
                    x.start_min_ms,
                    x.start_max_ms,
                    y.start_min_ms,
                    y.start_max_ms
                ));
            }
            let (lo, hi) = (x.hz.min(y.hz), x.hz.max(y.hz));
            if f64::from(hi) <= f64::from(lo) * 1.02 {
                return Err(format!(
                    "the expected tones ({lo} Hz, {hi} Hz) must differ by more than 2 %, so a swap shows"
                ));
            }
        }
    }
    if !a.expect.is_empty() {
        let record = a.record_ms.ok_or("audio-tone needs audio-record-ms")?;
        if let Some(t) = a.expect.iter().find(|t| t.start_max_ms + t.duration_ms > record) {
            return Err(format!(
                "{}: its latest end ({} ms) is past audio-record-ms ({record})",
                t.label(),
                t.start_max_ms + t.duration_ms
            ));
        }
    }
    Ok(())
}

/// `M<n>` -> `n`.
pub fn milestone(s: &str) -> Option<u32> {
    s.strip_prefix('M')?.parse().ok()
}

pub fn load_cases(root: &Path, only: &[String]) -> Result<Vec<Case>> {
    let mut cases = Vec::new();
    let base = root.join("tests/conformance");
    let mut dirs: Vec<PathBuf> = std::fs::read_dir(&base)
        .map_err(|e| e.to_string())?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.join("case.txt").is_file())
        .collect();
    dirs.sort();
    for dir in dirs {
        let name = dir.file_name().unwrap().to_string_lossy().into_owned();
        if !only.is_empty() && !only.contains(&name) {
            continue;
        }
        let text = util::read(&dir.join("case.txt"))?;
        let (mut exe, mut since, mut stdin, mut use_oracle) = (None, None, None, true);
        let (mut legacy_args, mut arg_lines, mut inputs) = (None, Vec::new(), Vec::new());
        let (mut source, mut timeout, mut files) = (Source::GuestProgs, CASE_TIMEOUT, Vec::new());
        let mut compare: Vec<String> = OUTPUTS.iter().map(|s| s.to_string()).collect();
        let mut host = HostMeta::default();
        let mut expect_exit = None;
        let (mut host_env, mut stderr_has, mut stderr_lacks) = (Vec::new(), Vec::new(), Vec::new());
        let mut audio = AudioCase::default();
        let mut xfail: Vec<String> = Vec::new();
        let mut second_launch: Option<Vec<String>> = None;
        let mut captures: Vec<Capture> = Vec::new();
        let (mut golden_of, mut golden_lines) = (None, Vec::new());
        let mut serial = false;
        for (n, l) in data_lines(&text) {
            let at = |msg: String| format!("{name}/case.txt:{n}: {msg}");
            let (k, v) = l.split_once('=').ok_or_else(|| at("expected key = value".into()))?;
            match k.trim() {
                "exe" => exe = Some(v.trim().to_string()),
                "since" => since = Some(milestone(v.trim()).ok_or_else(|| at("since must be M<n>".into()))?),
                "args" => legacy_args = Some(v.split_whitespace().map(String::from).collect::<Vec<_>>()),
                "arg" => arg_lines.push(parse_argument(v).map_err(at)?),
                "files" => files = v.split_whitespace().map(String::from).collect(),
                "source" => source = Source::parse(v.trim()).map_err(at)?,
                "input" => {
                    let parts: Vec<&str> = v.split_whitespace().collect();
                    let (from, to) = match parts.as_slice() {
                        [from, to] => (*from, *to),
                        _ => return Err(at("input takes a fixture path and a work path".into())),
                    };
                    corpus::safe_relative(from).and(corpus::safe_relative(to)).map_err(at)?;
                    inputs.push((from.to_string(), to.to_string()));
                }
                "timeout-seconds" => {
                    let secs: u64 = v.trim().parse().map_err(|_| at("timeout-seconds takes a whole number".into()))?;
                    if !(1..=MAX_TIMEOUT_SECS).contains(&secs) {
                        return Err(at(format!("timeout-seconds must be 1 to {MAX_TIMEOUT_SECS}")));
                    }
                    timeout = Duration::from_secs(secs);
                }
                "stdin" => stdin = Some(corpus::resolve(&dir, v.trim()).map_err(|e| at(format!("stdin: {e}")))?),
                "oracle" => {
                    use_oracle = match v.trim() {
                        "yes" => true,
                        "no" => false,
                        _ => return Err(at("oracle must be yes or no".into())),
                    }
                }
                "golden-of" => {
                    let of = v.trim();
                    if !is_check_id(of) || !base.join(of).join("case.txt").is_file() {
                        return Err(at(format!("golden-of: no case {of:?}")));
                    }
                    golden_of = Some(base.join(of));
                }
                "golden-line" => {
                    let (from, to) =
                        v.split_once(" => ").ok_or_else(|| at("golden-line takes <golden line> => <line>".into()))?;
                    golden_lines.push((from.trim_start().to_string(), to.to_string()));
                }
                "compare" => {
                    compare = v.split_whitespace().map(String::from).collect();
                    if compare.is_empty() || compare.iter().any(|c| !OUTPUTS.contains(&c.as_str())) {
                        return Err(at(format!("compare takes a subset of {OUTPUTS:?}")));
                    }
                }
                "profiles" => host.profiles = parse_profiles(v).map_err(at)?,
                "release-profiles" => host.release = parse_profiles(v).map_err(at)?,
                "windows-evidence" => {
                    let rel = v.trim();
                    corpus::safe_relative(rel).map_err(at)?;
                    host.windows_evidence = Some(rel.to_string());
                }
                "physical-evidence" => {
                    let rel = v.trim();
                    corpus::safe_relative(rel).map_err(at)?;
                    host.physical_evidence = Some(rel.to_string());
                }
                "expect-exit" => expect_exit = Some(parse_exit_code(v).map_err(at)?),
                "host-env" => {
                    let (name, value) =
                        v.trim().split_once('=').ok_or_else(|| at("host-env takes NAME=VALUE".into()))?;
                    if name.is_empty() || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
                        return Err(at(format!("host-env: bad variable name {name:?}")));
                    }
                    host_env.push((name.to_string(), value.to_string()));
                }
                "stderr-has" => {
                    let text = v.trim();
                    if text.is_empty() {
                        return Err(at("stderr-has takes the start of a line".into()));
                    }
                    stderr_has.push(text.to_string());
                }
                "second-launch" => {
                    if second_launch.is_some() {
                        return Err(at("second-launch is given twice".into()));
                    }
                    second_launch = Some(v.split_whitespace().map(String::from).collect());
                }
                "xfail" => {
                    let ids: Vec<&str> = v.split_whitespace().collect();
                    if ids.is_empty() {
                        return Err(at("xfail takes one or more check ids".into()));
                    }
                    for id in ids {
                        if !is_check_id(id) {
                            return Err(at(format!("xfail: bad check id {id:?} (letters, digits, - and _)")));
                        }
                        if xfail.iter().any(|x| x == id) {
                            return Err(at(format!("xfail: {id} is listed twice")));
                        }
                        xfail.push(id.to_string());
                    }
                }
                "stderr-lacks" => {
                    let text = v.trim();
                    if text.is_empty() {
                        return Err(at("stderr-lacks takes the start of a line".into()));
                    }
                    stderr_lacks.push(text.to_string());
                }
                "audio-record-ms" => {
                    let ms: u32 = v.trim().parse().map_err(|_| at("audio-record-ms takes whole ms".into()))?;
                    if !(1..=MAX_RECORD_MS).contains(&ms) {
                        return Err(at(format!("audio-record-ms must be 1 to {MAX_RECORD_MS}")));
                    }
                    audio.record_ms = Some(ms);
                }
                "audio-tone" => audio.expect.push(parse_tone(v, false).map_err(at)?),
                "audio-inject" => audio.inject.push(parse_tone(v, true).map_err(at)?),
                "audio-hotplug" => audio.hotplug.push(parse_hotplug(v).map_err(at)?),
                "audio-default" => audio.default.push(parse_default(v).map_err(at)?),
                "capture" => {
                    let c = parse_capture(v).map_err(at)?;
                    if captures.iter().any(|x| x.name == c.name) {
                        return Err(at(format!("capture: {} is named twice", c.name)));
                    }
                    if captures.last().is_some_and(|x| x.at_ms > c.at_ms) {
                        return Err(at("capture lines go in time order".into()));
                    }
                    captures.push(c);
                }
                "serial" if v.trim() == "loopback" => serial = true,
                "serial" => return Err(at("serial takes loopback".into())),
                other => return Err(at(format!("unknown key {other:?}"))),
            }
        }
        if serial && (use_oracle || host.profiles.contains(&Profile::NativeWindows)) {
            return Err(format!("{name}/case.txt: serial needs oracle = no and no native-windows profile (D1305)"));
        }
        if let Some(p) = host.release.iter().find(|p| !host.profiles.contains(p)) {
            return Err(format!("{name}/case.txt: release profile {} is not in profiles", p.name()));
        }
        if host.windows_evidence.is_some() && !host.profiles.contains(&Profile::NativeWindows) {
            return Err(format!("{name}/case.txt: windows-evidence needs the native-windows profile"));
        }
        if host.physical_evidence.is_some() != host.profiles.contains(&Profile::PhysicalAudio) {
            return Err(format!(
                "{name}/case.txt: physical-evidence and the physical-audio profile go together (D529)"
            ));
        }
        if golden_of.is_some() && (!use_oracle || dir.join("expected").exists()) {
            return Err(format!("{name}/case.txt: golden-of is for a case with neither goldens nor oracle = no"));
        }
        if !use_oracle && !golden_lines.is_empty() {
            return Err(format!("{name}/case.txt: golden-line needs a golden"));
        }
        if expect_exit.is_some() && use_oracle {
            return Err(format!("{name}/case.txt: expect-exit needs oracle = no (a golden case has its exit golden)"));
        }
        // host-env changes the run minwine makes, so a native run is not a
        // run of the same case; stderr-has and stderr-lacks only check
        // minwine's own log, which a native replay skips (D262, D521).
        if !host_env.is_empty() && host.profiles.contains(&Profile::NativeWindows) {
            return Err(format!(
                "{name}/case.txt: host-env changes minwine's run and has no meaning under native-windows (D521)"
            ));
        }
        if !xfail.is_empty() {
            if use_oracle {
                return Err(format!("{name}/case.txt: xfail needs oracle = no (D533)"));
            }
            if expect_exit.is_some() {
                return Err(format!("{name}/case.txt: xfail and expect-exit cannot both be given (D533)"));
            }
            if host.profiles.iter().all(|p| *p == Profile::NativeWindows) {
                return Err(format!(
                    "{name}/case.txt: xfail applies to minwine's profiles, and this case has only native-windows (D533)"
                ));
            }
        }
        if !captures.is_empty() && !host.profiles.contains(&Profile::NestedWayland) {
            return Err(format!("{name}/case.txt: capture needs the nested-wayland profile (D1031)"));
        }
        if captures.last().is_some_and(|c| u128::from(c.at_ms) >= timeout.as_millis()) {
            return Err(format!("{name}/case.txt: a capture is past timeout-seconds"));
        }
        if second_launch.is_some() && use_oracle {
            return Err(format!("{name}/case.txt: second-launch needs oracle = no (D537)"));
        }
        if audio.inject.len() > 2 {
            return Err(format!("{name}/case.txt: at most one audio-inject per channel"));
        }
        check_audio(&audio, &host.profiles).map_err(|e| format!("{name}/case.txt: {e}"))?;
        if legacy_args.is_some() && !arg_lines.is_empty() {
            return Err(format!("{name}/case.txt: args and arg cannot both be given"));
        }
        let args = legacy_args.unwrap_or(arg_lines);
        let exe = exe.ok_or(format!("{name}/case.txt: missing exe"))?;
        let since = since.ok_or(format!("{name}/case.txt: missing since"))?;
        cases.push(Case {
            name,
            dir,
            exe,
            since,
            args,
            stdin,
            compare,
            oracle: use_oracle,
            golden_of,
            golden_lines,
            files,
            source,
            inputs,
            timeout,
            host,
            expect_exit,
            host_env,
            stderr_has,
            xfail,
            second_launch,
            stderr_lacks,
            audio,
            captures,
            serial,
        });
    }
    check_names(&cases, only)?;
    Ok(cases)
}

fn copy_tree(src: &Path, dst: &Path) -> Result<()> {
    for f in util::walk(src) {
        let rel = f.strip_prefix(src).unwrap();
        let to = dst.join(rel);
        std::fs::create_dir_all(to.parent().unwrap()).map_err(|e| e.to_string())?;
        std::fs::copy(&f, &to).map_err(|e| format!("{}: {e}", f.display()))?;
    }
    Ok(())
}

/// The launcher's source; see the comment at its top.
const LAUNCHER: &str = include_str!("oracle_launch.c");

/// Build the launcher with the pinned llvm-mingw clang.
fn build_launcher(root: &Path) -> Result<PathBuf> {
    let dir = root.join("target/oracle");
    let (src, exe) = (dir.join("launch.c"), dir.join("launch.exe"));
    util::write(&src, LAUNCHER)?;
    let cc = std::env::var("MINGW_CC").unwrap_or_else(|_| "x86_64-w64-mingw32-clang".into());
    util::run(
        Command::new(cc)
            .args(["-O1", "-Wall", "-Werror", "-ffreestanding", "-fno-builtin", "-nostdlib", "-e", "entry"])
            .args(["-Wl,--subsystem,console", "-o"])
            .arg(&exe)
            .arg(&src)
            .arg("-lkernel32"),
    )?;
    Ok(exe)
}

/// Preserve the historical conformance environment explicitly (D97).
pub fn fixture_environment() -> Vec<(String, String)> {
    [("USERNAME", "minwine"), ("USERPROFILE", r"C:\work"), ("TEMP", r"C:\work"), ("TMP", r"C:\work")]
        .into_iter()
        .map(|(k, v)| (k.into(), v.into()))
        .collect()
}

/// Host data for the namespace case, outside the prefix and C: drive.
/// Called only with runner-owned fixture prefixes.
pub fn namespace_fixture(prefix: &Path) -> Result<Vec<(String, String)>> {
    let host = prefix.parent().ok_or("fixture prefix needs parent")?.join("namespace-host");
    std::fs::create_dir_all(&host).map_err(|e| e.to_string())?;
    std::fs::write(host.join("Host.txt"), b"host").map_err(|e| e.to_string())?;
    let host = host.canonicalize().map_err(|e| e.to_string())?;
    let link = prefix.join("drive_c/namespace-link");
    if !link.exists() {
        std::os::unix::fs::symlink(&host, &link).map_err(|e| e.to_string())?;
    }
    let dos = format!("Z:{}", host.join("Host.txt").display().to_string().replace('/', "\\"));
    Ok(vec![("MW_NAMESPACE_HOST".into(), dos)])
}

/// Encode the fixture environment as MINWINE_ENV_<NNN>_<NAME> variables.
fn launcher_env(extra: &[(String, String)]) -> Result<Vec<(String, String)>> {
    let nproc = std::thread::available_parallelism().map_or(1, |n| n.get() as u32);
    let mut vars = fixture_environment();
    vars.extend_from_slice(extra);
    let vars = loader::process::environment(nproc, &vars).map_err(|e| e.to_string())?;
    Ok(vars.into_iter().enumerate().map(|(i, (k, v))| (format!("MINWINE_ENV_{i:03}_{k}"), v)).collect())
}

/// The key Wine reads the Windows version from when no `Version` is set
/// under `HKCU\Software\Wine` (D602).
const CURRENT_VERSION_KEY: &str = r"HKEY_LOCAL_MACHINE\Software\Microsoft\Windows NT\CurrentVersion";

/// The prefix registry values that make Wine report the version minwine
/// reports (`nt_types::layout`), as `reg add` name, type and data (D602).
/// Wine takes the major and minor numbers from the two DWORDs and the build
/// from `CurrentBuildNumber`; `CurrentBuild` is set to the same build so a
/// program reading either value sees one version. The fresh prefix has no
/// `Version` value, and none is written: Wine's `win10` reports 10.0.19045
/// and `win11` 10.0.22000, neither of them minwine's build.
fn version_values() -> [(&'static str, &'static str, String); 4] {
    use nt_types::layout::{OS_BUILD, OS_MAJOR, OS_MINOR};
    [
        ("CurrentMajorVersionNumber", "REG_DWORD", OS_MAJOR.to_string()),
        ("CurrentMinorVersionNumber", "REG_DWORD", OS_MINOR.to_string()),
        ("CurrentBuildNumber", "REG_SZ", OS_BUILD.to_string()),
        ("CurrentBuild", "REG_SZ", OS_BUILD.to_string()),
    ]
}

pub fn run(root: &Path, wine: Option<String>, only: &[String]) -> Result<()> {
    let wine = wine.or_else(|| std::env::var("WINE").ok()).unwrap_or_else(|| "wine".into());
    let wineserver = std::env::var("WINESERVER").unwrap_or_else(|_| "wineserver".into());
    let version = util::output(Command::new(&wine).arg("--version"))?;
    let version = version.trim().to_string();
    println!("oracle: {version}");

    let cases = load_cases(root, only)?;
    if cases.is_empty() {
        return Err("no conformance cases selected".into());
    }
    let prefix = root.join("target/oracle/prefix");
    let _ = std::fs::remove_dir_all(&prefix);
    std::fs::create_dir_all(&prefix).map_err(|e| e.to_string())?;
    let env = |c: &mut Command| {
        c.env("WINEPREFIX", &prefix)
            .env("WINEARCH", "win64")
            .env("WINEDEBUG", "-all")
            .env("WINEDLLOVERRIDES", "mscoree,mshtml=;winedbg.exe=d")
            .env("LANG", "C.UTF-8")
            .env("LC_ALL", "C.UTF-8")
            .env("TZ", "UTC")
            .env("VK_LOADER_DRIVERS_DISABLE", "*")
            .env_remove("DISPLAY")
            .env_remove("WAYLAND_DISPLAY");
    };
    let mut c = Command::new(&wine);
    env(&mut c);
    bounded(c.args(["wineboot", "-i"]), SETUP_LIMIT)?;
    for (name, ty, data) in version_values() {
        let mut c = Command::new(&wine);
        env(&mut c);
        bounded(c.args(["reg", "add", CURRENT_VERSION_KEY, "/v", name, "/t", ty, "/d", &data, "/f"]), SETUP_LIMIT)?;
    }
    let mut c = Command::new(&wineserver);
    env(&mut c);
    bounded(c.arg("-w"), SETUP_LIMIT)?;

    let launcher = build_launcher(root)?;
    let launch_dir = prefix.join("drive_c/minwine-oracle");
    std::fs::create_dir_all(&launch_dir).map_err(|e| e.to_string())?;
    std::fs::copy(&launcher, launch_dir.join("launch.exe")).map_err(|e| format!("{}: {e}", launcher.display()))?;
    for case in cases.iter().filter(|c| {
        if !c.oracle {
            println!("{}: no oracle (self-checking)", c.name);
        } else if let Some(of) = &c.golden_of {
            println!("{}: the goldens are {}'s", c.name, of.file_name().unwrap_or_default().to_string_lossy());
        }
        c.oracle && c.golden_of.is_none()
    }) {
        let drive_c = prefix.join("drive_c");
        let (work, app) = (drive_c.join("work"), drive_c.join("app"));
        let _ = std::fs::remove_dir_all(&work);
        let _ = std::fs::remove_dir_all(&app);
        std::fs::create_dir_all(&work).map_err(|e| e.to_string())?;
        std::fs::create_dir_all(&app).map_err(|e| e.to_string())?;
        std::fs::create_dir_all(drive_c.join("ProgramData")).map_err(|e| e.to_string())?;
        corpus::stage(root, case, &app)?;
        corpus::copy_inputs(case, &work)?;

        // The capture goes to a sibling directory and replaces the goldens
        // only once it has completed, so a timeout or a launcher failure keeps
        // the previous goldens (D112).
        let expected = case.dir.join("expected");
        let staging = case.dir.join("expected.new");
        let _ = std::fs::remove_dir_all(&staging);
        std::fs::create_dir_all(&staging).map_err(|e| e.to_string())?;
        let captured = (|| -> Result<i32> {
            let stdout = std::fs::File::create(staging.join("stdout")).map_err(|e| e.to_string())?;
            let stderr = std::fs::File::create(staging.join("stderr")).map_err(|e| e.to_string())?;
            let stdin = match &case.stdin {
                Some(p) => Stdio::from(std::fs::File::open(p).map_err(|e| format!("{}: {e}", p.display()))?),
                None => Stdio::null(),
            };
            let mut c = Command::new(&wine);
            env(&mut c);
            let extra = if case.name == "prefix_namespace" { namespace_fixture(&prefix)? } else { Vec::new() };
            let guest_env = launcher_env(&extra)?;
            c.envs(guest_env.iter().map(|(k, v)| (k, v)));
            let mut child = c
                .arg(r"C:\minwine-oracle\launch.exe")
                .arg(format!(r"C:\app\{}", case.exe.replace('/', "\\")))
                .args(&case.args)
                .current_dir(&work)
                .stdin(stdin)
                .stdout(stdout)
                .stderr(stderr)
                .spawn()
                .map_err(|e| format!("{}: {e}", case.name))?;
            let code = match conformance::run_bounded(&mut child, case.timeout)? {
                Ended::Exit(code) => code,
                ended => return Err(format!("{}: {ended}", case.name)),
            };
            util::write(&staging.join("exit"), &format!("{code}\n"))?;
            util::write(&staging.join("wine-version"), &format!("{version}\n"))?;
            copy_tree(&work, &staging.join("work"))?;
            Ok(code)
        })();
        let code = match captured {
            Ok(code) => code,
            Err(e) => {
                let _ = std::fs::remove_dir_all(&staging);
                return Err(format!("{e} (the previous goldens are kept)"));
            }
        };
        let _ = std::fs::remove_dir_all(&expected);
        std::fs::rename(&staging, &expected).map_err(|e| format!("{}: {e}", expected.display()))?;
        println!("{}: exit {code}", case.name);
    }
    let mut c = Command::new(&wineserver);
    env(&mut c);
    let _ = bounded(c.arg("-k"), SHUTDOWN_LIMIT);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn case_dir(name: &str, text: &str) -> PathBuf {
        // Tests run in parallel and may reuse a name, so each call gets its own directory.
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let unique = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!("minwine-cases-{name}-{}-{unique}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let dir = root.join("tests/conformance/c");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("case.txt"), text).unwrap();
        std::fs::write(dir.join("stdin.txt"), b"").unwrap();
        root
    }

    fn load(name: &str, text: &str) -> Result<Vec<Case>> {
        load_cases(&case_dir(name, text), &[])
    }

    /// Wine reads the build from `CurrentBuildNumber` and the numbers from
    /// the two DWORDs; all of them follow minwine's version (D602).
    #[test]
    fn the_prefix_reports_minwines_version() {
        let values = version_values();
        let get = |n: &str| values.iter().find(|(name, ..)| *name == n).map(|(_, ty, data)| (*ty, data.as_str()));
        assert_eq!(get("CurrentBuildNumber"), Some(("REG_SZ", "26100")));
        assert_eq!(get("CurrentBuild"), Some(("REG_SZ", "26100")));
        assert_eq!(get("CurrentMajorVersionNumber"), Some(("REG_DWORD", "10")));
        assert_eq!(get("CurrentMinorVersionNumber"), Some(("REG_DWORD", "0")));
        assert!(get("Version").is_none());
    }

    /// A 32-bit twin is compared with the x64 program's goldens, less the
    /// lines the pointer's size changes (D1150).
    #[test]
    fn a_case_can_have_another_ones_goldens() {
        let base = "exe = a.exe\nsince = M1\n";
        assert!(load("g-none", &format!("{base}golden-of = missing\n")).is_err());
        assert!(load("g-line", &format!("{base}oracle = no\ngolden-line = a => b\n")).is_err());
        assert!(load("g-no", &format!("{base}oracle = no\ngolden-of = c\n")).is_err());
        let c = load("g", &format!("{base}golden-of = c\ngolden-line = size 8 => size 4\n")).unwrap().remove(0);
        assert_eq!(c.expected_dir(), c.dir.join("expected"));
        assert_eq!(c.golden_stdout(b"x\r\nsize 8\r\nsize 80\r\n".to_vec()).unwrap(), b"x\r\nsize 4\r\nsize 80\r\n");
        assert_eq!(c.golden_stdout(b"size 8".to_vec()).unwrap(), b"size 4");
        assert_eq!(c.golden_stdout(b"  size 8\n \n".to_vec()).unwrap(), b"  size 4\n \n");
        assert!(c.golden_stdout(b"x\r\n".to_vec()).is_err());
    }

    #[test]
    fn arguments_are_taken_as_one_each() {
        assert_eq!(parse_argument("plain").unwrap(), "plain");
        assert_eq!(parse_argument("  spaced out  ").unwrap(), "spaced out");
        assert_eq!(parse_argument(r"C:\work\x").unwrap(), r"C:\work\x");
        assert_eq!(parse_argument(r#""a b""#).unwrap(), "a b");
        assert_eq!(parse_argument(r#""""#).unwrap(), "");
        assert_eq!(parse_argument(r#""say \"hi\"""#).unwrap(), r#"say "hi""#);
        assert_eq!(parse_argument(r#""dir\\sub""#).unwrap(), r"dir\sub");
        assert_eq!(parse_argument(r#""keep\n""#).unwrap(), r"keep\n");
        assert!(parse_argument(r#""open"#).is_err());
        assert!(parse_argument(r#""a" b"#).is_err());
    }

    #[test]
    fn legacy_args_and_arg_lines_stay_separate() {
        let cases = load("legacy", "exe = a.exe\nsince = M7\nargs = one two\n").unwrap();
        assert_eq!(cases[0].args, vec!["one", "two"]);
        assert_eq!(cases[0].source, Source::GuestProgs);
        assert_eq!(cases[0].timeout, CASE_TIMEOUT);

        let cases = load("arg", "exe = a.exe\nsince = M7\narg = \"\"\narg = x y\n").unwrap();
        assert_eq!(cases[0].args, vec!["", "x y"]);
        assert!(load("mixed", "exe = a.exe\nsince = M7\nargs = a\narg = b\n").is_err());
    }

    #[test]
    fn unknown_names_fail() {
        let root = case_dir("unknown", "exe = a.exe\nsince = M7\n");
        assert!(load_cases(&root, &["c".into()]).is_ok());
        assert!(load_cases(&root, &["nope".into()]).is_err());
    }

    #[test]
    fn schema_keys_are_checked() {
        let base = "exe = a.exe\nsince = M7\n";
        assert!(load("src", &format!("{base}source = elsewhere\n")).is_err());
        assert!(load("in1", &format!("{base}input = only-one\n")).is_err());
        assert!(load("in2", &format!("{base}input = ../escape x\n")).is_err());
        assert!(load("tmo0", &format!("{base}timeout-seconds = 0\n")).is_err());
        assert!(load("tmo9", &format!("{base}timeout-seconds = 99999\n")).is_err());
        assert!(load("unknown", &format!("{base}owner = me\n")).is_err());
        let cases = load(
            "ok",
            &format!("{base}source = corpus\ninput = stdin.txt sub/in.txt\ntimeout-seconds = 120\nstdin = stdin.txt\n"),
        )
        .unwrap();
        assert_eq!(cases[0].source, Source::Corpus);
        assert_eq!(cases[0].inputs, vec![("stdin.txt".to_string(), "sub/in.txt".to_string())]);
        assert_eq!(cases[0].timeout, Duration::from_secs(120));
        assert!(cases[0].stdin.is_some());
    }

    #[test]
    fn host_environment_and_stderr_keys_are_parsed_and_checked() {
        let base = "exe = a.exe\nsince = M9\noracle = no\n";
        let c = load(
            "he-ok",
            &format!(
                "{base}host-env = MINWINE_X=off\nhost-env = B_2=a=b\nstderr-has = minwine[guest]: io\n\
                 stderr-lacks = minwine[guest]: x FAIL\n"
            ),
        )
        .unwrap();
        assert_eq!(c[0].host_env, vec![("MINWINE_X".into(), "off".into()), ("B_2".into(), "a=b".into())]);
        assert_eq!(c[0].stderr_has, vec!["minwine[guest]: io".to_string()]);
        assert_eq!(c[0].stderr_lacks, vec!["minwine[guest]: x FAIL".to_string()]);
        assert!(load("he-lacks", &format!("{base}stderr-lacks =\n")).is_err(), "empty text");
        assert!(load("he-name", &format!("{base}host-env = A-B=1\n")).is_err(), "bad name");
        assert!(load("he-novalue", &format!("{base}host-env = AB\n")).is_err(), "no =");
        assert!(load("he-empty", &format!("{base}stderr-has =\n")).is_err(), "empty text");
        assert!(
            load("he-native", &format!("{base}profiles = no-display native-windows\nhost-env = A=1\n")).is_err(),
            "host-env changes minwine's run: no native claim (D521)"
        );
        // stderr-has and stderr-lacks describe minwine's log only: the case
        // keeps them and may claim native evidence (D521).
        let native = load(
            "he-native-stderr",
            &format!(
                "{base}profiles = no-display native-windows\nrelease-profiles = no-display native-windows\n\
                 windows-evidence = docs/m9-evidence/x\nstderr-has = minwine[guest]: restriction x\n\
                 stderr-lacks = minwine[guest]: winmm:\n"
            ),
        )
        .unwrap();
        assert_eq!(native[0].stderr_has, vec!["minwine[guest]: restriction x".to_string()]);
        assert_eq!(native[0].stderr_lacks, vec!["minwine[guest]: winmm:".to_string()]);
        assert_eq!(native[0].host.windows_evidence.as_deref(), Some("docs/m9-evidence/x"));
    }

    #[test]
    fn host_profiles_are_parsed_and_checked() {
        let base = "exe = a.exe\nsince = M9\n";
        let plain = load("hp-default", base).unwrap();
        assert_eq!(plain[0].host, HostMeta::default());
        assert_eq!(plain[0].host.profiles, vec![Profile::NoDisplay]);

        let full = load(
            "hp-full",
            &format!(
                "{base}profiles = nested-wayland physical-desktop native-windows\n\
                 release-profiles = nested-wayland native-windows\n\
                 windows-evidence = docs/m9-evidence/x\n"
            ),
        )
        .unwrap();
        let h = &full[0].host;
        assert_eq!(h.profiles, vec![Profile::NestedWayland, Profile::PhysicalDesktop, Profile::NativeWindows]);
        assert_eq!(h.release, vec![Profile::NestedWayland, Profile::NativeWindows]);
        assert_eq!(h.windows_evidence.as_deref(), Some("docs/m9-evidence/x"));

        assert!(load("hp-unknown", &format!("{base}profiles = gui-wayland\n")).is_err(), "unknown profile");
        assert!(load("hp-empty", &format!("{base}profiles =\n")).is_err(), "empty list");
        assert!(load("hp-twice", &format!("{base}profiles = no-display no-display\n")).is_err(), "duplicate");
        assert!(
            load("hp-release", &format!("{base}profiles = no-display\nrelease-profiles = native-windows\n")).is_err(),
            "release profile outside profiles"
        );
        assert!(
            load("hp-evidence", &format!("{base}windows-evidence = docs/m9-evidence/x\n")).is_err(),
            "evidence without native-windows"
        );
        assert!(
            load("hp-escape", &format!("{base}profiles = native-windows\nwindows-evidence = ../outside\n")).is_err(),
            "evidence path escapes the repository"
        );
    }

    #[test]
    fn expect_exit_is_parsed_and_checked() {
        let base = "exe = a.exe\nsince = M9\noracle = no\n";
        assert_eq!(load("ee-none", base).unwrap()[0].expect_exit, None);
        assert_eq!(load("ee-none", base).unwrap()[0].expected_exit(), 0);
        let hex = load("ee-hex", &format!("{base}expect-exit = 0xE0424200\n")).unwrap();
        assert_eq!(hex[0].expect_exit, Some(0xE042_4200));
        let upper = load("ee-upper", &format!("{base}expect-exit = 0Xe0424200\n")).unwrap();
        assert_eq!(upper[0].expect_exit, Some(0xE042_4200));
        let dec = load("ee-dec", &format!("{base}expect-exit = 3762438656\n")).unwrap();
        assert_eq!(dec[0].expected_exit(), 0xE042_4200);
        assert_eq!(load("ee-zero", &format!("{base}expect-exit = 0\n")).unwrap()[0].expect_exit, Some(0));
        for bad in ["", "-1", "0x", "0x1_0000_0000", "4294967296", "0xE042420G", "ten"] {
            assert!(load("ee-bad", &format!("{base}expect-exit = {bad}\n")).is_err(), "{bad:?}");
        }
        let golden = "exe = a.exe\nsince = M9\nexpect-exit = 3\n";
        assert!(load("ee-golden", golden).is_err(), "a golden case has its exit golden");
    }

    #[test]
    fn second_launch_is_parsed_and_checked() {
        let base = "exe = a.exe\nsince = M9\noracle = no\n";
        assert_eq!(load("sl-none", base).unwrap()[0].second_launch, None);
        let c = load("sl-ok", &format!("{base}second-launch = second x\n")).unwrap();
        assert_eq!(c[0].second_launch, Some(vec!["second".to_string(), "x".to_string()]));
        let c = load("sl-empty", &format!("{base}second-launch =\n")).unwrap();
        assert_eq!(c[0].second_launch, Some(Vec::new()), "no arguments");
        assert!(load("sl-twice", &format!("{base}second-launch = a\nsecond-launch = b\n")).is_err());
        assert!(load("sl-golden", "exe = a.exe\nsince = M9\nsecond-launch = a\n").is_err());
    }

    #[test]
    fn xfail_is_parsed_and_checked() {
        let base = "exe = a.exe\nsince = M9\noracle = no\n";
        assert!(load("xf-none", base).unwrap()[0].xfail.is_empty());
        let c = load("xf-ok", &format!("{base}xfail = B3 B4\nxfail = name_with-dash\n")).unwrap();
        assert_eq!(c[0].xfail, vec!["B3", "B4", "name_with-dash"]);
        assert!(load("xf-empty", &format!("{base}xfail =\n")).is_err(), "no ids");
        assert!(load("xf-bad", &format!("{base}xfail = B3 b.4\n")).is_err(), "bad id");
        assert!(load("xf-twice", &format!("{base}xfail = B3\nxfail = B3\n")).is_err(), "listed twice");
        assert!(load("xf-golden", "exe = a.exe\nsince = M9\nxfail = B3\n").is_err(), "needs oracle = no");
        assert!(load("xf-exit", &format!("{base}expect-exit = 3\nxfail = B3\n")).is_err(), "with expect-exit");
        assert!(
            load("xf-native", &format!("{base}profiles = native-windows\nxfail = B3\n")).is_err(),
            "native-windows only"
        );
        let both = load("xf-both", &format!("{base}profiles = nested-wayland native-windows\nxfail = B3\n")).unwrap();
        assert_eq!(both[0].xfail, vec!["B3"]);
    }

    #[test]
    fn exit_codes_convert_to_what_cmd_records() {
        assert_eq!(signed_exit(0xE042_4200), -532_528_640);
        assert_eq!(signed_exit(0), 0);
        assert_eq!(signed_exit(1), 1);
        assert_eq!(signed_exit(0x7FFF_FFFF), 2_147_483_647);
        assert_eq!(signed_exit(0x8000_0000), -2_147_483_648);
        assert_eq!(signed_exit(u32::MAX), -1);
        assert_eq!(parse_exit_code("0xE0424200").map(signed_exit), Ok(-532_528_640));
    }

    #[test]
    fn physical_evidence_goes_with_the_physical_audio_profile() {
        let base = "exe = a.exe\nsince = M9\noracle = no\naudio-record-ms = 3000\n\
                    audio-tone = left 1000 0.5 500 100..800\n";
        let c = load(
            "ph-ok",
            &format!(
                "{base}profiles = audio-loopback physical-audio\nphysical-evidence = docs/m9-evidence/task32-physical\n"
            ),
        )
        .unwrap();
        assert_eq!(c[0].host.physical_evidence.as_deref(), Some("docs/m9-evidence/task32-physical"));
        assert!(load("ph-missing", &format!("{base}profiles = audio-loopback physical-audio\n")).is_err());
        assert!(load("ph-stray", &format!("{base}profiles = audio-loopback\nphysical-evidence = docs/x\n")).is_err());
        assert!(
            load("ph-escape", &format!("{base}profiles = audio-loopback physical-audio\nphysical-evidence = ../x\n"))
                .is_err()
        );
    }

    #[test]
    fn audio_keys_are_parsed_and_checked() {
        let base = "exe = a.exe\nsince = M9\noracle = no\nprofiles = audio-loopback\n";
        let c = load(
            "au-ok",
            &format!(
                "{base}audio-record-ms = 3000\naudio-tone = left 1000 0.5 500 100..800\n\
                 audio-tone = right 1500 0.25 500 100..800\naudio-inject = right 440 1 300 200\n"
            ),
        )
        .unwrap();
        let a = &c[0].audio;
        assert_eq!(a.record_ms, Some(3000));
        let left = Tone {
            channel: Channel::Left,
            hz: 1000,
            peak: 0.5,
            duration_ms: 500,
            start_min_ms: 100,
            start_max_ms: 800,
        };
        assert_eq!(a.expect[0], left);
        assert_eq!(a.expect[1].channel, Channel::Right);
        assert_eq!(
            a.inject,
            [Tone {
                channel: Channel::Right,
                hz: 440,
                peak: 1.0,
                duration_ms: 300,
                start_min_ms: 200,
                start_max_ms: 200
            }]
        );
        assert!(load("au-none", base).unwrap()[0].audio.is_empty());

        assert_eq!(parse_tone("left 1000 0.5 500 0..0", false).unwrap().start_max_ms, 0);
        for bad in [
            "",
            "middle 1000 0.5 500 0..10",
            "left 10 0.5 500 0..10",
            "left 20001 0.5 500 0..10",
            "left 1000.5 0.5 500 0..10",
            "left 1000 0 500 0..10",
            "left 1000 1.5 500 0..10",
            "left 1000 x 500 0..10",
            "left 1000 0.5 99 0..10",
            "left 1000 0.5 500 10..0",
            "left 1000 0.5 500 10",
            "left 1000 0.5 500 0..10 extra",
        ] {
            assert!(parse_tone(bad, false).is_err(), "{bad:?}");
        }
        assert!(parse_tone("left 1000 0.5 500 0..10", true).is_err(), "an injection has one offset");
        assert!(parse_tone("left 1000 0.5 500 -5", true).is_err());

        let rec = "audio-record-ms = 2000\n";
        let bad = |name: &str, text: &str| load(name, &format!("{base}{text}")).is_err();
        assert!(load("au-profile", "exe = a.exe\nsince = M9\naudio-record-ms = 10\n").is_err(), "needs audio-loopback");
        assert!(bad("au-norec", "audio-tone = left 1000 0.5 500 0..10\n"), "a tone needs a recording");
        assert!(bad("au-long", &format!("{rec}audio-tone = left 1000 0.5 500 0..1600\n")), "ends past the recording");
        assert!(!bad("au-fits", &format!("{rec}audio-tone = left 1000 0.5 500 0..1500\n")));
        assert!(bad(
            "au-twice",
            &format!("{rec}audio-tone = left 1000 0.5 500 0..10\naudio-tone = left 2000 0.5 500 0..10\n")
        ));
        assert!(
            bad(
                "au-close",
                &format!("{rec}audio-tone = left 1000 0.5 500 0..10\naudio-tone = right 1015 0.5 500 0..10\n")
            ),
            "a swap would not show"
        );
        assert!(
            !bad(
                "au-apart",
                &format!("{rec}audio-tone = left 1000 0.5 500 0..10\naudio-tone = left 1000 0.5 500 600..700\n")
            ),
            "one channel's tones apart in time"
        );
        assert!(bad("au-inj2", "audio-inject = left 1000 0.5 500 0\naudio-inject = left 900 0.5 500 0\n"));
        assert!(bad(
            "au-three",
            &format!(
                "{rec}audio-tone = left 1000 0.5 500 0..10\naudio-tone = right 2000 0.5 500 0..10\naudio-tone = right 3000 0.5 500 0..10\n"
            )
        ));
        assert!(bad("au-rec0", "audio-record-ms = 0\n"));
        assert!(bad("au-rec-big", "audio-record-ms = 60001\n"));
        assert!(!bad("au-inject-only", "audio-inject = left 1000 0.5 500 0\n"), "an injection needs no recording");
        // audio-hotplug (D491).
        let hp = load("au-hp", &format!("{base}audio-hotplug = add 1500\naudio-hotplug = remove 4500\n")).unwrap();
        assert_eq!(
            hp[0].audio.hotplug,
            [Hotplug { add: true, at_ms: 1500 }, Hotplug { add: false, at_ms: 4500 }],
            "in order"
        );
        assert!(!bad("au-hp-end-added", "audio-hotplug = add 0\n"), "the node may stay to the end");
        assert!(bad("au-hp-remove-first", "audio-hotplug = remove 100\n"), "starts with add");
        assert!(bad("au-hp-twice", "audio-hotplug = add 100\naudio-hotplug = add 200\n"), "alternates");
        assert!(bad("au-hp-order", "audio-hotplug = add 200\naudio-hotplug = remove 200\n"), "strictly later");
        assert!(bad("au-hp-back", "audio-hotplug = add 200\naudio-hotplug = remove 100\n"), "in time order");
        assert!(bad("au-hp-verb", "audio-hotplug = plug 100\n"));
        assert!(bad("au-hp-ms", "audio-hotplug = add 1.5\n"));
        assert!(bad("au-hp-late", "audio-hotplug = add 60001\n"));
        assert!(bad("au-hp-arity", "audio-hotplug = add\n"));
        let nine: String =
            (0..9).map(|i| format!("audio-hotplug = {} {}\n", ["add", "remove"][i % 2], 100 * i)).collect();
        assert!(bad("au-hp-nine", &nine), "at most 8");
        assert!(
            load("au-hp-profile", "exe = a.exe\nsince = M9\naudio-hotplug = add 100\n").is_err(),
            "needs audio-loopback"
        );
        // audio-default (D495).
        let moves = "audio-hotplug = add 1000\naudio-default = hotplug 1500\naudio-hotplug = remove 3000\n\
                     audio-default = test 3500\n";
        let d = load("au-def", &format!("{base}{moves}")).unwrap();
        assert_eq!(
            d[0].audio.default,
            [DefaultSink { hotplug: true, at_ms: 1500 }, DefaultSink { hotplug: false, at_ms: 3500 }]
        );
        assert!(!bad("au-def-test", "audio-default = test 100\n"), "test alone");
        assert!(
            !bad(
                "au-def-before-remove",
                "audio-hotplug = add 100\naudio-default = hotplug 200\naudio-default = test 300\n"
            ),
            "the sink may stay"
        );
        assert!(bad("au-def-absent", "audio-default = hotplug 100\naudio-default = test 200\n"), "no sink yet");
        assert!(
            bad(
                "au-def-removed",
                "audio-hotplug = add 100\naudio-hotplug = remove 200\naudio-default = hotplug 300\naudio-default = test 400\n"
            ),
            "the sink went"
        );
        assert!(
            bad("au-def-last", "audio-hotplug = add 100\naudio-default = hotplug 200\n"),
            "the last line names test"
        );
        assert!(
            bad("au-def-same-time", "audio-hotplug = add 100\naudio-default = test 100\n"),
            "never at an audio-hotplug time"
        );
        assert!(bad("au-def-order", "audio-default = test 200\naudio-default = test 200\n"), "strictly later");
        assert!(bad("au-def-back", "audio-default = test 200\naudio-default = test 100\n"), "in time order");
        assert!(bad("au-def-sink", "audio-default = mic 100\n"));
        assert!(bad("au-def-ms", "audio-default = test 1.5\n"));
        assert!(bad("au-def-late", "audio-default = test 60001\n"));
        assert!(bad("au-def-arity", "audio-default = test\n"));
        let nine: String = (0..9).map(|i| format!("audio-default = test {}\n", 100 * i + 1)).collect();
        assert!(bad("au-def-nine", &nine), "at most 8");
        assert!(
            load("au-def-profile", "exe = a.exe\nsince = M9\naudio-default = test 100\n").is_err(),
            "needs audio-loopback"
        );
    }

    #[test]
    fn m9_cases_in_the_repository_declare_their_profiles() {
        let root = util::root();
        let names: Vec<String> = ["m9_window", "m9_callback_abi", "m9_platform_video"].map(String::from).to_vec();
        let cases = load_cases(&root, &names).unwrap();
        for c in &cases {
            assert_eq!(c.since, 9, "{}", c.name);
            assert!(!c.oracle, "{} is self-checking", c.name);
        }
        let window = cases.iter().find(|c| c.name == "m9_window").unwrap();
        assert_eq!(window.host.release, vec![Profile::NestedWayland, Profile::NativeWindows]);
        assert_eq!(window.host.windows_evidence.as_deref(), Some("docs/m9-evidence/task04-windows"));
    }

    #[test]
    fn captures_need_the_nested_profile_and_go_in_time_order() {
        let head = "exe = a.exe\nsince = M11\noracle = no\nprofiles = nested-wayland\n";
        let cases = load("cap_ok", &format!("{head}capture = 500 first\ncapture = 900 second-one\n")).unwrap();
        assert_eq!(
            cases[0].captures,
            [Capture { at_ms: 500, name: "first".into() }, Capture { at_ms: 900, name: "second-one".into() }]
        );
        for (name, text, why) in [
            ("cap_order", format!("{head}capture = 900 a\ncapture = 500 b\n"), "time order"),
            ("cap_twice", format!("{head}capture = 1 a\ncapture = 2 a\n"), "named twice"),
            ("cap_name", format!("{head}capture = 1 a/b\n"), "bad name"),
            ("cap_ms", format!("{head}capture = soon a\n"), "whole ms"),
            ("cap_late", format!("{head}timeout-seconds = 1\ncapture = 1000 a\n"), "past timeout"),
            ("cap_profile", "exe = a.exe\nsince = M11\noracle = no\ncapture = 1 a\n".into(), "nested-wayland"),
        ] {
            let e = load(name, &text).err().unwrap_or_default();
            assert!(e.contains(why), "{name}: {e}");
        }
    }
}
