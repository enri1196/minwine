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
//!                                                               functions the pinned Wine lacks; it has
//!                                                               no goldens and must exit 0, D49)
//! tests/conformance/<case>/expected/     stdout, stderr, exit, work/** (written by this command)
//! ```
//!
//! Determinism: Wine version pinned to [`WINE_VERSION`] (D17), fresh prefix
//! per invocation, the program started by a launcher with minwine's fixed
//! environment (`loader::process::environment`, D41), `WINEDEBUG=-all`, `LANG=C.UTF-8`, `TZ=UTC`, Windows
//! version `win10` (10.0.19045), Vulkan drivers disabled (Mesa prints
//! host-specific warnings to stderr otherwise), `winedbg.exe` disabled (on
//! an unhandled exception it dumps registers, host library addresses and
//! the host kernel version to stdout), stdout/stderr
//! redirected to files (never a tty). Unix exit statuses are 8 bits, so
//! `exit` holds the low byte of the Windows exit code; tests that need the
//! full code must print it.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::util::{self, Result, data_lines};

/// The oracle's Wine, as printed by `wine --version` (D17). Changing it
/// means re-recording every case under `tests/conformance/`.
pub const WINE_VERSION: &str = "wine-11.20";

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
    /// More files of `target/guest-progs` that go next to the exe in
    /// `C:\app` (test DLLs).
    pub files: Vec<String>,
}

/// What `compare` may name.
pub const OUTPUTS: [&str; 3] = ["exit", "stdout", "stderr"];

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
        let (mut exe, mut since, mut args, mut stdin, mut use_oracle) = (None, None, Vec::new(), None, true);
        let mut files = Vec::new();
        let mut compare: Vec<String> = OUTPUTS.iter().map(|s| s.to_string()).collect();
        for (n, l) in data_lines(&text) {
            let (k, v) = l.split_once('=').ok_or(format!("{name}/case.txt:{n}: expected key = value"))?;
            match k.trim() {
                "exe" => exe = Some(v.trim().to_string()),
                "since" => since = Some(milestone(v.trim()).ok_or(format!("{name}/case.txt:{n}: since must be M<n>"))?),
                "args" => args = v.split_whitespace().map(String::from).collect(),
                "files" => files = v.split_whitespace().map(String::from).collect(),
                "stdin" => stdin = Some(dir.join(v.trim())),
                "oracle" => {
                    use_oracle = match v.trim() {
                        "yes" => true,
                        "no" => false,
                        _ => return Err(format!("{name}/case.txt:{n}: oracle must be yes or no")),
                    }
                }
                "compare" => {
                    compare = v.split_whitespace().map(String::from).collect();
                    if compare.is_empty() || compare.iter().any(|c| !OUTPUTS.contains(&c.as_str())) {
                        return Err(format!("{name}/case.txt:{n}: compare takes a subset of {OUTPUTS:?}"));
                    }
                }
                other => return Err(format!("{name}/case.txt:{n}: unknown key {other:?}")),
            }
        }
        let exe = exe.ok_or(format!("{name}/case.txt: missing exe"))?;
        let since = since.ok_or(format!("{name}/case.txt: missing since"))?;
        cases.push(Case { name, dir, exe, since, args, stdin, compare, oracle: use_oracle, files });
    }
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

pub fn run(root: &Path, wine: Option<String>, only: &[String]) -> Result<()> {
    let wine = wine.or_else(|| std::env::var("WINE").ok()).unwrap_or_else(|| "wine".into());
    let wineserver = std::env::var("WINESERVER").unwrap_or_else(|_| "wineserver".into());
    let version = util::output(Command::new(&wine).arg("--version"))?;
    let version = version.trim();
    if version != WINE_VERSION {
        return Err(format!("oracle needs {WINE_VERSION}, found {version} (see docs/decisions.md D17)"));
    }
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
    util::run(c.args(["wineboot", "-i"]).stdout(Stdio::null()).stderr(Stdio::null()))?;
    let mut c = Command::new(&wine);
    env(&mut c);
    util::run(
        c.args([
            "reg",
            "add",
            r"HKEY_CURRENT_USER\Software\Wine",
            "/v",
            "Version",
            "/t",
            "REG_SZ",
            "/d",
            "win10",
            "/f",
        ])
        .stdout(Stdio::null()),
    )?;
    let mut c = Command::new(&wineserver);
    env(&mut c);
    util::run(c.arg("-w"))?;

    let progs = root.join("target/guest-progs");
    let launcher = build_launcher(root)?;
    let launch_dir = prefix.join("drive_c/minwine-oracle");
    std::fs::create_dir_all(&launch_dir).map_err(|e| e.to_string())?;
    std::fs::copy(&launcher, launch_dir.join("launch.exe")).map_err(|e| format!("{}: {e}", launcher.display()))?;
    for case in cases.iter().filter(|c| {
        if !c.oracle {
            println!("{}: no oracle (self-checking)", c.name);
        }
        c.oracle
    }) {
        let drive_c = prefix.join("drive_c");
        let (work, app) = (drive_c.join("work"), drive_c.join("app"));
        let _ = std::fs::remove_dir_all(&work);
        let _ = std::fs::remove_dir_all(&app);
        std::fs::create_dir_all(&work).map_err(|e| e.to_string())?;
        std::fs::create_dir_all(&app).map_err(|e| e.to_string())?;
        std::fs::create_dir_all(drive_c.join("ProgramData")).map_err(|e| e.to_string())?;
        for f in std::iter::once(&case.exe).chain(&case.files) {
            let src = progs.join(f);
            std::fs::copy(&src, app.join(f))
                .map_err(|e| format!("{}: {e} (run `cargo xtask guest-progs` first)", src.display()))?;
        }

        let expected = case.dir.join("expected");
        let _ = std::fs::remove_dir_all(&expected);
        std::fs::create_dir_all(&expected).map_err(|e| e.to_string())?;
        let stdout = std::fs::File::create(expected.join("stdout")).map_err(|e| e.to_string())?;
        let stderr = std::fs::File::create(expected.join("stderr")).map_err(|e| e.to_string())?;
        let stdin = match &case.stdin {
            Some(p) => Stdio::from(std::fs::File::open(p).map_err(|e| format!("{}: {e}", p.display()))?),
            None => Stdio::null(),
        };
        let mut c = Command::new(&wine);
        env(&mut c);
        let extra = if case.name == "prefix_namespace" { namespace_fixture(&prefix)? } else { Vec::new() };
        let guest_env = launcher_env(&extra)?;
        c.envs(guest_env.iter().map(|(k, v)| (k, v)));
        let st = c
            .arg(r"C:\minwine-oracle\launch.exe")
            .arg(format!(r"C:\app\{}", case.exe))
            .args(&case.args)
            .current_dir(&work)
            .stdin(stdin)
            .stdout(stdout)
            .stderr(stderr)
            .status()
            .map_err(|e| e.to_string())?;
        let code = st.code().ok_or(format!("{}: killed by a signal", case.name))?;
        util::write(&expected.join("exit"), &format!("{code}\n"))?;
        copy_tree(&work, &expected.join("work"))?;
        println!("{}: exit {code}", case.name);
    }
    let mut c = Command::new(&wineserver);
    env(&mut c);
    let _ = c.arg("-k").status();
    Ok(())
}
