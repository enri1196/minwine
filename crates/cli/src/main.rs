//! `minwine`: run or inspect Windows x64 console programs.
//!
mod compat;
mod fsr;
mod game_log;
mod host_roots;
mod ngx;
mod prefix;
mod shared_profile;
mod valve;

use std::path::{Path, PathBuf};
use std::process::ExitCode;

const USAGE: &str = "\
usage:
  minwine run [--env K=V]... [--keep] [--app-id ID] [--console=auto|none]
              [--new-console-terminal=COMMAND] [--steam] [--user NAME]
              [--prefix DIR] [--cwd DIR | --work-dir DIR] [--system32 DIR] [--status-fd N]
              [--steam-install-script] <app.exe> [args...]
  minwine desktop-entry [--prefix DIR] [--app-id ID] [--output FILE] <app.exe>
  minwine steam-compat <verb> [args...]
  minwine inspect <image>
  minwine doctor [--json] [--probe-display] [--probe-audio]
  minwine fsr4 install [--from FILE]
  minwine --version

--status-fd N reports one binary MWST v1
terminal record on an inherited writable nonblocking pipe, fd >= 3.

Prefixes persist at $HOME/.local/share/minwine/prefix, or --prefix DIR.
C: maps to drive_c; Z: maps to /. The exe directory is the initial cwd;
--cwd DIR starts in the host directory DIR instead.
C:\\Windows\\System32 is minwine's own DLL set, ../guest/system32 beside this
binary (where `cargo xtask guest-dlls` puts it), and below it the prefix's
own System32, for the names the set lacks and for what programs write (D1084).
--system32 DIR takes the set from DIR instead. Without a set beside the
binary, the DLLs that folder does hold are copied into the prefix where
missing, and the prefix's own are used.
--user NAME names the prefix user, whose profile is C:\\Users\\NAME (default:
$USER, else minwine); a prefix keeps the name it was made with, which its
registry records. --work-dir DIR maps C:\\work to DIR and selects it as cwd. --keep is a
deprecated no-op; prefixes and given directories are always kept.

A program whose standard input, output or error is a terminal gets a
console on that terminal (--console=auto, the default); --console=none
runs it without one, its standard handles the redirected streams.

A new console (CREATE_NEW_CONSOLE, AllocConsole) has no window and no
terminal: it is headless, its output kept in its screen buffer only.
--new-console-terminal=COMMAND (default: $MINWINE_NEW_CONSOLE_TERMINAL)
gives each one a terminal instead: COMMAND runs through /bin/sh -c with {}
replaced by 'minwine console-relay SOCKET', for example
--new-console-terminal='foot -e {}'. Nothing is launched unless it is set.
minwine console-relay is that relay; it is not meant to be run by hand.

--app-id ID names the program's windows to the desktop (letters, digits,
'.', '-', '_'); without it the id is minwine.<exe name>. desktop-entry
prints a .desktop file running the program through minwine with that id,
or writes it to FILE with the program's icon beside it as ID.png; it
installs nothing.

--steam turns on the Steam client bridge (D787, D837): the prefix gets
minwine's steamclient64.dll and steam.exe in C:\\Program Files (x86)\\Steam,
and minwine runs that steam.exe with the program and its arguments. When
the host's Steam client runs, steam.exe names it in the registry, as the
Windows client does, so a game's steam_api64.dll reaches it; then it runs
the program as its child and exits with its exit code. When the Steam root
(~/.steam/root) has Valve's steamclient64.dll, a copy of it takes that path
and the bridge sits beside it: the game loads Valve's signed file, never
runs its code, and reaches the bridge through its exports (D790).

steam-compat is the entry point Steam calls when minwine is a game's
compatibility tool (D812, D813; `cargo xtask compat-tool install`): the verbs
run, waitforexitandrun and runinprefix start the program with --steam in
the prefix $STEAM_COMPAT_DATA_PATH/minwine as the user steamuser, whose
profile is Proton's pfx/drive_c/users/steamuser when there is one, backed
up once to minwine/backup first (D816; nothing else of pfx/ is touched); getcompatpath and getnativepath convert a path;
destroyprefix removes nothing. Steam's install-script step, Valve's
iscriptevaluator.exe, which runs a game's own installers (the Visual C++
runtimes, DirectX) before its first start, runs in the directory Steam starts
it in, with --steam-install-script: that program, and the installers it
starts, find a function that names host paths (D1611). The runs it starts set
MINWINE_STEAM_LAUNCH=1: Steam's launch settings for the shader caches
stand (the Fossilize layer is not switched off, D804, D814).

OpenGL is Mesa's: GALLIUM_DRIVER=zink, which draws through the host's Vulkan
driver, or llvmpipe, on the processor, when the host has no Vulkan driver for
a graphics card (D1087; one line says so). --env GALLIUM_DRIVER=llvmpipe, a
Steam launch option of that name and the program itself win over both. On a
host with a software Vulkan driver alone, Zink also needs
--env LIBGL_ALWAYS_SOFTWARE=1. 32-bit programs have no Vulkan, so their OpenGL
is always llvmpipe's (D1149).

doctor reports host capabilities (kernel facilities, io_uring, SDL) against
the M9 profiles. --json prints the schema minwine-doctor/1. Display and audio
are initialised only with --probe-display and --probe-audio. Exit status 0
when the linux-core profile is supported, 1 otherwise.

fsr4 install puts AMD's FSR 4 provider, amdxcffx64.dll 4.1.1, in
$HOME/.local/share/minwine/fsr4 after checking its pinned SHA-256 (D1022).
It names the file, its source, its size and AMD's licence first. Without
--from it downloads the pinned xz file and checks the xz's and the DLL's
SHA-256 (D1024); --from FILE installs a copy you have. A game started from
Steam on an AMD card needs no command: the first run copies the DLL from the
Proton Experimental or Proton Hotfix in your Steam library, when it is there
(D1056). Each run then links it into the prefix's System32, where it is shown
only on a host with an AMD card, and amdxc64.dll hands games that use the
FidelityFX API (FSR 3.1 and later) the newest FSR it offers (D1021).
MINWINE_FSR_UPGRADE=0 (or off) hides it for a run, so each game keeps its
own FSR.

MINWINE_LOOKUP_MISSES=FILE names every failed GetProcAddress or delay-load
lookup (dll!name, dll!#ordinal) in FILE, once per process, appended; the
program's answers and output are unchanged.

MINWINE_TRACE_WAITS=FILE writes a summary of the guest's timed waits,
sleeps, yields and timer sets (requested against actual times) to
FILE.<pid> every 5 s; MINWINE_TRACE_WAITS_FROM and _FOR bound its window in
seconds, MINWINE_TRACE_WAITS_RAW=N keeps N raw records (D820).

MINWINE_TRACE_WINDOWS=FILE writes the top-level windows' creation, each
placement minwine commits and what the compositor reports, one line each, to
FILE.<pid> (D824). MINWINE_OUTPUT_CONNECTORS=OUTPUT=CONNECTOR,... stands an
output whose name contains OUTPUT for the host's monitor on CONNECTOR (its
EDID and device ids), for headless runs (D825).

run exits with the guest's exit code (its low 8 bits); otherwise
exit codes: 0 ok, 1 error, 2 usage, 3 not implemented yet";

#[derive(Debug, PartialEq, Eq)]
struct RunOpts {
    env: Vec<(String, String)>,
    keep: bool,
    prefix: Option<PathBuf>,
    work_dir: Option<PathBuf>,
    /// `--cwd DIR` (D1612): the host directory the program starts in; None: the
    /// exe's.
    cwd: Option<PathBuf>,
    system32: Option<PathBuf>,
    status_fd: Option<i32>,
    app_id: Option<String>,
    /// `--console=auto` (true, the default) or `--console=none` (D651).
    console: bool,
    /// `--steam` (D787): the Steam client bridge.
    steam: bool,
    /// `--steam-install-script` (D1611): the program is Steam's install-script
    /// evaluator.
    install_script: bool,
    /// `--new-console-terminal=COMMAND` (D655 item 2); None: the
    /// environment's `MINWINE_NEW_CONSOLE_TERMINAL`.
    new_console_terminal: Option<String>,
    /// `--user NAME` (D816): the prefix user; None: `$USER`.
    user: Option<String>,
    exe: PathBuf,
    args: Vec<String>,
}

#[derive(Debug, PartialEq, Eq)]
struct EntryOpts {
    prefix: Option<PathBuf>,
    app_id: Option<String>,
    output: Option<PathBuf>,
    exe: PathBuf,
}

#[derive(Debug, PartialEq, Eq)]
enum Command {
    Run(RunOpts),
    DesktopEntry(EntryOpts),
    Inspect(PathBuf),
    /// `minwine console-relay <socket>` (D655 item 2).
    ConsoleRelay(PathBuf),
    /// `minwine steam-compat <verb> [args...]` (D813).
    SteamCompat(Vec<String>),
    Doctor {
        json: bool,
        requested: platform::capability::ProbeRequest,
    },
    /// `minwine fsr4 install [--from FILE]` (D1022).
    Fsr4Install(Option<PathBuf>),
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
        Some("steam-compat") => Ok(Command::SteamCompat(it.cloned().collect())),
        Some("fsr4") => match (it.next().map(String::as_str), it.next().map(String::as_str), it.next(), it.next()) {
            (Some("install"), None, ..) => Ok(Command::Fsr4Install(None)),
            (Some("install"), Some("--from"), Some(f), None) => Ok(Command::Fsr4Install(Some(PathBuf::from(f)))),
            _ => Err("fsr4: usage: minwine fsr4 install [--from FILE]".into()),
        },
        Some("console-relay") => match (it.next(), it.next()) {
            (Some(p), None) => Ok(Command::ConsoleRelay(PathBuf::from(p))),
            _ => Err("console-relay takes exactly one socket path".into()),
        },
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
                cwd: None,
                system32: None,
                status_fd: None,
                app_id: None,
                console: true,
                steam: false,
                install_script: false,
                new_console_terminal: None,
                user: None,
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
                    "--cwd" => o.cwd = Some(PathBuf::from(it.next().ok_or("--cwd needs a directory")?)),
                    "--app-id" => o.app_id = Some(app_id(&mut it, o.app_id.is_some())?),
                    "--console=auto" => o.console = true,
                    "--console=none" => o.console = false,
                    "--steam" => o.steam = true,
                    "--steam-install-script" => o.install_script = true,
                    "--user" => {
                        if o.user.is_some() {
                            return Err("--user may only be specified once".into());
                        }
                        let name = it.next().ok_or("--user needs a name")?;
                        if !prefix::valid_component(name) {
                            return Err(format!("--user: {name:?} is not a valid file name"));
                        }
                        o.user = Some(name.clone());
                    }
                    t if t.starts_with("--new-console-terminal=") => {
                        let command = &t["--new-console-terminal=".len()..];
                        if command.trim().is_empty() {
                            return Err("--new-console-terminal needs a command".into());
                        }
                        o.new_console_terminal = Some(command.to_string());
                    }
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
            if o.cwd.is_some() && o.work_dir.is_some() {
                return Err("--cwd and --work-dir both name the initial directory; give one".into());
            }
            if o.install_script && !o.steam {
                return Err("--steam-install-script needs --steam".into());
            }
            Ok(Command::Run(o))
        }
        Some("desktop-entry") => {
            let mut o = EntryOpts { prefix: None, app_id: None, output: None, exe: PathBuf::new() };
            loop {
                let Some(a) = it.next() else { return Err("desktop-entry: missing <app.exe>".into()) };
                match a.as_str() {
                    "--prefix" => o.prefix = Some(PathBuf::from(it.next().ok_or("--prefix needs a directory")?)),
                    "--output" => o.output = Some(PathBuf::from(it.next().ok_or("--output needs a file")?)),
                    "--app-id" => o.app_id = Some(app_id(&mut it, o.app_id.is_some())?),
                    s if s.starts_with("--") => return Err(format!("desktop-entry: unknown option {s}")),
                    exe => {
                        o.exe = PathBuf::from(exe);
                        break;
                    }
                }
            }
            if it.next().is_some() {
                return Err("desktop-entry: one program only".into());
            }
            Ok(Command::DesktopEntry(o))
        }
        Some(other) => Err(format!("unknown command {other:?}")),
    }
}

/// `--app-id`'s value, checked (D375).
fn app_id<'a>(it: &mut impl Iterator<Item = &'a String>, again: bool) -> Result<String, String> {
    if again {
        return Err("--app-id may only be specified once".into());
    }
    let id = it.next().ok_or("--app-id needs an id")?;
    runtime::identity::validate(id)?;
    Ok(id.clone())
}

fn load(path: &PathBuf) -> Result<pe::Image, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    pe::parse(&bytes).map_err(|e| format!("{}: {e}", path.display()))
}

fn run(o: RunOpts) -> ExitCode {
    // D841: this process stays until every guest process of the run has
    // ended and ends as the program did; a child runs the program. Still
    // one thread here, as the fork needs.
    match sys::supervise::fork_root() {
        Ok(sys::supervise::Role::Root) => {}
        Ok(sys::supervise::Role::Supervisor(s)) => {
            // Guest processes run the private child entry (D278).
            let guest = std::env::current_exe()
                .ok()
                .map(|e| e.with_file_name("minwine-child"))
                .map(|g| g.canonicalize().unwrap_or(g));
            let ending = s.wait(|pid| guest.as_deref().is_some_and(|g| sys::supervise::runs(pid, g)));
            sys::supervise::end_as(ending)
        }
        Err(e) => eprintln!("minwine: no supervisor ({e}): the run ends with its first process"),
    }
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
    let r = runtime::run(cfg, &provide);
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

/// The System32 overlay of a run (D1084): `--system32`'s folder as given, else
/// the folder `beside` this binary when it holds a guest DLL set. `None`: the
/// prefix's own System32.
fn system32_overlay(option: Option<&Path>, beside: Option<&Path>) -> Option<PathBuf> {
    option.or(beside.filter(|dir| prefix::is_guest_set(dir))).map(Path::to_path_buf)
}

fn configure(o: &RunOpts) -> std::io::Result<runtime::RunConfig> {
    let path = match &o.prefix {
        Some(p) if !p.as_os_str().is_empty() => p.clone(),
        Some(_) => return Err(std::io::Error::other("--prefix needs a nonempty directory")),
        None => prefix::default_path(std::env::var_os("HOME").map(PathBuf::from))?,
    };
    let user = o.user.clone().or_else(|| std::env::var("USER").ok());
    let prefix = prefix::Prefix::new(&path, user.as_deref())?;
    // D863: the host's CA bundle as the prefix's AuthRoot store, which
    // wintrust trusts beside the pinned roots.
    if let Some(line) = host_roots::import(&path, &prefix.user) {
        eprintln!("minwine: {line}");
    }
    let beside = default_system32();
    let system32 = system32_overlay(o.system32.as_deref(), beside.as_deref());
    if system32.is_none()
        && let Some(source) = &beside
    {
        for line in prefix.install(source)? {
            eprintln!("minwine: {line}");
        }
    }
    // D1022: the installed FSR 4 provider, linked into System32 (the
    // runtime shows it only on an AMD host, D1021).
    let provider = fsr_provider(o.steam);
    match fsr::link_into(prefix.system32(), provider.as_deref()) {
        Ok(Some(line)) => eprintln!("minwine: {line}"),
        Ok(None) => {}
        Err(e) => eprintln!("minwine: fsr4: {e}; the FSR upgrade is off for this run"),
    }
    // Host NVIDIA driver's NGX libraries (_nvngx.dll, nvngx.dll), linked into
    // System32 when NVIDIA's kernel driver is loaded and the active System32
    // provides the NVIDIA stack (hidden on other hosts, D848).
    let has_nvapi = system32.as_deref().is_some_and(|dir| dir.join("nvapi64.dll").is_file())
        || prefix.system32().join("nvapi64.dll").is_file();
    let ngx_dir = has_nvapi
        .then(|| {
            platform::gpu::nvidia_version(Path::new("/")).and_then(|_| platform::gpu::nvidia_ngx_dir(Path::new("/")))
        })
        .flatten();
    match ngx::link_into(prefix.system32(), ngx_dir.as_deref()) {
        Ok(lines) => lines.iter().for_each(|line| eprintln!("minwine: {line}")),
        Err(e) => eprintln!("minwine: ngx: {e}; DLSS may be unavailable for this run"),
    }
    // D1130: the 32-bit guest DLLs beside the 64-bit ones (D1129), into the
    // prefix's SysWOW64. Where a set overlays System32, the 32-bit one beside
    // it overlays SysWOW64 instead (D1084, D1140).
    if system32.is_none()
        && let Some(source) = default_system32().map(|s| s.with_file_name("syswow64")).filter(|s| s.is_dir())
    {
        prefix.install_syswow64(&source)?;
    }
    // D787: the Steam client DLL and D837's steam.exe, from the same
    // directory; D790: with the user's own Valve-signed DLL at the client
    // path when Steam has it. D1181: the same for the 32-bit client.
    let mut steam_signed_client = [false; 2];
    if o.steam {
        let source = system32
            .clone()
            .or(beside)
            .ok_or_else(|| std::io::Error::other("--steam: no guest DLL directory beside minwine"))?;
        let valve = [
            valve_steam_client(steam_abi::CLIENT_DLL, prefix::is_pe32plus_dll),
            valve_steam_client(steam_abi::CLIENT_DLL_32, prefix::is_pe32_dll),
        ];
        let client = prefix.install_steam_client(&source, valve.each_ref().map(Option::as_deref))?;
        steam_signed_client = client.signed;
        // Only a 32-bit program needs the 32-bit bridge (D1183).
        if let Some(e) = client.no_32_bit {
            if prefix::is_32_bit(&o.exe) {
                return Err(e);
            }
            eprintln!("minwine: steam: no 32-bit Steam client: {e}; a 32-bit program of this run has none (D1183)");
        }
        if !steam_signed_client[0] {
            eprintln!(
                "minwine: steam: no Valve steamclient64.dll (PE32+) in the Steam root (~/.steam/root); the game gets \
                 minwine's bridge at the client path, which a SteamStub-wrapped game rejects (D790)"
            );
        }
        // D1184: Valve's Steam.dll of the oldest 32-bit games, from the same client.
        let theirs = valve_steam_client(&format!("legacycompat/{}", steam_abi::STEAM_DLL), prefix::is_pe32_dll);
        match theirs.map(|dll| prefix.install_steam_dll(&dll, valve::signed)) {
            Some(Ok(true)) => {}
            Some(Ok(false)) => eprintln!(
                "minwine: steam: the Steam client's legacycompat/Steam.dll does not have Valve's signature: it is not \
                 used (D1184)"
            ),
            Some(Err(e)) => eprintln!("minwine: steam: Steam.dll: {e} (D1184)"),
            None => eprintln!(
                "minwine: steam: no Valve Steam.dll (PE32) in the Steam client's legacycompat folder; a game of its time \
                 that loads it does not start (D1184)"
            ),
        }
        // D859: MFC from the Visual C++ redistributable the user's Steam
        // downloaded. Without one, MFC stays missing and the loader says so.
        if let Some(bundle) = steam::common_redist::find_vc_redist_x64() {
            match prefix.install_vc_redist(&bundle) {
                Ok(report) => report.iter().for_each(|line| eprintln!("minwine: {line}")),
                Err(e) => eprintln!("minwine: redist: {e}; MFC stays missing (D859)"),
            }
        }
    }
    let exe = o.exe.canonicalize()?;
    let app = exe.parent().ok_or_else(|| std::io::Error::other("exe has no directory"))?;
    let image_path = prefix.dos_path(&exe)?;
    let current_directory = match (&o.work_dir, &o.cwd) {
        (Some(dir), _) if dir.is_dir() => r"C:\work\".to_string(),
        (Some(_), _) => return Err(std::io::Error::other("--work-dir must name an existing directory")),
        (None, cwd) => {
            // D1612: a relative one from minwine's own directory.
            let given = match cwd {
                Some(dir) if dir.is_dir() => Some(dir.canonicalize()?),
                Some(dir) => {
                    return Err(std::io::Error::other(format!("--cwd: {} is no directory", dir.display())));
                }
                None => None,
            };
            format!("{}\\", prefix.dos_path(given.as_deref().unwrap_or(app))?.trim_end_matches('\\'))
        }
    };
    let mut env = loader_environment(&prefix.user);
    env.extend(gallium_driver(&o.env, platform::vulkan::software_only));
    env.extend(o.env.iter().cloned());
    // D837: under --steam the process is steam.exe, which runs the program.
    let (image_path, args, mut host) = if o.steam {
        let mut args = vec![image_path];
        args.extend(o.args.iter().cloned());
        (steam::client_dir_path(steam_abi::HELPER_EXE), args, steam_host(steam_signed_client, o.install_script))
    } else {
        (image_path, o.args.clone(), runtime::extension::HostSetup::default())
    };
    // D1005: the media extension, for mfreadwrite's source reader, in every
    // process.
    host.extensions.push(mfcore::bridge::EXTENSION_ID);
    Ok(runtime::RunConfig {
        image_path,
        current_directory,
        args,
        env,
        drive_c: prefix.drive_c,
        system32,
        work_dir: o.work_dir.clone(),
        // The private child entry beside this binary (D278).
        child_entry: std::env::current_exe().ok().map(|e| e.with_file_name("minwine-child")),
        app_id: o.app_id.clone(),
        console: o.console,
        new_console_terminal: new_console_terminal(o.new_console_terminal.clone(), std::env::current_exe().ok()),
        host,
    })
}

/// The installed FSR 4 provider (D1022). When none is, a `--steam` run on a
/// host with an AMD card, with the upgrade on, installs the one the user's
/// own Proton carries (D1056).
fn fsr_provider(steam: bool) -> Option<PathBuf> {
    let dir = fsr::data_dir(std::env::var_os("HOME").map(PathBuf::from)).ok()?;
    let installed = fsr::installed(&dir);
    if installed.is_some()
        || !steam
        || !fsr::upgrade_on(std::env::var("MINWINE_FSR_UPGRADE").ok().as_deref())
        || !platform::gpu::host().0.iter().any(|c| c.vendor == 0x1002)
    {
        return installed;
    }
    let copies = steam::common_redist::find_proton_contrib(fsr::DLL);
    let (path, line) = fsr::install_from_proton(&dir, &copies, &fsr::PINS);
    eprintln!("minwine: fsr4: {line}");
    path
}

/// The host extensions this embedder provides (D837): Steam's (D787) and
/// the media extension (D1005).
fn provide(id: u32) -> Option<std::sync::Arc<dyn runtime::extension::Extension>> {
    steam::extension::provide(id).or_else(|| media::provide(id))
}

/// D837: what `--steam` asks of the runtime: the Steam extension, and with
/// the user's Valve-signed client DLLs (D790, D1181) their exports redirected
/// to the bridges beside them. For Steam's install-script program (D1611),
/// which asks kernel32 for Wine's `wine_get_dos_file_name` and gives up
/// without it, that one name too, and a line in the log for each installer's
/// end (D1614); no other run has them.
fn steam_host(signed_client: [bool; 2], install_script: bool) -> runtime::extension::HostSetup {
    let redirects = steam_abi::CLIENTS
        .into_iter()
        .zip(signed_client)
        .filter(|&(_, signed)| signed)
        .map(|((client, bridge), _)| runtime::modules::ExportRedirect {
            module: steam::client_dir_path(client),
            target: steam::client_dir_path(bridge),
        })
        .collect();
    let (client, bridge) = steam_abi::CLIENTS[0];
    let added_exports = install_script
        .then(|| runtime::modules::AddedExport {
            module: "kernel32.dll".into(),
            name: "wine_get_dos_file_name".into(),
            target: steam::client_dir_path(if signed_client[0] { bridge } else { client }),
            export: steam_abi::DOS_FILE_NAME_EXPORT.into(),
        })
        .into_iter()
        .collect();
    runtime::extension::HostSetup {
        extensions: vec![steam_abi::EXTENSION_ID],
        redirects,
        added_exports,
        report_programs: install_script,
    }
}

/// D790: the bytes of the user's Valve-signed client DLL `name`, in the
/// Steam root `~/.steam/root`, or in a folder of it, when `right` says it is a DLL of its kind.
/// Read only.
fn valve_steam_client(name: &str, right: fn(&[u8]) -> bool) -> Option<Vec<u8>> {
    let home = PathBuf::from(std::env::var_os("HOME")?);
    let bytes = std::fs::read(home.join(".steam/root").join(name)).ok()?;
    right(&bytes).then_some(bytes)
}

/// `minwine desktop-entry` (D375): the entry on standard output, or in the
/// file named with the program's icon beside it; nothing is installed.
fn desktop_entry(o: EntryOpts) -> ExitCode {
    let go = || -> Result<(), String> {
        let exe = o.exe.canonicalize().map_err(|e| format!("{}: {e}", o.exe.display()))?;
        let bytes = std::fs::read(&exe).map_err(|e| format!("{}: {e}", exe.display()))?;
        let file_name = exe.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let id = runtime::identity::of(o.app_id.as_deref(), &file_name, &bytes);
        let prefix = match &o.prefix {
            Some(p) if !p.as_os_str().is_empty() => std::path::absolute(p).map_err(|e| e.to_string())?,
            Some(_) => return Err("--prefix needs a nonempty directory".into()),
            None => prefix::default_path(std::env::var_os("HOME").map(PathBuf::from)).map_err(|e| e.to_string())?,
        };
        let minwine = std::env::current_exe().and_then(|e| e.canonicalize()).map_err(|e| e.to_string())?;
        let text = |p: &std::path::Path| p.to_string_lossy().into_owned();
        let mut icon = None;
        if let Some(out) = &o.output
            && let Some(png) = runtime::identity::icon_png(&bytes)
        {
            let dir = std::path::absolute(out).map_err(|e| e.to_string())?;
            let path = dir.parent().unwrap_or(std::path::Path::new("/")).join(format!("{}.png", id.app_id));
            std::fs::write(&path, png).map_err(|e| format!("{}: {e}", path.display()))?;
            icon = Some(text(&path));
        }
        let entry =
            runtime::identity::desktop_entry(&text(&minwine), &text(&prefix), &text(&exe), &id, icon.as_deref());
        match &o.output {
            Some(out) => std::fs::write(out, entry).map_err(|e| format!("{}: {e}", out.display())),
            None => {
                print!("{entry}");
                Ok(())
            }
        }
    };
    match go() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("minwine: desktop-entry: {e}");
            ExitCode::FAILURE
        }
    }
}

/// The new consoles' terminal (D655 item 2): the option, else the
/// environment's; the relay runs this `minwine`.
fn new_console_terminal(
    option: Option<String>,
    minwine: Option<PathBuf>,
) -> Option<runtime::newconsole::NewConsoleTerminal> {
    let command = option
        .or_else(|| std::env::var(runtime::launch::NEW_CONSOLE_TERMINAL).ok())
        .filter(|c| !c.trim().is_empty())?;
    Some(runtime::newconsole::NewConsoleTerminal { command, minwine: minwine? })
}

/// `minwine console-relay <socket>` (D655 item 2).
fn console_relay(socket: &std::path::Path) -> ExitCode {
    match runtime::newconsole::relay(socket) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("minwine: console-relay: {e}");
            ExitCode::FAILURE
        }
    }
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

/// The Gallium driver Mesa's OpenGL uses (D1087), which it takes from
/// `GALLIUM_DRIVER`: Zink, or llvmpipe when `software_only` says why the host
/// has no hardware Vulkan driver. Nothing when `given`, the run's `--env`,
/// names one: the host is then not looked at.
fn gallium_driver(
    given: &[(String, String)],
    software_only: impl Fn() -> Option<&'static str>,
) -> Option<(String, String)> {
    const NAME: &str = "GALLIUM_DRIVER";
    if given.iter().any(|(name, _)| name.eq_ignore_ascii_case(NAME)) {
        return None;
    }
    let driver = match software_only() {
        None => "zink",
        Some(why) => {
            eprintln!("minwine: OpenGL: this host has no hardware Vulkan ({why}): {NAME}=llvmpipe, on the processor");
            "llvmpipe"
        }
    };
    Some((NAME.into(), driver.into()))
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
        Ok(Command::Fsr4Install(from)) => fsr::install(from.as_deref()),
        Ok(Command::Run(o)) => run(o),
        Ok(Command::DesktopEntry(o)) => desktop_entry(o),
        Ok(Command::ConsoleRelay(socket)) => console_relay(&socket),
        Ok(Command::SteamCompat(args)) => {
            compat::main(&args.into_iter().map(std::ffi::OsString::from).collect::<Vec<_>>())
        }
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

    /// D1022: `fsr4 install` with or without one local copy.
    #[test]
    fn fsr4_install_takes_one_local_copy_or_none() {
        assert_eq!(p(&["fsr4", "install"]), Ok(Command::Fsr4Install(None)));
        assert_eq!(p(&["fsr4", "install", "--from", "a.dll"]), Ok(Command::Fsr4Install(Some("a.dll".into()))));
        for bad in [&["fsr4"][..], &["fsr4", "remove"], &["fsr4", "install", "--from"], &["fsr4", "install", "x"]] {
            assert!(p(bad).is_err(), "{bad:?}");
        }
        assert!(p(&["fsr4", "install", "--from", "a", "b"]).is_err());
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

    /// D1612: `--cwd` names the initial directory alone, not beside
    /// `--work-dir`.
    #[test]
    fn the_initial_directory() {
        let Command::Run(o) = p(&["run", "--cwd", "/c", "a.exe", "--cwd", "x"]).unwrap() else { panic!() };
        assert_eq!((o.cwd, o.work_dir), (Some(PathBuf::from("/c")), None));
        assert_eq!(o.args, ["--cwd", "x"]);
        assert!(p(&["run", "--cwd"]).is_err());
        for both in [["--cwd", "/c", "--work-dir", "/w"], ["--work-dir", "/w", "--cwd", "/c"]] {
            assert!(p(&[&["run"][..], &both, &["a.exe"]].concat()).unwrap_err().contains("give one"));
        }
    }

    /// D1611: the added export is the install-script run's only, and leads to
    /// the bridge under the name it has there.
    #[test]
    fn only_the_install_script_run_has_the_added_export() {
        let Command::Run(o) = p(&["run", "--steam", "a.exe", "--steam-install-script"]).unwrap() else { panic!() };
        assert!(!o.install_script);
        let Command::Run(o) = p(&["run", "--steam", "--steam-install-script", "a.exe"]).unwrap() else { panic!() };
        assert!(o.install_script);
        assert!(p(&["run", "--steam-install-script", "a.exe"]).unwrap_err().contains("needs --steam"));
        for signed in [[false; 2], [true; 2]] {
            let game = steam_host(signed, false);
            assert!(game.added_exports.is_empty() && !game.report_programs);
            assert!(steam_host(signed, true).report_programs);
        }
        let target = |signed| {
            let added = steam_host([signed; 2], true).added_exports;
            let [a] = &added[..] else { panic!("{added:?}") };
            assert_eq!((&*a.module, &*a.name), ("kernel32.dll", "wine_get_dos_file_name"));
            assert!(steam_abi::EXPORTS.iter().any(|e| e.name == a.export), "{}", a.export);
            a.target.rsplit('\\').next().unwrap().to_string()
        };
        assert_eq!((target(false), target(true)), ("steamclient64.dll".into(), "minwine_steamclient64.dll".into()));
    }

    /// D1084: the folder beside the binary is the overlay when it holds a guest
    /// set; `--system32` wins over it, whatever it holds.
    #[test]
    fn the_system32_overlay() {
        let base = std::env::temp_dir().join(format!("minwine-cli-overlay-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        let given = Path::new("/given");
        assert_eq!(system32_overlay(None, None), None);
        assert_eq!(system32_overlay(None, Some(&base.join("absent"))), None);
        assert_eq!(system32_overlay(None, Some(&base)), None, "an empty folder");
        std::fs::write(base.join("ntdll.dll"), b"MZ").unwrap();
        assert_eq!(system32_overlay(None, Some(&base)), None, "a partial set");
        for name in ["kernelbase.dll", "kernel32.dll", "user32.dll", "ucrtbase.dll", "msvcrt.dll"] {
            std::fs::write(base.join(name), b"MZ").unwrap();
        }
        assert_eq!(system32_overlay(None, Some(&base)), Some(base.clone()));
        assert_eq!(system32_overlay(Some(given), Some(&base)), Some(given.into()));
        assert_eq!(system32_overlay(Some(given), None), Some(given.into()));
        std::fs::remove_dir_all(base).unwrap();
    }

    /// D1087: Zink, llvmpipe on a host without hardware Vulkan, and neither
    /// when the run names a driver, in any case.
    #[test]
    fn the_gallium_driver_of_a_run() {
        let given = |name: &str| vec![("A".to_string(), "1".to_string()), (name.to_string(), "x".to_string())];
        let value = |driver: &str| Some(("GALLIUM_DRIVER".to_string(), driver.to_string()));
        assert_eq!(gallium_driver(&given("B"), || None), value("zink"));
        assert_eq!(gallium_driver(&given("B"), || Some("why")), value("llvmpipe"));
        for name in ["GALLIUM_DRIVER", "gallium_driver"] {
            assert_eq!(gallium_driver(&given(name), || unreachable!("the host is not looked at")), None);
        }
    }

    #[test]
    fn the_console_option() {
        let Command::Run(o) = p(&["run", "a.exe"]).unwrap() else { panic!() };
        assert!(o.console, "a terminal gets a console by default (D651)");
        let Command::Run(o) = p(&["run", "--console=none", "a.exe", "--console=auto"]).unwrap() else { panic!() };
        assert!(!o.console);
        assert_eq!(o.args, ["--console=auto"], "after the exe it is the guest's");
        let Command::Run(o) = p(&["run", "--console=none", "--console=auto", "a.exe"]).unwrap() else { panic!() };
        assert!(o.console);
        for bad in ["--console", "--console=", "--console=new", "--console=None"] {
            assert!(p(&["run", bad, "a.exe"]).unwrap_err().contains("unknown option"), "{bad}");
        }
        // D655 item 2: a new console's terminal command.
        let Command::Run(o) = p(&["run", "a.exe"]).unwrap() else { panic!() };
        assert_eq!(o.new_console_terminal, None);
        let Command::Run(o) = p(&["run", "--new-console-terminal=foot -e {}", "a.exe"]).unwrap() else { panic!() };
        assert_eq!(o.new_console_terminal.as_deref(), Some("foot -e {}"));
        for bad in ["--new-console-terminal=", "--new-console-terminal=  "] {
            assert!(p(&["run", bad, "a.exe"]).unwrap_err().contains("needs a command"), "{bad}");
        }
        let Command::ConsoleRelay(s) = p(&["console-relay", "/run/x/s"]).unwrap() else { panic!() };
        assert_eq!(s, PathBuf::from("/run/x/s"));
        assert!(p(&["console-relay"]).is_err());
        assert!(p(&["console-relay", "a", "b"]).is_err());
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

    #[test]
    fn the_prefix_user_parses() {
        let Command::Run(o) = p(&["run", "--user", "steamuser", "a.exe"]).unwrap() else { panic!() };
        assert_eq!(o.user.as_deref(), Some("steamuser"));
        assert!(p(&["run", "--user", "CON", "a.exe"]).unwrap_err().contains("--user"));
        assert!(p(&["run", "--user", "a", "--user", "b", "a.exe"]).unwrap_err().contains("once"));
    }

    #[test]
    fn app_ids_and_desktop_entries_parse() {
        let Command::Run(o) = p(&["run", "--app-id", "org.x.App", "a.exe"]).unwrap() else { panic!() };
        assert_eq!(o.app_id.as_deref(), Some("org.x.App"));
        assert!(p(&["run", "--app-id", "bad id", "a.exe"]).unwrap_err().contains("--app-id"));
        assert!(p(&["run", "--app-id", "a", "--app-id", "b", "x.exe"]).is_err());
        assert!(p(&["run", "--app-id"]).is_err());
        let Command::DesktopEntry(e) =
            p(&["desktop-entry", "--prefix", "/p", "--app-id", "a.b", "--output", "/o/x.desktop", "y.exe"]).unwrap()
        else {
            panic!()
        };
        assert_eq!(
            e,
            EntryOpts {
                prefix: Some("/p".into()),
                app_id: Some("a.b".into()),
                output: Some("/o/x.desktop".into()),
                exe: "y.exe".into()
            }
        );
        assert!(p(&["desktop-entry"]).is_err());
        assert!(p(&["desktop-entry", "a.exe", "b.exe"]).is_err());
        assert!(p(&["desktop-entry", "--bogus", "a.exe"]).is_err());
    }
}
