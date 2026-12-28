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
//! installed = <dir>                         a local-only target's installed
//!                                           folder under the Steam library's
//!                                           steamapps/common, used in place
//! blank = <installed path>                  an empty read-only file over it
//!                                           (repeated)
//! steam-app = <appid>                       a Steam game: the user's running
//!                                           Steam client is needed
//! audio = private-sink                      sound into an owned PipeWire
//!                                           instance only (D815)
//! network = none                            an installed game in a private
//!                                           network namespace (D822)
//! compositor = pixman|gles2 <W>x<H>         sway's renderer and output size
//!                                           (default pixman 1280x800)
//! compositor = host                         the user's own Wayland session,
//!                                           no owned sway; only sleep, mark,
//!                                           log-frames and end steps (D826)
//! profile-state = <path>                    a folder under the guest user's
//!                                           profile that runs keep and put
//!                                           back (D822)
//! state-from = <name> <absolute folder>     a kept state copied from a host
//!                                           folder before the runs, never
//!                                           written back (D826)
//!
//! [run <name>]                              one launch, in file order
//! exe = <staged path>
//! arg = <one argument>                      repeated, in order
//! env = NAME=value                          the program's (guest) environment
//! host-env = NAME=value                     the engine process's environment
//! timeout-seconds = <1..3600>
//! frametimes = mangohud <start s>|step <seconds>
//!                                           MangoHud's frame-time log
//! load-state = <name>                       put a kept profile state in place
//!                                           before the launch (D822)
//! save-state = <name>                       keep the profile state after it
//! step = sleep <ms> | wait-window <title glob> [seconds] | launch <arg>...
//!      | key <[ctrl+|alt+|shift+|super+]key>... | text <string>
//!      | click <x> <y> [left|middle|right] | capture <name> [<x> <y> <w> <h>]
//!      | mark <name> | log-frames | end
//!      | wait-like <name> <fixture.ppm> <x> <y> <max difference> <seconds>
//!      | wait-unlike <name> <fixture.ppm> <x> <y> <min difference> <seconds>
//!      | wait-luma <name> above|below <level> <x> <y> <w> <h> <seconds>
//! check = exit <code> | timed-out | stdout-line <glob> | stderr-line <glob>
//!       | stdout-count <n> <glob> | stderr-count <n> <glob>
//!       | file-sha256 <staged path> <sha256> | file-same <staged path> <fixture>
//!       | file-line <staged path> <glob> | launched-exit <code> <seconds>
//!       | output-line <path in the run's output directory> <glob>
//! ```
//!
//! Globs are `util::glob`'s (`*`, `?`, case-insensitive) over whole lines.
//! A run passes only when every check holds, no step failed, it did not
//! time out and no process was left behind. A run whose end is `check =
//! timed-out` instead of `check = exit` is meant to be stopped by its
//! timeout: then the whole process group is stopped (SIGTERM, five seconds,
//! SIGKILL) before leftovers are looked for, and the timeout is its valid
//! end. `output-line` reads a file the run wrote into its own output
//! directory (`runs/<name>/`), such as DXVK's log.
//!
//! Downloads land in `target/targets-cache/<sha256>/<file>` and are kept only
//! when their SHA-256 matches; a verified file is never fetched again. A run
//! stages from the cache (verifying again) into a fresh
//! `target/targets-run/<id>/<UTC time>-<engine>/`, writes `metadata.json`
//! (what makes it reproducible) and `result.json`, and runs in a headless
//! sway it starts in an owned runtime directory with an owned configuration
//! (D733, `sway.rs`), never the user's session. Each program started gets
//! `MINWINE_LOOKUP_MISSES` naming `<run>/lookup-misses` (a `launch` step's,
//! `<run>/launched-lookup-misses`), minwine's lookup-miss log (D745), and
//! `result.json` names the logs that were written. Nothing may play audio:
//! PulseAudio and PipeWire are out of reach, minwine's own client (D1420)
//! included, an SDL a program or Proton brings uses its `dummy` driver
//! (the owned runtime directory has no sockets of theirs; `PULSE_SERVER` and
//! `PIPEWIRE_REMOTE` name nothing), and Proton's winepulse and winealsa are
//! disabled.
//!
//! Input goes to that sway only (D733, D734): `key` and `text` through
//! xtask's own virtual keyboard (`wayland::Keyboard`: the US layout with
//! real evdev keycodes), `click` through `swaymsg seat <seat> cursor
//! set|press|release`, and `capture` takes the output (or a region of it,
//! in output pixels) with `grim` into the run's directory. A run whose
//! steps need a tool that is not on `PATH` is `not-run`, naming the tool,
//! and its program is not started: a skipped step never passes.
//!
//! **Installed games** (D811). A local-only target is the user's own copy:
//! `installed` names its folder under `$HOME/.local/share/Steam/steamapps/
//! common`, which the run uses in place, never copied, staged into or
//! removed. The manifest's `artifact` hash is checked against the installed
//! file before the run and recorded (`verify` lines check more files). The
//! engine runs in a private user and mount namespace (`unshare --user
//! --map-root-user --mount`, then a nested `unshare --user` back to the
//! user's uid and gid): the folder is remounted read-only, each `blank` path
//! in it is an empty read-only file, `/dev/input`, `/dev/bus/usb`,
//! `/run/udev` and `/dev/snd` are empty tmpfs mounts and every
//! `/dev/hidraw*` is `/dev/null`. Leftovers are looked for in the run
//! directory, never in the game folder.
//!
//! **Steam games.** `steam-app` needs `installed` and the user's Steam
//! client: without a `steam` process the run is not-run (Steam is never
//! started). minwine gets `run --steam` and the guest's `SteamAppId` and
//! `SteamGameId`; Proton gets those, `STEAM_COMPAT_APP_ID`,
//! `STEAM_COMPAT_INSTALL_PATH` (the game folder) and
//! `STEAM_COMPAT_CLIENT_INSTALL_PATH` (the real Steam root, which Proton
//! only reads: `legacycompat/` and `appcache/librarycache/<appid>`), and its
//! `waitforexitandrun` verb, whose steam.exe the game's `SteamAPI_Init`
//! needs.
//!
//! **Proton.** The pinned GE-Proton (D101) by default; `--proton <dir>`
//! names another Proton folder holding a `proton` script, used read-only
//! (its `version`, the script's hash and DXVK's `version` are recorded).
//! Everything Proton writes stays in the run directory: the compatibility
//! data (`engines/proton/compatdata`), `STEAM_COMPAT_SHADER_PATH`
//! (`shadercache/`), `PROTON_LOG=1` into `proton-logs/`, `XDG_CACHE_HOME`
//! (`cache/`), `MESA_SHADER_CACHE_DIR` (`cache/mesa/`), DXVK's log and state
//! cache; protonfixes is off (`PROTONFIXES_DISABLE=1`) and no upscaler is
//! fetched (`PROTON_{FSR4,DLSS,XESS,FFX3,FFX4}_UPGRADE=0`,
//! `PROTON_USE_OPTISCALER=0`: `check_environment` drops each from the
//! compat config). minwine's Mesa cache and DXVK log go there too.
//!
//! **Audio** (`audio = private-sink`, D815). The runner starts `xtask
//! private-sink` (this binary) in `<run>/audio`, reached through a short
//! link beside sway's directory, waits for its `ready`, and starts sway
//! with the instance's runtime directory, so the compositor and PipeWire
//! share it. Engines join through `XDG_RUNTIME_DIR` and
//! `PIPEWIRE_RUNTIME_DIR`; `PIPEWIRE_REMOTE` is unset and `PULSE_SERVER`
//! names a missing socket. minwine is a PipeWire client itself
//! (D1420); Proton's winepulse is disabled and winealsa reaches the instance
//! through ALSA's default device (pipewire-alsa). At the end the runner
//! touches `audio/stop` and waits; `audio/sink.wav` and `audio/stats.txt`
//! stay. The user's own PipeWire is never named.
//!
//! **Frame times.** `frametimes = mangohud <start> <seconds>` loads
//! MangoHud's implicit Vulkan layer for that launch (`MANGOHUD=1`, no HUD,
//! a log from `start` seconds for `seconds` into `runs/<name>/mangohud/`,
//! an empty `MANGOHUD_CONFIGFILE` so the user's configuration is not read).
//! Both engines present through the host Vulkan loader, so one layer
//! measures both. The log's `frametime` column gives count, mean, median,
//! p95, p99, the 1% low (the mean frame time of the slowest 1% of frames,
//! and its fps), min, max, sample standard deviation and mean fps
//! (`frame_stats`), written to `frametimes.tsv` (one row per such run) and
//! `result.json`. `targets frametimes-compare <runA> <runB>` compares two
//! runs' tables. With `frametimes = mangohud step <seconds>` the log starts
//! at the run's `log-frames` step instead: MangoHud listens on an abstract
//! control socket (its `control` option, one name per run) and the step
//! sends it `:logging=1;` (D822). The table also has the 0.1% low and the
//! mean of MangoHud's `cpu_load` and `gpu_load` columns.
//! With `log-frames`, the engine's own threads are sampled at the step
//! and again when the log ends (`threadcpu`, D827): every thread of the
//! processes holding the run's mark (Proton's wineserver too), its time on
//! a CPU over the log. `runs/<name>/threads.tsv` lists them, and the table
//! gains the CPU per frame (`cpu_ms_per_frame`), the cores kept busy
//! (`engine_cores`) and the busiest thread's CPU per frame
//! (`top_thread_ms`).
//!
//! **Time marks** (D822). `mark <name>` records the time since the
//! engine's launch (its spawn). `wait-like` and `wait-luma` poll the output
//! with `grim -t ppm` every [`POLL`] within their seconds: `wait-like` until
//! the region at `x y` the size of the PPM fixture beside the case file
//! differs from it by at most `max difference` (the mean absolute
//! difference of the samples, 0 to 255; the fixture's magenta pixels,
//! `255 0 255`, are not compared), `wait-unlike` until the difference is
//! above `min difference` (the screen went away), `wait-luma` until the region's
//! mean BT.601 luma, captured at 1/[`LUMA_SCALE`] of its size, is above or
//! below `level`. Its mark is when the matching capture started, with the
//! poll before it; the matching capture is kept as `capture-<name>.ppm`.
//! The marks go into `result.json` and, but for runs named `warm...`,
//! `timings.tsv`; `targets
//! timings-compare <runA> <runB>` compares the intervals between them.
//!
//! `end`, the last step of a run that ends by its timeout, stops it there
//! as the timeout would (D822).
//!
//! **Profile state** (D822). `profile-state` names a folder under the
//! guest user's profile (`drive_c/Users/<user>` under minwine,
//! `pfx/drive_c/users/steamuser` under Proton). `save-state = <name>`
//! copies it into `<run>/states/<name>` after the launch;
//! `load-state = <name>` replaces it with that copy before the launch, so
//! every measured launch starts from the same save. Each records its
//! files, bytes and digest.

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use crate::bench;
use crate::compattool;
use crate::conformance::{self, Ended};
use crate::corpus::{self, safe_relative};
use crate::guest;
use crate::m9check::{self, Json};
use crate::sway;
use crate::targets::{self, Target};
use crate::threadcpu;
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
/// Host variables that choose SDL's audio driver (SDL 2's and SDL 3's names).
const SDL_AUDIO_VARS: [&str; 2] = ["SDL_AUDIODRIVER", "SDL_AUDIO_DRIVER"];
/// The user's MangoHud settings; a run sets its own or none.
const MANGOHUD_VARS: [&str; 4] = ["MANGOHUD", "MANGOHUD_CONFIG", "MANGOHUD_CONFIGFILE", "MANGOHUD_DLSYM"];
/// How long a timed-out run's processes get between SIGTERM and SIGKILL.
const STOP_GRACE: Duration = Duration::from_secs(5);
/// How long `private-sink` may take to come up, and to write its files.
const AUDIO_READY: Duration = Duration::from_secs(30);
const AUDIO_STOP: Duration = Duration::from_secs(60);
/// A `wait-like` or `wait-luma` step's polls start this far apart (D822).
pub const POLL: Duration = Duration::from_millis(200);
/// `wait-luma` captures its region at 1/LUMA_SCALE of its size (D822).
pub const LUMA_SCALE: u32 = 8;
/// A `wait-luma` region's least width and height, in output pixels.
const LUMA_MIN: u32 = 8;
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Left,
    Middle,
    Right,
}

impl Button {
    fn name(self) -> &'static str {
        match self {
            Button::Left => "left",
            Button::Middle => "middle",
            Button::Right => "right",
        }
    }

    /// sway's name for it (`seat <seat> cursor press <button>`).
    fn sway(self) -> &'static str {
        match self {
            Button::Left => "button1",
            Button::Middle => "button2",
            Button::Right => "button3",
        }
    }
}

/// A capture's region, in output pixels: x, y, width, height.
pub type Region = (u32, u32, u32, u32);

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    Sleep(Duration),
    WaitWindow {
        title: String,
        limit: Duration,
    },
    Launch(Vec<String>),
    /// Key combinations, typed in order.
    Key(Vec<String>),
    Text(String),
    Click(i32, i32, Button),
    Capture {
        name: String,
        region: Option<Region>,
    },
    /// A named time mark: the time since the launch (D822).
    Mark(String),
    /// Poll the output until it shows `screen`; a time mark (D822).
    Wait {
        name: String,
        screen: Screen,
        limit: Duration,
    },
    /// Start MangoHud's log through its control socket (D822).
    LogFrames,
    /// End the run here, as its timeout would (D822).
    End,
}

/// What a `wait-like` or `wait-luma` step waits for on the output (D822).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Screen {
    /// The region at `at` the size of the PPM fixture `file` looks like it:
    /// the mean absolute difference of their samples (0 to 255) is at most
    /// `max`.
    Like { file: String, at: (u32, u32), max: u32 },
    /// The same region no longer looks like the fixture: the difference
    /// is above `min` (a screen that went away).
    Unlike { file: String, at: (u32, u32), min: u32 },
    /// The region's mean luma (BT.601, 0 to 255), captured at
    /// [`LUMA_SCALE`], is above (or below) `level`.
    Luma { region: Region, above: bool, level: u32 },
}

impl Step {
    /// The host tool the step needs (D733).
    fn tool(&self) -> Option<&'static str> {
        match self {
            Step::Click(..) => Some("swaymsg"),
            Step::Capture { .. } | Step::Wait { .. } => Some("grim"),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stream {
    Stdout,
    Stderr,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Check {
    Exit(i32),
    /// The run is meant to end by its timeout.
    TimedOut,
    Line(Stream, String),
    Count(Stream, usize, String),
    FileSha256(String, String),
    FileSame(String, String),
    FileLine(String, String),
    LaunchedExit(i32, Duration),
    /// A line of a file in the run's own output directory.
    OutputLine(String, String),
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
    /// Variables set on the engine's own process (`host-env`).
    pub host_env: Vec<(String, String)>,
    pub timeout: Duration,
    /// MangoHud's log: from when, for this many seconds.
    pub frametimes: Option<(LogFrom, u64)>,
    /// The profile state put in place before the launch (D822).
    pub load_state: Option<String>,
    /// The name the profile state is kept under after the launch (D822).
    pub save_state: Option<String>,
    pub steps: Vec<Step>,
    /// Each with its case-file text, for reports.
    pub checks: Vec<(Check, String)>,
}

/// When a measured run's MangoHud log starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LogFrom {
    /// This many seconds after MangoHud starts (`autostart_log`).
    Seconds(u64),
    /// At the run's `log-frames` step, through MangoHud's control socket
    /// (D822).
    Step,
}

impl Run {
    /// Whether the run's end is its timeout (`check = timed-out`).
    fn ends_by_timeout(&self) -> bool {
        self.checks.iter().any(|(c, _)| *c == Check::TimedOut)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Case {
    pub id: String,
    pub companions: Vec<Download>,
    pub stages: Vec<Stage>,
    pub blocked: Option<String>,
    /// A local-only target's installed folder under steamapps/common.
    pub installed: Option<String>,
    /// Installed paths covered by an empty read-only file.
    pub blanks: Vec<String>,
    /// The Steam app id of a Steam game.
    pub steam_app: Option<String>,
    /// Sound into D815's private sink instead of no audio.
    pub audio: bool,
    /// sway's renderer and output size (no shared runtime here).
    pub compositor: sway::Options,
    /// The folder under the guest user's profile that `load-state` and
    /// `save-state` replace and keep (D822).
    pub profile_state: Option<String>,
    /// An installed game without a network (`network = none`, D822).
    pub no_network: bool,
    /// Kept states copied in from a host folder before the first run
    /// (`state-from = <name> <absolute folder>`, D826): a read-only copy of
    /// a profile the user's own engine made, so a launch skips the
    /// first-run screens without any input.
    pub states_from: Vec<(String, PathBuf)>,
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

/// `NAME=value` for `env` and `host-env`.
fn env_pair(v: &str) -> std::result::Result<(String, String), String> {
    let (name, value) = v.split_once('=').ok_or("env takes NAME=value")?;
    let ok = !name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');
    if !ok || name == MARK {
        return Err(format!("bad environment name {name:?}"));
    }
    Ok((name.into(), value.into()))
}

/// `<W>x<H>`, each 1 to 8192.
/// `compositor = <renderer> <first output> [<more outputs>] [floating]
/// [focus=<n>]` (D733, D824): an output is `WxH`, optionally `@<Hz>` (up to
/// three decimals), and every output after the first `+X,Y`, its place in
/// the layout.
fn compositor_options(renderer: &str, first: &str, rest: &[&str]) -> std::result::Result<sway::Options, String> {
    fn mode(s: &str) -> Option<((u32, u32), Option<u32>)> {
        let (size, hz) = match s.split_once('@') {
            Some((size, hz)) => (size, Some(hz)),
            None => (s, None),
        };
        let refresh = match hz {
            None => None,
            Some(hz) => {
                let (int, frac) = hz.split_once('.').unwrap_or((hz, ""));
                if frac.len() > 3 || !frac.bytes().all(|b| b.is_ascii_digit()) {
                    return None;
                }
                let int: u32 = int.parse().ok().filter(|v| (1..=1000).contains(v))?;
                let frac: u32 = format!("{frac:0<3}").parse().ok()?;
                Some(int * 1000 + frac)
            }
        };
        Some((output_size(size)?, refresh))
    }
    let (size, refresh_mhz) = mode(first).ok_or_else(|| format!("compositor: bad size {first:?}"))?;
    let mut o = sway::Options { renderer: renderer.to_string(), size, refresh_mhz, ..sway::Options::default() };
    for w in rest {
        if *w == "floating" && !o.floating {
            o.floating = true;
        } else if let Some(n) = w.strip_prefix("focus=")
            && o.focus.is_none()
        {
            o.focus = Some(n.parse().map_err(|_| format!("compositor: bad focus {w:?}"))?);
        } else {
            let (m, pos) = w.split_once('+').ok_or_else(|| format!("compositor: {w:?} needs +X,Y"))?;
            let (size, refresh_mhz) = mode(m).ok_or_else(|| format!("compositor: bad size {m:?}"))?;
            let (x, y) = pos.split_once(',').ok_or_else(|| format!("compositor: bad position {pos:?}"))?;
            let p = |v: &str| v.parse::<i32>().ok().filter(|v| (-16384..=16384).contains(v));
            let pos = (p(x).ok_or("compositor: bad position")?, p(y).ok_or("compositor: bad position")?);
            o.extra.push(sway::Extra { size, refresh_mhz, pos });
        }
    }
    if o.focus.is_some_and(|n| n == 0 || n > 1 + o.extra.len()) {
        return Err("compositor: focus names no output".into());
    }
    Ok(o)
}

fn output_size(s: &str) -> Option<(u32, u32)> {
    let (w, h) = s.split_once('x')?;
    let n = |v: &str| v.parse::<u32>().ok().filter(|n| (1..=8192).contains(n));
    Some((n(w)?, n(h)?))
}

/// One step; `size` is the output's, for capture regions.
fn parse_step(v: &str, size: (u32, u32)) -> std::result::Result<Step, String> {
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
        ("key", [_, ..]) if words.iter().all(|k| valid_key(k)) => {
            Ok(Step::Key(words.iter().map(|s| s.to_string()).collect()))
        }
        ("key", _) => Err(format!("key {rest:?}: expected [ctrl+|alt+|shift+|super+]<key>...")),
        ("text", _) if !rest.is_empty() => match rest.chars().find(|c| wayland::char_key(*c).is_none()) {
            None => Ok(Step::Text(rest.to_string())),
            Some(c) => Err(format!("text {rest:?}: no key types {c:?} on the US layout")),
        },
        ("click", [x, y, button @ ..]) if button.len() <= 1 => {
            let n = |s: &str| s.parse::<i32>().map_err(|_| format!("{s:?} is not a coordinate"));
            let b = match button.first().copied().unwrap_or("left") {
                "left" => Button::Left,
                "middle" => Button::Middle,
                "right" => Button::Right,
                other => return Err(format!("click: {other:?} is not left, middle or right")),
            };
            Ok(Step::Click(n(x)?, n(y)?, b))
        }
        ("capture", [name, region @ ..]) if identifier(name) && (region.is_empty() || region.len() == 4) => {
            let n = |s: &&str| s.parse::<u32>().map_err(|_| format!("{s:?} is not a pixel count"));
            let r: Vec<u32> = region.iter().map(n).collect::<std::result::Result<_, _>>()?;
            let region = match r.as_slice() {
                [] => None,
                [x, y, w, h] if *w > 0 && *h > 0 && x + w <= size.0 && y + h <= size.1 => Some((*x, *y, *w, *h)),
                _ => return Err(format!("capture {rest:?}: the region must lie inside the output")),
            };
            Ok(Step::Capture { name: name.to_string(), region })
        }
        ("mark", [name]) if identifier(name) => Ok(Step::Mark(name.to_string())),
        ("log-frames", []) => Ok(Step::LogFrames),
        ("end", []) => Ok(Step::End),
        (kind @ ("wait-like" | "wait-unlike"), [name, file, x, y, limit, secs]) if identifier(name) => {
            safe_relative(file)?;
            if !file.ends_with(".ppm") {
                return Err(format!("{kind}: {file:?} is not a .ppm fixture"));
            }
            let px = |s: &str| s.parse::<u32>().map_err(|_| format!("{s:?} is not a pixel count"));
            let (x, y, limit) = (px(x)?, px(y)?, px(limit)?);
            if x >= size.0 || y >= size.1 || limit > 255 {
                return Err(format!("{kind} {rest:?}: the place must lie inside the output, the limit at most 255"));
            }
            let (file, at) = (file.to_string(), (x, y));
            let screen = if kind == "wait-like" {
                Screen::Like { file, at, max: limit }
            } else {
                Screen::Unlike { file, at, min: limit }
            };
            Ok(Step::Wait { name: name.to_string(), screen, limit: Duration::from_secs(num(secs)?) })
        }
        ("wait-luma", [name, way @ ("above" | "below"), level, x, y, w, h, secs]) if identifier(name) => {
            let px = |s: &str| s.parse::<u32>().map_err(|_| format!("{s:?} is not a pixel count"));
            let (level, x, y, w, h) = (px(level)?, px(x)?, px(y)?, px(w)?, px(h)?);
            let fits = w >= LUMA_MIN && h >= LUMA_MIN && x + w <= size.0 && y + h <= size.1;
            if !fits || level > 255 {
                return Err(format!(
                    "wait-luma {rest:?}: the region must lie inside the output, at least {LUMA_MIN} pixels each way, \
                     the level at most 255"
                ));
            }
            let screen = Screen::Luma { region: (x, y, w, h), above: *way == "above", level };
            Ok(Step::Wait { name: name.to_string(), screen, limit: Duration::from_secs(num(secs)?) })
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
        "timed-out" if rest.is_empty() => Ok(Check::TimedOut),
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
        "output-line" => {
            let (p, g) = two().ok_or_else(bad)?;
            Ok(Check::OutputLine(path(p)?, g))
        }
        _ => Err(bad()),
    }
}

/// Parse and validate a case file (`name` is its path, for messages).
pub fn parse_case(id: &str, name: &str, text: &str) -> Result<Case> {
    let mut case = Case {
        id: id.into(),
        companions: Vec::new(),
        stages: Vec::new(),
        blocked: None,
        installed: None,
        blanks: Vec::new(),
        steam_app: None,
        audio: false,
        compositor: sway::Options::default(),
        profile_state: None,
        no_network: false,
        states_from: Vec::new(),
        runs: Vec::new(),
    };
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
                host_env: Vec::new(),
                timeout: Duration::from_secs(DEFAULT_TIMEOUT_SECS),
                frametimes: None,
                load_state: None,
                save_state: None,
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
                // A folder with spaces (`The Witcher 3`): the whole value.
                ("installed", [_, ..]) if case.installed.is_none() => {
                    safe_relative(v).map_err(at)?;
                    case.installed = Some(v.to_string());
                }
                ("blank", [path]) => {
                    safe_relative(path).map_err(at)?;
                    case.blanks.push(path.to_string());
                }
                ("steam-app", [app])
                    if case.steam_app.is_none()
                        && !app.starts_with('0')
                        && app.len() <= 10
                        && app.bytes().all(|b| b.is_ascii_digit()) =>
                {
                    case.steam_app = Some(app.to_string())
                }
                ("audio", ["private-sink"]) if !case.audio => case.audio = true,
                ("network", ["none"]) if !case.no_network => case.no_network = true,
                // The user's own session (D826): no owned compositor.
                ("compositor", ["host"]) => case.compositor = sway::Options { host: true, ..sway::Options::default() },
                ("compositor", [renderer, first, rest @ ..]) if sway::RENDERERS.contains(renderer) => {
                    case.compositor = compositor_options(renderer, first, rest).map_err(at)?;
                }
                ("state-from", [name, _, ..]) if identifier(name) => {
                    let from = v[name.len()..].trim();
                    if !from.starts_with('/') {
                        return Err(at("state-from takes a name and an absolute folder".into()));
                    }
                    case.states_from.push((name.to_string(), PathBuf::from(from)));
                }
                // A path with spaces (`Saved Games/...`): the whole value.
                ("profile-state", [_, ..]) if case.profile_state.is_none() => {
                    safe_relative(v).map_err(at)?;
                    case.profile_state = Some(v.to_string());
                }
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
            "env" => run.env.push(env_pair(v).map_err(at)?),
            "host-env" => run.host_env.push(env_pair(v).map_err(at)?),
            "frametimes" if run.frametimes.is_none() => match words.as_slice() {
                ["mangohud", start, secs] => {
                    let n = |s: &str| s.parse::<u64>().map_err(|_| at(format!("frametimes: {s:?} is not seconds")));
                    let from = if *start == "step" { LogFrom::Step } else { LogFrom::Seconds(n(start)?) };
                    let secs = n(secs)?;
                    if secs == 0 {
                        return Err(at("frametimes: the log needs at least one second".into()));
                    }
                    run.frametimes = Some((from, secs));
                }
                _ => return Err(at("frametimes takes `mangohud <start seconds>|step <seconds>`".into())),
            },
            "load-state" if run.load_state.is_none() && identifier(v) => run.load_state = Some(v.into()),
            "save-state" if run.save_state.is_none() && identifier(v) => run.save_state = Some(v.into()),
            "timeout-seconds" if !timeouts.last().copied().unwrap_or(true) => {
                let s: u64 = v.parse().map_err(|_| at("timeout-seconds takes a whole number".into()))?;
                if !(1..=MAX_TIMEOUT_SECS).contains(&s) {
                    return Err(at(format!("timeout-seconds must be 1 to {MAX_TIMEOUT_SECS}")));
                }
                run.timeout = Duration::from_secs(s);
                *timeouts.last_mut().expect("a run") = true;
            }
            "step" => run.steps.push(parse_step(v, case.compositor.size).map_err(at)?),
            "check" => run.checks.push((parse_check(v).map_err(at)?, v.to_string())),
            _ => return Err(at(format!("unknown, repeated or empty run key {k:?}"))),
        }
    }
    if case.runs.is_empty() {
        return Err(format!("{name}: no [run <name>] section"));
    }
    // An installed game is used in place: nothing is staged into it.
    let staged = case.stages.iter().any(|s| !matches!(s, Stage::Verify { .. }));
    if case.installed.is_some() && (staged || !case.companions.is_empty()) {
        return Err(format!("{name}: an installed app takes no companion, unpack, copy or fixture (D811)"));
    }
    if case.installed.is_none() && (!case.blanks.is_empty() || case.steam_app.is_some() || case.no_network) {
        return Err(format!("{name}: `blank`, `steam-app` and `network` need `installed`"));
    }
    if case.no_network && case.steam_app.is_some() {
        return Err(format!(
            "{name}: a Steam game needs the Steam client's local connection; `network = none` is not for it"
        ));
    }
    for r in &case.runs {
        let exits = r.checks.iter().filter(|(c, _)| matches!(c, Check::Exit(_) | Check::TimedOut)).count();
        let effects = r.checks.len() - exits;
        if r.exe.is_empty() || exits != 1 || effects == 0 {
            return Err(format!(
                "{name}: run {}: needs an exe, one `check = exit` (or `check = timed-out`) and at least one \
                 check of the program's output or files (Task 45 item 3)",
                r.name
            ));
        }
        // The log must be complete before the run is stopped.
        if let Some((LogFrom::Seconds(start), secs)) = r.frametimes
            && start.saturating_add(secs) >= r.timeout.as_secs()
        {
            return Err(format!("{name}: run {}: the frame-time log must end before timeout-seconds", r.name));
        }
        // A log started by a step: one `log-frames`, and sleeps after it
        // that outlast the log (MangoHud writes it when it ends).
        let starts = r.steps.iter().position(|s| *s == Step::LogFrames);
        let by_step = matches!(r.frametimes, Some((LogFrom::Step, _)));
        let after: Duration = starts.map_or(Duration::ZERO, |i| {
            r.steps[i..].iter().map(|s| if let Step::Sleep(d) = s { *d } else { Duration::ZERO }).sum()
        });
        let count = r.steps.iter().filter(|s| **s == Step::LogFrames).count();
        if by_step != (count == 1) || count > 1 {
            return Err(format!(
                "{name}: run {}: `frametimes = mangohud step <seconds>` and one `log-frames` step go together",
                r.name
            ));
        }
        if let Some((LogFrom::Step, secs)) = r.frametimes
            && after <= Duration::from_secs(secs)
        {
            return Err(format!("{name}: run {}: the sleeps after `log-frames` must outlast the log", r.name));
        }
        let ends = r.steps.iter().filter(|s| **s == Step::End).count();
        if ends > 0 && (ends > 1 || r.steps.last() != Some(&Step::End) || !r.ends_by_timeout()) {
            return Err(format!("{name}: run {}: `end` is the last step of a run that ends by its timeout", r.name));
        }
        if (r.load_state.is_some() || r.save_state.is_some()) && case.profile_state.is_none() {
            return Err(format!("{name}: run {}: `load-state` and `save-state` need `profile-state`", r.name));
        }
        let launches = r.steps.iter().filter(|s| matches!(s, Step::Launch(_))).count();
        let launched = r.checks.iter().filter(|(c, _)| matches!(c, Check::LaunchedExit(..))).count();
        if launches > 1 || launched != launches {
            return Err(format!("{name}: run {}: a `launch` step needs exactly one `launched-exit` check", r.name));
        }
        // On the user's own session nothing is typed, clicked or captured
        // (D826): only sleeps, marks, the frame log and the end.
        if case.compositor.host
            && r.steps.iter().any(|s| !matches!(s, Step::Sleep(_) | Step::Mark(_) | Step::LogFrames | Step::End))
        {
            return Err(format!(
                "{name}: run {}: `compositor = host` takes only sleep, mark, log-frames and end steps",
                r.name
            ));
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
/// A local-only target runs from its installed folder, and only it does.
pub fn load_case(root: &Path, t: &Target, path: &Path) -> Result<Case> {
    let shown = path.strip_prefix(root).unwrap_or(path).display().to_string();
    let case = parse_case(&t.id, &shown, &util::read(path)?)?;
    let local = t.get("availability") == "local-only";
    if local != case.installed.is_some() {
        return Err(format!("{shown}: `installed` is for a local-only target, and a local-only target needs it"));
    }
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
        // A `wait-like` fixture is a PPM that fits the output where it is.
        for s in &r.steps {
            if let Step::Wait { screen: Screen::Like { file, at, .. } | Screen::Unlike { file, at, .. }, .. } = s {
                let bytes =
                    std::fs::read(dir.join(file)).map_err(|e| format!("{shown}: run {}: {file}: {e}", r.name))?;
                let img = Ppm::parse(&bytes).map_err(|e| format!("{shown}: run {}: {file}: {e}", r.name))?;
                let size = case.compositor.size;
                if at.0 + img.width > size.0 || at.1 + img.height > size.1 {
                    return Err(format!("{shown}: run {}: {file} at {at:?} does not fit the output", r.name));
                }
            }
        }
    }
    if !local {
        artifact(t)?;
    }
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

/// What a case downloads: the artifact and its companions; nothing for an
/// installed app.
fn downloads(t: &Target, case: &Case) -> Result<Vec<Download>> {
    if case.installed.is_some() {
        return Ok(Vec::new());
    }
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
        // A local-only target is the user's own copy (D811: Steam titles):
        // minwine never downloads it.
        if t.get("availability") == "local-only" {
            return Err(format!("targets fetch: {} is local-only; minwine never downloads it", t.id));
        }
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
fn stage(root: &Path, t: &Target, case: &Case, app: &Path) -> Result<Staged> {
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

/// A local-only target's installed folder under `steam` (D811), used in
/// place: never copied or written. The manifest's artifact must have its
/// hash; `verify` lines check more files, and every `blank` path must be a
/// file there. Returns the folder and the record of what was checked.
fn installed_app(t: &Target, case: &Case, steam: &Path) -> Result<(PathBuf, Staged)> {
    let dir = case.installed.as_deref().expect("an installed case");
    let app = steam.join("steamapps/common").join(dir);
    if !app.is_dir() {
        return Err(format!("{}: the installed folder is missing", app.display()));
    }
    let artifact = app.join(t.get("artifact"));
    let got = corpus::sha256(&artifact)?;
    if got != t.get("sha256") {
        return Err(format!("{}: sha256 {got}, the manifest pins {}", artifact.display(), t.get("sha256")));
    }
    let mut record = vec![(format!("installed {}", t.get("artifact")), artifact.display().to_string(), got)];
    for s in &case.stages {
        if let Stage::Verify { path, sha256 } = s {
            let got = corpus::sha256(&app.join(path))?;
            if got != *sha256 {
                return Err(format!("installed {path}: sha256 {got}, pin is {sha256}"));
            }
            record.push((format!("installed {path}"), String::new(), got));
        }
    }
    for b in &case.blanks {
        if !app.join(b).is_file() {
            return Err(format!("{}: `blank` names no file there", app.join(b).display()));
        }
    }
    Ok((app, record))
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

/// Environment variables, in order.
type Env = Vec<(String, String)>;
/// A launch's session environment: variables removed, then set.
type SessionEnv = (Vec<String>, Env);
/// One `[run]`'s guest and host variables (`Launcher::run_env`).
type RunEnv = (Env, Env);
/// What a run staged or checked: a name, its source and its SHA-256.
type Staged = Vec<(String, String, String)>;

/// The private user and mount namespace an installed game runs in (see the
/// module documentation), the same for both engines.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Sandbox {
    unshare: PathBuf,
    app: PathBuf,
    /// The empty read-only file bound over each blank path.
    empty: PathBuf,
    blanks: Vec<String>,
    uid: u32,
    gid: u32,
    /// A private network namespace with only a loopback that is down
    /// (`network = none`, D822, as D779's target program runs).
    no_network: bool,
}

/// The namespace's setup, run as its mapped root by `sh -c`. Arguments: the
/// app folder, the empty file, the user's uid and gid, the number of blank
/// paths, those paths, then the program and its arguments, which run as
/// the user again in a nested user namespace. Exit codes 90 to 97 name the
/// step that failed, on standard error too.
const SANDBOX_SCRIPT: &str = r#"app=$1 empty=$2 uid=$3 gid=$4 n=$5
shift 5
fail() { echo "minwine targets sandbox: $1 failed" >&2; exit "$2"; }
mount --bind "$app" "$app" && mount -o remount,bind,ro "$app" || fail "read-only $app" 90
mount -t tmpfs -o mode=755 none /dev/input || fail /dev/input 93
if [ -d /dev/bus/usb ]; then mount -t tmpfs -o mode=755 none /dev/bus/usb || fail /dev/bus/usb 94; fi
for h in /dev/hidraw*; do if [ -e "$h" ]; then mount --bind /dev/null "$h" || fail "$h" 95; fi; done
if [ -d /run/udev ]; then mount -t tmpfs -o mode=755 none /run/udev || fail /run/udev 96; fi
if [ -d /dev/snd ]; then mount -t tmpfs -o mode=755 none /dev/snd || fail /dev/snd 97; fi
while [ "$n" -gt 0 ]; do
  mount --bind "$empty" "$app/$1" && mount -o remount,bind,ro "$app/$1" || fail "blank $1" 91
  shift
  n=$((n - 1))
done
cd "$app" || fail "cd $app" 92
exec unshare --user --map-user="$uid" --map-group="$gid" "$@"
"#;

impl Sandbox {
    /// `inner` (its program, arguments and environment) inside the
    /// namespace, in the app folder.
    fn wrap(&self, inner: &Command) -> Command {
        let mut c = Command::new(&self.unshare);
        c.args(["--user", "--map-root-user", "--mount"]);
        if self.no_network {
            c.arg("--net");
        }
        c.args(["sh", "-c", SANDBOX_SCRIPT, "sh"])
            .arg(&self.app)
            .arg(&self.empty)
            .arg(self.uid.to_string())
            .arg(self.gid.to_string())
            .arg(self.blanks.len().to_string())
            .args(&self.blanks)
            .arg(inner.get_program())
            .args(inner.get_args())
            .current_dir(&self.app);
        for (k, v) in inner.get_envs() {
            match v {
                Some(v) => c.env(k, v),
                None => c.env_remove(k),
            };
        }
        c
    }
}

/// What a case asks of the host around either engine.
#[derive(Clone, Debug, Default)]
struct Host {
    sandbox: Option<Sandbox>,
    /// A Steam game's app id, and the Steam root.
    steam: Option<(String, PathBuf)>,
    /// D815's private sink instead of no audio.
    audio: bool,
}

/// How a target is started under one engine, in one run directory.
struct Launcher {
    kind: EngineKind,
    program: PathBuf,
    system32: PathBuf,
    prefix: PathBuf,
    /// The run directory, where everything the engine writes goes.
    run: PathBuf,
    /// The engine's own variables, set on the host process.
    engine_env: Vec<(String, String)>,
    /// Proton's verb.
    verb: &'static str,
    host: Host,
    /// Proton's wineserver and its environment, to stop it after a run.
    server: Option<(PathBuf, Vec<(String, String)>)>,
    metadata: Json,
}

/// The display and audio environment every launch gets: the nested
/// compositor's socket, no X11, no session bus, none of the user's MangoHud
/// settings, and no audio server; or with `audio`, the private PipeWire
/// instance whose runtime directory the compositor shares (D815).
fn session_env(runtime: &Path, display: &str, token: &str, audio: bool) -> SessionEnv {
    let mut remove: Vec<String> = m9check::DISPLAY_VARS
        .iter()
        .chain(AUDIO_VARS.iter())
        .chain(MANGOHUD_VARS.iter())
        .map(|s| s.to_string())
        .collect();
    let rt = runtime.display().to_string();
    let mut set =
        vec![("XDG_RUNTIME_DIR".to_string(), rt.clone()), ("WAYLAND_DISPLAY".to_string(), display.to_string())];
    if audio {
        // minwine is a PipeWire client itself (D1420); these reach only an
        // SDL the program or Proton brings.
        remove.extend(SDL_AUDIO_VARS.iter().map(|s| s.to_string()));
        set.push(("PIPEWIRE_RUNTIME_DIR".to_string(), rt.clone()));
        set.push(("PULSE_SERVER".to_string(), format!("unix:{rt}/no-audio")));
    } else {
        set.push(("SDL_AUDIODRIVER".to_string(), "dummy".to_string()));
        set.push(("PULSE_SERVER".to_string(), format!("unix:{rt}/no-audio")));
        set.push(("PIPEWIRE_REMOTE".to_string(), "minwine-targets-no-audio".to_string()));
    }
    set.push((MARK.to_string(), token.to_string()));
    (remove, set)
}

/// The host environment that keeps a minwine target run off the network
/// (D750 item 14): winhttp's default and automatic proxy modes read the
/// host's proxy variables (D750 item 8), so every one names a closed
/// loopback port (TCP 9, discard) and nothing bypasses it. A request a
/// program makes fails on the machine with ERROR_WINHTTP_CANNOT_CONNECT.
fn offline_proxies() -> Vec<(String, String)> {
    let closed = "http://127.0.0.1:9";
    [("http_proxy", closed), ("https_proxy", closed), ("HTTP_PROXY", closed), ("HTTPS_PROXY", closed)]
        .into_iter()
        .chain([("no_proxy", ""), ("NO_PROXY", "")])
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
}

/// Set `k` in `env`, replacing an earlier value.
fn set_var(env: &mut Vec<(String, String)>, k: &str, v: impl Into<String>) {
    let v = v.into();
    match env.iter_mut().find(|(n, _)| n == k) {
        Some(e) => e.1 = v,
        None => env.push((k.to_string(), v)),
    }
}

/// A host path as the guest names it, on drive Z: (the root on both
/// engines).
fn windows_path(p: &Path) -> String {
    format!("Z:{}", p.display()).replace('/', "\\")
}

/// The directories under the run directory that engines write into.
const RUN_DIRS: [&str; 4] = ["cache/mesa", "cache/dxvk", "shadercache", "proton-logs"];

/// Proton's environment on top of the bench adapter's `base`: everything
/// it writes stays in `run`, nothing is downloaded, and a Steam game gets
/// Steam's variables (see the module documentation).
fn proton_env(mut env: Vec<(String, String)>, run: &Path, host: &Host) -> Vec<(String, String)> {
    for (k, v) in env.iter_mut() {
        if k == "WINEDLLOVERRIDES" {
            // No target plays audio (the user's call, 2026-12-06), except into
            // the private sink, which winealsa reaches through pipewire-alsa.
            v.push_str(if host.audio { ";winepulse.drv=d" } else { ";winepulse.drv,winealsa.drv=d" });
        }
    }
    let p = |rel: &str| run.join(rel).display().to_string();
    // Proton's Wayland driver: the only display is the nested one.
    set_var(&mut env, "PROTON_ENABLE_WAYLAND", "1");
    set_var(&mut env, "STEAM_COMPAT_SHADER_PATH", p("shadercache"));
    set_var(&mut env, "PROTON_LOG", "1");
    set_var(&mut env, "PROTON_LOG_DIR", p("proton-logs"));
    set_var(&mut env, "XDG_CACHE_HOME", p("cache"));
    set_var(&mut env, "MESA_SHADER_CACHE_DIR", p("cache/mesa"));
    set_var(&mut env, "PROTONFIXES_DISABLE", "1");
    // `check_environment` drops each from the compat config when it is "0"
    // (protonfixes/upscalers.py would fetch them otherwise; fsr4 is on by
    // default).
    for k in [
        "PROTON_FSR4_UPGRADE",
        "PROTON_DLSS_UPGRADE",
        "PROTON_XESS_UPGRADE",
        "PROTON_FFX3_UPGRADE",
        "PROTON_FFX4_UPGRADE",
        "PROTON_USE_OPTISCALER",
    ] {
        set_var(&mut env, k, "0");
    }
    if let Some((app_id, root)) = &host.steam {
        for k in ["SteamAppId", "SteamGameId", "STEAM_COMPAT_APP_ID"] {
            set_var(&mut env, k, app_id.clone());
        }
        if let Some(s) = &host.sandbox {
            set_var(&mut env, "STEAM_COMPAT_INSTALL_PATH", s.app.display().to_string());
        }
        // Read only: legacycompat/ and appcache/librarycache/<appid>.
        set_var(&mut env, "STEAM_COMPAT_CLIENT_INSTALL_PATH", root.display().to_string());
    }
    env
}

/// Proton's verb: a Steam game needs Proton's steam.exe (its
/// `SteamAPI_Init` fails without it), which `waitforexitandrun` starts.
fn proton_verb(host: &Host) -> &'static str {
    if host.steam.is_some() { "waitforexitandrun" } else { "runinprefix" }
}

impl Launcher {
    fn minwine(root: &Path, run: &Path, release: bool, package: Option<&Path>, host: Host) -> Result<Launcher> {
        let (program, system32) = match package {
            // A packaged build as it is (D826): nothing is built.
            Some(p) => (p.join("bin/minwine"), p.join("guest/system32")),
            None => {
                let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
                let mut build = Command::new(&cargo);
                build.current_dir(root).args(["build", "-q", "-p", "cli"]);
                if release {
                    build.arg("--release");
                }
                util::run(&mut build)?;
                let program = root.join(if release { "target/release/minwine" } else { "target/debug/minwine" });
                (program, root.join("target/guest/system32"))
            }
        };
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
            ("package", package.map_or(Json::Null, |p| Json::str(p.display().to_string()))),
            ("sha256", Json::str(corpus::sha256(&program)?)),
            ("version", version.map_or(Json::Null, Json::Str)),
            ("system32_sha256sums_sha256", Json::str(corpus::sha256(&sums_file)?)),
            ("guest_set", guest::record_json(&system32)),
        ]);
        let mut engine_env = offline_proxies();
        // The host's Mesa shader cache stays in the run directory.
        engine_env.push(("MESA_SHADER_CACHE_DIR".into(), run.join("cache/mesa").display().to_string()));
        Ok(Launcher {
            kind: EngineKind::Minwine,
            program,
            system32,
            prefix: run.join("prefix"),
            run: run.to_path_buf(),
            engine_env,
            verb: "run",
            host,
            server: None,
            metadata,
        })
    }

    /// Proton as `cargo xtask bench` runs it, a compatibility-data
    /// directory owned by the run: the pinned GE-Proton (D101), or the
    /// Proton folder `dir` (`--proton`), used read-only.
    fn proton(root: &Path, run: &Path, dir: Option<&Path>, host: Host) -> Result<Launcher> {
        let (script, pin) = match dir {
            // Absolute: the sandbox starts it from the game folder.
            Some(d) => (std::path::absolute(d).map_err(|e| format!("{}: {e}", d.display()))?.join("proton"), None),
            None => {
                let pin = bench::pins(root)?
                    .into_iter()
                    .find(|p| p.engine == bench::Kind::Proton)
                    .ok_or("no Proton pin in tests/bench/engines.txt")?;
                (pin.program(root), Some(pin))
            }
        };
        if !script.is_file() {
            let how = if dir.is_some() {
                "--proton names a folder holding a `proton` script"
            } else {
                "run `cargo xtask bench-engines`"
            };
            return Err(format!("{} is missing; {how}", script.display()));
        }
        let version = util::read(&script.with_file_name("version"))?;
        if let Some(pin) = &pin
            && version.split_whitespace().nth(1) != Some(pin.name.as_str())
        {
            return Err(format!("proton: version file says {:?}, pin is {}", version.trim(), pin.name));
        }
        let dxvk = std::fs::read_to_string(script.with_file_name("files/lib/wine/dxvk/version")).ok();
        let engine = bench::Engine::proton(script.clone(), run);
        let env = proton_env(engine.env.clone(), run, &host);
        let verb = proton_verb(&host);
        let opt = |v: Option<&str>| v.map_or(Json::Null, Json::str);
        let metadata = Json::obj(&[
            ("name", Json::str("proton")),
            ("program", Json::str(script.display().to_string())),
            ("sha256", Json::str(corpus::sha256(&script)?)),
            ("version", Json::str(version.trim())),
            ("pin", opt(pin.as_ref().map(|p| p.name.as_str()))),
            ("pin_url", opt(pin.as_ref().map(|p| p.url.as_str()))),
            ("pin_sha512", opt(pin.as_ref().map(|p| p.sha512.as_str()))),
            ("dxvk_version", opt(dxvk.as_deref().map(str::trim))),
            ("verb", Json::str(verb)),
        ]);
        Ok(Launcher {
            kind: EngineKind::Proton,
            server: Some((engine.wineserver(), engine.server_env())),
            program: script,
            system32: PathBuf::new(),
            prefix: engine.prefix.clone(),
            run: run.to_path_buf(),
            engine_env: env,
            verb,
            host,
            metadata,
        })
    }

    /// The guest and host variables of one `[run]` whose output directory
    /// is `out`, besides the session's: the runner's (Steam's ids for
    /// minwine's guest, DXVK's log and state cache in the run directory),
    /// then the case's, no SDL audio without the private sink, MangoHud for
    /// a measured run, and the case's `host-env` last.
    fn run_env(&self, r: &Run, out: &Path) -> RunEnv {
        let dxvk = [
            ("DXVK_LOG_PATH".to_string(), windows_path(&out.join("dxvk"))),
            ("DXVK_STATE_CACHE_PATH".to_string(), windows_path(&self.run.join("cache/dxvk"))),
        ];
        let (mut guest, mut host) = (Vec::new(), Vec::new());
        match self.kind {
            EngineKind::Minwine => {
                if let Some((app_id, _)) = &self.host.steam {
                    guest.push(("SteamAppId".to_string(), app_id.clone()));
                    guest.push(("SteamGameId".to_string(), app_id.clone()));
                }
                guest.extend(dxvk);
            }
            EngineKind::Proton => host.extend(dxvk),
        }
        guest.extend(r.env.iter().cloned());
        if !self.host.audio {
            guest.push(("SDL_AUDIODRIVER".into(), "dummy".into()));
        }
        if let Some((from, secs)) = r.frametimes {
            // MangoHud 0.8.4 writes no log with `no_display` (checked with
            // vkcube, D819): the HUD stays on, FPS only and fully
            // transparent, the same small overlay pass on both engines. A
            // log started by a step is started through the control socket
            // (D822).
            let folder = out.join("mangohud").display().to_string();
            let begin = match from {
                LogFrom::Seconds(start) => format!("autostart_log={start}"),
                LogFrom::Step => format!("control={}", mangohud_control(&r.name)),
            };
            host.push(("MANGOHUD".into(), "1".into()));
            host.push((
                "MANGOHUD_CONFIG".into(),
                format!("fps_only,alpha=0,background_alpha=0,{begin},log_duration={secs},output_folder={folder}"),
            ));
            host.push(("MANGOHUD_CONFIGFILE".into(), self.run.join("mangohud.conf").display().to_string()));
        }
        host.extend(r.host_env.iter().cloned());
        (guest, host)
    }

    /// The command for `exe` (a path under `app`) with `args`: the engine's
    /// own variables, then the session's, then `host`, in the sandbox of an
    /// installed game.
    fn command(&self, app: &Path, exe: &str, args: &[String], (guest, host): &RunEnv, session: &SessionEnv) -> Command {
        let mut cmd = Command::new(&self.program);
        match self.kind {
            EngineKind::Minwine => {
                cmd.arg("run");
                if self.host.steam.is_some() {
                    cmd.arg("--steam");
                }
                cmd.args(["--console=none", "--prefix"]).arg(&self.prefix).arg("--system32").arg(&self.system32);
                for (k, v) in guest {
                    cmd.arg("--env").arg(format!("{k}={v}"));
                }
            }
            EngineKind::Proton => {
                cmd.arg(self.verb);
                cmd.envs(guest.iter().map(|(k, v)| (k, v)));
            }
        }
        cmd.arg(app.join(exe)).args(args).current_dir(app).envs(self.engine_env.iter().map(|(k, v)| (k, v)));
        self.finish(cmd, session, host)
    }

    /// The session's variables and `host` on `cmd`, in the sandbox of an
    /// installed game.
    fn finish(&self, mut cmd: Command, session: &SessionEnv, host: &[(String, String)]) -> Command {
        apply(&mut cmd, session);
        if self.host.steam.is_some() {
            // The Steam overlay's preload, should the caller have it.
            cmd.env_remove("LD_PRELOAD");
        }
        cmd.envs(host.iter().map(|(k, v)| (k, v)));
        match &self.host.sandbox {
            Some(s) => s.wrap(&cmd),
            None => cmd,
        }
    }

    /// Proton creates its prefix on its first launch; that happens before
    /// any run, bounded and logged.
    fn prepare(&self, out: &Path, env: &SessionEnv) -> Result<()> {
        std::fs::create_dir_all(&self.prefix).map_err(|e| e.to_string())?;
        if self.kind != EngineKind::Proton {
            return Ok(());
        }
        let client = self.prefix.parent().expect("compatdata has a parent").join("client");
        std::fs::create_dir_all(client).map_err(|e| e.to_string())?;
        let mut cmd = Command::new(&self.program);
        cmd.args(["runinprefix", "cmd", "/c", "exit"]).envs(self.engine_env.iter().map(|(k, v)| (k, v)));
        let mut cmd = self.finish(cmd, env, &[]);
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

/// Wine's server directory for the prefix `pfx`: `/tmp/.wine-<uid>/
/// server-<st_dev>-<st_ino>` in hex. Its wineserver leaves the directory
/// (holding its `lock`) when it exits; the runner removes it after
/// stopping the server, as the prefix it names is the run's own.
fn wine_server_dir(pfx: &Path) -> Option<PathBuf> {
    use std::os::unix::fs::MetadataExt;
    let m = std::fs::metadata(pfx).ok()?;
    let uid = std::fs::metadata("/proc/self").ok()?.uid();
    Some(PathBuf::from(format!("/tmp/.wine-{uid}/server-{:x}-{:x}", m.dev(), m.ino())))
}

/// Remove `dir` if it holds nothing but Wine's `lock` (and a stale
/// `socket`); a description of it when it stays.
fn remove_server_dir(dir: &Path) -> Option<String> {
    let names: Vec<String> =
        std::fs::read_dir(dir).ok()?.flatten().filter_map(|e| e.file_name().into_string().ok()).collect();
    if names.iter().all(|n| n == "lock" || n == "socket") {
        for n in &names {
            let _ = std::fs::remove_file(dir.join(n));
        }
        if std::fs::remove_dir(dir).is_ok() {
            return None;
        }
    }
    Some(format!("wineserver directory {} ({})", dir.display(), names.join(" ")))
}

fn apply(cmd: &mut Command, env: &SessionEnv) {
    for k in &env.0 {
        cmd.env_remove(k);
    }
    cmd.envs(env.1.iter().map(|(k, v)| (k, v)));
}

// ------------------------------------------------------------ screen tests

/// A `wait-like` reference's pixel of this colour (magenta) is not
/// compared (D822).
pub const MASKED: [u8; 3] = [255, 0, 255];

/// A binary PPM image (`P6`, samples up to 255), as `grim -t ppm` writes
/// it and as `wait-like` fixtures are kept (D822).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ppm {
    pub width: u32,
    pub height: u32,
    /// RGB, row by row.
    pub rgb: Vec<u8>,
}

impl Ppm {
    pub fn parse(bytes: &[u8]) -> std::result::Result<Ppm, String> {
        // The magic, width, height and maximum: four tokens separated by
        // whitespace (and `#` comments), then one whitespace byte.
        let mut fields = Vec::new();
        let mut i = 0;
        while fields.len() < 4 {
            while i < bytes.len() && (bytes[i].is_ascii_whitespace() || bytes[i] == b'#') {
                if bytes[i] == b'#' {
                    while i < bytes.len() && bytes[i] != b'\n' {
                        i += 1;
                    }
                } else {
                    i += 1;
                }
            }
            let begin = i;
            while i < bytes.len() && !bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            if begin == i {
                return Err("not a binary PPM: the header ends early".into());
            }
            fields.push(String::from_utf8_lossy(&bytes[begin..i]).into_owned());
        }
        let n = |s: &str| s.parse::<u32>().ok().filter(|v| *v > 0);
        let (Some(width), Some(height), Some(255)) = (n(&fields[1]), n(&fields[2]), n(&fields[3])) else {
            return Err(format!("not a binary PPM with samples up to 255: {fields:?}"));
        };
        if fields[0] != "P6" {
            return Err(format!("not a binary PPM: magic {:?}", fields[0]));
        }
        let rgb = bytes.get(i + 1..).unwrap_or_default();
        let want = width as usize * height as usize * 3;
        if rgb.len() != want {
            return Err(format!("{width}x{height} needs {want} bytes of samples, the file has {}", rgb.len()));
        }
        Ok(Ppm { width, height, rgb: rgb.to_vec() })
    }

    /// The image as a binary PPM file.
    #[cfg(test)]
    pub fn bytes(&self) -> Vec<u8> {
        let mut b = format!("P6\n{} {}\n255\n", self.width, self.height).into_bytes();
        b.extend_from_slice(&self.rgb);
        b
    }

    /// The mean absolute difference of this image's samples from those of
    /// `reference`, an image of the same size (0 to 255). The reference's
    /// [`MASKED`] pixels are left out: they mark what may change, such as a
    /// moving background behind a menu's text.
    pub fn difference(&self, reference: &Ppm) -> std::result::Result<f64, String> {
        if (self.width, self.height) != (reference.width, reference.height) {
            return Err(format!(
                "a {}x{} capture against a {}x{} reference",
                self.width, self.height, reference.width, reference.height
            ));
        }
        let (mut sum, mut n) = (0u64, 0u64);
        for (a, r) in self.rgb.as_chunks::<3>().0.iter().zip(reference.rgb.as_chunks::<3>().0) {
            if *r != MASKED {
                sum += a.iter().zip(r).map(|(x, y)| u64::from(x.abs_diff(*y))).sum::<u64>();
                n += 3;
            }
        }
        if n == 0 {
            return Err("the reference is masked whole".into());
        }
        Ok(sum as f64 / n as f64)
    }

    /// The mean luma, BT.601 weights (0 to 255).
    pub fn luma(&self) -> f64 {
        let sum: f64 = self
            .rgb
            .as_chunks::<3>()
            .0
            .iter()
            .map(|p| 0.299 * f64::from(p[0]) + 0.587 * f64::from(p[1]) + 0.114 * f64::from(p[2]))
            .sum();
        sum / (self.width as f64 * self.height as f64)
    }
}

/// A screen test's value for a capture, and whether it holds.
fn screen_value(screen: &Screen, img: &Ppm, reference: Option<&Ppm>) -> std::result::Result<(f64, bool), String> {
    match screen {
        Screen::Like { max, .. } => {
            let d = img.difference(reference.ok_or("no reference image")?)?;
            Ok((d, d <= f64::from(*max)))
        }
        Screen::Unlike { min, .. } => {
            let d = img.difference(reference.ok_or("no reference image")?)?;
            Ok((d, d > f64::from(*min)))
        }
        Screen::Luma { above, level, .. } => {
            let l = img.luma();
            Ok((l, if *above { l > f64::from(*level) } else { l < f64::from(*level) }))
        }
    }
}

/// A time mark of a run (D822): a `mark` step, a `wait-like` or
/// `wait-luma` match or `log-frames`, in ms since the launch.
#[derive(Clone, Debug, PartialEq)]
pub struct Mark {
    pub name: String,
    /// When the step ran; for a wait, when the matching capture started.
    pub ms: u64,
    /// For a wait, when the poll before the match started: the screen
    /// changed between the two.
    pub previous_ms: Option<u64>,
    pub detail: String,
}

// ------------------------------------------------------------ execution

/// How steps reach the run's own sway (D733): its socket for
/// `wait-window`, the input and capture tools found on `PATH`, and the
/// environment that points them at that instance only.
#[derive(Debug, Default)]
pub struct Input {
    /// The Wayland socket's path.
    pub socket: Option<PathBuf>,
    /// Variables removed from, then set on, every tool's environment.
    pub remove: Vec<String>,
    pub env: Vec<(String, String)>,
    /// The IPC socket, for `swaymsg -s`.
    pub ipc: PathBuf,
    pub swaymsg: Option<PathBuf>,
    pub grim: Option<PathBuf>,
    /// More than one output (D824): a whole capture takes every output, at
    /// a quarter of the layout's size.
    pub layout: bool,
}

/// How long one input or capture tool may run.
const TOOL_LIMIT: Duration = Duration::from_secs(10);
/// How long the seat may take to show the held keyboard.
const HOLD_LIMIT: Duration = Duration::from_secs(10);
/// The pause after each key event the virtual keyboard sends.
const KEY_PAUSE: Duration = Duration::from_millis(15);

/// The input devices a run holds on the seat while it runs. sway's
/// headless backend has none, and a client binds `wl_keyboard` or
/// `wl_pointer` only once the seat has that capability (D734). So a run
/// with `key` or `text` steps holds xtask's virtual keyboard, which also
/// types them, and a run with `click` steps holds a virtual pointer; both
/// are taken before the program starts and dropped when it has ended.
#[derive(Default)]
struct Holds {
    keyboard: Option<wayland::Keyboard>,
    _pointer: Option<wayland::PointerHold>,
}

/// The seat's `capabilities` from `swaymsg -r -t get_seats`.
fn seat_capabilities(json: &str) -> Option<u32> {
    let compact: String = json.chars().filter(|c| !c.is_whitespace()).collect();
    let at = compact.find(&format!("\"name\":\"{}\"", sway::SEAT))?;
    let rest = &compact[at..];
    let v = rest.split_once("\"capabilities\":")?.1;
    v.split(|c: char| !c.is_ascii_digit()).next()?.parse().ok()
}
/// The virtual keyboard's events for a `key` or `text` step.
fn key_events(s: &Step) -> std::result::Result<Vec<wayland::KeyEvent>, String> {
    match s {
        Step::Key(combos) => {
            let mut ev = Vec::new();
            for c in combos {
                ev.extend(wayland::combo_events(c)?);
            }
            Ok(ev)
        }
        Step::Text(t) => wayland::text_events(t),
        _ => Err(format!("{} is not a key step", step_text(s))),
    }
}

/// Append `line` to the run's input log.
fn log_line(log: &Path, line: &str) {
    use std::io::Write as _;
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(log) {
        let _ = writeln!(f, "{line}");
    }
}

impl Input {
    fn tool(&self, name: &str) -> Option<&PathBuf> {
        match name {
            "swaymsg" => self.swaymsg.as_ref(),
            "grim" => self.grim.as_ref(),
            _ => None,
        }
    }

    /// Run one tool, bounded, with the run's mark; its output is appended
    /// to `log`.
    fn run(&self, name: &str, args: &[String], token: &str, log: &Path) -> std::result::Result<String, String> {
        let program = self.tool(name).ok_or_else(|| format!("{name} is not on PATH"))?;
        let mut cmd = Command::new(program);
        cmd.args(args);
        for k in &self.remove {
            cmd.env_remove(k);
        }
        let file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(log)
            .map_err(|e| format!("{}: {e}", log.display()))?;
        {
            use std::io::Write as _;
            let mut f = &file;
            let _ = writeln!(f, "$ {name} {}", args.join(" "));
        }
        cmd.envs(self.env.iter().map(|(k, v)| (k, v)))
            .env(MARK, token)
            .stdin(Stdio::null())
            .stdout(file.try_clone().map_err(|e| e.to_string())?)
            .stderr(file)
            .process_group(0);
        let mut child = cmd.spawn().map_err(|e| format!("{name}: {e}"))?;
        match conformance::run_bounded(&mut child, TOOL_LIMIT)? {
            Ended::Exit(0) => Ok(format!("{name} {}", args.join(" "))),
            other => Err(format!("{name} {} ended {other}", args.join(" "))),
        }
    }

    /// Take the devices `steps` need (see [`Holds`]).
    fn hold(&self, steps: &[Step], token: &str, log: &Path) -> std::result::Result<Holds, String> {
        let mut holds = Holds::default();
        if steps.iter().any(|s| matches!(s, Step::Click(..)))
            && let Some(socket) = &self.socket
        {
            holds._pointer = Some(wayland::hold_pointer(socket, HOLD_LIMIT)?);
        }
        if steps.iter().any(|s| matches!(s, Step::Key(_) | Step::Text(_))) {
            let socket = self.socket.as_ref().ok_or("no compositor for the virtual keyboard")?;
            log_line(log, "# virtual keyboard: zwp_virtual_keyboard_v1, US keymap, keycodes = evdev + 8 (D734)");
            holds.keyboard = Some(wayland::Keyboard::hold(socket, HOLD_LIMIT)?);
            // Wait until the seat shows the keyboard (capability bit 2).
            let start = Instant::now();
            loop {
                let args =
                    ["-s".to_string(), self.ipc.display().to_string(), "-r".into(), "-t".into(), "get_seats".into()];
                let caps = self.output("swaymsg", &args, token).ok().and_then(|j| seat_capabilities(&j));
                if caps.is_some_and(|c| c & 2 != 0) {
                    break;
                }
                if start.elapsed() > HOLD_LIMIT {
                    return Err(format!(
                        "the held virtual keyboard did not reach {} (capabilities {caps:?})",
                        sway::SEAT
                    ));
                }
                std::thread::sleep(Duration::from_millis(50));
            }
        }
        Ok(holds)
    }

    /// A tool's standard output, bounded by `output()`'s own wait.
    fn output(&self, name: &str, args: &[String], token: &str) -> std::result::Result<String, String> {
        let program = self.tool(name).ok_or_else(|| format!("{name} is not on PATH"))?;
        let mut cmd = Command::new(program);
        cmd.args(args);
        for k in &self.remove {
            cmd.env_remove(k);
        }
        let out = cmd
            .envs(self.env.iter().map(|(k, v)| (k, v)))
            .env(MARK, token)
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()
            .map_err(|e| format!("{name}: {e}"))?;
        if out.status.success() {
            Ok(String::from_utf8_lossy(&out.stdout).into_owned())
        } else {
            Err(format!("{name} ended {}", out.status))
        }
    }

    fn swaymsg(&self, command: &str, token: &str, log: &Path) -> std::result::Result<String, String> {
        let args = ["-s".to_string(), self.ipc.display().to_string(), command.to_string()];
        self.run("swaymsg", &args, token, log)
    }

    /// Capture `region` of the output at 1/`scale` of its size as a PPM
    /// into `file`, and read it (D822).
    fn grab(&self, region: Region, scale: u32, file: &Path, token: &str) -> std::result::Result<Ppm, String> {
        let log = file.with_file_name("input.log");
        let (x, y, w, h) = region;
        // A region, not `-o` as well: grim takes one or the other.
        let mut args = vec!["-t".to_string(), "ppm".into(), "-g".into(), format!("{x},{y} {w}x{h}")];
        if scale != 1 {
            args.extend(["-s".to_string(), format!("{}", 1.0 / f64::from(scale))]);
        }
        args.push(file.display().to_string());
        self.run("grim", &args, token, &log)?;
        Ppm::parse(&std::fs::read(file).map_err(|e| format!("{}: {e}", file.display()))?)
    }

    /// Perform an input or capture step; `out` is the run's directory.
    fn step(&self, s: &Step, token: &str, out: &Path) -> std::result::Result<String, String> {
        let log = out.join("input.log");
        match s {
            Step::Click(x, y, b) => {
                let seat = sway::SEAT;
                self.swaymsg(&format!("seat {seat} cursor set {x} {y}"), token, &log)?;
                self.swaymsg(&format!("seat {seat} cursor press {}", b.sway()), token, &log)?;
                std::thread::sleep(Duration::from_millis(50));
                self.swaymsg(&format!("seat {seat} cursor release {}", b.sway()), token, &log)?;
                Ok(format!("seat {seat} cursor set {x} {y}, press and release {}", b.sway()))
            }
            Step::Capture { name, region } => {
                let file = out.join(format!("capture-{name}.png"));
                // grim takes an output or a region, not both; the one
                // output is at 0,0 with scale 1, so a region is in its
                // pixels (D822).
                let mut args = match region {
                    Some((x, y, w, h)) => vec!["-g".to_string(), format!("{x},{y} {w}x{h}")],
                    None if self.layout => vec!["-s".to_string(), "0.25".to_string()],
                    None => vec!["-o".to_string(), sway::OUTPUT.to_string()],
                };
                args.push(file.display().to_string());
                self.run("grim", &args, token, &log)?;
                let hash = corpus::sha256(&file).map_err(|e| e.to_string())?;
                Ok(format!("{} sha256 {hash}", file.file_name().unwrap_or_default().to_string_lossy()))
            }
            _ => Err(format!("{} is not an input step", step_text(s))),
        }
    }
}

/// What a run needs besides its case: where it runs and how to launch.
pub struct Exec<'a> {
    pub app: &'a Path,
    /// The directory whose processes belong to the run (the app's, or for
    /// an installed game the run directory, never the user's game folder).
    pub scope: &'a Path,
    pub out: &'a Path,
    pub token: &'a str,
    /// The run's sway: `wait-window`'s socket and the input tools.
    pub input: &'a Input,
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
    /// A step needs a host tool that is missing; the program was not started.
    NotRun,
}

impl Status {
    pub fn name(&self) -> &'static str {
        match self {
            Status::Pass => "pass",
            Status::Fail => "fail",
            Status::Timeout => "timeout",
            Status::Error => "error",
            Status::NotRun => "not-run",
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
    /// A measured run's frame times.
    pub frametimes: Option<FrameStats>,
    /// The run's time marks (D822).
    pub marks: Vec<Mark>,
    /// The profile state loaded before the launch and kept after it (D822).
    pub state: Vec<String>,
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

/// The lookup-miss logs a run keeps (D745): the run's program's and a
/// `launch` step's.
const MISSES: &str = "lookup-misses";
const LAUNCHED_MISSES: &str = "launched-lookup-misses";

/// `cmd` with minwine's lookup-miss log (D745) in `dir`, by an absolute
/// path; other engines ignore the variable.
fn with_miss_log(mut cmd: Command, dir: &Path, name: &str) -> Command {
    let path = std::path::absolute(dir.join(name)).unwrap_or_else(|_| dir.join(name));
    cmd.env("MINWINE_LOOKUP_MISSES", path);
    cmd
}

fn spawn(mut cmd: Command, x: &Exec, out: &Path, err: &Path) -> Result<Child> {
    let create = |p: &Path| std::fs::File::create(p).map_err(|e| format!("{}: {e}", p.display()));
    cmd.env(MARK, x.token).stdin(Stdio::null()).stdout(create(out)?).stderr(create(err)?).process_group(0);
    cmd.spawn().map_err(|e| format!("launch failed: {e}"))
}

fn step_text(s: &Step) -> String {
    match s {
        Step::Sleep(d) => format!("sleep {}", d.as_millis()),
        Step::WaitWindow { title, limit } => format!("wait-window {title} {}", limit.as_secs()),
        Step::Launch(a) => format!("launch {}", a.join(" ")),
        Step::Key(k) => format!("key {}", k.join(" ")),
        Step::Text(t) => format!("text {t}"),
        Step::Click(x, y, b) => format!("click {x} {y} {}", b.name()),
        Step::Capture { name, region: None } => format!("capture {name}"),
        Step::Capture { name, region: Some((x, y, w, h)) } => format!("capture {name} {x} {y} {w} {h}"),
        Step::Mark(name) => format!("mark {name}"),
        Step::Wait { name, screen: Screen::Like { file, at, max }, limit } => {
            format!("wait-like {name} {file} {} {} {max} {}", at.0, at.1, limit.as_secs())
        }
        Step::Wait { name, screen: Screen::Unlike { file, at, min }, limit } => {
            format!("wait-unlike {name} {file} {} {} {min} {}", at.0, at.1, limit.as_secs())
        }
        Step::Wait { name, screen: Screen::Luma { region: (x, y, w, h), above, level }, limit } => {
            let way = if *above { "above" } else { "below" };
            format!("wait-luma {name} {way} {level} {x} {y} {w} {h} {}", limit.as_secs())
        }
        Step::LogFrames => "log-frames".into(),
        Step::End => "end".into(),
    }
}

/// A matched line for a report: at most 100 characters.
fn short(line: &str) -> String {
    match line.char_indices().nth(100) {
        Some((at, _)) => format!("{}...", &line[..at]),
        None => line.to_string(),
    }
}

fn lines(bytes: &[u8]) -> Vec<String> {
    String::from_utf8_lossy(bytes).lines().map(|l| l.trim_end_matches('\r').to_string()).collect()
}

/// The run's results a check is judged against.
struct Results<'a> {
    ended: &'a Ended,
    stdout: &'a [u8],
    stderr: &'a [u8],
    app: &'a Path,
    fixtures: &'a Path,
    /// The run's own output directory.
    out: &'a Path,
    launched: Option<&'a (Ended, Duration)>,
}

/// Judge one check against the run's results.
fn judge(c: &Check, r: &Results) -> (bool, String) {
    let Results { ended, stdout, stderr, app, fixtures, out, launched } = *r;
    let stream = |s: &Stream| lines(if *s == Stream::Stdout { stdout } else { stderr });
    let file = |p: &str| std::fs::read(app.join(p)).map_err(|e| format!("{p}: {e}"));
    match c {
        Check::Exit(code) => (*ended == Ended::Exit(*code), format!("ended {ended}")),
        Check::TimedOut => (matches!(ended, Ended::TimedOut(_)), format!("ended {ended}")),
        Check::Line(s, g) => match stream(s).into_iter().find(|l| util::glob(g, l)) {
            Some(l) => (true, format!("line {:?}", short(&l))),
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
                Some(l) => (true, format!("line {:?}", short(&l))),
                None => (false, "no matching line".into()),
            },
            Err(e) => (false, e),
        },
        Check::LaunchedExit(code, within) => match launched {
            Some((e, t)) => (*e == Ended::Exit(*code) && t <= within, format!("ended {e} after {} ms", t.as_millis())),
            None => (false, "the launched process did not end".into()),
        },
        Check::OutputLine(p, g) => match std::fs::read(out.join(p)) {
            Ok(b) => match lines(&b).into_iter().find(|l| util::glob(g, l)) {
                Some(l) => (true, format!("line {:?}", short(&l))),
                None => (false, "no matching line".into()),
            },
            Err(e) => (false, format!("{p}: {e}")),
        },
    }
}

/// Send `signal` (`-TERM`, `-KILL`) to exactly these processes.
fn signal_exact(pids: &[u32], signal: &str) {
    for pid in pids {
        let _ = Command::new("kill").args([signal, &pid.to_string()]).stderr(Stdio::null()).status();
    }
}

/// Stop a run that reached its timeout and ends by it: SIGTERM to its
/// process group, [`STOP_GRACE`] for the program to go, then SIGKILL to
/// what is left of the group and the program.
fn stop_group(child: &mut Child, pgid: u32) {
    signal_exact(&conformance::group_members(pgid), "-TERM");
    let until = Instant::now() + STOP_GRACE;
    while Instant::now() < until && !conformance::group_members(pgid).is_empty() {
        std::thread::sleep(Duration::from_millis(50));
    }
    conformance::kill_exact(&conformance::group_members(pgid));
    let _ = child.kill();
    let _ = child.wait();
}

/// Run one `[run]` section: start the program, perform its steps, wait
/// for it within its timeout, sweep what it left, and judge its checks.
pub fn execute(run: &Run, fixtures: &Path, x: &Exec) -> Result<Outcome> {
    let out = x.out.join(&run.name);
    std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
    // A step whose tool is missing: the run is not started (D733).
    let missing: BTreeSet<&str> =
        run.steps.iter().filter_map(Step::tool).filter(|t| x.input.tool(t).is_none()).collect();
    if !missing.is_empty() {
        let names: Vec<&str> = missing.into_iter().collect();
        let why = format!("not run: {} not on PATH (D733); the program was not started", names.join(", "));
        return Ok(Outcome {
            name: run.name.clone(),
            status: Status::NotRun,
            ended: "not started".into(),
            steps: vec![(String::new(), Err(why))],
            checks: Vec::new(),
            leaked: Vec::new(),
            frametimes: None,
            marks: Vec::new(),
            state: Vec::new(),
        });
    }
    let mut holds = match x.input.hold(&run.steps, x.token, &out.join("input.log")) {
        Ok(h) => h,
        Err(e) => {
            let leaked = sweep(x.scope, &[], x.token);
            return Ok(Outcome {
                name: run.name.clone(),
                status: Status::Error,
                ended: "not started".into(),
                steps: vec![("hold input devices".into(), Err(e))],
                checks: Vec::new(),
                leaked,
                frametimes: None,
                marks: Vec::new(),
                state: Vec::new(),
            });
        }
    };
    let (out_path, err_path) = (out.join("stdout"), out.join("stderr"));
    let start = Instant::now();
    let deadline = start + run.timeout;
    let mut child = spawn(with_miss_log((x.command)(&run.args), &out, MISSES), x, &out_path, &err_path)?;
    let pgid = child.id();
    let mut launched: Option<Launched> = None;
    let mut steps = Vec::new();
    let mut marks = Vec::new();
    let mut stopped: Option<Status> = None;
    let mut end_now = false;
    // The engine's threads sampled over a log a step started (D827).
    let mut sampler: Option<std::thread::JoinHandle<CpuWindow>> = None;
    for s in &run.steps {
        let left = deadline.saturating_duration_since(Instant::now());
        let r: std::result::Result<String, String> = match s {
            Step::Sleep(d) => {
                // The launched process is polled meanwhile, so its end is timed.
                let until = Instant::now() + (*d).min(left);
                while Instant::now() < until {
                    if let Some(l) = launched.as_mut() {
                        l.poll();
                    }
                    std::thread::sleep(Duration::from_millis(10).min(until.saturating_duration_since(Instant::now())));
                }
                Ok(String::new())
            }
            Step::WaitWindow { title, limit } => match &x.input.socket {
                // In one-second rounds, so a program that ends first ends the wait.
                Some(sock) => {
                    let until = Instant::now() + (*limit).min(left);
                    loop {
                        let round = until.saturating_duration_since(Instant::now()).min(Duration::from_secs(1));
                        match wayland::wait_window(sock, &|t| util::glob(title, &t.title), round) {
                            Ok(t) => break Ok(format!("window {:?} ({})", t.title, t.app_id)),
                            Err(e) if Instant::now() >= until => {
                                break Err(format!(
                                    "no matching window within {} s (last round: {e})",
                                    limit.as_secs()
                                ));
                            }
                            Err(e) => {
                                if let Ok(Some(st)) = child.try_wait() {
                                    break Err(format!("the program ended ({st}) before a matching window; {e}"));
                                }
                                std::thread::sleep(Duration::from_millis(50));
                            }
                        }
                    }
                }
                None => Err("no compositor".into()),
            },
            Step::Launch(args) => {
                let (o, e) = (out.join("launched-stdout"), out.join("launched-stderr"));
                spawn(with_miss_log((x.command)(args), &out, LAUNCHED_MISSES), x, &o, &e).map(|c| {
                    let pgid = c.id();
                    launched = Some(Launched { child: c, pgid, start: Instant::now(), ended: None });
                    String::new()
                })
            }
            Step::Key(_) | Step::Text(_) => {
                let log = out.join("input.log");
                match (holds.keyboard.as_mut(), key_events(s)) {
                    (Some(kb), Ok(ev)) => {
                        let text = format!("{}: {}", step_text(s), wayland::describe(&ev));
                        log_line(&log, &format!("$ keyboard {text}"));
                        kb.send(&ev, KEY_PAUSE, TOOL_LIMIT).map(|()| text)
                    }
                    (None, _) => Err("no virtual keyboard held".into()),
                    (_, Err(e)) => Err(e),
                }
            }
            Step::Click(..) | Step::Capture { .. } => x.input.step(s, x.token, &out),
            Step::Mark(name) => {
                let ms = millis(start.elapsed());
                marks.push(Mark { name: name.clone(), ms, previous_ms: None, detail: String::new() });
                Ok(format!("{ms} ms after the launch"))
            }
            Step::Wait { name, screen, limit } => {
                match wait_screen(name, screen, (*limit).min(left), x, &out, fixtures, start, &mut child) {
                    Ok(m) => {
                        let detail = m.detail.clone();
                        marks.push(m);
                        Ok(detail)
                    }
                    Err(e) => Err(e),
                }
            }
            Step::End => {
                end_now = true;
                Ok(format!("{} ms after the launch: stopped as at the timeout", millis(start.elapsed())))
            }
            Step::LogFrames => {
                let ms = millis(start.elapsed());
                log_frames(&run.name).map(|d| {
                    if let Some((LogFrom::Step, secs)) = run.frametimes {
                        sampler = Some(sample_window(x.token.to_string(), Duration::from_secs(secs)));
                    }
                    let detail = format!("{ms} ms after the launch: {d}");
                    marks.push(Mark { name: "log-frames".into(), ms, previous_ms: None, detail: d });
                    detail
                })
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
    // The steps after `log-frames` outlast the log (`case` checks it), so
    // the sampler has its second sample by now unless the run ended early.
    let cpu = match sampler {
        Some(h) if stopped.is_none() => h.join().ok(),
        _ => None,
    };
    let ended = if stopped.is_some() {
        // A program that already ended keeps its own status.
        if let Ok(Some(st)) = child.try_wait() {
            use std::os::unix::process::ExitStatusExt;
            match st.code() {
                Some(c) => Ended::Exit(c),
                None => Ended::Signal(st.signal().unwrap_or(0)),
            }
        } else {
            let _ = child.kill();
            let _ = child.wait();
            Ended::Signal(9)
        }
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
            // An `end` step ends the run as its timeout would, now.
            if end_now || Instant::now() >= deadline {
                if run.ends_by_timeout() {
                    stop_group(&mut child, pgid);
                } else {
                    let _ = child.kill();
                    let _ = child.wait();
                }
                break Ended::TimedOut(if end_now { start.elapsed() } else { run.timeout });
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
    drop(holds);
    (x.after)();
    let mut groups = vec![pgid];
    groups.extend(launched.as_ref().map(|l| l.pgid));
    let leaked = sweep(x.scope, &groups, x.token);
    let stdout = std::fs::read(&out_path).unwrap_or_default();
    let stderr = std::fs::read(&err_path).unwrap_or_default();
    let results = Results {
        ended: &ended,
        stdout: &stdout,
        stderr: &stderr,
        app: x.app,
        fixtures,
        out: &out,
        launched: launched.as_ref().and_then(|l| l.ended.as_ref()),
    };
    let mut checks = Vec::new();
    for (c, text) in &run.checks {
        let (ok, detail) = judge(c, &results);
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
    // A measured run holds only with its frame times.
    let mut frametimes = None;
    if let Some((from, secs)) = run.frametimes {
        let from = match from {
            LogFrom::Seconds(s) => s.to_string(),
            LogFrom::Step => "step".into(),
        };
        let text = format!("frametimes = mangohud {from} {secs}");
        match mangohud_stats(&out.join("mangohud")) {
            Ok(mut f) => {
                if let Some(w) = &cpu {
                    let (deltas, lost) = threadcpu::window(&w.start, &w.end);
                    let t = threadcpu::totals(&deltas, f.frames, w.seconds);
                    (f.cpu_ms_per_frame, f.engine_cores, f.top_thread_ms) =
                        (t.ms_per_frame, t.cores, t.top_ms_per_frame);
                    let _ =
                        std::fs::write(out.join("threads.tsv"), threadcpu::table(&deltas, lost, f.frames, w.seconds));
                }
                checks.push((text, true, f.summary()));
                frametimes = Some(f);
            }
            Err(e) => checks.push((text, false, e)),
        }
    }
    let status = match stopped {
        Some(s) => s,
        None if matches!(ended, Ended::TimedOut(_)) && !run.ends_by_timeout() => Status::Timeout,
        None if checks.iter().all(|c| c.1) && leaked.is_empty() => Status::Pass,
        None => Status::Fail,
    };
    Ok(Outcome {
        name: run.name.clone(),
        status,
        ended: ended.to_string(),
        steps,
        checks,
        leaked,
        frametimes,
        marks,
        state: Vec::new(),
    })
}

/// Two samples of the engine's threads (D827), `seconds` apart.
struct CpuWindow {
    start: Vec<threadcpu::Sample>,
    end: Vec<threadcpu::Sample>,
    seconds: f64,
}

/// Samples the threads of the processes marked `token` now and `log` later,
/// on a thread of its own, so the run's steps go on meanwhile.
fn sample_window(token: String, log: Duration) -> std::thread::JoinHandle<CpuWindow> {
    let (t0, start) = threadcpu::snapshot(&marked(&token));
    std::thread::spawn(move || {
        std::thread::sleep(log.saturating_sub(t0.elapsed()));
        let (t1, end) = threadcpu::snapshot(&marked(&token));
        CpuWindow { start, end, seconds: (t1 - t0).as_secs_f64() }
    })
}

fn millis(d: Duration) -> u64 {
    u64::try_from(d.as_millis()).unwrap_or(u64::MAX)
}

/// Poll the output every [`POLL`] within `limit`, while `child` runs, until
/// it shows `screen` (D822). The matching capture is kept as
/// `capture-<name>.ppm`; when none matched, the last as
/// `capture-<name>-last.ppm`. The mark's time is when the matching
/// capture started, in ms since `start` (the launch).
#[allow(clippy::too_many_arguments)]
fn wait_screen(
    name: &str,
    screen: &Screen,
    limit: Duration,
    x: &Exec,
    out: &Path,
    fixtures: &Path,
    start: Instant,
    child: &mut Child,
) -> std::result::Result<Mark, String> {
    let (region, scale, reference) = match screen {
        Screen::Like { file, at, .. } | Screen::Unlike { file, at, .. } => {
            let path = fixtures.join(file);
            let r = Ppm::parse(&std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?)
                .map_err(|e| format!("{file}: {e}"))?;
            ((at.0, at.1, r.width, r.height), 1, Some(r))
        }
        Screen::Luma { region, .. } => (*region, LUMA_SCALE, None),
    };
    let poll = out.join(format!("poll-{name}.ppm"));
    let keep = |suffix: &str| {
        let _ = std::fs::rename(&poll, out.join(format!("capture-{name}{suffix}.ppm")));
    };
    let until = Instant::now() + limit;
    let (mut polls, mut previous, mut grim, mut grim_max) = (0u32, None, Duration::ZERO, Duration::ZERO);
    loop {
        let t0 = Instant::now();
        let img = x.input.grab(region, scale, &poll, x.token)?;
        let took = t0.elapsed();
        polls += 1;
        grim += took;
        grim_max = grim_max.max(took);
        let (value, holds) = screen_value(screen, &img, reference.as_ref())?;
        let ms = millis(t0.duration_since(start));
        let timing = format!(
            "value {value:.1}, {polls} polls {} ms apart, grim {} ms mean and {} ms at most",
            POLL.as_millis(),
            grim.as_millis() / u128::from(polls),
            grim_max.as_millis()
        );
        if holds {
            keep("");
            let before = previous.map_or("none".to_string(), |p: u64| format!("{p} ms"));
            let detail = format!("matched at {ms} ms after the launch (the poll before: {before}); {timing}");
            return Ok(Mark { name: name.to_string(), ms, previous_ms: previous, detail });
        }
        previous = Some(ms);
        if let Ok(Some(st)) = child.try_wait() {
            keep("-last");
            return Err(format!("the program ended ({st}) before a match; {timing}"));
        }
        if Instant::now() >= until {
            keep("-last");
            return Err(format!("no match within {} s; {timing}", limit.as_secs()));
        }
        let next = (t0 + POLL).min(until);
        std::thread::sleep(next.saturating_duration_since(Instant::now()));
    }
}

/// The abstract Unix socket MangoHud listens on in run `run` (its
/// `control` option; `%p` is not used, so one name per run).
fn mangohud_control(run: &str) -> String {
    format!("minwine-mangohud-{}-{run}", std::process::id())
}

/// Start MangoHud's log through its control socket (D822): `:logging=1;`,
/// as MangoHud 0.8.4's `control.cpp` reads it. MangoHud greets with its
/// version, which the detail names.
fn log_frames(run: &str) -> std::result::Result<String, String> {
    use std::io::{Read as _, Write as _};
    use std::os::linux::net::SocketAddrExt;
    use std::os::unix::net::{SocketAddr, UnixStream};
    let name = mangohud_control(run);
    let addr = SocketAddr::from_abstract_name(name.as_bytes()).map_err(|e| format!("{name}: {e}"))?;
    let mut s = UnixStream::connect_addr(&addr).map_err(|e| format!("MangoHud's control socket @{name}: {e}"))?;
    s.write_all(b":logging=1;").map_err(|e| format!("@{name}: {e}"))?;
    s.set_read_timeout(Some(Duration::from_secs(2))).map_err(|e| e.to_string())?;
    let mut buf = [0u8; 512];
    let n = s.read(&mut buf).map_err(|e| format!("@{name}: no greeting: {e}"))?;
    let greeting = String::from_utf8_lossy(&buf[..n]).into_owned();
    if !greeting.contains(":MangoHudControlVersion=") {
        return Err(format!("@{name} is not MangoHud's: {greeting:?}"));
    }
    Ok(format!("@{name}: logging=1 sent; greeting {}", short(&greeting)))
}

fn outcome_json(o: &Outcome, root: &Path, out: &Path) -> Json {
    let rel = |p: PathBuf| p.strip_prefix(root).unwrap_or(&p).display().to_string();
    let mut fields = vec![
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
    ];
    // The lookup-miss logs that were written (D745).
    for (key, name) in [("lookup_misses", MISSES), ("launched_lookup_misses", LAUNCHED_MISSES)] {
        let p = out.join(&o.name).join(name);
        if p.is_file() {
            fields.push((key, Json::str(rel(p))));
        }
    }
    if let Some(f) = &o.frametimes {
        fields.push(("frametimes", f.json()));
    }
    if !o.marks.is_empty() {
        let marks = o
            .marks
            .iter()
            .map(|m| {
                Json::obj(&[
                    ("mark", Json::str(&m.name)),
                    ("ms", Json::str(m.ms.to_string())),
                    ("previous_ms", m.previous_ms.map_or(Json::Null, |p| Json::str(p.to_string()))),
                    ("detail", Json::str(&m.detail)),
                ])
            })
            .collect();
        fields.push(("marks", Json::Arr(marks)));
    }
    if !o.state.is_empty() {
        fields.push(("state", Json::strs(&o.state)));
    }
    Json::obj(&fields)
}

/// Options of `targets run`.
#[derive(Debug, Default)]
pub struct RunOptions {
    pub id: String,
    pub engine: Option<EngineKind>,
    pub keep: bool,
    /// The minwine engine's debug build (`--debug`); the release build is
    /// the default (D741).
    pub debug: bool,
    /// An experiment's case file instead of the committed one; its result
    /// is labelled `experiment` and never counts.
    pub case_file: Option<PathBuf>,
    pub only: Option<String>,
    /// A Proton folder (holding a `proton` script) instead of the pin.
    pub proton: Option<PathBuf>,
    /// A packaged minwine (`cargo xtask package`, D823) instead of this
    /// tree's build (D826): its `bin/minwine` and `guest/system32`.
    pub package: Option<PathBuf>,
}

const RUN_USAGE: &str = "usage: targets run <id> --engine minwine|proton [--keep] [--debug|--release] [--case-file F] \
                         [--run R] [--proton DIR] [--package DIR]";

pub fn parse_run_options(args: &[String]) -> Result<RunOptions> {
    let mut o = RunOptions::default();
    let mut profile: Option<&str> = None;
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
            // The release engine is the default (D741); `--release` says so.
            p @ ("--debug" | "--release") => {
                if profile.is_some_and(|q| q != p) {
                    return Err("targets run: --debug and --release exclude each other".into());
                }
                profile = Some(p);
                o.debug = p == "--debug";
            }
            "--case-file" => o.case_file = Some(PathBuf::from(it.next().ok_or("--case-file needs a path")?)),
            "--run" => o.only = Some(it.next().ok_or("--run needs a run name")?.clone()),
            "--proton" => o.proton = Some(PathBuf::from(it.next().ok_or("--proton needs a Proton folder")?)),
            "--package" => {
                o.package = Some(PathBuf::from(it.next().ok_or("--package needs a minwine package folder")?))
            }
            s if !s.starts_with('-') && o.id.is_empty() => o.id = s.to_string(),
            other => return Err(format!("targets run: unexpected argument {other:?}")),
        }
    }
    if o.id.is_empty() || o.engine.is_none() {
        return Err(RUN_USAGE.into());
    }
    if o.package.is_some() && (o.engine != Some(EngineKind::Minwine) || o.debug) {
        return Err("targets run: --package is a released minwine; not with Proton or --debug".into());
    }
    if o.debug && o.engine != Some(EngineKind::Minwine) {
        return Err("targets run: --debug picks the minwine engine's build; Proton has none".into());
    }
    if o.proton.is_some() && o.engine != Some(EngineKind::Proton) {
        return Err("targets run: --proton picks the Proton engine's folder".into());
    }
    Ok(o)
}

/// D821: a release engine run takes only a release guest DLL set whose
/// files still match its marker; a `--debug` run takes any set, and Proton
/// brings its own DLLs.
fn check_guest_set(system32: &Path, o: &RunOptions) -> Result<()> {
    if o.engine == Some(EngineKind::Minwine) && !o.debug {
        guest::require_release(system32, "targets run")?;
    }
    Ok(())
}

fn utc_stamp(root: &Path) -> String {
    m9check::command_text(root, &["date", "-u", "+%Y%m%dT%H%M%SZ"]).unwrap_or_else(|| "unknown-time".into())
}

/// D815's private PipeWire instance of a run with `audio = private-sink`.
struct Audio {
    child: Option<Child>,
    /// `<run>/audio`.
    dir: PathBuf,
    /// The instance's runtime directory, which sway shares.
    runtime: PathBuf,
}

impl Audio {
    /// Start `xtask private-sink` (this binary, as `launch-audio.sh` did)
    /// in `<run>/audio` for at most `seconds`, and wait until it is ready.
    /// It is reached through the link `<short>/audio`: a Unix socket path
    /// has at most 107 bytes, and sway's IPC socket goes into the
    /// instance's runtime directory.
    fn start(run: &Path, short: &Path, seconds: u64) -> Result<Audio> {
        let dir = run.join("audio");
        std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        let link = short.join("audio");
        let _ = std::fs::remove_file(&link);
        std::os::unix::fs::symlink(&dir, &link).map_err(|e| format!("{}: {e}", link.display()))?;
        let xtask = std::env::current_exe().map_err(|e| format!("private-sink: {e}"))?;
        let log = run.join("private-sink.log");
        let file = std::fs::File::create(&log).map_err(|e| format!("{}: {e}", log.display()))?;
        let mut cmd = Command::new(&xtask);
        cmd.args(["private-sink", "--dir"])
            .arg(&link)
            .args(["--seconds", &seconds.to_string()])
            .stdin(Stdio::null())
            .stdout(file.try_clone().map_err(|e| e.to_string())?)
            .stderr(file)
            .process_group(0);
        let child = cmd.spawn().map_err(|e| format!("{}: {e}", xtask.display()))?;
        let mut audio = Audio { child: Some(child), dir, runtime: PathBuf::new() };
        let start = Instant::now();
        while !link.join("ready").is_file() {
            if let Some(Ok(Some(st))) = audio.child.as_mut().map(Child::try_wait) {
                return Err(format!("private-sink ended ({st}) before it was ready; see {}", log.display()));
            }
            if start.elapsed() > AUDIO_READY {
                return Err(format!(
                    "private-sink was not ready within {} s; see {}",
                    AUDIO_READY.as_secs(),
                    log.display()
                ));
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        let env = util::read(&link.join("env"))?;
        audio.runtime = env
            .lines()
            .find_map(|l| l.strip_prefix("XDG_RUNTIME_DIR="))
            .map(PathBuf::from)
            .ok_or("private-sink: its env file names no XDG_RUNTIME_DIR")?;
        // sway's IPC socket, `sway-ipc.<uid>.<pid>.sock`, goes there too.
        let longest = audio.runtime.join("sway-ipc.4294967295.4194304.sock");
        if longest.as_os_str().len() + 1 > crate::loopback::SOCKET_LIMIT {
            return Err(format!("{}: too long for a Unix socket path; use a shorter TMPDIR", longest.display()));
        }
        Ok(audio)
    }

    /// Touch `stop`, wait for the instance to stop and write `sink.wav` and
    /// `stats.txt`, then kill what is left of its group by PID. How it went.
    fn stop(&mut self) -> String {
        let Some(mut child) = self.child.take() else { return "stopped already".into() };
        let pgid = child.id();
        let _ = std::fs::write(self.dir.join("stop"), "");
        let ended = conformance::run_bounded(&mut child, AUDIO_STOP).map_or_else(|e| e, |e| e.to_string());
        let left = conformance::group_members(pgid);
        conformance::kill_exact(&left);
        match left.len() {
            0 => format!("private-sink ended {ended}"),
            n => format!("private-sink ended {ended}; {n} process(es) of its group killed"),
        }
    }
}

impl Drop for Audio {
    fn drop(&mut self) {
        let _ = self.stop();
    }
}

/// Whether the user's Steam client runs (`pidof steam`); minwine never
/// starts it.
fn steam_running() -> bool {
    Command::new("pidof").arg("steam").stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success())
}

/// The user's uid and gid, for the sandbox's nested namespace.
fn ids() -> Result<(u32, u32)> {
    use std::os::unix::fs::MetadataExt;
    let m = std::fs::metadata("/proc/self").map_err(|e| format!("/proc/self: {e}"))?;
    Ok((m.uid(), m.gid()))
}

/// The MangoHud implicit layer's manifest, for the metadata.
const MANGOHUD_LAYER: &str = "/usr/share/vulkan/implicit_layer.d/MangoHud.x86_64.json";

/// `targets run <id> --engine minwine|proton`.
pub fn run(root: &Path, targets: &[Target], o: &RunOptions) -> Result<()> {
    let t = targets.iter().find(|t| t.id == o.id).ok_or(format!("targets: no target {:?}", o.id))?;
    if t.get("status") != "selected" {
        return Err(format!("targets run: {} is not selected (only a D entry selects a target)", t.id));
    }
    check_guest_set(&root.join(guest::SYSTEM32), o)?;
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
    // A Steam game needs the user's own Steam client, never started here.
    if case.steam_app.is_some() && !steam_running() {
        return Err(format!(
            "targets run: not-run: {} needs the user's Steam client and `pidof steam` found none; minwine never \
             starts Steam",
            t.id
        ));
    }
    // The compositor is sway (D733); without it nothing runs, and nothing passes.
    let sway_program = m9check::on_path("sway").ok_or("targets run: not-run: sway (D733) is not on PATH")?;
    let swaymsg_program =
        m9check::on_path("swaymsg").ok_or("targets run: not-run: swaymsg (sway, D733) is not on PATH")?;
    // An installed game: its sandbox's tool, and its folder checked in place.
    let installed = match &case.installed {
        Some(_) => {
            let unshare =
                m9check::on_path("unshare").ok_or("targets run: not-run: unshare (util-linux) is not on PATH")?;
            let steam = compattool::steam_root(None)?;
            let (app, record) = installed_app(t, &case, &steam)?;
            Some((unshare, steam, app, record))
        }
        None => None,
    };
    let kind = o.engine.expect("checked");
    let dir = root.join(RUNS).join(&t.id).join(format!("{}-{}", utc_stamp(root), kind.name()));
    if dir.exists() {
        return Err(format!("{} exists already", dir.display()));
    }
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let token = dir.display().to_string();
    let mut host = Host { audio: case.audio, ..Host::default() };
    let (app, staged) = match &installed {
        Some((unshare, steam, app, record)) => {
            let empty = dir.join("blank");
            util::write(&empty, "")?;
            std::fs::set_permissions(&empty, std::fs::Permissions::from_mode(0o444)).map_err(|e| e.to_string())?;
            let (uid, gid) = ids()?;
            host.sandbox = Some(Sandbox {
                unshare: unshare.clone(),
                app: app.clone(),
                empty,
                blanks: case.blanks.clone(),
                uid,
                gid,
                no_network: case.no_network,
            });
            host.steam = case.steam_app.clone().map(|id| (id, steam.clone()));
            (app.clone(), record.clone())
        }
        None => {
            let app = dir.join("app");
            let record = stage(root, t, &case, &app)?;
            (app, record)
        }
    };
    // The run's processes are looked for in its own directory, never in the
    // user's game folder (a game the user runs there is not the run's).
    let scope = if installed.is_some() { dir.clone() } else { app.clone() };
    for d in RUN_DIRS {
        std::fs::create_dir_all(dir.join(d)).map_err(|e| e.to_string())?;
    }
    // MangoHud reads this empty file instead of the user's configuration.
    util::write(&dir.join("mangohud.conf"), "")?;
    let launcher = match kind {
        EngineKind::Minwine => Launcher::minwine(root, &dir, !o.debug, o.package.as_deref(), host)?,
        EngineKind::Proton => Launcher::proton(root, &dir, o.proton.as_deref(), host)?,
    };
    // A Unix socket path has at most 107 bytes, so sway's owned directory
    // is a short one under the temporary directory; its log and
    // configuration are copied into the run directory at the end.
    let comp_dir = std::env::temp_dir().join(format!("minwine-target-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&comp_dir);
    std::fs::create_dir_all(&comp_dir).map_err(|e| e.to_string())?;
    std::fs::set_permissions(&comp_dir, std::fs::Permissions::from_mode(0o700)).map_err(|e| e.to_string())?;
    let keep_logs = || {
        for f in ["sway.log", "sway.config"] {
            let _ = std::fs::copy(comp_dir.join(f), dir.join(f));
        }
    };
    // The private sink first: sway shares its runtime directory (D815).
    let mut audio = None;
    if case.audio {
        let seconds = runs.iter().map(|r| r.timeout.as_secs()).sum::<u64>() + PROTON_INIT.as_secs() + 600;
        match Audio::start(&dir, &comp_dir, seconds) {
            Ok(a) => audio = Some(a),
            Err(e) => {
                let _ = std::fs::remove_dir_all(&comp_dir);
                return Err(e);
            }
        }
    }
    let opts = sway::Options { runtime: audio.as_ref().map(|a| a.runtime.clone()), ..case.compositor.clone() };
    let started = if opts.host {
        // The user's session (D826): its socket by absolute path; the
        // runtime directory stays the private sink's (or an owned one).
        let runtime = opts.runtime.clone().unwrap_or_else(|| comp_dir.clone());
        sway::Sway::host(runtime)
    } else {
        sway::start(&sway_program, &swaymsg_program, &comp_dir, &opts, sway::START)
    };
    let comp = match started {
        Ok(c) => c,
        Err(e) => {
            keep_logs();
            drop(audio);
            let _ = std::fs::remove_dir_all(&comp_dir);
            return Err(e);
        }
    };
    let env = session_env(&comp.runtime, &comp.display, &token, case.audio);
    let socket = comp.socket();
    let input = Input {
        socket: Some(socket.clone()),
        remove: sway::removed_vars().into_iter().chain(AUDIO_VARS.iter().map(|s| s.to_string())).collect(),
        env: comp.client_env(),
        ipc: comp.ipc.clone(),
        swaymsg: (!opts.host).then(|| swaymsg_program.clone()),
        grim: if opts.host { None } else { m9check::on_path("grim") },
        layout: !case.compositor.extra.is_empty(),
    };
    let runs_dir = dir.join("runs");
    let result = (|| -> Result<(Vec<Outcome>, Json)> {
        let commands: Vec<Json> = runs
            .iter()
            .map(|r| {
                let c = launcher.command(&app, &r.exe, &r.args, &launcher.run_env(r, &runs_dir.join(&r.name)), &env);
                command_json(&c, &env.0)
            })
            .collect();
        let globals = match wayland::globals(&socket, Duration::from_secs(5)) {
            Ok(g) => g.into_iter().map(|(i, v)| format!("{i} {v}")).collect(),
            Err(e) => vec![format!("error: {e}")],
        };
        let host = host_json(root, &case, &runs, &launcher, audio.as_ref());
        let metadata = metadata(
            root,
            &dir,
            t,
            &case_file,
            experiment,
            &staged,
            &launcher,
            &Session { sway: &sway_program, comp: &comp, input: &input, globals: &globals },
            commands,
            host,
        )?;
        util::write(&dir.join("metadata.json"), &metadata.render())?;
        launcher.prepare(&dir, &env)?;
        let fixtures = root.join(CASES).join(&t.id);
        let states = dir.join("states");
        for (name, from) in &case.states_from {
            // Copied, never written back (D826).
            copy_tree(from, &states.join(name))?;
        }
        let stop = || launcher.stop_server();
        let mut outcomes = Vec::new();
        for r in &runs {
            let out = runs_dir.join(&r.name);
            // DXVK writes its log only into an existing directory.
            std::fs::create_dir_all(out.join("dxvk")).map_err(|e| e.to_string())?;
            if r.frametimes.is_some() {
                std::fs::create_dir_all(out.join("mangohud")).map_err(|e| e.to_string())?;
            }
            let renv = launcher.run_env(r, &out);
            let command = |args: &[String]| launcher.command(&app, &r.exe, args, &renv, &env);
            let x = Exec {
                app: &app,
                scope: &scope,
                out: &runs_dir,
                token: &token,
                input: &input,
                command: &command,
                after: &stop,
            };
            let mut state = Vec::new();
            if let (Some(name), Some(rel)) = (&r.load_state, &case.profile_state) {
                state.push(load_state(&launcher.prefix, rel, &states.join(name), name)?);
            }
            let mut outcome = execute(r, &fixtures, &x)?;
            if let (Some(name), Some(rel)) = (&r.save_state, &case.profile_state) {
                state.push(save_state(&launcher.prefix, rel, &states.join(name), name)?);
            }
            outcome.state = state;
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
    // sway goes on every path; its group is killed member by member.
    drop(comp);
    let audio_end = audio.as_mut().map(Audio::stop);
    keep_logs();
    let _ = std::fs::remove_dir_all(&comp_dir);
    launcher.stop_server();
    let mut leftover = sweep(&scope, &[], &token);
    if launcher.kind == EngineKind::Proton
        && let Some(d) = wine_server_dir(&launcher.prefix.join("pfx"))
    {
        leftover.extend(remove_server_dir(&d));
    }
    let (outcomes, _) = result?;
    if runs.iter().any(|r| r.frametimes.is_some()) {
        util::write(&dir.join("frametimes.tsv"), &frametimes_tsv(kind.name(), &outcomes))?;
    }
    if outcomes.iter().any(|o| !o.marks.is_empty()) {
        util::write(&dir.join("timings.tsv"), &timings_tsv(kind.name(), &outcomes))?;
    }
    let verdict = verdict(&outcomes, &leftover);
    let mut fields = vec![
        ("schema", Json::str(RESULT_SCHEMA)),
        ("target", Json::str(&t.id)),
        ("engine", Json::str(kind.name())),
        ("experiment", Json::Bool(experiment)),
        ("verdict", Json::str(verdict)),
        ("runs", Json::Arr(outcomes.iter().map(|x| outcome_json(x, root, &runs_dir)).collect())),
        ("leaked_after_sway", Json::strs(&leftover)),
    ];
    if let Some(end) = audio_end {
        fields.push((
            "audio",
            Json::obj(&[
                ("stopped", Json::str(end)),
                ("wav", Json::str("audio/sink.wav")),
                ("stats", Json::str("audio/stats.txt")),
            ]),
        ));
    }
    util::write(&dir.join("result.json"), &Json::obj(&fields).render())?;
    if !o.keep {
        // Caches are not results; logs, captures and frame times stay.
        let mut gone = vec![dir.join("prefix"), dir.join("engines"), dir.join("cache"), dir.join("shadercache")];
        // An installed game's folder is the user's: never removed.
        if installed.is_none() {
            gone.push(app.clone());
        }
        for d in gone {
            let _ = std::fs::remove_dir_all(d);
        }
    }
    println!("{} {}: verdict {verdict}; {}", t.id, kind.name(), dir.display());
    if verdict == "pass" { Ok(()) } else { Err(format!("targets run: {} under {}: {verdict}", t.id, kind.name())) }
}

// ------------------------------------------------------------ profile state

/// The guest user's profile folder in an engine's prefix (D822): the one
/// folder under `drive_c/Users` (minwine) or `pfx/drive_c/users` (Proton)
/// that is not a shared or default profile.
fn profile_dir(prefix: &Path) -> Result<PathBuf> {
    let pfx = prefix.join("pfx");
    let drive = if pfx.join("drive_c").is_dir() { pfx.join("drive_c") } else { prefix.join("drive_c") };
    let users = ["Users", "users"].iter().map(|u| drive.join(u)).find(|d| d.is_dir());
    let users = users.ok_or_else(|| format!("{}: no Users folder", drive.display()))?;
    let shared = ["public", "default", "default user", "all users"];
    let mut found: Vec<PathBuf> = std::fs::read_dir(&users)
        .map_err(|e| format!("{}: {e}", users.display()))?
        .flatten()
        .filter(|e| e.path().is_dir())
        .filter(|e| !shared.contains(&e.file_name().to_string_lossy().to_lowercase().as_str()))
        .map(|e| e.path())
        .collect();
    found.sort();
    match found.as_slice() {
        [one] => Ok(one.clone()),
        _ => Err(format!("{}: {} user profiles, expected one", users.display(), found.len())),
    }
}

/// Copy the tree `from` to `to` (which must not exist), files and folders.
fn copy_tree(from: &Path, to: &Path) -> Result<()> {
    std::fs::create_dir_all(to).map_err(|e| format!("{}: {e}", to.display()))?;
    for e in std::fs::read_dir(from).map_err(|e| format!("{}: {e}", from.display()))?.flatten() {
        let (src, dst) = (e.path(), to.join(e.file_name()));
        let kind = e.file_type().map_err(|e| format!("{}: {e}", src.display()))?;
        if kind.is_dir() {
            copy_tree(&src, &dst)?;
        } else if kind.is_file() {
            std::fs::copy(&src, &dst).map_err(|e| format!("{}: {e}", src.display()))?;
        } else {
            return Err(format!("{}: neither a file nor a folder", src.display()));
        }
    }
    Ok(())
}

/// A tree's files, bytes and digest: the SHA-256 of `sha256sum`'s lines
/// for its files by relative path, in order (written to `sums`).
fn tree_digest(dir: &Path, sums: &Path) -> Result<String> {
    let files = util::walk(dir);
    let mut text = String::new();
    let mut bytes = 0u64;
    for f in &files {
        bytes += std::fs::metadata(f).map_err(|e| format!("{}: {e}", f.display()))?.len();
        let rel = f.strip_prefix(dir).unwrap_or(f).display().to_string();
        let _ = writeln!(text, "{}  {rel}", corpus::sha256(f)?);
    }
    util::write(sums, &text)?;
    Ok(format!("{} files, {bytes} bytes, digest {}", files.len(), corpus::sha256(sums)?))
}

/// Put the kept state `kept` in place of `<profile>/<rel>` before a launch
/// (D822): the folder is removed and the state copied in. How it went.
fn load_state(prefix: &Path, rel: &str, kept: &Path, name: &str) -> Result<String> {
    if !kept.is_dir() {
        return Err(format!("load-state {name}: no state was kept under that name ({})", kept.display()));
    }
    let profile = match profile_dir(prefix) {
        Ok(p) => p,
        // A minwine prefix before its first launch (D826): the profile
        // `minwine run` will use, `C:\Users\$USER`, made for the state.
        Err(_) if !prefix.join("pfx").exists() && !prefix.join("drive_c").exists() => {
            let user = std::env::var("USER").ok().filter(|u| !u.is_empty()).unwrap_or_else(|| "minwine".into());
            prefix.join("drive_c/Users").join(user)
        }
        Err(e) => return Err(e),
    };
    let target = profile.join(rel);
    if target.exists() {
        std::fs::remove_dir_all(&target).map_err(|e| format!("{}: {e}", target.display()))?;
    }
    copy_tree(kept, &target)?;
    let digest = tree_digest(&target, &kept.with_extension("loaded.sha256sums"))?;
    Ok(format!("loaded {name}: {digest}"))
}

/// Keep `<profile>/<rel>` as the state `name` after a launch (D822),
/// replacing an earlier one of that name. How it went.
fn save_state(prefix: &Path, rel: &str, kept: &Path, name: &str) -> Result<String> {
    let source = profile_dir(prefix)?.join(rel);
    if !source.is_dir() {
        return Err(format!("save-state {name}: {rel} is not in the profile after the run"));
    }
    if kept.exists() {
        std::fs::remove_dir_all(kept).map_err(|e| format!("{}: {e}", kept.display()))?;
    }
    copy_tree(&source, kept)?;
    let digest = tree_digest(kept, &kept.with_extension("sha256sums"))?;
    Ok(format!("saved {name}: {digest}"))
}

/// What the case asked of the host, for the metadata.
fn host_json(root: &Path, case: &Case, runs: &[&Run], launcher: &Launcher, audio: Option<&Audio>) -> Json {
    let opt = |v: Option<String>| v.map_or(Json::Null, Json::Str);
    let sandbox = launcher.host.sandbox.as_ref().map_or(Json::Null, |s| {
        Json::obj(&[
            ("tool", tool_json(root, "unshare", Some(&s.unshare), Some("--version"))),
            ("app", Json::str(s.app.display().to_string())),
            ("blanks", Json::strs(&s.blanks)),
            (
                "hidden",
                Json::strs(&["/dev/input", "/dev/bus/usb", "/run/udev", "/dev/snd", "/dev/hidraw* (as /dev/null)"]),
            ),
            ("uid", Json::str(s.uid.to_string())),
            ("gid", Json::str(s.gid.to_string())),
            ("network", Json::str(if s.no_network { "none (a private network namespace)" } else { "the host's" })),
        ])
    });
    let audio = match audio {
        Some(a) => Json::obj(&[
            ("mode", Json::str("private-sink (D815)")),
            ("dir", Json::str("audio")),
            ("runtime", Json::str(a.runtime.display().to_string())),
        ]),
        None => Json::str("none"),
    };
    let mangohud = if runs.iter().any(|r| r.frametimes.is_some()) {
        let layer = Path::new(MANGOHUD_LAYER);
        tool_json(root, "MangoHud layer", layer.is_file().then_some(layer), None)
    } else {
        Json::Null
    };
    Json::obj(&[
        ("installed", opt(case.installed.clone())),
        ("steam_app", opt(case.steam_app.clone())),
        ("steam_client", if case.steam_app.is_some() { Json::str("running (pidof steam)") } else { Json::Null }),
        ("sandbox", sandbox),
        ("audio", audio),
        ("mangohud", mangohud),
    ])
}

/// `pass` when every run passed and nothing was left; `not-run` when the
/// only shortfall is a missing tool; `fail` otherwise. Only `pass` passes.
fn verdict(outcomes: &[Outcome], leftover: &[String]) -> &'static str {
    if !leftover.is_empty() || outcomes.iter().any(|o| !matches!(o.status, Status::Pass | Status::NotRun)) {
        "fail"
    } else if outcomes.iter().any(|o| o.status == Status::NotRun) {
        "not-run"
    } else {
        "pass"
    }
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

/// The run's sway and its tools, for the metadata.
struct Session<'a> {
    sway: &'a Path,
    comp: &'a sway::Sway,
    input: &'a Input,
    globals: &'a [String],
}

/// A host tool: its path, hash, the version it reports and its package.
fn tool_json(root: &Path, name: &str, path: Option<&Path>, version_arg: Option<&str>) -> Json {
    let opt = |v: Option<String>| v.map_or(Json::Null, Json::Str);
    let Some(p) = path else {
        return Json::obj(&[("name", Json::str(name)), ("path", Json::Null)]);
    };
    let shown = p.display().to_string();
    let version = version_arg.and_then(|a| m9check::command_text(root, &[&shown, a]));
    let package = m9check::command_text(root, &["pacman", "-Qo", "-q", &shown])
        .and_then(|pkg| m9check::command_text(root, &["pacman", "-Q", pkg.trim()]));
    Json::obj(&[
        ("name", Json::str(name)),
        ("path", Json::str(&shown)),
        ("sha256", opt(corpus::sha256(p).ok())),
        ("version", opt(version)),
        ("package", opt(package)),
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
    session: &Session,
    commands: Vec<Json>,
    host: Json,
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
    let comp = session.comp;
    let host_session = comp.renderer == "host";
    let config =
        if host_session { String::new() } else { std::fs::read_to_string(&comp.config).map_err(|e| e.to_string())? };
    // The keymap the virtual keyboard uploads (D734), beside the metadata.
    let keymap_file = dir.join("keymap.xkb");
    util::write(&keymap_file, &wayland::keymap())?;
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
        ("host", host),
        (
            "compositor",
            if host_session {
                // The user's own session (D826): only its socket and globals.
                Json::obj(&[
                    ("backend", Json::str("host")),
                    ("display", Json::str(&comp.display)),
                    ("globals", Json::strs(session.globals)),
                ])
            } else {
                Json::obj(&[
                    ("tool", tool_json(root, "sway", Some(session.sway), Some("--version"))),
                    ("args", Json::strs(&["-c", "sway.config"])),
                    ("config", Json::str(&config)),
                    ("config_sha256", Json::str(corpus::sha256(&comp.config)?)),
                    ("backend", Json::str("headless")),
                    ("renderer", Json::str(&comp.renderer)),
                    ("output", Json::str(sway::OUTPUT)),
                    ("output_size", Json::str(format!("{}x{}", comp.size.0, comp.size.1))),
                    ("seat", Json::str(sway::SEAT)),
                    ("display", Json::str(&comp.display)),
                    ("globals", Json::strs(session.globals)),
                ])
            },
        ),
        (
            "tools",
            Json::Arr(vec![
                tool_json(root, "swaymsg", session.input.swaymsg.as_deref(), Some("--version")),
                tool_json(root, "grim", session.input.grim.as_deref(), None),
            ]),
        ),
        (
            "keyboard",
            Json::obj(&[
                ("client", Json::str("xtask wayland::Keyboard (D734)")),
                ("protocol", Json::str(wayland::VIRTUAL_KEYBOARD)),
                ("layout", Json::str("us; keycodes = evdev codes + 8")),
                ("keymap", Json::str("keymap.xkb")),
                ("keymap_sha256", Json::str(corpus::sha256(&keymap_file)?)),
            ]),
        ),
        ("commands", Json::Arr(commands)),
    ]))
}

// ------------------------------------------------------------ frame times

/// One measured launch's frame times, from MangoHud's log (in ms unless
/// named otherwise).
#[derive(Clone, Debug, PartialEq)]
pub struct FrameStats {
    /// The log's file name.
    pub file: String,
    pub frames: usize,
    /// The frame times' sum.
    pub seconds: f64,
    pub mean_ms: f64,
    pub median_ms: f64,
    pub p95_ms: f64,
    pub p99_ms: f64,
    /// The mean frame time of the slowest 1% of frames (at least one),
    /// and the frame rate that is.
    pub low1_ms: f64,
    pub low1_fps: f64,
    pub min_ms: f64,
    pub max_ms: f64,
    /// The sample standard deviation.
    pub stdev_ms: f64,
    /// Frames over their summed time.
    pub mean_fps: f64,
    /// The mean frame time of the slowest 0.1% of frames (at least one),
    /// and the frame rate that is (D822).
    pub low01_ms: f64,
    pub low01_fps: f64,
    /// The mean of MangoHud's `cpu_load` and `gpu_load` columns (%), NaN
    /// without them (D822).
    pub cpu_load: f64,
    pub gpu_load: f64,
    /// The engine's own threads over the log (D827, `threadcpu`): their CPU
    /// per frame (ms), the cores they kept busy, and the busiest thread's
    /// CPU per frame (ms). NaN when not measured (a log not started by a
    /// `log-frames` step).
    pub cpu_ms_per_frame: f64,
    pub engine_cores: f64,
    pub top_thread_ms: f64,
    /// MangoHud's `elapsed` column in the first and last frame row, as
    /// written (not interpreted).
    pub elapsed: (String, String),
}

/// The statistics' names, in `frametimes.tsv`'s column order. Four came
/// with D822 and the last three with D827; a table without them reads them
/// as NaN.
pub const FRAME_COLUMNS: [&str; 19] = [
    "frames",
    "seconds",
    "mean_ms",
    "median_ms",
    "p95_ms",
    "p99_ms",
    "low1_ms",
    "low1_fps",
    "min_ms",
    "max_ms",
    "stdev_ms",
    "mean_fps",
    "low01_ms",
    "low01_fps",
    "cpu_load",
    "gpu_load",
    "cpu_ms_per_frame",
    "engine_cores",
    "top_thread_ms",
];
/// How many of [`FRAME_COLUMNS`] every table has (D819's), and D822's.
const FRAME_COLUMNS_D819: usize = 12;
const FRAME_COLUMNS_D822: usize = 16;

impl FrameStats {
    /// The statistics, as [`FRAME_COLUMNS`] names them.
    pub fn values(&self) -> [f64; 19] {
        [
            self.frames as f64,
            self.seconds,
            self.mean_ms,
            self.median_ms,
            self.p95_ms,
            self.p99_ms,
            self.low1_ms,
            self.low1_fps,
            self.min_ms,
            self.max_ms,
            self.stdev_ms,
            self.mean_fps,
            self.low01_ms,
            self.low01_fps,
            self.cpu_load,
            self.gpu_load,
            self.cpu_ms_per_frame,
            self.engine_cores,
            self.top_thread_ms,
        ]
    }

    /// A line for reports.
    fn summary(&self) -> String {
        format!(
            "{} frames in {:.1} s from {}: median {:.3} ms, p95 {:.3}, p99 {:.3}, 1% low {:.3} ms ({:.1} fps), \
             0.1% low {:.3} ms ({:.1} fps), mean {:.1} fps, cpu {:.1} %, gpu {:.1} %, engine cpu {:.3} ms per frame \
             ({:.2} cores, busiest thread {:.3} ms); elapsed {}..{}",
            self.frames,
            self.seconds,
            self.file,
            self.median_ms,
            self.p95_ms,
            self.p99_ms,
            self.low1_ms,
            self.low1_fps,
            self.low01_ms,
            self.low01_fps,
            self.mean_fps,
            self.cpu_load,
            self.gpu_load,
            self.cpu_ms_per_frame,
            self.engine_cores,
            self.top_thread_ms,
            self.elapsed.0,
            self.elapsed.1
        )
    }

    fn json(&self) -> Json {
        let mut fields: Vec<(&str, Json)> = vec![("file", Json::str(&self.file))];
        for (k, v) in FRAME_COLUMNS.iter().zip(self.values()) {
            fields.push((k, Json::str(fmt_stat(k, v))));
        }
        fields.push(("elapsed_first", Json::str(&self.elapsed.0)));
        fields.push(("elapsed_last", Json::str(&self.elapsed.1)));
        Json::obj(&fields)
    }
}

/// A statistic as `frametimes.tsv` writes it.
fn fmt_stat(name: &str, v: f64) -> String {
    if name == "frames" { format!("{v:.0}") } else { format!("{v:.3}") }
}

/// The statistics of frame times `ft` (ms), as [`FrameStats`] describes
/// them; quantiles interpolate linearly (`bench::quantile`, D99).
pub fn frame_stats(file: &str, ft: &[f64], elapsed: (String, String)) -> Result<FrameStats> {
    if ft.len() < 2 || ft.iter().any(|v| !v.is_finite() || *v <= 0.0) {
        return Err(format!("{file}: {} frame times, need at least 2 positive ones", ft.len()));
    }
    let mut sorted = ft.to_vec();
    sorted.sort_by(f64::total_cmp);
    let n = sorted.len();
    let sum: f64 = sorted.iter().sum();
    let mean = sum / n as f64;
    let var = sorted.iter().map(|v| (v - mean) * (v - mean)).sum::<f64>() / (n - 1) as f64;
    let slowest = |part: usize| {
        let k = n.div_ceil(part);
        sorted[n - k..].iter().sum::<f64>() / k as f64
    };
    let (low1, low01) = (slowest(100), slowest(1000));
    Ok(FrameStats {
        file: file.to_string(),
        frames: n,
        seconds: sum / 1000.0,
        mean_ms: mean,
        median_ms: bench::quantile(&sorted, 0.5),
        p95_ms: bench::quantile(&sorted, 0.95),
        p99_ms: bench::quantile(&sorted, 0.99),
        low1_ms: low1,
        low1_fps: 1000.0 / low1,
        min_ms: sorted[0],
        max_ms: sorted[n - 1],
        stdev_ms: var.sqrt(),
        mean_fps: 1000.0 / mean,
        low01_ms: low01,
        low01_fps: 1000.0 / low01,
        cpu_load: f64::NAN,
        gpu_load: f64::NAN,
        cpu_ms_per_frame: f64::NAN,
        engine_cores: f64::NAN,
        top_thread_ms: f64::NAN,
        elapsed,
    })
}

/// A MangoHud log's frame rows.
#[derive(Debug, PartialEq)]
pub struct MangoLog {
    /// The frame times, in ms.
    pub times: Vec<f64>,
    /// `elapsed` in the first and last frame row.
    pub elapsed: (String, String),
    /// Rows without a positive frame time.
    pub skipped: usize,
    /// The mean `cpu_load` and `gpu_load` of the frame rows, NaN without
    /// the column.
    pub loads: (f64, f64),
}

/// A MangoHud CSV log: its frame times (ms) and the first and last
/// `elapsed`. The preamble (`os,cpu,gpu,...` and its values, and with
/// `log_versioning` a version and section lines) ends at the header line
/// that names a `frametime` column; a row whose frame time does not parse
/// as a positive number is skipped, and counted.
pub fn parse_mangohud(text: &str) -> std::result::Result<MangoLog, String> {
    let mut rows = text.lines();
    let (ft, el, cpu, gpu) = loop {
        let Some(l) = rows.next() else { return Err("no header line with a frametime column".into()) };
        let cols: Vec<&str> = l.split(',').map(str::trim).collect();
        let at = |name: &str| cols.iter().position(|c| *c == name);
        if let Some(ft) = at("frametime") {
            break (ft, at("elapsed"), at("cpu_load"), at("gpu_load"));
        }
    };
    let (mut times, mut skipped) = (Vec::new(), 0);
    let mut elapsed: (Option<String>, String) = (None, String::new());
    let mut load_sums = [(0.0f64, 0usize); 2];
    for l in rows.filter(|l| !l.trim().is_empty()) {
        let cols: Vec<&str> = l.split(',').map(str::trim).collect();
        match cols.get(ft).and_then(|v| v.parse::<f64>().ok()).filter(|v| v.is_finite() && *v > 0.0) {
            Some(v) => {
                times.push(v);
                for (sum, col) in load_sums.iter_mut().zip([cpu, gpu]) {
                    if let Some(x) = col.and_then(|i| cols.get(i)).and_then(|v| v.parse::<f64>().ok()) {
                        sum.0 += x;
                        sum.1 += 1;
                    }
                }
                let e = el.and_then(|i| cols.get(i)).unwrap_or(&"").to_string();
                elapsed.0.get_or_insert_with(|| e.clone());
                elapsed.1 = e;
            }
            None => skipped += 1,
        }
    }
    let mean = |(sum, n): (f64, usize)| if n == 0 { f64::NAN } else { sum / n as f64 };
    let loads = (mean(load_sums[0]), mean(load_sums[1]));
    Ok(MangoLog { times, elapsed: (elapsed.0.unwrap_or_default(), elapsed.1), skipped, loads })
}

/// The frame times of the MangoHud log in `dir` with the most frames (a
/// process that made no frames may leave a short one; `_summary.csv` files
/// are MangoHud's own summaries).
pub fn mangohud_stats(dir: &Path) -> std::result::Result<FrameStats, String> {
    let mut logs: Vec<PathBuf> = std::fs::read_dir(dir)
        .map_err(|e| format!("{}: {e}", dir.display()))?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.to_string_lossy().ends_with(".csv") && !p.to_string_lossy().ends_with("_summary.csv"))
        .collect();
    logs.sort();
    let mut best: Option<(MangoLog, String)> = None;
    let mut seen = Vec::new();
    for p in &logs {
        let name = p.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let text = std::fs::read_to_string(p).map_err(|e| format!("{name}: {e}"))?;
        let log = parse_mangohud(&text).map_err(|e| format!("{name}: {e}"))?;
        seen.push(format!("{name} ({} frames, {} rows skipped)", log.times.len(), log.skipped));
        if best.as_ref().is_none_or(|b| log.times.len() > b.0.times.len()) {
            best = Some((log, name));
        }
    }
    let Some((log, name)) = best else {
        return Err(format!(
            "no MangoHud log in {} (was the layer loaded, and did the log end before the run?)",
            dir.display()
        ));
    };
    let mut f = frame_stats(&name, &log.times, log.elapsed)?;
    (f.cpu_load, f.gpu_load) = log.loads;
    if seen.len() > 1 {
        f.file = format!("{name} (of {})", seen.join(", "));
    }
    Ok(f)
}

/// `frametimes.tsv`: one row per measured run.
fn frametimes_tsv(engine: &str, outcomes: &[Outcome]) -> String {
    let mut s = format!("run\tengine\t{}\tfile\n", FRAME_COLUMNS.join("\t"));
    for o in outcomes {
        if let Some(f) = &o.frametimes {
            let v: Vec<String> = FRAME_COLUMNS.iter().zip(f.values()).map(|(k, v)| fmt_stat(k, v)).collect();
            let _ = writeln!(s, "{}\t{engine}\t{}\t{}", o.name, v.join("\t"), f.file);
        }
    }
    s
}

/// The rows of a run directory's `frametimes.tsv`: run, engine and the
/// statistics.
fn read_frametimes(dir: &Path) -> Result<Vec<(String, String, Vec<f64>)>> {
    let path = dir.join("frametimes.tsv");
    let text = util::read(&path)?;
    let mut lines = text.lines();
    let header: Vec<&str> = lines.next().unwrap_or_default().split('\t').collect();
    // D819's tables have the first twelve columns, D822's sixteen, D827's all.
    let have = header.iter().skip(2).zip(FRAME_COLUMNS).take_while(|(h, c)| *h == c).count();
    if ![FRAME_COLUMNS_D819, FRAME_COLUMNS_D822, FRAME_COLUMNS.len()].contains(&have) {
        return Err(format!("{}: not a frametimes.tsv of this runner", path.display()));
    }
    let mut rows = Vec::new();
    for l in lines.filter(|l| !l.is_empty()) {
        let f: Vec<&str> = l.split('\t').collect();
        let values: Option<Vec<f64>> = f.get(2..2 + have).and_then(|v| v.iter().map(|x| x.parse().ok()).collect());
        let mut values = values.ok_or_else(|| format!("{}: malformed row {l:?}", path.display()))?;
        values.resize(FRAME_COLUMNS.len(), f64::NAN);
        rows.push((f[0].to_string(), f[1].to_string(), values));
    }
    if rows.is_empty() {
        return Err(format!("{}: no measured run", path.display()));
    }
    Ok(rows)
}

/// The mean and sample standard deviation (0 for one value).
fn mean_sd(v: &[f64]) -> (f64, f64) {
    let n = v.len() as f64;
    let mean = v.iter().sum::<f64>() / n;
    let sd =
        if v.len() < 2 { 0.0 } else { (v.iter().map(|x| (x - mean) * (x - mean)).sum::<f64>() / (n - 1.0)).sqrt() };
    (mean, sd)
}

/// The comparison of two runs' frame-time tables (`A` and `B` label the
/// run directories): the rows, each statistic's mean and sample standard
/// deviation over each run's measured launches, and B over A for the
/// mean, median, p95, p99, the lows, mean fps and CPU load.
pub fn compare_frametimes(
    a: &[(String, String, Vec<f64>)],
    b: &[(String, String, Vec<f64>)],
    labels: (&str, &str),
) -> String {
    let engine = |rows: &[(String, String, Vec<f64>)]| {
        let mut e: Vec<&str> = rows.iter().map(|r| r.1.as_str()).collect();
        e.dedup();
        e.join("+")
    };
    let (ea, eb) = (engine(a), engine(b));
    let mut s = format!("# frametimes-compare\n# A: {} ({ea})\n# B: {} ({eb})\n\n", labels.0, labels.1);
    let _ = writeln!(s, "set\trun\tengine\t{}", FRAME_COLUMNS.join("\t"));
    for (set, rows) in [("A", a), ("B", b)] {
        for (run, eng, v) in rows {
            let v: Vec<String> = FRAME_COLUMNS.iter().zip(v).map(|(k, x)| fmt_stat(k, *x)).collect();
            let _ = writeln!(s, "{set}\t{run}\t{eng}\t{}", v.join("\t"));
        }
    }
    let _ = writeln!(
        s,
        "\n# over the measured runs: mean and sample standard deviation; B/A of the means\n\
         statistic\tA_mean\tA_stdev\tB_mean\tB_stdev\tB/A"
    );
    for (i, name) in FRAME_COLUMNS.iter().enumerate() {
        let col = |rows: &[(String, String, Vec<f64>)]| mean_sd(&rows.iter().map(|r| r.2[i]).collect::<Vec<_>>());
        let ((ma, sa), (mb, sb)) = (col(a), col(b));
        let ratio = if [
            "median_ms",
            "p95_ms",
            "p99_ms",
            "mean_fps",
            "mean_ms",
            "low1_ms",
            "low01_ms",
            "cpu_load",
            "cpu_ms_per_frame",
            "engine_cores",
            "top_thread_ms",
        ]
        .contains(name)
        {
            format!("{:.4}", mb / ma)
        } else {
            "-".into()
        };
        let _ = writeln!(s, "{name}\t{ma:.3}\t{sa:.3}\t{mb:.3}\t{sb:.3}\t{ratio}");
    }
    let _ = writeln!(
        s,
        "\n# B/A above 1: B's frames take longer (mean, median, p95, p99, the 1% and 0.1% lows), B renders more \
         frames per second (mean_fps), B's system CPU load is higher (cpu_load, MangoHud's, %), or B's own \
         threads spend more CPU per frame (cpu_ms_per_frame, top_thread_ms) or keep more cores busy (engine_cores)."
    );
    s
}

/// `targets frametimes-compare <runA> <runB>`: print the comparison and
/// write it into `<runB>/frametimes-compare-<A's name>.txt`.
pub fn frametimes_compare(args: &[String]) -> Result<()> {
    let [a, b] = args else {
        return Err("usage: targets frametimes-compare <run directory A> <run directory B>".into());
    };
    let (a, b) = (PathBuf::from(a), PathBuf::from(b));
    let text = compare_frametimes(
        &read_frametimes(&a)?,
        &read_frametimes(&b)?,
        (&a.display().to_string(), &b.display().to_string()),
    );
    print!("{text}");
    let name = a.file_name().unwrap_or_default().to_string_lossy();
    let file = b.join(format!("frametimes-compare-{name}.txt"));
    util::write(&file, &text)?;
    println!("wrote {}", file.display());
    Ok(())
}

// ------------------------------------------------------------ timings

/// `timings.tsv`: one row per time mark of each run (D822), in ms since
/// the launch. A run whose name starts with `warm` warms caches and is left
/// out.
fn timings_tsv(engine: &str, outcomes: &[Outcome]) -> String {
    let mut s = "run\tengine\tmark\tms\tprevious_ms\n".to_string();
    for o in outcomes.iter().filter(|o| !o.name.starts_with("warm")) {
        for m in &o.marks {
            let prev = m.previous_ms.map_or("-".to_string(), |p| p.to_string());
            let _ = writeln!(s, "{}\t{engine}\t{}\t{}\t{prev}", o.name, m.name, m.ms);
        }
    }
    s
}

/// One run's marks: (run, engine, [(mark, ms)]) in file order.
type Timings = Vec<(String, String, Vec<(String, f64)>)>;

/// The runs of a run directory's `timings.tsv`.
fn read_timings(dir: &Path) -> Result<Timings> {
    let path = dir.join("timings.tsv");
    let text = util::read(&path)?;
    let mut lines = text.lines();
    if lines.next() != Some("run\tengine\tmark\tms\tprevious_ms") {
        return Err(format!("{}: not a timings.tsv of this runner", path.display()));
    }
    let mut runs: Timings = Vec::new();
    for l in lines.filter(|l| !l.is_empty()) {
        let f: Vec<&str> = l.split('\t').collect();
        let (Some(run), Some(engine), Some(mark), Some(ms)) =
            (f.first(), f.get(1), f.get(2), f.get(3).and_then(|v| v.parse::<f64>().ok()))
        else {
            return Err(format!("{}: malformed row {l:?}", path.display()));
        };
        match runs.last_mut() {
            Some(r) if r.0 == *run => r.2.push((mark.to_string(), ms)),
            _ => runs.push((run.to_string(), engine.to_string(), vec![(mark.to_string(), ms)])),
        }
    }
    if runs.is_empty() {
        return Err(format!("{}: no marks", path.display()));
    }
    Ok(runs)
}

/// The intervals the runs of a set share, in ms: `launch..<mark>` for
/// each mark and `<a>..<b>` for each later mark, in the order of the
/// first run's marks. Only runs holding every such mark count; the rest
/// are named.
fn intervals(runs: &Timings, names: &[String]) -> (Vec<(String, Vec<f64>)>, Vec<String>) {
    let mut out: Vec<(String, Vec<f64>)> = Vec::new();
    let mut points = vec!["launch".to_string()];
    points.extend(names.iter().cloned());
    for i in 0..points.len() {
        for j in i + 1..points.len() {
            out.push((format!("{}..{}", points[i], points[j]), Vec::new()));
        }
    }
    let mut skipped = Vec::new();
    for (run, _, marks) in runs {
        let at = |n: &str| if n == "launch" { Some(0.0) } else { marks.iter().find(|m| m.0 == n).map(|m| m.1) };
        let times: Option<Vec<f64>> = points.iter().map(|p| at(p)).collect();
        let Some(times) = times else {
            skipped.push(run.clone());
            continue;
        };
        let mut k = 0;
        for i in 0..times.len() {
            for j in i + 1..times.len() {
                out[k].1.push(times[j] - times[i]);
                k += 1;
            }
        }
    }
    (out, skipped)
}

/// The comparison of two runs' time marks (D822): each interval's
/// statistics over each set's runs, in seconds, and B over A of the means
/// and medians.
pub fn compare_timings(a: &Timings, b: &Timings, labels: (&str, &str)) -> String {
    let engine = |rows: &Timings| {
        let mut e: Vec<&str> = rows.iter().map(|r| r.1.as_str()).collect();
        e.dedup();
        e.join("+")
    };
    // The marks both sets' first runs have, in A's order.
    let names: Vec<String> = a
        .first()
        .map(|r| r.2.iter().map(|m| m.0.clone()).filter(|n| b.iter().any(|r| r.2.iter().any(|m| m.0 == *n))).collect())
        .unwrap_or_default();
    let (ia, sa) = intervals(a, &names);
    let (ib, sb) = intervals(b, &names);
    let mut s =
        format!("# timings-compare (seconds)\n# A: {} ({})\n# B: {} ({})\n", labels.0, engine(a), labels.1, engine(b));
    for (set, skipped) in [("A", &sa), ("B", &sb)] {
        if !skipped.is_empty() {
            let _ = writeln!(s, "# {set}: runs without every mark, left out: {}", skipped.join(" "));
        }
    }
    let _ = writeln!(
        s,
        "\ninterval\tA_n\tA_mean\tA_stdev\tA_median\tA_p95\tA_p99\tA_min\tA_max\t\
         B_n\tB_mean\tB_stdev\tB_median\tB_p95\tB_p99\tB_min\tB_max\tB/A_mean\tB/A_median"
    );
    let stats = |v: &[f64]| -> (String, f64, f64) {
        if v.is_empty() {
            return ("0\t-\t-\t-\t-\t-\t-\t-".into(), f64::NAN, f64::NAN);
        }
        let mut sorted: Vec<f64> = v.iter().map(|x| x / 1000.0).collect();
        sorted.sort_by(f64::total_cmp);
        let (mean, sd) = mean_sd(&sorted);
        let median = bench::quantile(&sorted, 0.5);
        let text = format!(
            "{}\t{mean:.3}\t{sd:.3}\t{median:.3}\t{:.3}\t{:.3}\t{:.3}\t{:.3}",
            sorted.len(),
            bench::quantile(&sorted, 0.95),
            bench::quantile(&sorted, 0.99),
            sorted[0],
            sorted[sorted.len() - 1]
        );
        (text, mean, median)
    };
    for ((name, va), (_, vb)) in ia.iter().zip(&ib) {
        let ((ta, ma, da), (tb, mb, db)) = (stats(va), stats(vb));
        let _ = writeln!(s, "{name}\t{ta}\t{tb}\t{:.4}\t{:.4}", mb / ma, db / da);
    }
    let _ = writeln!(
        s,
        "\n# A mark's time is when its step ran (`mark`, `log-frames`) or when the matching capture started \
         (`wait-like`, `wait-luma`, polled every {} ms); `launch` is the engine's spawn. Quantiles interpolate \
         linearly. B/A above 1: B takes longer.",
        POLL.as_millis()
    );
    s
}

/// `targets timings-compare <runA> <runB>`: print the comparison and write
/// it into `<runB>/timings-compare-<A's name>.txt` (D822).
pub fn timings_compare(args: &[String]) -> Result<()> {
    let [a, b] = args else {
        return Err("usage: targets timings-compare <run directory A> <run directory B>".into());
    };
    let (a, b) = (PathBuf::from(a), PathBuf::from(b));
    let text =
        compare_timings(&read_timings(&a)?, &read_timings(&b)?, (&a.display().to_string(), &b.display().to_string()));
    print!("{text}");
    let name = a.file_name().unwrap_or_default().to_string_lossy();
    let file = b.join(format!("timings-compare-{name}.txt"));
    util::write(&file, &text)?;
    println!("wrote {}", file.display());
    Ok(())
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

    /// D745: each program gets its lookup-miss log by an absolute path.
    #[test]
    fn programs_get_a_lookup_miss_log_in_the_run_directory() {
        let cmd = with_miss_log(Command::new("true"), Path::new("target/x/gui"), MISSES);
        let env: Vec<_> = cmd.get_envs().collect();
        assert_eq!(env.len(), 1);
        assert_eq!(env[0].0, "MINWINE_LOOKUP_MISSES");
        let v = PathBuf::from(env[0].1.unwrap());
        assert!(v.is_absolute() && v.ends_with("target/x/gui/lookup-misses"), "{v:?}");
    }

    #[test]
    fn a_release_run_takes_only_a_matching_release_guest_set() {
        let dir = std::env::temp_dir().join(format!("minwine-guest-set-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let sys32 = dir.join("system32");
        std::fs::create_dir_all(&sys32).unwrap();
        std::fs::write(sys32.join("ntdll.dll"), "n").unwrap();
        let opts = |s: &str| parse_run_options(&s.split_whitespace().map(String::from).collect::<Vec<_>>());
        let release = opts("t --engine minwine --release").unwrap();
        let default = opts("t --engine minwine").unwrap();
        let debug = opts("t --engine minwine --debug").unwrap();
        let proton = opts("t --engine proton").unwrap();
        let refused = |o: &RunOptions, want: &str| {
            let e = check_guest_set(&sys32, o).unwrap_err();
            assert!(e.starts_with("targets run: ") && e.contains(want), "{e}");
            assert!(e.contains("Run `cargo xtask guest-dlls --release` first"), "{e}");
        };
        // Unmarked.
        refused(&release, "has no profile marker");
        refused(&default, "has no profile marker");
        assert!(check_guest_set(&sys32, &debug).is_ok() && check_guest_set(&sys32, &proton).is_ok());
        // Debug.
        guest::write_marker(&sys32, guest::Profile::Debug, "abc", vec!["ntdll.dll".into()]).unwrap();
        refused(&release, "holds a debug guest DLL set");
        assert!(check_guest_set(&sys32, &debug).is_ok());
        // Release, then changed after the marker (a mixed set).
        guest::write_marker(&sys32, guest::Profile::Release, "abc", vec!["ntdll.dll".into()]).unwrap();
        assert!(check_guest_set(&sys32, &release).is_ok() && check_guest_set(&sys32, &debug).is_ok());
        std::fs::write(sys32.join("ntdll.dll"), "a debug ntdll").unwrap();
        refused(&release, "no longer matches its marker");
        assert!(check_guest_set(&sys32, &debug).is_ok());
        // A marked file removed.
        guest::write_marker(&sys32, guest::Profile::Release, "abc", vec!["ntdll.dll".into()]).unwrap();
        std::fs::remove_file(sys32.join("ntdll.dll")).unwrap();
        refused(&release, "ntdll.dll is missing");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn run_options_default_to_the_release_engine() {
        let opts = |s: &str| parse_run_options(&s.split_whitespace().map(String::from).collect::<Vec<_>>());
        let o = opts("chocolate-doom --engine minwine").unwrap();
        assert_eq!((o.id.as_str(), o.engine, o.debug), ("chocolate-doom", Some(EngineKind::Minwine), false));
        assert!(!opts("t --engine minwine --release").unwrap().debug);
        assert!(opts("t --engine minwine --debug").unwrap().debug);
        assert!(opts("t --engine minwine --debug --debug").unwrap().debug);
        assert!(opts("t --engine minwine --debug --release").is_err());
        assert!(opts("t --engine minwine --release --debug").is_err());
        assert!(opts("t --engine proton --debug").is_err());
        assert!(!opts("t --engine proton --release").unwrap().debug);
        assert!(opts("t").is_err());
    }

    #[test]
    fn case_files_parse() {
        let c = case(&format!(
            "companion = wad {H} https://example.org/x/wad.zip\nunpack = artifact .\nunpack = wad data\n\
             copy = data/a.wad a.wad\nfixture = f.txt f.txt\nverify = a.exe {H}\n\
             [run first]\nexe = a.exe\narg = -x\narg = two words\nenv = SDL_RENDER_DRIVER=software\n\
             timeout-seconds = 30\nstep = wait-window *A* 5\nstep = launch b.txt\nstep = key ctrl+s\n\
             step = text hello world\nstep = click 10 20\nstep = sleep 100\nstep = key alt+F4 Next\n\
             step = click 5 6 right\nstep = capture page\nstep = capture corner 0 0 64 32\n\
             check = exit 0\ncheck = stderr-line timed * gametics*\ncheck = stdout-count 3 page*\n\
             check = file-same f.txt f.txt\ncheck = launched-exit 0 5\n"
        ))
        .unwrap();
        assert_eq!(c.companions[0].file_name(), "wad.zip");
        assert_eq!(c.stages.len(), 5);
        let r = &c.runs[0];
        assert_eq!(r.args, ["-x", "two words"]);
        assert_eq!(r.timeout, Duration::from_secs(30));
        assert_eq!(r.steps[2], Step::Key(vec!["ctrl+s".into()]));
        assert_eq!(r.steps[3], Step::Text("hello world".into()));
        assert_eq!(r.steps[4], Step::Click(10, 20, Button::Left));
        assert_eq!(r.steps[6], Step::Key(vec!["alt+F4".into(), "Next".into()]));
        assert_eq!(r.steps[7], Step::Click(5, 6, Button::Right));
        assert_eq!(r.steps[8], Step::Capture { name: "page".into(), region: None });
        assert_eq!(r.steps[9], Step::Capture { name: "corner".into(), region: Some((0, 0, 64, 32)) });
        assert_eq!(step_text(&r.steps[9]), "capture corner 0 0 64 32");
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
            "step = click 1 2 side\n",
            "step = click 1 2 left 3\n",
            "step = key ctrl+s hyper+x\n",
            "step = capture\n",
            "step = capture Bad\n",
            "step = capture c 0 0 10\n",
            "step = capture c 0 0 0 10\n",
            "step = capture c 1200 0 100 10\n",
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
        assert!(check_cases(&root, &ts).unwrap() >= 5);
        let gow = ts.iter().find(|t| t.id == "god-of-war-2018").unwrap();
        let c = load_case(&root, gow, &case_path(&root, &gow.id)).unwrap();
        assert!(c.installed.is_some() && c.steam_app.is_some() && c.audio && c.runs.len() >= 2);
        assert!(c.runs.iter().all(|r| r.ends_by_timeout()));
        // The parked opening case (D822) still parses: warmup, warm-opening,
        // m1 to m5, its reference frames beside it.
        let o = load_case(&root, gow, &root.join(CASES).join(&gow.id).join("opening.txt")).unwrap();
        assert_eq!(o.runs.len(), 7);
        for f in ["main-menu.ppm", "difficulty.ppm", "axe-prompt.ppm"] {
            assert!(root.join(CASES).join(&gow.id).join(f).is_file(), "{f}");
        }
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
        exec_with(run, script, dir, &Input::default())
    }

    fn exec_with(run: &Run, script: &str, dir: &Path, input: &Input) -> Outcome {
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
        let x = Exec {
            app: &app,
            scope: &app,
            out: &dir.join("runs"),
            token: &token,
            input,
            command: &command,
            after: &|| {},
        };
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

    fn tool(dir: &Path, name: &str, body: &str) -> PathBuf {
        let p = dir.join(name);
        std::fs::write(&p, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
        p
    }

    #[test]
    fn every_key_the_grammar_accepts_has_a_keycode() {
        let mut keys: Vec<String> = NAMED_KEYS.iter().map(|k| k.to_string()).collect();
        keys.extend(('a'..='z').chain('0'..='9').map(String::from));
        keys.extend((1..=12).map(|n| format!("F{n}")));
        for k in &keys {
            assert!(valid_key(k), "{k}");
            for m in ["", "ctrl+", "alt+", "shift+", "super+", "ctrl+shift+alt+super+"] {
                let ev = key_events(&Step::Key(vec![format!("{m}{k}")])).unwrap();
                assert!(!ev.is_empty(), "{m}{k}");
            }
        }
        let ev = key_events(&Step::Key(vec!["ctrl+shift+z".into(), "Next".into(), "super+a".into()])).unwrap();
        assert_eq!(
            wayland::describe(&ev),
            "+29 m4 +42 m5 +44 -44 -42 m4 -29 m0 +109 -109 +125 m64 +30 -30 -125 m0",
            "modifiers go down with their masks and come back in reverse; real evdev codes"
        );
        // Text: every printable ASCII character is accepted; others are refused.
        let all: String = (' '..='~').collect();
        assert!(parse_step(&format!("text x{all}"), sway::SIZE).is_ok());
        assert!(parse_step("text café", sway::SIZE).unwrap_err().contains("no key types"));
    }

    #[test]
    fn a_missing_tool_makes_the_run_not_run_and_the_program_is_not_started() {
        let dir = scratch("missing");
        let text = "[run r]\nexe = fake.exe\nstep = sleep 10\nstep = key ctrl+s\nstep = capture c\n\
                    check = exit 0\ncheck = stdout-line x\n";
        let run = parse_case("t", "c", text).unwrap().runs.remove(0);
        let o = exec(&run, "echo x; : > started", &dir);
        assert_eq!(o.status, Status::NotRun, "{o:?}");
        let why = o.steps[0].1.as_ref().unwrap_err();
        assert!(why.contains(": grim not on PATH"), "key steps need no host tool: {why}");
        assert!(!dir.join("app/started").exists(), "the program was not started");
        // A run with no input steps needs no tool.
        let run = parse_case("t", "c", "[run r]\nexe = fake.exe\ncheck = exit 0\ncheck = stdout-line x\n")
            .unwrap()
            .runs
            .remove(0);
        assert_eq!(exec(&run, "echo x", &dir).status, Status::Pass);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn input_steps_reach_the_tools_with_the_run_session_and_launches_are_timed() {
        let dir = scratch("steps");
        let bin = scratch("steps-bin");
        let calls = dir.join("calls");
        // Stand-ins: each tool records its name, arguments and the session
        // it was given; the compositor records the Wayland requests.
        let record = format!(
            "echo \"$(basename \"$0\") $* [$WAYLAND_DISPLAY $XDG_RUNTIME_DIR ${{DISPLAY:-no-x}}]\" >> {}",
            calls.display()
        );
        let comp =
            wayland::fake::Compositor::start(&dir, &["wl_seat", wayland::VIRTUAL_KEYBOARD, wayland::VIRTUAL_POINTER]);
        let input = Input {
            socket: Some(comp.socket.clone()),
            remove: vec!["DISPLAY".into()],
            env: vec![("WAYLAND_DISPLAY".into(), "wayland-9".into()), ("XDG_RUNTIME_DIR".into(), "/rt".into())],
            ipc: PathBuf::from("/rt/sway-ipc.sock"),
            swaymsg: Some(tool(
                &bin,
                "swaymsg",
                &format!(
                    "{record}\ncase \"$*\" in *get_seats*) echo '[{{\"name\": \"seat0\", \"capabilities\": 2}}]';; esac"
                ),
            )),
            grim: Some(tool(&bin, "grim", &format!("{record}\nfor a; do last=$a; done; printf png > \"$last\""))),
            layout: false,
        };
        let text = "[run r]\nexe = fake.exe\ntimeout-seconds = 20\nstep = launch second\nstep = sleep 200\n\
                    step = key ctrl+s Return\nstep = text Mw-\nstep = click 10 20 right\n\
                    step = capture page 0 0 64 32\ncheck = exit 0\ncheck = launched-exit 0 5\n";
        let run = parse_case("t", "c", text).unwrap().runs.remove(0);
        let o = exec_with(&run, "sleep 3", &dir, &input);
        assert_eq!(o.status, Status::Pass, "{o:?}");
        let log = comp.stop();
        // The pointer and the keyboard are held before the program starts
        // (D734); the keys go through the keyboard with real evdev codes.
        let want = [
            "bind zwlr_virtual_pointer_manager_v1 1",
            "create_virtual_pointer",
            "sync",
            "bind wl_seat 1",
            "bind zwp_virtual_keyboard_manager_v1 1",
            "create_virtual_keyboard wl_seat",
            "keymap 1 sealed",
            "sync",
            // ctrl+s Return
            "key 29 1",
            "modifiers 4 0 0 0",
            "key 31 1",
            "key 31 0",
            "key 29 0",
            "modifiers 0 0 0 0",
            "key 28 1",
            "key 28 0",
            "sync",
            // Mw-
            "key 42 1",
            "modifiers 1 0 0 0",
            "key 50 1",
            "key 50 0",
            "key 42 0",
            "modifiers 0 0 0 0",
            "key 17 1",
            "key 17 0",
            "key 12 1",
            "key 12 0",
            "sync",
        ];
        let got: Vec<&str> = log.requests.iter().map(String::as_str).collect();
        assert_eq!(got, want, "{log:?}");
        assert_eq!(o.steps[2].1.as_ref().unwrap(), "key ctrl+s Return: +29 m4 +31 -31 -29 m0 +28 -28");
        let input_log = std::fs::read_to_string(dir.join("runs/r/input.log")).unwrap();
        assert!(input_log.contains("$ keyboard text Mw-: +42 m1 +50 -50 -42 m0 +17 -17 +12 -12"), "{input_log}");
        let got = std::fs::read_to_string(&calls).unwrap();
        let session = "[wayland-9 /rt no-x]";
        // The seat is polled until it shows the keyboard.
        assert!(got.lines().next().unwrap().contains("-r -t get_seats"), "{got}");
        let lines: Vec<&str> = got.lines().filter(|l| !l.contains("get_seats")).collect();
        let want = [
            format!("swaymsg -s /rt/sway-ipc.sock seat seat0 cursor set 10 20 {session}"),
            format!("swaymsg -s /rt/sway-ipc.sock seat seat0 cursor press button3 {session}"),
            format!("swaymsg -s /rt/sway-ipc.sock seat seat0 cursor release button3 {session}"),
        ];
        assert_eq!(lines[..3], want.iter().map(String::as_str).collect::<Vec<_>>()[..]);
        assert!(lines[3].starts_with("grim -g 0,0 64x32 ") && lines[3].ends_with(session), "{got}");
        assert!(dir.join("runs/r/capture-page.png").is_file());
        let detail = o.steps[5].1.as_ref().unwrap();
        assert!(detail.starts_with("capture-page.png sha256 "), "{detail}");
        // A tool that fails fails its step, and the run is an error.
        let failing = Input { grim: Some(tool(&bin, "grim-fails", "exit 1")), ..input };
        let comp =
            wayland::fake::Compositor::start(&dir, &["wl_seat", wayland::VIRTUAL_KEYBOARD, wayland::VIRTUAL_POINTER]);
        let failing = Input { socket: Some(comp.socket.clone()), ..failing };
        // `exec`: dash forks the last command of `sh -c` where bash execs it,
        // and a forked `sleep` would outlive the killed shell as a leak.
        let o = exec_with(&run, "exec sleep 30", &dir, &failing);
        assert_eq!(o.status, Status::Error, "{o:?}");
        assert!(o.steps[5].1.as_ref().unwrap_err().contains("ended 1"), "{o:?}");
        assert!(o.leaked.is_empty(), "{o:?}");
        comp.stop();
        // A compositor without the virtual keyboard: the program is not started.
        let comp = wayland::fake::Compositor::start(&dir, &["wl_seat", wayland::VIRTUAL_POINTER]);
        let bare = Input { socket: Some(comp.socket.clone()), ..failing };
        let o = exec_with(&run, ": > started", &dir, &bare);
        assert_eq!(o.status, Status::Error, "{o:?}");
        assert!(o.steps[0].1.as_ref().unwrap_err().contains("offers no zwp_virtual_keyboard_manager_v1"), "{o:?}");
        assert!(!dir.join("app/started").exists());
        comp.stop();
        // A seat that never shows the held keyboard: the program is not started.
        let comp =
            wayland::fake::Compositor::start(&dir, &["wl_seat", wayland::VIRTUAL_KEYBOARD, wayland::VIRTUAL_POINTER]);
        let blind = Input {
            socket: Some(comp.socket.clone()),
            swaymsg: Some(tool(&bin, "swaymsg-blind", "echo '[{\"name\": \"seat0\", \"capabilities\": 0}]'")),
            ..bare
        };
        let o = exec_with(&run, ": > started", &dir, &blind);
        assert_eq!(o.status, Status::Error, "{o:?}");
        assert!(o.steps[0].1.as_ref().unwrap_err().contains("did not reach seat0"), "{o:?}");
        assert!(!dir.join("app/started").exists());
        comp.stop();
        std::fs::remove_dir_all(dir).unwrap();
        std::fs::remove_dir_all(bin).unwrap();
    }

    #[test]
    fn a_wine_server_directory_is_named_by_the_prefix_and_removed_only_when_bare() {
        use std::os::unix::fs::MetadataExt;
        let dir = scratch("wineserver");
        let m = std::fs::metadata(&dir).unwrap();
        let name = wine_server_dir(&dir).unwrap();
        assert!(name.ends_with(format!("server-{:x}-{:x}", m.dev(), m.ino())), "{}", name.display());
        assert!(name.to_string_lossy().starts_with("/tmp/.wine-"));
        let server = dir.join("server-1-2");
        std::fs::create_dir(&server).unwrap();
        std::fs::write(server.join("lock"), b"").unwrap();
        assert_eq!(remove_server_dir(&server), None);
        assert!(!server.exists());
        std::fs::create_dir(&server).unwrap();
        std::fs::write(server.join("lock"), b"").unwrap();
        std::fs::write(server.join("other"), b"").unwrap();
        assert!(remove_server_dir(&server).unwrap().contains("other"), "anything else stays, reported");
        assert!(server.join("lock").exists());
        assert_eq!(remove_server_dir(&dir.join("absent")), None);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn seat_capabilities_are_read_from_get_seats() {
        let j = "[\n  {\n    \"name\": \"seat0\",\n    \"capabilities\": 3,\n    \"focus\": 4\n  }\n]";
        assert_eq!(seat_capabilities(j), Some(3));
        assert_eq!(seat_capabilities("[{\"name\": \"seat1\", \"capabilities\": 3}]"), None);
        assert_eq!(seat_capabilities("[]"), None);
    }

    #[test]
    fn a_program_that_ends_ends_its_wait_for_a_window() {
        let dir = scratch("window");
        let input = Input { socket: Some(dir.join("no-compositor")), ..Input::default() };
        let text = "[run r]\nexe = fake.exe\nstep = wait-window *A* 30\ncheck = exit 3\ncheck = stdout-line x\n";
        let run = parse_case("t", "c", text).unwrap().runs.remove(0);
        let start = Instant::now();
        let o = exec_with(&run, "echo x; exit 3", &dir, &input);
        assert!(start.elapsed() < Duration::from_secs(10), "not waited out");
        assert_eq!((o.status.clone(), o.ended.as_str()), (Status::Error, "3"), "{o:?}");
        assert!(o.steps[0].1.as_ref().unwrap_err().contains("the program ended"), "{o:?}");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn only_a_full_pass_is_a_pass() {
        let o = |status| Outcome {
            name: "r".into(),
            status,
            ended: String::new(),
            steps: Vec::new(),
            checks: Vec::new(),
            leaked: Vec::new(),
            frametimes: None,
            marks: Vec::new(),
            state: Vec::new(),
        };
        assert_eq!(verdict(&[o(Status::Pass), o(Status::Pass)], &[]), "pass");
        assert_eq!(verdict(&[o(Status::Pass), o(Status::NotRun)], &[]), "not-run");
        assert_eq!(verdict(&[o(Status::NotRun), o(Status::Fail)], &[]), "fail");
        assert_eq!(verdict(&[o(Status::Timeout)], &[]), "fail");
        assert_eq!(verdict(&[o(Status::Pass)], &["1 leaked".into()]), "fail");
    }

    // ------------------------------------------------ installed games, Proton, frame times

    const GOW: &str = "installed = GodOfWar\nblank = exec/crs-handler.exe\nblank = exec/crs-uploader.exe\n\
                       steam-app = 1593500\naudio = private-sink\ncompositor = gles2 1920x1080\n";

    #[test]
    fn installed_steam_and_measured_cases_parse() {
        let c = case(&format!(
            "{GOW}[run m1]\nexe = GoW.exe\nenv = DXVK_CONFIG=dxgi.syncInterval=0;dxgi.maxFrameRate=0\n\
             host-env = PROTON_LOG=0\ntimeout-seconds = 180\nframetimes = mangohud 60 60\n\
             step = capture wide 1200 0 700 1080\ncheck = timed-out\ncheck = output-line dxvk/GoW_d3d11.log *DXVK*\n"
        ))
        .unwrap();
        assert_eq!(c.installed.as_deref(), Some("GodOfWar"));
        assert_eq!(c.blanks, ["exec/crs-handler.exe", "exec/crs-uploader.exe"]);
        assert_eq!(c.steam_app.as_deref(), Some("1593500"));
        assert!(c.audio);
        assert_eq!((c.compositor.renderer.as_str(), c.compositor.size), ("gles2", (1920, 1080)));
        let r = &c.runs[0];
        assert_eq!(r.env, [("DXVK_CONFIG".to_string(), "dxgi.syncInterval=0;dxgi.maxFrameRate=0".to_string())]);
        assert_eq!(r.host_env, [("PROTON_LOG".to_string(), "0".to_string())]);
        assert_eq!(r.frametimes, Some((LogFrom::Seconds(60), 60)));
        assert_eq!(r.steps[0], Step::Capture { name: "wide".into(), region: Some((1200, 0, 700, 1080)) });
        assert_eq!(r.checks[0].0, Check::TimedOut);
        assert_eq!(r.checks[1].0, Check::OutputLine("dxvk/GoW_d3d11.log".into(), "*DXVK*".into()));
        assert!(r.ends_by_timeout());
        // The defaults: no installed app, no audio, pixman at 1280x800.
        let plain = case("[run r]\nexe = a.exe\ncheck = exit 0\ncheck = stdout-line x\n").unwrap();
        assert!(plain.installed.is_none() && !plain.audio && plain.compositor == sway::Options::default());
        assert!(!plain.runs[0].ends_by_timeout());
    }

    #[test]
    fn installed_steam_and_measured_cases_are_validated() {
        let run = "[run r]\nexe = a.exe\ntimeout-seconds = 100\ncheck = timed-out\ncheck = stdout-line x\n";
        assert!(case(&format!("{GOW}{run}")).is_ok());
        for bad in [
            "blank = exec/x.exe\n",
            "steam-app = 7\n",
            "installed = ../up\n",
            "installed = G\nunpack = artifact .\n",
            &format!("installed = G\ncompanion = c {H} https://e/a.zip\n"),
            "installed = G\nfixture = f.txt f.txt\n",
            "installed = G\nsteam-app = 01\n",
            "installed = G\nsteam-app = 12a\n",
            "audio = pulse\n",
            "audio = private-sink\naudio = private-sink\n",
            "compositor = vulkan 10x10\n",
            "compositor = gles2 0x10\n",
            "compositor = gles2 1920\n",
        ] {
            assert!(case(&format!("{bad}{run}")).is_err(), "{bad}");
        }
        assert!(case(&format!("installed = G\nverify = GoW.exe {H}\n{run}")).is_ok(), "verify checks in place");
        for bad in [
            "frametimes = mangohud 40 60\n",
            "frametimes = mangohud 10 0\n",
            "frametimes = fraps 1 2\n",
            "frametimes = mangohud 1\n",
            "frametimes = mangohud 1 2\nframetimes = mangohud 1 2\n",
            "host-env = BAD-NAME=1\n",
            "host-env = MINWINE_TARGET_RUN=x\n",
            "check = timed-out now\n",
            "check = exit 0\n",
            "check = output-line ../x y\n",
            "step = capture c 1200 0 100 10\n",
        ] {
            assert!(case(&format!("{run}{bad}")).is_err(), "{bad}");
        }
        assert!(case(&format!("{run}frametimes = mangohud 39 60\n")).is_ok());
        // A wide region fits a wider output only.
        assert!(case(&format!("compositor = pixman 1920x1080\n{run}step = capture c 1200 0 100 10\n")).is_ok());
    }

    #[test]
    fn a_local_only_target_runs_from_its_installed_folder_only() {
        let root = scratch("local-only");
        let fields = |availability: &str| {
            let mut f = std::collections::BTreeMap::new();
            f.insert("availability".to_string(), availability.to_string());
            f.insert("artifact".to_string(), "GoW.exe".to_string());
            f.insert("source".to_string(), "the user's Steam library".to_string());
            f
        };
        let path = root.join("case.txt");
        let run = "[run r]\nexe = GoW.exe\ncheck = timed-out\ncheck = stdout-line x\n";
        let local = Target { id: "g".into(), fields: fields("local-only") };
        let free = Target { id: "g".into(), fields: fields("free") };
        std::fs::write(&path, format!("installed = GodOfWar\n{run}")).unwrap();
        let c = load_case(&root, &local, &path).unwrap();
        assert!(downloads(&local, &c).unwrap().is_empty(), "nothing is downloaded");
        assert!(load_case(&root, &free, &path).unwrap_err().contains("local-only"));
        std::fs::write(&path, run).unwrap();
        assert!(load_case(&root, &local, &path).unwrap_err().contains("needs it"));
        // The installed folder: the artifact's hash, `verify` and blanks.
        let steam = root.join("steam");
        let app = steam.join("steamapps/common/GodOfWar");
        std::fs::create_dir_all(app.join("exec")).unwrap();
        std::fs::write(app.join("GoW.exe"), b"MZ").unwrap();
        std::fs::write(app.join("exec/crs-handler.exe"), b"MZ").unwrap();
        let hash = corpus::sha256(&app.join("GoW.exe")).unwrap();
        let mut t = Target { id: "g".into(), fields: fields("local-only") };
        t.fields.insert("sha256".into(), hash.clone());
        let c = case(&format!("installed = GodOfWar\nblank = exec/crs-handler.exe\nverify = GoW.exe {hash}\n{run}"))
            .unwrap();
        let (got, record) = installed_app(&t, &c, &steam).unwrap();
        assert_eq!(got, app);
        assert_eq!(record.len(), 2);
        assert_eq!(record[0].2, hash);
        t.fields.insert("sha256".into(), H.into());
        assert!(installed_app(&t, &c, &steam).unwrap_err().contains("the manifest pins"));
        t.fields.insert("sha256".into(), hash);
        let c = case(&format!("installed = GodOfWar\nblank = exec/crs-uploader.exe\n{run}")).unwrap();
        assert!(installed_app(&t, &c, &steam).unwrap_err().contains("names no file"));
        let c = case(&format!("installed = Other\n{run}")).unwrap();
        assert!(installed_app(&t, &c, &steam).unwrap_err().contains("missing"));
        assert_eq!(std::fs::read(app.join("GoW.exe")).unwrap(), b"MZ", "the folder is only read");
        std::fs::remove_dir_all(root).unwrap();
    }

    fn envs(c: &Command) -> std::collections::BTreeMap<String, Option<String>> {
        c.get_envs()
            .map(|(k, v)| (k.to_string_lossy().into_owned(), v.map(|v| v.to_string_lossy().into_owned())))
            .collect()
    }

    fn argv(c: &Command) -> Vec<String> {
        std::iter::once(c.get_program()).chain(c.get_args()).map(|a| a.to_string_lossy().into_owned()).collect()
    }

    fn gow_host() -> Host {
        Host {
            sandbox: Some(Sandbox {
                unshare: "/usr/bin/unshare".into(),
                app: "/g/GodOfWar".into(),
                empty: "/r/blank".into(),
                blanks: vec!["exec/crs-handler.exe".into(), "exec/crs-uploader.exe".into()],
                uid: 1000,
                gid: 1001,
                no_network: false,
            }),
            steam: Some(("1593500".into(), "/steam".into())),
            audio: true,
        }
    }

    /// A launcher as `Launcher::minwine` and `Launcher::proton` make it,
    /// without building or reading anything.
    fn launcher(kind: EngineKind, host: Host) -> Launcher {
        let run = PathBuf::from("/r");
        let (program, engine_env, verb, prefix) = match kind {
            EngineKind::Minwine => (
                "/b/minwine",
                vec![("MESA_SHADER_CACHE_DIR".to_string(), "/r/cache/mesa".to_string())],
                "run",
                "/r/prefix",
            ),
            EngineKind::Proton => (
                "/p/proton",
                proton_env(bench::Engine::proton("/p/proton".into(), &run).env, &run, &host),
                proton_verb(&host),
                "/r/engines/proton/compatdata",
            ),
        };
        Launcher {
            kind,
            program: program.into(),
            system32: "/s".into(),
            prefix: prefix.into(),
            run,
            engine_env,
            verb,
            host,
            server: None,
            metadata: Json::Null,
        }
    }

    fn measured_run() -> Run {
        case(&format!(
            "{GOW}[run m1]\nexe = GoW.exe\nenv = DXVK_CONFIG=dxgi.syncInterval=0\nhost-env = EXTRA=1\n\
             timeout-seconds = 180\nframetimes = mangohud 60 50\ncheck = timed-out\ncheck = stdout-line x\n"
        ))
        .unwrap()
        .runs
        .remove(0)
    }

    #[test]
    fn an_installed_steam_game_runs_in_the_sandbox_under_minwine() {
        let l = launcher(EngineKind::Minwine, gow_host());
        let r = measured_run();
        let session = session_env(Path::new("/rt"), "wayland-1", "tok", true);
        let c = l.command(Path::new("/g/GodOfWar"), "GoW.exe", &[], &l.run_env(&r, Path::new("/r/runs/m1")), &session);
        let a = argv(&c);
        // The namespace wrapper, as target/gow-work/launch.sh, then the engine.
        let head = [
            "/usr/bin/unshare",
            "--user",
            "--map-root-user",
            "--mount",
            "sh",
            "-c",
            SANDBOX_SCRIPT,
            "sh",
            "/g/GodOfWar",
            "/r/blank",
            "1000",
            "1001",
            "2",
            "exec/crs-handler.exe",
            "exec/crs-uploader.exe",
            "/b/minwine",
            "run",
            "--steam",
            "--console=none",
            "--prefix",
            "/r/prefix",
            "--system32",
            "/s",
        ];
        assert_eq!(a[..head.len()], head.map(String::from)[..]);
        assert_eq!(a.last().unwrap(), "/g/GodOfWar/GoW.exe");
        let guest: Vec<&str> = a.windows(2).filter(|w| w[0] == "--env").map(|w| w[1].as_str()).collect();
        assert_eq!(
            guest,
            [
                "SteamAppId=1593500",
                "SteamGameId=1593500",
                "DXVK_LOG_PATH=Z:\\r\\runs\\m1\\dxvk",
                "DXVK_STATE_CACHE_PATH=Z:\\r\\cache\\dxvk",
                "DXVK_CONFIG=dxgi.syncInterval=0",
            ],
            "the case's own variables last; no SDL dummy driver with the private sink"
        );
        assert_eq!(c.get_current_dir(), Some(Path::new("/g/GodOfWar")));
        let e = envs(&c);
        let set = |k: &str| e.get(k).cloned().flatten();
        assert_eq!(set("MANGOHUD").as_deref(), Some("1"));
        assert_eq!(
            set("MANGOHUD_CONFIG").as_deref(),
            Some(
                "fps_only,alpha=0,background_alpha=0,autostart_log=60,log_duration=50,output_folder=/r/runs/m1/mangohud"
            )
        );
        assert_eq!(set("MANGOHUD_CONFIGFILE").as_deref(), Some("/r/mangohud.conf"));
        assert_eq!(set("XDG_RUNTIME_DIR").as_deref(), Some("/rt"));
        assert_eq!(set("PIPEWIRE_RUNTIME_DIR").as_deref(), Some("/rt"));
        assert_eq!(set("PULSE_SERVER").as_deref(), Some("unix:/rt/no-audio"));
        assert_eq!(set("MESA_SHADER_CACHE_DIR").as_deref(), Some("/r/cache/mesa"));
        assert_eq!(set("EXTRA").as_deref(), Some("1"));
        assert_eq!(set(MARK).as_deref(), Some("tok"));
        for gone in ["PIPEWIRE_REMOTE", "SDL_AUDIODRIVER", "SDL_AUDIO_DRIVER", "LD_PRELOAD", "DISPLAY"] {
            assert_eq!(e.get(gone), Some(&None), "{gone} is removed");
        }
    }

    #[test]
    fn an_installed_steam_game_runs_in_the_same_sandbox_under_proton() {
        let l = launcher(EngineKind::Proton, gow_host());
        let r = measured_run();
        let session = session_env(Path::new("/rt"), "wayland-1", "tok", true);
        let c = l.command(Path::new("/g/GodOfWar"), "GoW.exe", &[], &l.run_env(&r, Path::new("/r/runs/m1")), &session);
        let a = argv(&c);
        assert_eq!(
            a[..15],
            argv(&launcher(EngineKind::Minwine, gow_host()).command(
                Path::new("/g/GodOfWar"),
                "GoW.exe",
                &[],
                &(Vec::new(), Vec::new()),
                &session
            ))[..15],
            "the same wrapper"
        );
        assert_eq!(a[15..], ["/p/proton", "waitforexitandrun", "/g/GodOfWar/GoW.exe"].map(String::from)[..]);
        let e = envs(&c);
        let set = |k: &str| e.get(k).cloned().flatten();
        for (k, v) in [
            ("SteamAppId", "1593500"),
            ("SteamGameId", "1593500"),
            ("STEAM_COMPAT_APP_ID", "1593500"),
            ("STEAM_COMPAT_INSTALL_PATH", "/g/GodOfWar"),
            ("STEAM_COMPAT_CLIENT_INSTALL_PATH", "/steam"),
            ("STEAM_COMPAT_DATA_PATH", "/r/engines/proton/compatdata"),
            ("STEAM_COMPAT_SHADER_PATH", "/r/shadercache"),
            ("PROTON_LOG", "1"),
            ("PROTON_LOG_DIR", "/r/proton-logs"),
            ("XDG_CACHE_HOME", "/r/cache"),
            ("MESA_SHADER_CACHE_DIR", "/r/cache/mesa"),
            ("DXVK_LOG_PATH", "Z:\\r\\runs\\m1\\dxvk"),
            ("DXVK_STATE_CACHE_PATH", "Z:\\r\\cache\\dxvk"),
            ("DXVK_CONFIG", "dxgi.syncInterval=0"),
            ("PROTONFIXES_DISABLE", "1"),
            ("PROTON_FSR4_UPGRADE", "0"),
            ("PROTON_DLSS_UPGRADE", "0"),
            ("PROTON_XESS_UPGRADE", "0"),
            ("PROTON_FFX3_UPGRADE", "0"),
            ("PROTON_FFX4_UPGRADE", "0"),
            ("PROTON_USE_OPTISCALER", "0"),
            ("PROTON_ENABLE_WAYLAND", "1"),
            ("MANGOHUD", "1"),
            ("PIPEWIRE_RUNTIME_DIR", "/rt"),
            ("EXTRA", "1"),
        ] {
            assert_eq!(set(k).as_deref(), Some(v), "{k}");
        }
        // winealsa stays for the private sink (pipewire-alsa); winepulse goes.
        assert!(set("WINEDLLOVERRIDES").unwrap().ends_with(";winedbg.exe=d;winepulse.drv=d"), "{e:?}");
        assert_eq!(e.get("PIPEWIRE_REMOTE"), Some(&None));
        // A case's host-env overrides the engine's own.
        let mut quiet = r.clone();
        quiet.host_env = vec![("PROTON_LOG".into(), "0".into())];
        let c = l.command(Path::new("/g/GodOfWar"), "GoW.exe", &[], &l.run_env(&quiet, Path::new("/o")), &session);
        assert_eq!(envs(&c).get("PROTON_LOG"), Some(&Some("0".to_string())));
    }

    #[test]
    fn a_plain_proton_case_keeps_its_silent_staged_launch() {
        let l = launcher(EngineKind::Proton, Host::default());
        let mut r = measured_run();
        r.frametimes = None;
        let session = session_env(Path::new("/rt"), "wayland-1", "tok", false);
        let c = l.command(Path::new("/r/app"), "a.exe", &["-x".into()], &l.run_env(&r, Path::new("/o")), &session);
        assert_eq!(argv(&c), ["/p/proton", "runinprefix", "/r/app/a.exe", "-x"]);
        let e = envs(&c);
        let set = |k: &str| e.get(k).cloned().flatten();
        assert!(set("WINEDLLOVERRIDES").unwrap().ends_with(";winepulse.drv,winealsa.drv=d"));
        assert_eq!(set("STEAM_COMPAT_CLIENT_INSTALL_PATH").as_deref(), Some("/r/engines/proton/client"));
        assert_eq!(set("SDL_AUDIODRIVER").as_deref(), Some("dummy"));
        assert_eq!(set("PIPEWIRE_REMOTE").as_deref(), Some("minwine-targets-no-audio"));
        assert_eq!(e.get("MANGOHUD"), Some(&None), "the user's MangoHud is not loaded");
        assert!(set("SteamAppId").is_none() && set("STEAM_COMPAT_INSTALL_PATH").is_none());
        // The minwine engine without the case keys: no --steam, no sandbox.
        let l = launcher(EngineKind::Minwine, Host::default());
        let c = l.command(Path::new("/r/app"), "a.exe", &[], &l.run_env(&r, Path::new("/o")), &session);
        let a = argv(&c);
        assert_eq!(a[..3], ["/b/minwine", "run", "--console=none"]);
        assert!(a.contains(&"SDL_AUDIODRIVER=dummy".to_string()) && !a.iter().any(|x| x.starts_with("SteamAppId")));
    }

    const MANGOHUD_CSV: &str = "os,cpu,gpu,ram,kernel,driver,cpuscheduler\n\
        Arch Linux,AMD Ryzen 9,AMD Radeon RX,64 GB,7.3.8-1-cachyos,Mesa 26.1,\n\
        fps,frametime,cpu_load,cpu_power,gpu_load,cpu_temp,gpu_temp,gpu_core_clock,gpu_mem_clock,gpu_vram_used,\
        gpu_power,ram_used,swap_used,process_rss,elapsed\n\
        100.0,10.000,12,30,90,50,60,2500,1250,4.1,300,12.3,0,3.2,10000000\n\
        50.0,20.000,12,30,90,50,60,2500,1250,4.1,300,12.3,0,3.2,30000000\n\
        ,,,,\n\
        125.0,8.000,12,30,90,50,60,2500,1250,4.1,300,12.3,0,3.2,38000000\n\
        \n";

    #[test]
    fn mangohud_logs_are_read_past_their_preamble() {
        let MangoLog { times: ft, elapsed, skipped, loads } = parse_mangohud(MANGOHUD_CSV).unwrap();
        assert_eq!(ft, [10.0, 20.0, 8.0]);
        assert_eq!(loads, (12.0, 90.0), "the frame rows' mean cpu_load and gpu_load");
        assert_eq!(elapsed, ("10000000".to_string(), "38000000".to_string()));
        assert_eq!(skipped, 1);
        // With log_versioning: a version and section lines first.
        let versioned = format!(
            "v1\n0.8.4\n---------------------SYSTEM INFO---------------------\n{}",
            MANGOHUD_CSV.replacen("\nfps,", "\n--------------------FRAME METRICS--------------------\nfps,", 1)
        );
        assert_eq!(parse_mangohud(&versioned).unwrap().times, ft);
        assert!(parse_mangohud("os,cpu\nx,y\n").is_err());
        // The log with the most frames is taken; summaries are not logs.
        let dir = scratch("mangohud");
        assert!(mangohud_stats(&dir).unwrap_err().contains("no MangoHud log"));
        std::fs::write(dir.join("GoW_2026-12-11_10-00-00.csv"), MANGOHUD_CSV).unwrap();
        let short = MANGOHUD_CSV.lines().take(4).collect::<Vec<_>>().join("\n");
        std::fs::write(dir.join("explorer_2026-12-11_10-00-00.csv"), short).unwrap();
        std::fs::write(dir.join("GoW_2026-12-11_10-00-00_summary.csv"), "0.1% Min FPS,1% Min FPS\n1,2\n").unwrap();
        let f = mangohud_stats(&dir).unwrap();
        assert_eq!(f.frames, 3);
        assert!(f.file.starts_with("GoW_2026-12-11_10-00-00.csv (of "), "{}", f.file);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn frame_statistics() {
        let mut ft = vec![10.0; 99];
        ft.push(50.0);
        let f = frame_stats("x.csv", &ft, Default::default()).unwrap();
        let close = |a: f64, b: f64| (a - b).abs() < 1e-9;
        assert_eq!(f.frames, 100);
        assert!(close(f.seconds, 1.04) && close(f.mean_ms, 10.4) && close(f.median_ms, 10.0));
        assert!(close(f.p95_ms, 10.0) && close(f.p99_ms, 10.4), "linear interpolation: {f:?}");
        assert!(close(f.low1_ms, 50.0) && close(f.low1_fps, 20.0), "the slowest 1%: one frame");
        assert!(close(f.min_ms, 10.0) && close(f.max_ms, 50.0));
        assert!(close(f.stdev_ms, 4.0), "sample standard deviation: {f:?}");
        assert!(close(f.mean_fps, 1000.0 / 10.4));
        // 150 frames: the slowest 1% is two frames.
        let mut ft = vec![10.0; 148];
        ft.extend([30.0, 50.0]);
        let f = frame_stats("x.csv", &ft, Default::default()).unwrap();
        assert!(close(f.low1_ms, 40.0) && close(f.low1_fps, 25.0));
        assert!(frame_stats("x", &[1.0], Default::default()).is_err());
        assert!(frame_stats("x", &[1.0, 0.0], Default::default()).is_err());
        assert!(frame_stats("x", &[1.0, f64::NAN], Default::default()).is_err());
    }

    #[test]
    fn frame_time_tables_are_written_read_and_compared() {
        let dir = scratch("frametimes");
        let stats = |name: &str, ms: f64| {
            let f = frame_stats("GoW.csv", &[ms, ms, ms * 2.0], Default::default()).unwrap();
            Outcome {
                name: name.into(),
                status: Status::Pass,
                ended: String::new(),
                steps: Vec::new(),
                checks: Vec::new(),
                leaked: Vec::new(),
                frametimes: Some(f),
                marks: Vec::new(),
                state: Vec::new(),
            }
        };
        let (a, b) = (dir.join("a"), dir.join("b"));
        std::fs::create_dir_all(&a).unwrap();
        std::fs::create_dir_all(&b).unwrap();
        let mut warmup = stats("warmup", 1.0);
        warmup.frametimes = None;
        util::write(
            &a.join("frametimes.tsv"),
            &frametimes_tsv("minwine", &[warmup, stats("m1", 10.0), stats("m2", 12.0)]),
        )
        .unwrap();
        util::write(&b.join("frametimes.tsv"), &frametimes_tsv("proton", &[stats("m1", 20.0), stats("m2", 24.0)]))
            .unwrap();
        let ra = read_frametimes(&a).unwrap();
        assert_eq!(ra.len(), 2, "the warmup has no row");
        assert_eq!((ra[0].0.as_str(), ra[0].1.as_str(), ra[0].2[0], ra[0].2[3]), ("m1", "minwine", 3.0, 10.0));
        frametimes_compare(&[a.display().to_string(), b.display().to_string()]).unwrap();
        let text = std::fs::read_to_string(b.join("frametimes-compare-a.txt")).unwrap();
        assert!(text.contains("# A: ") && text.contains("(minwine)") && text.contains("(proton)"), "{text}");
        assert!(text.lines().any(|l| l == "median_ms\t11.000\t1.414\t22.000\t2.828\t2.0000"), "{text}");
        let fps = text.lines().find(|l| l.starts_with("mean_fps\t")).unwrap();
        assert!(fps.ends_with("\t0.5000"), "{fps}");
        assert!(text.lines().any(|l| l.starts_with("min_ms\t") && l.ends_with("\t-")));
        assert!(text.contains("B\tm2\tproton\t3\t"), "{text}");
        assert!(read_frametimes(&dir).is_err());
        assert!(frametimes_compare(&[a.display().to_string()]).is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_run_that_ends_by_its_timeout_is_stopped_whole_and_judged_by_its_checks() {
        let dir = scratch("timed-out");
        let text = "[run r]\nexe = fake.exe\ntimeout-seconds = 1\ncheck = timed-out\n\
                    check = output-line log.txt written\n";
        let run = parse_case("t", "c", text).unwrap().runs.remove(0);
        // A child in the group ignores nothing: SIGTERM ends both.
        let o = exec(&run, "echo written > ../runs/r/log.txt; sleep 30 & exec sleep 30", &dir);
        assert_eq!(o.status, Status::Pass, "{o:?}");
        assert!(o.ended.starts_with("timed out"), "{o:?}");
        assert!(o.leaked.is_empty(), "the group was stopped, not leaked: {o:?}");
        // One that ignores SIGTERM is killed after the grace.
        let start = Instant::now();
        let o = exec(&run, "echo written > ../runs/r/log.txt; trap '' TERM; sleep 30 & exec sleep 30", &dir);
        assert_eq!(o.status, Status::Pass, "{o:?}");
        assert!(start.elapsed() < Duration::from_secs(15));
        // A process that left the group is still a leak.
        let o = exec(&run, "echo written > ../runs/r/log.txt; setsid sleep 31 & exec sleep 30", &dir);
        assert_eq!(o.status, Status::Fail, "{o:?}");
        assert_eq!(o.leaked.len(), 1, "{o:?}");
        // `end` stops it at once, as the timeout would.
        let ending = parse_case("t", "c", &text.replace("timeout-seconds = 1", "timeout-seconds = 60\nstep = end"))
            .unwrap()
            .runs
            .remove(0);
        let start = Instant::now();
        let o = exec(&ending, "echo written > ../runs/r/log.txt; sleep 30 & exec sleep 30", &dir);
        assert_eq!(o.status, Status::Pass, "{o:?}");
        assert!(start.elapsed() < Duration::from_secs(10) && o.leaked.is_empty(), "{o:?}");
        for bad in ["step = end\nstep = sleep 1\n", "step = end\nstep = end\n"] {
            assert!(parse_case("t", "c", &format!("{text}{bad}")).is_err(), "{bad}");
        }
        let exits = "[run r]\nexe = fake.exe\nstep = end\ncheck = exit 0\ncheck = stdout-line x\n";
        assert!(parse_case("t", "c", exits).is_err(), "`end` is for a run that ends by its timeout");
        // A program that exits early fails `timed-out`; a missing line fails.
        assert_eq!(exec(&run, "echo written > ../runs/r/log.txt; exit 0", &dir).status, Status::Fail);
        assert_eq!(exec(&run, "rm -f ../runs/r/log.txt; exec sleep 30", &dir).status, Status::Fail);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_measured_run_holds_only_with_its_frame_times() {
        let dir = scratch("measured");
        let text = "[run m]\nexe = fake.exe\ntimeout-seconds = 20\nframetimes = mangohud 1 2\ncheck = exit 0\n\
                    check = stdout-line x\n";
        let run = parse_case("t", "c", text).unwrap().runs.remove(0);
        std::fs::create_dir_all(dir.join("runs/m/mangohud")).unwrap();
        let o = exec(&run, "echo x", &dir);
        assert_eq!(o.status, Status::Fail, "no log: {o:?}");
        assert!(o.checks.last().unwrap().2.contains("no MangoHud log"), "{o:?}");
        std::fs::write(dir.join("runs/m/mangohud/GoW_1.csv"), MANGOHUD_CSV).unwrap();
        let o = exec(&run, "echo x", &dir);
        assert_eq!(o.status, Status::Pass, "{o:?}");
        assert_eq!(o.frametimes.as_ref().unwrap().frames, 3);
        assert_eq!(o.checks.last().unwrap().0, "frametimes = mangohud 1 2");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_session_joins_the_private_sink_only_with_audio() {
        let (remove, set) = session_env(Path::new("/rt"), "wayland-1", "tok", false);
        let has = |set: &[(String, String)], k: &str| set.iter().any(|(n, _)| n == k);
        assert!(has(&set, "PIPEWIRE_REMOTE") && has(&set, "SDL_AUDIODRIVER") && !has(&set, "PIPEWIRE_RUNTIME_DIR"));
        assert!(remove.iter().any(|k| k == "MANGOHUD") && remove.iter().any(|k| k == "PIPEWIRE_RUNTIME_DIR"));
        let (remove, set) = session_env(Path::new("/rt"), "wayland-1", "tok", true);
        assert!(!has(&set, "PIPEWIRE_REMOTE") && !has(&set, "SDL_AUDIODRIVER"));
        assert!(set.contains(&("PIPEWIRE_RUNTIME_DIR".into(), "/rt".into())));
        assert!(set.contains(&("XDG_RUNTIME_DIR".into(), "/rt".into())));
        assert!(remove.iter().any(|k| k == "SDL_AUDIO_DRIVER") && remove.iter().any(|k| k == "PIPEWIRE_REMOTE"));
    }

    #[test]
    fn run_options_take_a_proton_folder_for_proton_only() {
        let opts = |s: &str| parse_run_options(&s.split_whitespace().map(String::from).collect::<Vec<_>>());
        let o = opts("god-of-war-2018 --engine proton --proton /p/proton-x --release").unwrap();
        assert_eq!(o.proton.as_deref(), Some(Path::new("/p/proton-x")));
        assert!(opts("g --engine minwine --proton /p").is_err());
        assert!(opts("g --engine proton --proton").is_err());
        assert!(opts("g --engine proton").unwrap().proton.is_none());
    }

    /// A solid `w`x`h` image of one colour.
    fn solid(w: u32, h: u32, rgb: [u8; 3]) -> Ppm {
        Ppm { width: w, height: h, rgb: rgb.repeat((w * h) as usize) }
    }

    #[test]
    fn ppm_images_parse_and_compare() {
        let a = solid(4, 2, [10, 20, 30]);
        assert_eq!(Ppm::parse(&a.bytes()).unwrap(), a);
        // grim's header, and a comment.
        let mut with_comment = b"P6\n# by hand\n4 2\n255\n".to_vec();
        with_comment.extend_from_slice(&a.rgb);
        assert_eq!(Ppm::parse(&with_comment).unwrap(), a);
        assert!(Ppm::parse(b"P5\n1 1\n255\n\x00").is_err(), "greyscale");
        assert!(Ppm::parse(b"P6\n1 1\n65535\n\x00\x00\x00\x00\x00\x00").is_err(), "16-bit samples");
        assert!(Ppm::parse(b"P6\n2 1\n255\n\x00\x00\x00").is_err(), "short");
        assert!(Ppm::parse(b"P6\n2").is_err());
        let b = solid(4, 2, [20, 20, 0]);
        assert!((a.difference(&b).unwrap() - 40.0 / 3.0).abs() < 1e-9);
        assert_eq!(a.difference(&a).unwrap(), 0.0);
        assert!(a.difference(&solid(2, 4, [0; 3])).is_err());
        // Masked pixels are not compared.
        let mut masked = solid(4, 2, [255, 0, 255]);
        masked.rgb[..3].copy_from_slice(&[10, 20, 40]);
        assert!((a.difference(&masked).unwrap() - 10.0 / 3.0).abs() < 1e-9);
        assert!(a.difference(&solid(4, 2, [255, 0, 255])).is_err(), "nothing to compare");
        assert!((solid(2, 2, [255, 255, 255]).luma() - 255.0).abs() < 1e-9);
        assert!((solid(2, 2, [100, 0, 0]).luma() - 29.9).abs() < 1e-9);
        let like = Screen::Like { file: "r.ppm".into(), at: (0, 0), max: 13 };
        assert!(!screen_value(&like, &a, Some(&b)).unwrap().1);
        let like = Screen::Like { file: "r.ppm".into(), at: (0, 0), max: 14 };
        assert!(screen_value(&like, &a, Some(&b)).unwrap().1);
        let unlike = Screen::Unlike { file: "r.ppm".into(), at: (0, 0), min: 13 };
        assert!(screen_value(&unlike, &a, Some(&b)).unwrap().1, "13.3 is above 13");
        assert!(!screen_value(&unlike, &a, Some(&a)).unwrap().1);
        let dark = Screen::Luma { region: (0, 0, 8, 8), above: false, level: 20 };
        assert!(screen_value(&dark, &a, None).unwrap().1, "luma 18.8 is below 20");
        let bright = Screen::Luma { region: (0, 0, 8, 8), above: true, level: 20 };
        assert!(!screen_value(&bright, &a, None).unwrap().1);
    }

    #[test]
    fn the_user_s_session_takes_no_input_and_states_come_from_host_folders() {
        let host = format!(
            "{GOW}compositor = host\nprofile-state = Saved Games/God of War\n\
             state-from = user /home/u/Saved Games/God of War\n[run menu]\nexe = GoW.exe\nload-state = user\n\
             timeout-seconds = 170\nframetimes = mangohud 110 45\nstep = sleep 165000\ncheck = timed-out\n\
             check = stdout-line x\n"
        );
        let c = case(&host).unwrap();
        assert!(c.compositor.host);
        assert_eq!(c.states_from, [("user".to_string(), PathBuf::from("/home/u/Saved Games/God of War"))]);
        let typed = host.replace("step = sleep 165000", "step = key Return\nstep = sleep 165000");
        assert!(case(&typed).unwrap_err().contains("takes only sleep, mark, log-frames and end"));
        assert!(case(&host.replace("user /home/u", "user home/u")).unwrap_err().contains("absolute folder"));
        let opts = |s: &str| parse_run_options(&s.split_whitespace().map(String::from).collect::<Vec<_>>());
        let o = opts("god-of-war-2018 --engine minwine --package /p/minwine").unwrap();
        assert_eq!(o.package.as_deref(), Some(Path::new("/p/minwine")));
        assert!(opts("god-of-war-2018 --engine proton --package /p/minwine").is_err());
        assert!(opts("god-of-war-2018 --engine minwine --debug --package /p/minwine").is_err());
    }

    #[test]
    fn waits_marks_frame_logs_and_profile_states_parse_and_are_validated() {
        let c = case(&format!(
            "{GOW}profile-state = Saved Games/God of War\n[run warmup]\nexe = GoW.exe\ntimeout-seconds = 300\n\
             save-state = menu\ncheck = timed-out\ncheck = stdout-line x\n[run m1]\nexe = GoW.exe\n\
             timeout-seconds = 300\nload-state = menu\nsave-state = m1-end\nframetimes = mangohud step 30\n\
             step = wait-like menu menu.ppm 120 290 12 180\nstep = mark confirm\n\
             step = wait-luma loaded above 30 0 0 1920 1080 90\nstep = log-frames\nstep = sleep 31000\n\
             check = timed-out\ncheck = stdout-line x\n"
        ))
        .unwrap();
        assert_eq!(c.profile_state.as_deref(), Some("Saved Games/God of War"));
        assert_eq!((c.runs[0].load_state.as_deref(), c.runs[0].save_state.as_deref()), (None, Some("menu")));
        let r = &c.runs[1];
        assert_eq!((r.load_state.as_deref(), r.save_state.as_deref()), (Some("menu"), Some("m1-end")));
        assert_eq!(r.frametimes, Some((LogFrom::Step, 30)));
        let like = Screen::Like { file: "menu.ppm".into(), at: (120, 290), max: 12 };
        assert_eq!(r.steps[0], Step::Wait { name: "menu".into(), screen: like, limit: Duration::from_secs(180) });
        assert_eq!(r.steps[1], Step::Mark("confirm".into()));
        let luma = Screen::Luma { region: (0, 0, 1920, 1080), above: true, level: 30 };
        assert_eq!(r.steps[2], Step::Wait { name: "loaded".into(), screen: luma, limit: Duration::from_secs(90) });
        assert_eq!(r.steps[3], Step::LogFrames);
        let unlike = parse_step("wait-unlike gone menu.ppm 120 290 100 30", (1920, 1080)).unwrap();
        let screen = Screen::Unlike { file: "menu.ppm".into(), at: (120, 290), min: 100 };
        assert_eq!(unlike, Step::Wait { name: "gone".into(), screen, limit: Duration::from_secs(30) });
        assert_eq!(parse_step(&step_text(&unlike), (1920, 1080)).unwrap(), unlike);
        for s in &r.steps[..4] {
            assert_eq!(parse_step(&step_text(s), (1920, 1080)).unwrap(), *s, "{}", step_text(s));
        }
        assert_eq!(r.steps[0].tool(), Some("grim"));
        let run = "[run r]\nexe = a.exe\ntimeout-seconds = 100\ncheck = timed-out\ncheck = stdout-line x\n";
        for bad in [
            "step = wait-like m menu.png 0 0 10 5\n",
            "step = wait-like m ../m.ppm 0 0 10 5\n",
            "step = wait-like m m.ppm 1920 0 10 5\n",
            "step = wait-like m m.ppm 0 0 256 5\n",
            "step = wait-like M m.ppm 0 0 10 5\n",
            "step = wait-luma m above 300 0 0 64 64 5\n",
            "step = wait-luma m over 30 0 0 64 64 5\n",
            "step = wait-luma m above 30 0 0 4 64 5\n",
            "step = wait-luma m above 30 1900 0 64 64 5\n",
            "step = mark\n",
            "step = log-frames now\n",
            "step = log-frames\nstep = sleep 99000\n",
            "frametimes = mangohud step 30\nstep = sleep 99000\n",
            "frametimes = mangohud step 30\nstep = log-frames\nstep = sleep 30000\n",
            "frametimes = mangohud step 30\nstep = log-frames\nstep = log-frames\nstep = sleep 31000\n",
            "frametimes = mangohud 10 30\nstep = log-frames\nstep = sleep 31000\n",
            "load-state = menu\n",
            "save-state = Menu\n",
        ] {
            assert!(case(&format!("compositor = pixman 1920x1080\n{run}{bad}")).is_err(), "{bad}");
        }
        assert!(case(&format!("{run}frametimes = mangohud step 30\nstep = log-frames\nstep = sleep 31000\n")).is_ok());
        assert!(case(&format!("profile-state = ../x\n{run}")).is_err());
        assert!(case(&format!("profile-state = a\nprofile-state = b\n{run}")).is_err());
    }

    #[test]
    fn a_wait_like_fixture_must_exist_and_fit_the_output() {
        let root = scratch("wait-fixture");
        let dir = root.join(CASES).join("t");
        std::fs::create_dir_all(&dir).unwrap();
        let t = Target {
            id: "t".into(),
            fields: [("availability", "public"), ("source", "https://e/a.zip"), ("artifact", "a.zip")]
                .into_iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect(),
        };
        let body =
            "[run r]\nexe = a.exe\nstep = wait-like m m.ppm 1271 0 10 5\ncheck = exit 0\ncheck = stdout-line x\n";
        util::write(&dir.join("case.txt"), body).unwrap();
        let path = case_path(&root, "t");
        assert!(load_case(&root, &t, &path).unwrap_err().contains("m.ppm"), "missing");
        std::fs::write(dir.join("m.ppm"), solid(10, 4, [1, 2, 3]).bytes()).unwrap();
        assert!(load_case(&root, &t, &path).unwrap_err().contains("does not fit"), "1271 + 10 > 1280");
        util::write(&dir.join("case.txt"), &body.replace("1271", "1270")).unwrap();
        assert!(load_case(&root, &t, &path).is_ok());
        std::fs::write(dir.join("m.ppm"), b"P3\n1 1\n255\n0 0 0\n").unwrap();
        assert!(load_case(&root, &t, &path).is_err(), "not a binary PPM");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_wait_polls_the_output_until_it_matches_and_marks_the_time() {
        let dir = scratch("wait");
        let bin = scratch("wait-bin");
        // A stand-in grim: the region is dark for its first three calls,
        // then the reference; each call is counted.
        let dark = solid(8, 4, [0, 0, 0]);
        let lit = solid(8, 4, [200, 180, 160]);
        std::fs::write(dir.join("ref.ppm"), lit.bytes()).unwrap();
        std::fs::write(bin.join("dark.ppm"), dark.bytes()).unwrap();
        let count = bin.join("count");
        let grim = tool(
            &bin,
            "grim",
            &format!(
                "echo \"$*\" >> {calls}\nn=$(cat {count} 2>/dev/null || echo 0); n=$((n + 1)); echo $n > {count}\n\
                 for a; do last=$a; done\nif [ $n -le 3 ]; then cp {dark} \"$last\"; else cp {lit} \"$last\"; fi",
                calls = bin.join("calls").display(),
                count = count.display(),
                dark = bin.join("dark.ppm").display(),
                lit = dir.join("ref.ppm").display(),
            ),
        );
        let input = Input { grim: Some(grim), ..Input::default() };
        let text = "[run r]\nexe = fake.exe\ntimeout-seconds = 20\nstep = mark start\n\
                    step = wait-like lit ref.ppm 16 8 5 10\nstep = wait-luma bright above 100 0 0 64 32 10\n\
                    check = exit 0\ncheck = stdout-line x\n";
        let run = parse_case("t", "c", text).unwrap().runs.remove(0);
        let o = exec_with(&run, "echo x; exec sleep 3", &dir, &input);
        assert_eq!(o.status, Status::Pass, "{o:?}");
        let names: Vec<&str> = o.marks.iter().map(|m| m.name.as_str()).collect();
        assert_eq!(names, ["start", "lit", "bright"]);
        let lit_mark = &o.marks[1];
        // Four polls: three dark, POLL apart, then the match.
        assert!(lit_mark.ms >= 3 * POLL.as_millis() as u64, "{lit_mark:?}");
        assert!(lit_mark.previous_ms.is_some_and(|p| p < lit_mark.ms), "{lit_mark:?}");
        assert!(lit_mark.detail.contains("4 polls 200 ms apart"), "{lit_mark:?}");
        assert!(o.marks[2].previous_ms.is_none(), "the first poll matched");
        assert!(dir.join("runs/r/capture-lit.ppm").is_file() && dir.join("runs/r/capture-bright.ppm").is_file());
        let calls = std::fs::read_to_string(bin.join("calls")).unwrap();
        let lines: Vec<&str> = calls.lines().collect();
        assert!(lines[0].starts_with("-t ppm -g 16,8 8x4 "), "{calls}");
        assert!(lines[4].starts_with("-t ppm -g 0,0 64x32 -s 0.125 "), "{calls}");
        // No match: the step fails within its limit and keeps the last poll.
        std::fs::write(&count, "-1000").unwrap();
        let text = "[run r]\nexe = fake.exe\ntimeout-seconds = 20\nstep = wait-like lit ref.ppm 16 8 5 1\n\
                    check = exit 0\ncheck = stdout-line x\n";
        let run = parse_case("t", "c", text).unwrap().runs.remove(0);
        let start = Instant::now();
        let o = exec_with(&run, "echo x; exec sleep 5", &dir, &input);
        assert_eq!(o.status, Status::Error, "{o:?}");
        assert!(start.elapsed() < Duration::from_secs(4));
        assert!(o.steps[0].1.as_ref().unwrap_err().contains("no match within 1 s"), "{o:?}");
        assert!(dir.join("runs/r/capture-lit-last.ppm").is_file());
        std::fs::remove_dir_all(dir).unwrap();
        std::fs::remove_dir_all(bin).unwrap();
    }

    #[test]
    fn log_frames_starts_mangohud_s_log_through_its_control_socket() {
        use std::io::{Read as _, Write as _};
        use std::os::linux::net::SocketAddrExt;
        use std::os::unix::net::{SocketAddr, UnixListener};
        let run = "log-frames-test";
        assert!(log_frames(run).unwrap_err().contains("control socket"), "nothing listens");
        let addr = SocketAddr::from_abstract_name(mangohud_control(run).as_bytes()).unwrap();
        let listener = UnixListener::bind_addr(&addr).unwrap();
        let server = std::thread::spawn(move || {
            let (mut c, _) = listener.accept().unwrap();
            c.write_all(b":MangoHudControlVersion=1;:DeviceName=GPU;:MangoHudVersion=MangoHud 0.8.4;").unwrap();
            let mut buf = [0u8; 64];
            let n = c.read(&mut buf).unwrap();
            String::from_utf8_lossy(&buf[..n]).into_owned()
        });
        let detail = log_frames(run).unwrap();
        assert_eq!(server.join().unwrap(), ":logging=1;");
        assert!(detail.contains("MangoHudVersion=MangoHud 0.8.4"), "{detail}");
        // The run's MangoHud listens there, and logs no earlier.
        let l = launcher(EngineKind::Minwine, gow_host());
        let r = case(&format!(
            "{GOW}[run m1]\nexe = GoW.exe\ntimeout-seconds = 180\nframetimes = mangohud step 50\n\
             step = log-frames\nstep = sleep 51000\ncheck = timed-out\ncheck = stdout-line x\n"
        ))
        .unwrap()
        .runs
        .remove(0);
        let (_, host) = l.run_env(&r, Path::new("/r/runs/m1"));
        let config = &host.iter().find(|(k, _)| k == "MANGOHUD_CONFIG").unwrap().1;
        assert!(config.contains(&format!(",control={},log_duration=50,", mangohud_control("m1"))), "{config}");
        assert!(!config.contains("autostart_log"), "{config}");
    }

    #[test]
    fn profile_states_are_kept_and_put_back_in_either_engine_s_prefix() {
        let dir = scratch("state");
        // minwine's prefix and Proton's compatibility data.
        let minwine = dir.join("prefix");
        for d in ["drive_c/Users/Default", "drive_c/Users/Public", "drive_c/Users/someone/Saved Games/Game/7"] {
            std::fs::create_dir_all(minwine.join(d)).unwrap();
        }
        let proton = dir.join("compatdata");
        for d in ["pfx/drive_c/users/Public", "pfx/drive_c/users/steamuser"] {
            std::fs::create_dir_all(proton.join(d)).unwrap();
        }
        assert_eq!(profile_dir(&minwine).unwrap(), minwine.join("drive_c/Users/someone"));
        assert_eq!(profile_dir(&proton).unwrap(), proton.join("pfx/drive_c/users/steamuser"));
        std::fs::create_dir_all(minwine.join("drive_c/Users/other")).unwrap();
        assert!(profile_dir(&minwine).unwrap_err().contains("2 user profiles"));
        std::fs::remove_dir_all(minwine.join("drive_c/Users/other")).unwrap();
        assert!(profile_dir(&dir).is_err());
        let rel = "Saved Games/Game";
        let save = minwine.join("drive_c/Users/someone").join(rel);
        std::fs::write(save.join("7/game.sav"), "after the warmup").unwrap();
        let states = dir.join("states");
        let kept = save_state(&minwine, rel, &states.join("menu"), "menu").unwrap();
        assert!(kept.starts_with("saved menu: 1 files, 16 bytes, digest "), "{kept}");
        // A launch changes the save; the state puts it back exactly.
        std::fs::write(save.join("7/game.sav"), "a new game").unwrap();
        std::fs::write(save.join("7/slot1.sav"), "more").unwrap();
        let loaded = load_state(&minwine, rel, &states.join("menu"), "menu").unwrap();
        assert_eq!(loaded.replace("loaded", "saved"), kept);
        assert_eq!(std::fs::read_to_string(save.join("7/game.sav")).unwrap(), "after the warmup");
        assert!(!save.join("7/slot1.sav").exists());
        // Into Proton's profile, where the folder did not exist.
        let loaded = load_state(&proton, rel, &states.join("menu"), "menu").unwrap();
        assert_eq!(loaded.replace("loaded", "saved"), kept);
        assert!(proton.join("pfx/drive_c/users/steamuser/Saved Games/Game/7/game.sav").is_file());
        assert!(load_state(&minwine, rel, &states.join("none"), "none").unwrap_err().contains("no state was kept"));
        assert!(save_state(&minwine, "Saved Games/Other", &states.join("x"), "x").is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn timings_are_written_read_and_compared() {
        let dir = scratch("timings");
        let mark =
            |name: &str, ms: u64| Mark { name: name.into(), ms, previous_ms: Some(ms - 100), detail: String::new() };
        let outcome = |name: &str, marks: Vec<Mark>| Outcome {
            name: name.into(),
            status: Status::Pass,
            ended: String::new(),
            steps: Vec::new(),
            checks: Vec::new(),
            leaked: Vec::new(),
            frametimes: None,
            marks,
            state: Vec::new(),
        };
        let (a, b) = (dir.join("a"), dir.join("b"));
        std::fs::create_dir_all(&a).unwrap();
        std::fs::create_dir_all(&b).unwrap();
        let set = |menu: u64, load: u64| {
            vec![
                outcome("warmup", Vec::new()),
                outcome("warm-opening", vec![mark("menu", 1000)]),
                outcome("m1", vec![mark("menu", menu), mark("confirm", menu + 1000), mark("loaded", menu + load)]),
                outcome(
                    "m2",
                    vec![mark("menu", menu + 200), mark("confirm", menu + 1200), mark("loaded", menu + 200 + load)],
                ),
            ]
        };
        let ta = timings_tsv("proton", &set(20_000, 11_000));
        assert!(ta.starts_with("run\tengine\tmark\tms\tprevious_ms\nm1\tproton\tmenu\t20000\t19900\n"), "{ta}");
        util::write(&a.join("timings.tsv"), &ta).unwrap();
        let mut tb = set(10_000, 6_000);
        tb.push(outcome("m3", vec![mark("menu", 9_000)]));
        util::write(&b.join("timings.tsv"), &timings_tsv("minwine", &tb)).unwrap();
        let ra = read_timings(&a).unwrap();
        assert_eq!(ra.len(), 2, "the warmup has no marks");
        assert_eq!(
            ra[1].2,
            [("menu".to_string(), 20_200.0), ("confirm".into(), 21_200.0), ("loaded".into(), 31_200.0)]
        );
        timings_compare(&[a.display().to_string(), b.display().to_string()]).unwrap();
        let text = std::fs::read_to_string(b.join("timings-compare-a.txt")).unwrap();
        let row = |name: &str| text.lines().find(|l| l.starts_with(&format!("{name}\t"))).unwrap().to_string();
        assert!(row("launch..menu").starts_with("launch..menu\t2\t20.100\t0.141\t20.100\t"), "{text}");
        assert!(row("launch..menu").ends_with("\t0.5025\t0.5025"), "{text}");
        assert!(row("confirm..loaded").contains("\t2\t10.000\t0.000\t10.000\t"), "{text}");
        assert!(row("confirm..loaded").ends_with("\t0.5000\t0.5000"), "{text}");
        assert!(text.contains("# B: runs without every mark, left out: m3"), "{text}");
        assert!(read_timings(&dir).is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_lows_and_loads_are_in_the_table_and_older_tables_still_read() {
        // 2000 frames: the slowest 0.1% is two frames, the slowest 1% twenty.
        let mut ft = vec![10.0; 1990];
        ft.extend([20.0; 8]);
        ft.extend([40.0, 60.0]);
        let f = frame_stats("x.csv", &ft, Default::default()).unwrap();
        assert!((f.low01_ms - 50.0).abs() < 1e-9 && (f.low01_fps - 20.0).abs() < 1e-9, "{f:?}");
        assert!((f.low1_ms - 18.0).abs() < 1e-9, "{f:?}");
        assert!(f.cpu_load.is_nan(), "no log, no load");
        let dir = scratch("old-table");
        // D819's table: twelve statistics.
        let old = "run\tengine\tframes\tseconds\tmean_ms\tmedian_ms\tp95_ms\tp99_ms\tlow1_ms\tlow1_fps\tmin_ms\t\
                   max_ms\tstdev_ms\tmean_fps\tfile\nm1\tproton\t3\t0.1\t1\t2\t3\t4\t5\t6\t7\t8\t9\t10\tGoW.csv\n";
        util::write(&dir.join("frametimes.tsv"), old).unwrap();
        let rows = read_frametimes(&dir).unwrap();
        assert_eq!(rows[0].2.len(), FRAME_COLUMNS.len());
        assert_eq!(rows[0].2[11], 10.0);
        assert!(rows[0].2[12..].iter().all(|v| v.is_nan()));
        util::write(&dir.join("frametimes.tsv"), &old.replace("\tmean_fps\t", "\tfps\t")).unwrap();
        assert!(read_frametimes(&dir).is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_game_without_a_network_runs_in_a_private_network_namespace() {
        let c =
            case("installed = W3\nnetwork = none\n[run r]\nexe = bin/w.exe\ncheck = exit 0\ncheck = stdout-line x\n")
                .unwrap();
        assert!(c.no_network);
        let run = "[run r]\nexe = a.exe\ncheck = exit 0\ncheck = stdout-line x\n";
        for bad in ["network = none\n", "installed = W\nnetwork = host\n", &format!("{GOW}network = none\n")] {
            assert!(case(&format!("{bad}{run}")).is_err(), "{bad}");
        }
        let mut host = gow_host();
        host.steam = None;
        if let Some(s) = host.sandbox.as_mut() {
            s.no_network = true;
        }
        let l = launcher(EngineKind::Minwine, host);
        let r = measured_run();
        let session = session_env(Path::new("/rt"), "wayland-1", "tok", true);
        let c = l.command(Path::new("/g/GodOfWar"), "GoW.exe", &[], &l.run_env(&r, Path::new("/r/runs/m1")), &session);
        assert_eq!(argv(&c)[..6], ["/usr/bin/unshare", "--user", "--map-root-user", "--mount", "--net", "sh"]);
    }
}
