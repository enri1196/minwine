//! An owned headless sway for target runs (M9 Task 45, D733).
//!
//! `cargo xtask targets run` starts sway with the headless wlroots backend
//! (no window anywhere, no input devices), in a runtime directory it owns
//! and with a configuration file it writes for the run: one output of a
//! fixed size, no bar, no wallpaper, no idle daemon, no Xwayland, no
//! bindings and no window borders. Input reaches that instance only:
//! xtask's own virtual keyboard (`wayland::Keyboard`, D734) and sway's own
//! IPC (`swaymsg seat <seat> cursor ...`) for the pointer. Dropping the
//! [`Sway`] kills its process group member by member. A case may choose
//! the renderer and the output size ([`Options`]), and a run with audio
//! shares the runtime directory of its private PipeWire instance (D815).

use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use crate::conformance;
use crate::m9check;
use crate::util::Result;

/// The headless backend's first (and only) output.
pub const OUTPUT: &str = "HEADLESS-1";
/// sway's default seat.
pub const SEAT: &str = "seat0";
/// The output's default mode, fixed so window sizes and coordinates are
/// too; a case may name another (`compositor =`).
pub const SIZE: (u32, u32) = (1280, 800);
/// How long sway may take to create its sockets and output.
pub const START: Duration = Duration::from_secs(15);
/// The default, software renderer: no GPU dependency, and the same pixels
/// for a capture on any host.
pub const RENDERER: &str = "pixman";
/// The renderers a case may choose. `gles2` runs on a render node, so a
/// game's Vulkan swapchain (dmabufs) can be shown and captured.
pub const RENDERERS: [&str; 2] = ["pixman", "gles2"];

/// A headless output after the first (D824): its mode, refresh rate in
/// millihertz (sway's default when `None`) and position in the layout.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Extra {
    pub size: (u32, u32),
    pub refresh_mhz: Option<u32>,
    pub pos: (i32, i32),
}

/// An output: name, size, refresh rate in millihertz and position (D824).
pub type OutputMode = (String, (u32, u32), Option<u32>, (i32, i32));

/// How one sway is started.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Options {
    pub renderer: String,
    /// The first output's mode, at 0,0.
    pub size: (u32, u32),
    /// The first output's refresh rate in millihertz (D824); sway's default
    /// when `None`.
    pub refresh_mhz: Option<u32>,
    /// Further outputs, `HEADLESS-2` on (D824): a desktop's layout of
    /// several monitors.
    pub extra: Vec<Extra>,
    /// New windows float (placed by sway on the focused output, at their
    /// own size, as a stacking desktop places them) instead of tiling.
    pub floating: bool,
    /// The output (1-based) that has the focus when the program starts, so
    /// sway puts new windows there (D824).
    pub focus: Option<usize>,
    /// A runtime directory another owned service already uses (D815's
    /// private PipeWire instance), shared instead of a fresh one. sway
    /// neither creates nor removes it.
    pub runtime: Option<PathBuf>,
    /// No owned compositor: the user's own session (D826, `compositor =
    /// host`), for measurements the user asked to see on their desktop.
    pub host: bool,
}

impl Default for Options {
    fn default() -> Options {
        Options {
            renderer: RENDERER.into(),
            size: SIZE,
            refresh_mhz: None,
            extra: Vec::new(),
            floating: false,
            focus: None,
            host: false,
            runtime: None,
        }
    }
}

impl Options {
    /// The outputs' names, sizes and positions, `HEADLESS-1` first.
    pub fn outputs(&self) -> Vec<OutputMode> {
        let mut v = vec![(OUTPUT.to_string(), self.size, self.refresh_mhz, (0, 0))];
        for (i, e) in self.extra.iter().enumerate() {
            v.push((format!("HEADLESS-{}", i + 2), e.size, e.refresh_mhz, e.pos));
        }
        v
    }
}

/// sway's `mode` argument: `WxH` or `WxH@R.RRRHz`.
fn mode_text(size: (u32, u32), refresh_mhz: Option<u32>) -> String {
    match refresh_mhz {
        Some(r) => format!("{}x{}@{}.{:03}Hz", size.0, size.1, r / 1000, r % 1000),
        None => format!("{}x{}", size.0, size.1),
    }
}
/// Host variables that would point a client of this instance elsewhere.
const SWAY_VARS: [&str; 2] = ["SWAYSOCK", "I3SOCK"];

/// The configuration a run writes for its sway: its outputs (D824), no
/// helpers, no borders, and no minimum size: sway's own makes a floating
/// window smaller than 75x50 larger, and the program is told (D1101).
pub fn config(opts: &Options) -> String {
    let mut s = String::from(
        "# Written by `cargo xtask targets run` for one target run (D733).\n\
         xwayland disable\n\
         swaybg_command -\n\
         swaynag_command -\n",
    );
    for (name, size, refresh, (x, y)) in opts.outputs() {
        s.push_str(&format!("output {name} mode {} position {x} {y} scale 1\n", mode_text(size, refresh)));
    }
    s.push_str(
        "default_border none\n\
         default_floating_border none\n\
         focus_follows_mouse no\n\
         floating_minimum_size 1 x 1\n",
    );
    s.push_str(&format!("seat {SEAT} hide_cursor 0\n"));
    if opts.floating {
        s.push_str("for_window [app_id=\".*\"] floating enable\n");
    }
    s
}

/// A sway this process started.
pub struct Sway {
    /// `None` for the user's own session ([`Sway::host`]).
    child: Option<Child>,
    pgid: u32,
    /// The owned `XDG_RUNTIME_DIR` holding its sockets.
    pub runtime: PathBuf,
    /// Its `WAYLAND_DISPLAY` name inside `runtime`.
    pub display: String,
    /// Its IPC socket (`SWAYSOCK`).
    pub ipc: PathBuf,
    /// The configuration file it was started with.
    pub config: PathBuf,
    /// Its renderer and output size.
    pub renderer: String,
    pub size: (u32, u32),
    /// Every output: name, size, refresh rate and position (D824).
    pub outputs: Vec<OutputMode>,
}

impl Drop for Sway {
    fn drop(&mut self) {
        let Some(child) = self.child.as_mut() else { return };
        let mut pids = conformance::group_members(self.pgid);
        pids.push(child.id());
        pids.sort_unstable();
        pids.dedup();
        conformance::kill_exact(&pids);
        let _ = child.wait();
        let deadline = Instant::now() + Duration::from_secs(5);
        while !conformance::group_members(self.pgid).is_empty() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

impl Sway {
    /// The user's own Wayland session (D826): its socket by absolute path
    /// (`$XDG_RUNTIME_DIR/$WAYLAND_DISPLAY` of this process), `runtime`
    /// the clients' runtime directory. Nothing is started or stopped.
    pub fn host(runtime: PathBuf) -> Result<Sway> {
        let dir = std::env::var_os("XDG_RUNTIME_DIR").ok_or("compositor = host: XDG_RUNTIME_DIR is not set")?;
        let name = std::env::var_os("WAYLAND_DISPLAY").ok_or("compositor = host: WAYLAND_DISPLAY is not set")?;
        let socket = Path::new(&dir).join(name);
        if !socket.exists() {
            return Err(format!("compositor = host: no Wayland socket at {}", socket.display()));
        }
        Ok(Sway {
            child: None,
            pgid: 0,
            runtime,
            display: socket.display().to_string(),
            ipc: PathBuf::new(),
            config: PathBuf::new(),
            renderer: "host".into(),
            size: (0, 0),
            outputs: Vec::new(),
        })
    }

    /// The variables a client of this instance gets: its runtime
    /// directory, its display and its IPC socket.
    pub fn client_env(&self) -> Vec<(String, String)> {
        vec![
            ("XDG_RUNTIME_DIR".into(), self.runtime.display().to_string()),
            ("WAYLAND_DISPLAY".into(), self.display.clone()),
            ("SWAYSOCK".into(), self.ipc.display().to_string()),
        ]
    }

    /// The Wayland socket's path.
    pub fn socket(&self) -> PathBuf {
        self.runtime.join(&self.display)
    }
}

/// The first file in `dir` whose name `keep` accepts, by sorted name.
fn first_named(dir: &Path, keep: &dyn Fn(&str) -> bool) -> Option<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| keep(n))
        .collect();
    names.sort();
    names.into_iter().next()
}

/// The variables removed from sway's environment and every client's: the
/// user's display, session bus and any other sway.
pub fn removed_vars() -> Vec<String> {
    m9check::DISPLAY_VARS.iter().chain(SWAY_VARS.iter()).map(|s| s.to_string()).collect()
}

/// Start `program` (sway) headless in `dir`, which the caller owns: a fresh
/// `XDG_RUNTIME_DIR` (mode 0700), unless `opts` names one to share, and the
/// configuration file are created inside it. Ready once its Wayland socket
/// and its IPC socket exist and `swaymsg_program` reports the output at its
/// size.
pub fn start(program: &Path, swaymsg_program: &Path, dir: &Path, opts: &Options, limit: Duration) -> Result<Sway> {
    let runtime = match &opts.runtime {
        Some(r) => r.clone(),
        None => {
            let runtime = dir.join("runtime");
            let _ = std::fs::remove_dir_all(&runtime);
            std::fs::create_dir_all(&runtime).map_err(|e| format!("{}: {e}", runtime.display()))?;
            std::fs::set_permissions(&runtime, std::fs::Permissions::from_mode(0o700))
                .map_err(|e| format!("{}: {e}", runtime.display()))?;
            runtime
        }
    };
    let config_file = dir.join("sway.config");
    std::fs::write(&config_file, config(opts)).map_err(|e| format!("{}: {e}", config_file.display()))?;
    let log = dir.join("sway.log");
    let file = std::fs::File::create(&log).map_err(|e| format!("{}: {e}", log.display()))?;
    let mut cmd = Command::new(program);
    cmd.arg("-c").arg(&config_file);
    for k in removed_vars() {
        cmd.env_remove(k);
    }
    cmd.env("XDG_RUNTIME_DIR", &runtime)
        .env("WLR_BACKENDS", "headless")
        .env("WLR_RENDERER", &opts.renderer)
        .env("WLR_LIBINPUT_NO_DEVICES", "1")
        .env("WLR_HEADLESS_OUTPUTS", (1 + opts.extra.len()).to_string())
        .current_dir(dir)
        .stdin(Stdio::null())
        .stdout(file.try_clone().map_err(|e| e.to_string())?)
        .stderr(file)
        .process_group(0);
    let child = cmd.spawn().map_err(|e| format!("{}: {e}", program.display()))?;
    let pgid = child.id();
    let mut sway = Sway {
        child: Some(child),
        pgid,
        runtime: runtime.clone(),
        display: String::new(),
        ipc: PathBuf::new(),
        config: config_file,
        renderer: opts.renderer.clone(),
        size: opts.size,
        outputs: opts.outputs(),
    };
    let start = Instant::now();
    let mut last = String::new();
    loop {
        if let Some(status) = sway.child.as_mut().expect("started").try_wait().map_err(|e| e.to_string())? {
            return Err(format!("{} exited while starting ({status}); log {}", program.display(), log.display()));
        }
        let display = first_named(&runtime, &|n| n.starts_with("wayland-") && !n.ends_with(".lock"));
        let ipc = first_named(&runtime, &|n| n.starts_with("sway-ipc.") && n.ends_with(".sock"));
        if let (Some(d), Some(i)) = (display, ipc) {
            sway.display = d;
            sway.ipc = runtime.join(i);
            match output_ready(swaymsg_program, &sway) {
                Ok(()) => {
                    // New windows go to the focused output (D824).
                    if let Some(n) = opts.focus {
                        swaymsg(swaymsg_program, &sway, &["focus", "output", &format!("HEADLESS-{n}")])?;
                    }
                    return Ok(sway);
                }
                Err(e) => last = e,
            }
        }
        if start.elapsed() > limit {
            // `sway` is dropped here, which kills its group.
            return Err(format!(
                "{} was not ready within {} s ({}); log {}",
                program.display(),
                limit.as_secs(),
                if last.is_empty() { "no sockets" } else { &last },
                log.display()
            ));
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// `swaymsg` on this instance with `args`: its standard output, or why not.
pub fn swaymsg(program: &Path, sway: &Sway, args: &[&str]) -> std::result::Result<String, String> {
    let mut cmd = Command::new(program);
    cmd.arg("-s").arg(&sway.ipc).args(args);
    for k in removed_vars() {
        cmd.env_remove(k);
    }
    cmd.envs(sway.client_env()).stdin(Stdio::null());
    let out = cmd.output().map_err(|e| format!("{}: {e}", program.display()))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        Err(format!("swaymsg {} ended {}: {}", args.join(" "), out.status, String::from_utf8_lossy(&out.stdout).trim()))
    }
}

/// Every output exists at its configured size (from `swaymsg -t
/// get_outputs`, read as text: each `"name"` and the `current_mode` width
/// and height after it).
fn output_ready(program: &Path, sway: &Sway) -> std::result::Result<(), String> {
    let json = swaymsg(program, sway, &["-r", "-t", "get_outputs"])?;
    let compact: String = json.chars().filter(|c| !c.is_whitespace()).collect();
    for (name, (w, h), _, _) in &sway.outputs {
        let mode = format!("\"current_mode\":{{\"width\":{w},\"height\":{h}");
        let at = compact.find(&format!("\"name\":\"{name}\""));
        let ok = at.is_some_and(|i| {
            let rest = &compact[i..];
            let end = rest[1..].find("\"name\":\"HEADLESS-").map_or(rest.len(), |e| e + 1);
            rest[..end].contains(&mode)
        });
        if !ok {
            return Err(format!("{name} is not at {w}x{h} yet"));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("xtask-sway-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn script(dir: &Path, name: &str, body: &str) -> PathBuf {
        let p = dir.join(name);
        std::fs::write(&p, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
        p
    }

    #[test]
    fn the_configuration_is_headless_and_has_no_helpers() {
        let c = config(&Options::default());
        for line in [
            "xwayland disable",
            "swaybg_command -",
            "swaynag_command -",
            "output HEADLESS-1 mode 1280x800 position 0 0 scale 1",
            "default_border none",
        ] {
            assert!(c.lines().any(|l| l == line), "{line}");
        }
        assert!(!c.contains("bar") && !c.contains("exec") && !c.contains("bindsym"), "{c}");
    }

    #[test]
    fn a_stand_in_sway_starts_in_its_directory_and_is_cleaned_up() {
        let dir = scratch("start");
        let bin = scratch("bin");
        // The stand-in checks its environment, makes both sockets' names and
        // leaves a child in its group; the stand-in swaymsg reports the output.
        let fake = script(
            &bin,
            "sway",
            "[ \"$WLR_BACKENDS\" = headless ] && [ -z \"$DISPLAY\" ] && [ -z \"$SWAYSOCK\" ] || exit 9\n\
             : > \"$XDG_RUNTIME_DIR/wayland-1\"; : > \"$XDG_RUNTIME_DIR/wayland-1.lock\"\n\
             : > \"$XDG_RUNTIME_DIR/sway-ipc.1000.1.sock\"\nsleep 30 &\nexec sleep 30",
        );
        let msg = script(
            &bin,
            "swaymsg",
            "echo '[{\"name\": \"HEADLESS-1\", \"current_mode\": {\"width\": 1280, \"height\": 800}}]'",
        );
        let o = Options::default();
        let s = start(&fake, &msg, &dir, &o, Duration::from_secs(10)).unwrap();
        assert_eq!(s.display, "wayland-1");
        assert!(s.ipc.ends_with("sway-ipc.1000.1.sock") && s.runtime.starts_with(&dir));
        assert_eq!(std::fs::metadata(&s.runtime).unwrap().permissions().mode() & 0o777, 0o700);
        assert_eq!(std::fs::read_to_string(&s.config).unwrap(), config(&o));
        let pgid = s.pgid;
        drop(s);
        assert!(conformance::group_members(pgid).is_empty(), "no process outlives sway");

        // An output at another size is never ready.
        let small = script(
            &bin,
            "swaymsg-small",
            "echo '[{\"name\": \"HEADLESS-1\", \"current_mode\": {\"width\": 1920, \"height\": 1080}}]'",
        );
        let e = start(&fake, &small, &dir, &o, Duration::from_secs(1)).err().unwrap();
        assert!(e.contains("not at 1280x800"), "{e}");
        // A case's own size and a shared runtime directory, which stays.
        let shared = dir.join("shared");
        std::fs::create_dir_all(&shared).unwrap();
        std::fs::write(shared.join("pipewire-0"), b"").unwrap();
        let big = Options {
            renderer: "gles2".into(),
            size: (1920, 1080),
            runtime: Some(shared.clone()),
            ..Options::default()
        };
        let s = start(&fake, &small, &dir, &big, Duration::from_secs(10)).unwrap();
        assert_eq!((s.runtime.as_path(), s.size, s.renderer.as_str()), (shared.as_path(), (1920, 1080), "gles2"));
        assert!(std::fs::read_to_string(&s.config).unwrap().contains("mode 1920x1080 "));
        drop(s);
        assert!(shared.join("pipewire-0").is_file(), "a shared runtime directory is not replaced");
        let early = script(&bin, "early", "exit 3");
        assert!(
            start(&early, &msg, &dir, &o, Duration::from_secs(10)).err().unwrap().contains("exited while starting")
        );
        std::fs::remove_dir_all(dir).unwrap();
        std::fs::remove_dir_all(bin).unwrap();
    }
}
