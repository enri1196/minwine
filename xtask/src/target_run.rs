//! `cargo xtask targets fetch|run|fixtures`: the reproducible runner of the
//! selected target programs (M9 Task 45; plan §5.2, D99, D241, D242, D542).
//!
//! Each runnable target has a case file, `tests/targets/<id>/case.txt`,
//! beside its fixtures. The manifest says what the program is and pins its
//! download; the case file says how to stage and run it and what its end
//! state is. Plain `key = value` lines, `#` starts a comment:
//!
//! ```text
//! companion = <name> <sha256> <https url>   another pinned download; its hash
//!                                           must appear in the manifest entry
//! unpack = artifact|<companion> <dir>       unzip into the app directory (`.`)
//! copy = <staged path> <staged path>
//! fixture = <file beside case.txt> <staged path>
//! verify = <staged path> <sha256>          a staged file's pinned hash
//! blocked = <reason>                        the case cannot run yet
//!
//! [run <name>]                              one launch, in file order
//! exe = <staged path>
//! arg = <one argument>                      repeated, in order
//! env = NAME=value                          the program's (guest) environment
//! timeout-seconds = <1..3600>
//! step = sleep <ms> | wait-window <title glob> [seconds] | launch <arg>...
//!      | key [ctrl+|alt+|shift+|super+]<key> | text <string> | click <x> <y>
//! check = exit <code> | stdout-line <glob> | stderr-line <glob>
//!       | stdout-count <n> <glob> | stderr-count <n> <glob>
//!       | file-sha256 <staged path> <sha256> | file-same <staged path> <fixture>
//!       | file-line <staged path> <glob> | launched-exit <code> <seconds>
//! ```
//!
//! Globs are `util::glob`'s (`*`, `?`, case-insensitive) over whole lines.
//! A run passes only when every check holds, no step failed, it did not
//! time out and no process was left behind.
//!
//! Downloads land in `target/targets-cache/<sha256>/<file>` and are kept only
//! when their SHA-256 matches; a verified file is never fetched again. A run
//! stages from the cache (verifying again) into a fresh
//! `target/targets-run/<id>/<UTC time>-<engine>/`, writes `metadata.json`
//! (what makes it reproducible) and `result.json`, and runs in a nested
//! cosmic-comp it starts in an owned runtime directory (D238, D241), never
//! the user's session. Nothing may play audio: SDL's audio driver is
//! `dummy`, PulseAudio and PipeWire are out of reach (the owned runtime
//! directory has no sockets; `PULSE_SERVER` and `PIPEWIRE_REMOTE` name
//! nothing), and Proton's winepulse and winealsa are disabled.
//!
//! Input injection (`key`, `text`, `click`) is not supported yet: the
//! nested compositor offers it only through interfaces that pass file
//! descriptors (a virtual keyboard's keymap, the EIS socket), which xtask
//! cannot do without a new dependency (Task 45 slice 1 report).

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use crate::bench;
use crate::conformance::{self, Ended};
use crate::corpus::{self, safe_relative};
use crate::m9check::{self, Json};
use crate::targets::{self, Target};
use crate::util::{self, Result};
use crate::wayland;

pub const CASES: &str = "tests/targets";
pub const CACHE: &str = "target/targets-cache";
pub const RUNS: &str = "target/targets-run";
pub const METADATA_SCHEMA: &str = "minwine-target-metadata/1";
pub const RESULT_SCHEMA: &str = "minwine-target-result/1";
/// Every process a run starts carries this variable, so a descendant that
/// left the process group (wineserver, a detached helper) is still found.
const MARK: &str = "MINWINE_TARGET_RUN";
const MAX_TIMEOUT_SECS: u64 = 3600;
const DEFAULT_TIMEOUT_SECS: u64 = 120;
/// Proton's first launch creates its prefix.
const PROTON_INIT: Duration = Duration::from_secs(600);
/// Host variables that would reach an audio server.
const AUDIO_VARS: [&str; 3] = ["PULSE_SERVER", "PIPEWIRE_REMOTE", "PIPEWIRE_RUNTIME_DIR"];
const NAMED_KEYS: [&str; 15] = [
    "Return",
    "Escape",
    "Tab",
    "BackSpace",
    "Delete",
    "Insert",
    "Home",
    "End",
    "Prior",
    "Next",
    "Left",
    "Right",
    "Up",
    "Down",
    "space",
];

// ------------------------------------------------------------ case files

/// A pinned download.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Download {
    /// `artifact`, or the companion's name.
    pub name: String,
    pub url: String,
    pub sha256: String,
}

impl Download {
    /// The file name the URL ends with.
    pub fn file_name(&self) -> &str {
        self.url.rsplit('/').next().unwrap_or_default()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stage {
    Unpack { from: String, dest: String },
    Copy { from: String, to: String },
    Fixture { file: String, to: String },
    Verify { path: String, sha256: String },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    Sleep(Duration),
    WaitWindow { title: String, limit: Duration },
    Launch(Vec<String>),
    Key(String),
    Text(String),
    Click(i32, i32),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stream {
    Stdout,
    Stderr,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Check {
    Exit(i32),
    Line(Stream, String),
    Count(Stream, usize, String),
    FileSha256(String, String),
    FileSame(String, String),
    FileLine(String, String),
    LaunchedExit(i32, Duration),
}

impl Check {
    /// The staged file a check reads, kept with the run's logs.
    fn file(&self) -> Option<&str> {
        match self {
            Check::FileSha256(p, _) | Check::FileSame(p, _) | Check::FileLine(p, _) => Some(p),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Run {
    pub name: String,
    pub exe: String,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
    pub timeout: Duration,
    pub steps: Vec<Step>,
    /// Each with its case-file text, for reports.
    pub checks: Vec<(Check, String)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Case {
    pub id: String,
    pub companions: Vec<Download>,
    pub stages: Vec<Stage>,
    pub blocked: Option<String>,
    pub runs: Vec<Run>,
}

fn is_sha256(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn identifier(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

/// `[ctrl+|alt+|shift+|super+]...<key>`: a letter or digit, F1 to F12, or a
/// named key.
fn valid_key(s: &str) -> bool {
    let mut parts: Vec<&str> = s.split('+').collect();
    let Some(key) = parts.pop() else { return false };
    let mods_ok = parts.iter().all(|m| ["ctrl", "alt", "shift", "super"].contains(m));
    let single = key.len() == 1 && key.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit());
    let function = key.strip_prefix('F').and_then(|n| n.parse::<u8>().ok()).is_some_and(|n| (1..=12).contains(&n));
    mods_ok && (single || function || NAMED_KEYS.contains(&key))
}

fn parse_step(v: &str) -> std::result::Result<Step, String> {
    let (kind, rest) = v.split_once(' ').map_or((v, ""), |(k, r)| (k, r.trim()));
    let words: Vec<&str> = rest.split_whitespace().collect();
    let num = |s: &str| s.parse::<u64>().map_err(|_| format!("{s:?} is not a whole number"));
    match (kind, words.as_slice()) {
        ("sleep", [ms]) => Ok(Step::Sleep(Duration::from_millis(num(ms)?))),
        ("wait-window", [title]) => Ok(Step::WaitWindow { title: title.to_string(), limit: Duration::from_secs(30) }),
        ("wait-window", [title, secs]) => {
            Ok(Step::WaitWindow { title: title.to_string(), limit: Duration::from_secs(num(secs)?) })
        }
        ("launch", [_, ..]) => Ok(Step::Launch(words.iter().map(|s| s.to_string()).collect())),
        ("key", [k]) if valid_key(k) => Ok(Step::Key(k.to_string())),
        ("key", _) => Err(format!("key {rest:?}: expected [ctrl+|alt+|shift+|super+]<key>")),
        ("text", _) if !rest.is_empty() => Ok(Step::Text(rest.to_string())),
        ("click", [x, y]) => {
            let n = |s: &str| s.parse::<i32>().map_err(|_| format!("{s:?} is not a coordinate"));
            Ok(Step::Click(n(x)?, n(y)?))
        }
        _ => Err(format!("unknown or malformed step {v:?}")),
    }
}

fn parse_check(v: &str) -> std::result::Result<Check, String> {
    let (kind, rest) = v.split_once(' ').map_or((v, ""), |(k, r)| (k, r.trim()));
    let two = || rest.split_once(' ').map(|(a, b)| (a.to_string(), b.trim().to_string()));
    let bad = || format!("malformed check {v:?}");
    let int = |s: &str| s.parse::<i32>().map_err(|_| bad());
    let path = |p: String| safe_relative(&p).map(|()| p);
    match kind {
        "exit" => Ok(Check::Exit(int(rest)?)),
        "stdout-line" | "stderr-line" if !rest.is_empty() => {
            let s = if kind == "stdout-line" { Stream::Stdout } else { Stream::Stderr };
            Ok(Check::Line(s, rest.to_string()))
        }
        "stdout-count" | "stderr-count" => {
            let (n, glob) = two().ok_or_else(bad)?;
            let s = if kind == "stdout-count" { Stream::Stdout } else { Stream::Stderr };
            Ok(Check::Count(s, n.parse().map_err(|_| bad())?, glob))
        }
        "file-sha256" => {
            let (p, h) = two().ok_or_else(bad)?;
            if !is_sha256(&h) {
                return Err(bad());
            }
            Ok(Check::FileSha256(path(p)?, h))
        }
        "file-same" => {
            let (p, f) = two().ok_or_else(bad)?;
            Ok(Check::FileSame(path(p)?, path(f)?))
        }
        "file-line" => {
            let (p, g) = two().ok_or_else(bad)?;
            Ok(Check::FileLine(path(p)?, g))
        }
        "launched-exit" => {
            let (c, s) = two().ok_or_else(bad)?;
            Ok(Check::LaunchedExit(int(&c)?, Duration::from_secs(s.parse().map_err(|_| bad())?)))
        }
        _ => Err(bad()),
    }
}

/// Parse and validate a case file (`name` is its path, for messages).
pub fn parse_case(id: &str, name: &str, text: &str) -> Result<Case> {
    let mut case = Case { id: id.into(), companions: Vec::new(), stages: Vec::new(), blocked: None, runs: Vec::new() };
    let mut timeouts: Vec<bool> = Vec::new();
    for (n, line) in util::data_lines(text) {
        let at = |msg: String| format!("{name}:{n}: {msg}");
        if let Some(r) = line.strip_prefix("[run ").and_then(|l| l.strip_suffix(']')) {
            let r = r.trim();
            if !identifier(r) || case.runs.iter().any(|x| x.name == r) {
                return Err(at(format!("invalid or duplicate run name {r:?}")));
            }
            case.runs.push(Run {
                name: r.into(),
                exe: String::new(),
                args: Vec::new(),
                env: Vec::new(),
                timeout: Duration::from_secs(DEFAULT_TIMEOUT_SECS),
                steps: Vec::new(),
                checks: Vec::new(),
            });
            timeouts.push(false);
            continue;
        }
        let (k, v) = line.split_once('=').ok_or_else(|| at("expected key = value".into()))?;
        let (k, v) = (k.trim(), v.trim());
        let words: Vec<&str> = v.split_whitespace().collect();
        let Some(run) = case.runs.last_mut() else {
            match (k, words.as_slice()) {
                ("companion", [name, sha, url]) => {
                    let ok = identifier(name)
                        && *name != "artifact"
                        && is_sha256(sha)
                        && url.starts_with("https://")
                        && !case.companions.iter().any(|c| c.name == *name);
                    if !ok {
                        return Err(at("companion takes a new name, a SHA-256 and an https URL".into()));
                    }
                    case.companions.push(Download {
                        name: name.to_string(),
                        url: url.to_string(),
                        sha256: sha.to_string(),
                    });
                }
                ("unpack", [from, dest]) => {
                    let known = *from == "artifact" || case.companions.iter().any(|c| c.name == *from);
                    if !known {
                        return Err(at(format!("unpack: {from:?} is neither `artifact` nor a companion above")));
                    }
                    if *dest != "." {
                        safe_relative(dest).map_err(at)?;
                    }
                    case.stages.push(Stage::Unpack { from: from.to_string(), dest: dest.to_string() });
                }
                ("copy", [from, to]) => {
                    safe_relative(from).and(safe_relative(to)).map_err(at)?;
                    case.stages.push(Stage::Copy { from: from.to_string(), to: to.to_string() });
                }
                ("fixture", [file, to]) => {
                    safe_relative(file).and(safe_relative(to)).map_err(at)?;
                    case.stages.push(Stage::Fixture { file: file.to_string(), to: to.to_string() });
                }
                ("verify", [path, sha]) if is_sha256(sha) => {
                    safe_relative(path).map_err(at)?;
                    case.stages.push(Stage::Verify { path: path.to_string(), sha256: sha.to_string() });
                }
                ("blocked", _) if !v.is_empty() && case.blocked.is_none() => case.blocked = Some(v.into()),
                _ => return Err(at(format!("unknown or malformed case key {k:?}"))),
            }
            continue;
        };
        match k {
            "exe" if run.exe.is_empty() => {
                safe_relative(v).map_err(at)?;
                run.exe = v.into();
            }
            "arg" if !v.is_empty() => run.args.push(v.into()),
            "env" => {
                let (name, value) = v.split_once('=').ok_or_else(|| at("env takes NAME=value".into()))?;
                let ok = !name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');
                if !ok || name == MARK {
                    return Err(at(format!("bad environment name {name:?}")));
                }
                run.env.push((name.into(), value.into()));
            }
            "timeout-seconds" if !timeouts.last().copied().unwrap_or(true) => {
                let s: u64 = v.parse().map_err(|_| at("timeout-seconds takes a whole number".into()))?;
                if !(1..=MAX_TIMEOUT_SECS).contains(&s) {
                    return Err(at(format!("timeout-seconds must be 1 to {MAX_TIMEOUT_SECS}")));
                }
                run.timeout = Duration::from_secs(s);
                *timeouts.last_mut().expect("a run") = true;
            }
            "step" => run.steps.push(parse_step(v).map_err(at)?),
            "check" => run.checks.push((parse_check(v).map_err(at)?, v.to_string())),
            _ => return Err(at(format!("unknown, repeated or empty run key {k:?}"))),
        }
    }
    if case.runs.is_empty() {
        return Err(format!("{name}: no [run <name>] section"));
    }
    for r in &case.runs {
        let exits = r.checks.iter().filter(|(c, _)| matches!(c, Check::Exit(_))).count();
        let effects = r.checks.len() - exits;
        if r.exe.is_empty() || exits != 1 || effects == 0 {
            return Err(format!(
                "{name}: run {}: needs an exe, one `check = exit` and at least one check of the program's \
                 output or files (Task 45 item 3)",
                r.name
            ));
        }
        let launches = r.steps.iter().filter(|s| matches!(s, Step::Launch(_))).count();
        let launched = r.checks.iter().filter(|(c, _)| matches!(c, Check::LaunchedExit(..))).count();
        if launches > 1 || launched != launches {
            return Err(format!("{name}: run {}: a `launch` step needs exactly one `launched-exit` check", r.name));
        }
    }
    Ok(case)
}

/// The manifest's download of `t`: the URL in `source` that ends with its
/// `artifact`.
pub fn artifact(t: &Target) -> Result<Download> {
    let file = t.get("artifact");
    let url = t
        .get("source")
        .split_whitespace()
        .map(|w| w.trim_end_matches([',', ';', ')']))
        .find(|w| w.starts_with("https://") && w.rsplit('/').next() == Some(file))
        .ok_or_else(|| format!("[{}]: no https URL in `source` ends with its artifact {file:?}", t.id))?;
    Ok(Download { name: "artifact".into(), url: url.into(), sha256: t.get("sha256").into() })
}

/// The case file of `id`, if it has one.
pub fn case_path(root: &Path, id: &str) -> PathBuf {
    root.join(CASES).join(id).join("case.txt")
}

/// Load the case of `t` from `path` and check it against the manifest:
/// the fixtures exist, and each companion's hash is recorded in the
/// manifest entry (so the downloads still grow only through D entries).
pub fn load_case(root: &Path, t: &Target, path: &Path) -> Result<Case> {
    let shown = path.strip_prefix(root).unwrap_or(path).display().to_string();
    let case = parse_case(&t.id, &shown, &util::read(path)?)?;
    let entry: String = t.fields.values().cloned().collect::<Vec<_>>().join(" ");
    for c in &case.companions {
        if !entry.contains(&c.sha256) {
            return Err(format!("{shown}: companion {}'s hash is not in the manifest entry [{}]", c.name, t.id));
        }
    }
    let dir = root.join(CASES).join(&t.id);
    for s in &case.stages {
        if let Stage::Fixture { file, .. } = s
            && !dir.join(file).is_file()
        {
            return Err(format!("{shown}: fixture {file} is missing"));
        }
    }
    for r in &case.runs {
        for (c, _) in &r.checks {
            if let Check::FileSame(_, f) = c
                && !dir.join(f).is_file()
            {
                return Err(format!("{shown}: run {}: expected file {f} is missing", r.name));
            }
        }
    }
    artifact(t)?;
    Ok(case)
}

/// Every case under `tests/targets/`: each directory names a manifest entry
/// and holds a valid case file; generated fixtures are current.
pub fn check_cases(root: &Path, targets: &[Target]) -> Result<usize> {
    let mut n = 0;
    let Ok(rd) = std::fs::read_dir(root.join(CASES)) else { return Ok(0) };
    let mut dirs: Vec<PathBuf> = rd.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
    dirs.sort();
    for d in dirs {
        let id = d.file_name().and_then(|s| s.to_str()).unwrap_or_default().to_string();
        let t = targets.iter().find(|t| t.id == id).ok_or(format!("{CASES}/{id}: no manifest entry [{id}]"))?;
        if t.get("status") != "selected" {
            return Err(format!("{CASES}/{id}: only a selected target has a case"));
        }
        load_case(root, t, &case_path(root, &id))?;
        n += 1;
    }
    for (path, bytes) in generated_fixtures() {
        if std::fs::read(root.join(&path)).ok().as_deref() != Some(bytes.as_slice()) {
            return Err(format!("{path} is not current; run `cargo xtask targets fixtures`"));
        }
    }
    Ok(n)
}

// ------------------------------------------------------------ fixtures

/// A small original PDF: `pages` A4 pages in Helvetica, each with one line
/// naming the fixture and the page, so a viewer's page is visible.
pub fn fixture_pdf(label: &str, pages: usize) -> Vec<u8> {
    let mut objects: Vec<String> = Vec::new();
    let kids: Vec<String> = (0..pages).map(|i| format!("{} 0 R", 3 + 2 * i)).collect();
    let font = 3 + 2 * pages;
    objects.push("<< /Type /Catalog /Pages 2 0 R >>".into());
    objects.push(format!("<< /Type /Pages /Kids [{}] /Count {pages} >>", kids.join(" ")));
    for i in 0..pages {
        objects.push(format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Resources << /Font << /F1 {font} 0 R >> >> \
             /Contents {} 0 R >>",
            4 + 2 * i
        ));
        let text =
            format!("BT /F1 36 Tf 72 720 Td (minwine target fixture {label}) Tj 0 -60 Td (page {}) Tj ET", i + 1);
        objects.push(format!("<< /Length {} >>\nstream\n{text}\nendstream", text.len()));
    }
    objects.push("<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".into());
    let mut out = String::from("%PDF-1.4\n");
    let mut offsets = Vec::new();
    for (i, o) in objects.iter().enumerate() {
        offsets.push(out.len());
        let _ = write!(out, "{} 0 obj\n{o}\nendobj\n", i + 1);
    }
    let xref = out.len();
    let _ = write!(out, "xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1);
    for o in offsets {
        let _ = writeln!(out, "{o:010} 00000 n ");
    }
    let _ = write!(out, "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n", objects.len() + 1);
    out.into_bytes()
}

/// The fixtures `cargo xtask targets fixtures` writes, by repository path.
pub fn generated_fixtures() -> Vec<(String, Vec<u8>)> {
    vec![
        (format!("{CASES}/sumatrapdf/fixture-a.pdf"), fixture_pdf("A", 3)),
        (format!("{CASES}/sumatrapdf/fixture-b.pdf"), fixture_pdf("B", 3)),
    ]
}

pub fn write_fixtures(root: &Path) -> Result<()> {
    for (path, bytes) in generated_fixtures() {
        let p = root.join(&path);
        std::fs::write(&p, bytes).map_err(|e| format!("{}: {e}", p.display()))?;
        println!("wrote {path}");
    }
    Ok(())
}

// ------------------------------------------------------------ fetch

fn cache_file(root: &Path, d: &Download) -> PathBuf {
    root.join(CACHE).join(&d.sha256).join(d.file_name())
}

/// `d` in the cache, verified: a file already there must match (it is never
/// fetched again); a new download is kept only when it matches.
pub fn fetch_one(root: &Path, d: &Download, download: bool) -> Result<PathBuf> {
    let dest = cache_file(root, d);
    if dest.is_file() {
        let got = corpus::sha256(&dest)?;
        if got != d.sha256 {
            return Err(format!(
                "{}: cached file has sha256 {got}, pin is {}; remove it to fetch again",
                dest.display(),
                d.sha256
            ));
        }
        return Ok(dest);
    }
    if !download {
        return Err(format!("{} is not in the cache; run `cargo xtask targets fetch`", d.url));
    }
    let dir = dest.parent().expect("cache dir");
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let partial = dir.join(format!(".partial-{}", std::process::id()));
    let _ = std::fs::remove_file(&partial);
    println!("fetching {}", d.url);
    let fetched = util::run(
        Command::new("curl").args(["-fsSL", "--retry", "3", "--proto", "=https", "-o"]).arg(&partial).arg(&d.url),
    );
    let verdict = fetched.and_then(|()| corpus::sha256(&partial)).and_then(|got| {
        if got == d.sha256 { Ok(()) } else { Err(format!("{}: sha256 {got}, pin is {}", d.url, d.sha256)) }
    });
    if let Err(e) = verdict {
        let _ = std::fs::remove_file(&partial);
        return Err(format!("{e}; nothing kept"));
    }
    std::fs::rename(&partial, &dest).map_err(|e| e.to_string())?;
    Ok(dest)
}

fn downloads(t: &Target, case: &Case) -> Result<Vec<Download>> {
    let mut all = vec![artifact(t)?];
    all.extend(case.companions.iter().cloned());
    Ok(all)
}

/// `targets fetch <id>...|--all`: every selected target with a case file.
pub fn fetch(root: &Path, targets: &[Target], ids: &[String], all: bool) -> Result<()> {
    let chosen: Vec<&Target> = if all {
        targets.iter().filter(|t| t.get("status") == "selected" && case_path(root, &t.id).is_file()).collect()
    } else {
        ids.iter()
            .map(|id| targets.iter().find(|t| t.id == *id).ok_or(format!("targets: no target {id:?}")))
            .collect::<Result<_>>()?
    };
    if chosen.is_empty() {
        return Err("targets fetch: name a target or pass --all".into());
    }
    for t in chosen {
        let case = load_case(root, t, &case_path(root, &t.id))?;
        for d in downloads(t, &case)? {
            let p = fetch_one(root, &d, true)?;
            let size = std::fs::metadata(&p).map(|m| m.len()).unwrap_or(0);
            println!("{}: {} verified ({size} bytes, sha256 {}) {}", t.id, d.name, d.sha256, p.display());
        }
    }
    Ok(())
}

// ------------------------------------------------------------ staging

/// Stage `case` from the verified cache into `app`.
fn stage(root: &Path, t: &Target, case: &Case, app: &Path) -> Result<Vec<(String, String, String)>> {
    let mut record = Vec::new();
    let downloads = downloads(t, case)?;
    std::fs::create_dir_all(app).map_err(|e| e.to_string())?;
    for s in &case.stages {
        match s {
            Stage::Unpack { from, dest } => {
                let d = downloads.iter().find(|d| d.name == *from).expect("checked by parse_case");
                let file = fetch_one(root, d, false)?;
                // Verified again: the cache may have changed since fetch.
                let got = corpus::sha256(&file)?;
                if got != d.sha256 {
                    return Err(format!("{}: sha256 {got}, pin is {}", file.display(), d.sha256));
                }
                if !d.file_name().ends_with(".zip") {
                    return Err(format!("{}: only zip archives are unpacked", d.file_name()));
                }
                let to = if dest == "." { app.to_path_buf() } else { app.join(dest) };
                std::fs::create_dir_all(&to).map_err(|e| e.to_string())?;
                util::run(Command::new("unzip").args(["-q", "-o"]).arg(&file).arg("-d").arg(&to).stdin(Stdio::null()))?;
                record.push((d.name.clone(), d.url.clone(), got));
            }
            Stage::Copy { from, to } => {
                let dst = app.join(to);
                if let Some(p) = dst.parent() {
                    std::fs::create_dir_all(p).map_err(|e| e.to_string())?;
                }
                std::fs::copy(app.join(from), &dst).map_err(|e| format!("copy {from}: {e}"))?;
            }
            Stage::Fixture { file, to } => {
                let src = root.join(CASES).join(&t.id).join(file);
                let dst = app.join(to);
                if let Some(p) = dst.parent() {
                    std::fs::create_dir_all(p).map_err(|e| e.to_string())?;
                }
                std::fs::copy(&src, &dst).map_err(|e| format!("{}: {e}", src.display()))?;
                record.push((format!("fixture {file}"), format!("{CASES}/{}/{file}", t.id), corpus::sha256(&src)?));
            }
            Stage::Verify { path, sha256 } => {
                let got = corpus::sha256(&app.join(path))?;
                if got != *sha256 {
                    return Err(format!("staged {path}: sha256 {got}, pin is {sha256}"));
                }
                record.push((format!("staged {path}"), String::new(), got));
            }
        }
    }
    Ok(record)
}

// ------------------------------------------------------------ engines

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EngineKind {
    Minwine,
    Proton,
}

impl EngineKind {
    fn name(self) -> &'static str {
        match self {
            EngineKind::Minwine => "minwine",
            EngineKind::Proton => "proton",
        }
    }
}

/// How a target is started under one engine, in one run directory.
struct Launcher {
    kind: EngineKind,
    program: PathBuf,
    system32: PathBuf,
    prefix: PathBuf,
    /// The engine's own variables (Proton's), set on the host process.
    engine_env: Vec<(String, String)>,
    /// Proton's wineserver and its environment, to stop it after a run.
    server: Option<(PathBuf, Vec<(String, String)>)>,
    metadata: Json,
}

/// The display and audio environment every launch gets: the nested
/// compositor's socket, no X11, no session bus, no audio server.
fn session_env(runtime: &Path, display: &str, token: &str) -> (Vec<String>, Vec<(String, String)>) {
    let remove: Vec<String> = m9check::DISPLAY_VARS.iter().chain(AUDIO_VARS.iter()).map(|s| s.to_string()).collect();
    let set = vec![
        ("XDG_RUNTIME_DIR".to_string(), runtime.display().to_string()),
        ("WAYLAND_DISPLAY".to_string(), display.to_string()),
        ("SDL_AUDIODRIVER".to_string(), "dummy".to_string()),
        ("PULSE_SERVER".to_string(), format!("unix:{}/no-audio", runtime.display())),
        ("PIPEWIRE_REMOTE".to_string(), "minwine-targets-no-audio".to_string()),
        (MARK.to_string(), token.to_string()),
    ];
    (remove, set)
}

impl Launcher {
    fn minwine(root: &Path, run: &Path, release: bool) -> Result<Launcher> {
        let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
        let mut build = Command::new(&cargo);
        build.current_dir(root).args(["build", "-q", "-p", "cli"]);
        if release {
            build.arg("--release");
        }
        util::run(&mut build)?;
        let program = root.join(if release { "target/release/minwine" } else { "target/debug/minwine" });
        let system32 = root.join("target/guest/system32");
        // One line per guest DLL, hashed as a whole.
        let mut sums = String::new();
        let mut files: Vec<PathBuf> = std::fs::read_dir(&system32)
            .map_err(|e| format!("{}: {e}", system32.display()))?
            .flatten()
            .map(|e| e.path())
            .collect();
        files.sort();
        for f in &files {
            let _ = writeln!(sums, "{}  {}", corpus::sha256(f)?, f.file_name().unwrap_or_default().to_string_lossy());
        }
        let sums_file = run.join("system32.sha256sums");
        util::write(&sums_file, &sums)?;
        let version = m9check::command_text(root, &[&program.display().to_string(), "--version"]);
        let metadata = Json::obj(&[
            ("name", Json::str("minwine")),
            ("program", Json::str(program.display().to_string())),
            ("profile", Json::str(if release { "release" } else { "debug" })),
            ("sha256", Json::str(corpus::sha256(&program)?)),
            ("version", version.map_or(Json::Null, Json::Str)),
            ("system32_sha256sums_sha256", Json::str(corpus::sha256(&sums_file)?)),
        ]);
        Ok(Launcher {
            kind: EngineKind::Minwine,
            program,
            system32,
            prefix: run.join("prefix"),
            engine_env: Vec::new(),
            server: None,
            metadata,
        })
    }

    /// The pinned GE-Proton (D101), as `cargo xtask bench` runs it: its
    /// `proton` script with `runinprefix`, a compatibility-data directory
    /// owned by the run.
    fn proton(root: &Path, run: &Path) -> Result<Launcher> {
        let pin = bench::pins(root)?
            .into_iter()
            .find(|p| p.engine == bench::Kind::Proton)
            .ok_or("no Proton pin in tests/bench/engines.txt")?;
        let script = pin.program(root);
        if !script.is_file() {
            return Err(format!("{} is missing; run `cargo xtask bench-engines`", script.display()));
        }
        let version = util::read(&script.with_file_name("version"))?;
        if version.split_whitespace().nth(1) != Some(pin.name.as_str()) {
            return Err(format!("proton: version file says {:?}, pin is {}", version.trim(), pin.name));
        }
        let engine = bench::Engine::proton(script.clone(), run);
        let mut env = engine.env.clone();
        for (k, v) in env.iter_mut() {
            if k == "WINEDLLOVERRIDES" {
                // No target plays audio (the user's call, 2026-12-06).
                v.push_str(";winepulse.drv,winealsa.drv=d");
            }
        }
        // Proton's Wayland driver: the only display is the nested one.
        env.push(("PROTON_ENABLE_WAYLAND".into(), "1".into()));
        let metadata = Json::obj(&[
            ("name", Json::str("proton")),
            ("program", Json::str(script.display().to_string())),
            ("sha256", Json::str(corpus::sha256(&script)?)),
            ("version", Json::str(version.trim())),
            ("pin", Json::str(&pin.name)),
            ("pin_url", Json::str(&pin.url)),
            ("pin_sha512", Json::str(&pin.sha512)),
            ("verb", Json::str("runinprefix")),
        ]);
        Ok(Launcher {
            kind: EngineKind::Proton,
            server: Some((engine.wineserver(), engine.server_env())),
            program: script,
            system32: PathBuf::new(),
            prefix: engine.prefix.clone(),
            engine_env: env,
            metadata,
        })
    }

    /// The command for `exe` (a staged path under `app`) with `args`.
    fn command(&self, app: &Path, exe: &str, args: &[String], guest_env: &[(String, String)]) -> Command {
        let mut cmd = Command::new(&self.program);
        match self.kind {
            EngineKind::Minwine => {
                cmd.args(["run", "--console=none", "--prefix"]).arg(&self.prefix).arg("--system32").arg(&self.system32);
                for (k, v) in guest_env {
                    cmd.arg("--env").arg(format!("{k}={v}"));
                }
            }
            EngineKind::Proton => {
                cmd.arg("runinprefix");
                cmd.envs(guest_env.iter().map(|(k, v)| (k, v)));
            }
        }
        cmd.arg(app.join(exe)).args(args).current_dir(app).envs(self.engine_env.iter().map(|(k, v)| (k, v)));
        cmd
    }

    /// Proton creates its prefix on its first launch; that happens before
    /// any run, bounded and logged.
    fn prepare(&self, out: &Path, env: &(Vec<String>, Vec<(String, String)>)) -> Result<()> {
        std::fs::create_dir_all(&self.prefix).map_err(|e| e.to_string())?;
        if self.kind != EngineKind::Proton {
            return Ok(());
        }
        let client = self.prefix.parent().expect("compatdata has a parent").join("client");
        std::fs::create_dir_all(client).map_err(|e| e.to_string())?;
        let mut cmd = Command::new(&self.program);
        cmd.args(["runinprefix", "cmd", "/c", "exit"]).envs(self.engine_env.iter().map(|(k, v)| (k, v)));
        apply(&mut cmd, env);
        let log = |n: &str| std::fs::File::create(out.join(n)).map_err(|e| e.to_string());
        cmd.stdin(Stdio::null()).stdout(log("proton-init.stdout")?).stderr(log("proton-init.stderr")?).process_group(0);
        let mut child = cmd.spawn().map_err(|e| format!("proton: {e}"))?;
        let ended = conformance::run_bounded(&mut child, PROTON_INIT)?;
        self.stop_server();
        if ended != Ended::Exit(0) {
            return Err(format!("proton prefix creation ended {ended}; logs in {}", out.display()));
        }
        Ok(())
    }

    fn stop_server(&self) {
        if let Some((server, env)) = &self.server {
            let _ = Command::new(server)
                .arg("-k")
                .envs(env.iter().map(|(k, v)| (k, v)))
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
            let mut w = Command::new(server);
            w.arg("-w").envs(env.iter().map(|(k, v)| (k, v))).stdout(Stdio::null()).stderr(Stdio::null());
            if let Ok(mut c) = w.spawn() {
                let _ = conformance::run_bounded(&mut c, Duration::from_secs(10));
            }
        }
    }
}

fn apply(cmd: &mut Command, env: &(Vec<String>, Vec<(String, String)>)) {
    for k in &env.0 {
        cmd.env_remove(k);
    }
    cmd.envs(env.1.iter().map(|(k, v)| (k, v)));
}

// ------------------------------------------------------------ execution

/// What a run needs besides its case: where it runs and how to launch.
pub struct Exec<'a> {
    pub app: &'a Path,
    pub out: &'a Path,
    pub token: &'a str,
    /// The nested compositor's socket, for `wait-window`.
    pub socket: Option<PathBuf>,
    /// The command for the run's program with these arguments.
    pub command: &'a dyn Fn(&[String]) -> Command,
    /// Called after the program ended, before leftovers are looked for
    /// (Proton stops its wineserver).
    pub after: &'a dyn Fn(),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Status {
    Pass,
    Fail,
    Timeout,
    Error,
    NotSupported,
}

impl Status {
    pub fn name(&self) -> &'static str {
        match self {
            Status::Pass => "pass",
            Status::Fail => "fail",
            Status::Timeout => "timeout",
            Status::Error => "error",
            Status::NotSupported => "not-supported",
        }
    }
}

#[derive(Debug)]
pub struct Outcome {
    pub name: String,
    pub status: Status,
    pub ended: String,
    pub steps: Vec<(String, std::result::Result<String, String>)>,
    pub checks: Vec<(String, bool, String)>,
    pub leaked: Vec<String>,
}

/// The processes (live, not zombies) whose environment holds `MARK=token`.
fn marked(token: &str) -> Vec<u32> {
    let needle = format!("{MARK}={token}");
    let Ok(rd) = std::fs::read_dir("/proc") else { return Vec::new() };
    rd.flatten()
        .filter_map(|e| e.file_name().to_str()?.parse::<u32>().ok())
        .filter(|pid| *pid != std::process::id())
        .filter(|pid| {
            let zombie = std::fs::read_to_string(format!("/proc/{pid}/stat"))
                .ok()
                .and_then(|s| s.rsplit_once(')').map(|(_, r)| r.trim_start().starts_with('Z')))
                .unwrap_or(true);
            !zombie
                && std::fs::read(format!("/proc/{pid}/environ"))
                    .is_ok_and(|b| b.split(|c| *c == 0).any(|v| v == needle.as_bytes()))
        })
        .collect()
}

fn describe(pid: u32) -> String {
    let cmd = std::fs::read(format!("/proc/{pid}/cmdline")).unwrap_or_default();
    let cmd: Vec<String> =
        cmd.split(|c| *c == 0).filter(|s| !s.is_empty()).map(|s| String::from_utf8_lossy(s).into_owned()).collect();
    format!("{pid} {}", cmd.join(" "))
}

/// Find what a run left behind (its groups, its directory, its marked
/// processes), kill exactly those PIDs, and describe them.
fn sweep(app: &Path, groups: &[u32], token: &str) -> Vec<String> {
    let mut pids: BTreeSet<u32> = BTreeSet::new();
    let dir = app.canonicalize().unwrap_or_else(|_| app.to_path_buf());
    for g in groups {
        pids.extend(conformance::leftovers(&dir, Some(*g)));
    }
    pids.extend(marked(token));
    let pids: Vec<u32> = pids.into_iter().collect();
    let described: Vec<String> = pids.iter().map(|p| describe(*p)).collect();
    conformance::kill_exact(&pids);
    let deadline = Instant::now() + Duration::from_secs(5);
    while (!marked(token).is_empty() || groups.iter().any(|g| !conformance::group_members(*g).is_empty()))
        && Instant::now() < deadline
    {
        std::thread::sleep(Duration::from_millis(20));
    }
    described
}

struct Launched {
    child: Child,
    pgid: u32,
    start: Instant,
    ended: Option<(Ended, Duration)>,
}

impl Launched {
    fn poll(&mut self) {
        if self.ended.is_none()
            && let Ok(Some(st)) = self.child.try_wait()
        {
            use std::os::unix::process::ExitStatusExt;
            let e = match st.code() {
                Some(c) => Ended::Exit(c),
                None => Ended::Signal(st.signal().unwrap_or(0)),
            };
            self.ended = Some((e, self.start.elapsed()));
        }
    }
}

fn spawn(mut cmd: Command, x: &Exec, out: &Path, err: &Path) -> Result<Child> {
    let create = |p: &Path| std::fs::File::create(p).map_err(|e| format!("{}: {e}", p.display()));
    cmd.env(MARK, x.token).stdin(Stdio::null()).stdout(create(out)?).stderr(create(err)?).process_group(0);
    cmd.spawn().map_err(|e| format!("launch failed: {e}"))
}

fn not_supported(what: &str) -> String {
    format!(
        "not supported: {what} needs input injection, which the runner does not have yet (the nested \
         cosmic-comp offers zwp_virtual_keyboard_manager_v1 and an EIS sender socket, both of which need \
         file-descriptor passing; a decision is pending)"
    )
}

fn step_text(s: &Step) -> String {
    match s {
        Step::Sleep(d) => format!("sleep {}", d.as_millis()),
        Step::WaitWindow { title, limit } => format!("wait-window {title} {}", limit.as_secs()),
        Step::Launch(a) => format!("launch {}", a.join(" ")),
        Step::Key(k) => format!("key {k}"),
        Step::Text(t) => format!("text {t}"),
        Step::Click(x, y) => format!("click {x} {y}"),
    }
}

fn lines(bytes: &[u8]) -> Vec<String> {
    String::from_utf8_lossy(bytes).lines().map(|l| l.trim_end_matches('\r').to_string()).collect()
}

/// Judge one check against the run's results.
fn judge(
    c: &Check,
    ended: &Ended,
    stdout: &[u8],
    stderr: &[u8],
    app: &Path,
    fixtures: &Path,
    launched: Option<&(Ended, Duration)>,
) -> (bool, String) {
    let stream = |s: &Stream| lines(if *s == Stream::Stdout { stdout } else { stderr });
    let file = |p: &str| std::fs::read(app.join(p)).map_err(|e| format!("{p}: {e}"));
    match c {
        Check::Exit(code) => (*ended == Ended::Exit(*code), format!("ended {ended}")),
        Check::Line(s, g) => match stream(s).into_iter().find(|l| util::glob(g, l)) {
            Some(l) => (true, format!("line {l:?}")),
            None => (false, "no matching line".into()),
        },
        Check::Count(s, n, g) => {
            let k = stream(s).iter().filter(|l| util::glob(g, l)).count();
            (k == *n, format!("{k} matching lines"))
        }
        Check::FileSha256(p, h) => match file(p) {
            Ok(_) => match corpus::sha256(&app.join(p)) {
                Ok(got) => (got == *h, format!("sha256 {got}")),
                Err(e) => (false, e),
            },
            Err(e) => (false, e),
        },
        Check::FileSame(p, f) => match (file(p), std::fs::read(fixtures.join(f))) {
            (Ok(a), Ok(b)) => (a == b, format!("{} bytes against {}", a.len(), b.len())),
            (Err(e), _) => (false, e),
            (_, Err(e)) => (false, format!("{f}: {e}")),
        },
        Check::FileLine(p, g) => match file(p) {
            Ok(b) => match lines(&b).into_iter().find(|l| util::glob(g, l)) {
                Some(l) => (true, format!("line {l:?}")),
                None => (false, "no matching line".into()),
            },
            Err(e) => (false, e),
        },
        Check::LaunchedExit(code, within) => match launched {
            Some((e, t)) => (*e == Ended::Exit(*code) && t <= within, format!("ended {e} after {} ms", t.as_millis())),
            None => (false, "the launched process did not end".into()),
        },
    }
}

/// Run one `[run]` section: start the program, perform its steps, wait
/// for it within its timeout, sweep what it left, and judge its checks.
pub fn execute(run: &Run, fixtures: &Path, x: &Exec) -> Result<Outcome> {
    let out = x.out.join(&run.name);
    std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
    let (out_path, err_path) = (out.join("stdout"), out.join("stderr"));
    let start = Instant::now();
    let deadline = start + run.timeout;
    let mut child = spawn((x.command)(&run.args), x, &out_path, &err_path)?;
    let pgid = child.id();
    let mut launched: Option<Launched> = None;
    let mut steps = Vec::new();
    let mut stopped: Option<Status> = None;
    for s in &run.steps {
        let left = deadline.saturating_duration_since(Instant::now());
        let r: std::result::Result<String, String> = match s {
            Step::Sleep(d) => {
                std::thread::sleep((*d).min(left));
                Ok(String::new())
            }
            Step::WaitWindow { title, limit } => match &x.socket {
                Some(sock) => wayland::wait_window(sock, &|t| util::glob(title, &t.title), (*limit).min(left))
                    .map(|t| format!("window {:?} ({})", t.title, t.app_id)),
                None => Err("no compositor".into()),
            },
            Step::Launch(args) => {
                let (o, e) = (out.join("launched-stdout"), out.join("launched-stderr"));
                spawn((x.command)(args), x, &o, &e).map(|c| {
                    let pgid = c.id();
                    launched = Some(Launched { child: c, pgid, start: Instant::now(), ended: None });
                    String::new()
                })
            }
            Step::Key(_) | Step::Text(_) | Step::Click(..) => {
                stopped = Some(Status::NotSupported);
                Err(not_supported(&step_text(s)))
            }
        };
        if let Some(l) = launched.as_mut() {
            l.poll();
        }
        let failed = r.is_err();
        steps.push((step_text(s), r));
        if failed {
            stopped.get_or_insert(Status::Error);
            break;
        }
        if let Ok(Some(_)) = child.try_wait() {
            break;
        }
    }
    let ended = if stopped.is_some() {
        let _ = child.kill();
        let _ = child.wait();
        Ended::Signal(9)
    } else {
        // `run_bounded` polls; the launched process is polled alongside.
        loop {
            if let Some(l) = launched.as_mut() {
                l.poll();
            }
            if let Some(st) = child.try_wait().map_err(|e| e.to_string())? {
                use std::os::unix::process::ExitStatusExt;
                break match st.code() {
                    Some(c) => Ended::Exit(c),
                    None => Ended::Signal(st.signal().unwrap_or(0)),
                };
            }
            if Instant::now() >= deadline {
                let _ = child.kill();
                let _ = child.wait();
                break Ended::TimedOut(run.timeout);
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    };
    if let Some(l) = launched.as_mut() {
        l.poll();
        if l.ended.is_none() {
            let _ = l.child.kill();
            let _ = l.child.wait();
        }
    }
    (x.after)();
    let mut groups = vec![pgid];
    groups.extend(launched.as_ref().map(|l| l.pgid));
    let leaked = sweep(x.app, &groups, x.token);
    let stdout = std::fs::read(&out_path).unwrap_or_default();
    let stderr = std::fs::read(&err_path).unwrap_or_default();
    let launched_end = launched.as_ref().and_then(|l| l.ended.as_ref());
    let mut checks = Vec::new();
    for (c, text) in &run.checks {
        let (ok, detail) = judge(c, &ended, &stdout, &stderr, x.app, fixtures, launched_end);
        if let Some(p) = c.file()
            && x.app.join(p).is_file()
        {
            let keep = out.join("files").join(p);
            if let Some(d) = keep.parent() {
                let _ = std::fs::create_dir_all(d);
            }
            let _ = std::fs::copy(x.app.join(p), keep);
        }
        checks.push((text.clone(), ok, detail));
    }
    let status = match stopped {
        Some(s) => s,
        None if matches!(ended, Ended::TimedOut(_)) => Status::Timeout,
        None if checks.iter().all(|c| c.1) && leaked.is_empty() => Status::Pass,
        None => Status::Fail,
    };
    Ok(Outcome { name: run.name.clone(), status, ended: ended.to_string(), steps, checks, leaked })
}

fn outcome_json(o: &Outcome, root: &Path, out: &Path) -> Json {
    let rel = |p: PathBuf| p.strip_prefix(root).unwrap_or(&p).display().to_string();
    Json::obj(&[
        ("run", Json::str(&o.name)),
        ("status", Json::str(o.status.name())),
        ("ended", Json::str(&o.ended)),
        (
            "steps",
            Json::Arr(
                o.steps
                    .iter()
                    .map(|(s, r)| {
                        Json::obj(&[
                            ("step", Json::str(s)),
                            ("ok", Json::Bool(r.is_ok())),
                            ("detail", Json::str(r.clone().unwrap_or_else(|e| e))),
                        ])
                    })
                    .collect(),
            ),
        ),
        (
            "checks",
            Json::Arr(
                o.checks
                    .iter()
                    .map(|(c, ok, d)| {
                        Json::obj(&[("check", Json::str(c)), ("ok", Json::Bool(*ok)), ("detail", Json::str(d))])
                    })
                    .collect(),
            ),
        ),
        ("leaked", Json::strs(&o.leaked)),
        ("stdout", Json::str(rel(out.join(&o.name).join("stdout")))),
        ("stderr", Json::str(rel(out.join(&o.name).join("stderr")))),
    ])
}

/// Options of `targets run`.
#[derive(Debug, Default)]
pub struct RunOptions {
    pub id: String,
    pub engine: Option<EngineKind>,
    pub keep: bool,
    pub release: bool,
    /// An experiment's case file instead of the committed one; its result
    /// is labelled `experiment` and never counts.
    pub case_file: Option<PathBuf>,
    pub only: Option<String>,
}

pub fn parse_run_options(args: &[String]) -> Result<RunOptions> {
    let mut o = RunOptions::default();
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--engine" => {
                o.engine = Some(match it.next().map(String::as_str) {
                    Some("minwine") => EngineKind::Minwine,
                    Some("proton") => EngineKind::Proton,
                    other => return Err(format!("--engine takes minwine or proton, not {other:?}")),
                })
            }
            "--keep" => o.keep = true,
            "--release" => o.release = true,
            "--case-file" => o.case_file = Some(PathBuf::from(it.next().ok_or("--case-file needs a path")?)),
            "--run" => o.only = Some(it.next().ok_or("--run needs a run name")?.clone()),
            s if !s.starts_with('-') && o.id.is_empty() => o.id = s.to_string(),
            other => return Err(format!("targets run: unexpected argument {other:?}")),
        }
    }
    if o.id.is_empty() || o.engine.is_none() {
        return Err(
            "usage: targets run <id> --engine minwine|proton [--keep] [--release] [--case-file F] [--run R]".into()
        );
    }
    Ok(o)
}

fn utc_stamp(root: &Path) -> String {
    m9check::command_text(root, &["date", "-u", "+%Y%m%dT%H%M%SZ"]).unwrap_or_else(|| "unknown-time".into())
}

/// `targets run <id> --engine minwine|proton`.
pub fn run(root: &Path, targets: &[Target], o: &RunOptions) -> Result<()> {
    let t = targets.iter().find(|t| t.id == o.id).ok_or(format!("targets: no target {:?}", o.id))?;
    if t.get("status") != "selected" {
        return Err(format!("targets run: {} is not selected (only a D entry selects a target)", t.id));
    }
    let experiment = o.case_file.is_some();
    let case_file = o.case_file.clone().unwrap_or_else(|| case_path(root, &t.id));
    let case = load_case(root, t, &case_file)?;
    if let Some(why) = &case.blocked {
        return Err(format!("targets run: {} is blocked: {why}", t.id));
    }
    let runs: Vec<&Run> = case.runs.iter().filter(|r| o.only.as_ref().is_none_or(|n| *n == r.name)).collect();
    if runs.is_empty() {
        return Err(format!("targets run: no run {:?} in {}", o.only, case_file.display()));
    }
    // Everything comes from the verified cache; nothing is downloaded here.
    for d in downloads(t, &case)? {
        fetch_one(root, &d, false)?;
    }
    let compositor = m9check::on_path("cosmic-comp").ok_or("cosmic-comp (D238) is not on PATH")?;
    let kind = o.engine.expect("checked");
    let dir = root.join(RUNS).join(&t.id).join(format!("{}-{}", utc_stamp(root), kind.name()));
    if dir.exists() {
        return Err(format!("{} exists already", dir.display()));
    }
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let token = dir.display().to_string();
    let app = dir.join("app");
    let staged = stage(root, t, &case, &app)?;
    let launcher = match kind {
        EngineKind::Minwine => Launcher::minwine(root, &dir, o.release)?,
        EngineKind::Proton => Launcher::proton(root, &dir)?,
    };
    // A Unix socket path has at most 107 bytes, so the compositor's owned
    // directory is a short one under the temporary directory; its log is
    // copied into the run directory at the end.
    let comp_dir = std::env::temp_dir().join(format!("minwine-target-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&comp_dir);
    std::fs::create_dir_all(&comp_dir).map_err(|e| e.to_string())?;
    std::fs::set_permissions(&comp_dir, std::fs::Permissions::from_mode(0o700)).map_err(|e| e.to_string())?;
    let comp = m9check::start_compositor(&compositor, &["--no-xwayland"], &comp_dir, m9check::COMPOSITOR_START)
        .inspect_err(|_| {
            let _ = std::fs::copy(comp_dir.join("compositor.log"), dir.join("compositor.log"));
        })?;
    let env = session_env(&comp.runtime, &comp.display, &token);
    let socket = comp.runtime.join(&comp.display);
    let result = (|| -> Result<(Vec<Outcome>, Json)> {
        let commands: Vec<Json> = runs
            .iter()
            .map(|r| {
                let mut c = launcher.command(&app, &r.exe, &r.args, &guest_env(r));
                apply(&mut c, &env);
                command_json(&c, &env.0)
            })
            .collect();
        let globals = match wayland::globals(&socket, Duration::from_secs(5)) {
            Ok(g) => g.into_iter().map(|(i, v)| format!("{i} {v}")).collect(),
            Err(e) => vec![format!("error: {e}")],
        };
        let metadata = metadata(
            root,
            &dir,
            t,
            &case_file,
            experiment,
            &staged,
            &launcher,
            &compositor,
            &comp,
            &globals,
            commands,
        )?;
        util::write(&dir.join("metadata.json"), &metadata.render())?;
        launcher.prepare(&dir, &env)?;
        let fixtures = root.join(CASES).join(&t.id);
        let stop = || launcher.stop_server();
        let mut outcomes = Vec::new();
        for r in &runs {
            let guest = guest_env(r);
            let command = |args: &[String]| {
                let mut c = launcher.command(&app, &r.exe, args, &guest);
                apply(&mut c, &env);
                c
            };
            let x = Exec {
                app: &app,
                out: &dir.join("runs"),
                token: &token,
                socket: Some(socket.clone()),
                command: &command,
                after: &stop,
            };
            let outcome = execute(r, &fixtures, &x)?;
            println!("{} {} [{}]: {} (ended {})", t.id, kind.name(), r.name, outcome.status.name(), outcome.ended);
            for (c, ok, d) in &outcome.checks {
                println!("  check {c}: {} ({d})", if *ok { "ok" } else { "FAILED" });
            }
            for (s, r) in &outcome.steps {
                if let Err(e) = r {
                    println!("  step {s}: {e}");
                }
            }
            for l in &outcome.leaked {
                println!("  leaked (killed): {l}");
            }
            outcomes.push(outcome);
        }
        Ok((outcomes, metadata))
    })();
    // The compositor goes on every path; its group is killed member by member.
    drop(comp);
    let _ = std::fs::copy(comp_dir.join("compositor.log"), dir.join("compositor.log"));
    let _ = std::fs::remove_dir_all(&comp_dir);
    launcher.stop_server();
    let leftover = sweep(&app, &[], &token);
    let (outcomes, _) = result?;
    let verdict =
        if outcomes.iter().all(|o| o.status == Status::Pass) && leftover.is_empty() { "pass" } else { "fail" };
    let result = Json::obj(&[
        ("schema", Json::str(RESULT_SCHEMA)),
        ("target", Json::str(&t.id)),
        ("engine", Json::str(kind.name())),
        ("experiment", Json::Bool(experiment)),
        ("verdict", Json::str(verdict)),
        ("runs", Json::Arr(outcomes.iter().map(|x| outcome_json(x, root, &dir.join("runs"))).collect())),
        ("leaked_after_compositor", Json::strs(&leftover)),
    ]);
    util::write(&dir.join("result.json"), &result.render())?;
    if !o.keep {
        for d in [app.clone(), dir.join("prefix"), dir.join("engines")] {
            let _ = std::fs::remove_dir_all(d);
        }
    }
    println!("{} {}: verdict {verdict}; {}", t.id, kind.name(), dir.display());
    if verdict == "pass" { Ok(()) } else { Err(format!("targets run: {} under {}: {verdict}", t.id, kind.name())) }
}

/// The program's environment: the case's, then no audio.
fn guest_env(r: &Run) -> Vec<(String, String)> {
    let mut env = r.env.clone();
    env.push(("SDL_AUDIODRIVER".into(), "dummy".into()));
    env
}

fn command_json(c: &Command, removed: &[String]) -> Json {
    let argv: Vec<String> =
        std::iter::once(c.get_program()).chain(c.get_args()).map(|a| a.to_string_lossy().into_owned()).collect();
    let set: Vec<String> = c
        .get_envs()
        .filter_map(|(k, v)| v.map(|v| format!("{}={}", k.to_string_lossy(), v.to_string_lossy())))
        .collect();
    Json::obj(&[
        ("argv", Json::strs(&argv)),
        ("cwd", c.get_current_dir().map_or(Json::Null, |d| Json::str(d.display().to_string()))),
        ("env_set", Json::strs(&set)),
        ("env_removed", Json::strs(removed)),
    ])
}

#[allow(clippy::too_many_arguments)]
fn metadata(
    root: &Path,
    dir: &Path,
    t: &Target,
    case_file: &Path,
    experiment: bool,
    staged: &[(String, String, String)],
    launcher: &Launcher,
    compositor: &Path,
    comp: &m9check::Compositor,
    globals: &[String],
    commands: Vec<Json>,
) -> Result<Json> {
    let opt = |v: Option<String>| v.map_or(Json::Null, Json::Str);
    let diff = Command::new("git").args(["diff", "HEAD"]).current_dir(root).output().map_err(|e| e.to_string())?;
    let diff_file = dir.join("worktree.diff");
    std::fs::write(&diff_file, &diff.stdout).map_err(|e| e.to_string())?;
    let status = m9check::command_text(root, &["git", "status", "--porcelain"]).unwrap_or_default();
    let files: Vec<Json> = staged
        .iter()
        .map(|(n, u, h)| Json::obj(&[("file", Json::str(n)), ("source", Json::str(u)), ("sha256", Json::str(h))]))
        .collect();
    let comp_path = compositor.display().to_string();
    Ok(Json::obj(&[
        ("schema", Json::str(METADATA_SCHEMA)),
        ("target", Json::str(&t.id)),
        ("name", Json::str(t.get("name"))),
        ("version", Json::str(t.get("version"))),
        ("decision", Json::str(t.get("decision"))),
        ("experiment", Json::Bool(experiment)),
        ("case_file", Json::str(case_file.strip_prefix(root).unwrap_or(case_file).display().to_string())),
        ("case_sha256", Json::str(corpus::sha256(case_file)?)),
        ("manifest_sha256", Json::str(corpus::sha256(&root.join(targets::MANIFEST))?)),
        ("generated_utc", opt(m9check::command_text(root, &["date", "-u", "+%Y-%m-%dT%H:%M:%SZ"]))),
        ("revision", opt(m9check::command_text(root, &["git", "rev-parse", "HEAD"]))),
        ("worktree_dirty", Json::Bool(!status.is_empty())),
        ("worktree_diff_sha256", Json::str(corpus::sha256(&diff_file)?)),
        ("kernel", opt(std::fs::read_to_string("/proc/sys/kernel/osrelease").ok().map(|s| s.trim().to_string()))),
        ("uname", opt(m9check::command_text(root, &["uname", "-a"]))),
        ("files", Json::Arr(files)),
        ("engine", launcher.metadata.clone()),
        (
            "compositor",
            Json::obj(&[
                ("program", Json::str(&comp_path)),
                ("args", Json::strs(&["--no-xwayland"])),
                ("version", opt(m9check::command_text(root, &[&comp_path, "--version"]))),
                ("package", opt(m9check::command_text(root, &["pacman", "-Q", "cosmic-comp"]))),
                ("display", Json::str(&comp.display)),
                ("nested", Json::Bool(true)),
                ("globals", Json::strs(globals)),
            ]),
        ),
        ("commands", Json::Arr(commands)),
    ]))
}

#[cfg(test)]
mod tests {
    use super::*;

    const H: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

    fn scratch(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("xtask-target-run-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn case(body: &str) -> Result<Case> {
        parse_case("t", "case.txt", body)
    }

    #[test]
    fn case_files_parse() {
        let c = case(&format!(
            "companion = wad {H} https://example.org/x/wad.zip\nunpack = artifact .\nunpack = wad data\n\
             copy = data/a.wad a.wad\nfixture = f.txt f.txt\nverify = a.exe {H}\n\
             [run first]\nexe = a.exe\narg = -x\narg = two words\nenv = SDL_RENDER_DRIVER=software\n\
             timeout-seconds = 30\nstep = wait-window *A* 5\nstep = launch b.txt\nstep = key ctrl+s\n\
             step = text hello world\nstep = click 10 20\nstep = sleep 100\n\
             check = exit 0\ncheck = stderr-line timed * gametics*\ncheck = stdout-count 3 page*\n\
             check = file-same f.txt f.txt\ncheck = launched-exit 0 5\n"
        ))
        .unwrap();
        assert_eq!(c.companions[0].file_name(), "wad.zip");
        assert_eq!(c.stages.len(), 5);
        let r = &c.runs[0];
        assert_eq!(r.args, ["-x", "two words"]);
        assert_eq!(r.timeout, Duration::from_secs(30));
        assert_eq!(r.steps[2], Step::Key("ctrl+s".into()));
        assert_eq!(r.steps[3], Step::Text("hello world".into()));
        assert_eq!(r.checks[1].0, Check::Line(Stream::Stderr, "timed * gametics*".into()));
        assert_eq!(r.checks[2].0, Check::Count(Stream::Stdout, 3, "page*".into()));
    }

    #[test]
    fn case_files_are_validated() {
        let run = "[run r]\nexe = a.exe\ncheck = exit 0\ncheck = stdout-line x\n";
        assert!(case(run).is_ok());
        for bad in [
            "unpack = other .\n",
            "unpack = artifact ../up\n",
            "copy = /abs x\n",
            &format!("companion = artifact {H} https://e/a.zip\n"),
            &format!("companion = c {H} http://e/a.zip\n"),
            "companion = c abc https://e/a.zip\n",
            "verify = a.exe 123\n",
            "frobnicate = 1\n",
        ] {
            assert!(case(&format!("{bad}{run}")).is_err(), "{bad}");
        }
        for bad in [
            "step = key ctrl+\n",
            "step = key hyper+a\n",
            "step = key A\n",
            "step = click 1\n",
            "step = wait-window\n",
            "step = dance\n",
            "check = exit zero\n",
            "check = stdout-count x y\n",
            "check = file-same ../x f\n",
            "check = file-sha256 a.txt 12\n",
            "timeout-seconds = 0\n",
            "timeout-seconds = 5\ntimeout-seconds = 6\n",
            "env = BAD-NAME=1\n",
            "env = MINWINE_TARGET_RUN=x\n",
        ] {
            assert!(case(&format!("{run}{bad}")).is_err(), "{bad}");
        }
        assert!(case("").is_err(), "no run");
        assert!(case("[run r]\nexe = a.exe\ncheck = exit 0\n").is_err(), "an exit check alone");
        assert!(case("[run r]\nexe = a.exe\ncheck = stdout-line x\n").is_err(), "no exit check");
        assert!(case(&format!("{run}step = launch b\n")).is_err(), "launch without launched-exit");
        assert!(case(&format!("{run}[run r]\nexe = b.exe\n")).is_err(), "duplicate run");
        assert!(valid_key("alt+F4") && valid_key("Next") && valid_key("ctrl+shift+z") && !valid_key("F13"));
    }

    #[test]
    fn the_artifact_url_is_the_one_ending_with_the_artifact() {
        let root = util::root();
        let ts = targets::parse(&util::read(&root.join(targets::MANIFEST)).unwrap(), &|_| true).unwrap();
        let doom = ts.iter().find(|t| t.id == "chocolate-doom").unwrap();
        let d = artifact(doom).unwrap();
        assert!(d.url.ends_with("/chocolate-doom-3.1.1-win64.zip"), "{}", d.url);
        let freedoom = "https://github.com/freedoom/freedoom/releases/download/v0.13.0/freedoom-0.13.0.zip";
        assert!(!d.url.contains("freedoom") && doom.get("source").contains(freedoom), "the companion is not taken");
        let mut other = Target { id: "x".into(), fields: doom.fields.clone() };
        other.fields.insert("artifact".into(), "missing.zip".into());
        assert!(artifact(&other).is_err());
    }

    #[test]
    fn the_repository_cases_are_valid_and_fixtures_current() {
        let root = util::root();
        let ts = targets::parse(&util::read(&root.join(targets::MANIFEST)).unwrap(), &|_| true).unwrap();
        assert!(check_cases(&root, &ts).unwrap() >= 4);
    }

    #[test]
    fn pdf_fixtures_have_a_consistent_cross_reference_table() {
        let pdf = fixture_pdf("A", 3);
        let text = String::from_utf8(pdf.clone()).unwrap();
        assert!(text.starts_with("%PDF-1.4\n") && text.ends_with("%%EOF\n"));
        let xref: usize = text.rsplit("startxref\n").next().unwrap().lines().next().unwrap().parse().unwrap();
        assert!(text[xref..].starts_with("xref\n0 10\n"));
        // Every offset in the table points at its object.
        for (i, line) in text[xref..].lines().skip(3).take(9).enumerate() {
            let off: usize = line[..10].parse().unwrap();
            assert!(text[off..].starts_with(&format!("{} 0 obj", i + 1)), "object {}", i + 1);
        }
        assert_eq!(fixture_pdf("A", 3), pdf, "deterministic");
        assert_ne!(fixture_pdf("B", 3), pdf);
    }

    #[test]
    fn a_hash_mismatch_is_refused_and_nothing_is_kept() {
        let root = scratch("hash");
        let src = root.join("served.zip");
        std::fs::write(&src, b"not the pinned bytes").unwrap();
        let d = Download { name: "artifact".into(), url: format!("file://{}", src.display()), sha256: H.into() };
        // A file already in the cache with other bytes is refused, never replaced.
        let cached = cache_file(&root, &d);
        std::fs::create_dir_all(cached.parent().unwrap()).unwrap();
        std::fs::write(&cached, b"corrupt").unwrap();
        let e = fetch_one(&root, &d, false).unwrap_err();
        assert!(e.contains("cached file has sha256"), "{e}");
        assert_eq!(std::fs::read(&cached).unwrap(), b"corrupt");
        std::fs::remove_file(&cached).unwrap();
        // Not in the cache and no download allowed: an error, not a fetch.
        assert!(fetch_one(&root, &d, false).unwrap_err().contains("not in the cache"));
        // A download is refused for its scheme (https only) or its hash; nothing is kept.
        let e = fetch_one(&root, &d, true).unwrap_err();
        assert!(e.contains("nothing kept"), "{e}");
        assert!(std::fs::read_dir(cached.parent().unwrap()).unwrap().next().is_none(), "no partial file kept");
        // A verified file is used as it is.
        let good = Download { sha256: corpus::sha256(&src).unwrap(), ..d.clone() };
        let at = cache_file(&root, &good);
        std::fs::create_dir_all(at.parent().unwrap()).unwrap();
        std::fs::copy(&src, &at).unwrap();
        assert_eq!(fetch_one(&root, &good, true).unwrap(), at);
        std::fs::remove_dir_all(root).unwrap();
    }

    /// A fake program: `sh -c <script>` in the app directory.
    fn fake(script: &str, run: &str, timeout: u64) -> (Run, String) {
        let body = format!("[run {run}]\nexe = fake.exe\ntimeout-seconds = {timeout}\n");
        (
            parse_case("t", "c", &format!("{body}check = exit 0\ncheck = stderr-line x\n")).unwrap().runs[0].clone(),
            script.into(),
        )
    }

    fn exec(run: &Run, script: &str, dir: &Path) -> Outcome {
        let app = dir.join("app");
        std::fs::create_dir_all(&app).unwrap();
        let token = format!("test-{}", dir.display());
        let script = script.to_string();
        let app2 = app.clone();
        let command = move |_: &[String]| {
            let mut c = Command::new("sh");
            c.arg("-c").arg(&script).current_dir(&app2);
            c
        };
        let x =
            Exec { app: &app, out: &dir.join("runs"), token: &token, socket: None, command: &command, after: &|| {} };
        execute(run, dir, &x).unwrap()
    }

    #[test]
    fn end_states_pass_and_a_wrong_expected_state_fails() {
        let dir = scratch("endstate");
        std::fs::write(dir.join("want.txt"), b"saved\n").unwrap();
        let text = "[run r]\nexe = fake.exe\ncheck = exit 0\ncheck = stderr-line timed * gametics in * realtics*\n\
                    check = stdout-count 2 page*\ncheck = file-same out.txt want.txt\ncheck = file-line out.txt sav?d\n";
        let run = parse_case("t", "c", text).unwrap().runs.remove(0);
        let script = "echo 'timed 2134 gametics in 1234 realtics (60.5 fps)' >&2; printf 'page 1\\npage 2\\n'; \
                      printf 'saved\\n' > out.txt";
        let o = exec(&run, script, &dir);
        assert_eq!(o.status, Status::Pass, "{o:?}");
        assert!(dir.join("runs/r/files/out.txt").is_file(), "the end state's file is kept");
        // Each deliberately wrong expectation fails the run.
        for wrong in [
            "check = exit 1\ncheck = stdout-line page 1\n",
            "check = exit 0\ncheck = stderr-line timed * gametics in * realtics (99*\n",
            "check = exit 0\ncheck = stdout-count 3 page*\n",
            "check = exit 0\ncheck = file-line out.txt unsaved\n",
            &format!("check = exit 0\ncheck = file-sha256 out.txt {H}\n"),
        ] {
            let run = parse_case("t", "c", &format!("[run r]\nexe = fake.exe\n{wrong}")).unwrap().runs.remove(0);
            let o = exec(&run, script, &dir);
            assert_eq!(o.status, Status::Fail, "{wrong}: {o:?}");
        }
        std::fs::write(dir.join("want.txt"), b"other\n").unwrap();
        let run = parse_case("t", "c", "[run r]\nexe = fake.exe\ncheck = exit 0\ncheck = file-same out.txt want.txt\n")
            .unwrap()
            .runs
            .remove(0);
        assert_eq!(exec(&run, script, &dir).status, Status::Fail, "wrong fixture bytes");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_timeout_is_reported_and_leaks_are_found_and_killed() {
        let dir = scratch("timeout");
        let (run, script) = fake("sleep 30", "slow", 1);
        let start = Instant::now();
        let o = exec(&run, &script, &dir);
        assert_eq!(o.status, Status::Timeout, "{o:?}");
        assert!(start.elapsed() < Duration::from_secs(15));
        // One leftover stays in the group, one leaves it with setsid: both
        // are found (the group and the run's mark) and killed by PID.
        let (run, script) = fake("(cd / && exec sleep 30) & setsid sleep 31 & echo x >&2; exit 0", "leak", 20);
        let o = exec(&run, &script, &dir);
        assert_eq!(o.status, Status::Fail, "a leak fails a run whose checks hold: {o:?}");
        assert!(o.checks.iter().all(|c| c.1));
        assert_eq!(o.leaked.len(), 2, "{:?}", o.leaked);
        assert!(marked(&format!("test-{}", dir.display())).is_empty(), "the leftovers were killed");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn injection_steps_stop_the_run_as_not_supported_and_launches_are_timed() {
        let dir = scratch("steps");
        let text = "[run r]\nexe = fake.exe\ntimeout-seconds = 20\nstep = launch second\nstep = sleep 200\n\
                    step = key ctrl+s\ncheck = exit 0\ncheck = launched-exit 0 5\n";
        let run = parse_case("t", "c", text).unwrap().runs.remove(0);
        let start = Instant::now();
        let o = exec(&run, "sleep 30", &dir);
        assert_eq!(o.status, Status::NotSupported, "{o:?}");
        assert!(start.elapsed() < Duration::from_secs(10), "the program is stopped, not waited out");
        assert!(o.steps[2].1.as_ref().unwrap_err().contains("not supported"));
        assert!(o.leaked.is_empty() || o.leaked.iter().all(|l| l.contains("sleep")));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
