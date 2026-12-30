//! `cargo xtask steam-check` (D787 slice 1, D788 slice 2): `SteamAPI_Init`
//! as app 480 (Spacewar, Valve's test app) under minwine, through the
//! user's own signed-in Steam client, then a read-only request
//! (`ISteamUtils::CheckFileSignature`) whose callback and call result come
//! back through `SteamAPI_RunCallbacks`.
//!
//! - The `steam_api64.dll` is Valve's, from a local game: the path in
//!   `MINWINE_STEAM_API64`, else a short list of known install paths. The
//!   Steam library folder is never scanned.
//! - It is copied, read-only, into `target/steam-check/` beside
//!   `m11_steam_init.exe` and a `steam_appid.txt` of 480, and the program
//!   runs there with `SteamAppId=480`: no run writes into a game folder.
//! - Skipped, not failed, when no DLL is found, when no Steam client is
//!   running, or when it runs in another network namespace (the client's
//!   IPC is a loopback TCP connection, D787 §2).
//!
//! `cargo xtask steam-check --bridge` (D1039) runs `m11_steam_bridge.exe`
//! instead, against the same client and skipped for the same reasons. It uses
//! no `steam_api64.dll`: the program loads the bridge itself, asks it for
//! every interface version `api/steam/interfaces.txt` describes but
//! [`NOT_ASKED`]'s, and makes
//! the calls of [`BRIDGE_CHECKS`]. `--only <name>...` behind it (D1050) makes
//! only the calls named, for work on one of them: a name, or the start of some
//! and `*`; no version is asked for then.
//!
//! `cargo xtask steam-check --x86` (D1180, D1181) runs `m11_wow64_steam_api.exe`
//! with a 32-bit game's `steam_api.dll`: the one in `MINWINE_STEAM_API`, else a known
//! path. It is copied as the 64-bit one is.
//!
//! `cargo xtask steam-check --x86 --bridge ...` (D1180) is `--bridge` with the
//! 32-bit program, `m11_wow64_steam_bridge.exe`, and the 32-bit bridge,
//! `steamclient.dll`: the same lines are wanted.
//!
//! `cargo xtask steam-check --x86 --steam-dll` (D1184) runs `m11_wow64_steam_dll.exe`
//! with the `Steam.dll` that `--steam` takes from the user's client: once as app 480,
//! with the DLL's functions, and once as an app id nobody has, of those whose games
//! find the DLL by its name. That one calls no function, so the client is not asked.
//!
//! `cargo xtask steam-check --install-script` (D1610 to D1612) runs
//! `m11_steam_install_script.exe` as Steam's install-script step runs Valve's
//! program, and once as any other. It needs no Steam client.
//!
//! `cargo xtask steam-check --descendants` (D1638) runs
//! `m11_steam_descendants.exe`, whose first process ends at once: those it
//! started must still find a running client.
//!
//! The programs print relations only (never the Steam ID or the account),
//! and so does this runner. It is a manual check: CI has no Steam.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use crate::util::{self, Result};

/// Known copies of a `steam_api64.dll` whose SDK the description covers
/// (SteamClient023, SteamUser023, SteamUtils010), below the Steam library.
const KNOWN: [&str; 1] = ["steamapps/common/Deadlock/game/bin/win64/steam_api64.dll"];

/// Known copies of a 32-bit `steam_api.dll` that asks for the versions
/// `m11_wow64_steam_api.c` calls (SteamClient011, SteamUser016, SteamUtils005).
const KNOWN_X86: [&str; 1] = ["steamapps/common/Batman Arkham City GOTY/Binaries/Win32/steam_api.dll"];

/// The lines a good run prints, in order.
const EXPECTED: [&str; 24] = [
    // D900: what minwine's steam.exe holds while the game runs.
    "steam-events: yes",
    "steam-window: yes",
    "app-running: yes",
    "load: ok",
    "init: ok",
    "user-interface: yes",
    "utils-interface: yes",
    "logged-on: yes",
    "steam-id-valid: yes",
    "app-id-is-480: yes",
    "warning-hook: set",
    "check-file-signature-call: yes",
    "call-completed-callback: yes",
    "check-file-signature-result: yes",
    // D915: the four interfaces Clair Obscur needs.
    "remote-storage-interface: yes",
    "cloud-file-count: yes",
    "matchmaking-interface: yes",
    "favorite-count: yes",
    "networking-interface: yes",
    "p2p-poll: done",
    "servers-interface: yes",
    "lan-request: yes",
    "lan-refresh-complete: yes",
    "shutdown: done",
];

/// The lines a good `--x86` run prints, in order.
const EXPECTED_X86: [&str; 15] = [
    "load: ok",
    "steam-running: yes",
    "install-path: steams-folder",
    "restart: not-needed",
    "init: ok",
    "client-module: yes",
    "interfaces: yes",
    "logged-on: yes",
    "steam-id-valid: yes",
    "app-id-is-480: yes",
    "warning-hook: set",
    "check-file-signature-call: yes",
    "call-completed-callback: yes",
    "check-file-signature-result: yes",
    "shutdown: done",
];

/// The lines a good `--x86 --steam-dll` run prints, in order.
const EXPECTED_STEAM_DLL: [&str; 13] = [
    "by-name: not-found",
    "load: ok",
    "startup: ok",
    "client-module: yes",
    "version: ok",
    "logged-in: yes",
    "app-id-is-480: yes",
    "subscribed: yes",
    "user: ok",
    "owned: yes",
    "owned-by-another: no-answer",
    "interface: yes",
    "cleanup: ok",
];

/// The lines its second run prints, as app [`OLD_APP`].
const EXPECTED_BY_NAME: [&str; 2] = ["path: client-first", "by-name: found"];
/// The last app id whose games have the client's folder on their `PATH`.
const OLD_APP: u32 = 79_999;

/// The lines `--bridge` wants after the versions' `object` lines: one per row
/// of `CHECKS` in `tests/guest-progs/m11_steam_bridge.c`, in its order (a test
/// compares them), with `|` between a check's good answers where the account or
/// the app decides which it is. Each reads only, unless its entry says who
/// allowed what.
const BRIDGE_CHECKS: [&str; 68] = [
    // D1039: Steam Input's version of Steamworks v165.
    "input.init: yes",
    // D1044: the callback is set, replaced and cleared, in this process alone.
    "input.action-events: accepted",
    // D915's interfaces, live: a P2P question and a LAN list. No lobby method is
    // called: see [`RELAYS_ASKED_FOR`].
    "net.p2p-session-state: done",
    "servers.lan: refresh-complete",
    // D1044: the same list with RunFrame alone, no callback asked for.
    "servers.lan-by-run-frame: refresh-complete",
    // D1040: reads of SteamUtils, SteamFriends, SteamApps and SteamUser, with
    // the narrow kinds and an older version of three of them.
    "utils.server-time: near-local-time",
    "utils.app-active: under-an-hour",
    "utils.battery: percent-or-mains",
    "utils.avatar-pixels: written",
    "utils.filter-text: unchanged",
    // D1041: one question about a workshop item that does not exist, asked
    // once for each entry point.
    "utils.get-api-call-result: same-as-export",
    "friends.no-group: invalid",
    "friends.equipped-items: own-id",
    "apps.beta-info: name-and-time",
    "apps.file-details: delivered",
    "user.level: same-in-017",
    // Tickets of the user's own client as app 480: the first stays in the
    // client, the second is cancelled, and nobody is given either.
    "user.encrypted-ticket: delivered",
    "user.session-ticket: callback",
    // D1042: float arguments, on Spacewar's own stat (Q20, the user's yes). The
    // stat only ever goes up, so what is set and stored is the value it has.
    "stats.set-float: stored",
    // D1043: paths the client gives, which open under that name.
    "apps.install-dir: dos-path",
    "input.glyph: dos-path",
    // D1045: reads of ISteamUserStats: the players now, the global stats, and
    // the first entries of Spacewar's own leaderboard, which is found, never
    // created, and gets no score.
    "stats.players: counted",
    "stats.global: delivered",
    "stats.leaderboard: entries-read",
    // D1045: no byte behind a struct return, without a controller.
    "input.action-data: in-the-struct",
    // D1046: the overlay's state and the voice waiting, with nothing recorded;
    // and what the 0 of a call that was not made stands for.
    "utils.overlay: same-in-every-version",
    "user.available-voice: not-recording",
    "utils.no-call: failed",
    // D1047: reads of the small interfaces: nothing is played, registered,
    // photographed or put on a timeline.
    "applist.answers: consistent",
    "music.read: state-and-volume",
    "parental.read: consistent",
    "video.read: same-in-both-versions",
    "screenshots.hooked: no",
    "timeline.recordings: nothing-recorded",
    // D1048: the user allowed one GET to a public Valve address in each run
    // (Q21).
    "http.completed: windows-layout",
    // D1049: a public query for Spacewar's workshop items, read through every
    // ISteamUGC version; one item's details, in the size of an older SDK too;
    // and the number subscribed to.
    "ugc.query: same-in-every-version",
    "ugc.older-result: cut-to-its-size",
    "ugc.subscribed: same-in-every-version",
    // D1050: Spacewar's items of the user's own inventory, its item definitions
    // and their prices, read through both ISteamInventory versions. Nothing is
    // granted, used up, traded or bought. The second answer of each says that
    // there was nothing of the kind to read.
    "inventory.all-items: same-in-both-versions|none-owned",
    "inventory.definitions: same-in-both-versions|none-loaded",
    "inventory.prices: same-in-both-versions|access-denied",
    // D1052: ISteamNetworkingUtils' own arithmetic and this process's networking
    // options: one number is set and put back, functions are set, read and
    // cleared, none runs. No relay is contacted and no ping measured, which the
    // last line shows.
    "netutils.timestamp: moves-forward",
    "netutils.addresses: round-trip",
    "netutils.identities: round-trip",
    "netutils.config: read-and-put-back",
    "netutils.functions: the-programs-own",
    // D1053: messages between two connections of the program itself, in the
    // client's buffers or over 127.0.0.1: nothing leaves the computer, and the
    // first, the fifth and the last line show that no relay and no certificate
    // was asked for.
    "sockets.pair: both-ways",
    "sockets.own-buffers: freed-once",
    "sockets.poll-group: from-both-ends",
    "sockets.status: in-the-structs",
    "sockets.options: functions-run",
    "sockets.callback: windows-layout",
    // D1054: one Spacewar game server (Q11d, the user's yes), anonymous,
    // insecure and never advertised, logged off at once; the client's own pipe
    // after it; and a hundred pipes, whose objects are given back.
    "gs.init: yes",
    "gs.logged-on: yes",
    "gs.steam-id-is-a-game-server: yes",
    "gs.public-ip: known",
    "gs.logoff: done",
    "gs.client-after: works",
    "gs.pipes: objects-every-time",
    // D1057: one browser without a window, in the running client's own browser
    // process, on about:blank alone: no site is asked, no cookie set and the
    // clipboard left as it is. Without that process, `unavailable`.
    "html.browser: ready|unavailable",
    "html.page: loaded|unavailable",
    "html.paint: all-pixels|unavailable",
    "html.handlers: asked-in-the-frame|unavailable",
    "html.shutdown: yes",
    // D1058: how many party beacons and places for one there are, and how many
    // Remote Play sessions: numbers the client has. No beacon is made or joined,
    // nobody is invited and no session is touched.
    "parties.read: counted",
    "remoteplay.sessions: same-in-every-version",
    // D1182: reads of the old versions, whose answers are those of today's.
    "versions.old: answer-as-todays",
    "netutils.relay-status: not-started",
];

/// Described versions the user's Linux client answers NULL for, each with
/// the run that showed it: a game asking for one gets NULL too.
const CLIENT_NULL: [&str; 0] = [];

/// Described versions the probe does not ask for with the others. The client
/// makes a P2P listen socket for its messages interface, which starts its access
/// to Valve's relays (D1053): nothing asks for that one. The game-server ones are
/// for a server's user, and `gs.init` asks for them on the server's pipe (D1054).
const NOT_ASKED: [&str; 12] = [
    "SteamNetworkingMessages002",
    "SteamGameServer012",
    "SteamGameServer014",
    "SteamGameServer015",
    "SteamGameServerStats001",
    "SteamGameServer013",
    "SteamGameServer011",
    "SteamGameServer010",
    "SteamGameServer009",
    "SteamGameServer008",
    "SteamGameServer005",
    "SteamMasterServerUpdater001",
];

/// What a run's log says when the client asked the program for its place in Valve's
/// relay network, the guest DLL's line about a callback the description has no
/// layout for: to answer, the process starts its access to the relays, which no
/// check may bring about (D1058). Every lobby method of ISteamMatchmaking does, when
/// the place the client knows is missing or older than an hour.
const RELAYS_ASKED_FOR: &str = "steam: callback 1200002 ";

/// The lines a good `--install-script` run prints with the step's options, and
/// without them.
const EXPECTED_INSTALL_SCRIPT: [&str; 8] = [
    "cwd: root",
    "name: found",
    "elsewhere: missing",
    "folder: dos-path",
    "absent: dos-path",
    "bad-paths: null",
    "again: same",
    "child-name: found",
];
const EXPECTED_NO_INSTALL_SCRIPT: [&str; 4] =
    ["cwd: exe-folder", "name: missing", "elsewhere: missing", "child-name: missing"];

/// The lines a good `--descendants` run prints.
const EXPECTED_DESCENDANTS: [&str; 9] = [
    "second.client-pid: live",
    "second.app-running: yes",
    "second.steam-events: yes",
    "second.steam-window: yes",
    "third.steam-exe: 1",
    "third.client-pid: live",
    "third.app-running: yes",
    "third.steam-events: yes",
    "third.steam-window: yes",
];

/// How long one run may take.
const TIMEOUT: Duration = Duration::from_secs(90);

/// The host pid of a running Steam client, from `~/.steam/steam.pid`.
fn steam_pid(home: &Path) -> Option<i32> {
    let pid: i32 = std::fs::read_to_string(home.join(".steam/steam.pid")).ok()?.trim().parse().ok()?;
    Path::new(&format!("/proc/{pid}")).exists().then_some(pid)
}

/// The DLL to test: the one `variable` names, else the first of `known`.
fn find_dll(home: &Path, variable: &str, known: &[&str]) -> Option<PathBuf> {
    if let Some(p) = std::env::var_os(variable) {
        return Some(PathBuf::from(p));
    }
    let library = home.join(".local/share/Steam");
    known.iter().map(|k| library.join(k)).find(|p| p.is_file())
}

/// Whether `line` is the `expected` one, or one of its answers when it is
/// `<name>: <answer>|<answer>`.
fn is_wanted(expected: &str, line: &str) -> bool {
    match (expected.split_once(": "), line.split_once(": ")) {
        (Some((name, good)), Some((n, answer))) => name == n && good.split('|').any(|g| g == answer),
        _ => expected == line,
    }
}

/// Whether the lines of a run's output are exactly the `expected` ones.
fn verdict(expected: &[&str], stdout: &str) -> std::result::Result<(), String> {
    let lines: Vec<&str> = stdout.lines().map(str::trim_end).filter(|l| !l.is_empty()).collect();
    if lines.len() == expected.len() && expected.iter().zip(&lines).all(|(e, l)| is_wanted(e, l)) {
        return Ok(());
    }
    let first_bad =
        expected.iter().zip(&lines).position(|(e, l)| !is_wanted(e, l)).unwrap_or(lines.len().min(expected.len()));
    Err(format!("expected {:?} at line {}", expected.get(first_bad), first_bad + 1))
}

/// Whether a run's log is free of [`RELAYS_ASKED_FOR`].
fn no_relays_asked_for(stderr: &str) -> std::result::Result<(), String> {
    if !stderr.lines().any(|l| l.starts_with("minwine") && l.contains(RELAYS_ASKED_FOR)) {
        return Ok(());
    }
    Err("the client asked the program for its place in Valve's relay network (callback 1200002), so this run \
         started relay access: a check called a lobby method, or did something else that needs that place (D1058)"
        .into())
}

/// How the bridge probe asks for `version` (the program's header says what
/// each way does). A version that needs another way, or that no call returns
/// by its name, gets its case here.
fn way(version: &str) -> &'static str {
    if version.starts_with("SteamClient") { "client" } else { "generic" }
}

/// The described versions the probe asks for: all but [`NOT_ASKED`].
fn asked_versions(root: &Path) -> Result<Vec<String>> {
    let mut versions = crate::steamgen::versions(root)?;
    versions.retain(|v| !NOT_ASKED.contains(&v.as_str()));
    Ok(versions)
}

/// The probe's `versions.txt`: each of `versions`, in the file's order.
fn versions_file(versions: &[String]) -> String {
    versions.iter().map(|v| format!("{} {v}\n", way(v))).collect()
}

/// The lines a good `--bridge` run prints, in order.
fn bridge_expected(versions: &[String]) -> Vec<String> {
    let objects = versions
        .iter()
        .map(|v| format!("{v}: object {}", if CLIENT_NULL.contains(&v.as_str()) { "null" } else { "yes" }));
    objects.chain(BRIDGE_CHECKS.map(String::from)).chain(["shutdown: done".to_string()]).collect()
}

/// The lines a good `--bridge --only` run prints: those of the checks `only`
/// names, each once and in the program's order, as the program picks them.
fn only_expected(only: &[String]) -> Result<Vec<String>> {
    let names = |want: &str, line: &str| {
        let name = line.split_once(": ").map_or(line, |(n, _)| n);
        want.strip_suffix('*').map_or(want == name, |start| name.starts_with(start))
    };
    if let Some(bad) = only.iter().find(|w| !BRIDGE_CHECKS.iter().any(|l| names(w, l))) {
        return Err(format!("--only: no check is named {bad:?} (BRIDGE_CHECKS in xtask/src/steamcheck.rs)"));
    }
    Ok(BRIDGE_CHECKS.iter().filter(|l| only.iter().any(|w| names(w, l))).map(|l| l.to_string()).collect())
}

/// A minwine line about the bridge, with no long number in it (a Steam
/// ID is 17 digits).
fn bridge_line(l: &str) -> bool {
    let longest = l.split(|c: char| !c.is_ascii_digit()).map(str::len).max().unwrap_or(0);
    l.starts_with("minwine") && l.to_ascii_lowercase().contains("steam") && longest < 10
}

fn skip(why: &str) -> Result<()> {
    println!("steam-check: skipped: {why}");
    Ok(())
}

/// `cargo xtask steam-check [--x86] [--bridge [--only <name>...]]`,
/// `--x86 --steam-dll`, `--install-script` or `--descendants`.
pub fn run(root: &Path, args: &[String]) -> Result<()> {
    if matches!(args, [a] if a == "--install-script") {
        build(root)?;
        let (app, exe) = app_folder(root, "install-script", "m11_steam_install_script.exe")?;
        let step = ["--steam-install-script", "--cwd", "/"];
        launch(root, &app, &exe, 480, &step, &[], &EXPECTED_INSTALL_SCRIPT)?;
        return launch(root, &app, &exe, 480, &[], &[], &EXPECTED_NO_INSTALL_SCRIPT);
    }
    let (x86, args) = match args {
        [x, rest @ ..] if x == "--x86" => (true, rest),
        _ => (false, args),
    };
    let steam_dll = x86 && matches!(args, [a] if a == "--steam-dll");
    let descendants = !x86 && matches!(args, [a] if a == "--descendants");
    let (bridge, only) = match if steam_dll || descendants { &[] } else { args } {
        [] => (false, None),
        [b] if b == "--bridge" => (true, None),
        [b, o, names @ ..] if b == "--bridge" && o == "--only" && !names.is_empty() => {
            (true, Some((names, only_expected(names)?)))
        }
        _ => {
            return Err(
                "usage: steam-check [--x86] [--bridge [--only <name>...]] | --x86 --steam-dll | --install-script | \
                 --descendants"
                    .into(),
            );
        }
    };
    let home = std::env::var_os("HOME").map(PathBuf::from).ok_or("HOME is not set")?;
    let Some(pid) = steam_pid(&home) else { return skip("no Steam client is running (~/.steam/steam.pid)") };
    let ns = |p: &str| std::fs::read_link(p).ok();
    if ns("/proc/self/ns/net") != ns(&format!("/proc/{pid}/ns/net")) {
        return skip("the Steam client is in another network namespace");
    }
    if descendants {
        build(root)?;
        let (app, exe) = app_folder(root, "descendants", "m11_steam_descendants.exe")?;
        return launch(root, &app, &exe, 480, &[], &[], &EXPECTED_DESCENDANTS);
    }
    if steam_dll {
        if !home.join(".steam/root/legacycompat/Steam.dll").is_file() {
            return skip("the Steam client has no legacycompat/Steam.dll");
        }
        build(root)?;
        let (app, exe) = app_folder(root, "steam-dll", "m11_wow64_steam_dll.exe")?;
        launch(root, &app, &exe, 480, &[], &[], &EXPECTED_STEAM_DLL)?;
        return launch(root, &app, &exe, OLD_APP, &[], &["name".into()], &EXPECTED_BY_NAME);
    }
    if bridge {
        let versions = asked_versions(root)?;
        build(root)?;
        let (name, exe) =
            if x86 { ("bridge-x86", "m11_wow64_steam_bridge.exe") } else { ("bridge", "m11_steam_bridge.exe") };
        let (app, exe) = app_folder(root, name, exe)?;
        util::write(&app.join("versions.txt"), &versions_file(&versions))?;
        let (names, expected) = only.unwrap_or_else(|| (&[], bridge_expected(&versions)));
        return launch(root, &app, &exe, 480, &[], names, &expected.iter().map(String::as_str).collect::<Vec<_>>());
    }
    let (name, variable, known, folder, program, expected): (_, _, &[&str], _, _, &[&str]) = if x86 {
        ("steam_api.dll", "MINWINE_STEAM_API", &KNOWN_X86, "app-x86", "m11_wow64_steam_api.exe", &EXPECTED_X86)
    } else {
        ("steam_api64.dll", "MINWINE_STEAM_API64", &KNOWN, "app", "m11_steam_init.exe", &EXPECTED)
    };
    let Some(dll) = find_dll(&home, variable, known) else {
        return skip(&format!("no {name} (set {variable} to one)"));
    };
    build(root)?;
    let (app, exe) = app_folder(root, folder, program)?;
    let copy = app.join(name);
    std::fs::copy(&dll, &copy).map_err(|e| format!("{}: {e}", dll.display()))?;
    let mut perms = std::fs::metadata(&copy).map_err(|e| e.to_string())?.permissions();
    perms.set_readonly(true);
    std::fs::set_permissions(&copy, perms).map_err(|e| e.to_string())?;
    println!("steam-check: {} copied read-only into {}", dll.display(), app.display());
    launch(root, &app, &exe, 480, &[], &[], expected)
}

/// Build what a run uses: the CLI, the guest DLLs and the guest programs.
fn build(root: &Path) -> Result<()> {
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    util::run(Command::new(&cargo).current_dir(root).args(["build", "-q", "-p", "cli"]))?;
    crate::guest::build_dlls(root, false)?;
    crate::guest::build_progs(root, &[]).map(|_| ())
}

/// A new `target/steam-check/<name>` holding guest program `exe` and a
/// `steam_appid.txt` of 480: the folder and the program's path in it.
fn app_folder(root: &Path, name: &str, exe: &str) -> Result<(PathBuf, PathBuf)> {
    let app = root.join("target/steam-check").join(name);
    let _ = std::fs::remove_dir_all(&app);
    std::fs::create_dir_all(&app).map_err(|e| e.to_string())?;
    std::fs::write(app.join("steam_appid.txt"), "480\n").map_err(|e| e.to_string())?;
    let copy = app.join(exe);
    std::fs::copy(root.join("target/guest-progs").join(exe), &copy).map_err(|e| e.to_string())?;
    Ok((app, copy))
}

/// Show a run's lines, and minwine's own about the bridge (D787): what was not
/// bridged. Valve's DLL prints the Steam ID on stderr: its lines are never shown.
fn show(stdout: &str, stderr: &str) {
    for line in stdout.lines() {
        println!("  {line}");
    }
    for line in stderr.lines().filter(|l| bridge_line(l)) {
        println!("  [minwine] {line}");
    }
}

/// Run `exe` with `args` in `app` under `minwine run --steam` and `options` as app
/// `id`, show its lines and want exactly the `expected` ones.
fn launch(
    root: &Path,
    app: &Path,
    exe: &Path,
    id: u32,
    options: &[&str],
    args: &[String],
    expected: &[&str],
) -> Result<()> {
    let mut child = Command::new(root.join("target/debug/minwine"))
        .arg("run")
        .arg("--steam")
        .arg("--console=none")
        .arg("--prefix")
        .arg(root.join("target/steam-check/prefix"))
        .arg("--system32")
        .arg(root.join("target/guest/system32"))
        .args(["--env", &format!("SteamAppId={id}")])
        .args(options)
        .arg(exe)
        .args(args)
        .current_dir(app)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    // Both pipes drained on threads, so a chatty run never blocks on them.
    let drain = |p: Option<Box<dyn Read + Send>>| {
        std::thread::spawn(move || {
            let mut s = String::new();
            if let Some(mut p) = p {
                let _ = p.read_to_string(&mut s);
            }
            s
        })
    };
    let out = drain(child.stdout.take().map(|p| Box::new(p) as Box<dyn Read + Send>));
    let err = drain(child.stderr.take().map(|p| Box::new(p) as Box<dyn Read + Send>));
    let start = Instant::now();
    let status = loop {
        if let Some(s) = child.try_wait().map_err(|e| e.to_string())? {
            break s;
        }
        if start.elapsed() > TIMEOUT {
            // This run's own child, by its exact pid.
            let _ = child.kill();
            let _ = child.wait();
            // What it said until then, unless a child of its own still holds the
            // pipes: the last line names the check that did not come back.
            std::thread::sleep(Duration::from_secs(1));
            if out.is_finished() && err.is_finished() {
                show(&out.join().unwrap_or_default(), &err.join().unwrap_or_default());
            }
            return Err(format!("steam-check: no exit within {}s", TIMEOUT.as_secs()));
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    let stdout = out.join().unwrap_or_default();
    let stderr = err.join().unwrap_or_default();
    show(&stdout, &stderr);
    println!("steam-check: {status}");
    // First why a run touched the relays: a wrong line may only follow from it.
    match no_relays_asked_for(&stderr).and_then(|()| verdict(expected, &stdout)) {
        Ok(()) if status.success() => {
            println!("steam-check: passed");
            Ok(())
        }
        Ok(()) => Err(format!("steam-check: failed: exit status {status}")),
        Err(why) => Err(format!("steam-check: failed: {why}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_verdict_wants_every_line() {
        let good = EXPECTED.join("\n") + "\n";
        let verdict = |out: &str| verdict(&EXPECTED, out);
        assert_eq!(verdict(&good), Ok(()));
        assert_eq!(verdict(&good.replace("\n", "\r\n")), Ok(()));
        assert!(verdict(&good.replace("app-id-is-480: yes", "app-id-is-480: no")).unwrap_err().contains("line 10"));
        assert!(verdict(&good.replace("steam-window: yes", "steam-window: no")).unwrap_err().contains("line 2"));
        assert!(
            verdict("steam-events: yes\nsteam-window: yes\napp-running: yes\nload: ok\ninit: failed, result 2: x\n")
                .unwrap_err()
                .contains("line 5")
        );
        assert!(verdict("").is_err());
    }

    /// D1050: any one of a check's good answers will do, and nothing else.
    #[test]
    fn a_check_may_have_two_good_answers() {
        let verdict = |out: &str| verdict(&["a.b: some|none-owned", "shutdown: done"], out).is_ok();
        assert!(verdict("a.b: some\nshutdown: done\n") && verdict("a.b: none-owned\nshutdown: done\n"));
        for bad in ["a.b: some|none-owned", "a.b: none", "a.b: ", "a.c: some", "a.b"] {
            assert!(!verdict(&format!("{bad}\nshutdown: done\n")), "{bad:?}");
        }
        assert!(!verdict("a.b: some\n"), "a line is missing");
        assert!(!verdict("a.b: some\nshutdown: done\nmore\n"), "a line too many");
    }

    /// D1039: every described version is asked for, and wanted, once, but the ones
    /// that are not to be asked for (D1053).
    #[test]
    fn the_bridge_probe_asks_for_every_described_version() {
        let described = crate::steamgen::versions(&util::root()).unwrap();
        let versions = asked_versions(&util::root()).unwrap();
        assert!(versions.iter().any(|v| v == "SteamInput007"));
        for v in NOT_ASKED {
            assert!(described.iter().any(|d| d == v), "{v} is not described");
        }
        assert_eq!(versions.len(), described.len() - NOT_ASKED.len());
        let asked = versions_file(&versions);
        let expected = bridge_expected(&versions);
        assert_eq!(asked.lines().count(), versions.len());
        assert_eq!(expected.len(), versions.len() + BRIDGE_CHECKS.len() + 1);
        for ((v, line), want) in versions.iter().zip(asked.lines()).zip(&expected) {
            let way = if v.starts_with("SteamClient0") { "client" } else { "generic" };
            assert_eq!(line, format!("{way} {v}"));
            assert!(v.len() < 64, "the program reads 63 characters");
            assert!(want.strip_prefix(v.as_str()).is_some_and(|w| matches!(w, ": object yes" | ": object null")));
        }
        for v in CLIENT_NULL {
            assert!(versions.iter().any(|d| d == v), "{v} is not described");
        }
        assert_eq!(expected.last().unwrap(), "shutdown: done");
    }

    /// D1039: [`BRIDGE_CHECKS`] is the program's `CHECKS`: same names, same
    /// good answers, same order.
    #[test]
    fn the_bridge_checks_are_the_programs() {
        let c = util::read(&util::root().join("tests/guest-progs/m11_steam_bridge.c")).unwrap();
        let rows = c.split("} CHECKS[] = {").nth(1).unwrap().split("};").next().unwrap();
        let lines: Vec<String> = rows
            .lines()
            .filter_map(|l| {
                let mut cells = l.trim().strip_prefix('{')?.split(',').map(|w| w.trim().trim_matches('"'));
                let (name, good) = (cells.next()?, cells.next()?);
                Some(format!("{name}: {good}"))
            })
            .collect();
        assert_eq!(lines, BRIDGE_CHECKS);
    }

    /// D1050: `--only` wants the lines of the checks it names, in the
    /// program's order, and refuses a name that is none.
    #[test]
    fn only_the_named_bridge_checks_are_wanted() {
        let only = |names: &[&str]| only_expected(&names.iter().map(|n| n.to_string()).collect::<Vec<_>>());
        assert_eq!(only(&["ugc.query"]).unwrap(), ["ugc.query: same-in-every-version"]);
        assert_eq!(
            only(&["net.*", "input.init", "net.p2p-session-state"]).unwrap(),
            ["input.init: yes", "net.p2p-session-state: done"]
        );
        assert_eq!(only(&["*"]).unwrap(), BRIDGE_CHECKS);
        for bad in ["ugc", "ugc.quer", "nothing.*", "ugc.query: same-in-every-version", ""] {
            assert!(only(&["ugc.query", bad]).is_err(), "{bad:?}");
        }
        for bad in [&["--only", "ugc.query"][..], &["--bridge", "--only"], &["--bridge", "ugc.query"]] {
            let args: Vec<String> = bad.iter().map(|a| a.to_string()).collect();
            assert!(run(Path::new("/nonexistent"), &args).unwrap_err().starts_with("usage"), "{bad:?}");
        }
    }

    /// D1058: a run in which the client asked for the program's place in the relay
    /// network fails, by the line the bridge writes for a callback of the
    /// client's own (D1211) or without a layout, which 1200002 therefore must stay.
    #[test]
    fn a_run_that_was_asked_for_its_relay_place_fails() {
        let line =
            "minwine[guest]: steam: callback 1200002 is the Steam client's own, the same bytes on Windows (D1211)";
        assert!(bridge_line(line), "and the line is shown");
        let described = util::read(&util::root().join(crate::steamgen::INPUT)).unwrap();
        assert!(!described.lines().any(|l| l.starts_with("callback 1200002 ")));
        assert!(no_relays_asked_for(&format!("minwine: x\n{line}\n")).unwrap_err().contains("callback 1200002"));
        for other in
            ["", "callback 1200002 ", &line.replace("1200002", "1200003"), &line.replace("1200002", "12000021")]
        {
            assert_eq!(no_relays_asked_for(other), Ok(()), "{other:?}");
        }
    }

    #[test]
    fn only_minwines_bridge_lines_are_shown() {
        assert!(bridge_line("minwine[guest]: steamclient64: SteamUser023 slot 7 (x) is not bridged yet (D787)"));
        assert!(!bridge_line("SteamInternal_SetMinidumpSteamID:  Caching Steam ID:  76561190000000000"));
        assert!(!bridge_line("minwine[guest]: steam id 76561190000000000"));
        assert!(!bridge_line("minwine: something else"));
    }

    #[test]
    fn the_known_paths_never_name_the_library_root_alone() {
        for k in KNOWN {
            assert!(k.starts_with("steamapps/common/") && k.ends_with("steam_api64.dll"));
            assert!(!k.to_ascii_lowercase().contains("witcher"));
        }
        for k in KNOWN_X86 {
            assert!(k.starts_with("steamapps/common/") && k.ends_with("/steam_api.dll"));
        }
    }
}
