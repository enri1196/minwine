//! `minwine`: run or inspect Windows x64 console programs.
//!
mod prefix;

use std::path::PathBuf;
use std::process::ExitCode;

const USAGE: &str = "\
usage:
  minwine run [--env K=V]... [--keep]
              [--prefix DIR] [--work-dir DIR] [--system32 DIR] [--status-fd N] <app.exe> [args...]
  minwine inspect <image>
  minwine doctor [--json] [--probe-display] [--probe-audio]
  minwine --version

--status-fd N reports one binary MWST v1
terminal record on an inherited writable nonblocking pipe, fd >= 3.

Prefixes persist at $HOME/.local/share/minwine/prefix, or --prefix DIR.
C: maps to drive_c; Z: maps to /. The exe directory is the initial cwd.
Missing built DLLs are installed into C:\\Windows\\System32; existing names
are retained. --system32 DIR overrides that directory for development.
--work-dir DIR maps C:\\work to DIR and selects it as cwd. --keep is a
deprecated no-op; prefixes and given directories are always kept.

doctor reports host capabilities (kernel facilities, io_uring, SDL) against
the M9 profiles. --json prints the schema minwine-doctor/1. Display and audio
are initialised only with --probe-display and --probe-audio. Exit status 0
when the linux-core profile is supported, 1 otherwise.

run exits with the guest's exit code (its low 8 bits); otherwise
exit codes: 0 ok, 1 error, 2 usage, 3 not implemented yet";

#[derive(Debug, PartialEq, Eq)]
struct RunOpts {
    env: Vec<(String, String)>,
    keep: bool,
    prefix: Option<PathBuf>,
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
    Doctor { json: bool, requested: platform::capability::ProbeRequest },
    Version,
    Help,
}

fn parse_args(argv: &[String]) -> Result<Command, String> {
    let mut it = argv.iter();
    match it.next().map(String::as_str) {
        None | Some("-h" | "--help" | "help") => Ok(Command::Help),
        Some("--version" | "-V") => Ok(Command::Version),
        Some("doctor") => {
            let mut json = false;
            let mut requested = platform::capability::ProbeRequest::default();
            for a in it {
                match a.as_str() {
                    "--json" => json = true,
                    "--probe-display" => requested.display = true,
                    "--probe-audio" => requested.audio = true,
                    other => return Err(format!("doctor: unknown option {other}")),
                }
            }
            Ok(Command::Doctor { json, requested })
        }
        Some("inspect") => match (it.next(), it.next()) {
            (Some(p), None) => Ok(Command::Inspect(PathBuf::from(p))),
            _ => Err("inspect takes exactly one path".into()),
        },
        Some("run") => {
            let mut o = RunOpts {
                env: Vec::new(),
                keep: false,
                prefix: None,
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
                    "--prefix" => {
                        if o.prefix.is_some() {
                            return Err("--prefix may only be specified once".into());
                        }
                        o.prefix = Some(PathBuf::from(it.next().ok_or("--prefix needs a directory")?));
                    }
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
    let cfg = match configure(&o) {
        Ok(cfg) => cfg,
        Err(e) => {
            eprintln!("minwine: {e}");
            return ExitCode::FAILURE;
        }
    };
    if o.keep {
        eprintln!("minwine: --keep is deprecated; prefixes always persist");
    }
    // This original host main thread owns the platform pump; runtime runs
    // every guest entry (including initial DLL/TLS calls) on registered workers.
    let r = runtime::run(cfg);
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

fn configure(o: &RunOpts) -> std::io::Result<runtime::RunConfig> {
    let path = match &o.prefix {
        Some(p) if !p.as_os_str().is_empty() => p.clone(),
        Some(_) => return Err(std::io::Error::other("--prefix needs a nonempty directory")),
        None => prefix::default_path(std::env::var_os("HOME").map(PathBuf::from))?,
    };
    let prefix = prefix::Prefix::new(&path, std::env::var("USER").ok().as_deref())?;
    if o.system32.is_none()
        && let Some(source) = default_system32()
    {
        prefix.install(&source)?;
    }
    let exe = o.exe.canonicalize()?;
    let app = exe.parent().ok_or_else(|| std::io::Error::other("exe has no directory"))?;
    let image_path = prefix.dos_path(&exe)?;
    let current_directory = match &o.work_dir {
        Some(dir) if dir.is_dir() => r"C:\work\".to_string(),
        Some(_) => return Err(std::io::Error::other("--work-dir must name an existing directory")),
        None => format!("{}\\", prefix.dos_path(app)?.trim_end_matches('\\')),
    };
    let mut env = loader_environment(&prefix.user);
    env.extend(o.env.iter().cloned());
    Ok(runtime::RunConfig {
        image_path,
        current_directory,
        args: o.args.clone(),
        env,
        drive_c: prefix.drive_c,
        system32: o.system32.clone(),
        work_dir: o.work_dir.clone(),
        // The private child entry beside this binary (D278).
        child_entry: std::env::current_exe().ok().map(|e| e.with_file_name("minwine-child")),
    })
}

fn loader_environment(user: &str) -> Vec<(String, String)> {
    let profile = format!(r"C:\Users\{user}");
    let temp = format!(r"{profile}\AppData\Local\Temp");
    vec![
        ("USERNAME".into(), user.into()),
        ("APPDATA".into(), format!(r"{profile}\AppData\Roaming")),
        ("LOCALAPPDATA".into(), format!(r"{profile}\AppData\Local")),
        ("HOMEPATH".into(), format!(r"\Users\{user}")),
        ("USERPROFILE".into(), profile),
        ("TEMP".into(), temp.clone()),
        ("TMP".into(), temp),
        ("ProgramData".into(), r"C:\ProgramData".into()),
        ("ProgramFiles".into(), r"C:\Program Files".into()),
    ]
}

fn doctor(json: bool, requested: platform::capability::ProbeRequest) -> ExitCode {
    let report = platform::capability::evaluate(&platform::host::gather(requested));
    if json {
        print!("{}", platform::report::to_json(&report, requested));
    } else {
        print!("{}", platform::report::to_text(&report));
    }
    if report.linux_core_supported() { ExitCode::SUCCESS } else { ExitCode::FAILURE }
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
        Ok(Command::Doctor { json, requested }) => doctor(json, requested),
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
    fn doctor_takes_its_flags_and_nothing_else() {
        let Command::Doctor { json, requested } = p(&["doctor", "--json", "--probe-display"]).unwrap() else {
            panic!()
        };
        assert!(json);
        assert!(requested.display && !requested.audio);
        let Command::Doctor { json, requested } = p(&["doctor"]).unwrap() else { panic!() };
        assert!(!json && requested == platform::capability::ProbeRequest::default());
        assert!(p(&["doctor", "--fix"]).unwrap_err().contains("unknown option"));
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
        let Command::Run(o) = p(&["run", "--prefix", "/p", "--work-dir", "/w", "--system32", "/s", "a.exe"]).unwrap()
        else {
            panic!()
        };
        assert_eq!(o.prefix, Some(PathBuf::from("/p")));
        assert_eq!((o.work_dir, o.system32), (Some(PathBuf::from("/w")), Some(PathBuf::from("/s"))));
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
        assert!(p(&["run", "--prefix"]).is_err());
        assert!(p(&["run", "--prefix", "a", "--prefix", "b", "x.exe"]).is_err());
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
