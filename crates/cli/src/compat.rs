//! `minwine steam-compat <verb> [args...]`: the entry point Steam calls
//! when minwine is a game's compatibility tool (D812, D813). The tool's
//! `toolmanifest.vdf` names it as `/bin/minwine steam-compat %verb%`.
//!
//! Steam's interface, as Proton's `proton` script (BSD-licensed, read for
//! behaviour only) answers it:
//! - `run`, `waitforexitandrun`: start the program named by the rest of
//!   the command line; `waitforexitandrun` first waits until the earlier
//!   runs in the same per-game folder ended (Proton: `wineserver -w`);
//! - `runinprefix`: the same as `run`;
//! - `getcompatpath`, `getnativepath`: a path converted to Windows' form or
//!   back, printed on standard output (Proton: `winepath`);
//! - `destroyprefix`: Proton removes its tracked prefix files; minwine
//!   removes nothing (a prefix holds the user's saves) and says so;
//! - anything else: an error, as Proton's "Need a verb.".
//!
//! Before a game's first start Steam runs its install script through the same
//! `run`: Valve's `legacycompat/iscriptevaluator.exe` with a script Steam wrote
//! for it, which starts the game's own installers (vcredist, DirectX, .NET).
//! It runs as any program, but in the directory Steam starts it in, for the
//! script's name is relative, and with the one function it needs (D1611,
//! D1612). Steam asks how far it is with a second run, `--get-current-step`.
//!
//! The per-game folder is `STEAM_COMPAT_DATA_PATH`; minwine's prefix is its
//! subfolder `minwine/`. Of Proton's `pfx/` beside it, only the user
//! profile `drive_c/users/steamuser` is used, as minwine's own (D816,
//! `shared_profile`); the rest is never read, moved or changed.

use std::ffi::OsString;
use std::io::Write;
use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::thread::JoinHandle;

/// The subfolder of `STEAM_COMPAT_DATA_PATH` that holds minwine's prefix
/// and its log; Proton's `pfx/` is a sibling minwine never touches.
pub const PREFIX_DIR: &str = "minwine";

/// The host environment marker `minwine run` reads (D814): launched by
/// Steam as its compatibility tool, so Steam's own launch settings for
/// the shader caches stand (the Fossilize layer is not switched off).
pub const STEAM_LAUNCH_ENV: &str = "MINWINE_STEAM_LAUNCH";

/// The program of Steam's install-script step, in lower case.
const INSTALL_SCRIPT_EXE: &str = "iscriptevaluator.exe";

/// What a verb does.
#[derive(Debug, PartialEq, Eq)]
pub enum Action {
    /// Start `minwine run` with `argv` (after the binary) and the host
    /// environment changes; `wait` first takes the folder's lock
    /// exclusively.
    Run { argv: Vec<OsString>, set: Vec<(String, OsString)>, unset: Vec<String>, wait: bool },
    /// Print this line on standard output.
    Print(String),
    /// Do nothing, successfully, and log why.
    Skip(String),
}

/// Variables of Steam's launch environment the game sees as Windows Steam
/// gives them to a game it starts (inferred: Proton passes the whole
/// environment through Wine; minwine passes these by name). The account
/// name variables are left out.
const GUEST_VARS: [&str; 5] = ["SteamAppId", "SteamGameId", "SteamOverlayGameId", "SteamClientLaunch", "SteamEnv"];

/// The beginnings of the graphics components' variables: DXVK's and
/// DXVK-NVAPI's, vkd3d-proton's, and those of Mesa's OpenGL (D1087). The game
/// gets every one the launch sets (D1081), as a Steam launch option does:
/// `VKD3D_CONFIG=nodxr %command%`, `GALLIUM_DRIVER=llvmpipe %command%`. The
/// host's own Mesa reads some of the same names in minwine's process.
const GRAPHICS_VARS: [&str; 7] = ["DXVK_", "VKD3D_", "GALLIUM_", "MESA_", "LIBGL_", "ZINK_", "WGL_"];

/// vkd3d-proton's log in the prefix's `logs` folder (D866).
pub const VKD3D_LOG: &str = "vkd3d-proton.log";

/// `path` as Windows names it under minwine: inside the prefix's drive C as
/// `C:\...`, anywhere else as `Z:\...` (Z: maps to /).
pub fn compat_path(path: &Path, drive_c: &Path) -> String {
    if let Ok(rest) = path.strip_prefix(drive_c) {
        return format!("C:\\{}", rest.to_string_lossy().replace('/', "\\"));
    }
    format!("Z:{}", path.to_string_lossy().replace('/', "\\"))
}

/// A Windows path as the host names it: `C:` in the prefix's drive C, `Z:`
/// at /; `None` for another drive or a relative path.
pub fn native_path(win: &str, drive_c: &Path) -> Option<PathBuf> {
    let b = win.as_bytes();
    if b.len() < 2 || b[1] != b':' {
        return None;
    }
    let rest = win[2..].trim_start_matches(['\\', '/']).replace('\\', "/");
    match b[0].to_ascii_uppercase() {
        b'C' => Some(drive_c.join(rest)),
        b'Z' => Some(Path::new("/").join(rest)),
        _ => None,
    }
}

/// `ld_library_path` without the entries a Steam runtime adds: those inside
/// the Steam client's folder `client`, or naming `steam-runtime` or
/// `steamrt`.
pub fn host_library_path(ld_library_path: &str, client: Option<&Path>) -> String {
    let steam = |e: &str| {
        e.contains("steam-runtime") || e.contains("steamrt") || client.is_some_and(|c| Path::new(e).starts_with(c))
    };
    ld_library_path.split(':').filter(|e| !e.is_empty() && !steam(e)).collect::<Vec<_>>().join(":")
}

/// `path` with each component spelled as the folder already spells it,
/// compared without case as Windows names compare (`C:\users` is the
/// prefix's `Users`); components with no such entry stay as given.
fn existing_case(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in path.components() {
        let given = c.as_os_str();
        let found = std::fs::read_dir(if out.as_os_str().is_empty() { Path::new(".") } else { &out })
            .ok()
            .and_then(|d| {
                d.flatten()
                    .map(|e| e.file_name())
                    .find(|n| n != given && n.to_string_lossy().eq_ignore_ascii_case(&given.to_string_lossy()))
            })
            .filter(|_| !out.join(given).exists());
        out.push(found.as_deref().unwrap_or(given));
    }
    out
}

/// The launch's own graphics variables ([`GRAPHICS_VARS`]) among `vars`, in
/// name order. An empty one counts as not set. A value that starts with `/`
/// is taken as a host path and written as Windows names it.
fn graphics_vars(vars: &[(OsString, OsString)], drive_c: &Path) -> Vec<(String, String)> {
    let mut out: Vec<_> = vars
        .iter()
        .filter_map(|(n, v)| Some((n.to_str()?, v)))
        .filter(|(n, v)| GRAPHICS_VARS.iter().any(|p| n.starts_with(p)) && !v.is_empty())
        .map(|(n, v)| {
            let value = if v.as_encoded_bytes().starts_with(b"/") {
                compat_path(Path::new(v), drive_c)
            } else {
                v.to_string_lossy().into_owned()
            };
            (n.to_string(), value)
        })
        .collect();
    out.sort();
    out
}

/// What `verb` with `args` does, from the environment `vars` and the
/// `minwine` binary at `minwine`.
pub fn plan(verb: &str, args: &[OsString], vars: &[(OsString, OsString)], minwine: &Path) -> Result<Action, String> {
    let env = |name: &str| vars.iter().find(|(n, _)| n == name).map(|(_, v)| v.clone());
    let data = env("STEAM_COMPAT_DATA_PATH").filter(|d| !d.is_empty()).map(PathBuf::from);
    let data = data.ok_or("no STEAM_COMPAT_DATA_PATH: Steam names the per-game folder")?;
    let prefix = data.join(PREFIX_DIR);
    let drive_c = prefix.join("drive_c");
    match verb {
        "getcompatpath" => {
            let p = args.first().ok_or("getcompatpath needs a path")?;
            Ok(Action::Print(compat_path(Path::new(p), &drive_c)))
        }
        "getnativepath" => {
            let p = args.first().ok_or("getnativepath needs a path")?.to_string_lossy().into_owned();
            let n = native_path(&p, &drive_c).ok_or_else(|| format!("getnativepath: no host path for {p}"))?;
            let n = existing_case(&n);
            Ok(Action::Print(n.to_string_lossy().into_owned()))
        }
        "destroyprefix" => Ok(Action::Skip(format!(
            "destroyprefix: minwine removes nothing; its prefix {} holds the game's saves (remove it by hand)",
            prefix.display()
        ))),
        "run" | "waitforexitandrun" | "runinprefix" => {
            let exe = args.first().ok_or_else(|| format!("{verb} needs a program"))?;
            let name = Path::new(exe).file_name().map(|n| n.to_string_lossy().to_ascii_lowercase());
            let tool = minwine.parent().and_then(Path::parent).ok_or("the minwine binary has no tool folder")?;
            let mut argv: Vec<OsString> = ["run", "--steam", "--console=none", "--prefix"].map(OsString::from).into();
            argv.push(prefix.clone().into());
            argv.push("--system32".into());
            argv.push(tool.join("guest/system32").into());
            // Steam's install-script step (D1611, D1612). `minwine run` inherits
            // this process's directory, which is `.` to it.
            if name.as_deref() == Some(INSTALL_SCRIPT_EXE) {
                argv.extend(["--steam-install-script", "--cwd", "."].map(OsString::from));
            }
            // Proton's user, whose profile the prefix shares (D816), unless
            // the prefix was made for another user before D816.
            if !crate::shared_profile::predates(&prefix) {
                argv.push("--user".into());
                argv.push(crate::shared_profile::USER.into());
            }
            let mut guest = Vec::new();
            for name in GUEST_VARS {
                if let Some(v) = env(name).filter(|v| !v.is_empty()) {
                    guest.push(format!("{name}={}", v.to_string_lossy()));
                }
            }
            if env("SteamAppId").is_none()
                && let Some(id) = env("STEAM_COMPAT_APP_ID").filter(|v| !v.is_empty())
            {
                guest.push(format!("SteamAppId={}", id.to_string_lossy()));
            }
            // The graphics components' variables: minwine's defaults, each
            // unless the launch sets it, then the launch's own (D1081). The
            // guest sees only the variables minwine passes it.
            let own = graphics_vars(vars, &drive_c);
            let mut default = |name: &str, path: PathBuf| {
                if !own.iter().any(|(n, _)| n == name) {
                    guest.push(format!("{name}={}", compat_path(&path, &drive_c)));
                }
            };
            // Where DXVK and vkd3d-proton keep their shader caches: in
            // Steam's per-game shader folder when Steam names one (Steam
            // removes it with the game), else where they keep them by
            // default, the prefix's LocalAppData. Never the game's folder,
            // which Steam owns. Their logs go to the prefix's `logs`;
            // vkd3d-proton's is one file, rewritten by each launch as DXVK's
            // are (D866). DXVK-NVAPI writes there only when the launch sets
            // its DXVK_NVAPI_LOG_LEVEL (D1081).
            let caches = env("STEAM_COMPAT_SHADER_PATH").filter(|v| !v.is_empty()).map(PathBuf::from);
            if let Some(c) = &caches {
                default("DXVK_SHADER_CACHE_PATH", c.join("DXVK_shader_cache"));
                default("VKD3D_SHADER_CACHE_PATH", c.join("vkd3d-proton"));
            }
            let logs = prefix.join(crate::game_log::DIR);
            default("DXVK_LOG_PATH", logs.clone());
            default("DXVK_NVAPI_LOG_PATH", logs.clone());
            default("VKD3D_LOG_FILE", logs.join(VKD3D_LOG));
            guest.extend(own.iter().map(|(n, v)| format!("{n}={v}")));
            for g in guest {
                argv.push("--env".into());
                argv.push(g.into());
            }
            argv.push("--".into());
            argv.extend(args.iter().cloned());
            let mut set = vec![(STEAM_LAUNCH_ENV.to_string(), OsString::from("1"))];
            let mut unset = Vec::new();
            // Steam names its virtual gamepads' file for a compatibility tool
            // `SteamVirtualGamepadInfo_Proton`; SDL reads it as
            // `SteamVirtualGamepadInfo`. Without it SDL takes the physical
            // controller as an extra pad with the wrong axes (D1019).
            if env("SteamVirtualGamepadInfo").is_none()
                && let Some(v) = env("SteamVirtualGamepadInfo_Proton")
            {
                set.push(("SteamVirtualGamepadInfo".into(), v));
            }
            // Mesa's cache in Steam's shader folder as Steam's layout has it,
            // unless the launch names one: the single-file cache
            // (`mesa_shader_cache_sf`), the one Steam's shader manager crawls
            // after the game exits (its shader_log, D814 run c3) and the one
            // Proton's runs of the game already filled.
            if let Some(c) = &caches
                && env("MESA_SHADER_CACHE_DIR").is_none()
            {
                set.push(("MESA_SHADER_CACHE_DIR".into(), c.clone().into()));
                if env("MESA_DISK_CACHE_SINGLE_FILE").is_none() {
                    set.push(("MESA_DISK_CACHE_SINGLE_FILE".into(), "1".into()));
                }
            }
            // The host's own library and program paths, not the Steam
            // runtime's (minwine is built against the host's libraries):
            // steam.sh saves them as SYSTEM_LD_LIBRARY_PATH and SYSTEM_PATH
            // before adding its runtime; without them, the library path's
            // entries inside the Steam client's folder or a Steam runtime
            // are dropped (inferred: steam.sh's own layout).
            let ld = match env("SYSTEM_LD_LIBRARY_PATH") {
                Some(v) => Some(v),
                None => env("LD_LIBRARY_PATH").and_then(|v| {
                    let client = env("STEAM_COMPAT_CLIENT_INSTALL_PATH").filter(|c| !c.is_empty());
                    let kept = host_library_path(&v.to_string_lossy(), client.as_deref().map(Path::new));
                    (kept != v.to_string_lossy()).then(|| kept.into())
                }),
            };
            if let Some(v) = ld {
                if v.is_empty() {
                    unset.push("LD_LIBRARY_PATH".into())
                } else {
                    set.push(("LD_LIBRARY_PATH".into(), v))
                }
            }
            if let Some(v) = env("SYSTEM_PATH").filter(|v| !v.is_empty()) {
                set.push(("PATH".into(), v));
            }
            Ok(Action::Run { argv, set, unset, wait: verb == "waitforexitandrun" })
        }
        _ => Err(format!("unknown verb {verb:?}")),
    }
}

/// One line in the folder's log, `<prefix>/steam-compat.log`.
fn log(prefix: Option<&Path>, line: &str) {
    eprintln!("minwine: steam-compat: {line}");
    let Some(prefix) = prefix else { return };
    if std::fs::create_dir_all(prefix).is_err() {
        return;
    }
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(prefix.join("steam-compat.log")) {
        let _ = writeln!(f, "{secs} {line}");
    }
}

/// `minwine steam-compat <verb> [args...]`.
pub fn main(argv: &[OsString]) -> ExitCode {
    let prefix =
        std::env::var_os("STEAM_COMPAT_DATA_PATH").filter(|d| !d.is_empty()).map(|d| PathBuf::from(d).join(PREFIX_DIR));
    let Some(verb) = argv.first().map(|v| v.to_string_lossy().into_owned()) else {
        log(prefix.as_deref(), "need a verb");
        return ExitCode::from(2);
    };
    let minwine = match std::env::current_exe() {
        Ok(m) => m,
        Err(e) => {
            log(prefix.as_deref(), &format!("no minwine binary: {e}"));
            return ExitCode::FAILURE;
        }
    };
    let vars: Vec<_> = std::env::vars_os().collect();
    let action = match plan(&verb, &argv[1..], &vars, &minwine) {
        Ok(a) => a,
        Err(e) => {
            log(prefix.as_deref(), &e);
            return ExitCode::FAILURE;
        }
    };
    match action {
        Action::Print(s) => {
            println!("{s}");
            ExitCode::SUCCESS
        }
        Action::Skip(why) => {
            log(prefix.as_deref(), &why);
            ExitCode::SUCCESS
        }
        Action::Run { argv: run, set, unset, wait } => {
            let prefix = prefix.expect("plan needs the data path");
            for dir in run_folders(&run, &prefix.join("drive_c")) {
                let _ = std::fs::create_dir_all(dir);
            }
            let program = argv.get(1).map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
            log(Some(&prefix), &format!("{verb} {program}"));
            // The profile shared with Proton's (D816), set up by one launch
            // at a time.
            let data = prefix.parent().expect("the prefix is in the per-game folder");
            let profile_lock =
                std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(prefix.join("profile.lock"));
            if let Ok(l) = &profile_lock {
                let _ = l.lock();
            }
            match crate::shared_profile::share(data, &prefix, now_secs()) {
                Ok(lines) => lines.iter().for_each(|l| log(Some(&prefix), l)),
                Err(e) => {
                    log(Some(&prefix), &e);
                    return ExitCode::FAILURE;
                }
            }
            drop(profile_lock);
            // The folder's runs hold its lock shared; waitforexitandrun takes
            // it exclusively first, so it starts once the earlier runs ended.
            let lock =
                std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(prefix.join("session.lock"));
            let lock = match lock {
                Ok(f) => f,
                Err(e) => {
                    log(Some(&prefix), &format!("session lock: {e}"));
                    return ExitCode::FAILURE;
                }
            };
            if wait {
                let _ = lock.lock();
            }
            let _ = lock.lock_shared();
            let mut cmd = std::process::Command::new(&minwine);
            cmd.args(&run);
            for (k, v) in &set {
                cmd.env(k, v);
            }
            for k in &unset {
                cmd.env_remove(k);
            }
            let head = format!("minwine {}: steam-compat {verb} {program}", env!("CARGO_PKG_VERSION"));
            let captured = capture(&prefix, &mut cmd, &head);
            let child = cmd.spawn();
            // The pipe's write ends go with the command: the log ends when
            // the run's own processes have closed theirs.
            drop(cmd);
            let (code, line) = match child.and_then(|mut c| c.wait()) {
                Ok(s) => {
                    // A signal ends it as a shell reports one: 128 + signal.
                    let code = s.code().unwrap_or_else(|| 128 + s.signal().unwrap_or(0));
                    (ExitCode::from(code as u8), format!("{verb} ended with status {code}"))
                }
                Err(e) => (ExitCode::FAILURE, format!("{verb}: {e}")),
            };
            log(Some(&prefix), &line);
            if let Some(Ok(mut f)) = captured.map(JoinHandle::join) {
                let _ = writeln!(f, "minwine: steam-compat: {line}");
            }
            code
        }
    }
}

/// Seconds since 1970.
fn now_secs() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// The folders a run's `--env` names for logs and caches, as host paths:
/// DXVK, DXVK-NVAPI and vkd3d-proton write only into existing ones. For
/// `VKD3D_LOG_FILE`, a file, its folder.
pub fn run_folders(run: &[OsString], drive_c: &Path) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    for a in run.windows(2).filter(|w| w[0] == "--env").map(|w| w[1].to_string_lossy().into_owned()) {
        for key in ["DXVK_LOG_PATH=", "DXVK_NVAPI_LOG_PATH=", "DXVK_SHADER_CACHE_PATH=", "VKD3D_SHADER_CACHE_PATH="] {
            dirs.extend(a.strip_prefix(key).and_then(|w| native_path(w, drive_c)));
        }
        if let Some(file) = a.strip_prefix("VKD3D_LOG_FILE=").and_then(|w| native_path(w, drive_c)) {
            dirs.extend(file.parent().map(Path::to_path_buf));
        }
    }
    dirs
}

/// The run's standard output and error into a new launch log in the
/// prefix's `logs` folder, headed by `head`, and copied to this process's
/// standard error (D866). `None`, logged, leaves them inherited: the log
/// never stops a launch. The thread ends when every writer has closed the
/// pipe and returns the log file.
fn capture(prefix: &Path, cmd: &mut std::process::Command, head: &str) -> Option<JoinHandle<std::fs::File>> {
    let dir = prefix.join(crate::game_log::DIR);
    let fallback = |what: String| {
        log(Some(prefix), &format!("log: {what}; minwine's output goes only to the inherited stdout and stderr"))
    };
    let (path, mut file, lines) = match crate::game_log::open(&dir, now_secs()) {
        Ok(o) => o,
        Err(e) => {
            fallback(format!("{}: {e}", dir.display()));
            return None;
        }
    };
    lines.iter().for_each(|l| log(Some(prefix), l));
    let _ = writeln!(file, "{head}");
    let (read, out, err) = match std::io::pipe().and_then(|(r, w)| Ok((r, w.try_clone()?, w))) {
        Ok(p) => p,
        Err(e) => {
            let _ = writeln!(file, "minwine: steam-compat: no pipe for the output: {e}");
            fallback(format!("no pipe: {e}"));
            return None;
        }
    };
    cmd.stdout(out).stderr(err);
    log(Some(prefix), &format!("log: {}", path.display()));
    Some(crate::game_log::tee(read, file, std::io::stderr(), crate::game_log::MAX_BYTES))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env_of(pairs: &[(&str, &str)]) -> Vec<(OsString, OsString)> {
        pairs.iter().map(|(k, v)| (k.into(), v.into())).collect()
    }

    fn os(a: &[&str]) -> Vec<OsString> {
        a.iter().map(OsString::from).collect()
    }

    #[test]
    fn paths_convert_both_ways() {
        let c = Path::new("/d/minwine/drive_c");
        assert_eq!(compat_path(Path::new("/games/a b/x.exe"), c), "Z:\\games\\a b\\x.exe");
        assert_eq!(compat_path(Path::new("/d/minwine/drive_c/users/u"), c), "C:\\users\\u");
        assert_eq!(native_path("Z:\\games\\x.exe", c), Some(PathBuf::from("/games/x.exe")));
        assert_eq!(native_path("c:\\users\\u", c), Some(PathBuf::from("/d/minwine/drive_c/users/u")));
        assert_eq!(native_path("D:\\x", c), None);
        assert_eq!(native_path("x", c), None);
    }

    #[test]
    fn a_launch_becomes_minwine_run_in_the_folder_s_own_subfolder() {
        let env = env_of(&[
            ("STEAM_COMPAT_DATA_PATH", "/s/compatdata/7"),
            ("STEAM_COMPAT_SHADER_PATH", "/s/shadercache/7"),
            ("SteamAppId", "7"),
            ("SteamGameId", "7"),
            ("SYSTEM_LD_LIBRARY_PATH", ""),
            ("SYSTEM_PATH", "/usr/bin"),
        ]);
        let a = plan("waitforexitandrun", &os(&["/g/game.exe", "-x"]), &env, Path::new("/t/bin/minwine")).unwrap();
        let Action::Run { argv, set, unset, wait } = a else { panic!("{a:?}") };
        assert!(wait);
        let argv: Vec<String> = argv.iter().map(|a| a.to_string_lossy().into_owned()).collect();
        let at = |s: &str| argv.iter().position(|a| a == s).unwrap();
        assert_eq!(argv[at("--prefix") + 1], "/s/compatdata/7/minwine");
        assert_eq!(argv[at("--user") + 1], "steamuser");
        assert_eq!(argv[at("--system32") + 1], "/t/guest/system32");
        assert!(argv.contains(&"SteamAppId=7".to_string()));
        assert!(argv.contains(&"VKD3D_SHADER_CACHE_PATH=Z:\\s\\shadercache\\7\\vkd3d-proton".to_string()));
        assert!(argv.contains(&"DXVK_SHADER_CACHE_PATH=Z:\\s\\shadercache\\7\\DXVK_shader_cache".to_string()));
        assert!(argv.contains(&"DXVK_LOG_PATH=Z:\\s\\compatdata\\7\\minwine\\logs".to_string()));
        assert!(argv.contains(&"VKD3D_LOG_FILE=Z:\\s\\compatdata\\7\\minwine\\logs\\vkd3d-proton.log".to_string()));
        // vkd3d-proton keeps its default level (D866).
        assert!(!argv.iter().any(|a| a.starts_with("VKD3D_DEBUG") || a.starts_with("VKD3D_SHADER_DEBUG")));
        assert_eq!(&argv[argv.len() - 3..], ["--", "/g/game.exe", "-x"]);
        assert!(set.contains(&(STEAM_LAUNCH_ENV.into(), "1".into())));
        assert!(set.contains(&("MESA_SHADER_CACHE_DIR".into(), "/s/shadercache/7".into())));
        assert!(set.contains(&("MESA_DISK_CACHE_SINGLE_FILE".into(), "1".into())));
        assert!(set.contains(&("PATH".into(), "/usr/bin".into())));
        assert_eq!(unset, ["LD_LIBRARY_PATH"]);
        // The user's own launch plays on the user's own audio, as under
        // Proton: nothing points PipeWire, PulseAudio or SDL elsewhere
        // (D815).
        let audio = ["PIPEWIRE_REMOTE", "PIPEWIRE_RUNTIME_DIR", "PULSE_SERVER", "SDL_AUDIO_DRIVER", "XDG_RUNTIME_DIR"];
        assert!(
            set.iter().all(|(k, _)| !audio.contains(&k.as_str())) && unset.iter().all(|k| !audio.contains(&k.as_str()))
        );
        assert!(!argv.iter().any(|a| audio.iter().any(|v| a.starts_with(v))));
        let Action::Run { wait, .. } = plan("run", &os(&["/g/game.exe"]), &env, Path::new("/t/bin/minwine")).unwrap()
        else {
            panic!()
        };
        assert!(!wait);
    }

    #[test]
    fn a_native_path_takes_the_folder_s_own_spelling() {
        let d = std::env::temp_dir().join(format!("minwine-compat-case-{}", std::process::id()));
        std::fs::create_dir_all(d.join("drive_c/Users/minwine")).unwrap();
        assert_eq!(existing_case(&d.join("drive_c/users/MINWINE/x")), d.join("drive_c/Users/minwine/x"));
        assert_eq!(existing_case(&d.join("drive_c/Users")), d.join("drive_c/Users"));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn vkd3d_proton_s_log_file_unless_the_launch_names_one_and_the_folders_made_for_it() {
        let argv_of = |pairs: &[(&str, &str)]| {
            let Action::Run { argv, .. } =
                plan("run", &os(&["/g/x.exe"]), &env_of(pairs), Path::new("/t/bin/minwine")).unwrap()
            else {
                panic!()
            };
            argv
        };
        let data = ("STEAM_COMPAT_DATA_PATH", "/d/7");
        let value = |argv: &[OsString]| {
            let all: Vec<_> = argv.iter().filter_map(|a| a.to_str()?.strip_prefix("VKD3D_LOG_FILE=")).collect();
            assert_eq!(all.len(), 1, "{argv:?}");
            all[0].to_string()
        };
        let ours = argv_of(&[data]);
        assert_eq!(value(&ours), "Z:\\d\\7\\minwine\\logs\\vkd3d-proton.log");
        // A host path, as Windows names it; a Windows path as given; an
        // empty one is not one.
        assert_eq!(value(&argv_of(&[data, ("VKD3D_LOG_FILE", "/tmp/v.log")])), "Z:\\tmp\\v.log");
        assert_eq!(value(&argv_of(&[data, ("VKD3D_LOG_FILE", "/d/7/minwine/drive_c/v.log")])), "C:\\v.log");
        assert_eq!(value(&argv_of(&[data, ("VKD3D_LOG_FILE", "C:\\v\\v.log")])), "C:\\v\\v.log");
        assert_eq!(value(&argv_of(&[data, ("VKD3D_LOG_FILE", "")])), "Z:\\d\\7\\minwine\\logs\\vkd3d-proton.log");
        // The folders made before the run: the logs folder once for each
        // variable naming it, the caches' when Steam names them, in the
        // order of the variables.
        let drive_c = Path::new("/d/7/minwine/drive_c");
        let logs = PathBuf::from("/d/7/minwine/logs");
        assert_eq!(run_folders(&ours, drive_c), [logs.clone(), logs.clone(), logs.clone()]);
        let shaders = argv_of(&[data, ("STEAM_COMPAT_SHADER_PATH", "/c/7"), ("VKD3D_LOG_FILE", "C:\\v\\v.log")]);
        assert_eq!(
            run_folders(&shaders, drive_c),
            [
                PathBuf::from("/c/7/DXVK_shader_cache"),
                PathBuf::from("/c/7/vkd3d-proton"),
                logs.clone(),
                logs,
                drive_c.join("v"),
            ]
        );
    }

    /// D1081: the launch's own DXVK, DXVK-NVAPI and vkd3d-proton variables
    /// reach the game, in place of minwine's of the same name; no other
    /// variable of the host does.
    #[test]
    fn the_launch_s_graphics_variables_reach_the_game_and_win_over_minwine_s() {
        let guest = |pairs: &[(&str, &str)]| -> Vec<String> {
            let mut all = vec![("STEAM_COMPAT_DATA_PATH", "/d/7"), ("STEAM_COMPAT_SHADER_PATH", "/c/7")];
            all.extend(pairs);
            let Action::Run { argv, .. } =
                plan("run", &os(&["/g/x.exe"]), &env_of(&all), Path::new("/t/bin/minwine")).unwrap()
            else {
                panic!()
            };
            argv.windows(2).filter(|w| w[0] == "--env").map(|w| w[1].to_str().unwrap().to_string()).collect()
        };
        // Absent: minwine's own five, and neither a log level nor the
        // override for other vendors' cards.
        let ours = [
            "DXVK_SHADER_CACHE_PATH=Z:\\c\\7\\DXVK_shader_cache",
            "VKD3D_SHADER_CACHE_PATH=Z:\\c\\7\\vkd3d-proton",
            "DXVK_LOG_PATH=Z:\\d\\7\\minwine\\logs",
            "DXVK_NVAPI_LOG_PATH=Z:\\d\\7\\minwine\\logs",
            "VKD3D_LOG_FILE=Z:\\d\\7\\minwine\\logs\\vkd3d-proton.log",
        ];
        assert_eq!(guest(&[]), ours);
        // Passed, in name order after minwine's; an empty one, one of
        // another component and a name that only contains a prefix are not.
        let passed = guest(&[
            ("VKD3D_DISABLE_EXTENSIONS", "VK_EXT_x"),
            ("DXVK_ENABLE_NVAPI", "0"),
            ("DXVK_NVAPI_LOG_LEVEL", "info"),
            ("DXVK_CONFIG", "dxgi.maxFrameRate = 60; d3d11.samplerAnisotropy = 16"),
            ("DXVK_HUD", ""),
            ("HOME", "/home/u"),
            ("MY_DXVK_HUD", "fps"),
        ]);
        assert_eq!(passed[..5], ours);
        assert_eq!(
            passed[5..],
            [
                "DXVK_CONFIG=dxgi.maxFrameRate = 60; d3d11.samplerAnisotropy = 16",
                "DXVK_ENABLE_NVAPI=0",
                "DXVK_NVAPI_LOG_LEVEL=info",
                "VKD3D_DISABLE_EXTENSIONS=VK_EXT_x",
            ]
        );
        // Mesa's OpenGL (D1087): `minwine run` then leaves the driver alone.
        let mesa = guest(&[
            ("ZINK_DEBUG", "validation"),
            ("GALLIUM_DRIVER", "llvmpipe"),
            ("LIBGL_ALWAYS_SOFTWARE", "1"),
            ("MESA_GL_VERSION_OVERRIDE", "4.5"),
            ("WGL_DISABLE_ERROR_DIALOGS", "true"),
            ("GALLIUMX", "1"),
        ]);
        assert_eq!(mesa[..5], ours);
        assert_eq!(
            mesa[5..],
            [
                "GALLIUM_DRIVER=llvmpipe",
                "LIBGL_ALWAYS_SOFTWARE=1",
                "MESA_GL_VERSION_OVERRIDE=4.5",
                "WGL_DISABLE_ERROR_DIALOGS=true",
                "ZINK_DEBUG=validation",
            ]
        );
        // Overridden: each name once, with the launch's value. A host path
        // is written as Windows names it, any other value as given.
        let won = guest(&[
            ("DXVK_LOG_PATH", "/tmp/a b"),
            ("DXVK_NVAPI_LOG_PATH", "C:\\n"),
            ("DXVK_CONFIG_FILE", "/d/7/minwine/drive_c/dxvk.conf"),
            ("DXVK_SHADER_CACHE_PATH", "/tmp/c"),
            ("VKD3D_SHADER_CACHE_PATH", "0"),
            ("VKD3D_LOG_FILE", "/tmp/v.log"),
        ]);
        assert_eq!(
            won,
            [
                "DXVK_CONFIG_FILE=C:\\dxvk.conf",
                "DXVK_LOG_PATH=Z:\\tmp\\a b",
                "DXVK_NVAPI_LOG_PATH=C:\\n",
                "DXVK_SHADER_CACHE_PATH=Z:\\tmp\\c",
                "VKD3D_LOG_FILE=Z:\\tmp\\v.log",
                "VKD3D_SHADER_CACHE_PATH=0",
            ]
        );
    }

    fn tmp(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("minwine-compat-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn a_run_s_output_is_captured_in_its_launch_log() {
        let prefix = tmp("capture");
        let mut cmd = std::process::Command::new("sh");
        cmd.args(["-c", "echo out; echo err >&2; echo out2"]);
        let t = capture(&prefix, &mut cmd, "head").expect("a launch log");
        let status = cmd.spawn().and_then(|mut c| c.wait()).unwrap();
        drop(cmd);
        assert!(status.success());
        let mut f = t.join().unwrap();
        writeln!(f, "tail").unwrap();
        let logs: Vec<_> = std::fs::read_dir(prefix.join("logs")).unwrap().flatten().map(|e| e.path()).collect();
        assert_eq!(logs.len(), 1);
        assert_eq!(std::fs::read_to_string(&logs[0]).unwrap(), "head\nout\nerr\nout2\ntail\n");
        let compat_log = std::fs::read_to_string(prefix.join("steam-compat.log")).unwrap();
        assert!(compat_log.contains(&format!("log: {}", logs[0].display())), "{compat_log}");
        let _ = std::fs::remove_dir_all(&prefix);
    }

    #[test]
    fn a_launch_log_that_cannot_be_made_leaves_the_output_inherited() {
        let prefix = tmp("nolog");
        std::fs::write(prefix.join("logs"), b"a file where the folder goes").unwrap();
        let mut cmd = std::process::Command::new("true");
        assert!(capture(&prefix, &mut cmd, "head").is_none());
        assert!(cmd.status().unwrap().success());
        let compat_log = std::fs::read_to_string(prefix.join("steam-compat.log")).unwrap();
        assert!(compat_log.contains("goes only to the inherited stdout and stderr"), "{compat_log}");
        let _ = std::fs::remove_dir_all(&prefix);
    }

    #[test]
    fn the_steam_runtime_s_library_entries_are_dropped() {
        let l = "/s/ubuntu12_32/steam-runtime/lib:/opt/x/lib:/s/ubuntu12_64:/home/u/steamrt64/pv/lib";
        assert_eq!(host_library_path(l, Some(Path::new("/s"))), "/opt/x/lib");
        let env = env_of(&[
            ("STEAM_COMPAT_DATA_PATH", "/d"),
            ("STEAM_COMPAT_CLIENT_INSTALL_PATH", "/s"),
            ("LD_LIBRARY_PATH", "/s/a"),
        ]);
        let Action::Run { unset, .. } = plan("run", &os(&["/g/x.exe"]), &env, Path::new("/t/bin/minwine")).unwrap()
        else {
            panic!()
        };
        assert_eq!(unset, ["LD_LIBRARY_PATH"]);
    }

    #[test]
    fn the_install_script_step_runs_where_steam_starts_it() {
        let env = env_of(&[("STEAM_COMPAT_DATA_PATH", "/s/compatdata/7")]);
        let argv_of = |args: &[&str]| {
            let a = plan("run", &os(args), &env, Path::new("/t/bin/minwine")).unwrap();
            let Action::Run { argv, wait: false, .. } = a else { panic!("{a:?}") };
            argv
        };
        for rest in [&[r"legacycompat\evaluatorscript_7.vdf"][..], &["--get-current-step", "7"]] {
            for exe in ["/s/legacycompat/iscriptevaluator.exe", "/s/legacycompat/IScriptEvaluator.EXE"] {
                let argv = argv_of(&[&[exe][..], rest].concat());
                let split = argv.iter().position(|a| a == "--").unwrap();
                assert!(argv[..split].windows(3).any(|w| w == os(&["--steam-install-script", "--cwd", "."])));
                assert_eq!(argv[split + 1..], os(&[&[exe][..], rest].concat()));
            }
        }
        // A game starts in its own folder, without the function.
        let game = argv_of(&["/g/game.exe", "/s/iscriptevaluator.exe"]);
        assert!(!game.iter().any(|a| a == "--cwd" || a == "--steam-install-script"));
    }

    #[test]
    fn destroyprefix_changes_nothing_and_a_bad_command_is_an_error() {
        let env = env_of(&[("STEAM_COMPAT_DATA_PATH", "/s/compatdata/7")]);
        let m = Path::new("/t/bin/minwine");
        assert!(matches!(plan("destroyprefix", &[], &env, m).unwrap(), Action::Skip(_)));
        assert!(plan("frobnicate", &[], &env, m).is_err());
        assert!(plan("run", &[], &env, m).is_err());
        assert!(plan("run", &os(&["/g/x.exe"]), &env_of(&[]), m).is_err(), "no data path");
        assert_eq!(plan("getcompatpath", &os(&["/g/x.exe"]), &env, m).unwrap(), Action::Print("Z:\\g\\x.exe".into()));
        assert_eq!(
            plan("getnativepath", &os(&["C:\\users"]), &env, m).unwrap(),
            Action::Print("/s/compatdata/7/minwine/drive_c/users".into())
        );
    }
}
