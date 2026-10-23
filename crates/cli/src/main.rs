//! `minwine`: run or inspect Windows x64 console programs.
//!
//! Until M9 is complete nothing here is a sandbox, so `run` refuses to start
//! without `--unsandboxed` (plan §1). From M2, `run` maps a freestanding exe
//! (no imports, no static TLS) and calls its entry point in this process.

use std::path::PathBuf;
use std::process::ExitCode;

const USAGE: &str = "\
usage:
  minwine run [--unsandboxed] [--gateway=inproc|ring] [--env K=V]... [--keep] <app.exe> [args...]
  minwine inspect <image>
  minwine --version

run exits with the guest's exit code (its low 8 bits); otherwise
exit codes: 0 ok, 1 error, 2 usage, 3 not implemented yet";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum GatewayKind {
    InProc,
    Ring,
}

#[derive(Debug, PartialEq, Eq)]
struct RunOpts {
    unsandboxed: bool,
    gateway: GatewayKind,
    env: Vec<(String, String)>,
    keep: bool,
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
                unsandboxed: false,
                gateway: GatewayKind::InProc,
                env: Vec::new(),
                keep: false,
                exe: PathBuf::new(),
                args: Vec::new(),
            };
            loop {
                let Some(a) = it.next() else { return Err("run: missing <app.exe>".into()) };
                match a.as_str() {
                    "--unsandboxed" => o.unsandboxed = true,
                    "--keep" => o.keep = true,
                    "--gateway=inproc" => o.gateway = GatewayKind::InProc,
                    "--gateway=ring" => o.gateway = GatewayKind::Ring,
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
    if !o.unsandboxed {
        eprintln!(
            "minwine: refusing to run: the sandbox is not implemented yet (plan M9).\n\
             Pass --unsandboxed to run untrusted code WITHOUT isolation."
        );
        return ExitCode::from(2);
    }
    eprintln!("minwine: WARNING: running without a sandbox");
    if o.gateway == GatewayKind::Ring {
        eprintln!("minwine: --gateway=ring is not implemented yet (plan M5)");
        return ExitCode::from(3);
    }
    let exe = match std::fs::read(&o.exe) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("minwine: {}: {e}", o.exe.display());
            return ExitCode::FAILURE;
        }
    };
    let Some(file_name) = o.exe.file_name().and_then(|n| n.to_str()) else {
        eprintln!("minwine: {}: the file name is not valid UTF-8", o.exe.display());
        return ExitCode::FAILURE;
    };
    let cfg = runtime::RunConfig { exe, file_name: file_name.to_string(), args: o.args, env: o.env };
    match runtime::run(cfg) {
        // The entry point returned: that is the exit code. Linux keeps its
        // low 8 bits, as the oracle records them.
        Ok(code) => std::process::exit(code as i32),
        Err(e) => {
            eprintln!("minwine: {}: {e}", o.exe.display());
            ExitCode::FAILURE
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
        let Command::Run(o) = p(&["run", "--unsandboxed", "--env", "A=1", "app.exe", "--keep", "x"]).unwrap() else {
            panic!()
        };
        assert!(o.unsandboxed);
        assert!(!o.keep, "options after the exe belong to the guest");
        assert_eq!(o.env, vec![("A".into(), "1".into())]);
        assert_eq!(o.exe, PathBuf::from("app.exe"));
        assert_eq!(o.args, vec!["--keep", "x"]);
    }

    #[test]
    fn double_dash_allows_exe_names_starting_with_dashes() {
        let Command::Run(o) = p(&["run", "--", "--weird.exe"]).unwrap() else { panic!() };
        assert_eq!(o.exe, PathBuf::from("--weird.exe"));
    }

    #[test]
    fn errors() {
        assert!(p(&["run"]).is_err());
        assert!(p(&["run", "--bogus", "a.exe"]).is_err());
        assert!(p(&["run", "--env", "noequals", "a.exe"]).is_err());
        assert!(p(&["inspect"]).is_err());
        assert!(p(&["frobnicate"]).is_err());
    }
}
