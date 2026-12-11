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

/// How one sway is started.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Options {
    pub renderer: String,
    pub size: (u32, u32),
    /// A runtime directory another owned service already uses (D815's
    /// private PipeWire instance), shared instead of a fresh one. sway
    /// neither creates nor removes it.
    pub runtime: Option<PathBuf>,
}

impl Default for Options {
    fn default() -> Options {
        Options { renderer: RENDERER.into(), size: SIZE, runtime: None }
    }
}
/// Host variables that would point a client of this instance elsewhere.
const SWAY_VARS: [&str; 2] = ["SWAYSOCK", "I3SOCK"];

/// The configuration a run writes for its sway, with an output of `size`.
pub fn config(size: (u32, u32)) -> String {
    format!(
        "# Written by `cargo xtask targets run` for one target run (D733).\n\
         xwayland disable\n\
         swaybg_command -\n\
         swaynag_command -\n\
         output {OUTPUT} mode {}x{} position 0 0 scale 1\n\
         default_border none\n\
         default_floating_border none\n\
         focus_follows_mouse no\n\
         seat {SEAT} hide_cursor 0\n",
        size.0, size.1
    )
}

/// A sway this process started.
pub struct Sway {
    child: Child,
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
}

impl Drop for Sway {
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
    }
}

impl Sway {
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
    std::fs::write(&config_file, config(opts.size)).map_err(|e| format!("{}: {e}", config_file.display()))?;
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
        .current_dir(dir)
        .stdin(Stdio::null())
        .stdout(file.try_clone().map_err(|e| e.to_string())?)
        .stderr(file)
        .process_group(0);
    let child = cmd.spawn().map_err(|e| format!("{}: {e}", program.display()))?;
    let pgid = child.id();
    let mut sway = Sway {
        child,
        pgid,
        runtime: runtime.clone(),
        display: String::new(),
        ipc: PathBuf::new(),
        config: config_file,
        renderer: opts.renderer.clone(),
        size: opts.size,
    };
    let start = Instant::now();
    let mut last = String::new();
    loop {
        if let Some(status) = sway.child.try_wait().map_err(|e| e.to_string())? {
            return Err(format!("{} exited while starting ({status}); log {}", program.display(), log.display()));
        }
        let display = first_named(&runtime, &|n| n.starts_with("wayland-") && !n.ends_with(".lock"));
        let ipc = first_named(&runtime, &|n| n.starts_with("sway-ipc.") && n.ends_with(".sock"));
        if let (Some(d), Some(i)) = (display, ipc) {
            sway.display = d;
            sway.ipc = runtime.join(i);
            match output_ready(swaymsg_program, &sway) {
                Ok(()) => return Ok(sway),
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

/// The output exists at the configured size (from `swaymsg -t get_outputs`,
/// read as text: its `"name"` and the `current_mode` width and height).
fn output_ready(program: &Path, sway: &Sway) -> std::result::Result<(), String> {
    let json = swaymsg(program, sway, &["-r", "-t", "get_outputs"])?;
    let compact: String = json.chars().filter(|c| !c.is_whitespace()).collect();
    let (w, h) = sway.size;
    let mode = format!("\"current_mode\":{{\"width\":{w},\"height\":{h}");
    if compact.contains(&format!("\"name\":\"{OUTPUT}\"")) && compact.contains(&mode) {
        Ok(())
    } else {
        Err(format!("{OUTPUT} is not at {w}x{h} yet"))
    }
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
        let c = config(SIZE);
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
        assert_eq!(std::fs::read_to_string(&s.config).unwrap(), config(SIZE));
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
        let big = Options { renderer: "gles2".into(), size: (1920, 1080), runtime: Some(shared.clone()) };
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
