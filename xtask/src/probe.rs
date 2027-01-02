//! A guest program under measurement: the release build on a headless sway of
//! the run's own (`idle.rs`, `delay.rs`). The environment reaches minwine, so
//! a setting under test is compared by running a command with and without it.

use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

use crate::util::{self, Result};
use crate::{bench, conformance, guest, m9check, sway};

/// A started program; its process group ends with it.
pub struct Program(pub Child);

impl Drop for Program {
    fn drop(&mut self) {
        conformance::kill_exact(&conformance::group_members(self.0.id()));
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

pub struct Probe {
    /// The run's directory, `target/<command>/<run>/`.
    pub dir: PathBuf,
    root: PathBuf,
    minwine: PathBuf,
    exe: PathBuf,
    swaymsg: PathBuf,
    compositor: bench::Compositor,
}

impl Probe {
    /// Build the release DLLs, minwine and `program`, and start the compositor.
    pub fn new(root: &Path, command: &str, program: &str) -> Result<Probe> {
        let swaymsg = m9check::on_path("swaymsg").ok_or_else(|| format!("{command}: needs sway and swaymsg"))?;
        guest::build_dlls(root, true)?;
        let exe = guest::build_progs(root, &[program.into()])?.pop().ok_or_else(|| format!("{command}: no program"))?;
        let minwine = bench::build_cli(root)?;
        let dir = bench::create_run_dir(&root.join("target").join(command))?;
        util::write(&dir.join("metadata.txt"), &bench::metadata(root, &minwine, command)?)?;
        let compositor = bench::Compositor::start(&dir, &sway::Options::default())?;
        Ok(Probe { dir, root: root.into(), minwine, exe, swaymsg, compositor })
    }

    pub fn sway(&self) -> &sway::Sway {
        self.compositor.sway.as_ref().expect("started")
    }

    /// Start the program with `args` and the variables `env`.
    pub fn launch(&self, args: &[&str], env: &[(&str, &Path)], stdout: Stdio) -> Result<Program> {
        let work = self.dir.join("work");
        std::fs::create_dir_all(&work).map_err(|e| e.to_string())?;
        let stderr = std::fs::File::create(self.dir.join("stderr")).map_err(|e| e.to_string())?;
        let mut cmd = Command::new(&self.minwine);
        cmd.args(["run", "--prefix"]).arg(self.dir.join("prefix"));
        cmd.arg("--system32").arg(self.root.join(guest::SYSTEM32)).arg("--work-dir").arg(&work);
        cmd.arg(&self.exe).args(args).current_dir(&work);
        for k in sway::removed_vars() {
            cmd.env_remove(k);
        }
        cmd.envs(self.sway().client_env()).env_remove("MINWINE_TEST_GAMEPADS").envs(env.iter().copied());
        cmd.stdin(Stdio::null()).stdout(stdout).stderr(stderr).process_group(0);
        Ok(Program(cmd.spawn().map_err(|e| format!("{}: {e}", self.minwine.display()))?))
    }

    /// Does the compositor have a window titled `title`?
    pub fn has_window(&self, title: &str) -> Result<bool> {
        Ok(self.swaymsg(&["-t", "get_tree"])?.contains(title))
    }

    /// What the compositor answers to `args`.
    pub fn swaymsg(&self, args: &[&str]) -> Result<String> {
        sway::swaymsg(&self.swaymsg, self.sway(), args)
    }

    /// Keep the report beside the metadata, and print it.
    pub fn finish(&self, command: &str, text: &str) -> Result<()> {
        util::write(&self.dir.join("report.txt"), text)?;
        print!("{text}");
        println!("{command}: {}", self.dir.display());
        Ok(())
    }
}
