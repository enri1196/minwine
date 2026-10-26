//! `minwine`: run or inspect Windows x64 console programs.
//!
use std::path::PathBuf;
use std::process::ExitCode;

const USAGE: &str = "\
usage:
  minwine run [--env K=V]... [--keep]
              [--work-dir DIR] [--system32 DIR] [--status-fd N] <app.exe> [args...]
  minwine inspect <image>
  minwine --version

--status-fd N reports one binary MWST v1
terminal record on an inherited writable nonblocking pipe, fd >= 3.

C:\\work is a fresh temporary directory, removed on exit unless --keep is
given, or DIR with --work-dir (kept). C:\\Windows\\System32 is DIR with
--system32, by default ../guest/system32 next to this binary (the output of
`cargo xtask guest-dlls`). C:\\app is the directory of app.exe.

run exits with the guest's exit code (its low 8 bits); otherwise
exit codes: 0 ok, 1 error, 2 usage, 3 not implemented yet";

#[derive(Debug, PartialEq, Eq)]
struct RunOpts {
    env: Vec<(String, String)>,
    keep: bool,
    work_dir: Option<PathBuf>,
    system32: Option<PathBuf>,
    status_fd: Option<i32>,
    exe: PathBuf,
    args: Vec<String>,
}

#[derive(Debug, PartialEq, Eq)]
enum Command {
    Run(RunOpts),
    Inspect(PathBuf),
    Version,
    Help,
}

fn parse_args(argv: &[String]) -> Result<Command, String> {
    let mut it = argv.iter();
    match it.next().map(String::as_str) {
        None | Some("-h" | "--help" | "help") => Ok(Command::Help),
        Some("--version" | "-V") => Ok(Command::Version),
        Some("inspect") => match (it.next(), it.next()) {
            (Some(p), None) => Ok(Command::Inspect(PathBuf::from(p))),
            _ => Err("inspect takes exactly one path".into()),
        },
        Some("run") => {
            let mut o = RunOpts {
                env: Vec::new(),
                keep: false,
                work_dir: None,
                system32: None,
                status_fd: None,
                exe: PathBuf::new(),
                args: Vec::new(),
            };
            loop {
                let Some(a) = it.next() else { return Err("run: missing <app.exe>".into()) };
                match a.as_str() {
                    "--keep" => o.keep = true,
                    "--work-dir" => o.work_dir = Some(PathBuf::from(it.next().ok_or("--work-dir needs a directory")?)),
                    "--system32" => o.system32 = Some(PathBuf::from(it.next().ok_or("--system32 needs a directory")?)),
                    "--status-fd" => {
                        if o.status_fd.is_some() {
                            return Err("--status-fd may only be specified once".into());
                        }
                        let value = it.next().ok_or("--status-fd needs a descriptor")?;
                        let fd = value.parse::<i32>().ok().filter(|&fd| fd >= 3);
                        o.status_fd = Some(fd.ok_or("--status-fd requires an integer descriptor >= 3")?);
                    }
                    "--env" => {
                        let kv = it.next().ok_or("--env needs K=V")?;
                        let (k, v) = kv.split_once('=').ok_or("--env needs K=V")?;
                        if k.is_empty() {
                            return Err("--env: empty variable name".into());
                        }
                        o.env.push((k.into(), v.into()));
                    }
                    "--" => {
                        let exe = it.next().ok_or("run: missing <app.exe>")?;
                        o.exe = PathBuf::from(exe);
                        break;
                    }
                    s if s.starts_with("--") => return Err(format!("run: unknown option {s}")),
                    exe => {
                        o.exe = PathBuf::from(exe);
                        break;
                    }
                }
            }
            o.args = it.cloned().collect();
            Ok(Command::Run(o))
        }
        Some(other) => Err(format!("unknown command {other:?}")),
    }
}

fn load(path: &PathBuf) -> Result<pe::Image, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    pe::parse(&bytes).map_err(|e| format!("{}: {e}", path.display()))
}

fn run(o: RunOpts) -> ExitCode {
    if let Err(e) = sys::terminal::initialize(o.status_fd) {
        eprintln!("minwine: --status-fd: {e}");
        return ExitCode::from(2);
    }
    let _report = StartupReport;
    if !o.exe.is_file() {
        eprintln!("minwine: {}: not a file", o.exe.display());
        return ExitCode::FAILURE;
    }
    let Some(file_name) = o.exe.file_name().and_then(|n| n.to_str()) else {
        eprintln!("minwine: {}: the file name is not valid UTF-8", o.exe.display());
        return ExitCode::FAILURE;
    };
    let app_dir = match o.exe.parent() {
        Some(p) if !p.as_os_str().is_empty() => p.to_path_buf(),
        _ => PathBuf::from("."),
    };
    let system32 = match o.system32.clone().or_else(default_system32) {
        Some(d) => d,
        None => {
            eprintln!("minwine: cannot locate the guest DLLs; pass --system32 DIR");
            return ExitCode::FAILURE;
        }
    };
    let work = match WorkDir::new(o.work_dir.clone(), o.keep) {
        Ok(w) => w,
        Err(e) => {
            eprintln!("minwine: creating C:\\work: {e}");
            return ExitCode::FAILURE;
        }
    };
    let cfg = runtime::RunConfig {
        file_name: file_name.to_string(),
        args: o.args,
        env: o.env,
        app_dir,
        system32,
        work_dir: work.path.clone(),
    };
    let r = runtime::run(cfg);
    // Remove the work directory before exiting (std::process::exit runs no
    // destructors).
    drop(work);
    match r {
        // The entry point returned or the guest exited: that is the exit
        // code. Linux keeps its low 8 bits, as the oracle records them.
        Ok(code) => {
            let code = sys::terminal::select(sys::terminal::Kind::Guest, code);
            std::process::exit(code as i32)
        }
        Err(e) => {
            sys::terminal::select(sys::terminal::Kind::Startup, e.terminal_status());
            eprintln!("minwine: {}: {e}", o.exe.display());
            ExitCode::FAILURE
        }
    }
}

/// Early host setup failures still produce a terminal record. Ordinary CLI
/// setup errors keep Unix exit code 1 (usage keeps 2).
struct StartupReport;

impl Drop for StartupReport {
    fn drop(&mut self) {
        sys::terminal::select(sys::terminal::Kind::Startup, nt_types::NtStatus::UNSUCCESSFUL.to_raw());
    }
}

/// `../guest/system32` next to this binary: where `cargo xtask guest-dlls`
/// puts the DLLs relative to `target/<profile>/minwine`.
fn default_system32() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    Some(exe.parent()?.parent()?.join("guest/system32"))
}

/// The host directory behind `C:\work`: a fresh temporary directory removed
/// on drop unless kept, or one the user named (never removed).
struct WorkDir {
    path: PathBuf,
    remove: bool,
}

impl WorkDir {
    fn new(given: Option<PathBuf>, keep: bool) -> std::io::Result<WorkDir> {
        if let Some(path) = given {
            if !path.is_dir() {
                return Err(std::io::Error::other(format!("{} is not a directory", path.display())));
            }
            return Ok(WorkDir { path, remove: false });
        }
        let base = std::env::temp_dir();
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.subsec_nanos());
        for i in 0..100u32 {
            let path = base.join(format!("minwine-work-{}-{nanos:x}-{i}", std::process::id()));
            match std::fs::create_dir(&path) {
                Ok(()) => {
                    if keep {
                        eprintln!("minwine: C:\\work is {}", path.display());
                    }
                    return Ok(WorkDir { path, remove: !keep });
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e),
            }
        }
        Err(std::io::Error::other("no free temporary directory name"))
    }
}

impl Drop for WorkDir {
    fn drop(&mut self) {
        if self.remove {
            // remove_dir_all does not follow symlinks the guest may have
            // left behind.
            let _ = std::fs::remove_dir_all(&self.path);
        }
    }
}

fn main() -> ExitCode {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    match parse_args(&argv) {
        Ok(Command::Help) => {
            println!("{USAGE}");
            ExitCode::SUCCESS
        }
        Ok(Command::Version) => {
            println!("minwine {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        Ok(Command::Inspect(p)) => match load(&p) {
            Ok(img) => {
                print!("{}", pe::describe(&img));
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("minwine: {e}");
                ExitCode::FAILURE
            }
        },
        Ok(Command::Run(o)) => run(o),
        Err(e) => {
            eprintln!("minwine: {e}\n\n{USAGE}");
            ExitCode::from(2)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(a: &[&str]) -> Result<Command, String> {
        parse_args(&a.iter().map(|s| s.to_string()).collect::<Vec<_>>())
    }

    #[test]
    fn run_options_stop_at_the_exe() {
        let Command::Run(o) = p(&["run", "--env", "A=1", "app.exe", "--keep", "x"]).unwrap() else { panic!() };
        assert!(!o.keep, "options after the exe belong to the guest");
        assert_eq!(o.env, vec![("A".into(), "1".into())]);
        assert_eq!(o.exe, PathBuf::from("app.exe"));
        assert_eq!(o.args, vec!["--keep", "x"]);
    }

    #[test]
    fn directories() {
        let Command::Run(o) = p(&["run", "--work-dir", "/w", "--system32", "/s", "a.exe"]).unwrap() else { panic!() };
        assert_eq!((o.work_dir, o.system32), (Some(PathBuf::from("/w")), Some(PathBuf::from("/s"))));
    }

    #[test]
    fn temporary_work_dirs_are_removed_unless_kept() {
        let w = WorkDir::new(None, false).unwrap();
        let path = w.path.clone();
        std::fs::write(path.join("f"), b"x").unwrap();
        drop(w);
        assert!(!path.exists());
        let w = WorkDir::new(None, true).unwrap();
        let path = w.path.clone();
        drop(w);
        assert!(path.is_dir());
        std::fs::remove_dir_all(&path).unwrap();
        let given = WorkDir::new(Some(std::env::temp_dir()), false).unwrap();
        assert!(!given.remove);
        assert!(WorkDir::new(Some(PathBuf::from("/nonexistent/minwine")), false).is_err());
    }

    #[test]
    fn double_dash_allows_exe_names_starting_with_dashes() {
        let Command::Run(o) = p(&["run", "--", "--weird.exe"]).unwrap() else { panic!() };
        assert_eq!(o.exe, PathBuf::from("--weird.exe"));
    }

    #[test]
    fn retired_transport_options_are_rejected_only_before_the_exe() {
        for flag in ["--gateway=inproc", "--gateway=ring", "--gateway", "--unsandboxed"] {
            assert!(p(&["run", flag, "a.exe"]).unwrap_err().contains("unknown option"));
            let Command::Run(o) = p(&["run", "a.exe", flag]).unwrap() else { panic!() };
            assert_eq!(o.args, [flag]);
        }
        assert!(p(&["__guest"]).unwrap_err().contains("unknown command"));
    }

    #[test]
    fn errors() {
        assert!(p(&["run"]).is_err());
        assert!(p(&["run", "--bogus", "a.exe"]).is_err());
        assert!(p(&["run", "--env", "noequals", "a.exe"]).is_err());
        assert!(p(&["run", "--work-dir"]).is_err());
        assert!(p(&["run", "--system32"]).is_err());
        assert!(p(&["inspect"]).is_err());
        assert!(p(&["frobnicate"]).is_err());
    }
    #[test]
    fn status_fd_is_a_single_host_option_before_the_exe() {
        let Command::Run(o) = p(&["run", "--status-fd", "7", "a.exe", "--status-fd", "9"]).unwrap() else { panic!() };
        assert_eq!(o.status_fd, Some(7));
        assert_eq!(o.args, ["--status-fd", "9"]);
        for args in [
            vec!["run", "--status-fd"],
            vec!["run", "--status-fd", "-1", "a.exe"],
            vec!["run", "--status-fd", "2", "a.exe"],
            vec!["run", "--status-fd", "no", "a.exe"],
            vec!["run", "--status-fd", "2147483648", "a.exe"],
            vec!["run", "--status-fd", "3", "--status-fd", "4", "a.exe"],
        ] {
            assert!(p(&args).is_err(), "{args:?}");
        }
    }
}
